//! Notes (#26): Markdown notes with tags, pinning, full-text search, a
//! sanitized preview (the docs viewer's renderer) and section settings.

use crate::tasks::{
    clean_category, literal_sql, nullable, only_words, page, search_sql, total_count,
};
use crate::{AppError, AppState, documents_view};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use helvyx_core::db;
use helvyx_core::lang::tr;
use helvyx_core::models::Note;
use helvyx_core::stamp::Stamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use std::collections::HashSet;

const MAX_BODY: usize = 200_000;
const MAX_TAGS: usize = 20;
/// Stored, and compared by the page (notes.js, knowledge.js): the same in every language.
const UNTITLED: &str = "Sans titre";
const SETTINGS_KEY: &str = "notes_settings";

/// Note columns with the titles of the linked event and document.
/// An event deleted for good stays as a tombstone (`purged`): its title is not shown.
/// Not `n.*`: the search vector is as long as the note.
const NOTE_SELECT: &str =
    "SELECT n.id, n.item_id, n.document_id, n.title, n.body_md, n.tags, n.pinned,
    n.created_at, n.updated_at, n.event_id, n.category,
    (SELECT e.title FROM events e WHERE e.id = n.event_id AND NOT e.purged) AS event_title,
    (SELECT d.title FROM documents d WHERE d.id = n.document_id) AS document_title
    FROM notes n";

async fn check_links(
    pool: &sqlx::PgPool,
    event_id: Option<i64>,
    document_id: Option<i64>,
) -> Result<(), AppError> {
    if let Some(id) = event_id
        && !crate::events::exists(pool, id).await?
    {
        return Err(AppError::bad(tr(
            "linked event not found",
            "événement lié introuvable",
        )));
    }
    if let Some(id) = document_id
        && !crate::events::document_exists(pool, id).await?
    {
        return Err(AppError::bad(tr(
            "linked document not found",
            "document lié introuvable",
        )));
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
            return Err(AppError::bad(tr(
                "a tag is 40 characters at most",
                "une étiquette fait 40 caractères au maximum",
            )));
        }
        out.push(tag);
    }
    if out.len() > MAX_TAGS {
        return Err(AppError::bad(tr(
            "20 tags at most per note",
            "20 étiquettes au maximum par note",
        )));
    }
    Ok(out)
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.chars().count() > 160 {
        return Err(AppError::bad(tr(
            "the title is 160 characters at most",
            "le titre fait 160 caractères au maximum",
        )));
    }
    Ok(if t.is_empty() {
        UNTITLED.into()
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
        return Err(AppError::bad(tr(
            "the note is too long (200,000 characters)",
            "la note est trop longue (200 000 caractères)",
        )));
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
    limit: Option<i64>,
    offset: Option<i64>,
}

/// Where a text with a sign is looked for as written.
const AS_WRITTEN: [&str; 3] = ["n.title", "n.body_md", "json_list(n.tags)"];

/// Every note that matches, without its body: the list counts them, sorts them, then loads one page.
/// $1: text searched; $2, $3: tag; $4, $5: event; $6, $7: category.
fn list_sql(text: Option<&str>, order: &str) -> String {
    // Without `$1 IS NULL OR …`, a search always uses its index, as in `list_items`.
    let search = match text {
        Some(text) if only_words(text) => search_sql("$1", "n.search", &[]),
        // « C++ » or « doc-12 »: also the text as written.
        Some(_) => search_sql("$1", "n.search", &AS_WRITTEN),
        None => "$1::text IS NULL".into(),
    };
    format!(
        "SELECT n.id, n.title, n.pinned FROM notes n
         WHERE {search}
           AND ($2 IS NULL OR $3 IN (SELECT json_list(n.tags)))
           AND ($4 IS NULL OR n.event_id = $5)
           AND ($6 IS NULL OR n.category = $7)
         ORDER BY {order}"
    )
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<impl IntoResponse, AppError> {
    let settings = load_settings(&state).await?;
    let sort = q.sort.as_deref().unwrap_or(&settings.sort);
    let text = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    // A search is sorted by rank, unless the request asks for a sort.
    let ranked = text.is_some() && q.sort.is_none();
    let as_written = format!(
        "n.pinned DESC, {} DESC, ts_rank(n.search, (SELECT search_query($1))) DESC NULLS LAST, n.updated_at DESC, n.id DESC",
        literal_sql("$1", &AS_WRITTEN)
    );
    let order = match sort {
        _ if ranked && !text.is_some_and(only_words) => as_written.as_str(),
        _ if ranked => {
            "n.pinned DESC, ts_rank(n.search, (SELECT search_query($1))) DESC, n.updated_at DESC, n.id DESC"
        }
        // Titles are ordered in Rust below (accent-aware), not by the database's collation.
        "title" => "n.pinned DESC, n.id DESC",
        "updated" => "n.pinned DESC, n.updated_at DESC, n.id DESC",
        _ => {
            return Err(AppError::bad(tr(
                "invalid sort (updated or title)",
                "tri invalide (updated ou title)",
            )));
        }
    };
    let tag = q.tag.as_deref().map(|t| t.trim().to_lowercase());
    let category = q
        .category
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let mut found: Vec<(i64, String, bool)> = sqlx::query_as(AssertSqlSafe(list_sql(text, order)))
        .bind(text)
        .bind(&tag)
        .bind(&tag)
        .bind(q.event_id)
        .bind(q.event_id)
        .bind(category)
        .bind(category)
        .fetch_all(&state.pool)
        .await?;
    if sort == "title" && !ranked {
        found.sort_by_cached_key(|(id, title, pinned)| {
            (
                std::cmp::Reverse(*pinned),
                title_key(title),
                std::cmp::Reverse(*id),
            )
        });
    }
    let total = found.len() as i64;
    let (limit, offset) = page(q.limit, q.offset, 500);
    let ids: Vec<i64> = found
        .iter()
        .skip(offset as usize)
        .take(limit as usize)
        .map(|n| n.0)
        .collect();
    let notes: Vec<Note> = sqlx::query_as(AssertSqlSafe(format!(
        "{NOTE_SELECT} JOIN unnest($1::bigint[]) WITH ORDINALITY AS page(id, place) ON page.id = n.id
         ORDER BY page.place"
    )))
    .bind(ids)
    .fetch_all(&state.pool)
    .await?;
    let all_tags: Vec<(String, i64)> = sqlx::query_as(
        "SELECT value, count(*) FROM notes, json_list(notes.tags) AS value GROUP BY value ORDER BY 2 DESC, 1",
    )
    .fetch_all(&state.pool)
    .await?;
    let notes: Vec<Note> = notes.into_iter().map(Note::versioned).collect();
    let body = json!({
        "notes": notes,
        "total": total,
        "tags": all_tags.into_iter().map(|(t, n)| json!({"tag": t, "count": n})).collect::<Vec<_>>(),
        "sort": sort,
    });
    Ok((total_count(total), Json(body)))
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
    let mut tx = state.pool.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO notes (item_id, document_id, title, body_md, tags, pinned, event_id, category)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(req.item_id)
    .bind(req.document_id)
    .bind(title)
    .bind(&req.body_md)
    .bind(tags)
    .bind(req.pinned)
    .bind(req.event_id)
    .bind(category)
    .fetch_one(&mut *tx)
    .await?;
    let note = load(&mut *tx, id).await?;
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(note))
}

async fn load(db: impl sqlx::PgExecutor<'_>, id: i64) -> Result<Note, AppError> {
    sqlx::query_as(AssertSqlSafe(format!("{NOTE_SELECT} WHERE n.id = $1")))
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
    // Lock, check, write and reply in one transaction: of two requests at once, the second waits here,
    // then sees the first. The reply never carries the version of someone else's later write.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT 1 FROM notes WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let current = load(&mut *tx, id).await?;
    if p.base_version.is_some_and(|base| base != current.version) {
        let error = tr(
            "this note was modified elsewhere: nothing was saved",
            "cette note a été modifiée ailleurs : rien n'a été enregistré",
        );
        let body = Json(json!({ "error": error, "note": current }));
        return Ok((StatusCode::CONFLICT, body).into_response());
    }
    sqlx::query(
        "UPDATE notes SET title = coalesce($1, title), body_md = coalesce($2, body_md),
         tags = coalesce($3, tags), pinned = coalesce($4, pinned),
         event_id = CASE WHEN $5 THEN $6 ELSE event_id END,
         document_id = CASE WHEN $7 THEN $8 ELSE document_id END,
         category = coalesce($9, category),
         updated_at = now() WHERE id = $10",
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
    sqlx::query("DELETE FROM notes WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true })))
}

/// A line of the history of a note, without its text.
#[derive(Serialize, sqlx::FromRow)]
pub struct Version {
    id: i64,
    note_id: i64,
    title: String,
    /// When this text was replaced or deleted.
    saved_at: Stamp,
    /// Kept by the deletion of the note, not by an edit.
    deleted: bool,
    chars: i32,
}

const VERSION_COLUMNS: &str =
    "v.id, v.note_id, v.title, v.saved_at, v.deleted, char_length(v.body_md) AS chars";

pub async fn versions(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Version>>, AppError> {
    let found = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM note_versions v WHERE v.note_id = $1 ORDER BY v.id DESC"
    )))
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(found))
}

/// The deleted notes that can come back: the newest version of each, last deleted first.
pub async fn deleted(State(state): State<AppState>) -> Result<Json<Vec<Version>>, AppError> {
    let found = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM note_versions v
         WHERE v.id IN (SELECT max(id) FROM note_versions GROUP BY note_id)
           AND NOT EXISTS (SELECT 1 FROM notes n WHERE n.id = v.note_id)
         ORDER BY v.id DESC"
    )))
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(found))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct VersionText {
    #[sqlx(flatten)]
    #[serde(flatten)]
    version: Version,
    body_md: String,
    /// JSON array of tags, as in a note.
    tags: String,
    category: String,
}

pub async fn version(
    State(state): State<AppState>,
    Path(version_id): Path<i64>,
) -> Result<Json<VersionText>, AppError> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS}, v.body_md, v.tags, v.category FROM note_versions v WHERE v.id = $1"
    )))
    .bind(version_id)
    .fetch_optional(&state.pool)
    .await?
    .map(Json)
    .ok_or_else(AppError::not_found)
}

/// Until the end of the transaction, no other restore or deletion of this history, and no write to the
/// note. True when the note exists. A deleted note has no row to lock, hence the advisory lock.
async fn lock_history(db: &mut sqlx::PgConnection, note_id: i64) -> Result<bool, AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('note_versions', $1))")
        .bind(note_id)
        .execute(&mut *db)
        .await?;
    let living = sqlx::query("SELECT 1 FROM notes WHERE id = $1 FOR UPDATE")
        .bind(note_id)
        .fetch_optional(&mut *db)
        .await?;
    Ok(living.is_some())
}

pub async fn restore(
    State(state): State<AppState>,
    Path(version_id): Path<i64>,
) -> Result<Json<Note>, AppError> {
    let mut tx = state.pool.begin().await?;
    let id: i64 = sqlx::query_scalar("SELECT note_id FROM note_versions WHERE id = $1")
        .bind(version_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    let living = lock_history(&mut tx, id).await?;
    // Read again under the lock: it may have been deleted for ever, and must stay until the end.
    sqlx::query("SELECT 1 FROM note_versions WHERE id = $1 FOR UPDATE")
        .bind(version_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    let steps: &[&str] = if living {
        &[
            // Always keeps the replaced text; the trigger then finds this version and adds none.
            "INSERT INTO note_versions
                 (note_id, title, body_md, tags, category, pinned, item_id, document_id, event_id, created_at)
             SELECT n.id, n.title, n.body_md, n.tags, n.category, n.pinned, n.item_id, n.document_id,
                 n.event_id, n.created_at
             FROM notes n JOIN note_versions v ON v.note_id = n.id
             WHERE v.id = $1 AND (n.title, n.body_md, n.tags, n.category)
                 IS DISTINCT FROM (v.title, v.body_md, v.tags, v.category)",
            "UPDATE notes n SET title = v.title, body_md = v.body_md, tags = v.tags,
                 category = v.category, updated_at = now()
             FROM note_versions v WHERE v.id = $1 AND n.id = v.note_id",
        ]
    } else {
        // The pin and the links are those of the newest version: the note as it was when deleted.
        // A link comes back only if its target exists. KEY SHARE: the target cannot go before the commit.
        &[
            "INSERT INTO notes
                 (id, title, body_md, tags, category, pinned, created_at, item_id, document_id, event_id)
             SELECT v.note_id, v.title, v.body_md, v.tags, v.category, last.pinned, v.created_at,
                 (SELECT i.id FROM items i WHERE i.id = last.item_id FOR KEY SHARE),
                 (SELECT d.id FROM documents d WHERE d.id = last.document_id FOR KEY SHARE),
                 (SELECT e.id FROM events e WHERE e.id = last.event_id AND NOT e.purged FOR KEY SHARE)
             FROM note_versions v JOIN note_versions last
                 ON last.id = (SELECT max(id) FROM note_versions WHERE note_id = v.note_id)
             WHERE v.id = $1",
        ]
    };
    for sql in steps {
        sqlx::query(*sql).bind(version_id).execute(&mut *tx).await?;
    }
    // The cleanup may remove the restored version: the next edit must keep this text, whatever the 10 minutes.
    sqlx::query("UPDATE note_versions SET in_session = false WHERE note_id = $1 AND in_session")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let note = load(&mut *tx, id).await?;
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(note))
}

/// Removes the whole history of a note for ever; a deleted note can then no longer come back.
pub async fn delete_versions(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let mut tx = state.pool.begin().await?;
    // An edit or a deletion under way ends first: its version goes too.
    lock_history(&mut tx, id).await?;
    sqlx::query("DELETE FROM note_versions WHERE note_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_version(
    State(state): State<AppState>,
    Path(version_id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let done = sqlx::query("DELETE FROM note_versions WHERE id = $1")
        .bind(version_id)
        .execute(&state.pool)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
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
pub async fn link_names(pool: &sqlx::PgPool, body: &str) -> Result<HashSet<String>, AppError> {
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
        // SQL keeps only notes whose body contains the name (ILIKE ignores case, like
        // link matching); the exact check then reads the links. A non-ASCII name cannot be folded in SQL,
        // so it scans every note that has a link.
        let candidates: Vec<(i64, String, String)> = if stem.is_ascii() {
            sqlx::query_as(
                "SELECT id, title, body_md FROM notes
                 WHERE id != $1 AND body_md LIKE '%[[%' AND body_md ILIKE $2 ESCAPE '\\'
                 ORDER BY updated_at DESC, id DESC",
            )
            .bind(id)
            .bind(format!("%{}%", like_escape(&stem)))
            .fetch_all(&state.pool)
            .await?
        } else {
            sqlx::query_as(
                "SELECT id, title, body_md FROM notes
                 WHERE id != $1 AND body_md LIKE '%[[%'
                 ORDER BY updated_at DESC, id DESC",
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
         ) AS t WHERE title ILIKE $1 ESCAPE '\\'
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
            return Err(AppError::bad(tr(
                "invalid sort (updated or title)",
                "tri invalide (updated ou title)",
            )));
        }
        s.sort = sort;
    }
    if let Some(template) = p.template {
        if template.len() > 20_000 {
            return Err(AppError::bad(tr(
                "the template is too long (20,000 characters)",
                "le modèle est trop long (20 000 caractères)",
            )));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_search_uses_its_index_even_with_a_generic_plan() {
        let pool = helvyx_core::testdb::pool().await;
        // One connection: the setting and the prepared query belong to it.
        let mut db = pool.acquire().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO notes (title, body_md) SELECT 'Note ' || i, repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 2000) i;
             ANALYZE notes;
             SET plan_cache_mode = force_generic_plan;
             PREPARE notes_list (text, text, text, bigint, bigint, text, text) AS {}",
            list_sql(Some("reseau"), "n.id")
        )))
        .execute(&mut *db)
        .await
        .unwrap();
        let plan: Vec<String> = sqlx::query_scalar(
            "EXPLAIN EXECUTE notes_list ('reseau', NULL, NULL, NULL, NULL, NULL, NULL)",
        )
        .fetch_all(&mut *db)
        .await
        .unwrap();
        let plan = plan.join("\n");
        assert!(plan.contains("Bitmap Index Scan on notes_search"), "{plan}");
        assert!(!plan.contains("Seq Scan on notes"), "{plan}");
    }
}
