//! Read one CalDAV calendar (Nextcloud, Fastmail, DavMail…) over HTTPS Basic Auth.
//!
//! The address is the calendar collection itself: there is no discovery. The
//! login is sent to that host only (redirects are refused) and never appears
//! in an error. The DAV helpers are shared with [`super::webdav`].

use anyhow::{Context, Result, bail};
use chrono_tz::Tz;
use helvyx_core::lang::tr;
use quick_xml::Reader;
use quick_xml::events::{BytesRef, Event};
use reqwest::{Method, StatusCode, Url};
use serde::Deserialize;
use std::time::Duration;

use super::ics::{MAX_ICS_BYTES, client, describe, event_items, read_bounded};
use super::{Fetched, SourceFetcher};

/// Settings shared by CalDAV and WebDAV. No `Debug`: it holds a password.
#[derive(Deserialize)]
pub struct DavCfg {
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub category: Option<String>,
}

/// `http://` on a literal loopback IP (127.0.0.0/8, ::1). A name such as
/// `localhost` does not count: it can resolve to something else.
pub(crate) fn is_loopback_http(url: &Url) -> bool {
    url.scheme() == "http"
        && match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        }
}

/// An authenticated connection to one DAV host.
pub(super) struct Dav<'a> {
    cfg: &'a DavCfg,
    client: reqwest::Client,
    pub base: Url,
    label: &'static str,
}

impl<'a> Dav<'a> {
    pub fn connect(
        cfg: &'a DavCfg,
        allow_private: bool,
        timeout: Duration,
        label: &'static str,
    ) -> Result<Self> {
        let base = Url::parse(&cfg.url).map_err(|_| {
            anyhow::anyhow!(tr!(
                "invalid address of the {label}",
                "adresse du {label} invalide"
            ))
        })?;
        // Basic Auth over plain HTTP would show the password to the network. Loopback
        // never leaves the machine (local DavMail), and still needs `allow_private`.
        if base.scheme() != "https" && !is_loopback_http(&base) {
            bail!(tr(
                "invalid address: https:// is required to send a password",
                "adresse invalide : https:// est obligatoire pour envoyer un mot de passe",
            ));
        }
        let client = client(
            &base,
            allow_private,
            timeout,
            reqwest::redirect::Policy::none(),
        )?;
        Ok(Self {
            cfg,
            client,
            base,
            label,
        })
    }

    /// One request without the login; the caller reads the redirect, none is followed.
    pub async fn anonymous(&self, method: Method, url: Url) -> Result<reqwest::Response> {
        let label = self.label;
        self.client
            .request(method, url)
            .header("Depth", "0")
            .send()
            .await
            .map_err(|e| {
                anyhow::anyhow!(tr!(
                    "{label} unreachable: {}",
                    "{label} injoignable : {}",
                    describe(&e)
                ))
            })
    }

    /// Send one request; only `expected` is accepted. `url` must be on the host of `base`.
    pub async fn send(
        &self,
        method: &str,
        url: Url,
        // Body and `Depth`.
        xml: Option<(&'static str, &'static str)>,
        expected: StatusCode,
        max: usize,
    ) -> Result<Vec<u8>> {
        let label = self.label;
        if url.origin() != self.base.origin() {
            bail!(tr!(
                "{label}: redirect to another site refused",
                "{label} : adresse vers un autre site refusée"
            ));
        }
        let method = Method::from_bytes(method.as_bytes()).context("DAV method")?;
        let mut request = self
            .client
            .request(method, url)
            .basic_auth(&self.cfg.username, Some(&self.cfg.password));
        if let Some((xml, depth)) = xml {
            request = request
                .header("Depth", depth)
                .header("Content-Type", "application/xml; charset=utf-8")
                .body(xml);
        }
        let resp = request.send().await.map_err(|e| {
            let detail = describe(&e);
            anyhow::anyhow!(tr!(
                "{label} unreachable: {detail}",
                "{label} injoignable : {detail}"
            ))
        })?;
        let status = resp.status();
        if status.is_redirection() {
            bail!(tr!(
                "{label}: redirect refused",
                "{label} : redirection refusée"
            ));
        }
        if status != expected {
            bail!(tr!(
                "the {label} responded {status}",
                "le {label} a répondu {status}"
            ));
        }
        read_bounded(resp, max, label).await
    }
}

/// Character or predefined entity (`&#13;`, `&amp;`); empty for an unknown one:
/// entities declared by the document are never expanded.
pub(super) fn reference(r: &BytesRef<'_>) -> String {
    if let Ok(Some(ch)) = r.resolve_char_ref() {
        return ch.to_string();
    }
    quick_xml::escape::resolve_predefined_entity(&r.xml10_content())
        .unwrap_or_default()
        .to_string()
}

/// Every `calendar-data` of a multistatus answer, one after the other, and the
/// number of entries the server could not give (their events are not gone).
fn calendar_data(xml: &str) -> Result<(String, usize)> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut inside = false;
    let mut multistatus = false;
    // Of the current `response`.
    let (mut in_status, mut has_data, mut refused) = (false, false, false);
    let mut failed = 0;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "multistatus" => multistatus = true,
                "response" => (has_data, refused) = (false, false),
                "status" => in_status = true,
                "calendar-data" => (inside, has_data) = (true, true),
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "multistatus" => multistatus = true,
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "calendar-data" => {
                    inside = false;
                    out.push('\n');
                }
                "status" => in_status = false,
                "response" if refused && !has_data => failed += 1,
                _ => {}
            },
            // `HTTP/1.1 404 Not Found`
            Ok(Event::Text(t)) if in_status => {
                refused |= t
                    .xml10_content()
                    .split_whitespace()
                    .nth(1)
                    .is_some_and(|code| !code.starts_with('2'));
            }
            Ok(Event::Text(t)) if inside => out.push_str(&t.xml10_content()),
            Ok(Event::CData(t)) if inside => out.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) if inside => out.push_str(&reference(&r)),
            Ok(_) => {}
            Err(_) => bail!(tr(
                "unreadable CalDAV server response",
                "réponse du serveur CalDAV illisible",
            )),
        }
    }
    if !multistatus {
        bail!(tr(
            "unreadable CalDAV server response",
            "réponse du serveur CalDAV illisible",
        ));
    }
    Ok((out, failed))
}

const QUERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#;

pub struct CalDav {
    cfg: DavCfg,
    tz: Tz,
    allow_private: bool,
}

impl CalDav {
    pub fn from_config(raw: &str, tz: Tz, allow_private: bool) -> Result<Self> {
        Ok(Self {
            cfg: serde_json::from_str(raw).map_err(|_| {
                anyhow::anyhow!(tr(
                    "unreadable CalDAV configuration",
                    "configuration CalDAV illisible"
                ))
            })?,
            tz,
            allow_private,
        })
    }
}

#[async_trait::async_trait]
impl SourceFetcher for CalDav {
    fn kind(&self) -> &'static str {
        "caldav"
    }

    async fn fetch(&self) -> Result<Fetched> {
        let dav = Dav::connect(
            &self.cfg,
            self.allow_private,
            Duration::from_secs(45),
            "serveur CalDAV",
        )?;
        let bytes = dav
            .send(
                "REPORT",
                dav.base.clone(),
                Some((QUERY, "1")),
                StatusCode::MULTI_STATUS,
                MAX_ICS_BYTES,
            )
            .await?;
        let (calendar, failed) = calendar_data(&String::from_utf8_lossy(&bytes))?;
        let mut fetched = event_items(&calendar, self.tz, self.cfg.category.as_deref());
        fetched.complete &= failed == 0;
        fetched.unreadable += failed;
        Ok(fetched)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ics::fake;
    use super::*;

    const ANSWER: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav">
<d:response><d:href>/cal/1.ics</d:href><d:propstat><d:prop><cal:calendar-data>BEGIN:VCALENDAR&#13;
BEGIN:VEVENT&#13;
UID:a&#13;
SUMMARY:Maths &amp; physique&#13;
DTSTART:20990501T080000Z&#13;
RRULE:FREQ=WEEKLY;COUNT=2&#13;
END:VEVENT&#13;
END:VCALENDAR</cal:calendar-data></d:prop></d:propstat></d:response>
<d:response><d:href>/cal/2.ics</d:href><d:propstat><d:prop><cal:calendar-data><![CDATA[BEGIN:VCALENDAR
BEGIN:VEVENT
UID:b
SUMMARY:Dentiste
DTSTART;VALUE=DATE:20990502
END:VEVENT
END:VCALENDAR]]></cal:calendar-data></d:prop></d:propstat></d:response>
</d:multistatus>"#;

    fn source(base: &str) -> CalDav {
        let cfg = serde_json::json!({
            "url": format!("{base}/cal/"), "username": "alice", "password": "SECRET",
            "category": "Perso",
        });
        CalDav::from_config(&cfg.to_string(), chrono_tz::UTC, true).unwrap()
    }

    #[tokio::test]
    async fn report_answer_becomes_events() {
        let (base, seen) = fake::server(vec![fake::http("207 Multi-Status", ANSWER)]);
        let items = source(&base).fetch().await.unwrap().items.unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Maths & physique");
        assert_eq!(items[0].event_uid.as_deref(), Some("a"));
        assert!(
            items[0]
                .raw
                .as_deref()
                .unwrap()
                .contains("FREQ=WEEKLY;COUNT=2")
        );
        assert_eq!(items[0].category.as_deref(), Some("Perso"));
        assert!(items[1].all_day);
        let request = seen.lock().unwrap()[0].to_ascii_lowercase();
        assert!(request.starts_with("report /cal/ "), "{request}");
        assert!(request.contains("depth: 1") && request.contains("authorization: basic "));
        assert!(request.contains("calendar-query"));
    }

    #[tokio::test]
    async fn failures_never_show_the_login_and_redirects_are_not_followed() {
        let moved = "HTTP/1.1 301 Moved\r\nLocation: /ailleurs/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        for (reply, code) in [
            (fake::http("401 Unauthorized", "SECRET"), "http_auth"),
            (moved.to_string(), "redirect"),
            (fake::http("200 OK", "<html/>"), "http_other"),
            (fake::http("207 Multi-Status", "<html/>"), "bad_answer"),
        ] {
            let (base, seen) = fake::server(vec![reply]);
            let error = source(&base).fetch().await.unwrap_err().to_string();
            assert_eq!(
                helvyx_core::syncerr::explain("caldav", &error).code,
                code,
                "{error}"
            );
            assert!(!error.contains("SECRET") && !error.contains("alice"));
            assert_eq!(seen.lock().unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn passwords_need_https_and_private_hosts_are_refused() {
        let fetch = |url: &str, allow: bool| {
            let cfg = serde_json::json!({ "url": url, "username": "a", "password": "b" });
            let source = CalDav::from_config(&cfg.to_string(), chrono_tz::UTC, allow).unwrap();
            async move { source.fetch().await.unwrap_err().to_string() }
        };
        assert!(
            fetch("http://cloud.example.ch/", true)
                .await
                .contains("https")
        );
        assert!(
            fetch("https://10.0.0.5/", false)
                .await
                .contains("private address refused")
        );
    }

    fn answer(entries: &[&str]) -> String {
        let entries: String = entries
            .iter()
            .map(|e| format!("<d:response><d:href>/cal/x.ics</d:href>{e}</d:response>"))
            .collect();
        let xml = format!(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">{entries}</d:multistatus>"#
        );
        fake::http("207 Multi-Status", &xml)
    }

    fn event(uid: &str, extra: &str) -> String {
        format!(
            "<d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:{uid}\nSUMMARY:{uid}\n\
             DTSTART:20990501T080000Z\n{extra}END:VEVENT\nEND:VCALENDAR</c:calendar-data></d:prop>\
             <d:status>HTTP/1.1 200 OK</d:status></d:propstat>"
        )
    }

    #[tokio::test]
    async fn deleted_and_cancelled_events_leave_but_a_failed_entry_removes_nothing() {
        let (a, b, c) = (event("a", ""), event("b", ""), event("c", ""));
        let (base, _) = fake::server(vec![
            answer(&[&a, &b, &c]),
            // The server could not read one entry: b and c are not proven gone.
            answer(&[
                &a,
                "<d:status>HTTP/1.1 500 Internal Server Error</d:status>",
            ]),
            answer(&[&a, &event("b", "STATUS:CANCELLED\n")]),
        ]);
        let pool = helvyx_core::testdb::pool().await;
        let config = serde_json::json!({
            "url": format!("{base}/cal/"), "username": "alice", "password": "SECRET",
        });
        sqlx::query(
            "INSERT INTO sources (id, kind, name, config) VALUES (1, 'caldav', 'Agenda', $1)",
        )
        .bind(config.to_string())
        .execute(&pool)
        .await
        .unwrap();
        let mut cfg = helvyx_core::config::Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-caldav-sync-{}", std::process::id()));
        cfg.notifications.desktop = false;
        cfg.sources.allow_private_ics = true;
        let data_dir = cfg.paths.data_dir.clone();
        let notifier = helvyx_notify::Notifier::new(cfg.notifications.clone());
        let (tx, _) = tokio::sync::broadcast::channel(4);
        let engine = crate::Engine::new(std::sync::Arc::new(cfg), pool.clone(), notifier, tx);
        for (expected, note) in [
            (vec!["a", "b", "c"], None),
            (vec!["a", "b", "c"], Some("1 unreadable event in the feed")),
            (vec!["a"], None),
        ] {
            let source = sqlx::query_as("SELECT * FROM sources WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
            let outcome = engine.sync_source(&source).await;
            assert_eq!(outcome.error, None);
            let uids: Vec<String> = sqlx::query_scalar("SELECT uid FROM events ORDER BY uid")
                .fetch_all(&pool)
                .await
                .unwrap();
            assert_eq!(uids, expected);
            let stored: Option<String> =
                sqlx::query_scalar("SELECT unreadable_note FROM sources WHERE id = 1")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(stored.as_deref(), note);
        }
        let _ = std::fs::remove_dir_all(data_dir);
    }
}
