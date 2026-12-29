//! Events: manual events CRUD, local fields on synced events, expansion of
//! recurring series.

use crate::tasks::{TaskView, clean_category, nullable, only_words, search_sql};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use helvyx_core::config::{MAX_REMINDERS, sorted_leads};
use helvyx_core::ics::{all_day_end, whole_days_end};
use helvyx_core::lang::tr;
use helvyx_core::models::Event;
use helvyx_core::notifications::{ACTION_IGNORE, ACTION_REMIND_AGAIN};
use helvyx_core::recurrence::{RRule, Series, Stored, to_utc};
use helvyx_core::stamp::Stamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize)]
pub struct EventView {
    pub id: i64,
    pub uid: String,
    pub item_id: Option<i64>,
    pub title: String,
    pub start_at: Stamp,
    pub end_at: Option<Stamp>,
    pub all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub labels: Option<String>,
    pub color: Option<String>,
    pub rrule: Option<String>,
    pub recurring: bool,
    /// False when a synced RRULE is outside the supported subset (only the first
    /// instance is listed and reminded), or when the calendar adds dates that
    /// cannot be read (`RDATE` with a period).
    pub rrule_supported: bool,
    pub occurrence_start: String,
    pub occurrence_end: Option<String>,
    /// Shares some time with another event, listed in the answer or just outside its period (`GET /api/events` only).
    pub conflict: bool,
    /// The single reminder of before; `reminders` says what is used.
    pub reminder_minutes: Option<i64>,
    /// Minutes before. `null`: the shared setting; `[]`: none.
    pub reminders: Option<Vec<i64>>,
    pub url: Option<String>,
    pub hidden: bool,
    pub note: Option<String>,
    pub manual: bool,
    pub editable: bool,
    pub created_at: Stamp,
    pub updated_at: Option<Stamp>,
    pub trashed_at: Option<Stamp>,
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
        false => end,
        true => whole_days_end(start, end, tz),
    };
    let occ_end = occ_end.map(|end| snap(occ_start, end));
    let end_at = match &e.end_at {
        Some(end) if e.all_day => Some(snap(e.start_at.at(), end.at()).into()),
        _ => e.end_at.clone(),
    };
    let rrule_supported = !e.has_rdate
        && e.rrule
            .as_deref()
            .is_none_or(|r| RRule::parse(r, chrono_tz::UTC).is_ok());
    EventView {
        id: e.id,
        uid: e.uid.clone(),
        item_id: e.item_id,
        title: e.title.clone(),
        start_at: e.start_at.clone(),
        end_at,
        all_day: e.all_day,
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
        conflict: false,
        reminder_minutes: e.reminder_minutes,
        reminders: e.reminders.clone().or(e.reminder_minutes.map(|m| vec![m])),
        url: e.url.clone(),
        hidden: e.hidden,
        note: e.note.clone(),
        manual: e.manual,
        editable: e.manual,
        created_at: e.created_at.clone(),
        updated_at: e.updated_at.clone(),
        trashed_at: e.trashed_at.clone(),
        archived: e.archived,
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

/// By a rule, read or not, or by extra dates.
fn repeats(e: &Event) -> bool {
    e.rrule.is_some() || e.rdates.is_some()
}

/// The series itself (no expansion).
pub(crate) fn series_view(e: &Event, tz: Tz) -> EventView {
    view(
        e,
        e.start_at.at(),
        e.end_at.as_ref().map(Stamp::at),
        repeats(e),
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
    let start = e.start_at.at();
    let end = e.end_at.as_ref().map(Stamp::at);
    // Without an end, a whole-day occurrence still lasts until midnight.
    let midnight = |s: DateTime<Utc>| (e.all_day).then(|| all_day_end(s, 1, tz)).flatten();
    let duration = end
        .or_else(|| midnight(start))
        .map(|x| x - start)
        .filter(|d| *d >= Duration::zero())
        .unwrap_or_else(Duration::zero);
    let stored = Stored {
        rrule: e.rrule.as_deref(),
        rrule_tz: e.rrule_tz.as_deref(),
        rdates: e.rdates.as_deref(),
        exdates: e.exdates.as_deref(),
    };
    // The repeat is computed in the zone of the series, and shown in `tz`.
    let series = Series::new(start, e.all_day, stored, tz);
    // A rule that cannot be read: its first date only, flagged, with the extra ones.
    if let Some(error) = &series.unread {
        helvyx_core::recurrence::warn_unsupported_once(e.id, error);
    }
    let ends_at = |at| {
        end.map(|end| {
            if at == start {
                end
            } else {
                end_of(start, end, at, series.tz)
            }
        })
    };
    // An occurrence may last an hour or two longer than the first (clock change): search a little further
    // back, then keep those whose own end is after `from`.
    // No limit here: `max` counts only what passes the filter below.
    series
        .starts(duration, from - Duration::hours(2), to)
        .into_iter()
        .filter(|at| {
            // An occurrence lasts at least one second.
            let until = ends_at(*at).or_else(|| midnight(*at)).unwrap_or(*at);
            until.max(*at + Duration::seconds(1)) > from
        })
        .take(max)
        .map(|at| view(e, at, ends_at(at), repeats(e), tz))
        .collect()
}

#[derive(Deserialize)]
pub struct EventQuery {
    from: Option<String>,
    to: Option<String>,
    #[serde(default)]
    include_hidden: bool,
    /// Only the events with this text in their title, place or description.
    q: Option<String>,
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
        .ok_or_else(|| AppError::bad(tr("invalid filter date", "date de filtre invalide")))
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

/// The stored columns of [`Event`]. Not `*`: `span` is for the database only.
pub(crate) const EVENT_COLUMNS: &str =
    "id, item_id, uid, title, start_at, end_at, all_day, location, rrule, rrule_tz, rdates, has_rdate,
        category, labels, created_at, description, color, reminder_minutes, hidden, note, manual,
        updated_at, trashed_at, archived, exdates, reminders, url";

/// Event columns; a synced event without its own description shows its item's body.
pub(crate) const EVENT_SELECT: &str = "SELECT id, item_id, uid, title, start_at, end_at, all_day, location, rrule, rrule_tz, rdates, has_rdate,
        category, labels, created_at, color, reminder_minutes, hidden, note, manual, updated_at,
        trashed_at, archived, exdates, reminders, url,
        coalesce(description, (SELECT body_md FROM items WHERE items.id = item_id)) AS description,
        (SELECT i.source_id FROM items i WHERE i.id = item_id) AS source_id,
        (SELECT s.name FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_name,
        (SELECT CASE WHEN s.color IN ('185','350','22','42','285','205','150') THEN CAST(s.color AS bigint) END FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_color
    FROM events";

/// How far outside the period an event is still compared: enough for a night, without loading a whole term.
const CONFLICT_MARGIN: Duration = Duration::hours(48);

/// Marks the timed events of `out` that share some time with each other or with one of `around`, the events near the
/// period (some may be in `out` too). Whole days, instants, hidden and archived events never do.
/// `out` is sorted by start; these texts are all UTC in one format, so they compare as dates.
fn mark_conflicts(out: &mut [EventView], around: &[EventView]) {
    let end = |v: &EventView| {
        let end = v.occurrence_end.clone()?;
        (!v.all_day && !v.hidden && !v.archived && end > v.occurrence_start).then_some(end)
    };
    for i in 0..out.len() {
        let Some(until) = end(&out[i]) else {
            continue;
        };
        if around.iter().any(|other| {
            (other.id, &other.occurrence_start) != (out[i].id, &out[i].occurrence_start)
                && other.occurrence_start < until
                && end(other).is_some_and(|end| end > out[i].occurrence_start)
        }) {
            out[i].conflict = true;
        }
        for j in i + 1..out.len() {
            if out[j].occurrence_start >= until {
                break;
            }
            if end(&out[j]).is_some() {
                out[i].conflict = true;
                out[j].conflict = true;
            }
        }
    }
}

/// Events of a period. $1, $2: hidden and archived ones too; $3: its end; $4: its start.
fn in_range_sql() -> String {
    format!(
        "{EVENT_SELECT}
         WHERE NOT purged AND ($1 OR NOT hidden)
           AND trashed_at IS NULL AND ($2 OR NOT archived)
           AND ((rrule IS NOT NULL AND start_at < $3)
                -- An extra date may come before the start.
                OR rdates IS NOT NULL
                OR span && tstzrange($4, $3, '[)')
                -- A whole day without an end is one instant here: `expand` knows its midnight.
                OR (all_day AND end_at IS NULL AND start_at < $3 AND start_at > $4 - interval '2 days'))
         ORDER BY start_at, id"
    )
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<EventQuery>,
) -> Result<Json<Vec<EventView>>, AppError> {
    let tz = state.notifier.timezone();
    let from = parse_bound(q.from.as_deref(), Utc::now() - Duration::days(30), tz)?;
    let to = parse_bound(q.to.as_deref(), Utc::now() + Duration::days(120), tz)?;
    if to <= from {
        return Err(AppError::bad(tr(
            "period end must be after its start",
            "la fin de la période doit suivre son début",
        )));
    }
    if to - from > Duration::days(800) {
        return Err(AppError::bad(tr(
            "period too long (800 days max)",
            "période trop longue (800 jours max)",
        )));
    }
    // The page gets only its period; the events just outside it are read to find the overlaps at both ends.
    let (before, after) = (from - CONFLICT_MARGIN, to + CONFLICT_MARGIN);
    let rows: Vec<Event> = sqlx::query_as(AssertSqlSafe(in_range_sql()))
        .bind(q.include_hidden)
        .bind(q.include_hidden)
        .bind(after)
        .bind(before)
        .fetch_all(&state.pool)
        .await?;
    let text = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let found = match text {
        Some(text) => Some(matching(&state.pool, text, q.include_hidden).await?),
        None => None,
    };
    let mut out: Vec<EventView> = Vec::new();
    let mut around: Vec<EventView> = Vec::new();
    for e in &rows {
        around.extend(expand(e, tz, before, from, 500));
        around.extend(expand(e, tz, to, after, 500));
        let listed = expand(e, tz, from, to, 500);
        // An event the search leaves out can still overlap one it returns.
        match &found {
            Some(ids) if !ids.contains(&e.id) => around.extend(listed),
            _ => out.extend(listed),
        }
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
    mark_conflicts(&mut out, &around);
    enrich(&state, &mut out);
    with_origin(&state.pool, &mut out).await?;
    Ok(Json(out))
}

/// Ids of the events with `text` in their title, place or description, among those `in_range_sql` can return.
async fn matching(
    pool: &PgPool,
    text: &str,
    include_archived: bool,
) -> Result<HashSet<i64>, sqlx::Error> {
    // Words alone: the vector only, it finds them all.
    let columns: &[&str] = if only_words(text) {
        &[]
    } else {
        &["title", "location", "description"]
    };
    let found = search_sql("$1", "search", columns);
    let ids: Vec<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT id FROM events
         WHERE NOT purged AND trashed_at IS NULL AND ($2 OR NOT archived) AND {found}"
    )))
    .bind(text)
    .bind(include_archived)
    .fetch_all(pool)
    .await?;
    Ok(ids.into_iter().collect())
}

/// Fills `source_kind` and `item_kind` (the UI's origin chip) from each event's item.
async fn with_origin(pool: &PgPool, events: &mut [EventView]) -> Result<(), sqlx::Error> {
    let mut ids: Vec<i64> = events.iter().filter_map(|e| e.item_id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(());
    }
    let mut qb: sqlx::QueryBuilder<sqlx::Postgres> = sqlx::QueryBuilder::new(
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

async fn fetch(pool: &PgPool, id: i64) -> Result<Event, AppError> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {EVENT_COLUMNS},
         (SELECT i.source_id FROM items i WHERE i.id = item_id) AS source_id,
         (SELECT s.name FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_name,
         (SELECT CASE WHEN s.color IN ('185','350','22','42','285','205','150') THEN CAST(s.color AS bigint) END FROM items i JOIN sources s ON s.id = i.source_id WHERE i.id = item_id) AS source_color
         FROM events WHERE id = $1"
    )))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<EventDetail>, AppError> {
    // Before the event: a write between the two then gives an old version, which is refused, never the reverse.
    let version: Option<String> = sqlx::query_scalar("SELECT xmin::text FROM events WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let mut event = series_view(&fetch(&state.pool, id).await?, state.notifier.timezone());
    with_origin(&state.pool, std::slice::from_mut(&mut event)).await?;
    let linked_notes = sqlx::query_as(
        "SELECT id, title, category, updated_at FROM notes WHERE event_id = $1
         ORDER BY pinned DESC, updated_at DESC, id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let linked_documents = sqlx::query_as(
        "SELECT d.id, d.title AS filename, d.mime, d.size AS size_bytes, i.category
         FROM event_documents l JOIN documents d ON d.id = l.document_id
         LEFT JOIN items i ON i.id = d.item_id
         WHERE l.event_id = $1 ORDER BY l.created_at DESC, d.id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(EventDetail {
        event,
        version: version.unwrap_or_default(),
        linked_notes,
        linked_documents,
    }))
}

/// `GET /api/events/{id}`: the event and what is linked to it.
#[derive(Serialize)]
pub struct EventDetail {
    #[serde(flatten)]
    event: EventView,
    /// Changes with each write of the row. Opaque: compare it, nothing else.
    version: String,
    linked_notes: Vec<LinkedNote>,
    linked_documents: Vec<LinkedDocument>,
}

#[derive(Serialize, sqlx::FromRow)]
struct LinkedNote {
    id: i64,
    title: String,
    category: String,
    updated_at: Stamp,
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
pub(crate) async fn exists(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM events WHERE id = $1 AND NOT purged)")
        .bind(id)
        .fetch_one(pool)
        .await
}

pub(crate) async fn document_exists(pool: &PgPool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM documents WHERE id = $1)")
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
    let Json(req) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    if !exists(&state.pool, id).await? || !document_exists(&state.pool, req.document_id).await? {
        return Err(AppError::not_found());
    }
    sqlx::query("INSERT INTO event_documents (event_id, document_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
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
    sqlx::query("DELETE FROM event_documents WHERE event_id = $1 AND document_id = $2")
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
        sqlx::query_as("SELECT id FROM tasks WHERE event_id = $1 ORDER BY status, position, id")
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
        AppError::bad(tr(
            "invalid date: ISO with timezone, or YYYY-MM-DD for an all-day event",
            "date invalide : ISO avec fuseau, ou AAAA-MM-JJ pour une journée entière",
        ))
    })?;
    let at = to_utc(tz, d.and_time(NaiveTime::MIN))
        .ok_or_else(|| AppError::bad(tr("invalid date", "date invalide")))?;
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
                all_day_end(e, 1, tz)
                    .ok_or_else(|| AppError::bad(tr("invalid date", "date invalide")))?
            } else {
                e
            })
        }
        None if all_day => all_day_end(s, 1, tz),
        None => None,
    };
    if e.is_some_and(|e| e < s) {
        return Err(AppError::bad(tr(
            "end must be after start",
            "la fin doit être après le début",
        )));
    }
    if e.is_some_and(|e| e - s > Duration::days(366)) {
        return Err(AppError::bad(tr(
            "an event lasts at most one year",
            "un événement dure au plus un an",
        )));
    }
    Ok((s, e, all_day))
}

fn clean_title(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 240 {
        return Err(AppError::bad(tr(
            "title must be 1 to 240 characters",
            "le titre doit contenir de 1 à 240 caractères",
        )));
    }
    Ok(t.to_string())
}

fn clean_text(raw: Option<String>, max: usize, what: &str) -> Result<Option<String>, AppError> {
    let Some(v) = raw.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > max {
        return Err(AppError::bad(tr!(
            "{what} too long ({max} characters max)",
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
        return Err(AppError::bad(tr(
            "invalid color (#rrggbb format)",
            "couleur invalide (format #rrggbb)",
        )));
    }
    Ok(Some(c))
}

fn clean_reminder(m: Option<i64>) -> Result<Option<i64>, AppError> {
    if m.is_some_and(|m| !(0..=10_080).contains(&m)) {
        return Err(AppError::bad(tr(
            "reminder must be between 0 minutes and 7 days before",
            "rappel entre 0 minute et 7 jours avant",
        )));
    }
    Ok(m)
}

fn clean_reminders(raw: Option<Vec<i64>>) -> Result<Option<Vec<i64>>, AppError> {
    let Some(list) = raw.map(sorted_leads) else {
        return Ok(None);
    };
    if list.len() > MAX_REMINDERS {
        return Err(AppError::bad(tr!(
            "at most {MAX_REMINDERS} reminders",
            "{MAX_REMINDERS} rappels au maximum"
        )));
    }
    for m in &list {
        clean_reminder(Some(*m))?;
    }
    Ok(Some(list))
}

/// A link the page may open: http or https and a host, nothing else (`javascript:` would run in the page).
fn clean_url(raw: Option<String>) -> Result<Option<String>, AppError> {
    let Some(url) = clean_text(raw, 2_000, tr("link", "lien"))? else {
        return Ok(None);
    };
    let rest = url
        .split_once("://")
        .filter(|(scheme, _)| ["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()))
        .map(|(_, rest)| rest);
    if !rest.is_some_and(|r| r.starts_with(|c: char| c.is_alphanumeric() || c == '['))
        || url.contains(|c: char| c.is_whitespace() || c.is_control())
    {
        return Err(AppError::bad(tr(
            "invalid link: it must start with https:// or http://",
            "lien invalide : il doit commencer par https:// ou http://",
        )));
    }
    Ok(Some(url))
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
    #[serde(default)]
    reminders: Option<Vec<i64>>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    note: Option<String>,
    /// Existing notes and documents to link, saved with the event or not at all.
    #[serde(default)]
    note_ids: Vec<i64>,
    #[serde(default)]
    document_ids: Vec<i64>,
}

pub async fn create(
    State(state): State<AppState>,
    body: Result<Json<EventCreate>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<EventView>), AppError> {
    let Json(req) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    let tz = state.notifier.timezone();
    let title = clean_title(&req.title)?;
    let (start, end, all_day) =
        resolve_span(&req.start_at, req.end_at.as_deref(), req.all_day, tz)?;
    let mut tx = state.pool.begin().await?;
    let uid = format!("manual-{}@helvyx", helvyx_core::config::random_hex(12));
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO events
         (uid, title, start_at, end_at, all_day, location, description, category, color, rrule,
          reminder_minutes, reminders, url, note, manual, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, true, now())
         RETURNING id",
    )
    .bind(uid)
    .bind(title)
    .bind(start)
    .bind(end)
    .bind(all_day)
    .bind(clean_text(req.location, 200, "lieu")?)
    .bind(clean_text(req.description, 20_000, "description")?)
    .bind(clean_category(req.category)?)
    .bind(clean_color(req.color)?)
    .bind(clean_rrule(req.rrule, tz)?)
    .bind(clean_reminder(req.reminder_minutes)?)
    .bind(clean_reminders(req.reminders)?)
    .bind(clean_url(req.url)?)
    .bind(clean_text(req.note, 5_000, "note")?)
    .fetch_one(&mut *tx)
    .await?;
    let known = sqlx::query("UPDATE notes SET event_id = $1 WHERE id = ANY($2)")
        .bind(id)
        .bind(&req.note_ids)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        + sqlx::query(
            "INSERT INTO event_documents (event_id, document_id)
             SELECT $1, id FROM documents WHERE id = ANY($2)",
        )
        .bind(id)
        .bind(&req.document_ids)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if known != (req.note_ids.len() + req.document_ids.len()) as u64 {
        return Err(AppError::bad(tr(
            "a linked note or document no longer exists: nothing was saved",
            "une note ou un document à lier n'existe plus : rien n'est enregistré",
        )));
    }
    tx.commit().await?;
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
    url: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    reminder_minutes: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    reminders: Option<Option<Vec<i64>>>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    note: Option<Option<String>>,
    /// The `version` the page started from. Given and no longer the stored one: 409, nothing written.
    #[serde(default)]
    base_version: Option<String>,
}

impl EventPatch {
    fn touches_synced_fields(&self) -> bool {
        self.title.is_some()
            || self.start_at.is_some()
            || self.end_at.is_some()
            || self.all_day.is_some()
            || self.location.is_some()
            || self.url.is_some()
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
    let Json(p) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    let current = fetch(&state.pool, id).await?;
    if !current.manual && p.touches_synced_fields() {
        return Err(AppError::bad(tr(
            "synced event: only hide, note, reminder, and color can be edited",
            "événement synchronisé : seuls masquer, note, rappel et couleur sont modifiables",
        )));
    }
    let tz = state.notifier.timezone();

    // Recompute the span from the merged values so all-day stays coherent.
    let span = if p.start_at.is_some() || p.end_at.is_some() || p.all_day.is_some() {
        let all_day = p.all_day.unwrap_or(current.all_day);
        let start_raw = match (&p.start_at, all_day) {
            (Some(s), _) => s.clone(),
            (None, true) => current
                .start_at
                .at()
                .with_timezone(&tz)
                .date_naive()
                .to_string(),
            (None, false) => current.start_at.to_string(),
        };
        let end_raw = match &p.end_at {
            Some(e) => e.clone(),
            None if all_day && p.all_day.is_some() => None,
            None => current.end_at.clone().map(Into::into),
        };
        Some(resolve_span(&start_raw, end_raw.as_deref(), all_day, tz)?)
    } else {
        None
    };

    let mut qb: sqlx::QueryBuilder<sqlx::Postgres> =
        sqlx::QueryBuilder::new("UPDATE events SET updated_at = now()");
    if let Some(t) = p.title {
        qb.push(", title = ").push_bind(clean_title(&t)?);
    }
    if let Some((s, e, all_day)) = span {
        qb.push(", start_at = ").push_bind(s);
        qb.push(", end_at = ").push_bind(e);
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
    if let Some(v) = p.url {
        qb.push(", url = ").push_bind(clean_url(v)?);
    }
    // One of the two says the reminders: writing one clears the other.
    if let Some(v) = p.reminders {
        qb.push(", reminder_minutes = NULL, reminders = ")
            .push_bind(clean_reminders(v)?);
    } else if let Some(v) = p.reminder_minutes {
        qb.push(", reminders = NULL, reminder_minutes = ")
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
    // In the write itself: of two requests at once, the second sees the first.
    let checked = p.base_version.is_some();
    if let Some(base) = p.base_version {
        qb.push(" AND xmin::text = ").push_bind(base);
    }
    let written = qb.build().execute(&state.pool).await?.rows_affected();
    if checked && written == 0 {
        return Err(AppError {
            status: StatusCode::CONFLICT,
            message: tr(
                "this event was modified elsewhere: nothing was saved",
                "cet événement a été modifié ailleurs : rien n'a été enregistré",
            )
            .into(),
        });
    }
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
pub(crate) async fn with_moved(pool: &PgPool, id: i64) -> Result<Vec<i64>, sqlx::Error> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT b.id FROM events a
         JOIN events b ON b.id = a.id OR substr(b.uid, 1, length(a.uid) + 1) = a.uid || '#'
         WHERE a.id = $1",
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
            "UPDATE events SET trashed_at = coalesce(trashed_at, now()) WHERE id = $1 AND NOT purged",
        )
        .bind(id)
        .execute(&state.pool)
        .await?;
    }
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "id": id, "trashed": true })))
}

/// A button of an event's push (see `notification_action`). Returns what to say.
pub(crate) async fn push_button(
    pool: &PgPool,
    id: i64,
    occurrence: DateTime<Utc>,
    action: &str,
) -> Result<String, AppError> {
    let title = fetch(pool, id).await?.title;
    match action {
        ACTION_REMIND_AGAIN => {
            let again =
                helvyx_ingest::reminders::remind_event_again(pool, id, occurrence, Utc::now());
            if !again.await? {
                return Err(AppError::not_found());
            }
            Ok(tr!(
                "Reminder in 10 min: {title}",
                "Rappel dans 10 min : {title}"
            ))
        }
        ACTION_IGNORE => {
            helvyx_ingest::reminders::ignore_event_occurrence(pool, id, occurrence).await?;
            Ok(tr!(
                "No more reminders for this one: {title}",
                "Plus de rappel cette fois : {title}"
            ))
        }
        _ => Err(AppError::bad(tr("unknown action", "action inconnue"))),
    }
}

// ---------- past events inbox ----------

#[derive(Deserialize)]
pub struct PastQuery {
    days: Option<i64>,
}

/// Inbox window in days: the requested one, else at least the default and at least
/// as long as past events stay in the agenda.
pub(crate) async fn past_days(state: &AppState, requested: Option<i64>) -> Result<i64, AppError> {
    let days = match requested {
        Some(days) => days,
        None => helvyx_core::cleanup::load(&state.pool, &state.cfg.cleanup)
            .await
            .map_err(AppError::internal)?
            .past_event_days
            .max(helvyx_core::trash::INBOX_DEFAULT_DAYS),
    };
    Ok(days.clamp(1, helvyx_core::trash::INBOX_MAX_DAYS))
}

/// Events that ended recently and wait for a decision.
pub async fn past(
    State(state): State<AppState>,
    Query(q): Query<PastQuery>,
) -> Result<Json<Vec<EventView>>, AppError> {
    let days = past_days(&state, q.days).await?;
    let rows = inbox_rows(&state.pool, days).await?;
    let mut out: Vec<EventView> = rows
        .iter()
        .map(|e| series_view(e, state.notifier.timezone()))
        .collect();
    enrich(&state, &mut out);
    Ok(Json(out))
}

async fn inbox_rows(pool: &PgPool, days: i64) -> Result<Vec<Event>, sqlx::Error> {
    let now = Utc::now();
    sqlx::query_as(AssertSqlSafe(format!(
        "{EVENT_SELECT} AS e WHERE {} ORDER BY e.start_at DESC, e.id DESC LIMIT 500",
        helvyx_core::trash::PAST_EVENT_FILTER
    )))
    .bind(now)
    .bind(now - Duration::days(days))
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

pub async fn decide(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<Decide>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(req) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    let event = fetch(&state.pool, id).await?;
    if event.trashed_at.is_some() {
        return Err(AppError::bad(tr(
            "this event is in the trash",
            "cet événement est dans la corbeille",
        )));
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
                 VALUES ($1, $2, false, $3, 'manual', false, (SELECT coalesce(max(position), 0) + 1 FROM tasks),
                         now())
                 RETURNING id",
            )
            .bind(title)
            .bind(due)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query("UPDATE events SET decided_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            let task = crate::tasks::load(pool, state.notifier.timezone(), task_id).await?;
            json!({ "ok": true, "task": task })
        }
        "archive" => {
            for id in with_moved(pool, id).await? {
                sqlx::query("UPDATE events SET archived = true, decided_at = now() WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            json!({ "ok": true })
        }
        "trash" => {
            for id in with_moved(pool, id).await? {
                helvyx_ingest::reminders::cancel_event_reminders(pool, id).await?;
                sqlx::query(
                    "UPDATE events SET trashed_at = now(), decided_at = now() WHERE id = $1",
                )
                .bind(id)
                .execute(pool)
                .await?;
            }
            json!({ "ok": true })
        }
        _ => {
            return Err(AppError::bad(tr(
                "invalid decision (task, archive, trash)",
                "décision invalide (task, archive, trash)",
            )));
        }
    };
    let _ = state.tx.send("refresh".into());
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideAll {
    action: String,
    /// Inbox window, like `GET /api/events/past?days=` (default: see [`past_days`]).
    #[serde(default)]
    days: Option<i64>,
}

/// Archive the whole inbox in one go.
pub async fn decide_all(
    State(state): State<AppState>,
    body: Result<Json<DecideAll>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(req) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    if req.action != "archive" {
        return Err(AppError::bad(tr(
            "invalid bulk action (archive)",
            "action groupée invalide (archive)",
        )));
    }
    let days = past_days(&state, req.days).await?;
    let ids: Vec<i64> = inbox_rows(&state.pool, days)
        .await?
        .into_iter()
        .map(|e| e.id)
        .collect();
    let mut tx = state.pool.begin().await?;
    // Same order as the automatic archive: neither waits for the other in a circle.
    sqlx::query("SELECT 1 FROM events WHERE id = ANY($1) ORDER BY id FOR UPDATE")
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
    for id in &ids {
        sqlx::query("UPDATE events SET archived = true, decided_at = now() WHERE id = $1")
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

    #[tokio::test]
    async fn a_period_is_read_through_the_index_of_the_stored_span() {
        let pool = helvyx_core::testdb::pool().await;
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at, end_at)
             SELECT 'e' || i, 'E', at, at + interval '1 hour'
             FROM generate_series(1, 5000) i, LATERAL (SELECT '2020-01-01T08:00Z'::timestamptz + i * interval '12 hours' AS at);
             ANALYZE events;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let from = utc("2026-05-01T00:00:00Z").unwrap();
        let plan: Vec<String> =
            sqlx::query_scalar(AssertSqlSafe(format!("EXPLAIN {}", in_range_sql())))
                .bind(false)
                .bind(false)
                .bind(from + Duration::days(7))
                .bind(from)
                .fetch_all(&pool)
                .await
                .unwrap();
        let plan = plan.join("\n");
        assert!(plan.contains("Bitmap Index Scan on events_span"), "{plan}");
        assert!(plan.contains("Index Cond: (span && "), "{plan}");
        assert!(!plan.contains("Seq Scan on events"), "{plan}");
    }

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
            e.all_day = true;
            e.end_at = Stamp::parse(stored);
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
            e.end_at = Stamp::parse(first_end);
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
        e.end_at = Stamp::parse("2027-10-24T01:30:00Z");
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
        e.end_at = Stamp::parse("2027-05-01T07:00:00Z");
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
    fn a_repeated_whole_day_without_an_end_is_listed_until_its_midnight() {
        // Weekly on Saturday or Sunday, in Zurich. A plain day, then the days of 23 and 25 hours.
        for (first, at_18, midnight) in [
            (
                "2027-05-01T22:00:00Z",
                "2027-05-02T16:00:00Z",
                "2027-05-02T22:00:00Z",
            ),
            (
                "2027-03-27T23:00:00Z",
                "2027-03-28T16:00:00Z",
                "2027-03-28T22:00:00Z",
            ),
            (
                "2027-10-30T22:00:00Z",
                "2027-10-31T17:00:00Z",
                "2027-10-31T23:00:00Z",
            ),
        ] {
            let mut e = series("FREQ=WEEKLY;COUNT=2", first, "[]");
            e.all_day = true;
            let listed = |from: DateTime<Utc>| -> Vec<String> {
                let out = expand(&e, TZ, from, from + Duration::days(1), 100);
                assert!(out.iter().all(|v| v.occurrence_end.is_none()));
                out.into_iter().map(|v| v.occurrence_start).collect()
            };
            let midnight = utc(midnight).unwrap();
            assert_eq!(listed(utc(at_18).unwrap()), [first]);
            assert_eq!(listed(midnight - Duration::seconds(1)), [first]);
            assert!(listed(midnight).is_empty(), "{first}: over at midnight");
        }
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
