use anyhow::Result;
use chrono::{DateTime, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use helvyx_core::config::{Config, NotificationSettings, NotificationsConfig, parse_hhmm};
use helvyx_core::lang::tr;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// Network budget for one ntfy publish. Invariant: no call without timeout.
const NTFY_TIMEOUT: Duration = Duration::from_secs(10);
const DESKTOP_TIMEOUT: Duration = Duration::from_secs(5);

/// ntfy action button. Serialized in ntfy's JSON publish format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Action {
    /// Open a URL on the phone/PC.
    View {
        label: String,
        url: String,
        #[serde(default)]
        clear: bool,
    },
    /// Background HTTP request from the phone (POST with a JSON body).
    Http {
        label: String,
        url: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        clear: bool,
    },
}

impl Action {
    fn to_ntfy(&self) -> Value {
        match self {
            Action::View { label, url, clear } => {
                json!({ "action": "view", "label": label, "url": url, "clear": clear })
            }
            Action::Http {
                label,
                url,
                body,
                clear,
            } => json!({
                "action": "http",
                "label": label,
                "url": url,
                "method": "POST",
                "headers": { "Content-Type": "application/json" },
                "body": body,
                "clear": clear,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notice {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub click: Option<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
}

fn default_priority() -> i32 {
    3
}

impl Notice {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            priority: 3,
            tags: Vec::new(),
            click: None,
            actions: Vec::new(),
        }
    }

    /// ntfy priority, clamped to 1 (min) ..= 5 (urgent).
    pub fn priority(mut self, p: i32) -> Self {
        self.priority = p.clamp(1, 5);
        self
    }

    pub fn tag(mut self, t: impl Into<String>) -> Self {
        self.tags.push(t.into());
        self
    }

    pub fn click(mut self, url: impl Into<String>) -> Self {
        self.click = Some(url.into());
        self
    }

    /// ntfy shows at most 3 buttons; extra ones are dropped.
    pub fn action(mut self, a: Action) -> Self {
        if self.actions.len() < 3 {
            self.actions.push(a);
        }
        self
    }

    /// JSON body for ntfy's "publish as JSON" endpoint. JSON keeps accents
    /// and emoji intact, which plain HTTP headers do not guarantee.
    pub fn ntfy_payload(&self, topic: &str) -> Value {
        let mut v = json!({
            "topic": topic,
            "title": clean_line(&self.title, 200),
            "message": clean_text(&self.body, 3500),
            "priority": self.priority.clamp(1, 5),
        });
        if !self.tags.is_empty() {
            v["tags"] = json!(self.tags);
        }
        if let Some(click) = &self.click {
            v["click"] = json!(click);
        }
        if !self.actions.is_empty() {
            v["actions"] = Value::Array(self.actions.iter().map(Action::to_ntfy).collect());
        }
        v
    }
}

/// Which channels accepted a notice.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Delivery {
    pub channels: Vec<&'static str>,
    pub errors: Vec<String>,
}

impl Delivery {
    /// True when the ntfy channel was tried and failed (its error entries
    /// start with "ntfy"). `send` still returns `Ok` if another channel
    /// worked, so callers that need the phone push must check this.
    pub fn ntfy_failed(&self) -> bool {
        self.errors.iter().any(|e| e.starts_with("ntfy"))
    }
}

#[derive(Clone)]
pub struct Notifier {
    cfg: Arc<RwLock<NotificationsConfig>>,
    tz: Tz,
    client: reqwest::Client,
    /// Helvyx logo shown by the ntfy app; only set when the phone can reach it.
    icon: Option<String>,
}

/// Public URL of the Helvyx icon, or `None` when `base_url` is not HTTPS
/// (the default `http://127.0.0.1` is unreachable from a phone).
fn icon_url(base_url: &str) -> Option<String> {
    let base = base_url.trim().trim_end_matches('/');
    base.starts_with("https://")
        .then(|| format!("{base}/icon-192.png"))
}

impl Notifier {
    /// Uses the server's timezone (`TZ` or UTC). Prefer [`Notifier::from_config`].
    pub fn new(cfg: NotificationsConfig) -> Self {
        Self::with_timezone(cfg, "UTC")
    }

    /// Quiet hours and the digest follow `calendar.timezone`, not the host
    /// clock: an LXC container often runs in UTC.
    pub fn from_config(cfg: &Config) -> Self {
        let mut n = Self::with_timezone(cfg.notifications.clone(), &cfg.calendar.timezone);
        n.icon = icon_url(&cfg.server.base_url);
        n
    }

    pub fn with_timezone(cfg: NotificationsConfig, timezone: &str) -> Self {
        let tz = timezone.parse::<Tz>().unwrap_or_else(|_| {
            tracing::warn!("unknown timezone {timezone:?}, using UTC for notifications");
            Tz::UTC
        });
        let client = reqwest::Client::builder()
            .timeout(NTFY_TIMEOUT)
            .connect_timeout(Duration::from_secs(5))
            .user_agent(format!("helvyx/{}", helvyx_core::app_version()))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            cfg: Arc::new(RwLock::new(cfg)),
            tz,
            client,
            icon: None,
        }
    }

    pub fn timezone(&self) -> Tz {
        self.tz
    }

    /// Snapshot of the current (runtime-adjusted) configuration.
    pub fn config(&self) -> NotificationsConfig {
        self.cfg.read().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn settings(&self) -> NotificationSettings {
        NotificationSettings::from_config(&self.config())
    }

    /// Apply new runtime settings to every clone of this notifier.
    pub fn apply_settings(&self, settings: &NotificationSettings) {
        if let Ok(mut c) = self.cfg.write() {
            settings.apply_to(&mut c);
        }
    }

    pub fn ntfy_configured(&self) -> bool {
        let c = self.config();
        c.ntfy_enabled && !c.ntfy_topic.trim().is_empty()
    }

    pub fn ntfy_token_set(&self) -> bool {
        !self.config().ntfy_token.trim().is_empty()
    }

    /// Local wall-clock time in the configured timezone.
    pub fn local_now(&self) -> DateTime<Tz> {
        Utc::now().with_timezone(&self.tz)
    }

    /// True inside the configured quiet window. The dispatcher keeps rows
    /// pending during the window and sends them when it closes.
    pub fn quiet(&self) -> bool {
        self.quiet_at(Utc::now())
    }

    pub fn quiet_at(&self, now: DateTime<Utc>) -> bool {
        let c = self.config();
        let local = now.with_timezone(&self.tz);
        in_quiet_window(local.time(), &c.quiet_start, &c.quiet_end)
    }

    /// Send on every enabled channel. Never checks quiet hours: the caller
    /// (dispatcher) decides when. Succeeds if at least one channel delivered.
    pub async fn send(&self, n: &Notice) -> Result<Delivery> {
        let cfg = self.config();
        let mut attempted = false;
        let mut out = Delivery::default();
        if cfg.desktop {
            attempted = true;
            match self.desktop(n).await {
                Ok(()) => out.channels.push("desktop"),
                Err(e) => {
                    tracing::warn!("desktop notification failed: {e}");
                    out.errors.push(tr!("desktop: {e}", "bureau : {e}"));
                }
            }
        }
        if cfg.ntfy_enabled && !cfg.ntfy_topic.trim().is_empty() {
            attempted = true;
            match self.ntfy(&cfg, n).await {
                Ok(()) => out.channels.push("ntfy"),
                Err(e) => {
                    tracing::warn!("ntfy notification failed: {e}");
                    out.errors.push(tr!("ntfy: {e}", "ntfy : {e}"));
                }
            }
        }
        if !out.channels.is_empty() {
            return Ok(out);
        }
        if !attempted {
            anyhow::bail!(tr(
                "no notification channel is configured",
                "aucun canal de notification n'est configuré",
            ));
        }
        anyhow::bail!(tr!(
            "all notification channels failed: {}",
            "échec de tous les canaux de notification : {}",
            out.errors.join(", ")
        ))
    }

    async fn desktop(&self, n: &Notice) -> Result<()> {
        let urgency = match n.priority {
            1 | 2 => "low",
            4 | 5 => "critical",
            _ => "normal",
        };
        let mut cmd = tokio::process::Command::new("notify-send");
        cmd.arg("-a")
            .arg("helvyx")
            .arg("-u")
            .arg(urgency)
            .arg(clean_line(&n.title, 200))
            .arg(clean_text(&n.body, 1000))
            .kill_on_drop(true);
        let status = tokio::time::timeout(DESKTOP_TIMEOUT, cmd.status())
            .await
            .map_err(|_| anyhow::anyhow!("notify-send timed out"))??;
        if !status.success() {
            anyhow::bail!("notify-send exited with {status}");
        }
        Ok(())
    }

    async fn ntfy(&self, cfg: &NotificationsConfig, n: &Notice) -> Result<()> {
        // Publish as JSON to the server root; the topic is in the body.
        let url = cfg.ntfy_url.trim().trim_end_matches('/').to_string();
        let mut payload = n.ntfy_payload(cfg.ntfy_topic.trim());
        if let Some(icon) = &self.icon {
            payload["icon"] = json!(icon);
        }
        let mut req = self.client.post(&url).json(&payload);
        let token = cfg.ntfy_token.trim();
        if !token.is_empty() {
            // Never logged: reqwest marks Authorization as sensitive.
            req = req.bearer_auth(token);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| anyhow::anyhow!(describe_reqwest(&e)))?;
        let status = resp.status();
        if !status.is_success() {
            let hint = match status.as_u16() {
                401 | 403 => tr(
                    " (ntfy token refused or missing)",
                    " (jeton ntfy refusé ou manquant)",
                ),
                429 => tr(" (ntfy rate limit)", " (limite de débit ntfy)"),
                _ => "",
            };
            anyhow::bail!(tr!(
                "the ntfy server responded {status}{hint}",
                "le serveur ntfy a répondu {status}{hint}"
            ));
        }
        Ok(())
    }
}

/// Short, secret-free description of a network error (no URL, no headers).
fn describe_reqwest(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        tr("request timed out", "délai dépassé").into()
    } else if e.is_connect() {
        tr("connection failed", "connexion impossible").into()
    } else {
        tr("network error", "erreur réseau").into()
    }
}

pub fn in_quiet_window(t: NaiveTime, start: &str, end: &str) -> bool {
    let Some(start) = parse_hhmm(start) else {
        return false;
    };
    let Some(end) = parse_hhmm(end) else {
        return false;
    };
    let t = NaiveTime::from_hms_opt(t.hour(), t.minute(), 0).unwrap_or_default();
    if start == end {
        false
    } else if start < end {
        t >= start && t < end
    } else {
        t >= start || t < end
    }
}

/// Convert a local wall-clock moment to UTC, picking the earliest valid
/// instant around DST gaps.
pub fn local_to_utc(tz: Tz, naive: chrono::NaiveDateTime) -> Option<DateTime<Utc>> {
    tz.from_local_datetime(&naive)
        .earliest()
        .map(|d| d.with_timezone(&Utc))
}

fn clean_line(s: &str, max: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect()
}

/// Makes calendar or task text safe for the public ntfy topic. Drops lines
/// that mention a meeting ID, passcode, password or secret code, and
/// separator lines of underscores; removes links (http, https, webcal, www.)
/// and e-mail addresses; collapses blank lines; caps at `max_chars` characters.
pub fn public_text(raw: &str, max_chars: usize) -> String {
    const SECRET_MARKERS: [&str; 14] = [
        "meeting id",
        "meeting code",
        "passcode",
        "pass code",
        "password",
        "mot de passe",
        "mdp",
        "code secret",
        "code d'accès",
        "code de réunion",
        "code de la réunion",
        "id de réunion",
        "id de la réunion",
        "identifiant de réunion",
    ];
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let lower = line.to_lowercase().replace('\u{2019}', "'");
        let trimmed = line.trim();
        if trimmed.chars().count() >= 3 && trimmed.chars().all(|c| c == '_') {
            continue;
        }
        if SECRET_MARKERS.iter().any(|m| lower.contains(m)) {
            continue;
        }
        let kept: Vec<&str> = line
            .split_whitespace()
            .filter(|t| !is_link_or_email(t))
            .collect();
        let text = kept.join(" ");
        if text.is_empty() && lines.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        lines.push(text);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n").chars().take(max_chars).collect()
}

fn is_link_or_email(token: &str) -> bool {
    let core = token.trim_matches(|c: char| "<>()[]{}\"'`,;".contains(c));
    let lower = core.to_lowercase();
    if lower.contains("://") || lower.starts_with("www.") || lower.starts_with("webcal:") {
        return true;
    }
    match core.split_once('@') {
        Some((local, domain)) => !local.is_empty() && domain.contains('.'),
        None => false,
    }
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(max)
        .collect()
}

#[cfg(test)]
mod public_text_tests {
    use super::public_text;

    #[test]
    fn strips_links_emails_and_separators() {
        let raw = "Salle B12\nhttps://teams.microsoft.com/l/meetup-join/x\nRejoindre: <www.example.ch/a>\nprof@ecole.ch\n________________________________________\nWebcal://x.test/a.ics";
        assert_eq!(public_text(raw, 500), "Salle B12\n\nRejoindre:");
    }

    #[test]
    fn drops_lines_with_meeting_ids_and_passcodes_fr_and_en() {
        let raw = "Ordre du jour\nID de réunion : 123 456 789\nCode secret: 4242\nMeeting ID: 987\nPasscode: abc\nMot de passe : x\nCode d’accès : 9\nFin";
        assert_eq!(public_text(raw, 500), "Ordre du jour\nFin");
    }

    #[test]
    fn collapses_blank_lines_and_caps_on_char_boundary() {
        assert_eq!(public_text("\n\na\n\n\n\nb\n\n", 500), "a\n\nb");
        let long = "é".repeat(600);
        let capped = public_text(&long, 500);
        assert_eq!(capped.chars().count(), 500);
        assert!(capped.chars().all(|c| c == 'é'));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    /// One-shot fake ntfy: returns (headers lowercased, body).
    pub(crate) fn fake_ntfy(
        status: &'static str,
    ) -> (String, std::thread::JoinHandle<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                head.push_str(&line);
            }
            let mut body = vec![0u8; len];
            reader.read_exact(&mut body).unwrap();
            let reply =
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(reply.as_bytes()).unwrap();
            (head.to_ascii_lowercase(), String::from_utf8(body).unwrap())
        });
        (format!("http://{address}"), server)
    }

    fn cfg_for(url: String) -> NotificationsConfig {
        NotificationsConfig {
            desktop: false,
            ntfy_url: url,
            ntfy_topic: "helvyx-test-topic".into(),
            quiet_start: String::new(),
            quiet_end: String::new(),
            ..Default::default()
        }
    }

    #[test]
    fn quiet_window_wraps_midnight() {
        assert!(in_quiet_window(t(23, 0), "22:00", "07:00"));
        assert!(in_quiet_window(t(3, 0), "22:00", "07:00"));
        assert!(!in_quiet_window(t(12, 0), "22:00", "07:00"));
        assert!(!in_quiet_window(t(7, 0), "22:00", "07:00"));
    }

    #[test]
    fn quiet_window_same_day() {
        assert!(in_quiet_window(t(9, 0), "08:00", "17:00"));
        assert!(!in_quiet_window(t(18, 0), "08:00", "17:00"));
    }

    #[test]
    fn bad_or_equal_times_never_mute() {
        assert!(!in_quiet_window(t(3, 0), "", ""));
        assert!(!in_quiet_window(t(3, 0), "nope", "07:00"));
        assert!(!in_quiet_window(t(3, 0), "07:00", "07:00"));
    }

    #[test]
    fn quiet_hours_follow_configured_timezone_not_utc() {
        let cfg = NotificationsConfig {
            quiet_start: "22:00".into(),
            quiet_end: "07:00".into(),
            ..Default::default()
        };
        let n = Notifier::with_timezone(cfg, "Europe/Zurich");
        // 21:30 UTC in winter = 22:30 in Zurich.
        let now = Utc.with_ymd_and_hms(2026, 11, 25, 21, 30, 0).unwrap();
        assert!(n.quiet_at(now));
        let noon = Utc.with_ymd_and_hms(2026, 11, 25, 11, 0, 0).unwrap();
        assert!(!n.quiet_at(noon));
    }

    #[test]
    fn icon_only_for_https_base_url() {
        assert_eq!(
            icon_url("https://helvyx.example.ts.net/").as_deref(),
            Some("https://helvyx.example.ts.net/icon-192.png")
        );
        assert_eq!(icon_url("http://127.0.0.1:8787"), None);
        assert_eq!(icon_url(""), None);
    }

    #[test]
    fn payload_keeps_accents_and_clamps_priority() {
        let n = Notice::new("Échéance dépassée \u{7}", "Ligne 1\nLigne 2")
            .priority(9)
            .tag("rotating_light")
            .click("https://h.test/?task=3")
            .action(Action::View {
                label: "Open".into(),
                url: "https://h.test/?task=3".into(),
                clear: true,
            });
        let p = n.ntfy_payload("topic");
        assert_eq!(p["title"], "Échéance dépassée  ");
        assert_eq!(p["message"], "Ligne 1\nLigne 2");
        assert_eq!(p["priority"], 5);
        assert_eq!(p["tags"][0], "rotating_light");
        assert_eq!(p["actions"][0]["action"], "view");
        assert_eq!(p["actions"][0]["label"], "Open");
    }

    #[test]
    fn at_most_three_actions() {
        let a = Action::View {
            label: "x".into(),
            url: "u".into(),
            clear: false,
        };
        let n = Notice::new("t", "b")
            .action(a.clone())
            .action(a.clone())
            .action(a.clone())
            .action(a);
        assert_eq!(n.actions.len(), 3);
    }

    #[tokio::test]
    async fn ntfy_publish_is_json_with_bearer_token() {
        let (url, server) = fake_ntfy("200 OK");
        let mut cfg = cfg_for(url);
        cfg.ntfy_token = "tk_secret".into();
        let notice = Notice::new("Échéance dépassée", "À traiter dans Helvyx.")
            .priority(5)
            .click("https://helvyx.example.test/?task=1")
            .action(Action::Http {
                label: "Done".into(),
                url: "https://helvyx.example.test/api/notifications/action".into(),
                body: r#"{"token":"abc"}"#.into(),
                clear: true,
            });
        let delivery = Notifier::new(cfg).send(&notice).await.unwrap();
        assert_eq!(delivery.channels, vec!["ntfy"]);

        let (head, body) = server.join().unwrap();
        assert!(head.starts_with("post / "));
        assert!(head.contains("authorization: bearer tk_secret"));
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["topic"], "helvyx-test-topic");
        assert_eq!(v["title"], "Échéance dépassée");
        assert_eq!(v["priority"], 5);
        assert_eq!(v["click"], "https://helvyx.example.test/?task=1");
        assert_eq!(v["actions"][0]["action"], "http");
        assert_eq!(v["actions"][0]["method"], "POST");
    }

    #[tokio::test]
    async fn ntfy_rejection_is_an_error_without_secrets() {
        let (url, server) = fake_ntfy("403 Forbidden");
        let mut cfg = cfg_for(url);
        cfg.ntfy_token = "tk_secret".into();
        let err = Notifier::new(cfg)
            .send(&Notice::new("t", "b"))
            .await
            .unwrap_err()
            .to_string();
        server.join().unwrap();
        assert!(err.contains("403"));
        assert!(err.contains("token"));
        assert!(!err.contains("tk_secret"));
    }

    #[tokio::test]
    async fn disabled_ntfy_counts_as_no_channel() {
        let mut cfg = cfg_for("http://127.0.0.1:9".into());
        cfg.ntfy_enabled = false;
        let n = Notifier::new(cfg);
        assert!(!n.ntfy_configured());
        assert!(n.send(&Notice::new("t", "b")).await.is_err());
    }

    #[tokio::test]
    async fn sending_fails_when_no_notification_channel_is_configured() {
        let cfg = NotificationsConfig {
            desktop: false,
            ntfy_topic: String::new(),
            ..Default::default()
        };
        let result = Notifier::new(cfg)
            .send(&Notice::new("Test", "Message"))
            .await;
        assert!(result.is_err());
    }

    #[test]
    fn ntfy_failure_is_visible_in_a_partial_delivery() {
        let partial = Delivery {
            channels: vec!["desktop"],
            errors: vec!["ntfy : délai dépassé".into()],
        };
        assert!(partial.ntfy_failed());
        let desktop_failed = Delivery {
            channels: vec!["ntfy"],
            errors: vec!["bureau : notify-send".into()],
        };
        assert!(!desktop_failed.ntfy_failed());
        assert!(!Delivery::default().ntfy_failed());
    }

    #[test]
    fn runtime_settings_reach_every_clone() {
        let n = Notifier::new(NotificationsConfig::default());
        let clone = n.clone();
        let mut s = n.settings();
        s.digest_time = "06:15".into();
        n.apply_settings(&s);
        assert_eq!(clone.config().digest_time, "06:15");
    }
}
