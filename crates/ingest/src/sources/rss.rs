//! RSS 2.0, RSS 1.0, Atom and JSON Feed. Everything in a feed is untrusted: size and
//! number of entries are bounded, HTML becomes plain text, and only http(s)
//! links are kept.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use helvyx_core::lang::tr;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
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
            label: tr("RSS feed", "flux RSS"),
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
        let body = String::from_utf8_lossy(&reply.bytes);
        // By content, not by content type: many sites serve a JSON Feed as `application/json`.
        let mut items = match body.trim_start_matches('\u{feff}').trim_start() {
            json if json.starts_with('{') => parse_json(json)?,
            _ => parse(&body)?,
        };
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
            tr("Untitled", "Sans titre").to_string()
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
                tracing::warn!(
                    "{}",
                    tr!(
                        "malformed RSS feed: reading stopped before the end",
                        "flux RSS mal formé : lecture arrêtée avant la fin"
                    )
                );
                break;
            }
            Err(_) => bail!(tr(
                "invalid RSS feed: content is malformed",
                "flux RSS invalide : le contenu est mal formé",
            )),
        }
    }
    if !is_feed {
        bail!(tr(
            "invalid RSS feed: this link returns neither RSS nor Atom",
            "flux RSS invalide : ce lien ne renvoie ni du RSS ni de l'Atom",
        ));
    }
    Ok(out)
}

#[derive(Deserialize)]
struct JsonAuthor {
    name: Option<String>,
}

/// An item of a JSON Feed 1.0 or 1.1 (<https://www.jsonfeed.org/version/1.1/>).
#[derive(Deserialize)]
struct JsonItem<'a> {
    /// A string, but the specification asks to accept a number.
    #[serde(borrow)]
    id: &'a RawValue,
    url: Option<String>,
    external_url: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    content_text: Option<String>,
    content_html: Option<String>,
    date_published: Option<String>,
    date_modified: Option<String>,
    /// 1.1
    #[serde(borrow)]
    authors: Option<First<'a, 1>>,
    /// 1.0
    author: Option<JsonAuthor>,
}

/// The first `N` values of a list, unread. The others are passed over, so a hostile list costs
/// no memory.
struct First<'a, const N: usize>(Vec<&'a RawValue>);

impl<'de: 'a, 'a, const N: usize> Deserialize<'de> for First<'a, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct List<const N: usize>;
        impl<'de, const N: usize> Visitor<'de> for List<N> {
            type Value = Vec<&'de RawValue>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a list")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut first = Vec::new();
                while first.len() < N {
                    match seq.next_element()? {
                        Some(value) => first.push(value),
                        None => return Ok(first),
                    }
                }
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(first)
            }
        }
        deserializer.deserialize_seq(List::<N>).map(First)
    }
}

#[derive(Deserialize)]
struct JsonFeed<'a> {
    #[serde(borrow)]
    version: Option<&'a RawValue>,
    #[serde(borrow)]
    items: Option<&'a RawValue>,
}

/// `next_url` is not followed and attachments are not downloaded.
fn parse_json(json: &str) -> Result<Vec<IncomingItem>> {
    let feed: JsonFeed =
        serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| {
            anyhow::anyhow!(tr(
                "invalid RSS feed: content is malformed",
                "flux RSS invalide : le contenu est mal formé",
            ))
        })?;
    let is_feed = feed
        .version
        .and_then(|v| serde_json::from_str::<String>(v.get()).ok())
        .is_some_and(|v| {
            v.split_once("://").is_some_and(|(_, v)| {
                v.trim_start_matches("www.")
                    .starts_with("jsonfeed.org/version/1")
            })
        });
    let Some(First(items)) = feed
        .items
        .and_then(|items| serde_json::from_str::<First<MAX_ENTRIES>>(items.get()).ok())
    else {
        bail!(tr(
            "invalid RSS feed: this link returns JSON without an item list",
            "flux RSS invalide : ce lien renvoie du JSON sans liste d'articles",
        ));
    };
    if !is_feed {
        bail!(tr(
            "invalid RSS feed: this link returns JSON, but not a JSON Feed",
            "flux RSS invalide : ce lien renvoie du JSON, mais pas un JSON Feed",
        ));
    }
    // These fields are plain text: escaped, so that `plain_text` gives them back as they are.
    let text = |v: Option<String>| quick_xml::escape::escape(v.unwrap_or_default()).into_owned();
    let mut out = Vec::new();
    let mut unreadable = 0;
    for item in items {
        let Ok(item) = serde_json::from_str::<JsonItem>(item.get()) else {
            unreadable += 1;
            continue;
        };
        let author = item
            .authors
            .and_then(|list| serde_json::from_str(list.0.first()?.get()).ok())
            .or(item.author);
        let entry = Entry {
            id: serde_json::from_str::<String>(item.id.get())
                .or_else(|_| {
                    serde_json::from_str::<serde_json::Number>(item.id.get()).map(|n| n.to_string())
                })
                .unwrap_or_default(),
            title: text(item.title),
            link: item.url.or(item.external_url).unwrap_or_default(),
            summary: text(item.summary),
            content: item
                .content_html
                .filter(|html| !html.trim().is_empty())
                .unwrap_or_else(|| text(item.content_text)),
            author: text(author.and_then(|a| a.name)),
            published: item.date_published.unwrap_or_default(),
            updated: item.date_modified.unwrap_or_default(),
        };
        out.extend(entry.into_item());
    }
    if unreadable > 0 {
        tracing::warn!(
            "{}",
            tr!(
                "JSON Feed: unreadable entries skipped: {unreadable}",
                "JSON Feed : {unreadable} article(s) illisible(s) ignoré(s)"
            )
        );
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
        assert_eq!(items[0].title, "Untitled");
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
        assert!(error.contains("private address refused"), "{error}");

        let (base, _) = fake::server(vec![fake::http("200 OK", &" ".repeat(MAX_BYTES + 1))]);
        let error = fetch(base, true).await.unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");
    }

    #[test]
    fn json_feed_1_0_and_1_1_become_items() {
        let items = parse_json(
            r#"{"version": "https://jsonfeed.org/version/1.1", "title": "Blog", "next_url": "https://a.ch/2",
            "items": [
              {"id": "a", "url": "https://a.ch/a", "title": "1 < 2 & <b>", "content_html": "<p>Un</p><script>x()</script><p>Deux</p>",
               "content_text": "ignoré", "date_published": "2026-12-01T10:00:00+01:00", "authors": [{"name": "Ana"}], "extra": {"x": 1}},
              {"id": 42, "external_url": "javascript:alert(1)", "title": null, "content_text": "if a <b> c\nfin", "date_modified": "2026-12-02T10:00:00Z"},
              {"id": "bad", "title": ["pas un texte"]},
              {"id": "d", "summary": "Court", "author": {"name": "Bob"}, "date_published": "hier"}
            ]}"#,
        )
        .unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i.external_id.as_str()).collect();
        assert_eq!(ids, ["a", "42", "d"]);
        assert_eq!(items[0].title, "1 < 2 & <b>");
        assert_eq!(items[0].body_md.as_deref(), Some("Un\n\nDeux"));
        assert_eq!(items[0].url.as_deref(), Some("https://a.ch/a"));
        assert_eq!(items[0].author.as_deref(), Some("Ana"));
        assert_eq!(
            items[0].start_at.unwrap().to_rfc3339(),
            "2026-12-01T09:00:00+00:00"
        );
        assert_eq!(items[1].title, "Untitled");
        assert_eq!(items[1].url, None);
        assert_eq!(items[1].body_md.as_deref(), Some("if a <b> c\n\nfin"));
        assert!(items[1].start_at.is_some());
        assert_eq!(items[2].body_md.as_deref(), Some("Court"));
        assert_eq!(items[2].author.as_deref(), Some("Bob"));
        assert_eq!(items[2].start_at, None);
    }

    #[test]
    fn other_json_is_refused_and_a_long_feed_is_cut() {
        for bad in [
            "{",
            "{}",
            r#"{"error": "login"}"#,
            r#"{"version": "https://jsonfeed.org/version/1"}"#,
            r#"{"version": "https://example.ch/version/1", "items": []}"#,
            r#"{"version": 1, "items": []}"#,
        ] {
            let error = parse_json(bad).unwrap_err().to_string();
            assert_eq!(
                helvyx_core::syncerr::explain("rss", &error).code,
                "bad_answer",
                "{bad}"
            );
        }
        let many: Vec<_> = (0..MAX_ENTRIES + 5)
            .map(|n| serde_json::json!({ "id": n.to_string() }))
            .collect();
        let feed =
            serde_json::json!({ "version": "https://jsonfeed.org/version/1", "items": many });
        assert_eq!(parse_json(&feed.to_string()).unwrap().len(), MAX_ENTRIES);
    }

    #[tokio::test]
    async fn a_json_feed_is_recognised_by_its_content() {
        let body = "\u{feff}\n{\"version\": \"https://jsonfeed.org/version/1.1\", \"items\": [{\"id\": \"a\"}]}";
        let (base, _) = fake::server(vec![fake::http("200 OK", body)]);
        let cfg = serde_json::json!({ "url": format!("{base}/feed.json"), "category": "Blog" });
        let feed = RssFeed::from_config(&cfg.to_string(), true, None, None).unwrap();
        let items = feed.fetch().await.unwrap().items.unwrap();
        assert_eq!(items[0].external_id, "a");
        assert_eq!(items[0].category.as_deref(), Some("Blog"));
    }

    #[test]
    fn a_hostile_json_feed_stays_cheap() {
        // The key order must not matter, and what follows the last read item is still checked.
        let feed = |items: &str| {
            format!(r#"{{"items":[{items}],"version":"https://jsonfeed.org/version/1.1"}}"#)
        };
        let good = r#"{"id":"ok","title":"Lu","url":"https://example.ch/a"}"#;
        let started = std::time::Instant::now();
        for filler in ["0,", r#"{"":0},"#] {
            let many = filler.repeat(4 * 1024 * 1024 / filler.len());
            // Within the first entries, unreadable ones included; then past them.
            let early = format!("{}{good},{many}0", filler.repeat(MAX_ENTRIES - 1));
            assert_eq!(parse_json(&feed(&early)).unwrap().len(), 1);
            assert!(
                parse_json(&feed(&format!("{many}{good}")))
                    .unwrap()
                    .is_empty()
            );
            assert!(parse_json(&feed(&format!("{many}{{"))).is_err());
            // One item that is huge by itself.
            let authors = format!(r#"{{"id":"a","title":"T","authors":[{many}0]}}"#);
            assert!(parse_json(&feed(&authors)).unwrap().len() <= 1);
        }
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
        for refused in [
            r#"{"items":[],"version":"https://example.ch/1"}"#,
            r#"{"version":"https://jsonfeed.org/version/1.1"}"#,
            r#"{"version":"https://jsonfeed.org/version/1.1","items":{}}"#,
            r#"{"version":1,"items":[]}"#,
        ] {
            assert!(parse_json(refused).is_err(), "{refused}");
        }
    }
}
