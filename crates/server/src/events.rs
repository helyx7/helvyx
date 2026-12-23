//! Events: manual events CRUD, local fields on synced events, expansion of
//! recurring series.

use crate::tasks::{TaskView, clean_category, nullable};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use helvyx_core::ics::{all_day_end, whole_days_end};
use helvyx_core::models::Event;
use helvyx_core::recurrence::{RRule, is_excluded, parse_exdates, to_utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize)]
pub struct EventView {
    pub id: i64,
    pub uid: String,
    pub item_id: Option<i64>,
    pub title: String,
    pub start_at: String,
    pub end_at: Option<String>,
    pub all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub labels: Option<String>,
    pub color: Option<String>,
    pub rrule: Option<String>,
    pub recurring: bool,
    /// False when a synced RRULE is outside the supported subset: only the
    /// first instance is listed and no reminder is sent.
    pub rrule_supported: bool,
    pub occurrence_start: String,
    pub occurrence_end: Option<String>,
    pub reminder_minutes: Option<i64>,
    pub hidden: bool,
    pub note: Option<String>,
    pub manual: bool,
    pub editable: bool,
    pub created_at: String,
    pub updated_at: Option<String>,
    pub trashed_at: Option<String>,
    pub archived: bool,
    /// Matching Obsidian note and school module (see `enrichment.rs`).
    pub note_title: Option<String>,
    pub note_excerpt: Option<String>,
    pub module: Option<String>,
    pub module_label: Option<String>,
    /// Source of a synced event (`null` for manual ones).
    pub source_id: Option<i64>,
    pub source_name: Option<String>,
    /// Calendar hue of the source (`null` = automatic colour, or a manual event).
    pub source_color: Option<i64>,
    /// Source kind (`ics`, `local`…) and item kind, for the UI's origin chip.
    pub source_kind: Option<String>,
    pub item_kind: Option<String>,
}

fn utc(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn fmt(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn view(
    e: &Event,
    occ_start: DateTime<Utc>,
    occ_end: Option<DateTime<Utc>>,
    recurring: bool,
    tz: Tz,
) -> EventView {
    // All-day events count in calendar days, whatever the hours stored.
    let snap = |start: DateTime<Utc>, end: DateTime<Utc>| match e.all_day {
        0 => end,
        _ => whole_days_end(start, end, tz),
    };
    let occ_end = occ_end.map(|end| snap(occ_start, end));
    let end_at = match (utc(&e.start_at), e.end_at.as_deref().and_then(utc)) {
        (Some(start), Some(end)) if e.all_day != 0 => Some(fmt(snap(start, end))),
        _ => e.end_at.clone(),
    };
    let rrule_supported = e
        .rrule
        .as_deref()
        .is_none_or(|r| RRule::parse(r, chrono_tz::UTC).is_ok());
    EventView {
        id: e.id,
        uid: e.uid.clone(),
        item_id: e.item_id,
        title: e.title.clone(),
        start_at: e.start_at.clone(),
        end_at,
        all_day: e.all_day != 0,
        location: e.location.clone(),
        description: e.description.clone(),
        category: e.category.clone(),
        labels: e.labels.clone(),
        color: e.color.clone(),
        rrule: e.rrule.clone(),
        recurring,
        rrule_supported,
        occurrence_start: fmt(occ_start),
        occurrence_end: occ_end.map(fmt),
        reminder_minutes: e.reminder_minutes,
        hidden: e.hidden != 0,
        note: e.note.clone(),
        manual: e.manual != 0,
        editable: e.manual != 0,
        created_at: e.created_at.clone(),
        updated_at: e.updated_at.clone(),
        trashed_at: e.trashed_at.clone(),
        archived: e.archived != 0,
        note_title: None,
        note_excerpt: None,
        module: None,
        module_label: None,
        source_id: e.source_id,
        source_name: e.source_name.clone(),
        source_color: e.source_color,
        source_kind: None,
        item_kind: None,
    }
}

/// The series itself (no expansion).
pub(crate) fn series_view(e: &Event, tz: Tz) -> EventView {
    let start = utc(&e.start_at).unwrap_or_else(Utc::now);
    view(
        e,
        start,
        e.end_at.as_deref().and_then(utc),
        e.rrule.is_some(),
        tz,
    )
}

/// End of the occurrence starting at `at`: the series' end keeps its local time, so a night with a clock change does
/// not move it. The exact duration when that would end before it starts.
fn end_of(start: DateTime<Utc>, end: DateTime<Utc>, at: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
    let local = |t: DateTime<Utc>| t.with_timezone(&tz).naive_local();
    let days = local(end).date() - local(start).date();
    to_utc(tz, (local(at).date() + days).and_time(local(end).time()))
        .filter(|kept| *kept > at)
        .unwrap_or(at + (end - start))
}

/// Occurrences of `e` overlapping `[from, to)`.
pub fn expand(
    e: &Event,
    tz: Tz,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    max: usize,
) -> Vec<EventView> {
    let Some(start) = utc(&e.start_at) else {
        return Vec::new();
    };
    let end = e.end_at.as_deref().and_then(utc);
    let duration = end
        .map(|x| x - start)
        .filter(|d| *d >= Duration::zero())
        .unwrap_or_else(Duration::zero);
    let in_range = |s: DateTime<Utc>| s < to && s + duration.max(Duration::seconds(1)) > from;
    let excluded = parse_exdates(e.exdates.as_deref());
    let deleted = |s: DateTime<Utc>| is_excluded(s, e.all_day != 0, &excluded, tz);
    match e.rrule.as_deref().map(|r| RRule::parse(r, tz)) {
        Some(Ok(rule)) => rule
            // An occurrence may last an hour or two longer than the first (clock change): search a little further
            // back, then keep those whose own end is after `from`.
            // No limit here: `max` counts only what passes the filters below.
            .occurrences(
                start,
                duration,
                tz,
                from - Duration::hours(2),
                to,
                usize::MAX,
            )
            .into_iter()
            .filter(|s| !deleted(*s))
            .map(|s| view(e, s, end.map(|end| end_of(start, end, s, tz)), true, tz))
            .filter(|v| {
                // As `in_range`: an occurrence lasts at least one second.
                let end = v.occurrence_end.as_deref().and_then(utc);
                utc(&v.occurrence_start)
                    .is_some_and(|s| end.unwrap_or(s).max(s + Duration::seconds(1)) > from)
            })
            .take(max)
            .collect(),
        // Unsupported synced rule: show the first instance only, flagged.
        Some(Err(err)) => {
            helvyx_core::recurrence::warn_unsupported_once(e.id, &err);
            if in_range(start) && !deleted(start) {
                vec![view(e, start, end, true, tz)]
            } else {
                Vec::new()
            }
        }
        None => {
            if in_range(start) {
                vec![view(e, start, end, e.rrule.is_some(), tz)]
            } else {
                Vec::new()
            }
        }
    }
}

#[derive(Deserialize)]
pub struct EventQuery {
    from: Option<String>,
    to: Option<String>,
    #[serde(default)]
    include_hidden: bool,
}

fn parse_bound(
    raw: Option<&str>,
    default: DateTime<Utc>,
    tz: Tz,
) -> Result<DateTime<Utc>, AppError> {
    let Some(raw) = raw else { return Ok(default) };
    if let Some(d) = utc(raw) {
        return Ok(d);
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .ok()
        .and_then(|d| to_utc(tz, d.and_time(NaiveTime::MIN)))
        .ok_or_else(|| AppError::bad("date de filtre invalide"))
}

/// Attach the matching Obsidian note and school module.
pub(crate) fn enrich(state: &AppState, out: &mut [EventView]) {
    let library = state.enrichment.library();
    for v in out {
        let extra = library.event(&v.title, v.description.as_deref());
        v.note_title = extra.note_title;
        v.note_excerpt = extra.note_excerpt;
        v.module = extra.module;
        v.module_label = extra.module_label;
    }
}

/// Event columns; a synced event without its own description shows its item's body.
pub(crate) const EVENT_SELECT: &str = "SELECT id, item_id, uid, title, start_at, end_at, all_day, location, rrule,
        category, labels, created_at, color, reminder_minutes, hidden, note, manual, updated_at,
        trashed_at, archived, exdates,
        coalesce(description, (SELECT body_md FROM items WHERE items.id = item_id)) AS description,
        (SELECT i.source_id FROM items i WHERE i.id = item_id) AS source_id,
        (SELECT s.name FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_name,
        (SELECT CASE WHEN s.color IN ('185','350','22','42','285','205','150') THEN CAST(s.color AS INTEGER) END FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_color
    FROM events";

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<EventQuery>,
) -> Result<Json<Vec<EventView>>, AppError> {
    let tz = state.notifier.timezone();
    let from = parse_bound(q.from.as_deref(), Utc::now() - Duration::days(30), tz)?;
    let to = parse_bound(q.to.as_deref(), Utc::now() + Duration::days(120), tz)?;
    if to <= from {
        return Err(AppError::bad("la fin de la période doit suivre son début"));
    }
    if to - from > Duration::days(800) {
        return Err(AppError::bad("période trop longue (800 jours max)"));
    }
    let rows: Vec<Event> = sqlx::query_as(&format!(
        "{EVENT_SELECT}
         WHERE purged = 0 AND (? OR hidden = 0)
           AND trashed_at IS NULL AND (? OR archived = 0)
           AND julianday(start_at) < julianday(?)
           AND (rrule IS NOT NULL OR julianday(coalesce(end_at, start_at)) >= julianday(?))
         ORDER BY julianday(start_at)"
    ))
    .bind(q.include_hidden)
    .bind(q.include_hidden)
    .bind(to.to_rfc3339())
    .bind(from.to_rfc3339())
    .fetch_all(&state.pool)
    .await?;
    let mut out: Vec<EventView> = Vec::new();
    for e in &rows {
        out.extend(expand(e, tz, from, to, 500));
        if out.len() >= 3000 {
            break;
        }
    }
    out.sort_by(|a, b| {
        a.occurrence_start
            .cmp(&b.occurrence_start)
            .then(a.id.cmp(&b.id))
    });
    out.truncate(3000);
    enrich(&state, &mut out);
    with_origin(&state.pool, &mut out).await?;
    Ok(Json(out))
}

/// Fills `source_kind` and `item_kind` (the UI's origin chip) from each event's item.
async fn with_origin(pool: &SqlitePool, events: &mut [EventView]) -> Result<(), sqlx::Error> {
    let mut ids: Vec<i64> = events.iter().filter_map(|e| e.item_id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(());
    }
    let mut qb: sqlx::QueryBuilder<sqlx::Sqlite> = sqlx::QueryBuilder::new(
        "SELECT i.id, i.kind, s.kind FROM items i LEFT JOIN sources s ON s.id = i.source_id WHERE i.id IN (",
    );
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id);
    }
    qb.push(")");
    let rows: Vec<(i64, String, Option<String>)> = qb.build_query_as().fetch_all(pool).await?;
    for e in events.iter_mut() {
        if let Some((_, item_kind, source_kind)) = rows.iter().find(|r| Some(r.0) == e.item_id) {
            e.item_kind = Some(item_kind.clone());
            e.source_kind = source_kind.clone();
        }
    }
    Ok(())
}

async fn fetch(pool: &SqlitePool, id: i64) -> Result<Event, AppError> {
    sqlx::query_as(
        "SELECT *,
         (SELECT i.source_id FROM items i WHERE i.id = item_id) AS source_id,
         (SELECT s.name FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_name,
         (SELECT CASE WHEN s.color IN ('185','350','22','42','285','205','150') THEN CAST(s.color AS INTEGER) END FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_color
         FROM events WHERE id = ?",
    )
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<EventDetail>, AppError> {
    let mut event = series_view(&fetch(&state.pool, id).await?, state.notifier.timezone());
    with_origin(&state.pool, std::slice::from_mut(&mut event)).await?;
    let linked_notes = sqlx::query_as(
        "SELECT id, title, category, updated_at FROM notes WHERE event_id = ?
         ORDER BY pinned DESC, julianday(updated_at) DESC, id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let linked_documents = sqlx::query_as(
        "SELECT d.id, d.title AS filename, d.mime, d.size AS size_bytes, i.category
         FROM event_documents l JOIN documents d ON d.id = l.document_id
         LEFT JOIN items i ON i.id = d.item_id
         WHERE l.event_id = ? ORDER BY julianday(l.created_at) DESC, d.id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(EventDetail {
        event,
        linked_notes,
        linked_documents,
    }))
}

/// `GET /api/events/{id}`: the event and what is linked to it.
#[derive(Serialize)]
pub struct EventDetail {
    #[serde(flatten)]
    event: EventView,
    linked_notes: Vec<LinkedNote>,
    linked_documents: Vec<LinkedDocument>,
}

#[derive(Serialize, sqlx::FromRow)]
struct LinkedNote {
    id: i64,
    title: String,
    category: String,
    updated_at: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct LinkedDocument {
    id: i64,
    filename: String,
    mime: Option<String>,
    size_bytes: i64,
    category: Option<String>,
}

/// An event that was not deleted for good.
pub(crate) async fn exists(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM events WHERE id = ? AND purged = 0)")
        .bind(id)
        .fetch_one(pool)
        .await
}

pub(crate) async fn document_exists(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM documents WHERE id = ?)")
        .bind(id)
        .fetch_one(pool)
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkDocument {
    document_id: i64,
}

/// Link a document to an event. Linking twice is fine.
pub async fn link_document(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<LinkDocument>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(req) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    if !exists(&state.pool, id).await? || !document_exists(&state.pool, req.document_id).await? {
        return Err(AppError::not_found());
    }
    sqlx::query("INSERT OR IGNORE INTO event_documents (event_id, document_id) VALUES (?, ?)")
        .bind(id)
        .bind(req.document_id)
        .execute(&state.pool)
        .await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true })))
}

/// Remove the link only: the document itself stays.
pub async fn unlink_document(
    State(state): State<AppState>,
    Path((id, doc_id)): Path<(i64, i64)>,
) -> Result<StatusCode, AppError> {
    sqlx::query("DELETE FROM event_documents WHERE event_id = ? AND document_id = ?")
        .bind(id)
        .bind(doc_id)
        .execute(&state.pool)
        .await?;
    let _ = state.tx.send("refresh".into());
    Ok(StatusCode::NO_CONTENT)
}

pub async fn linked_tasks(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<TaskView>>, AppError> {
    fetch(&state.pool, id).await?;
    let ids: Vec<(i64,)> =
        sqlx::query_as("SELECT id FROM tasks WHERE event_id = ? ORDER BY status, position, id")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    let mut out = Vec::new();
    for (task_id,) in ids {
        out.push(crate::tasks::load(&state.pool, state.notifier.timezone(), task_id).await?);
    }
    Ok(Json(out))
}

// ---------- validation ----------

/// A start or end: ISO datetime, or `YYYY-MM-DD` (all-day, local midnight).
fn parse_when(raw: &str, tz: Tz) -> Result<(DateTime<Utc>, bool), AppError> {
    if let Some(d) = utc(raw) {
        return Ok((d, false));
    }
    let d = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
        AppError::bad("date invalide : ISO avec fuseau, ou AAAA-MM-JJ pour une journée entière")
    })?;
    let at =
        to_utc(tz, d.and_time(NaiveTime::MIN)).ok_or_else(|| AppError::bad("date invalide"))?;
    Ok((at, true))
}

/// Resolve start/end. For all-day events the end date is inclusive in the
/// API and stored exclusive (next local midnight), like iCalendar.
/// (start, end, all_day)
type Span = (DateTime<Utc>, Option<DateTime<Utc>>, bool);

fn resolve_span(start: &str, end: Option<&str>, all_day: bool, tz: Tz) -> Result<Span, AppError> {
    let (s, s_is_date) = parse_when(start, tz)?;
    let all_day = all_day || s_is_date;
    let e = match end {
        Some(raw) => {
            let (e, e_is_date) = parse_when(raw, tz)?;
            Some(if all_day && e_is_date {
                all_day_end(e, 1, tz).ok_or_else(|| AppError::bad("date invalide"))?
            } else {
                e
            })
        }
        None if all_day => all_day_end(s, 1, tz),
        None => None,
    };
    if e.is_some_and(|e| e < s) {
        return Err(AppError::bad("la fin doit être après le début"));
    }
    if e.is_some_and(|e| e - s > Duration::days(366)) {
        return Err(AppError::bad("un événement dure au plus un an"));
    }
    Ok((s, e, all_day))
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 240 {
        return Err(AppError::bad(
            "le titre doit contenir de 1 à 240 caractères",
        ));
    }
    Ok(t.to_string())
}

fn clean_text(raw: Option<String>, max: usize, what: &str) -> Result<Option<String>, AppError> {
    let Some(v) = raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > max {
        return Err(AppError::bad(format!(
            "{what} trop long ({max} caractères max)"
        )));
    }
    Ok(Some(v))
}

fn clean_color(raw: Option<String>) -> Result<Option<String>, AppError> {
    let Some(c) = raw
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty())
    else {
        return Ok(None);
    };
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return Err(AppError::bad("couleur invalide (format #rrggbb)"));
    }
    Ok(Some(c))
}

fn clean_reminder(m: Option<i64>) -> Result<Option<i64>, AppError> {
    if m.is_some_and(|m| !(0..=10_080).contains(&m)) {
        return Err(AppError::bad("rappel entre 0 minute et 7 jours avant"));
    }
    Ok(m)
}

fn clean_rrule(raw: Option<String>, tz: Tz) -> Result<Option<String>, AppError> {
    let Some(r) = raw.filter(|r| !r.trim().is_empty()) else {
        return Ok(None);
    };
    let rule = RRule::parse(&r, tz).map_err(AppError::bad)?;
    Ok(Some(rule.to_rrule_string()))
}

// ---------- create ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventCreate {
    title: String,
    start_at: String,
    #[serde(default)]
    end_at: Option<String>,
    #[serde(default)]
    all_day: bool,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    rrule: Option<String>,
    #[serde(default)]
    reminder_minutes: Option<i64>,
}

pub async fn create(
    State(state): State<AppState>,
    body: Result<Json<EventCreate>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<EventView>), AppError> {
    let Json(req) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    let tz = state.notifier.timezone();
    let title = clean_title(&req.title)?;
    let (start, end, all_day) =
        resolve_span(&req.start_at, req.end_at.as_deref(), req.all_day, tz)?;
    let uid = format!("manual-{}@helvyx", helvyx_core::config::random_hex(12));
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO events
         (uid, title, start_at, end_at, all_day, location, description, category, color, rrule,
          reminder_minutes, manual, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%SZ','now'))
         RETURNING id",
    )
    .bind(uid)
    .bind(title)
    .bind(fmt(start))
    .bind(end.map(fmt))
    .bind(all_day)
    .bind(clean_text(req.location, 200, "lieu")?)
    .bind(clean_text(req.description, 20_000, "description")?)
    .bind(clean_category(req.category)?)
    .bind(clean_color(req.color)?)
    .bind(clean_rrule(req.rrule, tz)?)
    .bind(clean_reminder(req.reminder_minutes)?)
    .fetch_one(&state.pool)
    .await?;
    let _ = state.tx.send("refresh".into());
    Ok((
        StatusCode::CREATED,
        Json(series_view(
            &fetch(&state.pool, id).await?,
            state.notifier.timezone(),
        )),
    ))
}

// ---------- update ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventPatch {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    start_at: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    end_at: Option<Option<String>>,
    #[serde(default)]
    all_day: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    location: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    category: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    rrule: Option<Option<String>>,
    // Allowed on synced events too:
    #[serde(default, deserialize_with = "nullable")]
    color: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    reminder_minutes: Option<Option<i64>>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    note: Option<Option<String>>,
}

impl EventPatch {
    fn touches_synced_fields(&self) -> bool {
        self.title.is_some()
            || self.start_at.is_some()
            || self.end_at.is_some()
            || self.all_day.is_some()
            || self.location.is_some()
            || self.description.is_some()
            || self.category.is_some()
            || self.rrule.is_some()
    }
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<EventPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<EventView>, AppError> {
    let Json(p) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    let current = fetch(&state.pool, id).await?;
    if current.manual == 0 && p.touches_synced_fields() {
        return Err(AppError::bad(
            "événement synchronisé : seuls masquer, note, rappel et couleur sont modifiables",
        ));
    }
    let tz = state.notifier.timezone();

    // Recompute the span from the merged values so all-day stays coherent.
    let span = if p.start_at.is_some() || p.end_at.is_some() || p.all_day.is_some() {
        let all_day = p.all_day.unwrap_or(current.all_day != 0);
        let start_raw = match (&p.start_at, all_day) {
            (Some(s), _) => s.clone(),
            (None, true) => utc(&current.start_at)
                .map(|d| d.with_timezone(&tz).date_naive().to_string())
                .unwrap_or_else(|| current.start_at.clone()),
            (None, false) => current.start_at.clone(),
        };
        let end_raw = match &p.end_at {
            Some(e) => e.clone(),
            None if all_day && p.all_day.is_some() => None,
            None => current.end_at.clone(),
        };
        Some(resolve_span(&start_raw, end_raw.as_deref(), all_day, tz)?)
    } else {
        None
    };

    let mut qb: sqlx::QueryBuilder<sqlx::Sqlite> = sqlx::QueryBuilder::new(
        "UPDATE events SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')",
    );
    if let Some(t) = p.title {
        qb.push(", title = ").push_bind(clean_title(&t)?);
    }
    if let Some((s, e, all_day)) = span {
        qb.push(", start_at = ").push_bind(fmt(s));
        qb.push(", end_at = ").push_bind(e.map(fmt));
        qb.push(", all_day = ").push_bind(all_day);
    }
    if let Some(v) = p.location {
        qb.push(", location = ")
            .push_bind(clean_text(v, 200, "lieu")?);
    }
    if let Some(v) = p.description {
        qb.push(", description = ")
            .push_bind(clean_text(v, 20_000, "description")?);
    }
    if let Some(v) = p.category {
        qb.push(", category = ").push_bind(clean_category(v)?);
    }
    if let Some(v) = p.rrule {
        qb.push(", rrule = ").push_bind(clean_rrule(v, tz)?);
    }
    if let Some(v) = p.color {
        qb.push(", color = ").push_bind(clean_color(v)?);
    }
    if let Some(v) = p.reminder_minutes {
        qb.push(", reminder_minutes = ")
            .push_bind(clean_reminder(v)?);
    }
    if let Some(v) = p.hidden {
        qb.push(", hidden = ").push_bind(v);
    }
    if let Some(v) = p.note {
        qb.push(", note = ")
            .push_bind(clean_text(v, 5_000, "note")?);
    }
    qb.push(" WHERE id = ").push_bind(id);
    qb.build().execute(&state.pool).await?;
    // Times, rule, reminder or visibility may have changed: the worker
    // re-creates the right pending reminders on its next tick.
    helvyx_ingest::reminders::cancel_event_reminders(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(series_view(
        &fetch(&state.pool, id).await?,
        state.notifier.timezone(),
    )))
}

/// The event and the moved occurrences of its series (uid `<UID>#<instant>`):
/// a series is trashed or archived as a whole.
pub(crate) async fn with_moved(pool: &SqlitePool, id: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT b.id FROM events a
         JOIN events b ON b.id = a.id OR substr(b.uid, 1, length(a.uid) + 1) = a.uid || '#'
         WHERE a.id = ?",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Move an event (manual or synced) to the trash.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    fetch(&state.pool, id).await?;
    for id in with_moved(&state.pool, id).await? {
        helvyx_ingest::reminders::cancel_event_reminders(&state.pool, id).await?;
        sqlx::query(
            "UPDATE events SET trashed_at = coalesce(trashed_at, strftime('%Y-%m-%dT%H:%M:%SZ','now')) WHERE id = ? AND purged = 0",
        )
        .bind(id)
        .execute(&state.pool)
        .await?;
    }
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "id": id, "trashed": true })))
}

// ---------- past events inbox ----------

#[derive(Deserialize)]
pub struct PastQuery {
    days: Option<i64>,
}

/// Events that ended recently and wait for a decision.
pub async fn past(
    State(state): State<AppState>,
    Query(q): Query<PastQuery>,
) -> Result<Json<Vec<EventView>>, AppError> {
    let days = q
        .days
        .unwrap_or(helvyx_core::trash::INBOX_DEFAULT_DAYS)
        .clamp(1, helvyx_core::trash::INBOX_MAX_DAYS);
    let rows = inbox_rows(&state.pool, days).await?;
    let mut out: Vec<EventView> = rows
        .iter()
        .map(|e| series_view(e, state.notifier.timezone()))
        .collect();
    enrich(&state, &mut out);
    Ok(Json(out))
}

async fn inbox_rows(pool: &SqlitePool, days: i64) -> Result<Vec<Event>, sqlx::Error> {
    let now = Utc::now();
    sqlx::query_as(&format!(
        "{EVENT_SELECT} AS e WHERE {} ORDER BY julianday(e.start_at) DESC, e.id DESC LIMIT 500",
        helvyx_core::trash::PAST_EVENT_FILTER
    ))
    .bind(now.to_rfc3339())
    .bind((now - Duration::days(days)).to_rfc3339())
    .fetch_all(pool)
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decide {
    action: String,
    #[serde(default)]
    due_at: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

const NOW_SQL: &str = "strftime('%Y-%m-%dT%H:%M:%SZ','now')";

pub async fn decide(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<Decide>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(req) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    let event = fetch(&state.pool, id).await?;
    if event.trashed_at.is_some() {
        return Err(AppError::bad("cet événement est dans la corbeille"));
    }
    let pool = &state.pool;
    let out = match req.action.as_str() {
        "task" => {
            let title = match req
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                Some(t) => crate::tasks::clean_title(t)?,
                None => crate::tasks::clean_title(&event.title)?,
            };
            let due = match req.due_at.as_deref().filter(|d| !d.trim().is_empty()) {
                Some(raw) => Some(crate::parse_task_due(raw)?),
                None => None,
            };
            let mut tx = pool.begin().await?;
            let (task_id,): (i64,) = sqlx::query_as(
                "INSERT INTO tasks (title, due_at, due_all_day, event_id, origin, managed_by_source, position, updated_at)
                 VALUES (?, ?, 0, ?, 'manual', 0, (SELECT coalesce(max(position), 0) + 1 FROM tasks),
                         strftime('%Y-%m-%dT%H:%M:%SZ','now'))
                 RETURNING id",
            )
            .bind(title)
            .bind(due)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query(&format!(
                "UPDATE events SET decided_at = {NOW_SQL} WHERE id = ?"
            ))
            .bind(id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            let task = crate::tasks::load(pool, state.notifier.timezone(), task_id).await?;
            json!({ "ok": true, "task": task })
        }
        "archive" => {
            for id in with_moved(pool, id).await? {
                sqlx::query(&format!(
                    "UPDATE events SET archived = 1, decided_at = {NOW_SQL} WHERE id = ?"
                ))
                .bind(id)
                .execute(pool)
                .await?;
            }
            json!({ "ok": true })
        }
        "trash" => {
            for id in with_moved(pool, id).await? {
                helvyx_ingest::reminders::cancel_event_reminders(pool, id).await?;
                sqlx::query(&format!(
                    "UPDATE events SET trashed_at = {NOW_SQL}, decided_at = {NOW_SQL} WHERE id = ?"
                ))
                .bind(id)
                .execute(pool)
                .await?;
            }
            json!({ "ok": true })
        }
        _ => return Err(AppError::bad("décision invalide (task, archive, trash)")),
    };
    let _ = state.tx.send("refresh".into());
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideAll {
    action: String,
    /// Inbox window, like `GET /api/events/past?days=` (default 14).
    #[serde(default)]
    days: Option<i64>,
}

/// Archive the whole inbox in one go.
pub async fn decide_all(
    State(state): State<AppState>,
    body: Result<Json<DecideAll>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(req) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    if req.action != "archive" {
        return Err(AppError::bad("action groupée invalide (archive)"));
    }
    let ids: Vec<i64> = inbox_rows(
        &state.pool,
        req.days
            .unwrap_or(helvyx_core::trash::INBOX_DEFAULT_DAYS)
            .clamp(1, helvyx_core::trash::INBOX_MAX_DAYS),
    )
    .await?
    .into_iter()
    .map(|e| e.id)
    .collect();
    let mut tx = state.pool.begin().await?;
    for id in &ids {
        sqlx::query(&format!(
            "UPDATE events SET archived = 1, decided_at = {NOW_SQL} WHERE id = ?"
        ))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "count": ids.len() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Zurich;

    #[test]
    fn all_day_end_is_inclusive_in_api_and_exclusive_in_storage() {
        let (s, e, all_day) = resolve_span("2026-12-24", Some("2026-12-26"), false, TZ).unwrap();
        assert!(all_day);
        assert_eq!(fmt(s), "2026-12-23T23:00:00Z");
        assert_eq!(e.map(fmt).unwrap(), "2026-12-26T23:00:00Z");
        let (_, e1, _) = resolve_span("2026-12-24", None, false, TZ).unwrap();
        assert_eq!(e1.map(fmt).unwrap(), "2026-12-24T23:00:00Z");
        assert!(
            resolve_span(
                "2026-12-24T10:00:00Z",
                Some("2026-12-24T09:00:00Z"),
                false,
                TZ
            )
            .is_err()
        );
    }

    #[test]
    fn an_all_day_event_lasts_calendar_days_across_both_clock_changes() {
        for (day, end) in [
            ("2027-03-28", "2027-03-28T22:00:00Z"),
            ("2027-10-31", "2027-10-31T23:00:00Z"),
        ] {
            for given in [None, Some(day)] {
                let (_, e, _) = resolve_span(day, given, true, TZ).unwrap();
                assert_eq!(e.map(fmt).unwrap(), end, "{day} {given:?}");
            }
        }
    }

    #[test]
    fn stored_all_day_ends_off_by_an_hour_are_shown_on_their_day() {
        // What was stored before: start + 24 h.
        for (start, stored, rrule, ends) in [
            (
                "2027-03-27T23:00:00Z",
                "2027-03-28T23:00:00Z",
                None,
                vec!["2027-03-28T22:00:00Z"],
            ),
            (
                "2027-10-30T22:00:00Z",
                "2027-10-31T22:00:00Z",
                None,
                vec!["2027-10-31T23:00:00Z"],
            ),
            (
                "2027-03-20T23:00:00Z",
                "2027-03-21T23:00:00Z",
                Some("FREQ=WEEKLY;COUNT=3"),
                vec![
                    "2027-03-21T23:00:00Z",
                    "2027-03-28T22:00:00Z",
                    "2027-04-04T22:00:00Z",
                ],
            ),
        ] {
            let mut e = series("FREQ=DAILY", start, "[]");
            e.all_day = 1;
            e.end_at = Some(stored.into());
            e.rrule = rrule.map(Into::into);
            let out = expand(
                &e,
                TZ,
                utc("2027-01-01T00:00:00Z").unwrap(),
                utc("2028-01-01T00:00:00Z").unwrap(),
                100,
            );
            let seen: Vec<_> = out
                .iter()
                .map(|v| v.occurrence_end.clone().unwrap())
                .collect();
            assert_eq!(seen, ends, "{start}");
        }
    }

    #[test]
    fn a_repeated_event_ends_at_the_same_clock_time_on_both_dst_nights() {
        // Saturdays 23:30 to 03:30, Zurich.
        for (first, first_end, ends) in [
            (
                "2027-03-20T22:30:00Z",
                "2027-03-21T02:30:00Z",
                ["2027-03-21T02:30:00Z", "2027-03-28T01:30:00Z"],
            ),
            (
                "2027-10-23T21:30:00Z",
                "2027-10-24T01:30:00Z",
                ["2027-10-24T01:30:00Z", "2027-10-31T02:30:00Z"],
            ),
        ] {
            let mut e = series("FREQ=WEEKLY;COUNT=2", first, "[]");
            e.end_at = Some(first_end.into());
            let out = expand(
                &e,
                TZ,
                utc("2027-01-01T00:00:00Z").unwrap(),
                utc("2028-01-01T00:00:00Z").unwrap(),
                100,
            );
            let seen: Vec<_> = out
                .iter()
                .map(|v| v.occurrence_end.clone().unwrap())
                .collect();
            assert_eq!(seen, ends, "{first}");
        }
    }

    #[test]
    fn a_running_occurrence_is_listed_in_the_extra_hour_of_a_clock_change() {
        // Saturdays 23:30 to 03:30; on 31 October 2027 that night has one hour more than the series' first.
        let mut e = series("FREQ=WEEKLY;COUNT=2", "2027-10-23T21:30:00Z", "[]");
        e.end_at = Some("2027-10-24T01:30:00Z".into());
        let ends = |from: &str| -> Vec<String> {
            let to = utc("2028-01-01T00:00:00Z").unwrap();
            let out = expand(&e, TZ, utc(from).unwrap(), to, 100);
            out.iter()
                .map(|v| v.occurrence_end.clone().unwrap())
                .collect()
        };
        // 03:00 in Zurich: still running. 03:30: over.
        assert_eq!(ends("2027-10-31T02:00:00Z"), ["2027-10-31T02:30:00Z"]);
        assert!(ends("2027-10-31T02:30:00Z").is_empty());
    }

    #[test]
    fn an_occurrence_already_over_does_not_use_up_the_limit() {
        // Daily 08:00 to 09:00 in Zurich, asked from 10:00 on the second day.
        let mut e = series("FREQ=DAILY;COUNT=3", "2027-05-01T06:00:00Z", "[]");
        e.end_at = Some("2027-05-01T07:00:00Z".into());
        let from = utc("2027-05-02T08:00:00Z").unwrap();
        let out = expand(&e, TZ, from, from + Duration::days(9), 1);
        let starts: Vec<_> = out.iter().map(|v| v.occurrence_start.as_str()).collect();
        assert_eq!(starts, ["2027-05-03T06:00:00Z"]);
    }

    #[test]
    fn a_repeated_event_without_an_end_is_listed_from_its_own_start() {
        // Daily at midnight in Zurich, asked from midnight.
        let e = series("FREQ=DAILY;COUNT=3", "2027-04-30T22:00:00Z", "[]");
        let from = utc("2027-05-01T22:00:00Z").unwrap();
        let out = expand(&e, TZ, from, from + Duration::days(1), 100);
        let starts: Vec<_> = out.iter().map(|v| v.occurrence_start.as_str()).collect();
        assert_eq!(starts, ["2027-05-01T22:00:00Z"]);
    }

    #[test]
    fn colors_are_strict() {
        assert_eq!(
            clean_color(Some("#FF5268".into())).unwrap().as_deref(),
            Some("#ff5268")
        );
        assert!(clean_color(Some("red".into())).is_err());
        assert!(clean_color(Some("#12345".into())).is_err());
    }

    fn series(rrule: &str, start: &str, exdates: &str) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": 2, "item_id": null, "uid": "s", "title": "Cours",
            "start_at": start, "end_at": null, "all_day": 0,
            "location": null, "rrule": rrule, "category": null, "labels": null,
            "created_at": "2026-11-01T00:00:00Z", "description": null, "color": null,
            "reminder_minutes": null, "hidden": 0, "note": null, "manual": 0, "updated_at": null,
            "trashed_at": null, "archived": 0, "exdates": exdates
        }))
        .unwrap()
    }

    #[test]
    fn date_only_exdate_hides_the_day_of_a_timed_series() {
        let e = series(
            "FREQ=WEEKLY;COUNT=3",
            "2026-11-30T08:00:00Z",
            r#"["2026-12-07"]"#,
        );
        let starts: Vec<String> = expand(
            &e,
            chrono_tz::UTC,
            utc("2026-11-01T00:00:00Z").unwrap(),
            utc("2027-01-01T00:00:00Z").unwrap(),
            100,
        )
        .iter()
        .map(|v| v.occurrence_start.clone())
        .collect();
        assert_eq!(starts.len(), 2, "{starts:?}");
        assert!(
            !starts.iter().any(|s| s.starts_with("2026-12-07")),
            "{starts:?}"
        );
    }

    #[test]
    fn deleted_first_instance_of_an_unsupported_series_is_not_shown() {
        let e = series(
            "FREQ=FOO",
            "2026-11-30T08:00:00Z",
            r#"["2026-11-30T08:00:00Z"]"#,
        );
        let out = expand(
            &e,
            chrono_tz::UTC,
            utc("2026-11-01T00:00:00Z").unwrap(),
            utc("2027-01-01T00:00:00Z").unwrap(),
            100,
        );
        assert!(out.is_empty(), "a deleted first instance must stay hidden");
    }

    #[test]
    fn exdate_removes_only_its_occurrence() {
        // Weekly Monday 08:00 UTC, the 2026-12-07 occurrence deleted.
        let e: Event = serde_json::from_value(serde_json::json!({
            "id": 1, "item_id": null, "uid": "s", "title": "Cours",
            "start_at": "2026-11-30T08:00:00Z", "end_at": "2026-11-30T09:00:00Z", "all_day": 0,
            "location": null, "rrule": "FREQ=WEEKLY;COUNT=4", "category": null, "labels": null,
            "created_at": "2026-11-01T00:00:00Z", "description": null, "color": null,
            "reminder_minutes": null, "hidden": 0, "note": null, "manual": 0, "updated_at": null,
            "trashed_at": null, "archived": 0, "exdates": "[\"2026-12-07T08:00:00Z\"]"
        }))
        .unwrap();
        let from = utc("2026-11-01T00:00:00Z").unwrap();
        let to = utc("2027-01-01T00:00:00Z").unwrap();
        let starts: Vec<String> = expand(&e, chrono_tz::UTC, from, to, 100)
            .iter()
            .map(|v| v.occurrence_start.clone())
            .collect();
        assert_eq!(starts.len(), 3, "{starts:?}");
        assert!(
            !starts.iter().any(|s| s.starts_with("2026-12-07")),
            "{starts:?}"
        );
        assert!(starts.iter().any(|s| s.starts_with("2026-11-30")));
        assert!(starts.iter().any(|s| s.starts_with("2026-12-14")));
        assert!(starts.iter().any(|s| s.starts_with("2026-12-21")));
    }
}
