//! Subscribe to an iCalendar feed.
//!
//! Used for Moodle (calendar export URL), Outlook published calendars and any
//! other `.ics` endpoint. The parser lives in `helvyx_core::ics`.

use anyhow::{Context, Result};
use helvyx_core::lang::tr;

use chrono_tz::Tz;
use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use serde::Deserialize;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use super::{Fetched, IncomingItem, SourceFetcher};

#[derive(Deserialize)]
pub struct IcsCfg {
    pub url: String,
    #[serde(default)]
    pub category: Option<String>,
}

/// Error text without the URL (it carries the token).
pub(super) fn describe(e: &reqwest::Error) -> String {
    if e.is_redirect() {
        // Our policy's message is the source of the redirect error.
        let mut src: Option<&dyn std::error::Error> = std::error::Error::source(e);
        while let Some(inner) = src {
            if inner.source().is_none() {
                return inner.to_string();
            }
            src = inner.source();
        }
        return tr("redirect refused", "redirection refusée").into();
    }
    if e.is_timeout() {
        return tr("request timed out", "délai dépassé").into();
    }
    if e.is_connect() {
        // May be our resolver refusing a private address.
        let mut src: Option<&dyn std::error::Error> = std::error::Error::source(e);
        while let Some(inner) = src {
            if inner.to_string().contains("allow_private_ics") {
                return private_refused().into();
            }
            src = inner.source();
        }
        return tr("connection failed", "connexion impossible").into();
    }
    tr("network error", "erreur réseau").into()
}

/// Hard cap on a downloaded calendar (invariant: bounded downloads).
pub const MAX_ICS_BYTES: usize = 20_000_000;

/// `webcal://` and `webcals://` (Outlook, Apple) are plain HTTPS underneath.
pub fn fetch_url(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("webcal") || scheme.eq_ignore_ascii_case("webcals") =>
        {
            format!("https://{rest}")
        }
        _ => url.to_string(),
    }
}

/// Max redirects followed, always to the same host.
const MAX_REDIRECTS: usize = 3;

/// Private, loopback, link-local, CGNAT (Tailscale), ULA… — targets a
/// server-side fetch must not reach unless `allow_private_ics` is set.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || (a == 100 && (64..=127).contains(&b)) // CGNAT 100.64/10
                || (a == 192 && b == 0 && v4.octets()[2] == 0) // 192.0.0/24
                || (a == 198 && (18..=19).contains(&b)) // benchmarking
                || a >= 240 // reserved
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() {
                return true;
            }
            let seg = v6.segments();
            let embedded_v4 = || {
                let o = v6.octets();
                std::net::Ipv4Addr::new(o[12], o[13], o[14], o[15])
            };
            // ::ffff:a.b.c.d (mapped), ::a.b.c.d (deprecated compatible) and
            // NAT64 64:ff9b::/96 all reach an IPv4 target: judge that one.
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(IpAddr::V4(v4));
            }
            if seg[..6] == [0, 0, 0, 0, 0, 0] || seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return is_private_ip(IpAddr::V4(embedded_v4()));
            }
            let first = seg[0];
            v6.is_multicast()
                || (first & 0xfe00) == 0xfc00 // ULA fc00::/7
                || (first & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (first & 0xffc0) == 0xfec0 // old site-local fec0::/10
                || (first == 0x2001 && seg[1] == 0x0db8) // documentation
                // Tunnels to an IPv4 address that may be private.
                || first == 0x2002 // 6to4
                || (first == 0x2001 && seg[1] == 0) // Teredo
                || seg[..3] == [0x64, 0xff9b, 1] // local NAT64
        }
    }
}

/// Host names that only make sense on a local network.
pub fn is_private_hostname(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || !host.contains('.') {
        return true; // "localhost", "router", "nas"
    }
    [
        "localhost",
        "lan",
        "local",
        "internal",
        "home.arpa",
        "intranet",
        "corp",
    ]
    .iter()
    .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

/// Refuse a URL whose host is a private IP literal or a local name.
pub fn check_public_url(url: &reqwest::Url, allow_private: bool) -> Result<(), String> {
    if allow_private {
        return Ok(());
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if is_private_ip(IpAddr::V4(ip)) => Err(private_refused().into()),
        Some(url::Host::Ipv6(ip)) if is_private_ip(IpAddr::V6(ip)) => Err(private_refused().into()),
        Some(url::Host::Domain(d)) if is_private_hostname(d) => Err(private_refused().into()),
        None => Err(tr(
            "invalid address: missing domain name",
            "adresse invalide : nom de domaine manquant",
        )
        .into()),
        _ => Ok(()),
    }
}

pub fn private_refused() -> &'static str {
    tr(
        "local or private address refused (allow it with [sources] allow_private_ics = true)",
        "adresse locale ou privée refusée (autoriser avec [sources] allow_private_ics = true)",
    )
}

/// DNS resolver that drops private addresses, so a public name pointing to
/// 10.x / 127.x (DNS rebinding) cannot be used to reach the local network.
struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| !is_private_ip(a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(private_refused().into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Redirects: same host only (the token must never be sent elsewhere), no
/// downgrade from https, at most [`MAX_REDIRECTS`] hops.
fn redirect_policy(original: &reqwest::Url) -> reqwest::redirect::Policy {
    let host = original.host_str().unwrap_or_default().to_ascii_lowercase();
    let https = original.scheme() == "https";
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.error(tr("too many redirects", "trop de redirections"));
        }
        let next = attempt.url();
        if next.host_str().unwrap_or_default().to_ascii_lowercase() != host {
            return attempt.error(tr(
                "redirect to another site refused",
                "redirection vers un autre site refusée",
            ));
        }
        if https && next.scheme() != "https" {
            return attempt.error(tr(
                "redirect to http refused",
                "redirection vers http refusée",
            ));
        }
        attempt.follow()
    })
}

pub struct IcsFeed {
    cfg: IcsCfg,
    tz: Tz,
    allow_private: bool,
    /// Validators of the last download, sent back for a conditional GET.
    etag: Option<String>,
    last_modified: Option<String>,
}

impl IcsFeed {
    pub fn from_config(
        raw: &str,
        tz: Tz,
        allow_private: bool,
        etag: Option<String>,
        last_modified: Option<String>,
    ) -> Result<Self> {
        Ok(Self {
            cfg: serde_json::from_str(raw).context("parsing ics source config")?,
            tz,
            allow_private,
            etag,
            last_modified,
        })
    }
}

#[async_trait::async_trait]
impl SourceFetcher for IcsFeed {
    fn kind(&self) -> &'static str {
        "ics"
    }

    async fn fetch(&self) -> Result<Fetched> {
        let feed = Feed {
            label: tr("ICS feed", "flux ICS"),
            url: &self.cfg.url,
            allow_private: self.allow_private,
            etag: self.etag.as_deref(),
            last_modified: self.last_modified.as_deref(),
            timeout: Duration::from_secs(45),
            max_bytes: MAX_ICS_BYTES,
        };
        let Some(reply) = feed.download().await? else {
            return Ok(Fetched::default());
        };
        let body = String::from_utf8_lossy(&reply.bytes);
        // A login page answers 200 too: say so instead of reading zero events.
        if !body.to_ascii_uppercase().contains("BEGIN:VCALENDAR") {
            anyhow::bail!(tr(
                "invalid ICS feed: the response is not a calendar",
                "flux ICS invalide : la réponse n'est pas un calendrier",
            ));
        }
        Ok(Fetched {
            etag: reply.etag,
            last_modified: reply.last_modified,
            ..event_items(&body, self.tz, self.cfg.category.as_deref())
        })
    }
}

/// One conditional GET of a public feed (ICS, RSS).
pub(super) struct Feed<'a> {
    /// Names the feed in every error message: « flux ICS ».
    pub label: &'static str,
    pub url: &'a str,
    pub allow_private: bool,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
    pub timeout: Duration,
    pub max_bytes: usize,
}

pub(super) struct Reply {
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// Wait before the single retry of a transient failure.
const RETRY_DELAY: Duration = Duration::from_millis(500);

impl Feed<'_> {
    /// `None` when the server answered 304 Not Modified. The URL carries an
    /// access token: it is stripped from every error so it never reaches logs,
    /// `sources.last_error` or the API.
    pub async fn download(&self) -> Result<Option<Reply>> {
        let label = self.label;
        let url = reqwest::Url::parse(&fetch_url(self.url)).map_err(|_| {
            anyhow::anyhow!(tr!(
                "invalid address of the {label}",
                "adresse du {label} invalide"
            ))
        })?;
        let client = client(
            &url,
            self.allow_private,
            self.timeout,
            redirect_policy(&url),
        )?;
        let mut request = client.get(url);
        if let Some(etag) = self.etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(last_modified) = self.last_modified {
            request = request.header(IF_MODIFIED_SINCE, last_modified);
        }
        // A GET without a body can always be cloned.
        let first = match request.try_clone() {
            Some(r) => r.send().await,
            None => anyhow::bail!(tr!(
                "{label}: request failed",
                "{label} : requête impossible"
            )),
        };
        let transient = match &first {
            Ok(resp) => resp.status().is_server_error(),
            Err(e) => e.is_timeout(),
        };
        let sent = if transient {
            tokio::time::sleep(RETRY_DELAY).await;
            request.send().await
        } else {
            first
        };
        let resp = sent.map_err(|e| {
            anyhow::anyhow!(tr!(
                "{label} unreachable: {}",
                "{label} injoignable : {}",
                describe(&e)
            ))
        })?;
        let status = resp.status();
        if status == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        if !status.is_success() {
            anyhow::bail!(tr!(
                "the {label} responded {status}",
                "le {label} a répondu {status}"
            ));
        }
        let header = |name| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let etag = header(ETAG);
        let last_modified = header(LAST_MODIFIED);
        Ok(Some(Reply {
            bytes: read_bounded(resp, self.max_bytes, label).await?,
            etag,
            last_modified,
        }))
    }
}

/// HTTP client for a fetch to `url`: refuses private targets (also behind a
/// public name) unless allowed.
pub(super) fn client(
    url: &reqwest::Url,
    allow_private: bool,
    timeout: Duration,
    redirects: reqwest::redirect::Policy,
) -> Result<reqwest::Client> {
    check_public_url(url, allow_private).map_err(|e| anyhow::anyhow!(e))?;
    let mut builder = reqwest::Client::builder()
        .user_agent("Helvyx")
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .redirect(redirects);
    if !allow_private {
        builder = builder.dns_resolver(std::sync::Arc::new(PublicOnlyResolver));
    }
    builder.build().map_err(|e| {
        anyhow::Error::msg(tr!("HTTP client: {}", "client HTTP : {}", e.without_url()))
    })
}

/// The body, refused as soon as it passes `max` bytes (after decompression).
pub(super) async fn read_bounded(
    mut resp: reqwest::Response,
    max: usize,
    label: &str,
) -> Result<Vec<u8>> {
    let too_big = || {
        anyhow::anyhow!(tr!(
            "{label} too large (max {} MB)",
            "{label} trop volumineux (max {} Mo)",
            max / 1_000_000
        ))
    };
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_big());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!(tr!(
                "{label} unreachable: request timed out",
                "{label} injoignable : délai dépassé"
            ))
        } else {
            let err = e.without_url();
            anyhow::anyhow!(tr!(
                "cannot read {label}: {err}",
                "lecture du {label} : {err}"
            ))
        }
    })? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > max {
            return Err(too_big());
        }
    }
    Ok(bytes)
}

/// Items of an iCalendar text (ICS feed, CalDAV answer), without validators.
pub(super) fn event_items(body: &str, tz: Tz, category: Option<&str>) -> Fetched {
    let parsed = helvyx_core::ics::parse(body, tz);
    // Without a UID an unreadable block may hide any event: nothing is removed then.
    let complete = parsed.rejected_without_uid == 0;
    let unreadable = parsed.rejected_uids.len() + parsed.rejected_without_uid;
    let keep = parsed
        .rejected_uids
        .iter()
        .chain(&parsed.protected_uids)
        .cloned()
        .collect();
    let mut out = Vec::with_capacity(parsed.events.len());
    // Cancelled events are left out: the engine then removes them like
    // any future event that vanished from the feed.
    for ev in parsed.events.into_iter().filter(|e| !e.cancelled) {
        let mut item = IncomingItem::new(ev.uid.clone(), "event", ev.title);
        item.body_md = ev.description;
        item.start_at = Some(ev.start);
        item.end_at = ev.end;
        item.all_day = ev.all_day;
        item.location = ev.location;
        item.event_uid = Some(ev.uid);
        // Never copy the feed URL into items: it is a secret.
        item.category = category.map(str::to_string);
        // Instants as RFC3339, date-only EXDATEs as YYYY-MM-DD (see recurrence::parse_exdates).
        let exdates: Vec<String> = ev
            .exdates
            .iter()
            .map(|d| d.to_rfc3339())
            .chain(
                ev.exdate_days
                    .iter()
                    .map(|d| d.format("%Y-%m-%d").to_string()),
            )
            .collect();
        item.raw = Some(
            serde_json::json!({
                "rrule": ev.rrule, "rrule_tz": ev.rrule_tz.map(|z| z.name()), "exdates": exdates,
                "rdates": ev.rdates.iter().map(|d| d.to_rfc3339()).collect::<Vec<_>>(),
                "has_rdate": ev.has_rdate
            })
            .to_string(),
        );
        out.push(item);
    }
    Fetched {
        items: Some(out),
        etag: None,
        last_modified: None,
        complete,
        keep,
        unreadable,
        skipped: Vec::new(),
        notice: None,
    }
}

/// Test server: answers connection N with `replies[N]` (the last one repeats)
/// and records every request. Shared by the source tests.
#[cfg(test)]
pub(crate) mod fake {
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    pub fn http(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    pub fn server(replies: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let Ok(mut stream) = stream else { return };
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .ok();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let want = head
                            .lines()
                            .filter_map(|l| l.split_once(':'))
                            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                            .and_then(|(_, v)| v.trim().parse().ok())
                            .unwrap_or(0);
                        if body.len() >= want {
                            break;
                        }
                    }
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => raw.extend_from_slice(&buf[..n]),
                    }
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&raw).to_string());
                let _ = stream.write_all(replies[n.min(replies.len() - 1)].as_bytes());
            }
        });
        (base, seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> reqwest::Url {
        reqwest::Url::parse(s).unwrap()
    }

    #[test]
    fn private_targets_are_refused() {
        for bad in [
            "https://127.0.0.1/x.ics",
            "https://10.1.2.3/x.ics",
            "https://172.20.0.1/x.ics",
            "https://10.0.0.51/x.ics",
            "https://169.254.169.254/latest",
            "https://100.100.1.1/x.ics",
            "https://[::1]/x.ics",
            "https://[fd12::1]/x.ics",
            "https://[fe80::1]/x.ics",
            "https://[::ffff:10.0.0.1]/x.ics",
            "https://[::10.0.0.1]/x.ics",
            "https://[64:ff9b::7f00:1]/x.ics",
            "https://[64:ff9b::c0a8:132]/x.ics",
            // 6to4, Teredo, local NAT64 and the old site-local range.
            "https://[2002:a00:1::]/x.ics",
            "https://[2001:0:808:808::1]/x.ics",
            "https://[64:ff9b:1::a00:1]/x.ics",
            "https://[fec0::1]/x.ics",
            "https://localhost/x.ics",
            "https://api.localhost/x.ics",
            "https://nas.lan/x.ics",
            "https://printer.local/x.ics",
            "https://srv.home.arpa/x.ics",
            "https://svc.internal/x.ics",
            "https://router/x.ics",
        ] {
            assert!(check_public_url(&url(bad), false).is_err(), "{bad}");
            assert!(
                check_public_url(&url(bad), true).is_ok(),
                "{bad} with allow"
            );
        }
        for good in [
            "https://moodle.example.ch/x",
            "https://8.8.8.8/x",
            "https://[2606:4700::1111]/x",
            "https://[2001:4860:4860::8888]/x",
            "https://[64:ff9b::808:808]/x",
        ] {
            assert!(check_public_url(&url(good), false).is_ok(), "{good}");
        }
    }

    #[test]
    fn webcal_addresses_become_https() {
        for raw in [
            "webcal://o.ex.ch/a.ics?t=1",
            "webcals://o.ex.ch/a.ics?t=1",
            "WebCal://o.ex.ch/a.ics?t=1",
            "https://o.ex.ch/a.ics?t=1",
        ] {
            assert_eq!(fetch_url(raw), "https://o.ex.ch/a.ics?t=1");
        }
        assert_eq!(fetch_url("http://o.ex.ch/a"), "http://o.ex.ch/a");
    }

    const CAL: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:u1\r\nSUMMARY:Cours\r\n\
        DTSTART:20990501T080000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    async fn fetch(base: &str) -> Result<Fetched> {
        let cfg = serde_json::json!({ "url": format!("{base}/a.ics?token=SECRET") }).to_string();
        IcsFeed::from_config(&cfg, chrono_tz::UTC, true, None, None)?
            .fetch()
            .await
    }

    #[tokio::test]
    async fn a_server_error_is_retried_once_only() {
        let busy = fake::http("503 Service Unavailable", "");
        let (base, seen) = fake::server(vec![busy.clone(), fake::http("200 OK", CAL)]);
        assert_eq!(fetch(&base).await.unwrap().items.unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap().len(), 2);

        let (base, seen) = fake::server(vec![busy]);
        let error = fetch(&base).await.unwrap_err().to_string();
        assert!(error.contains("responded 503"), "{error}");
        assert_eq!(seen.lock().unwrap().len(), 2);

        let (base, seen) = fake::server(vec![fake::http("404 Not Found", "")]);
        assert!(fetch(&base).await.is_err());
        assert_eq!(seen.lock().unwrap().len(), 1, "a 404 is not transient");
    }

    #[tokio::test]
    async fn a_web_page_is_not_an_empty_calendar() {
        let (base, _) = fake::server(vec![fake::http("200 OK", "<html>Connexion</html>")]);
        let error = fetch(&base).await.unwrap_err().to_string();
        assert_eq!(helvyx_core::syncerr::explain("ics", &error).code, "bad_ics");
    }
}
