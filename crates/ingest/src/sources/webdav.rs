//! Read the notes and PDFs of a WebDAV folder (Nextcloud, kDrive…) over HTTPS Basic Auth.
//!
//! Folders are listed one level at a time (`Depth: 1`: many servers refuse
//! `infinity`). Addresses found in an answer are followed only when they stay
//! under the configured folder, so the login never goes elsewhere.

use anyhow::{Result, bail};
use helvyx_core::lang::tr;
use percent_encoding::percent_decode_str;
use quick_xml::Reader;
use quick_xml::events::Event;
use reqwest::{StatusCode, Url};
use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use super::caldav::{Dav, DavCfg, reference};
use super::{Fetched, IncomingDoc, IncomingItem, SourceFetcher};

const MAX_FILES: usize = 40;
const MAX_FOLDERS: usize = 40;
const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_LIST_BYTES: usize = 4 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Whole read, so a slow server cannot hold the sync lock for long.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(120);

const PROPS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/><D:getcontentlength/></D:prop></D:propfind>"#;

#[derive(Debug, Default, PartialEq)]
struct Entry {
    href: String,
    folder: bool,
    size: Option<u64>,
}

/// The `response` elements of a PROPFIND answer.
fn entries(xml: &str) -> Result<Vec<Entry>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current: Option<Entry> = None;
    let mut text = String::new();
    let mut multistatus = false;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(e) | Event::Empty(e)) => {
                text.clear();
                match e.local_name().as_ref() {
                    "multistatus" => multistatus = true,
                    "response" => current = Some(Entry::default()),
                    "collection" => {
                        if let Some(entry) = current.as_mut() {
                            entry.folder = true;
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::CData(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) => text.push_str(&reference(&r)),
            Ok(Event::End(e)) => match (e.local_name().as_ref(), current.as_mut()) {
                ("href", Some(entry)) if entry.href.is_empty() => {
                    entry.href = text.trim().to_string();
                }
                ("getcontentlength", Some(entry)) => entry.size = text.trim().parse().ok(),
                ("response", Some(_)) => out.extend(current.take()),
                _ => {}
            },
            Ok(_) => {}
            Err(_) => bail!(tr(
                "unreadable WebDAV folder response",
                "réponse du dossier WebDAV illisible",
            )),
        }
    }
    if !multistatus {
        bail!(tr(
            "unreadable WebDAV folder response",
            "réponse du dossier WebDAV illisible",
        ));
    }
    Ok(out)
}

/// Path of `href` relative to `base`, decoded. `None` when it leaves the folder.
fn inside(base: &Url, href: &str) -> Option<(Url, String)> {
    // `join` also resolves `..`, so the prefix check sees the real target.
    let url = base.join(href).ok()?;
    if url.origin() != base.origin() {
        return None;
    }
    let rel = url.path().strip_prefix(base.path())?;
    let rel = percent_decode_str(rel).decode_utf8_lossy().to_string();
    Some((url, rel))
}

/// MIME type of the files Helvyx reads from a WebDAV folder.
fn wanted(name: &str) -> Option<&'static str> {
    match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "md" => Some("text/markdown"),
        "txt" => Some("text/plain"),
        "pdf" => Some("application/pdf"),
        _ => None,
    }
}

struct RemoteFile {
    url: Url,
    rel: String,
    mime: &'static str,
}

pub struct WebDav {
    cfg: DavCfg,
    allow_private: bool,
}

impl WebDav {
    pub fn from_config(raw: &str, allow_private: bool) -> Result<Self> {
        Ok(Self {
            cfg: serde_json::from_str(raw).map_err(|_| {
                anyhow::anyhow!(tr(
                    "unreadable WebDAV configuration",
                    "configuration WebDAV illisible"
                ))
            })?,
            allow_private,
        })
    }

    fn connect(&self) -> Result<Dav<'_>> {
        Dav::connect(
            &self.cfg,
            self.allow_private,
            REQUEST_TIMEOUT,
            tr("WebDAV folder", "dossier WebDAV"),
        )
    }

    async fn list(&self, dav: &Dav<'_>) -> Result<Vec<RemoteFile>> {
        let mut files = Vec::new();
        let mut queue = VecDeque::from([dav.base.clone()]);
        let mut seen: HashSet<String> = HashSet::from([dav.base.path().to_string()]);
        let mut listed = 0;
        while let Some(folder) = queue.pop_front() {
            if listed == MAX_FOLDERS {
                tracing::warn!(
                    "{}",
                    tr!(
                        "webdav: only the first {MAX_FOLDERS} folders are read",
                        "webdav: seuls les {MAX_FOLDERS} premiers dossiers sont lus"
                    )
                );
                break;
            }
            let answer = dav
                .send(
                    "PROPFIND",
                    folder,
                    Some((PROPS, "1")),
                    StatusCode::MULTI_STATUS,
                    MAX_LIST_BYTES,
                )
                .await;
            let found = match answer.and_then(|b| entries(&String::from_utf8_lossy(&b))) {
                Ok(found) => found,
                Err(e) if listed == 0 => return Err(e),
                Err(e) => {
                    tracing::warn!(
                        "{}",
                        tr!(
                            "webdav: subfolder skipped: {e}",
                            "webdav: sous-dossier ignoré : {e}"
                        )
                    );
                    listed += 1;
                    continue;
                }
            };
            listed += 1;
            for entry in found {
                let Some((mut url, rel)) = inside(&dav.base, &entry.href) else {
                    continue;
                };
                // Hidden files and folders (.obsidian, .trash) are skipped, like for local folders.
                if rel.split('/').any(|part| part.starts_with('.')) {
                    continue;
                }
                if entry.folder && !url.path().ends_with('/') {
                    let path = format!("{}/", url.path());
                    url.set_path(&path);
                }
                if !seen.insert(url.path().to_string()) {
                    continue;
                }
                if entry.folder {
                    queue.push_back(url);
                } else if let Some(mime) = wanted(&rel)
                    && entry.size.is_none_or(|n| n <= MAX_FILE_BYTES as u64)
                {
                    if files.len() == MAX_FILES {
                        tracing::warn!(
                            "{}",
                            tr!(
                                "webdav: only the first {MAX_FILES} files are read",
                                "webdav: seuls les {MAX_FILES} premiers fichiers sont lus"
                            )
                        );
                        return Ok(files);
                    }
                    files.push(RemoteFile { url, rel, mime });
                }
            }
        }
        Ok(files)
    }

    fn item(&self, file: &RemoteFile) -> IncomingItem {
        let title = file.rel.rsplit('/').next().unwrap_or(&file.rel);
        let mut item = IncomingItem::new(file.rel.clone(), "document", title);
        item.category = self.cfg.category.clone();
        item
    }

    async fn read(&self) -> Result<Vec<IncomingItem>> {
        let dav = self.connect()?;
        let mut out = Vec::new();
        let mut last_error = None;
        for file in self.list(&dav).await? {
            let answer = dav
                .send(
                    "GET",
                    file.url.clone(),
                    None,
                    StatusCode::OK,
                    MAX_FILE_BYTES,
                )
                .await;
            let bytes = match answer {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::warn!(
                        "{}",
                        tr!("webdav: file skipped: {e}", "webdav: fichier ignoré : {e}")
                    );
                    last_error = Some(e);
                    continue;
                }
            };
            let mut item = self.item(&file);
            if file.mime.starts_with("text/") {
                let text = String::from_utf8_lossy(&bytes);
                item.body_md = Some(text.chars().take(200_000).collect());
            }
            item.docs.push(IncomingDoc {
                filename: item.title.clone(),
                mime: Some(file.mime.into()),
                bytes,
            });
            out.push(item);
        }
        match last_error {
            // Not one file could be read: that is a failure, not an empty folder.
            Some(e) if out.is_empty() => Err(e),
            _ => Ok(out),
        }
    }
}

fn fetched(items: Vec<IncomingItem>) -> Fetched {
    Fetched {
        items: Some(items),
        complete: true,
        ..Default::default()
    }
}

#[async_trait::async_trait]
impl SourceFetcher for WebDav {
    fn kind(&self) -> &'static str {
        "webdav"
    }

    async fn fetch(&self) -> Result<Fetched> {
        match tokio::time::timeout(TOTAL_TIMEOUT, self.read()).await {
            Ok(items) => Ok(fetched(items?)),
            Err(_) => bail!(tr(
                "WebDAV folder unreachable: request timed out",
                "dossier WebDAV injoignable : délai dépassé",
            )),
        }
    }

    async fn probe(&self) -> Result<Fetched> {
        let files = self.list(&self.connect()?).await?;
        Ok(fetched(files.iter().map(|f| self.item(f)).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ics::fake;
    use super::*;

    const ROOT: &str = r#"<d:multistatus xmlns:d="DAV:">
<d:response><d:href>/dav/notes/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
<d:response><d:href>/dav/notes/R%C3%A9vision%20&amp;%20co.md</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>9</d:getcontentlength></d:prop></d:propstat></d:response>
<d:response><d:href>/dav/notes/gros.pdf</d:href><d:propstat><d:prop><d:getcontentlength>99999999</d:getcontentlength></d:prop></d:propstat></d:response>
<d:response><d:href>/dav/notes/photo.jpg</d:href></d:response>
<d:response><d:href>/dav/notes/.obsidian/app.md</d:href></d:response>
<d:response><d:href>/dav/notes/../prive/secret.md</d:href></d:response>
<d:response><d:href>https://evil.example/dav/notes/vol.md</d:href></d:response>
<d:response><d:href>/dav/notes/cours</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
</d:multistatus>"#;
    const SUB: &str = r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/dav/notes/cours/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>
<D:response><D:href>/dav/notes/cours/a.txt</D:href></D:response></D:multistatus>"#;

    fn source(base: &str) -> WebDav {
        let cfg = serde_json::json!({
            "url": format!("{base}/dav/notes/"), "username": "alice", "password": "SECRET",
        });
        WebDav::from_config(&cfg.to_string(), true).unwrap()
    }

    #[tokio::test]
    async fn folder_files_are_read_and_nothing_outside_is_asked() {
        let ok = "207 Multi-Status";
        let (base, seen) = fake::server(vec![
            fake::http(ok, ROOT),
            fake::http(ok, SUB),
            fake::http("200 OK", "# Titre"),
            fake::http("200 OK", "texte"),
        ]);
        let items = source(&base).fetch().await.unwrap().items.unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i.external_id.as_str()).collect();
        assert_eq!(ids, ["Révision & co.md", "cours/a.txt"]);
        assert_eq!(items[0].body_md.as_deref(), Some("# Titre"));
        assert_eq!(items[0].docs[0].mime.as_deref(), Some("text/markdown"));
        assert_eq!(items[1].docs[0].filename, "a.txt");
        assert!(items.iter().all(|i| i.url.is_none()));
        let lines: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.lines().next().unwrap().to_string())
            .collect();
        assert_eq!(
            lines,
            [
                "PROPFIND /dav/notes/ HTTP/1.1",
                "PROPFIND /dav/notes/cours/ HTTP/1.1",
                "GET /dav/notes/R%C3%A9vision%20&%20co.md HTTP/1.1",
                "GET /dav/notes/cours/a.txt HTTP/1.1",
            ]
        );
    }

    #[tokio::test]
    async fn probe_lists_without_downloading_and_stops_at_the_file_limit() {
        let many: String = (0..60)
            .map(|n| format!("<d:response><d:href>/dav/notes/{n}.md</d:href></d:response>"))
            .collect();
        let xml = format!("<d:multistatus xmlns:d=\"DAV:\">{many}</d:multistatus>");
        let (base, seen) = fake::server(vec![fake::http("207 Multi-Status", &xml)]);
        let items = source(&base).probe().await.unwrap().items.unwrap();
        assert_eq!(items.len(), MAX_FILES);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_refused_login_is_an_error_without_secrets() {
        let (base, _) = fake::server(vec![fake::http("401 Unauthorized", "")]);
        let error = source(&base).fetch().await.unwrap_err().to_string();
        assert_eq!(
            helvyx_core::syncerr::explain("webdav", &error).code,
            "http_auth"
        );
        assert!(
            !error.contains("SECRET") && !error.contains("alice"),
            "{error}"
        );
        assert!(entries("<html/>").is_err());
    }
}
