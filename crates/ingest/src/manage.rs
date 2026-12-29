//! Source administration shared by the CLI and the web API: validation,
//! add / update / remove, and the public (secret-free) view of a source.
//!
//! ICS feed URLs embed access tokens (Moodle `authtoken`, Outlook published
//! calendar id). They are stored in `sources.config` only and never leave
//! this module except through [`url_hint`] (host only).

use chrono::DateTime;
use helvyx_core::lang::{plural, tr};
use helvyx_core::{config::Config, models::Source, recurrence::RRule, stamp::Stamp};
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool};
use std::path::{Path, PathBuf};

use crate::sources::caldav_discovery::{self, Calendar};
use crate::sources::forge;

#[derive(Debug)]
pub enum SourceError {
    /// User input problem, French message safe to show.
    Invalid(String),
    /// A source with the same feed/folder already exists.
    Duplicate(i64),
    /// The new address holds none of the items already imported: the user must confirm.
    Unrelated,
    NotFound,
    Internal(anyhow::Error),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceError::Invalid(m) => f.write_str(m),
            SourceError::Duplicate(id) => f.write_str(&tr!(
                "this source already exists (#{id})",
                "cette source existe déjà (#{id})"
            )),
            SourceError::Unrelated => f.write_str(tr(
                "this address contains none of the items already imported: confirm to replace it anyway",
                "cette adresse ne contient aucun des éléments déjà importés : confirme pour la remplacer quand même",
            )),
            SourceError::NotFound => {
                f.write_str(tr("source not found", "source introuvable"))
            }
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
        return Err(invalid(tr(
            "enter a name for the source",
            "donne un nom à la source",
        )));
    }
    if name.chars().count() > 80 {
        return Err(invalid(tr(
            "name too long (80 characters max)",
            "nom trop long (80 caractères max)",
        )));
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
        Some(_) => Err(invalid(tr(
            "unknown calendar color: choose a color from the palette",
            "couleur d’agenda inconnue : choisis une couleur de la palette",
        ))),
    }
}

pub fn clean_category(raw: Option<&str>) -> Result<Option<String>, SourceError> {
    let Some(raw) = raw else { return Ok(None) };
    let cat: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    if cat.is_empty() {
        return Ok(None);
    }
    if cat.chars().count() > 40 {
        return Err(invalid(tr(
            "category too long (40 characters max)",
            "catégorie trop longue (40 caractères max)",
        )));
    }
    Ok(Some(cat))
}

/// Validate a feed URL. Accepts `https://` and `webcal(s)://` (stored as
/// `https://`). Plain `http://` is refused: the token would travel in clear.
pub fn normalize_ics_url(raw: &str, allow_private: bool) -> Result<String, SourceError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid(tr(
            "paste the address of the source (https://…)",
            "colle l'adresse de la source (https://…)",
        )));
    }
    if raw.len() > 4096 {
        return Err(invalid(tr("address too long", "adresse trop longue")));
    }
    let parsed = url::Url::parse(&crate::sources::ics::fetch_url(raw)).map_err(|_| {
        invalid(tr(
            "invalid address: it must start with https://",
            "adresse invalide : elle doit commencer par https://",
        ))
    })?;
    if parsed.scheme() != "https" {
        return Err(invalid(tr(
            "the address must start with https:// (or webcal://)",
            "l'adresse doit commencer par https:// (ou webcal://)",
        )));
    }
    if parsed.host_str().is_none_or(|h| h.is_empty()) {
        return Err(invalid(tr(
            "invalid address: missing domain name",
            "adresse invalide : nom de domaine manquant",
        )));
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
            .map_err(|_| invalid(tr("invalid address", "adresse invalide")))?,
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid(tr(
            "put the username and password in their fields, not in the address",
            "mets l'identifiant et le mot de passe dans leurs champs, pas dans l'adresse",
        )));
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
                return Err(invalid(tr(
                    "username and password are required",
                    "l'identifiant et le mot de passe sont obligatoires",
                )));
            }
            if username.len() > 320 || password.len() > 1024 {
                return Err(invalid(tr(
                    "username or password too long",
                    "identifiant ou mot de passe trop long",
                )));
            }
            // Basic Auth separates the two with the first colon.
            if username.contains(':') {
                return Err(invalid(tr(
                    "username cannot contain “:”",
                    "l'identifiant ne peut pas contenir « : »",
                )));
            }
            Ok((
                serde_json::json!({
                    "url": url, "username": username, "password": password, "category": category,
                }),
                "url",
            ))
        }
        "github" | "gitlab" => {
            let url = match (kind, url.trim()) {
                ("github", _) => forge::GITHUB_URL.to_string(),
                (_, "") => forge::GITLAB_URL.to_string(),
                _ => normalize_dav_url(kind, url, allow_private)?,
            };
            let token = input.password.as_deref().unwrap_or_default().trim();
            if token.is_empty() {
                return Err(invalid(tr(
                    "access token is required",
                    "le jeton d'accès est obligatoire",
                )));
            }
            if token.len() > 1024 || !token.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(invalid(tr(
                    "this token is not valid: copy it again",
                    "ce jeton n'est pas valide : copie-le de nouveau",
                )));
            }
            Ok((
                serde_json::json!({ "url": url, "password": token, "category": category }),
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
        _ => Err(invalid(tr(
            "unknown source type (ics, rss, caldav, webdav, github, gitlab, or local)",
            "type de source inconnu (ics, rss, caldav, webdav, github, gitlab ou local)",
        ))),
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

/// One bounded read of settings that are not stored. The inner error is the source's answer.
async fn probe(
    cfg: &Config,
    kind: &str,
    config: &serde_json::Value,
) -> Result<anyhow::Result<crate::sources::Fetched>, SourceError> {
    let source = Source {
        id: 0,
        kind: kind.to_string(),
        name: String::new(),
        config: config.to_string(),
        enabled: true,
        schedule_hours: 0,
        last_sync_at: None,
        last_status: None,
        last_error: None,
        unreadable_note: None,
        created_at: DateTime::UNIX_EPOCH.into(),
        http_etag: None,
        http_last_modified: None,
        color: None,
    };
    let fetcher = crate::sources::fetcher(cfg, &source).map_err(SourceError::Internal)?;
    Ok(
        match tokio::time::timeout(TEST_TIMEOUT, fetcher.probe()).await {
            Ok(result) => result,
            Err(_) => Err(anyhow::anyhow!(tr(
                "source unreachable: request timed out",
                "source injoignable : délai dépassé",
            ))),
        },
    )
}

/// Why a source could not be read: the sentence to show, and the masked detail.
fn failure(kind: &str, error: &anyhow::Error) -> (String, String) {
    let friendly = helvyx_core::syncerr::explain(kind, &error.to_string());
    let message = match friendly.code {
        "unknown" => tr(
            "The source cannot be read: check the details.",
            "La source ne peut pas être lue : regarde le détail.",
        )
        .into(),
        _ => format!("{} {}", friendly.message, friendly.action),
    };
    (message, friendly.detail)
}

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
    let started = std::time::Instant::now();
    let result = probe(cfg, kind, &config).await?;
    let latency_ms = started.elapsed().as_millis() as u64;
    Ok(match result {
        Ok(fetched) => {
            let skipped = fetched.skipped_note().or(fetched.notice.clone());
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
                    0 => tr(
                        "Connected, but the source is empty.",
                        "Connexion réussie, mais la source est vide.",
                    )
                    .into(),
                    1 => tr(
                        "Connected: 1 item found.",
                        "Connexion réussie : 1 élément trouvé.",
                    )
                    .into(),
                    n => tr!(
                        "Connected: {n} items found.",
                        "Connexion réussie : {n} éléments trouvés."
                    ),
                },
                detail: (fetched.unreadable > 0)
                    .then(|| {
                        plural(
                            fetched.unreadable as i64,
                            "unreadable item",
                            "unreadable items",
                            "élément(s) illisible(s)",
                            "élément(s) illisible(s)",
                        )
                    })
                    .or(skipped),
            }
        }
        Err(e) => {
            let (message, detail) = failure(kind, &e);
            TestReport {
                ok: false,
                count: 0,
                sample_titles: Vec::new(),
                latency_ms,
                message,
                detail: Some(detail),
            }
        }
    })
}

/// The calendars of a CalDAV account, before any source exists. Nothing is stored.
pub async fn discover_calendars(
    cfg: &Config,
    input: &SourceInput,
) -> Result<Vec<Calendar>, SourceError> {
    let allow_private = cfg.sources.allow_private_ics;
    let (config, _) = checked_config("caldav", input, allow_private, None)?;
    let account = serde_json::from_value(config).map_err(|e| SourceError::Internal(e.into()))?;
    let found = tokio::time::timeout(
        TEST_TIMEOUT,
        caldav_discovery::discover(&account, allow_private),
    )
    .await
    .unwrap_or_else(|_| {
        Err(anyhow::anyhow!(tr(
            "CalDAV server unreachable: request timed out",
            "serveur CalDAV injoignable : délai dépassé",
        )))
    });
    found.map_err(|e| {
        let friendly = helvyx_core::syncerr::explain("caldav", &e.to_string());
        SourceError::Invalid(match friendly.code {
            // Names the other server: the user types its address only if they know it.
            "redirect" => format!("{} ({})", friendly.message, friendly.detail),
            _ => failure("caldav", &e).0,
        })
    })
}

/// Resolve a folder. With `roots`, the canonical path must be one of the
/// roots or inside one (symlinks are resolved first, so `..` or a link cannot
/// escape). Without `roots` (CLI), any path is accepted as before.
pub fn resolve_local_path(raw: &str, roots: Option<&[PathBuf]>) -> Result<PathBuf, SourceError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(invalid(tr("choose a folder", "choisis un dossier")));
    }
    let Some(roots) = roots else {
        return Ok(PathBuf::from(raw));
    };
    if roots.is_empty() {
        return Err(invalid(tr(
            "no allowed folders: add [sources] local_roots in config.toml",
            "aucun dossier autorisé : ajoute [sources] local_roots dans config.toml",
        )));
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(invalid(tr(
            "absolute path expected",
            "chemin absolu attendu",
        )));
    }
    let canonical = path.canonicalize().map_err(|_| {
        invalid(tr(
            "folder not found on the server",
            "dossier introuvable sur le serveur",
        ))
    })?;
    if !canonical.is_dir() {
        return Err(invalid(tr(
            "this path is not a folder",
            "ce chemin n'est pas un dossier",
        )));
    }
    let allowed = roots
        .iter()
        .filter_map(|r| r.canonicalize().ok())
        .any(|root| canonical.starts_with(&root));
    if !allowed {
        return Err(invalid(tr(
            "this folder is not inside the allowed folders",
            "ce dossier n'est pas dans les dossiers autorisés",
        )));
    }
    Ok(canonical)
}

async fn existing(
    pool: &PgPool,
    kind: &str,
    field: &str,
    value: &str,
) -> Result<Option<i64>, SourceError> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM sources WHERE kind = $1 AND json_field(config, $3) = $2 LIMIT 1",
    )
    .bind(kind)
    .bind(value)
    .bind(field)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.0))
}

async fn insert(pool: &PgPool, kind: &str, name: &str, config: String) -> Result<i64, SourceError> {
    let row: Option<(i64,)> = sqlx::query_as(
        "INSERT INTO sources (kind, name, config) VALUES ($1, $2, $3)
         ON CONFLICT (kind, md5(config)) DO NOTHING RETURNING id",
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
    pool: &PgPool,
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
    pool: &PgPool,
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
    pool: &PgPool,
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

/// Source `id` leaves its events to the others: one that holds the same event is read in full
/// next time, a 304 would hide it.
async fn release_events(tx: &mut sqlx::PgConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE sources SET http_etag = NULL, http_last_modified = NULL
         WHERE id <> $1 AND id IN (
             SELECT other.source_id FROM items other
             JOIN items mine ON mine.external_id = other.external_id
             WHERE mine.source_id = $1 AND mine.kind = 'event' AND other.kind = 'event')",
    )
    .bind(id)
    .execute(tx)
    .await?;
    Ok(())
}

/// Delete a source and (by cascade) its items, events, documents and tasks.
/// Returns its name and how many items were removed.
pub async fn remove(pool: &PgPool, data_dir: &Path, id: i64) -> Result<(String, i64), SourceError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM sources WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some((name,)) = row else {
        return Err(SourceError::NotFound);
    };
    let (items,): (i64,) = sqlx::query_as("SELECT count(*) FROM items WHERE source_id = $1")
        .bind(id)
        .fetch_one(pool)
        .await?;
    let mut tx = pool.begin().await?;
    release_events(&mut tx, id).await?;
    sqlx::query("DELETE FROM sources WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    crate::dav_secret::remove(data_dir, id);
    Ok((name, items))
}

/// Rename, re-categorise or enable/disable a source.
pub async fn update(
    pool: &PgPool,
    id: i64,
    name: Option<&str>,
    category: Option<Option<&str>>,
    enabled: Option<bool>,
    color: Option<Option<i64>>,
) -> Result<(), SourceError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT config FROM sources WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some((config,)) = row else {
        return Err(SourceError::NotFound);
    };
    if let Some(name) = name {
        let name = clean_name(name)?;
        sqlx::query("UPDATE sources SET name = $1 WHERE id = $2")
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
        sqlx::query("UPDATE sources SET config = $1, http_etag = NULL, http_last_modified = NULL WHERE id = $2")
            .bind(value.to_string())
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(enabled) = enabled {
        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE sources SET enabled = $1 WHERE id = $2")
            .bind(enabled)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if !enabled {
            release_events(&mut tx, id).await?;
        }
        tx.commit().await?;
    }
    if let Some(color) = color {
        sqlx::query("UPDATE sources SET color = $1 WHERE id = $2")
            .bind(clean_color(color)?)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Change the address, login or password of a source that is read over the network. A field
/// left empty keeps its value. The source, its items, tasks and notes stay; nothing changes
/// unless the new settings could be read. The caller holds the sync lock.
pub async fn replace(
    cfg: &Config,
    pool: &PgPool,
    id: i64,
    input: SourceInput,
    confirm: bool,
) -> Result<(), SourceError> {
    let source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(SourceError::NotFound)?;
    let kind = source.kind.as_str();
    let data_dir = &cfg.paths.data_dir;
    let allow_private = cfg.sources.allow_private_ics;
    let old: serde_json::Value =
        serde_json::from_str(&source.config).map_err(|e| SourceError::Internal(e.into()))?;
    let old_url = old["url"].as_str().unwrap_or_default();
    let mut input = SourceInput {
        url: input.url.filter(|v| !v.trim().is_empty()),
        username: input.username.filter(|v| !v.trim().is_empty()),
        password: input.password.filter(|v| !v.is_empty()),
        ..Default::default()
    };
    let mut old_password = None;
    match kind {
        "ics" | "rss" => {}
        "caldav" | "webdav" | "github" | "gitlab" => {
            if input.url.is_none() && input.username.is_none() && input.password.is_none() {
                return Err(invalid(tr(
                    "enter the new address, username, or password",
                    "donne la nouvelle adresse, l'identifiant ou le mot de passe",
                )));
            }
            let url =
                normalize_dav_url(kind, input.url.as_deref().unwrap_or(old_url), allow_private)?;
            old_password = crate::dav_secret::full_config(data_dir, &source)
                .ok()
                .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
                .and_then(|c| c["password"].as_str().map(str::to_string));
            if input.password.is_none() {
                // The stored password belongs to the old server: never send it to another one.
                let origin = |u: &str| url::Url::parse(u).ok().map(|u| u.origin());
                if origin(&url) != origin(old_url) {
                    return Err(invalid(tr(
                        "this address is on another server: also enter the password",
                        "cette adresse est sur un autre serveur : donne aussi le mot de passe",
                    )));
                }
                input.password = old_password.clone();
            }
            input.url = Some(url);
            if input.username.is_none() {
                input.username = old["username"].as_str().map(str::to_string);
            }
        }
        _ => {
            return Err(invalid(tr(
                "this source has no link to replace",
                "cette source n'a pas de lien à remplacer",
            )));
        }
    }
    let (mut config, key) = checked_config(kind, &input, allow_private, None)?;
    let url = config[key].as_str().unwrap_or_default().to_string();
    if let Some(other) = existing(pool, kind, key, &url).await?
        && other != id
    {
        return Err(SourceError::Duplicate(other));
    }

    let fetched = probe(cfg, kind, &config)
        .await?
        .map_err(|e| SourceError::Invalid(failure(kind, &e).0))?;
    if url != old_url && !confirm {
        let found: Vec<String> = fetched
            .items
            .unwrap_or_default()
            .into_iter()
            .map(|i| i.external_id)
            .chain(fetched.keep)
            // As stored: PostgreSQL would refuse the whole list.
            .map(|id| id.replace('\0', ""))
            .collect();
        let unrelated: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM items WHERE source_id = $1)
             AND NOT EXISTS (SELECT 1 FROM items WHERE source_id = $1 AND external_id = ANY($2))",
        )
        .bind(id)
        .bind(found)
        .fetch_one(pool)
        .await?;
        if unrelated {
            return Err(SourceError::Unrelated);
        }
    }

    let password = config.as_object_mut().and_then(|c| c.remove("password"));
    let mut tx = pool.begin().await?;
    // Read again under the lock: the category may have changed during the test.
    let stored: String = sqlx::query_scalar("SELECT config FROM sources WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(SourceError::NotFound)?;
    let stored: serde_json::Value =
        serde_json::from_str(&stored).map_err(|e| SourceError::Internal(e.into()))?;
    config["category"] = stored["category"].clone();
    // The validators and the last error belong to the old address.
    sqlx::query(
        "UPDATE sources SET config = $1, http_etag = NULL, http_last_modified = NULL,
         last_status = NULL, last_error = NULL WHERE id = $2",
    )
    .bind(config.to_string())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    // Password first, address second: a crash in between never sends the old password to
    // the new server.
    if let Some(password) = password.as_ref().and_then(|p| p.as_str()) {
        crate::dav_secret::store(data_dir, id, password).map_err(SourceError::Internal)?;
    }
    if let Err(e) = tx.commit().await {
        if let Some(old) = old_password {
            crate::dav_secret::store(data_dir, id, &old).map_err(SourceError::Internal)?;
        }
        return Err(e.into());
    }
    Ok(())
}

pub use helvyx_core::mask::{mask_urls, url_hint};

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "ics" => tr("ICS calendar", "Calendrier ICS"),
        "local" => tr("Folder", "Dossier"),
        "rss" => tr("RSS feed", "Flux RSS"),
        "caldav" => tr("CalDAV calendar", "Agenda CalDAV"),
        "webdav" => tr("WebDAV folder", "Dossier WebDAV"),
        "github" => "GitHub",
        "gitlab" => "GitLab",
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
    pub last_sync_at: Option<Stamp>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    /// `last_error` in plain French with a next step; the raw text is its `detail` (#28).
    pub last_error_info: Option<helvyx_core::syncerr::Friendly>,
    /// Warning from the last full read (unreadable events), shown as a warning, not an error.
    pub unreadable_note: Option<String>,
    pub items: i64,
    pub events: i64,
    /// Its events whose repeat cannot be read (rule out of the subset, or `RDATE`): some dates are missing.
    pub unsupported_repeats: usize,
    pub documents: i64,
    pub created_at: Stamp,
    /// Next automatic sync (filled by the API; `None` when disabled).
    pub next_sync_at: Option<Stamp>,
    /// Chosen calendar hue; `None` for the automatic colour.
    pub color: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SourceRow {
    id: i64,
    kind: String,
    name: String,
    config: String,
    enabled: bool,
    last_sync_at: Option<Stamp>,
    last_status: Option<String>,
    last_error: Option<String>,
    unreadable_note: Option<String>,
    created_at: Stamp,
    items: i64,
    events: i64,
    /// Events with extra dates (`RDATE`), then the rules of the others.
    rdate_events: i64,
    rules: Vec<String>,
    documents: i64,
    color: Option<String>,
}

fn to_view(r: SourceRow) -> SourceView {
    let cfg: serde_json::Value = serde_json::from_str(&r.config).unwrap_or_default();
    let category = cfg["category"].as_str().map(str::to_string);
    let location = match r.kind.as_str() {
        "ics" | "rss" | "caldav" | "webdav" | "github" | "gitlab" => {
            cfg["url"].as_str().map(url_hint).unwrap_or_default()
        }
        "local" => cfg["path"].as_str().unwrap_or_default().to_string(),
        _ => String::new(),
    };
    let last_error_info = r
        .last_error
        .as_deref()
        .map(|e| helvyx_core::syncerr::explain(&r.kind, &mask_urls(e)));
    let unread_rules = r
        .rules
        .iter()
        .filter(|rule| RRule::parse(rule, chrono_tz::UTC).is_err())
        .count();
    SourceView {
        id: r.id,
        kind_label: kind_label(&r.kind),
        kind: r.kind,
        name: r.name,
        category,
        enabled: r.enabled,
        location,
        last_sync_at: r.last_sync_at,
        last_status: r.last_status,
        last_error: r.last_error.as_deref().map(mask_urls),
        last_error_info,
        unreadable_note: r.unreadable_note,
        items: r.items,
        events: r.events,
        unsupported_repeats: r.rdate_events as usize + unread_rules,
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
        (SELECT count(*) FROM events e JOIN items i ON e.item_id = i.id
         WHERE i.source_id = s.id AND e.has_rdate AND e.trashed_at IS NULL AND NOT e.purged) AS rdate_events,
        ARRAY(SELECT e.rrule FROM events e JOIN items i ON e.item_id = i.id
              WHERE i.source_id = s.id AND e.rrule IS NOT NULL AND NOT e.has_rdate
                AND e.trashed_at IS NULL AND NOT e.purged) AS rules,
        (SELECT count(*) FROM documents d JOIN items i ON d.item_id = i.id WHERE i.source_id = s.id) AS documents,
        s.color
     FROM sources s";

pub async fn list_views(pool: &PgPool) -> Result<Vec<SourceView>, SourceError> {
    let rows: Vec<SourceRow> = sqlx::query_as(AssertSqlSafe(format!("{VIEW_SQL} ORDER BY s.id")))
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(to_view).collect())
}

pub async fn view(pool: &PgPool, id: i64) -> Result<SourceView, SourceError> {
    let row: Option<SourceRow> =
        sqlx::query_as(AssertSqlSafe(format!("{VIEW_SQL} WHERE s.id = $1")))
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
    use crate::sources::ics::fake;

    async fn pool() -> PgPool {
        helvyx_core::testdb::pool().await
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
            let link = root.join("link");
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

        sqlx::query("UPDATE sources SET last_error = $1 WHERE id = $2")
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
    async fn an_access_token_is_in_its_own_file_and_never_shown() {
        let pool = pool().await;
        let dir = std::env::temp_dir().join(format!("helvyx-token-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let input = |url: &str, token: &str| SourceInput {
            url: Some(url.into()),
            password: Some(token.into()),
            ..Default::default()
        };
        for (url, token) in [
            ("", ""),
            ("", "deux mots"),
            ("http://git.ex.ch/", "test-jeton"),
            ("https://10.0.0.51/", "test-jeton"), // verify-pr: ignore
        ] {
            let r = add(&pool, &dir, "X", "gitlab", &input(url, token), false, None).await;
            assert!(matches!(r, Err(SourceError::Invalid(_))), "{url} {token}");
        }
        for (kind, url, stored) in [
            // The address of GitHub is fixed: a typed one never receives the token.
            ("github", "https://evil.example.ch/", forge::GITHUB_URL),
            ("gitlab", "", forge::GITLAB_URL),
            ("gitlab", "https://git.ex.ch/sub", "https://git.ex.ch/sub/"),
        ] {
            let id = add(
                &pool,
                &dir,
                "Code",
                kind,
                &input(url, " test-jeton\n"),
                false,
                None,
            )
            .await
            .unwrap();
            let config: String = sqlx::query_scalar("SELECT config FROM sources WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert!(config.contains(&format!("\"{stored}\"")), "{config}");
            assert!(!config.contains("test-jeton"), "{config}");
            let file = dir.join("source-secrets").join(id.to_string());
            assert_eq!(std::fs::read_to_string(file).unwrap(), "test-jeton");
            let source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = $1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
            let mut cfg = Config::default();
            cfg.paths.data_dir = dir.clone();
            assert_eq!(crate::sources::fetcher(&cfg, &source).unwrap().kind(), kind);
        }
        let json = serde_json::to_string(&list_views(&pool).await.unwrap()).unwrap();
        assert!(
            json.contains("git.ex.ch") && !json.contains("test-jeton"),
            "{json}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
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
        let (config,): (String,) = sqlx::query_as("SELECT config FROM sources WHERE id = $1")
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
        let (config,): (String,) = sqlx::query_as("SELECT config FROM sources WHERE id = $1")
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

    /// A CalDAV answer with one future event per UID.
    fn agenda(uids: &[&str]) -> String {
        let events: String = uids
            .iter()
            .map(|uid| {
                format!(
                    "BEGIN:VEVENT\nUID:{uid}\nSUMMARY:{uid}\nDTSTART:20990501T080000Z\nEND:VEVENT\n"
                )
            })
            .collect();
        fake::http(
            "207 Multi-Status",
            &format!(
                r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/c/1.ics</d:href><d:propstat><d:prop><c:calendar-data>BEGIN:VCALENDAR
{events}END:VCALENDAR</c:calendar-data></d:prop></d:propstat></d:response></d:multistatus>"#
            ),
        )
    }

    fn input(url: Option<String>, password: Option<&str>) -> SourceInput {
        SourceInput {
            url,
            password: password.map(Into::into),
            ..Default::default()
        }
    }

    /// An engine with one synced CalDAV source holding the events `a` and `b`.
    async fn synced_agenda(name: &str) -> (crate::Engine, PgPool, i64) {
        let mut cfg = Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-replace-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cfg.paths.data_dir);
        cfg.notifications.desktop = false;
        cfg.sources.allow_private_ics = true;
        let pool = pool().await;
        let (base, _) = fake::server(vec![agenda(&["a", "b"])]);
        let first = SourceInput {
            url: Some(format!("{base}/c/")),
            username: Some("alice".into()),
            password: Some("OLDSECRET".into()),
            category: Some("École".into()),
            ..Default::default()
        };
        let dir = cfg.paths.data_dir.clone();
        let id = add(&pool, &dir, "Cours", "caldav", &first, true, None)
            .await
            .unwrap();
        let (tx, _) = tokio::sync::broadcast::channel(8);
        let notifier = helvyx_notify::Notifier::new(cfg.notifications.clone());
        let engine = crate::Engine::new(cfg.into(), pool.clone(), notifier, tx);
        assert_eq!(engine.sync_all().await[0].1.new, 2);
        (engine, pool, id)
    }

    /// Everything a refused replacement must leave alone.
    async fn state(engine: &crate::Engine, id: i64) -> (String, String) {
        let config = sqlx::query_scalar("SELECT config FROM sources WHERE id = $1")
            .bind(id)
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        let file = engine
            .cfg
            .paths
            .data_dir
            .join(format!("source-secrets/{id}"));
        (config, std::fs::read_to_string(file).unwrap())
    }

    #[tokio::test]
    async fn a_replaced_link_keeps_the_source_its_items_tasks_and_notes() {
        let (engine, pool, id) = synced_agenda("keep").await;
        let items = || async {
            sqlx::query_as::<_, (i64, String)>("SELECT id, external_id FROM items ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        let before = items().await;
        for (sql, item) in [
            (
                "INSERT INTO tasks (title, item_id) VALUES ('Réviser', $1)",
                before[0].0,
            ),
            (
                "INSERT INTO notes (title, body_md, item_id) VALUES ('Note', 'x', $1)",
                before[1].0,
            ),
        ] {
            sqlx::query(sql).bind(item).execute(&pool).await.unwrap();
        }
        sqlx::query("UPDATE sources SET http_etag = 'v', last_status = 'error', last_error = 'x'")
            .execute(&pool)
            .await
            .unwrap();

        // The new address only holds `a`; `b` has a note.
        let (base, seen) = fake::server(vec![agenda(&["a"])]);
        replace(
            &engine.cfg,
            &pool,
            id,
            input(Some(format!("{base}/new")), Some("NEWSECRET")),
            false,
        )
        .await
        .unwrap();
        let (config, password) = state(&engine, id).await;
        assert!(config.contains(&format!("{base}/new/")), "{config}");
        assert!(
            config.contains("alice") && config.contains("École"),
            "{config}"
        );
        assert!(!config.contains("SECRET"), "{config}");
        assert_eq!(password, "NEWSECRET");
        let clean: (Option<String>, Option<String>, Option<String>) =
            sqlx::query_as("SELECT http_etag, last_status, last_error FROM sources")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(clean, (None, None, None));

        let outcome = engine.sync_all().await;
        assert_eq!((outcome[0].1.new, &outcome[0].1.error), (0, &None));
        assert_eq!(items().await, before);
        let linked: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM tasks WHERE item_id IS NOT NULL)
                  + (SELECT count(*) FROM notes WHERE item_id IS NOT NULL)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(linked, 2);
        assert_eq!(seen.lock().unwrap().len(), 2);

        // Only the password: the address stays.
        replace(
            &engine.cfg,
            &pool,
            id,
            input(None, Some("THIRDSECRET")),
            false,
        )
        .await
        .unwrap();
        assert_eq!(state(&engine, id).await, (config, "THIRDSECRET".into()));
        let _ = std::fs::remove_dir_all(&engine.cfg.paths.data_dir);
    }

    #[tokio::test]
    async fn a_refused_replacement_changes_nothing() {
        let (engine, pool, id) = synced_agenda("refused").await;
        let before = state(&engine, id).await;
        let try_with = |new: SourceInput, confirm: bool| {
            let (cfg, pool) = (engine.cfg.clone(), pool.clone());
            async move { replace(&cfg, &pool, id, new, confirm).await }
        };

        // Another server without its password: it is not even contacted.
        let (other, seen) = fake::server(vec![agenda(&["a"])]);
        let r = try_with(input(Some(format!("{other}/c/")), None), true).await;
        assert!(matches!(&r, Err(SourceError::Invalid(m)) if m.contains("password")));
        assert!(seen.lock().unwrap().is_empty());

        let (locked, _) = fake::server(vec![fake::http("401 Unauthorized", "NEWSECRET")]);
        let r = try_with(input(Some(format!("{locked}/c/")), Some("NEWSECRET")), true).await;
        let Err(SourceError::Invalid(message)) = r else {
            panic!("a refused login must be refused");
        };
        assert!(message.contains("password"), "{message}");
        assert!(
            !message.contains("NEWSECRET") && !message.contains("127.0.0.1"),
            "{message}"
        );

        // Another agenda, or an empty one: ask first.
        for uids in [&["z"][..], &[]] {
            let (base, _) = fake::server(vec![agenda(uids)]);
            let r = try_with(input(Some(format!("{base}/c/")), Some("NEWSECRET")), false).await;
            assert!(matches!(r, Err(SourceError::Unrelated)), "{uids:?}");
        }
        for url in [
            "http://192.0.2.1/c/",
            "http://cloud.example.ch/c/",
            "file:///etc/passwd",
            "https://a:b@cloud.example.ch/",
        ] {
            let r = try_with(input(Some(url.into()), Some("NEWSECRET")), true).await;
            assert!(matches!(r, Err(SourceError::Invalid(_))), "{url}");
        }
        assert!(matches!(
            try_with(input(None, None), true).await,
            Err(SourceError::Invalid(_))
        ));
        assert_eq!(state(&engine, id).await, before);

        // Confirmed: done.
        let (base, _) = fake::server(vec![agenda(&["z"])]);
        try_with(input(Some(format!("{base}/c/")), Some("NEWSECRET")), true)
            .await
            .unwrap();
        assert_eq!(state(&engine, id).await.1, "NEWSECRET");

        // The password cannot be written: the old address stays.
        let (config, _) = state(&engine, id).await;
        let dir = engine.cfg.paths.data_dir.join("source-secrets");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "").unwrap();
        let (base, _) = fake::server(vec![agenda(&["z"])]);
        let r = try_with(input(Some(format!("{base}/c/")), Some("X")), true).await;
        assert!(matches!(r, Err(SourceError::Internal(_))));
        let now: String = sqlx::query_scalar("SELECT config FROM sources")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(now, config);
        let _ = std::fs::remove_dir_all(&engine.cfg.paths.data_dir);
    }

    #[tokio::test]
    async fn a_replaced_address_passes_the_same_checks_as_a_new_one() {
        let pool = pool().await;
        let cfg = Config::default();
        let url = "https://moodle.ex.ch/cal.ics?authtoken=SECRET";
        let id = add_ics(&pool, &no_dir(), "Moodle", url, None, false)
            .await
            .unwrap();
        let other = add_ics(
            &pool,
            &no_dir(),
            "Bis",
            "https://b.ex.ch/x.ics",
            None,
            false,
        )
        .await
        .unwrap();
        for bad in [
            "https://127.0.0.1/x.ics",
            "https://[::1]/x.ics",
            "https://10.0.0.5/x.ics", // verify-pr: ignore
            "https://nas.local/x.ics",
            "http://moodle.ex.ch/x.ics",
            "",
        ] {
            let r = replace(&cfg, &pool, id, input(Some(bad.into()), None), true).await;
            assert!(matches!(r, Err(SourceError::Invalid(_))), "{bad}");
        }
        let same = input(Some("https://b.ex.ch/x.ics".into()), None);
        let r = replace(&cfg, &pool, id, same, true).await;
        assert!(matches!(r, Err(SourceError::Duplicate(d)) if d == other));

        let folder = add_local(&pool, &no_dir(), "Notes", "/srv/notes", None, None)
            .await
            .unwrap();
        let r = replace(&cfg, &pool, folder, input(Some(url.into()), None), true).await;
        assert!(matches!(r, Err(SourceError::Invalid(_))));
        let r = replace(&cfg, &pool, 9999, input(Some(url.into()), None), true).await;
        assert!(matches!(r, Err(SourceError::NotFound)));
    }
}
