use crate::lang::tr;
use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, fchown};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "helvyx";
pub const DEFAULT_PORT: u16 = 8787;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    #[serde(default)]
    pub lang: crate::lang::Lang,
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub paths: PathsConfig,
    pub notifications: NotificationsConfig,
    pub sync: SyncConfig,
    pub calendar: CalendarConfig,
    pub sources: SourcesConfig,
    pub enrichment: EnrichmentConfig,
    pub update: UpdateConfig,
    pub cleanup: crate::cleanup::CleanupSettings,
    /// Android app (TWA) that may open this hub full screen. Optional: empty = no assetlinks.
    pub android: AndroidConfig,
    /// Where each secret was found at load time. Never written to config.toml.
    #[serde(skip)]
    pub secret_sources: SecretSources,
}

/// Where a secret value comes from, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecretSource {
    /// No value at all.
    #[default]
    Missing,
    /// Process environment (systemd `EnvironmentFile`).
    Env,
    /// A file in the secrets directory next to config.toml.
    File,
    /// Still in config.toml (legacy, still honoured).
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SecretSources {
    pub ntfy_token: SecretSource,
    pub calendar_token: SecretSource,
    pub database_url: SecretSource,
}

/// Where the automatic update writes its last result. The file lives in a
/// root-owned directory (`scripts/self-update.sh`): the hub only reads it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub status_file: PathBuf,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            status_file: PathBuf::from("/var/lib/helvyx-update/status.json"),
        }
    }
}

/// Digital Asset Links for the Android wrapper (TWA). Both fields empty = the
/// `/.well-known/assetlinks.json` route answers `[]`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AndroidConfig {
    /// Application id of the APK, for example `ch.helvyx.app`.
    pub package_name: String,
    /// SHA-256 fingerprints of the signing certificates, `AA:BB:…` (32 bytes).
    pub sha256_cert_fingerprints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SourcesConfig {
    /// Folders the web UI may add as "local" sources (the folder itself or
    /// any sub-folder). Empty = adding folders from the web UI is disabled.
    /// The CLI (`helvyx source add-local`) is not restricted.
    pub local_roots: Vec<PathBuf>,
    /// Allow ICS feeds on loopback / private / Tailscale addresses and local
    /// names (`*.lan`, `*.local`…). Off by default: blocks SSRF from the UI.
    pub allow_private_ics: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub bind: String,
    pub port: u16,
    /// Public base URL, used in links and calendar feeds.
    pub base_url: String,
    /// Set true when served over HTTPS (WireGuard + Caddy, or a tunnel).
    pub secure_cookies: bool,
    pub session_hours: i64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port: DEFAULT_PORT,
            base_url: format!("http://127.0.0.1:{DEFAULT_PORT}"),
            secure_cookies: false,
            session_hours: 24 * 30,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DatabaseConfig {
    /// `postgres://user:password@host/base`. A secret: `HELVYX_DATABASE_URL` or `secrets/database.env`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// SQLite file of the versions before PostgreSQL; defaults to <data_dir>/helvyx.db.
    /// Only read, to refuse starting empty beside data that was not imported yet.
    pub path: Option<PathBuf>,
}

impl std::fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatabaseConfig")
            .field("url", &redacted(&self.url))
            .field("path", &self.path)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PathsConfig {
    pub data_dir: PathBuf,
}

impl Default for PathsConfig {
    fn default() -> Self {
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            data_dir: base.join(APP_NAME),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsConfig {
    pub desktop: bool,
    pub ntfy_url: String,
    pub ntfy_topic: String,
    pub ntfy_token: String,
    /// "HH:MM" local time; no notifications inside the quiet window.
    pub quiet_start: String,
    pub quiet_end: String,
    /// Remind this many days before a due date, comma separated.
    pub lead_days: String,
    /// Master switch for ntfy pushes (the topic must also be set).
    pub ntfy_enabled: bool,
    /// Add "Terminer" / "Reporter d'un jour" buttons to task pushes. They use
    /// single-use tokens that travel through the ntfy server.
    pub ntfy_actions: bool,
    /// One grouped morning notification with today's deadlines.
    pub digest_enabled: bool,
    /// "HH:MM" local time of the daily digest.
    pub digest_time: String,
    /// Hour (0-23, local) of the all-day morning reminder (07:00 by default).
    pub morning_hour: i64,
    #[serde(flatten)]
    pub kinds: KindSettings,
}

/// What tasks and events do not share: reminders and place in the digest.
/// Settings saved before these existed read as the defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KindSettings {
    pub tasks_enabled: bool,
    /// Minutes before the hour of a task that has one (`lead_days` counts the days).
    pub task_lead_minutes: Vec<i64>,
    /// Reminders of « Très importante » tasks go out during the quiet hours too.
    pub tasks_pierce_quiet: bool,
    pub digest_tasks: bool,
    pub events_enabled: bool,
    /// Minutes before an event that has hours, unless it has its own reminders.
    pub event_lead_minutes: Vec<i64>,
    /// Days before a whole-day event, at `morning_hour`. 0 is the day itself.
    pub event_all_day_lead_days: Vec<i64>,
    pub digest_events: bool,
}

/// The flattened settings of config.toml, read on their own: only to find the line of a fault ([`Config::read`]).
#[derive(Deserialize)]
struct FlattenedSettings {
    #[serde(rename = "notifications")]
    _notifications: Option<KindSettings>,
}

impl Default for KindSettings {
    fn default() -> Self {
        Self {
            tasks_enabled: true,
            task_lead_minutes: vec![30],
            tasks_pierce_quiet: false,
            digest_tasks: true,
            events_enabled: true,
            event_lead_minutes: vec![30],
            event_all_day_lead_days: vec![0],
            digest_events: true,
        }
    }
}

/// Reminders one item, or one setting, may have.
pub const MAX_REMINDERS: usize = 5;
/// Longest time before: 7 days, in minutes.
pub const MAX_REMINDER_MINUTES: i64 = 10_080;

/// Longest first, each once.
pub fn sorted_leads(mut leads: Vec<i64>) -> Vec<i64> {
    leads.sort_unstable_by(|a, b| b.cmp(a));
    leads.dedup();
    leads
}

/// A secret never shows in Debug output (logs, panics, test failures).
/// A new file beside `path`, then renamed over it. Keeps the owner and the group's access.
fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let old = fs::metadata(path).ok();
    let new = path.with_extension(format!("toml.{}", random_hex(6)));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    let done = (|| {
        file.write_all(text.as_bytes())?;
        if let Some(old) = old {
            fchown(&file, Some(old.uid()), Some(old.gid()))?;
            file.set_permissions(fs::Permissions::from_mode(old.mode() & 0o770))?;
        }
        file.sync_all()?;
        fs::rename(&new, path)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

fn close_to_others(path: &Path) -> std::io::Result<()> {
    let mode = fs::metadata(path)?.mode();
    if mode & 0o007 != 0 {
        // Only the owner may do it; a hub that can only write the file still saves.
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o770));
    }
    Ok(())
}

fn redacted(value: &str) -> &'static str {
    if value.trim().is_empty() {
        tr("<empty>", "<vide>")
    } else {
        tr("<hidden>", "<masqué>")
    }
}

impl std::fmt::Debug for NotificationsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotificationsConfig")
            .field("desktop", &self.desktop)
            .field("ntfy_url", &self.ntfy_url)
            .field("ntfy_topic", &self.ntfy_topic)
            .field("ntfy_token", &redacted(&self.ntfy_token))
            .field("quiet_start", &self.quiet_start)
            .field("quiet_end", &self.quiet_end)
            .field("lead_days", &self.lead_days)
            .field("ntfy_enabled", &self.ntfy_enabled)
            .field("ntfy_actions", &self.ntfy_actions)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_time", &self.digest_time)
            .field("morning_hour", &self.morning_hour)
            .field("kinds", &self.kinds)
            .finish()
    }
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            morning_hour: 7,
            desktop: true,
            ntfy_url: "https://ntfy.sh".into(),
            ntfy_topic: String::new(),
            ntfy_token: String::new(),
            quiet_start: "22:30".into(),
            quiet_end: "07:00".into(),
            lead_days: "7,3,1".into(),
            ntfy_enabled: true,
            ntfy_actions: true,
            digest_enabled: true,
            digest_time: "07:30".into(),
            kinds: KindSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncConfig {
    /// Default full refresh cadence in minutes (15 min to 7 days). The `sync`
    /// setting (PUT /api/sync/settings) overrides it.
    pub interval_minutes: i64,
    pub run_on_start: bool,
    /// Hard timeout per source, seconds.
    pub source_timeout_secs: u64,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            interval_minutes: 15,
            run_on_start: true,
            source_timeout_secs: 180,
        }
    }
}

/// Bounds of the sync cadence, in minutes.
pub const SYNC_INTERVAL_MIN: i64 = 15;
pub const SYNC_INTERVAL_MAX: i64 = 7 * 24 * 60;

pub fn clamp_sync_interval(minutes: i64) -> i64 {
    minutes.clamp(SYNC_INTERVAL_MIN, SYNC_INTERVAL_MAX)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    pub timezone: String,
    /// Secret used in the read-only ICS feed URL.
    pub token: String,
}

impl std::fmt::Debug for CalendarConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarConfig")
            .field("timezone", &self.timezone)
            .field("token", &redacted(&self.token))
            .finish()
    }
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self {
            timezone: "Europe/Zurich".into(),
            token: String::new(),
        }
    }
}

/// Dossiers lus pour enrichir les descriptions de documents et d'événements.
/// Facultatifs (config.toml ou HELVYX_VAULT_PATH / HELVYX_SCHOOL_PATH) : sans eux,
/// Helvyx reste silencieux.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EnrichmentConfig {
    pub vault_path: Option<PathBuf>,
    pub school_path: Option<PathBuf>,
}

impl Config {
    pub fn config_path() -> PathBuf {
        if let Ok(p) = std::env::var("HELVYX_CONFIG") {
            return PathBuf::from(p);
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(APP_NAME)
            .join("config.toml")
    }

    pub fn load() -> Result<Self> {
        let path = Self::config_path();
        let stored = Self::read(&path)?;
        let exists = stored.is_some();
        let mut cfg = stored.unwrap_or_default();

        // Persist the file itself (generated token, new defaults) BEFORE
        // applying environment overrides. Environment is runtime-only: a dev
        // server started with HELVYX_PORT=8790 must never rewrite the real
        // config and move the systemd service to another port.
        let files = read_secret_files(&Self::secrets_dir());
        let calendar_elsewhere = secret_value("HELVYX_CALENDAR_TOKEN", &files.values).is_some();
        let mut needs_save = !exists;
        // A secrets file that exists but cannot be read is not "no token": the token may
        // be in it. Generating one here would give the calendar a second, unknown URL.
        for name in &files.broken {
            tracing::error!(
                "{}",
                tr!(
                    "secrets file unreadable, empty or without a value: {name} (no value shown)",
                    "fichier de secrets illisible, vide ou sans valeur : {name} (aucune valeur affichée)"
                )
            );
        }
        if files.broken.contains(&"calendar.env") {
            tracing::error!(
                "{}",
                tr!(
                    "no ICS token is created or written until calendar.env is fixed",
                    "aucun jeton ICS généré ni écrit tant que calendar.env n'est pas corrigé"
                )
            );
        } else if cfg.calendar.token.is_empty() && !calendar_elsewhere {
            cfg.calendar.token = random_hex(24);
            needs_save = true;
        }
        if needs_save {
            cfg.save(&path)?;
        }

        cfg.apply_env();
        cfg.apply_secrets(&files.values);
        Ok(cfg)
    }

    /// Directory of the secret files (`ntfy.env`, `calendar.env`, `database.env`): `HELVYX_SECRETS_DIR`,
    /// else `secrets/` next to config.toml (`/srv/helvyx/secrets` on the server).
    pub fn secrets_dir() -> PathBuf {
        if let Ok(p) = std::env::var("HELVYX_SECRETS_DIR") {
            return PathBuf::from(p);
        }
        Self::config_path()
            .parent()
            .map(|p| p.join("secrets"))
            .unwrap_or_else(|| PathBuf::from("secrets"))
    }

    /// Secrets come from the environment, then the secrets directory, then
    /// (legacy) config.toml. The values are never logged.
    fn apply_secrets(&mut self, files: &std::collections::HashMap<String, String>) {
        fn pick(
            key: &str,
            files: &std::collections::HashMap<String, String>,
            target: &mut String,
        ) -> SecretSource {
            if let Some(v) = std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
                *target = v;
                SecretSource::Env
            } else if let Some(v) = files.get(key) {
                *target = v.clone();
                SecretSource::File
            } else if !target.trim().is_empty() {
                SecretSource::Config
            } else {
                SecretSource::Missing
            }
        }
        self.secret_sources = SecretSources {
            ntfy_token: pick(
                "HELVYX_NTFY_TOKEN",
                files,
                &mut self.notifications.ntfy_token,
            ),
            calendar_token: pick("HELVYX_CALENDAR_TOKEN", files, &mut self.calendar.token),
            database_url: pick("HELVYX_DATABASE_URL", files, &mut self.database.url),
        };
    }

    /// One French line per secret still stored in config.toml. Never contains a value.
    pub fn secret_warnings(&self) -> Vec<String> {
        let dir = Self::secrets_dir();
        let mut out = Vec::new();
        for (name, source, file) in [
            (
                "notifications.ntfy_token",
                self.secret_sources.ntfy_token,
                "ntfy.env",
            ),
            (
                "calendar.token",
                self.secret_sources.calendar_token,
                "calendar.env",
            ),
            (
                "database.url",
                self.secret_sources.database_url,
                "database.env",
            ),
        ] {
            if source == SecretSource::Config {
                let target = dir.join(file);
                out.push(tr!("{name} is still in config.toml: move it to {} (see docs/exploitation/SERVER.md)", "{name} est encore dans config.toml : déplace-le dans {} (voir docs/exploitation/SERVER.md)", target.display()));
            }
        }
        out
    }

    fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("HELVYX_BIND") {
            self.server.bind = v;
        }
        if let Some(v) = std::env::var("HELVYX_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            self.server.port = v;
        }
        if let Ok(v) = std::env::var("HELVYX_BASE_URL") {
            self.server.base_url = v;
        }
        if let Ok(v) = std::env::var("HELVYX_DATA_DIR") {
            self.paths.data_dir = PathBuf::from(v);
        }
        if let Ok(v) = std::env::var("HELVYX_NTFY_URL") {
            self.notifications.ntfy_url = v;
        }
        if let Ok(v) = std::env::var("HELVYX_NTFY_TOPIC") {
            self.notifications.ntfy_topic = v;
        }
        if let Ok(v) = std::env::var("HELVYX_SECURE_COOKIES") {
            self.server.secure_cookies = matches!(v.as_str(), "1" | "true" | "yes");
        }
        if let Ok(v) = std::env::var("HELVYX_VAULT_PATH") {
            self.enrichment.vault_path = (!v.is_empty()).then(|| PathBuf::from(v));
        }
        if let Ok(v) = std::env::var("HELVYX_SCHOOL_PATH") {
            self.enrichment.school_path = (!v.is_empty()).then(|| PathBuf::from(v));
        }
        if let Some(lang) = std::env::var("HELVYX_LANG")
            .ok()
            .and_then(|v| crate::lang::Lang::parse(&v))
        {
            self.lang = lang;
        }
    }

    /// The file as written, without the environment or `secrets/`. `None`: there is no file.
    /// Any other trouble is an error: whoever saves next must not take it for an empty config.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        toml::from_str(&text).map(Some).map_err(|e| {
            // A wrong value in a flattened setting is reported at its section, not at its line: read those
            // settings again without the flattening, which gives the line.
            let e = toml::from_str::<FlattenedSettings>(&text).err().unwrap_or(e);
            // Only the place: the TOML error quotes the line, and its message the value. Both may be a token.
            let path = path.display();
            let place = match e.span().and_then(|at| text.get(..at.start)) {
                Some(before) => {
                    let line = before.matches('\n').count() + 1;
                    tr!("{path}: line {line}", "{path} : la ligne {line}")
                }
                None => path.to_string(),
            };
            anyhow!(tr!(
                "{place} cannot be read (quote, bracket, or wrong kind of value). The text is not shown: it may hold a token",
                "{place} est illisible (guillemet, crochet ou mauvais type de valeur). Le texte n'est pas affiché : il peut contenir un jeton"
            ))
        })
    }

    /// Whole or not at all where the folder allows it. The file may hold the calendar token:
    /// it is closed to the other accounts of the machine.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)?;
        // A link stays a link: the file it points to is the one replaced.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        match replace_file(&path, &text) {
            // /srv/helvyx belongs to root: the hub may write config.toml, not create or rename beside it.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && path.exists() => {
                close_to_others(&path)?;
                fs::write(&path, text)?;
            }
            done => done?,
        }
        Ok(())
    }

    /// The old SQLite file (see [`DatabaseConfig::path`]).
    pub fn sqlite_path(&self) -> PathBuf {
        self.database
            .path
            .clone()
            .unwrap_or_else(|| self.paths.data_dir.join("helvyx.db"))
    }

    pub fn documents_dir(&self) -> PathBuf {
        self.paths.data_dir.join("documents")
    }

    pub fn blobs_dir(&self) -> PathBuf {
        self.paths.data_dir.join("blobs")
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.paths.data_dir,
            &self.documents_dir(),
            &self.blobs_dir(),
        ] {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Ok(())
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.server.bind, self.server.port)
    }
}

/// The notification settings that can be changed at runtime from the UI.
///
/// `config.toml` provides the defaults; changes made through the API are
/// stored in the `settings` table (key [`NotificationSettings::KEY`]) and
/// layered on top at startup. The ntfy URL, topic and token stay file-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationSettings {
    pub ntfy_enabled: bool,
    pub desktop: bool,
    pub quiet_start: String,
    pub quiet_end: String,
    pub lead_days: Vec<i64>,
    pub digest_enabled: bool,
    pub digest_time: String,
    pub ntfy_actions: bool,
    #[serde(default = "default_morning_hour")]
    pub morning_hour: i64,
    #[serde(flatten)]
    pub kinds: KindSettings,
}

fn default_morning_hour() -> i64 {
    7
}

/// A partial update, as sent by `PUT /api/notifications/settings`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationSettingsPatch {
    pub ntfy_enabled: Option<bool>,
    pub desktop: Option<bool>,
    pub quiet_start: Option<String>,
    pub quiet_end: Option<String>,
    pub lead_days: Option<Vec<i64>>,
    pub digest_enabled: Option<bool>,
    pub digest_time: Option<String>,
    pub ntfy_actions: Option<bool>,
    pub morning_hour: Option<i64>,
    pub tasks_enabled: Option<bool>,
    pub task_lead_minutes: Option<Vec<i64>>,
    pub tasks_pierce_quiet: Option<bool>,
    pub digest_tasks: Option<bool>,
    pub events_enabled: Option<bool>,
    pub event_lead_minutes: Option<Vec<i64>>,
    pub event_all_day_lead_days: Option<Vec<i64>>,
    pub digest_events: Option<bool>,
}

impl NotificationSettings {
    pub const KEY: &'static str = "notifications";

    pub fn from_config(cfg: &NotificationsConfig) -> Self {
        Self {
            ntfy_enabled: cfg.ntfy_enabled,
            desktop: cfg.desktop,
            quiet_start: cfg.quiet_start.trim().to_string(),
            quiet_end: cfg.quiet_end.trim().to_string(),
            lead_days: parse_lead_days(&cfg.lead_days),
            digest_enabled: cfg.digest_enabled,
            digest_time: cfg.digest_time.trim().to_string(),
            ntfy_actions: cfg.ntfy_actions,
            morning_hour: cfg.morning_hour,
            kinds: cfg.kinds.clone(),
        }
    }

    pub fn apply_to(&self, cfg: &mut NotificationsConfig) {
        cfg.ntfy_enabled = self.ntfy_enabled;
        cfg.desktop = self.desktop;
        cfg.quiet_start = self.quiet_start.clone();
        cfg.quiet_end = self.quiet_end.clone();
        cfg.lead_days = self
            .lead_days
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join(",");
        cfg.digest_enabled = self.digest_enabled;
        cfg.digest_time = self.digest_time.clone();
        cfg.ntfy_actions = self.ntfy_actions;
        cfg.morning_hour = self.morning_hour;
        cfg.kinds = self.kinds.clone();
    }

    /// Apply a patch and validate the result. Errors are French, user-facing.
    pub fn patched(&self, patch: NotificationSettingsPatch) -> Result<Self, String> {
        let mut next = self.clone();
        if let Some(v) = patch.ntfy_enabled {
            next.ntfy_enabled = v;
        }
        if let Some(v) = patch.desktop {
            next.desktop = v;
        }
        if let Some(v) = patch.quiet_start {
            next.quiet_start = v.trim().to_string();
        }
        if let Some(v) = patch.quiet_end {
            next.quiet_end = v.trim().to_string();
        }
        if let Some(v) = patch.lead_days {
            next.lead_days = sorted_leads(v);
        }
        if let Some(v) = patch.digest_enabled {
            next.digest_enabled = v;
        }
        if let Some(v) = patch.digest_time {
            next.digest_time = v.trim().to_string();
        }
        if let Some(v) = patch.ntfy_actions {
            next.ntfy_actions = v;
        }
        if let Some(v) = patch.morning_hour {
            next.morning_hour = v;
        }
        let kinds = &mut next.kinds;
        for (field, value) in [
            (&mut kinds.tasks_enabled, patch.tasks_enabled),
            (&mut kinds.tasks_pierce_quiet, patch.tasks_pierce_quiet),
            (&mut kinds.digest_tasks, patch.digest_tasks),
            (&mut kinds.events_enabled, patch.events_enabled),
            (&mut kinds.digest_events, patch.digest_events),
        ] {
            *field = value.unwrap_or(*field);
        }
        for (field, value) in [
            (&mut kinds.task_lead_minutes, patch.task_lead_minutes),
            (&mut kinds.event_lead_minutes, patch.event_lead_minutes),
            (
                &mut kinds.event_all_day_lead_days,
                patch.event_all_day_lead_days,
            ),
        ] {
            if let Some(v) = value {
                *field = sorted_leads(v);
            }
        }
        next.validate()?;
        Ok(next)
    }

    pub fn validate(&self) -> Result<(), String> {
        let quiet_empty = self.quiet_start.is_empty() && self.quiet_end.is_empty();
        if !quiet_empty {
            if parse_hhmm(&self.quiet_start).is_none() {
                return Err(tr(
                    "invalid quiet hours start (HH:MM format)",
                    "début des heures calmes invalide (format HH:MM)",
                )
                .into());
            }
            if parse_hhmm(&self.quiet_end).is_none() {
                return Err(tr(
                    "invalid quiet hours end (HH:MM format)",
                    "fin des heures calmes invalide (format HH:MM)",
                )
                .into());
            }
        }
        if parse_hhmm(&self.digest_time).is_none() {
            return Err(tr(
                "invalid daily digest time (HH:MM format)",
                "heure du résumé quotidien invalide (format HH:MM)",
            )
            .into());
        }
        if !(0..=23).contains(&self.morning_hour) {
            return Err(tr(
                "morning reminder hour: between 0 and 23",
                "heure du rappel du matin : entre 0 et 23",
            )
            .into());
        }
        if self.lead_days.len() > 10 {
            return Err(tr(
                "at most 10 reminders before a due date",
                "10 rappels au maximum avant une échéance",
            )
            .into());
        }
        if self.lead_days.iter().any(|d| !(0..=60).contains(d)) {
            return Err(tr(
                "reminders must be between 0 and 60 days before",
                "les rappels doivent être entre 0 et 60 jours avant",
            )
            .into());
        }
        let k = &self.kinds;
        // At its hour a task is late: that push exists already.
        for (leads, range, message) in [
            (
                &k.task_lead_minutes,
                1..=MAX_REMINDER_MINUTES,
                tr(
                    "task reminder: between 1 minute and 7 days before",
                    "rappel d'une tâche : entre 1 minute et 7 jours avant",
                ),
            ),
            (
                &k.event_lead_minutes,
                0..=MAX_REMINDER_MINUTES,
                tr(
                    "event reminder: between 0 minutes and 7 days before",
                    "rappel d'un événement : entre 0 minute et 7 jours avant",
                ),
            ),
            (
                &k.event_all_day_lead_days,
                0..=7,
                tr(
                    "all-day event reminder: between 0 and 7 days before",
                    "rappel d'une journée entière : entre 0 et 7 jours avant",
                ),
            ),
        ] {
            if leads.len() > MAX_REMINDERS {
                return Err(tr!(
                    "at most {MAX_REMINDERS} reminders",
                    "{MAX_REMINDERS} rappels au maximum"
                ));
            }
            if leads.iter().any(|m| !range.contains(m)) {
                return Err(message.into());
            }
        }
        Ok(())
    }
}

/// Parse "7, 3,1" into `[7, 3, 1]`, ignoring garbage.
pub fn parse_lead_days(raw: &str) -> Vec<i64> {
    raw.split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
}

/// Parse a strict-enough "HH:MM" (also accepts "7:00").
pub fn parse_hhmm(s: &str) -> Option<chrono::NaiveTime> {
    chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

/// A secret from the process environment or the secrets files (not config.toml).
fn secret_value(key: &str, files: &std::collections::HashMap<String, String>) -> Option<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| files.get(key).cloned())
}

/// Secrets read from the files: values, and the names of files that exist but
/// are unreadable, empty or hold no `KEY=VALUE` line.
#[derive(Default)]
struct SecretFiles {
    values: std::collections::HashMap<String, String>,
    broken: Vec<&'static str>,
}

/// Names of the secret files that exist but cannot be used (for `helvyx doctor`).
pub fn broken_secret_files() -> Vec<&'static str> {
    read_secret_files(&Config::secrets_dir()).broken
}

/// `KEY=VALUE` lines of the secret files (the files systemd
/// loads too), so a command run by hand sees the same secrets as the service.
/// A missing file is fine; one that is there but cannot be used is reported.
fn read_secret_files(dir: &Path) -> SecretFiles {
    // Each file must give a non-empty value for its own variable; otherwise it is broken.
    const EXPECTED: [(&str, &str); 3] = [
        ("ntfy.env", "HELVYX_NTFY_TOKEN"),
        ("calendar.env", "HELVYX_CALENDAR_TOKEN"),
        ("database.env", "HELVYX_DATABASE_URL"),
    ];
    let mut out = SecretFiles::default();
    for (name, expected) in EXPECTED {
        let text = match fs::read_to_string(dir.join(name)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                out.broken.push(name);
                continue;
            }
        };
        let mut provided = false;
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            let key = key.trim();
            if !EXPECTED.iter().any(|(_, known)| *known == key) {
                continue;
            }
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
            if !value.is_empty() {
                out.values.insert(key.to_string(), value.to_string());
                provided |= key == expected;
            }
        }
        if !provided {
            out.broken.push(name);
        }
    }
    out
}

pub fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_interval_is_clamped_to_15_minutes_7_days() {
        assert_eq!(clamp_sync_interval(0), 15);
        assert_eq!(clamp_sync_interval(14), 15);
        assert_eq!(clamp_sync_interval(15), 15);
        assert_eq!(clamp_sync_interval(22), 22);
        assert_eq!(clamp_sync_interval(30), 30);
        assert_eq!(clamp_sync_interval(99), 99);
        assert_eq!(clamp_sync_interval(99_999), SYNC_INTERVAL_MAX);
    }

    #[test]
    fn old_config_with_interval_hours_still_loads() {
        let cfg: Config = toml::from_str("[sync]\ninterval_hours = 72\n").unwrap();
        assert_eq!(cfg.sync.interval_minutes, 15);
    }

    #[test]
    fn settings_round_trip_through_config() {
        let cfg = NotificationsConfig::default();
        let settings = NotificationSettings::from_config(&cfg);
        assert_eq!(settings.lead_days, vec![7, 3, 1]);
        let mut other = NotificationsConfig {
            lead_days: "2".into(),
            ..Default::default()
        };
        settings.apply_to(&mut other);
        assert_eq!(other.lead_days, "7,3,1");
    }

    #[test]
    fn patch_validates_times_and_lead_days() {
        let base = NotificationSettings::from_config(&NotificationsConfig::default());
        let ok = base
            .patched(NotificationSettingsPatch {
                lead_days: Some(vec![1, 3, 3, 7]),
                digest_time: Some("06:45".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ok.lead_days, vec![7, 3, 1]);
        assert_eq!(ok.digest_time, "06:45");

        let bad_time = base.patched(NotificationSettingsPatch {
            quiet_start: Some("25:00".into()),
            ..Default::default()
        });
        assert!(bad_time.is_err());

        let bad_days = base.patched(NotificationSettingsPatch {
            lead_days: Some(vec![90]),
            ..Default::default()
        });
        assert!(bad_days.is_err());

        let no_quiet = base
            .patched(NotificationSettingsPatch {
                quiet_start: Some(String::new()),
                quiet_end: Some(String::new()),
                ..Default::default()
            })
            .unwrap();
        assert!(no_quiet.quiet_start.is_empty());
    }

    #[test]
    fn settings_saved_before_the_split_keep_their_values() {
        let old = r#"{"ntfy_enabled":true,"desktop":false,"quiet_start":"22:00","quiet_end":"07:00",
            "lead_days":[2],"digest_enabled":true,"digest_time":"06:45","ntfy_actions":true}"#;
        let read: NotificationSettings = serde_json::from_str(old).unwrap();
        assert_eq!(
            (read.lead_days, read.digest_time.as_str()),
            (vec![2], "06:45")
        );
        assert_eq!(read.kinds, KindSettings::default());
        // config.toml: written flat, read back the same.
        let mut cfg = NotificationsConfig::default();
        cfg.kinds.events_enabled = false;
        cfg.kinds.event_lead_minutes = vec![60, 10];
        let toml = toml::to_string_pretty(&cfg).unwrap();
        let back: NotificationsConfig = toml::from_str(&toml).unwrap();
        assert_eq!(back.kinds, cfg.kinds);
    }

    #[test]
    fn a_faulty_config_names_the_line_and_never_its_text() {
        let dir = scratch("faulty");
        let conf = dir.join("config.toml");
        for (text, line) in [
            // Not TOML: a quote is missing, at the start, in the middle and on the last line.
            ("calendar_token = \"zq7VALEUR\n", 1),
            ("[calendar]\n\ntoken = \"zq7VALEUR\n[server]\n", 3),
            ("lang = \"fr\"\n[calendar]\ntoken = \"zq7VALEUR", 3),
            ("# été\n[calendar]\ntoken = zq7VALEUR\n", 3),
            // TOML, but the value has the wrong kind: the message of the parser holds the value.
            ("[server]\nport = \"zq7VALEUR\"\n", 2),
            ("lang = \"zq7VALEUR\"\n", 1),
            (
                "[server]\nbind = \"a\"\ncalendar = \"zq7VALEUR\"\n[calendar]\ntoken = [\"zq7VALEUR\"]\n",
                5,
            ),
            // The flattened settings: serde alone gives the line of the section, or of its first key.
            (
                "[notifications]\ndesktop = true\ntask_lead_minutes = \"zq7VALEUR\"\n",
                3,
            ),
            (
                "[notifications]\ntask_lead_minutes = [\n  30,\n  \"zq7VALEUR\",\n]\n",
                4,
            ),
            (
                "notifications.desktop = true\nnotifications.tasks_enabled = \"zq7VALEUR\"\n",
                2,
            ),
            // The settings beside them keep their own line.
            (
                "[notifications]\ntasks_enabled = true\ndesktop = \"zq7VALEUR\"\n",
                3,
            ),
        ] {
            fs::write(&conf, text).unwrap();
            let error = Config::read(&conf).unwrap_err();
            // As printed by the CLI ({:?}, with the causes) and by the logs ({}, {:#}).
            for said in [
                format!("{error:?}"),
                format!("{error:#}"),
                error.to_string(),
            ] {
                assert!(!said.contains("VALEUR"), "{text:?}: {said}");
                assert!(said.contains(&conf.display().to_string()), "{said}");
                assert!(
                    said.contains(&format!("line {line} "))
                        || said.contains(&format!("ligne {line} ")),
                    "{text:?}: {said}"
                );
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    // Config::load reads process-wide environment variables: keep these tests in one place, one at a time.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("helvyx-secrets-{name}-{}", random_hex(4)));
        fs::create_dir_all(dir.join("secrets")).unwrap();
        dir
    }

    fn clear_env() {
        for k in [
            "HELVYX_NTFY_TOKEN",
            "HELVYX_CALENDAR_TOKEN",
            "HELVYX_SECRETS_DIR",
            "HELVYX_LANG",
        ] {
            unsafe { std::env::remove_var(k) };
        }
    }

    #[test]
    fn the_language_is_english_then_the_file_then_the_environment() {
        use crate::lang::Lang;
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let dir = scratch("lang");
        let conf = dir.join("config.toml");
        unsafe { std::env::set_var("HELVYX_CONFIG", &conf) };
        let load = |text: &str| {
            fs::write(&conf, text).unwrap();
            Config::load().unwrap().lang
        };
        assert_eq!(load("[server]\nport = 8787\n"), Lang::En);
        assert_eq!(load("lang = \"fr\"\n"), Lang::Fr);
        for (value, want) in [("en", Lang::En), ("", Lang::Fr), ("de", Lang::Fr)] {
            unsafe { std::env::set_var("HELVYX_LANG", value) };
            assert_eq!(load("lang = \"fr\"\n"), want, "{value:?}");
        }
        clear_env();
        unsafe { std::env::remove_var("HELVYX_CONFIG") };
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_secret_file_without_its_value_is_broken_on_its_own() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let dir = scratch("per-file");
        let secrets = dir.join("secrets");
        // Empty value for the expected key: broken. Other files are judged separately.
        fs::write(secrets.join("ntfy.env"), "HELVYX_NTFY_TOKEN=\n").unwrap();
        assert_eq!(read_secret_files(&secrets).broken, vec!["ntfy.env"]);
        fs::write(secrets.join("calendar.env"), "# rien d'utile\n").unwrap();
        assert_eq!(
            read_secret_files(&secrets).broken,
            vec!["ntfy.env", "calendar.env"]
        );
        fs::write(
            secrets.join("calendar.env"),
            "HELVYX_CALENDAR_TOKEN=cal_ok\n",
        )
        .unwrap();
        let files = read_secret_files(&secrets);
        assert_eq!(files.broken, vec!["ntfy.env"]);
        assert_eq!(files.values.get("HELVYX_CALENDAR_TOKEN").unwrap(), "cal_ok");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn broken_ntfy_file_does_not_block_calendar_token_generation() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let dir = scratch("ntfy-only");
        let conf = dir.join("config.toml");
        fs::write(dir.join("secrets/ntfy.env"), "HELVYX_NTFY_TOKEN=\n").unwrap();
        unsafe { std::env::set_var("HELVYX_CONFIG", &conf) };
        let cfg = Config::load().unwrap();
        assert_eq!(
            cfg.calendar.token.len(),
            48,
            "calendar token still generated"
        );
        unsafe { std::env::remove_var("HELVYX_CONFIG") };
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn broken_secret_file_generates_no_token_and_leaves_config_alone() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let before = "[server]\nport = 8787\n";
        for case in ["empty", "unparseable", "unreadable"] {
            let dir = scratch(case);
            let conf = dir.join("config.toml");
            fs::write(&conf, before).unwrap();
            let secret = dir.join("secrets/calendar.env");
            match case {
                "empty" => fs::write(&secret, "").unwrap(),
                "unparseable" => fs::write(&secret, "this is not a setting\n").unwrap(),
                // A directory cannot be read as text: the file is there but unreadable.
                _ => fs::create_dir(&secret).unwrap(),
            }
            unsafe { std::env::set_var("HELVYX_CONFIG", &conf) };
            let cfg = Config::load().unwrap();
            assert!(cfg.calendar.token.is_empty(), "{case}: no token generated");
            assert_eq!(
                fs::read_to_string(&conf).unwrap(),
                before,
                "{case}: config.toml unchanged"
            );
            let _ = fs::remove_dir_all(dir);
        }
        unsafe { std::env::remove_var("HELVYX_CONFIG") };
    }

    #[test]
    fn secrets_come_from_env_then_files_then_config_and_are_never_saved() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_env();
        let dir = scratch("load");
        let conf = dir.join("config.toml");
        unsafe { std::env::set_var("HELVYX_CONFIG", &conf) };

        // Legacy: tokens still in config.toml are used, and reported without their value.
        fs::write(
            &conf,
            "[notifications]\nntfy_token = \"tk_legacy\"\n[calendar]\ntoken = \"cal_legacy\"\n",
        )
        .unwrap();
        let cfg = Config::load().unwrap();
        assert_eq!(cfg.notifications.ntfy_token, "tk_legacy");
        assert_eq!(cfg.secret_sources.ntfy_token, SecretSource::Config);
        assert_eq!(cfg.secret_sources.calendar_token, SecretSource::Config);
        let warnings = cfg.secret_warnings();
        assert_eq!(warnings.len(), 2);
        assert!(
            warnings
                .iter()
                .all(|w| !w.contains("tk_legacy") && !w.contains("cal_legacy"))
        );

        // A secrets file wins over config.toml; the config file keeps no copy of it.
        fs::write(dir.join("secrets/ntfy.env"), "HELVYX_NTFY_TOKEN=tk_file\n").unwrap();
        fs::write(
            dir.join("secrets/calendar.env"),
            "HELVYX_CALENDAR_TOKEN=\"cal_file\"\n",
        )
        .unwrap();
        let cfg = Config::load().unwrap();
        assert_eq!(
            (
                cfg.notifications.ntfy_token.as_str(),
                cfg.calendar.token.as_str()
            ),
            ("tk_file", "cal_file")
        );
        assert_eq!(cfg.secret_sources.ntfy_token, SecretSource::File);
        assert!(cfg.secret_warnings().is_empty());

        // The environment wins over the file.
        unsafe { std::env::set_var("HELVYX_NTFY_TOKEN", "tk_env") };
        let cfg = Config::load().unwrap();
        assert_eq!(cfg.notifications.ntfy_token, "tk_env");
        assert_eq!(cfg.secret_sources.ntfy_token, SecretSource::Env);

        // Debug output hides both tokens.
        let shown = format!("{cfg:?}");
        for secret in ["tk_env", "tk_file", "tk_legacy", "cal_file", "cal_legacy"] {
            assert!(!shown.contains(secret), "{secret} leaked in Debug");
        }
        assert!(shown.contains("<hidden>"));
        clear_env();

        // Nothing configured: a calendar token is generated into config.toml; with a
        // secrets file present none is generated and none is written.
        let fresh = scratch("fresh");
        unsafe { std::env::set_var("HELVYX_CONFIG", fresh.join("config.toml")) };
        let cfg = Config::load().unwrap();
        assert_eq!(cfg.calendar.token.len(), 48);
        assert!(
            fs::read_to_string(fresh.join("config.toml"))
                .unwrap()
                .contains(&cfg.calendar.token)
        );
        let outside = scratch("outside");
        fs::write(
            outside.join("secrets/calendar.env"),
            "HELVYX_CALENDAR_TOKEN=cal_only_in_file\n",
        )
        .unwrap();
        unsafe { std::env::set_var("HELVYX_CONFIG", outside.join("config.toml")) };
        let cfg = Config::load().unwrap();
        assert_eq!(cfg.calendar.token, "cal_only_in_file");
        assert!(
            !fs::read_to_string(outside.join("config.toml"))
                .unwrap()
                .contains("cal_only_in_file")
        );
        unsafe { std::env::remove_var("HELVYX_CONFIG") };
        for d in [dir, fresh, outside] {
            let _ = fs::remove_dir_all(d);
        }
    }

    /// config.toml may hold the calendar token: never readable by the other accounts of the machine.
    #[test]
    fn a_saved_config_is_closed_to_other_accounts() {
        let dir = std::env::temp_dir().join(format!("helvyx-config-mode-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        Config::default().save(&path).unwrap();
        assert_eq!(mode(), 0o600, "new file");
        // The group the installer gave stays.
        for (before, after) in [(0o644, 0o640), (0o640, 0o640), (0o600, 0o600)] {
            fs::set_permissions(&path, fs::Permissions::from_mode(before)).unwrap();
            Config::default().save(&path).unwrap();
            assert_eq!(mode(), after, "was {before:o}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_replaces_the_file_whole_or_writes_it_where_the_folder_is_closed() {
        let dir = std::env::temp_dir().join(format!("helvyx-config-swap-{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut cfg = Config::default();
        cfg.save(&path).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        let mut reader = fs::File::open(&path).unwrap();
        cfg.server.session_hours = 5;
        cfg.save(&path).unwrap();
        // Whoever had the old file open still reads all of it: it was never cut short.
        let mut seen = String::new();
        std::io::Read::read_to_string(&mut reader, &mut seen).unwrap();
        assert_eq!(seen, before);
        // The server's folder belongs to root: no new file there, the save must still work.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
        cfg.server.session_hours = 6;
        let saved = cfg.save(&path);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        saved.unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("session_hours = 6"), "{text}");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "leftover file");
        fs::remove_dir_all(dir).unwrap();
    }
}
