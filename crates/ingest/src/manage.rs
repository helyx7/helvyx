//! Source administration shared by the CLI and the web API: validation,
//! add / update / remove, and the public (secret-free) view of a source.
//!
//! ICS feed URLs embed access tokens (Moodle `authtoken`, Outlook published
//! calendar id). They are stored in `sources.config` only and never leave
//! this module except through [`url_hint`] (host only).

use helvyx_core::{config::Config, models::Source};
use serde::Serialize;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum SourceError {
    /// User input problem, French message safe to show.
    Invalid(String),
    /// A source with the same feed/folder already exists.
    Duplicate(i64),
    NotFound,
    Internal(anyhow::Error),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceError::Invalid(m) => f.write_str(m),
            SourceError::Duplicate(id) => write!(f, "cette source existe déjà (#{id})"),
            SourceError::NotFound => f.write_str("source introuvable"),
            SourceError::Internal(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SourceError {}

impl From<sqlx::Error> for SourceError {
    fn from(e: sqlx::Error) -> Self {
        SourceError::Internal(e.into())
    }
}

fn invalid(msg: &str) -> SourceError {
    SourceError::Invalid(msg.to_string())
}

pub fn clean_name(raw: &str) -> Result<String, SourceError> {
    let name: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    if name.is_empty() {
        return Err(invalid("donne un nom à la source"));
    }
    if name.chars().count() > 80 {
        return Err(invalid("nom trop long (80 caractères max)"));
    }
    Ok(name)
}

/// Hues a calendar may take: the DESIGN.md data palette. Anything else is refused.
pub const CALENDAR_HUES: [i64; 6] = [185, 22, 42, 285, 205, 150];

/// `None` means the automatic colour; a hue must be one of `CALENDAR_HUES`.
pub fn clean_color(hue: Option<i64>) -> Result<Option<String>, SourceError> {
    match hue {
        None => Ok(None),
        Some(hue) if CALENDAR_HUES.contains(&hue) => Ok(Some(hue.to_string())),
        Some(_) => Err(invalid(
            "couleur d’agenda inconnue : choisis une couleur de la palette",
        )),
    }
}

pub fn clean_category(raw: Option<&str>) -> Result<Option<String>, SourceError> {
    let Some(raw) = raw else { return Ok(None) };
    let cat: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    if cat.is_empty() {
        return Ok(None);
    }
    if cat.chars().count() > 40 {
        return Err(invalid("catégorie trop longue (40 caractères max)"));
    }
    Ok(Some(cat))
}

/// Validate a feed URL. Accepts `https://` and `webcal(s)://` (stored as
/// `https://`). Plain `http://` is refused: the token would travel in clear.
pub fn normalize_ics_url(raw: &str, allow_private: bool) -> Result<String, SourceError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid("colle l'adresse de la source (https://…)"));
    }
    if raw.len() > 4096 {
        return Err(invalid("adresse trop longue"));
    }
    let parsed = url::Url::parse(&crate::sources::ics::fetch_url(raw))
        .map_err(|_| invalid("adresse invalide : elle doit commencer par https://"))?;
    if parsed.scheme() != "https" {
        return Err(invalid(
            "l'adresse doit commencer par https:// (ou webcal://)",
        ));
    }
    if parsed.host_str().is_none_or(|h| h.is_empty()) {
        return Err(invalid("adresse invalide : nom de domaine manquant"));
    }
    crate::sources::ics::check_public_url(&parsed, allow_private).map_err(SourceError::Invalid)?;
    Ok(parsed.to_string())
}

/// A CalDAV or WebDAV folder address: always ends with `/` (servers redirect
/// otherwise, and redirects are refused), no login inside, no query. CalDAV also
/// takes `http://` on a loopback IP (DavMail on this machine) when private
/// addresses are allowed: that traffic never leaves the machine.
fn normalize_dav_url(kind: &str, raw: &str, allow_private: bool) -> Result<String, SourceError> {
    let local = url::Url::parse(raw.trim()).ok().filter(|url| {
        raw.len() <= 4096
            && kind == "caldav"
            && allow_private
            && crate::sources::caldav::is_loopback_http(url)
    });
    let mut url = match local {
        Some(url) => url,
        None => url::Url::parse(&normalize_ics_url(raw, allow_private)?)
            .map_err(|_| invalid("adresse invalide"))?,
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid(
            "mets l'identifiant et le mot de passe dans leurs champs, pas dans l'adresse",
        ));
    }
    url.set_query(None);
    url.set_fragment(None);
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url.to_string())
}

/// Settings typed by the user; each kind reads its own fields.
/// No `Debug`: it holds a password.
#[derive(Default, serde::Deserialize)]
pub struct SourceInput {
    pub url: Option<String>,
    pub path: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub category: Option<String>,
}

/// Validate the settings of one kind. Returns the JSON for `sources.config` (the
/// password still inside: [`add`] takes it out before storing) and the field that identifies the source (for duplicates).
fn checked_config(
    kind: &str,
    input: &SourceInput,
    allow_private: bool,
    roots: Option<&[PathBuf]>,
) -> Result<(serde_json::Value, &'static str), SourceError> {
    let category = clean_category(input.category.as_deref())?;
    let url = input.url.as_deref().unwrap_or_default();
    match kind {
        "ics" | "rss" => {
            let url = normalize_ics_url(url, allow_private)?;
            Ok((
                serde_json::json!({ "url": url, "category": category }),
                "url",
            ))
        }
        "caldav" | "webdav" => {
            let url = normalize_dav_url(kind, url, allow_private)?;
            let username = input.username.as_deref().unwrap_or_default().trim();
            let password = input.password.as_deref().unwrap_or_default();
            if username.is_empty() || password.is_empty() {
                return Err(invalid(
                    "l'identifiant et le mot de passe sont obligatoires",
                ));
            }
            if username.len() > 320 || password.len() > 1024 {
                return Err(invalid("identifiant ou mot de passe trop long"));
            }
            // Basic Auth separates the two with the first colon.
            if username.contains(':') {
                return Err(invalid("l'identifiant ne peut pas contenir « : »"));
            }
            Ok((
                serde_json::json!({
                    "url": url, "username": username, "password": password, "category": category,
                }),
                "url",
            ))
        }
        "local" => {
            let path = resolve_local_path(input.path.as_deref().unwrap_or_default(), roots)?;
            Ok((
                serde_json::json!({ "path": path.to_string_lossy(), "category": category }),
                "path",
            ))
        }
        _ => Err(invalid(
            "type de source inconnu (ics, rss, caldav, webdav ou local)",
        )),
    }
}

/// Answer of `POST /api/sources/test`. Never holds an address or a login.
#[derive(Debug, Serialize)]
pub struct TestReport {
    pub ok: bool,
    pub count: usize,
    pub sample_titles: Vec<String>,
    pub latency_ms: u64,
    pub message: String,
    pub detail: Option<String>,
}

/// Longest time a source test may take, whatever the kind.
const TEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Read a source once without storing anything. `Err` only when the settings
/// themselves are refused; a source that fails is a report with `ok: false`.
pub async fn test_source(
    cfg: &Config,
    kind: &str,
    input: &SourceInput,
) -> Result<TestReport, SourceError> {
    let (config, _) = checked_config(
        kind,
        input,
        cfg.sources.allow_private_ics,
        Some(&cfg.sources.local_roots),
    )?;
    let source = Source {
        id: 0,
        kind: kind.to_string(),
        name: String::new(),
        config: config.to_string(),
        enabled: 1,
        schedule_hours: 0,
        last_sync_at: None,
        last_status: None,
        last_error: None,
        unreadable_note: None,
        created_at: String::new(),
        http_etag: None,
        http_last_modified: None,
        color: None,
    };
    let fetcher = crate::sources::fetcher(cfg, &source).map_err(SourceError::Internal)?;
    let started = std::time::Instant::now();
    let result = match tokio::time::timeout(TEST_TIMEOUT, fetcher.probe()).await {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!("source injoignable : délai dépassé")),
    };
    let latency_ms = started.elapsed().as_millis() as u64;
    Ok(match result {
        Ok(fetched) => {
            let skipped = fetched.skipped_note();
            let items = fetched.items.unwrap_or_default();
            TestReport {
                ok: true,
                count: items.len(),
                sample_titles: items
                    .iter()
                    .take(5)
                    .map(|i| i.title.chars().take(120).collect())
                    .collect(),
                latency_ms,
                message: match items.len() {
                    0 => "Connexion réussie, mais la source est vide.".into(),
                    1 => "Connexion réussie : 1 élément trouvé.".into(),
                    n => format!("Connexion réussie : {n} éléments trouvés."),
                },
                detail: (fetched.unreadable > 0)
                    .then(|| format!("{} élément(s) illisible(s)", fetched.unreadable))
                    .or(skipped),
            }
        }
        Err(e) => {
            let friendly = helvyx_core::syncerr::explain(&e.to_string());
            TestReport {
                ok: false,
                count: 0,
                sample_titles: Vec::new(),
                latency_ms,
                message: match (friendly.code, kind) {
                    ("http_auth", "caldav" | "webdav") => {
                        "Identifiant ou mot de passe refusé. Vérifie-les ; avec la double \
                         authentification, crée un mot de passe d’application."
                            .into()
                    }
                    ("unknown", _) => "La source ne peut pas être lue : regarde le détail.".into(),
                    _ => format!("{} {}", friendly.message, friendly.action),
                },
                detail: Some(friendly.detail),
            }
        }
    })
}

/// Resolve a folder. With `roots`, the canonical path must be one of the
/// roots or inside one (symlinks are resolved first, so `..` or a link cannot
/// escape). Without `roots` (CLI), any path is accepted as before.
pub fn resolve_local_path(raw: &str, roots: Option<&[PathBuf]>) -> Result<PathBuf, SourceError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid("choisis un dossier"));
    }
    let Some(roots) = roots else {
        return Ok(PathBuf::from(raw));
    };
    if roots.is_empty() {
        return Err(invalid(
            "aucun dossier autorisé : ajoute [sources] local_roots dans config.toml",
        ));
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(invalid("chemin absolu attendu"));
    }
    let canonical = path
        .canonicalize()
        .map_err(|_| invalid("dossier introuvable sur le serveur"))?;
    if !canonical.is_dir() {
        return Err(invalid("ce chemin n'est pas un dossier"));
    }
    let allowed = roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|root| canonical.starts_with(&root));
    if !allowed {
        return Err(invalid("ce dossier n'est pas dans les dossiers autorisés"));
    }
    Ok(canonical)
}

async fn existing(
    pool: &SqlitePool,
    kind: &str,
    field: &str,
    value: &str,
) -> Result<Option<i64>, SourceError> {
    let sql = format!(
        "SELECT id FROM sources WHERE kind = ? AND json_extract(config, '$.{field}') = ? LIMIT 1"
    );
    let row: Option<(i64,)> = sqlx::query_as(&sql)
        .bind(kind)
        .bind(value)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.0))
}

async fn insert(
    pool: &SqlitePool,
    kind: &str,
    name: &str,
    config: String,
) -> Result<i64, SourceError> {
    let row: Option<(i64,)> = sqlx::query_as(
        "INSERT INTO sources (kind, name, config) VALUES (?, ?, ?)
         ON CONFLICT(kind, config) DO NOTHING RETURNING id",
    )
    .bind(kind)
    .bind(name)
    .bind(config)
    .fetch_optional(pool)
    .await?;
    row.map(|r| r.0).ok_or(SourceError::Duplicate(0))
}

/// Validate and store a source of any kind. A CalDAV or WebDAV password goes to
/// its own private file under `data_dir`, never to the database.
pub async fn add(
    pool: &SqlitePool,
    data_dir: &Path,
    name: &str,
    kind: &str,
    input: &SourceInput,
    allow_private: bool,
    roots: Option<&[PathBuf]>,
) -> Result<i64, SourceError> {
    let name = clean_name(name)?;
    let (mut config, key) = checked_config(kind, input, allow_private, roots)?;
    let password = config.as_object_mut().and_then(|c| c.remove("password"));
    let value = config[key].as_str().unwrap_or_default();
    if let Some(id) = existing(pool, kind, key, value).await? {
        return Err(SourceError::Duplicate(id));
    }
    let id = insert(pool, kind, &name, config.to_string()).await?;
    if let Some(password) = password.as_ref().and_then(|p| p.as_str())
        && let Err(e) = crate::dav_secret::store(data_dir, id, password)
    {
        // A source without its password could never sync: undo the insert.
        remove(pool, data_dir, id).await?;
        return Err(SourceError::Internal(e));
    }
    Ok(id)
}

pub async fn add_ics(
    pool: &SqlitePool,
    data_dir: &Path,
    name: &str,
    url: &str,
    category: Option<&str>,
    allow_private: bool,
) -> Result<i64, SourceError> {
    let input = SourceInput {
        url: Some(url.into()),
        category: category.map(Into::into),
        ..Default::default()
    };
    add(pool, data_dir, name, "ics", &input, allow_private, None).await
}

pub async fn add_local(
    pool: &SqlitePool,
    data_dir: &Path,
    name: &str,
    path: &str,
    category: Option<&str>,
    roots: Option<&[PathBuf]>,
) -> Result<i64, SourceError> {
    let input = SourceInput {
        path: Some(path.into()),
        category: category.map(Into::into),
        ..Default::default()
    };
    add(pool, data_dir, name, "local", &input, false, roots).await
}

/// Delete a source and (by cascade) its items, events, documents and tasks.
/// Returns its name and how many items were removed.
pub async fn remove(
    pool: &SqlitePool,
    data_dir: &Path,
    id: i64,
) -> Result<(String, i64), SourceError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM sources WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some((name,)) = row else {
        return Err(SourceError::NotFound);
    };
    let (items,): (i64,) = sqlx::query_as("SELECT count(*) FROM items WHERE source_id = ?")
        .bind(id)
        .fetch_one(pool)
        .await?;
    sqlx::query("DELETE FROM sources WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    crate::dav_secret::remove(data_dir, id);
    Ok((name, items))
}

/// Rename, re-categorise or enable/disable a source.
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    name: Option<&str>,
    category: Option<Option<&str>>,
    enabled: Option<bool>,
    color: Option<Option<i64>>,
) -> Result<(), SourceError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT config FROM sources WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some((config,)) = row else {
        return Err(SourceError::NotFound);
    };
    if let Some(name) = name {
        let name = clean_name(name)?;
        sqlx::query("UPDATE sources SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(category) = category {
        let category = clean_category(category)?;
        let mut value: serde_json::Value =
            serde_json::from_str(&config).map_err(|e| SourceError::Internal(e.into()))?;
        value["category"] = serde_json::json!(category);
        // The category is written into items only on a real fetch: forget the
        // validators so the next sync is not a 304 that keeps the old category.
        sqlx::query("UPDATE sources SET config = ?, http_etag = NULL, http_last_modified = NULL WHERE id = ?")
            .bind(value.to_string())
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(enabled) = enabled {
        sqlx::query("UPDATE sources SET enabled = ? WHERE id = ?")
            .bind(enabled as i64)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(color) = color {
        sqlx::query("UPDATE sources SET color = ? WHERE id = ?")
            .bind(clean_color(color)?)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

pub use helvyx_core::mask::{mask_urls, url_hint};

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "ics" => "Calendrier ICS",
        "local" => "Dossier",
        "rss" => "Flux RSS",
        "caldav" => "Agenda CalDAV",
        "webdav" => "Dossier WebDAV",
        "graph" => "Microsoft 365",
        _ => "Source",
    }
}

/// What the API returns for a source. Never contains the feed URL.
#[derive(Debug, Clone, Serialize)]
pub struct SourceView {
    pub id: i64,
    pub kind: String,
    pub kind_label: &'static str,
    pub name: String,
    pub category: Option<String>,
    pub enabled: bool,
    /// `moodle.example.ch/…` for feeds, the folder path for local sources.
    pub location: String,
    pub last_sync_at: Option<String>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    /// `last_error` in plain French with a next step; the raw text is its `detail` (#28).
    pub last_error_info: Option<helvyx_core::syncerr::Friendly>,
    /// Warning from the last full read (unreadable events), shown as a warning, not an error.
    pub unreadable_note: Option<String>,
    pub items: i64,
    pub events: i64,
    pub documents: i64,
    pub created_at: String,
    /// Next automatic sync (filled by the API; `None` when disabled).
    pub next_sync_at: Option<String>,
    /// Chosen calendar hue; `None` for the automatic colour.
    pub color: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SourceRow {
    id: i64,
    kind: String,
    name: String,
    config: String,
    enabled: i64,
    last_sync_at: Option<String>,
    last_status: Option<String>,
    last_error: Option<String>,
    unreadable_note: Option<String>,
    created_at: String,
    items: i64,
    events: i64,
    documents: i64,
    color: Option<String>,
}

fn to_view(r: SourceRow) -> SourceView {
    let cfg: serde_json::Value = serde_json::from_str(&r.config).unwrap_or_default();
    let category = cfg["category"].as_str().map(str::to_string);
    let location = match r.kind.as_str() {
        "ics" | "rss" | "caldav" | "webdav" => {
            cfg["url"].as_str().map(url_hint).unwrap_or_default()
        }
        "local" => cfg["path"].as_str().unwrap_or_default().to_string(),
        _ => String::new(),
    };
    SourceView {
        id: r.id,
        kind_label: kind_label(&r.kind),
        kind: r.kind,
        name: r.name,
        category,
        enabled: r.enabled != 0,
        location,
        last_sync_at: r.last_sync_at,
        last_status: r.last_status,
        last_error: r.last_error.as_deref().map(mask_urls),
        last_error_info: r
            .last_error
            .as_deref()
            .map(|e| helvyx_core::syncerr::explain(&mask_urls(e))),
        unreadable_note: r.unreadable_note,
        items: r.items,
        events: r.events,
        documents: r.documents,
        created_at: r.created_at,
        next_sync_at: None,
        color: r.color.as_deref().and_then(|hue| hue.parse().ok()),
    }
}

const VIEW_SQL: &str = "SELECT s.id, s.kind, s.name, s.config, s.enabled, s.last_sync_at, s.last_status,
        s.last_error, s.unreadable_note, s.created_at,
        (SELECT count(*) FROM items i WHERE i.source_id = s.id AND i.status NOT IN ('trashed', 'purged')) AS items,
        (SELECT count(*) FROM events e JOIN items i ON e.item_id = i.id WHERE i.source_id = s.id) AS events,
        (SELECT count(*) FROM documents d JOIN items i ON d.item_id = i.id WHERE i.source_id = s.id) AS documents,
        s.color
     FROM sources s";

pub async fn list_views(pool: &SqlitePool) -> Result<Vec<SourceView>, SourceError> {
    let rows: Vec<SourceRow> = sqlx::query_as(&format!("{VIEW_SQL} ORDER BY s.id"))
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(to_view).collect())
}

pub async fn view(pool: &SqlitePool, id: i64) -> Result<SourceView, SourceError> {
    let row: Option<SourceRow> = sqlx::query_as(&format!("{VIEW_SQL} WHERE s.id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    row.map(to_view).ok_or(SourceError::NotFound)
}

/// A folder the web UI may offer.
#[derive(Debug, Clone, Serialize)]
pub struct FolderChoice {
    pub path: String,
    pub label: String,
}

/// The allowed roots and their direct, non-hidden sub-folders.
pub fn folder_choices(roots: &[PathBuf]) -> Vec<FolderChoice> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(root) = root.canonicalize() else {
            continue;
        };
        if !root.is_dir() {
            continue;
        }
        let root_label = root.to_string_lossy().to_string();
        out.push(FolderChoice {
            path: root_label.clone(),
            label: root_label.clone(),
        });
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut subs: Vec<FolderChoice> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                (!name.starts_with('.')).then(|| FolderChoice {
                    path: e.path().to_string_lossy().to_string(),
                    label: format!("{root_label}/{name}"),
                })
            })
            .collect();
        subs.sort_by(|a, b| a.label.cmp(&b.label));
        out.extend(subs.into_iter().take(100));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("../core/migrations")
            .run(&pool)
            .await
            .unwrap();
        pool
    }

    /// For the kinds without a password: nothing is written there.
    fn no_dir() -> PathBuf {
        PathBuf::from("/nonexistent")
    }

    #[test]
    fn ics_url_rules() {
        assert!(
            normalize_ics_url("https://moodle.ex.ch/calendar/export.php?token=abc", false).is_ok()
        );
        assert_eq!(
            normalize_ics_url(
                "webcal://outlook.office365.com/owa/calendar/x/reachcalendar.ics",
                false
            )
            .unwrap(),
            "https://outlook.office365.com/owa/calendar/x/reachcalendar.ics"
        );
        assert!(normalize_ics_url("http://moodle.ex.ch/x.ics", false).is_err());
        assert!(normalize_ics_url("file:///etc/passwd", false).is_err());
        assert!(normalize_ics_url("pas une url", false).is_err());
        assert!(normalize_ics_url("", false).is_err());
        assert!(normalize_ics_url("https://10.0.0.51/cal.ics", false).is_err());
        assert!(normalize_ics_url("https://nas.local/cal.ics", false).is_err());
        assert!(normalize_ics_url("https://10.0.0.51/cal.ics", true).is_ok());
    }

    #[test]
    fn hints_and_masking_hide_tokens() {
        assert_eq!(
            url_hint("https://moodle.ex.ch/calendar/export.php?authtoken=SECRET"),
            "moodle.ex.ch/…"
        );
        let msg = mask_urls(
            "error sending request for url (https://moodle.ex.ch/x?authtoken=SECRET): timeout",
        );
        assert_eq!(
            msg,
            "error sending request for url (moodle.ex.ch/…): timeout"
        );
        assert!(!msg.contains("SECRET"));
        assert_eq!(mask_urls("rien à masquer"), "rien à masquer");
    }

    #[test]
    fn local_paths_must_stay_inside_roots() {
        let base = std::env::temp_dir().join(format!("helvyx-roots-{}", std::process::id()));
        let root = base.join("vault");
        let inside = root.join("cours");
        let outside = base.join("ailleurs");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let roots = vec![root.clone()];

        assert!(resolve_local_path(inside.to_str().unwrap(), Some(&roots)).is_ok());
        assert!(resolve_local_path(root.to_str().unwrap(), Some(&roots)).is_ok());
        assert!(resolve_local_path(outside.to_str().unwrap(), Some(&roots)).is_err());
        let escape = format!("{}/../ailleurs", root.display());
        assert!(resolve_local_path(&escape, Some(&roots)).is_err());
        assert!(resolve_local_path("cours", Some(&roots)).is_err());
        assert!(resolve_local_path(inside.to_str().unwrap(), Some(&[])).is_err());
        #[cfg(unix)]
        {
            let link = root.join("lien");
            let _ = std::os::unix::fs::symlink(&outside, &link);
            assert!(resolve_local_path(link.to_str().unwrap(), Some(&roots)).is_err());
        }
        // CLI: unrestricted.
        assert!(resolve_local_path("/nimporte/ou", None).is_ok());

        let choices = folder_choices(&roots);
        assert!(choices.iter().any(|c| c.path.ends_with("/vault/cours")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn add_dedupes_and_view_never_exposes_url() {
        let pool = pool().await;
        let url = "https://moodle.ex.ch/calendar/export.php?authtoken=SECRET";
        let id = add_ics(&pool, &no_dir(), " Moodle ", url, Some("École"), false)
            .await
            .unwrap();
        assert!(
            matches!(add_ics(&pool, &no_dir(), "Bis", url, None, false).await, Err(SourceError::Duplicate(d)) if d == id)
        );

        sqlx::query("UPDATE sources SET last_error = ? WHERE id = ?")
            .bind(format!("échec ({url})"))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        let v = view(&pool, id).await.unwrap();
        assert_eq!(v.name, "Moodle");
        assert_eq!(v.category.as_deref(), Some("École"));
        assert_eq!(v.location, "moodle.ex.ch/…");
        let json = serde_json::to_string(&list_views(&pool).await.unwrap()).unwrap();
        assert!(!json.contains("SECRET"), "{json}");

        update(
            &pool,
            id,
            Some("Moodle école"),
            Some(None),
            Some(false),
            None,
        )
        .await
        .unwrap();
        let v = view(&pool, id).await.unwrap();
        assert_eq!(
            (v.name.as_str(), v.category, v.enabled),
            ("Moodle école", None, false)
        );

        let (name, items) = remove(&pool, &no_dir(), id).await.unwrap();
        assert_eq!((name.as_str(), items), ("Moodle école", 0));
        assert!(matches!(
            remove(&pool, &no_dir(), id).await,
            Err(SourceError::NotFound)
        ));
    }

    #[tokio::test]
    async fn dav_password_is_in_its_own_file_and_never_shown() {
        let pool = pool().await;
        let dir = std::env::temp_dir().join(format!("helvyx-dav-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = |id: i64| dir.join("source-secrets").join(id.to_string());
        let mut input = SourceInput {
            url: Some("https://cloud.ex.ch/dav/cal?x=1#y".into()),
            username: Some("alice".into()),
            ..Default::default()
        };
        let missing = add(&pool, &dir, "Cloud", "caldav", &input, false, None).await;
        assert!(matches!(missing, Err(SourceError::Invalid(_))));
        input.password = Some("SECRET".into());
        let id = add(&pool, &dir, "Cloud", "caldav", &input, false, None)
            .await
            .unwrap();
        let (config,): (String,) = sqlx::query_as("SELECT config FROM sources WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(
            config.contains("https://cloud.ex.ch/dav/cal/\""),
            "{config}"
        );
        assert!(!config.contains("SECRET"), "{config}");
        // The password survives a change of category.
        update(&pool, id, None, Some(Some("École")), None, None)
            .await
            .unwrap();
        let (config,): (String,) = sqlx::query_as("SELECT config FROM sources WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!config.contains("SECRET"), "{config}");
        assert_eq!(std::fs::read_to_string(file(id)).unwrap(), "SECRET");
        let json = serde_json::to_string(&list_views(&pool).await.unwrap()).unwrap();
        assert!(
            !json.contains("SECRET") && !json.contains("alice"),
            "{json}"
        );
        assert!(json.contains("cloud.ex.ch/…"), "{json}");

        for bad in [
            "http://cloud.ex.ch/dav/",
            "https://a:b@cloud.ex.ch/dav/",
            "https://192.168.1.2/dav/",
        ] {
            input.url = Some(bad.into());
            let r = add(&pool, &dir, "X", "webdav", &input, false, None).await;
            assert!(matches!(r, Err(SourceError::Invalid(_))), "{bad}");
        }

        // The file goes away with its source.
        remove(&pool, &dir, id).await.unwrap();
        assert!(!file(id).exists());
        // No file can be written: the source is refused, not left without a password.
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "").unwrap();
        input.url = Some("https://cloud.ex.ch/dav/".into());
        let r = add(&pool, &dir, "X", "webdav", &input, false, None).await;
        assert!(matches!(r, Err(SourceError::Internal(_))));
        assert!(list_views(&pool).await.unwrap().is_empty());
        std::fs::remove_file(&dir).unwrap();
    }

    #[test]
    fn http_is_accepted_only_for_caldav_on_a_loopback_ip_with_private_addresses_allowed() {
        let check = |kind: &str, url: &str, allow_private: bool| {
            let input = SourceInput {
                url: Some(url.into()),
                username: Some("alice".into()),
                password: Some("SECRET".into()),
                ..Default::default()
            };
            checked_config(kind, &input, allow_private, None)
                .map(|(config, _)| config["url"].as_str().unwrap_or_default().to_string())
        };
        for (url, stored) in [
            (
                "http://127.0.0.1:1080/users/a/calendar",
                "http://127.0.0.1:1080/users/a/calendar/",
            ),
            ("http://127.8.9.1:1080/c/?x=1#y", "http://127.8.9.1:1080/c/"),
            ("http://[::1]:1080/c/", "http://[::1]:1080/c/"),
        ] {
            assert_eq!(check("caldav", url, true).unwrap(), stored);
            assert!(
                check("caldav", url, false).is_err(),
                "{url}: private addresses not allowed"
            );
            for kind in ["webdav", "ics", "rss"] {
                assert!(check(kind, url, true).is_err(), "{kind} {url}");
            }
        }
        for url in [
            "http://localhost:1080/c/",
            "http://davmail.localhost:1080/c/",
            "http://192.168.1.2:1080/c/",
            "http://10.0.0.5/c/",
            "http://100.64.0.1/c/",
            "http://[fd12::1]/c/",
            "http://[::ffff:127.0.0.1]/c/",
            "http://0.0.0.0:1080/c/",
            "http://127.0.0.1.example.ch/c/",
            "http://cloud.example.ch/c/",
            "http://a:b@127.0.0.1:1080/c/",
            "http://a@127.0.0.1:1080/c/",
            "ftp://127.0.0.1/c/",
        ] {
            assert!(check("caldav", url, true).is_err(), "{url}");
        }
        // https keeps working as before.
        assert!(check("caldav", "https://127.0.0.1:1080/c/", true).is_ok());
    }
}
