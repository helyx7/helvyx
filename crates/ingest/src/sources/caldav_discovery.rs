//! Find the calendars of a CalDAV account from its server address (RFC 6764, RFC 4791).
//!
//! The user's server is the only one contacted: a redirect to another scheme, host or port is
//! refused, and the password is only sent once the final address is known.

use anyhow::{Context, Result, bail};
use helvyx_core::lang::tr;
use quick_xml::Reader;
use quick_xml::events::Event;
use reqwest::{Method, StatusCode, Url, header};
use std::time::Duration;

use super::caldav::{Dav, DavCfg, reference};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BYTES: usize = 1024 * 1024;
const MAX_CALENDARS: usize = 100;
const MAX_REDIRECTS: usize = 3;
fn label() -> &'static str {
    tr("CalDAV server", "serveur CalDAV")
}

/// One request for every step: each server only fills what it knows.
const PROPS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:current-user-principal/><D:displayname/><D:resourcetype/><C:calendar-home-set/><C:supported-calendar-component-set/></D:prop></D:propfind>"#;

/// A calendar the user can add; `url` goes as it is to a source of kind `caldav`.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Calendar {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Default)]
struct Entry {
    href: String,
    principal: Option<String>,
    home: Option<String>,
    name: String,
    calendar: bool,
    /// Kinds of entries; empty when the server does not say.
    components: Vec<String>,
}

fn entries(xml: &str) -> Result<Vec<Entry>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current: Option<Entry> = None;
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut multistatus = false;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(event @ (Event::Start(_) | Event::Empty(_))) => {
                let (e, open) = match &event {
                    Event::Start(e) => (e, true),
                    Event::Empty(e) => (e, false),
                    _ => continue,
                };
                text.clear();
                let name = e.local_name().as_ref().to_string();
                multistatus |= name == "multistatus";
                match (name.as_str(), current.as_mut()) {
                    ("response", _) => current = Some(Entry::default()),
                    ("calendar", Some(entry))
                        if path.last().is_some_and(|p| p == "resourcetype") =>
                    {
                        entry.calendar = true;
                    }
                    ("comp", Some(entry)) => {
                        let kind = e.attributes().flatten().find(|a| a.key.as_ref() == "name");
                        entry.components.extend(kind.map(|a| a.value.to_string()));
                    }
                    _ => {}
                }
                if open {
                    path.push(name);
                }
            }
            Ok(Event::Text(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::CData(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) => text.push_str(&reference(&r)),
            Ok(Event::End(_)) => {
                let name = path.pop().unwrap_or_default();
                let parent = path.last().map(String::as_str).unwrap_or_default();
                let value = std::mem::take(&mut text).trim().to_string();
                if name == "response" {
                    out.extend(current.take());
                } else if let Some(entry) = current.as_mut()
                    && !value.is_empty()
                {
                    match (parent, name.as_str()) {
                        ("response", "href") => entry.href = value,
                        ("current-user-principal", "href") => entry.principal = Some(value),
                        // Several homes are allowed; the first is the user's own.
                        ("calendar-home-set", "href") if entry.home.is_none() => {
                            entry.home = Some(value);
                        }
                        (_, "displayname") => entry.name = value,
                        _ => {}
                    }
                }
            }
            Ok(_) => {}
            Err(_) => bail!(tr(
                "unreadable CalDAV server response",
                "réponse du serveur CalDAV illisible"
            )),
        }
    }
    if !multistatus {
        bail!(tr(
            "unreadable CalDAV server response",
            "réponse du serveur CalDAV illisible"
        ));
    }
    Ok(out)
}

/// The address behind `/.well-known/caldav`, asked without the login. `None` when the server
/// does not offer it.
async fn well_known(dav: &Dav<'_>) -> Result<Option<Url>> {
    let mut url = dav.base.join("/.well-known/caldav")?;
    for hop in 0..=MAX_REDIRECTS {
        let resp = dav
            .anonymous(Method::from_bytes(b"PROPFIND")?, url.clone())
            .await?;
        if !resp.status().is_redirection() {
            return Ok((hop > 0).then_some(url));
        }
        let next = resp
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|to| url.join(to).ok())
            .context(tr(
                "unreadable CalDAV server response",
                "réponse du serveur CalDAV illisible",
            ))?;
        if next.origin() != dav.base.origin() {
            // The host only: the user can type it if they know it.
            let host = next.host_str().unwrap_or_default();
            bail!(tr!(
                "{}: redirect refused to {host}",
                "{} : redirection refusée vers {host}",
                label()
            ));
        }
        url = next;
    }
    bail!(tr!(
        "{}: redirect refused, there are too many",
        "{} : redirection refusée, il y en a trop",
        label()
    ));
}

/// Nothing for CalDAV at this address: the well-known one may know better. A redirect is often
/// a login page; it is not followed.
fn is_missing(error: &anyhow::Error) -> bool {
    let code = helvyx_core::syncerr::explain("caldav", &error.to_string()).code;
    matches!(code, "http_not_found" | "http_other" | "redirect")
}

/// Calendars of the account that hold events. `cfg.url` is the server, or directly a calendar.
pub(crate) async fn discover(cfg: &DavCfg, allow_private: bool) -> Result<Vec<Calendar>> {
    let dav = Dav::connect(cfg, allow_private, TIMEOUT, label())?;
    let ask = async |url: &Url, depth| {
        let bytes = dav
            .send(
                "PROPFIND",
                url.clone(),
                Some((PROPS, depth)),
                StatusCode::MULTI_STATUS,
                MAX_BYTES,
            )
            .await?;
        entries(&String::from_utf8_lossy(&bytes))
    };
    // `send` refuses an address on another server.
    let first = |found: Vec<Entry>, at: &Url, pick: fn(Entry) -> Option<String>| {
        found
            .into_iter()
            .find_map(pick)
            .and_then(|href| at.join(&href).ok())
    };

    // A typed path is more precise than the server's default, when it answers.
    let mut at = dav.base.clone();
    let mut found = Vec::new();
    if at.path() != "/" {
        found = match ask(&at, "0").await {
            Err(e) if is_missing(&e) => Vec::new(),
            answer => answer?,
        };
    }
    if !found
        .iter()
        .any(|e| e.calendar || e.home.is_some() || e.principal.is_some())
    {
        at = match well_known(&dav).await? {
            Some(url) => url,
            None => dav.base.join("/")?,
        };
        found = ask(&at, "0").await?;
    }
    if !found.iter().any(|e| e.calendar) {
        if !found.iter().any(|e| e.home.is_some()) {
            at = first(found, &at, |e| e.principal).context(tr(
                "unreadable CalDAV server response: account not found",
                "réponse du serveur CalDAV illisible : compte introuvable",
            ))?;
            found = ask(&at, "0").await?;
        }
        at = first(found, &at, |e| e.home).context(tr(
            "unreadable CalDAV server response: calendars not found",
            "réponse du serveur CalDAV illisible : agendas introuvables",
        ))?;
        found = ask(&at, "1").await?;
    }

    let mut out: Vec<Calendar> = Vec::new();
    for entry in found {
        let events = entry.components.is_empty()
            || entry
                .components
                .iter()
                .any(|c| c.eq_ignore_ascii_case("VEVENT"));
        let Ok(url) = at.join(&entry.href) else {
            continue;
        };
        if !entry.calendar || !events || url.origin() != dav.base.origin() {
            continue;
        }
        let name: String = entry
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        let name = match name.trim() {
            "" => "Agenda".to_string(),
            name => name.to_string(),
        };
        out.push(Calendar {
            name,
            url: url.to_string(),
        });
        if out.len() == MAX_CALENDARS {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::ics::fake;
    use super::*;

    fn multi(responses: &str) -> String {
        fake::http(
            "207 Multi-Status",
            &format!(
                r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">{responses}</d:multistatus>"#
            ),
        )
    }

    fn response(href: &str, props: &str) -> String {
        format!(
            "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
        )
    }

    fn moved(to: &str) -> String {
        format!(
            "HTTP/1.1 301 Moved\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    const PRINCIPAL: &str = "<d:current-user-principal><d:href>/p/alice/</d:href></d:current-user-principal><c:calendar-home-set/>";
    const HOME: &str = "<c:calendar-home-set><d:href>/cal/alice/</d:href></c:calendar-home-set>";

    fn home() -> String {
        let calendar = "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>";
        multi(&[
            response("/cal/alice/", "<d:resourcetype><d:collection/></d:resourcetype><d:displayname>Racine</d:displayname>"),
            response("/cal/alice/perso/", &format!("{calendar}<d:displayname>Perso &amp; famille</d:displayname><c:supported-calendar-component-set><c:comp name=\"VEVENT\"/><c:comp name=\"VTODO\"/></c:supported-calendar-component-set>")),
            response("/cal/alice/taches/", &format!("{calendar}<d:displayname>Tâches</d:displayname><c:supported-calendar-component-set><c:comp name=\"VTODO\"/></c:supported-calendar-component-set>")),
            response("/cal/alice/x/", &format!("{calendar}<d:displayname/>")),
            response("https://evil.example.ch/cal/", &format!("{calendar}<d:displayname>Ailleurs</d:displayname>")),
            response("/cal/alice/inbox/", "<d:resourcetype><d:collection/><c:schedule-inbox/></d:resourcetype>"),
        ].concat())
    }

    fn cfg(url: String) -> DavCfg {
        DavCfg {
            url,
            username: "alice".into(),
            password: "SECRET".into(),
            category: None,
        }
    }

    #[tokio::test]
    async fn the_well_known_address_leads_to_the_calendars() {
        let (base, seen) = fake::server(vec![
            moved("/dav/"),
            fake::http("401 Unauthorized", ""),
            multi(&response("/dav/", PRINCIPAL)),
            multi(&response("/p/alice/", HOME)),
            home(),
        ]);
        let found = discover(&cfg(format!("{base}/")), true).await.unwrap();
        let calendar = |name: &str, path: &str| Calendar {
            name: name.into(),
            url: format!("{base}{path}"),
        };
        assert_eq!(
            found,
            [
                calendar("Perso & famille", "/cal/alice/perso/"),
                calendar("Agenda", "/cal/alice/x/"),
            ]
        );
        let seen = seen.lock().unwrap();
        let line = |n: usize| seen[n].lines().next().unwrap_or_default().to_string();
        assert_eq!(line(0), "PROPFIND /.well-known/caldav HTTP/1.1");
        assert_eq!(line(4), "PROPFIND /cal/alice/ HTTP/1.1");
        // The login only goes to the final address.
        let logged_in: Vec<bool> = seen
            .iter()
            .map(|r| r.to_ascii_lowercase().contains("authorization: basic"))
            .collect();
        assert_eq!(logged_in, [false, false, true, true, true]);
        assert!(seen[3].to_ascii_lowercase().contains("depth: 0"));
        assert!(seen[4].to_ascii_lowercase().contains("depth: 1"));
    }

    #[tokio::test]
    async fn a_typed_path_or_a_calendar_address_is_used_directly() {
        let (base, seen) = fake::server(vec![multi(&response("/n/dav/", HOME)), home()]);
        let found = discover(&cfg(format!("{base}/n/dav/")), true).await;
        assert_eq!(found.unwrap().len(), 2);
        assert!(seen.lock().unwrap()[0].starts_with("PROPFIND /n/dav/ "));

        // A page that is not CalDAV: the well-known address is tried.
        let (base, _) = fake::server(vec![
            fake::http("405 Method Not Allowed", ""),
            moved("/dav/"),
            fake::http("401 Unauthorized", ""),
            multi(&response("/dav/", HOME)),
            home(),
        ]);
        let found = discover(&cfg(format!("{base}/login/")), true).await;
        assert_eq!(found.unwrap().len(), 2);

        let one =
            "<d:resourcetype><c:calendar/></d:resourcetype><d:displayname>Cours</d:displayname>";
        let (base, _) = fake::server(vec![multi(&response("/a/cours/", one))]);
        let found = discover(&cfg(format!("{base}/a/cours/")), true)
            .await
            .unwrap();
        assert_eq!(found[0].name, "Cours");
    }

    #[tokio::test]
    async fn a_page_that_redirects_leaves_the_well_known_address_to_answer() {
        let (other, other_seen) = fake::server(vec![home()]);
        for login in ["/login".to_string(), format!("{other}/login")] {
            let (base, seen) = fake::server(vec![
                moved(&login),
                moved("/dav/"),
                fake::http("401 Unauthorized", ""),
                multi(&response("/dav/", HOME)),
                home(),
            ]);
            let found = discover(&cfg(format!("{base}/apps/calendar/")), true).await;
            assert_eq!(found.unwrap().len(), 2);
            // The redirect of the page was not followed.
            assert!(seen.lock().unwrap().iter().all(|r| !r.contains("/login")));
        }
        assert!(other_seen.lock().unwrap().is_empty());

        // No well-known address either: the root of the server is asked.
        let (base, seen) = fake::server(vec![
            moved("/login"),
            fake::http("404 Not Found", ""),
            multi(&response("/", HOME)),
            home(),
        ]);
        let found = discover(&cfg(format!("{base}/apps/")), true).await;
        assert_eq!(found.unwrap().len(), 2);
        assert!(seen.lock().unwrap()[2].starts_with("PROPFIND / "));
    }

    #[tokio::test]
    async fn a_refused_redirect_names_the_host_only() {
        let (base, _) = fake::server(vec![moved("https://sso.example.org/in?a=(b)&ticket=ABC")]);
        let error = discover(&cfg(format!("{base}/")), true).await.unwrap_err();
        let shown = helvyx_core::syncerr::explain("caldav", &error.to_string());
        assert_eq!(shown.code, "redirect");
        assert!(shown.detail.contains("sso.example.org"));
        assert!(!shown.detail.contains("ticket"), "{}", shown.detail);
    }

    #[tokio::test]
    async fn the_password_never_reaches_another_server() {
        let (other, other_seen) = fake::server(vec![home()]);
        // By a redirect, then by an address inside an answer.
        for replies in [
            vec![moved(&format!("{other}/dav/"))],
            vec![
                fake::http("404 Not Found", ""),
                multi(&response(
                    "/",
                    &HOME.replace("/cal/alice/", &format!("{other}/cal/")),
                )),
            ],
            vec![moved("/again")],
        ] {
            let (base, _) = fake::server(replies);
            let error = discover(&cfg(format!("{base}/")), true)
                .await
                .unwrap_err()
                .to_string();
            assert_eq!(
                helvyx_core::syncerr::explain("caldav", &error).code,
                "redirect",
                "{error}"
            );
            assert!(!error.contains("SECRET") && !error.contains("alice"));
        }
        assert!(other_seen.lock().unwrap().is_empty());
        // The private-network guard is the same as for a sync.
        let (base, seen) = fake::server(vec![home()]);
        assert!(discover(&cfg(format!("{base}/")), false).await.is_err());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn refused_logins_and_other_pages_are_explained() {
        for (reply, code) in [
            (fake::http("401 Unauthorized", ""), "http_auth"),
            (fake::http("207 Multi-Status", "<html/>"), "bad_answer"),
            (
                multi(&response("/dav/", "<d:displayname>x</d:displayname>")),
                "bad_answer",
            ),
        ] {
            let (base, _) = fake::server(vec![reply]);
            let error = discover(&cfg(format!("{base}/dav/")), true)
                .await
                .unwrap_err();
            let error = error.to_string();
            assert_eq!(
                helvyx_core::syncerr::explain("caldav", &error).code,
                code,
                "{error}"
            );
        }
    }
}
