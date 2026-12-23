//! Notes (#26): Markdown notes with tags, pinning, full-text search, a
//! sanitized preview (the docs viewer's renderer) and section settings.

use crate::tasks::{clean_category, nullable};
use crate::{AppError, AppState, documents_view};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use helvyx_core::db;
use helvyx_core::models::Note;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_BODY: usize = 200_000;
const MAX_TAGS: usize = 20;
const SETTINGS_KEY: &str = "notes_settings";

/// Note columns with the titles of the linked event and document.
/// An event deleted for good stays as a tombstone (`purged`): its title is not shown.
const NOTE_SELECT: &str = "SELECT n.*,
    (SELECT e.title FROM events e WHERE e.id = n.event_id AND e.purged = 0) AS event_title,
    (SELECT d.title FROM documents d WHERE d.id = n.document_id) AS document_title
    FROM notes n";

async fn check_links(
    pool: &sqlx::SqlitePool,
    event_id: Option<i64>,
    document_id: Option<i64>,
) -> Result<(), AppError> {
    if let Some(id) = event_id
        && !crate::events::exists(pool, id).await?
    {
        return Err(AppError::bad("événement lié introuvable"));
    }
    if let Some(id) = document_id
        && !crate::events::document_exists(pool, id).await?
    {
        return Err(AppError::bad("document lié introuvable"));
    }
    Ok(())
}

/// Lowercase, trimmed, no `#`, 1-40 chars, unique, at most 20.
fn clean_tags(raw: Vec<String>) -> Result<Vec<String>, AppError> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw {
        let tag = tag.trim().trim_start_matches('#').trim().to_lowercase();
        if tag.is_empty() || out.contains(&tag) {
            continue;
        }
        if tag.chars().count() > 40 {
            return Err(AppError::bad("une étiquette fait 40 caractères au maximum"));
        }
        out.push(tag);
    }
    if out.len() > MAX_TAGS {
        return Err(AppError::bad("20 étiquettes au maximum par note"));
    }
    Ok(out)
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.chars().count() > 160 {
        return Err(AppError::bad("le titre fait 160 caractères au maximum"));
    }
    Ok(if t.is_empty() {
        "Sans titre".into()
    } else {
        t.into()
    })
}

/// Sort key for titles: case and accents folded, so « Étude » sorts with the E.
fn title_key(raw: &str) -> String {
    let mut key = String::with_capacity(raw.len());
    for c in raw.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => key.push('a'),
            'ç' => key.push('c'),
            'è' | 'é' | 'ê' | 'ë' => key.push('e'),
            'ì' | 'í' | 'î' | 'ï' => key.push('i'),
            'ñ' => key.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => key.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => key.push('u'),
            'ý' | 'ÿ' => key.push('y'),
            'œ' => key.push_str("oe"),
            'æ' => key.push_str("ae"),
            other => key.push(other),
        }
    }
    key
}

fn clean_body(raw: &str) -> Result<(), AppError> {
    if raw.chars().count() > MAX_BODY {
        return Err(AppError::bad(
            "la note est trop longue (200 000 caractères)",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct ListQuery {
    q: Option<String>,
    tag: Option<String>,
    sort: Option<String>,
    event_id: Option<i64>,
    category: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    let settings = load_settings(&state).await?;
    let sort = q.sort.as_deref().unwrap_or(&settings.sort);
    let order = match sort {
        // Titles are ordered in Rust below (accent-aware), not by SQLite's ASCII-only NOCASE.
        "title" => "n.pinned DESC, n.id DESC",
        "updated" => "n.pinned DESC, julianday(n.updated_at) DESC, n.id DESC",
        _ => return Err(AppError::bad("tri invalide (updated ou title)")),
    };
    // Every word is a quoted prefix term: user text never reaches FTS syntax.
    let fts = q.q.as_deref().map(|s| {
        s.split_whitespace()
            .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ")
    });
    let fts = fts.filter(|s| !s.is_empty());
    let tag = q.tag.as_deref().map(|t| t.trim().to_lowercase());
    let category = q
        .category
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let mut notes: Vec<Note> = sqlx::query_as(&format!(
        "{NOTE_SELECT}
         WHERE (? IS NULL OR n.id IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?))
           AND (? IS NULL OR EXISTS (SELECT 1 FROM json_each(n.tags) WHERE value = ?))
           AND (? IS NULL OR n.event_id = ?)
           AND (? IS NULL OR n.category = ?)
         ORDER BY {order} LIMIT 500"
    ))
    .bind(&fts)
    .bind(&fts)
    .bind(&tag)
    .bind(&tag)
    .bind(q.event_id)
    .bind(q.event_id)
    .bind(category)
    .bind(category)
    .fetch_all(&state.pool)
    .await?;
    if sort == "title" {
        notes.sort_by_cached_key(|n| {
            (
                std::cmp::Reverse(n.pinned),
                title_key(&n.title),
                std::cmp::Reverse(n.id),
            )
        });
    }
    let all_tags: Vec<(String, i64)> = sqlx::query_as(
        "SELECT value, count(*) FROM notes, json_each(notes.tags) GROUP BY value ORDER BY 2 DESC, 1",
    )
    .fetch_all(&state.pool)
    .await?;
    let notes: Vec<Note> = notes.into_iter().map(Note::versioned).collect();
    Ok(Json(json!({
        "notes": notes,
        "tags": all_tags.into_iter().map(|(t, n)| json!({"tag": t, "count": n})).collect::<Vec<_>>(),
        "sort": sort,
    })))
}

#[derive(Deserialize)]
pub struct NoteReq {
    title: Option<String>,
    #[serde(default)]
    body_md: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    pinned: bool,
    item_id: Option<i64>,
    document_id: Option<i64>,
    event_id: Option<i64>,
    category: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    Json(req): Json<NoteReq>,
) -> Result<Json<Note>, AppError> {
    clean_body(&req.body_md)?;
    let title = clean_title(req.title.as_deref().unwrap_or(""))?;
    let tags = serde_json::to_string(&clean_tags(req.tags)?).map_err(AppError::internal)?;
    let category = clean_category(req.category)?.unwrap_or_default();
    check_links(&state.pool, req.event_id, req.document_id).await?;
    let mut tx = state.pool.begin_with("BEGIN IMMEDIATE").await?;
    let id = sqlx::query(
        "INSERT INTO notes (item_id, document_id, title, body_md, tags, pinned, event_id, category)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req.item_id)
    .bind(req.document_id)
    .bind(title)
    .bind(&req.body_md)
    .bind(tags)
    .bind(req.pinned)
    .bind(req.event_id)
    .bind(category)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let note = load(&mut *tx, id).await?;
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(note))
}

async fn load(db: impl sqlx::SqliteExecutor<'_>, id: i64) -> Result<Note, AppError> {
    sqlx::query_as(&format!("{NOTE_SELECT} WHERE n.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .map(Note::versioned)
        .ok_or_else(AppError::not_found)
}

#[derive(Deserialize)]
pub struct NotePatch {
    title: Option<String>,
    body_md: Option<String>,
    tags: Option<Vec<String>>,
    pinned: Option<bool>,
    /// `null` removes the link (or the category); absent leaves it unchanged.
    #[serde(default, deserialize_with = "nullable")]
    event_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    document_id: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    category: Option<Option<String>>,
    /// The `version` the page started from. Given and no longer the stored one: 409, nothing written.
    base_version: Option<String>,
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<NotePatch>,
) -> Result<Response, AppError> {
    if let Some(body) = &p.body_md {
        clean_body(body)?;
    }
    let title = p.title.as_deref().map(clean_title).transpose()?;
    let tags = p
        .tags
        .map(clean_tags)
        .transpose()?
        .map(|t| serde_json::to_string(&t))
        .transpose()
        .map_err(AppError::internal)?;
    let category = p
        .category
        .map(clean_category)
        .transpose()?
        .map(Option::unwrap_or_default);
    check_links(&state.pool, p.event_id.flatten(), p.document_id.flatten()).await?;
    // Check, write and reply in one write transaction: of two requests at once, the second sees the
    // first. The reply never carries the version of someone else's later write.
    let mut tx = state.pool.begin_with("BEGIN IMMEDIATE").await?;
    let current = load(&mut *tx, id).await?;
    if p.base_version.is_some_and(|base| base != current.version) {
        let error = "cette note a été modifiée ailleurs : rien n'a été enregistré";
        let body = Json(json!({ "error": error, "note": current }));
        return Ok((StatusCode::CONFLICT, body).into_response());
    }
    sqlx::query(
        "UPDATE notes SET title = coalesce(?, title), body_md = coalesce(?, body_md),
         tags = coalesce(?, tags), pinned = coalesce(?, pinned),
         event_id = CASE WHEN ? THEN ? ELSE event_id END,
         document_id = CASE WHEN ? THEN ? ELSE document_id END,
         category = coalesce(?, category),
         updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE id = ?",
    )
    .bind(title)
    .bind(&p.body_md)
    .bind(tags)
    .bind(p.pinned)
    .bind(p.event_id.is_some())
    .bind(p.event_id.flatten())
    .bind(p.document_id.is_some())
    .bind(p.document_id.flatten())
    .bind(category)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let note = load(&mut *tx, id).await?;
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(note).into_response())
}

pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    sqlx::query("DELETE FROM notes WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct RenderReq {
    body_md: String,
}

/// Escapes LIKE wildcards so a name is matched literally (used with `ESCAPE '\'`).
fn like_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Names a `[[link]]` may resolve to: every note title and document title (file names).
/// A body without `[[` has no links, so it skips the title query.
pub async fn link_names(pool: &sqlx::SqlitePool, body: &str) -> Result<HashSet<String>, AppError> {
    if !body.contains("[[") {
        return Ok(HashSet::new());
    }
    let titles: Vec<String> =
        sqlx::query_scalar("SELECT title FROM notes UNION ALL SELECT title FROM documents")
            .fetch_all(pool)
            .await?;
    Ok(documents_view::known_link_names(
        titles.iter().map(String::as_str),
    ))
}

/// Sanitized HTML of a draft, same renderer as the docs viewer (wikilinks included).
pub async fn render(
    State(state): State<AppState>,
    Json(req): Json<RenderReq>,
) -> Result<Json<Value>, AppError> {
    clean_body(&req.body_md)?;
    let known = link_names(&state.pool, &req.body_md).await?;
    Ok(Json(json!({
        "html": documents_view::render_markdown(&req.body_md, Some(&known))
    })))
}

/// Notes that link to this one (`[[title]]`, any alias or heading), newest first.
pub async fn backlinks(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let note = load(&state.pool, id).await?;
    let mut found = Vec::new();
    let stem = documents_view::link_search_stem(&note.title);
    if !stem.is_empty() {
        // SQL keeps only notes whose body contains the name (LIKE is ASCII case-insensitive, which matches
        // link matching); the exact check then reads the links. A non-ASCII name cannot be folded in SQL,
        // so it scans every note that has a link.
        let candidates: Vec<(i64, String, String)> = if stem.is_ascii() {
            sqlx::query_as(
                "SELECT id, title, body_md FROM notes
                 WHERE id != ? AND body_md LIKE '%[[%' AND body_md LIKE ? ESCAPE '\\'
                 ORDER BY julianday(updated_at) DESC, id DESC",
            )
            .bind(id)
            .bind(format!("%{}%", like_escape(&stem)))
            .fetch_all(&state.pool)
            .await?
        } else {
            sqlx::query_as(
                "SELECT id, title, body_md FROM notes
                 WHERE id != ? AND body_md LIKE '%[[%'
                 ORDER BY julianday(updated_at) DESC, id DESC",
            )
            .bind(id)
            .fetch_all(&state.pool)
            .await?
        };
        for (other, title, body) in candidates {
            let links = documents_view::link_target_keys(&body);
            if links
                .iter()
                .any(|key| documents_view::link_matches(key, &note.title))
            {
                found.push(json!({ "id": other, "title": title }));
            }
        }
    }
    Ok(Json(json!({ "notes": found })))
}

/// Longest `[[name]]` the resolver accepts.
const MAX_LINK_NAME: usize = 200;

#[derive(Deserialize)]
pub struct ResolveQuery {
    name: String,
}

/// Where a `[[name]]` points: a note first, then a document (file name, case-insensitive).
pub async fn resolve(
    State(state): State<AppState>,
    Query(q): Query<ResolveQuery>,
) -> Result<Json<Value>, AppError> {
    // Longer names cannot be a note or file title (titles are capped at 160 characters).
    if q.name.chars().count() > MAX_LINK_NAME {
        return Ok(Json(json!({ "match": null })));
    }
    let key = documents_view::link_key(&q.name);
    if key.is_empty() {
        return Ok(Json(json!({ "match": null })));
    }
    // One query over notes then documents. Every title that matches contains the key's stem, so SQL keeps
    // only those rows; the exact rule (full name or file name without extension) runs on them, notes first.
    let stem = documents_view::link_search_stem(&key);
    let pattern = if stem.is_ascii() {
        format!("%{}%", like_escape(&stem))
    } else {
        "%".to_string()
    };
    let rows: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT kind, id, title FROM (
             SELECT 'note' AS kind, id, title FROM notes
             UNION ALL SELECT 'document' AS kind, id, title FROM documents
         ) WHERE title LIKE ? ESCAPE '\\'
         ORDER BY CASE kind WHEN 'note' THEN 0 ELSE 1 END, id",
    )
    .bind(pattern)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        match rows
            .iter()
            .find(|(_, _, title)| documents_view::link_matches(&key, title))
        {
            Some((kind, id, _)) => json!({ "match": { "kind": kind, "id": id } }),
            None => json!({ "match": null }),
        },
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default)]
struct NoteSettings {
    /// "updated" or "title".
    sort: String,
    /// Markdown a new note starts with.
    template: String,
}

impl Default for NoteSettings {
    fn default() -> Self {
        Self {
            sort: "updated".into(),
            template: String::new(),
        }
    }
}

async fn load_settings(state: &AppState) -> Result<NoteSettings, AppError> {
    let raw = db::get_setting(&state.pool, SETTINGS_KEY)
        .await
        .map_err(AppError::internal)?;
    Ok(raw
        .and_then(|r| serde_json::from_str(&r).ok())
        .filter(|s: &NoteSettings| matches!(s.sort.as_str(), "updated" | "title"))
        .unwrap_or_default())
}

pub async fn get_settings(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!(load_settings(&state).await?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    sort: Option<String>,
    template: Option<String>,
}

pub async fn put_settings(
    State(state): State<AppState>,
    Json(p): Json<SettingsPatch>,
) -> Result<Json<Value>, AppError> {
    let mut s = load_settings(&state).await?;
    if let Some(sort) = p.sort {
        if !matches!(sort.as_str(), "updated" | "title") {
            return Err(AppError::bad("tri invalide (updated ou title)"));
        }
        s.sort = sort;
    }
    if let Some(template) = p.template {
        if template.len() > 20_000 {
            return Err(AppError::bad("le modèle est trop long (20 000 caractères)"));
        }
        s.template = template;
    }
    db::set_setting(
        &state.pool,
        SETTINGS_KEY,
        &serde_json::to_string(&s).map_err(AppError::internal)?,
    )
    .await
    .map_err(AppError::internal)?;
    Ok(Json(json!(s)))
}
