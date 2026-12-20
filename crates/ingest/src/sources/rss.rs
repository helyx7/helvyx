//! RSS 2.0, RSS 1.0 and Atom feeds. Everything in a feed is untrusted: size and
//! number of entries are bounded, HTML becomes plain text, and only http(s)
//! links are kept.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::Deserialize;
use std::time::Duration;

use super::caldav::reference;
use super::ics::Feed;
use super::{Fetched, IncomingItem, SourceFetcher};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 200;
const MAX_BODY_CHARS: usize = 20_000;

#[derive(Deserialize)]
pub struct RssCfg {
    pub url: String,
    #[serde(default)]
    pub category: Option<String>,
}

pub struct RssFeed {
    cfg: RssCfg,
    allow_private: bool,
    etag: Option<String>,
    last_modified: Option<String>,
}

impl RssFeed {
    pub fn from_config(
        raw: &str,
        allow_private: bool,
        etag: Option<String>,
        last_modified: Option<String>,
    ) -> Result<Self> {
        Ok(Self {
            cfg: serde_json::from_str(raw).context("parsing rss source config")?,
            allow_private,
            etag,
            last_modified,
        })
    }
}

#[async_trait::async_trait]
impl SourceFetcher for RssFeed {
    fn kind(&self) -> &'static str {
        "rss"
    }

    async fn fetch(&self) -> Result<Fetched> {
        let feed = Feed {
            label: "flux RSS",
            url: &self.cfg.url,
            allow_private: self.allow_private,
            etag: self.etag.as_deref(),
            last_modified: self.last_modified.as_deref(),
            timeout: Duration::from_secs(15),
            max_bytes: MAX_BYTES,
        };
        let Some(reply) = feed.download().await? else {
            return Ok(Fetched::default());
        };
        let mut items = parse(&String::from_utf8_lossy(&reply.bytes))?;
        for item in &mut items {
            item.category = self.cfg.category.clone();
        }
        Ok(Fetched {
            items: Some(items),
            etag: reply.etag,
            last_modified: reply.last_modified,
            complete: true,
            ..Default::default()
        })
    }
}

#[derive(Default)]
struct Entry {
    id: String,
    title: String,
    link: String,
    summary: String,
    content: String,
    author: String,
    published: String,
    updated: String,
}

impl Entry {
    /// Where the text of a direct child of `item` / `entry` goes. Full names:
    /// `media:title` is not the title.
    fn field(&mut self, name: &str) -> Option<&mut String> {
        Some(match name {
            "guid" | "id" => &mut self.id,
            "title" => &mut self.title,
            "link" => &mut self.link,
            "description" | "summary" => &mut self.summary,
            "content:encoded" | "content" => &mut self.content,
            "author" | "dc:creator" => &mut self.author,
            "pubDate" | "published" | "dc:date" => &mut self.published,
            "updated" => &mut self.updated,
            _ => return None,
        })
    }

    fn into_item(self) -> Option<IncomingItem> {
        let title = plain_text(&self.title).replace('\n', " ");
        let link = self.link.trim();
        let id = [self.id.trim(), link, title.as_str()]
            .into_iter()
            .find(|v| !v.is_empty())?
            .to_string();
        let title = if title.is_empty() {
            "Sans titre".to_string()
        } else {
            title.chars().take(240).collect()
        };
        let mut item = IncomingItem::new(id, "feed", title);
        item.url = reqwest::Url::parse(link)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.to_string());
        let body = if self.content.trim().is_empty() {
            &self.summary
        } else {
            &self.content
        };
        let body: String = plain_text(body).chars().take(MAX_BODY_CHARS).collect();
        item.body_md = Some(body).filter(|b| !b.is_empty());
        item.author = Some(plain_text(&self.author)).filter(|a| !a.is_empty());
        item.start_at = date(&self.published).or_else(|| date(&self.updated));
        Some(item)
    }
}

/// RFC 2822 (RSS) or RFC 3339 (Atom).
fn date(raw: &str) -> Option<DateTime<Utc>> {
    let raw = raw.trim();
    DateTime::parse_from_rfc2822(raw)
        .or_else(|_| DateTime::parse_from_rfc3339(raw))
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    let value = e
        .attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)?
        .value;
    quick_xml::escape::unescape(&value)
        .ok()
        .map(|v| v.into_owned())
}

fn parse(xml: &str) -> Result<Vec<IncomingItem>> {
    let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}'));
    // Real feeds often hold a bare `&`.
    reader.config_mut().allow_dangling_amp = true;
    let mut out = Vec::new();
    let mut is_feed = false;
    let mut entry: Option<Entry> = None;
    // Open elements under the current entry, outermost first.
    let mut path: Vec<String> = Vec::new();
    while out.len() < MAX_ENTRIES {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                match entry.as_mut() {
                    Some(current) => {
                        if path.is_empty() {
                            atom_link(current, &name, &e);
                        }
                        path.push(name);
                    }
                    None => match name.as_str() {
                        "rss" | "feed" | "rdf:RDF" => is_feed = true,
                        "item" | "entry" if is_feed => entry = Some(Entry::default()),
                        _ => {}
                    },
                }
            }
            Ok(Event::Empty(e)) => {
                if let Some(current) = entry.as_mut()
                    && path.is_empty()
                {
                    atom_link(current, e.name().as_ref(), &e);
                } else if e.name().as_ref() == "feed" || e.name().as_ref() == "rss" {
                    is_feed = true;
                }
            }
            Ok(Event::End(_)) => {
                // The entry itself closes when nothing is open under it.
                if path.pop().is_none()
                    && let Some(done) = entry.take()
                {
                    out.extend(done.into_item());
                }
            }
            Ok(Event::Text(t)) => push(&mut entry, &path, &t.xml10_content()),
            Ok(Event::CData(t)) => push(&mut entry, &path, &t.xml10_content()),
            Ok(Event::GeneralRef(r)) => push(&mut entry, &path, &reference(&r)),
            Ok(_) => {}
            // A feed cut or broken half way still gives the entries before it.
            Err(_) if !out.is_empty() => {
                tracing::warn!("flux RSS mal formé : lecture arrêtée avant la fin");
                break;
            }
            Err(_) => bail!("flux RSS invalide : le contenu est mal formé"),
        }
    }
    if !is_feed {
        bail!("flux RSS invalide : ce lien ne renvoie ni du RSS ni de l'Atom");
    }
    Ok(out)
}

/// Atom keeps its link in `href`; `rel` other than `alternate` is not the article.
fn atom_link(entry: &mut Entry, name: &str, e: &BytesStart<'_>) {
    if name == "link"
        && attr(e, "rel").is_none_or(|rel| rel == "alternate")
        && let Some(href) = attr(e, "href")
    {
        entry.link = href;
    }
}

fn push(entry: &mut Option<Entry>, path: &[String], text: &str) {
    let (Some(entry), Some(field)) = (entry.as_mut(), path.first()) else {
        return;
    };
    // Atom authors also hold an e-mail and a page: keep the name.
    if field == "author" && path.len() > 1 && path[1] != "name" {
        return;
    }
    if let Some(target) = entry.field(field) {
        target.push_str(text);
    }
}

/// Feed HTML as plain text: tags dropped, blocks on their own line, scripts and styles removed.
fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        // `a < b` is text, not a tag.
        if !tail[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            out.push('<');
            rest = &tail[1..];
            continue;
        }
        let Some(end) = tail.find('>') else {
            rest = "";
            break;
        };
        let name: String = tail[1..end]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        rest = &tail[end + 1..];
        if matches!(name.as_str(), "script" | "style") && !tail.starts_with("</") {
            let close = rest.match_indices("</").map(|(at, _)| at).find(|at| {
                rest.get(at + 2..at + 2 + name.len())
                    .is_some_and(|tag| tag.eq_ignore_ascii_case(&name))
            });
            rest = close.map_or("", |at| &rest[at..]);
        }
        if matches!(
            name.as_str(),
            "p" | "br" | "div" | "li" | "ul" | "ol" | "tr" | "blockquote" | "pre"
        ) || (name.len() == 2 && name.starts_with('h'))
        {
            out.push('\n');
        }
    }
    out.push_str(rest);
    let out = out
        .replace("&nbsp;", " ")
        .replace("&rsquo;", "’")
        .replace("&hellip;", "…")
        .replace("&eacute;", "é");
    // An unknown entity leaves the text as it is.
    let out = match quick_xml::escape::unescape(&out) {
        Ok(text) => text.into_owned(),
        Err(_) => out,
    };
    let mut lines: Vec<String> = Vec::new();
    for line in out.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::super::ics::fake;
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0" xmlns:media="m" xmlns:content="c">
<channel><title>Blog</title><link>https://blog.ex.ch</link>
<item><title>Un &amp; deux</title><media:title>Autre</media:title><link>https://blog.ex.ch/1</link>
<guid isPermaLink="false">g-1</guid><pubDate>Mon, 14 Dec 2026 08:00:00 +0100</pubDate>
<description><![CDATA[<p>Résumé</p>]]></description>
<content:encoded><![CDATA[<p>Corps <b>gras</b></p><script>alert("x")</script><p>1 &lt; 2&nbsp;!</p>]]></content:encoded></item>
<item><title>Sans guid</title><link>javascript:alert(1)</link></item><item/>
</channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Journal</title><id>feed</id>
<entry><id>tag:1</id><title type="html">L&amp;#39;été</title>
<link rel="self" href="https://a.ch/self"/><link href="https://a.ch/1?a=1&amp;b=2"/>
<author><name>Zoé</name><email>z@a.ch</email></author>
<updated>2026-12-14T08:00:00Z</updated>
<content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p>Bonjour <em>toi</em></p></div></content></entry></feed>"#;

    #[test]
    fn rss_entries_become_plain_text_items() {
        let items = parse(RSS).unwrap();
        assert_eq!(items.len(), 2);
        let first = &items[0];
        assert_eq!(
            (first.external_id.as_str(), first.kind.as_str()),
            ("g-1", "feed")
        );
        assert_eq!(first.title, "Un & deux");
        assert_eq!(first.url.as_deref(), Some("https://blog.ex.ch/1"));
        assert_eq!(first.body_md.as_deref(), Some("Corps gras\n\n1 < 2 !"));
        assert_eq!(
            first.start_at.unwrap().to_rfc3339(),
            "2026-12-14T07:00:00+00:00"
        );
        assert!(items[1].url.is_none(), "only http(s) links are kept");
    }

    #[test]
    fn atom_entries_use_the_alternate_link_and_the_author_name() {
        let items = parse(ATOM).unwrap();
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.external_id, "tag:1");
        assert_eq!(item.title, "L'été");
        assert_eq!(item.url.as_deref(), Some("https://a.ch/1?a=1&b=2"));
        assert_eq!(item.author.as_deref(), Some("Zoé"));
        assert_eq!(item.body_md.as_deref(), Some("Bonjour toi"));
        assert!(item.start_at.is_some());
    }

    #[test]
    fn other_documents_are_refused_and_entries_are_bounded() {
        assert!(parse("<html><body>Connexion</body></html>").is_err());
        assert!(parse("pas du xml").is_err());
        assert_eq!(parse("<feed></feed>").unwrap().len(), 0);
        let many: String = (0..300)
            .map(|n| format!("<item><guid>{n}</guid></item>"))
            .collect();
        let items = parse(&format!("<rss>{many}</rss>")).unwrap();
        assert_eq!(items.len(), MAX_ENTRIES);
        assert_eq!(items[0].title, "Sans titre");
    }

    #[tokio::test]
    async fn download_is_bounded_and_private_hosts_are_refused() {
        let fetch = |url: String, allow: bool| async move {
            let cfg = serde_json::json!({ "url": url, "category": "Veille" }).to_string();
            RssFeed::from_config(&cfg, allow, None, None)
                .unwrap()
                .fetch()
                .await
        };
        let (base, _) = fake::server(vec![fake::http("200 OK", RSS)]);
        let items = fetch(base.clone(), true).await.unwrap().items.unwrap();
        assert_eq!(items[0].category.as_deref(), Some("Veille"));
        let error = fetch(base, false).await.unwrap_err().to_string();
        assert!(error.contains("privée refusée"), "{error}");

        let (base, _) = fake::server(vec![fake::http("200 OK", &" ".repeat(MAX_BYTES + 1))]);
        let error = fetch(base, true).await.unwrap_err().to_string();
        assert!(error.contains("trop volumineux"), "{error}");
    }
}
