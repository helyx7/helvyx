//! Task management: rich fields, checklist, filters, recurrence.

use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use helvyx_core::lang::tr;
use helvyx_core::models::Task;
use helvyx_core::recurrence::{Recurrence, to_utc};
use helvyx_core::stamp::Stamp;
use helvyx_core::task::{
    TaskAction, TaskActionRequest, TaskChange, TaskRefusal, TaskStatus, decide, transition,
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool, Postgres, QueryBuilder};

/// Distinguish "absent" (None) from "null" (Some(None)) in a PATCH body.
pub(crate) fn nullable<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ChecklistItem {
    pub id: i64,
    pub text: String,
    pub done: bool,
    pub position: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    pub id: i64,
    pub item_id: Option<i64>,
    pub title: String,
    pub description: Option<String>,
    pub due_at: Option<Stamp>,
    pub remind_at: Option<Stamp>,
    pub due_all_day: bool,
    pub done_at: Option<Stamp>,
    pub priority: i64,
    pub category: Option<String>,
    pub tags: Vec<String>,
    /// Raw JSON of `tags`, kept for older clients.
    pub labels: Option<String>,
    pub status: TaskStatus,
    pub origin: String,
    pub deletable: bool,
    pub recurrence: Option<Recurrence>,
    pub estimate_minutes: Option<i64>,
    pub event_id: Option<i64>,
    pub position: i64,
    pub checklist: Vec<ChecklistItem>,
    pub checklist_done: usize,
    pub checklist_total: usize,
    pub created_at: Stamp,
    pub updated_at: Option<Stamp>,
    #[serde(serialize_with = "helvyx_core::models::zero_one::serialize")]
    pub managed_by_source: bool,
    pub trashed_at: Option<Stamp>,
    /// Days written in an Obsidian note: `2026-12-24`, or null.
    pub scheduled_date: Option<NaiveDate>,
    pub start_date: Option<NaiveDate>,
    /// Its line is gone from its Obsidian note.
    pub source_missing: bool,
    /// Where a synced task came from (`None` for a manual task): shown as a chip in the UI.
    pub source_id: Option<i64>,
    pub source_name: Option<String>,
    pub source_kind: Option<String>,
    pub item_kind: Option<String>,
}

fn parse_tags(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|r| serde_json::from_str::<Vec<String>>(r).ok())
        .unwrap_or_default()
}

/// Stored rule with `month_day` filled in for monthly rules saved before
/// the anchor existed (taken from the local due date).
pub(crate) fn effective_recurrence(
    raw: Option<&str>,
    due_at: Option<&str>,
    tz: Tz,
) -> Option<Recurrence> {
    let mut r: Recurrence = raw.and_then(|r| serde_json::from_str(r).ok())?;
    if r.freq == helvyx_core::recurrence::Freq::Monthly && r.month_day.is_none() {
        r.month_day = due_at
            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.with_timezone(&tz).day() as u8);
    }
    Some(r)
}

fn view(t: Task, checklist: Vec<ChecklistItem>, tz: Tz) -> TaskView {
    let done = checklist.iter().filter(|c| c.done).count();
    TaskView {
        tags: parse_tags(t.labels.as_deref()),
        recurrence: effective_recurrence(t.recurrence.as_deref(), t.due_at.as_deref(), tz),
        deletable: t.origin == "manual",
        checklist_done: done,
        checklist_total: checklist.len(),
        checklist,
        id: t.id,
        item_id: t.item_id,
        title: t.title,
        description: t.description,
        due_at: t.due_at,
        remind_at: t.remind_at,
        due_all_day: t.due_all_day,
        done_at: t.done_at,
        priority: t.priority,
        category: t.category,
        labels: t.labels,
        status: t.status,
        origin: t.origin,
        estimate_minutes: t.estimate_minutes,
        event_id: t.event_id,
        position: t.position,
        created_at: t.created_at,
        updated_at: t.updated_at,
        managed_by_source: t.managed_by_source,
        trashed_at: t.trashed_at,
        scheduled_date: t.scheduled_date,
        start_date: t.start_date,
        source_missing: false,
        source_id: None,
        source_name: None,
        source_kind: None,
        item_kind: None,
    }
}

pub(crate) async fn views(
    pool: &PgPool,
    tz: Tz,
    tasks: Vec<Task>,
) -> Result<Vec<TaskView>, sqlx::Error> {
    if tasks.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT task_id, id, text, done, position FROM task_checklist WHERE task_id IN (",
    );
    let mut sep = qb.separated(", ");
    for t in &tasks {
        sep.push_bind(t.id);
    }
    qb.push(") ORDER BY position, id");
    let rows: Vec<(i64, i64, String, bool, i64)> = qb.build_query_as().fetch_all(pool).await?;
    let origins = origins(pool, &tasks).await?;
    Ok(tasks
        .into_iter()
        .map(|t| {
            let origin = t
                .item_id
                .and_then(|id| origins.iter().find(|o| o.0 == id))
                .cloned();
            let items = rows
                .iter()
                .filter(|r| r.0 == t.id)
                .map(|r| ChecklistItem {
                    id: r.1,
                    text: r.2.clone(),
                    done: r.3,
                    position: r.4,
                })
                .collect();
            let mut v = view(t, items, tz);
            if let Some((_, item_kind, source_id, source_name, source_kind, missing)) = origin {
                v.source_missing = missing;
                v.item_kind = Some(item_kind);
                v.source_id = source_id;
                v.source_name = source_name;
                v.source_kind = source_kind;
            }
            v
        })
        .collect())
}

type Origin = (
    i64,
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    bool,
);

/// Item kind and source of each linked item: (item id, item kind, source id, name, kind, line gone from its note).
async fn origins(pool: &PgPool, tasks: &[Task]) -> Result<Vec<Origin>, sqlx::Error> {
    let ids: Vec<i64> = tasks.iter().filter_map(|t| t.item_id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT i.id, i.kind, s.id, s.name, s.kind,
                EXISTS (SELECT 1 FROM tasks t WHERE t.item_id = i.id AND t.source_missing_since IS NOT NULL)
         FROM items i LEFT JOIN sources s ON s.id = i.source_id WHERE i.id IN (",
    );
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id);
    }
    qb.push(")");
    qb.build_query_as().fetch_all(pool).await
}

pub async fn load(pool: &PgPool, tz: Tz, id: i64) -> Result<TaskView, AppError> {
    let task: Task = sqlx::query_as(AssertSqlSafe(format!("{TASK_SELECT} WHERE id = $1")))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    Ok(views(pool, tz, vec![task]).await?.remove(0))
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<TaskView>, AppError> {
    Ok(Json(
        load(&state.pool, state.notifier.timezone(), id).await?,
    ))
}

// ---------- validation ----------

pub(crate) fn clean_title(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 240 {
        return Err(AppError::bad(tr(
            "title must be 1 to 240 characters",
            "le titre doit contenir de 1 à 240 caractères",
        )));
    }
    Ok(t.to_string())
}

fn clean_description(raw: Option<String>) -> Result<Option<String>, AppError> {
    let Some(d) = raw else { return Ok(None) };
    if d.chars().count() > 20_000 {
        return Err(AppError::bad(tr(
            "description too long (20,000 characters max)",
            "description trop longue (20 000 caractères max)",
        )));
    }
    let d = d.trim();
    Ok(Some(d.to_string()).filter(|d| !d.is_empty()))
}

fn clean_priority(p: i64) -> Result<i64, AppError> {
    if !(0..=3).contains(&p) {
        return Err(AppError::bad(tr(
            "priority must be between 0 and 3",
            "la priorité doit être comprise entre 0 et 3",
        )));
    }
    Ok(p)
}

pub(crate) fn clean_category(raw: Option<String>) -> Result<Option<String>, AppError> {
    let Some(c) = raw.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    if c.chars().count() > 60 {
        return Err(AppError::bad(tr(
            "category too long (60 characters max)",
            "catégorie trop longue (60 caractères max)",
        )));
    }
    Ok(Some(c))
}

fn clean_tags(raw: Vec<String>) -> Result<String, AppError> {
    let mut tags: Vec<String> = Vec::new();
    for t in raw {
        let t = t.trim().trim_start_matches('#').trim().to_string();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > 40 {
            return Err(AppError::bad(tr(
                "tag too long (40 characters max)",
                "étiquette trop longue (40 caractères max)",
            )));
        }
        if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            tags.push(t);
        }
    }
    if tags.len() > 20 {
        return Err(AppError::bad(tr("20 tags max", "20 étiquettes au maximum")));
    }
    Ok(serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()))
}

/// Validate a rule; a monthly rule gets its anchor day from the due date
/// (local) so later occurrences never drift.
fn clean_recurrence(
    raw: Option<Recurrence>,
    due: Option<&str>,
    tz: Tz,
) -> Result<Option<String>, AppError> {
    let Some(mut r) = raw else { return Ok(None) };
    if r.freq == helvyx_core::recurrence::Freq::Monthly && r.month_day.is_none() {
        let day = due
            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.with_timezone(&tz).day() as u8)
            .unwrap_or_else(|| Utc::now().with_timezone(&tz).day() as u8);
        r.month_day = Some(day);
    }
    r.validate().map_err(AppError::bad)?;
    Ok(Some(serde_json::to_string(&r).unwrap_or_default()))
}

fn clean_estimate(m: Option<i64>) -> Result<Option<i64>, AppError> {
    if m.is_some_and(|m| !(1..=10_080).contains(&m)) {
        return Err(AppError::bad(tr(
            "estimated duration must be between 1 minute and 7 days",
            "durée estimée entre 1 minute et 7 jours",
        )));
    }
    Ok(m)
}

fn clean_check_text(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 300 {
        return Err(AppError::bad(tr(
            "a checklist item must be 1 to 300 characters",
            "un point de liste contient de 1 à 300 caractères",
        )));
    }
    Ok(t.to_string())
}

/// `due_at` (ISO with offset) or `due_date` (YYYY-MM-DD, all-day = end of
/// that local day). Returns (due_at UTC, all_day).
pub(crate) fn resolve_due(
    due_at: Option<&str>,
    due_date: Option<&str>,
    tz: Tz,
) -> Result<Option<(Stamp, bool)>, AppError> {
    match (due_at, due_date) {
        (Some(_), Some(_)) => Err(AppError::bad(tr(
            "provide either a due date with time or a date only, not both",
            "donne soit une échéance avec heure, soit une date, pas les deux",
        ))),
        (Some(at), None) => Ok(Some((crate::parse_task_due(at)?, false))),
        (None, Some(date)) => {
            let d = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").map_err(|_| {
                AppError::bad(tr(
                    "invalid date (YYYY-MM-DD)",
                    "date invalide (AAAA-MM-JJ)",
                ))
            })?;
            let end = to_utc(
                tz,
                d.and_time(NaiveTime::from_hms_opt(23, 59, 0).unwrap_or_default()),
            )
            .ok_or_else(|| AppError::bad(tr("invalid date", "date invalide")))?;
            Ok(Some((end.into(), true)))
        }
        (None, None) => Ok(None),
    }
}

async fn check_event(pool: &PgPool, event_id: Option<i64>) -> Result<(), AppError> {
    if let Some(id) = event_id {
        let found: Option<(i64,)> = sqlx::query_as("SELECT id FROM events WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        if found.is_none() {
            return Err(AppError::bad(tr(
                "linked event not found",
                "événement lié introuvable",
            )));
        }
    }
    Ok(())
}

/// Task columns with the description fallback: NULL means "not set" (show the
/// linked item's body), '' means "cleared by the user" (show nothing).
pub(crate) const TASK_SELECT: &str =
    "SELECT id, item_id, title, due_at, remind_at, done_at, priority,
    category, labels, status, created_at, managed_by_source,
    CASE WHEN tasks.description IS NULL
         THEN (SELECT body_md FROM items WHERE items.id = tasks.item_id)
         ELSE NULLIF(tasks.description, '') END AS description,
    due_all_day, recurrence, estimate_minutes, event_id, position, origin, updated_at, trashed_at,
    scheduled_date, start_date
    FROM tasks";

/// A task snoozed with "Me le rappeler" stays out of the active lists until then.
const NOT_SNOOZED: &str = "(remind_at IS NULL OR remind_at <= now())";

// ---------- list ----------

#[derive(Deserialize)]
pub struct TaskQuery {
    view: Option<String>,
    status: Option<String>,
    priority: Option<i64>,
    priority_min: Option<i64>,
    tag: Option<String>,
    category: Option<String>,
    due_from: Option<String>,
    due_to: Option<String>,
    has_due: Option<bool>,
    q: Option<String>,
    sort: Option<String>,
    order: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
    event_id: Option<i64>,
    /// Also return tasks done in the last 24 h (shown struck through).
    #[serde(default)]
    recent_done: bool,
}

/// Windows (hours) for done and retired tasks in the lists, from the settings (#54).
#[derive(Clone, Copy)]
pub(crate) struct RecentWindows {
    pub done_hours: i64,
    pub retired_hours: i64,
}

async fn recent_windows(state: &AppState) -> Result<RecentWindows, AppError> {
    let c = helvyx_core::cleanup::load(&state.pool, &state.cfg.cleanup)
        .await
        .map_err(AppError::internal)?;
    Ok(RecentWindows {
        done_hours: c.done_task_days * 24,
        retired_hours: c.retired_task_days * 24,
    })
}

fn status_filter(q: &TaskQuery, w: RecentWindows) -> Result<String, AppError> {
    if let Some(view) = q.view.as_deref() {
        return Ok(match view {
            "active" => format!("status IN ('open', 'late') AND {NOT_SNOOZED}"),
            "review" => format!(
                "status = 'open' AND due_at IS NOT NULL AND due_at < now() AND {NOT_SNOOZED}"
            ),
            "late" => format!("status = 'late' AND {NOT_SNOOZED}"),
            "reminders" => {
                "status IN ('open', 'late') AND remind_at IS NOT NULL AND remind_at > now()".into()
            }
            "done" => "status = 'done'".into(),
            "dismissed" => "status = 'dismissed'".into(),
            "history" => "status IN ('done', 'dismissed')".into(),
            // With recent_done, done and retired tasks past their window go to the Corbeille.
            "all" if q.recent_done => format!(
                "(status NOT IN ('done', 'dismissed')
                  OR (status = 'done' AND done_at >= now() - interval '{} hours')
                  OR (status = 'dismissed' AND dismissed_at >= now() - interval '{} hours'))",
                w.done_hours, w.retired_hours
            ),
            "all" => "1 = 1".into(),
            _ => {
                return Err(AppError::bad(tr(
                    "invalid task filter",
                    "filtre de tâches invalide",
                )));
            }
        });
    }
    let raw = q.status.as_deref().unwrap_or("active");
    let mut statuses = Vec::new();
    for s in raw.split(',').map(str::trim) {
        match s {
            "all" => return Ok("1 = 1".into()),
            "active" => statuses.extend(["open", "late"]),
            "open" | "late" | "done" | "dismissed" => statuses.push(s),
            _ => {
                return Err(AppError::bad(tr(
                    "invalid task status (open, late, done, dismissed, active, all)",
                    "statut de tâche invalide (open, late, done, dismissed, active, all)",
                )));
            }
        }
    }
    Ok(format!(
        "status IN ({})",
        statuses
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn iso(raw: &str) -> Result<DateTime<Utc>, AppError> {
    if let Ok(d) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(d.and_time(NaiveTime::MIN).and_utc());
    }
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|_| AppError::bad(tr("invalid filter date", "date de filtre invalide")))
}

/// Letters and digits only: the search looks for words. With a sign, only for the text as written.
/// An accent typed as its own character (`e` + U+0301) is no sign: PostgreSQL (`unaccent`) removes it.
pub(crate) fn only_words(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '\u{300}'..='\u{36f}'))
}

/// Words, with nothing but the signs that stand between words: « l'examen », « chimie, examen ». Not « C++ » or
/// « doc-12 »: their signs are part of the name, and the word « C » alone is another one.
pub(crate) fn separate_words(text: &str) -> bool {
    let between = ['\'', '’', ',', ';', '!', '?', '(', ')', '"', '«', '»'];
    only_words(&text.replace(between, " "))
}

/// The end of `fold_text(column) LIKE '%' || regexp_replace(fold_text(<text>`.
/// Folded, then escaped: folding turns `％`, `＿` and `＼` into LIKE wildcards.
const LIKE_ESCAPED: &str = r"), '([\\%_])', '\\\1', 'g') || '%'";

/// Stands for the text searched in `as_written`.
const TEXT: &str = "{text}";

/// `column` has the text `TEXT` as written. `json_list(labels)`: one of its elements, not the raw JSON, where `[` or
/// `"` is in every row. Each column has its trigram index (0005 to 0021): one without, and the search reads the whole
/// table. `fold_list` is only for the index: it is slower than `EXISTS`, which comes first.
fn as_written(column: &str) -> String {
    let like = format!("LIKE '%' || regexp_replace(fold_text({TEXT}{LIKE_ESCAPED}");
    match column.strip_prefix("json_list(") {
        Some(list) => format!(
            "(EXISTS (SELECT 1 FROM {column} AS v WHERE fold_text(v) {like}) AND fold_list({list} {like})"
        ),
        None => format!("fold_text({column}) {like}"),
    }
}

/// Rows with the text `TEXT` as written in one of `columns`. The last condition finds no row and changes only the plan:
/// without two letters or digits together (« C++ ») a trigram index gives every row, slower than reading the table. With
/// them, PostgreSQL removes the condition when it plans.
fn any_as_written(columns: &[&str]) -> String {
    let any: Vec<String> = columns.iter().map(|column| as_written(column)).collect();
    let first = columns[0];
    format!(
        "({} OR ({TEXT} !~ '[[:alnum:]]{{2}}' AND {first} IS DISTINCT FROM {first}))",
        any.join(" OR ")
    )
}

/// Rows with the text of the parameter `param` (`$1`) as written anywhere in one of `columns`.
pub(crate) fn literal_sql(param: &str, columns: &[&str]) -> String {
    any_as_written(columns).replace(TEXT, param)
}

/// Rows with every word of `param` in the stored vector `search`, or its text as written in one of `columns`.
/// The words count for a text with a sign too: « l'examen » or « chimie, examen » is not always written so.
pub(crate) fn search_sql(param: &str, search: &str, columns: &[&str]) -> String {
    let words = format!("{search} @@ (SELECT search_query({param}))");
    if columns.is_empty() {
        words
    } else {
        format!("({words} OR {})", literal_sql(param, columns))
    }
}

/// Rows with `text` as written anywhere in one of `columns`. Words alone also find the rows that have every
/// one of them (start of a word, French or English stem, column `search`), whatever is between them; « 100% » or
/// « doc-12 » stay literal.
pub(crate) fn push_search(qb: &mut QueryBuilder<Postgres>, text: &str, columns: &[&str]) {
    qb.push(" AND (false");
    if separate_words(text) {
        // In a subquery, search_query runs once. Written directly, it runs again for every row.
        qb.push(" OR search @@ (SELECT search_query(")
            .push_bind(text)
            .push("))");
    }
    push_literal(qb, text, columns);
    qb.push(")");
}

/// Adds the rows with `text` as written in one of `columns` to a condition.
pub(crate) fn push_literal(qb: &mut QueryBuilder<Postgres>, text: &str, columns: &[&str]) {
    qb.push(" OR ");
    for (nth, sql) in any_as_written(columns).split(TEXT).enumerate() {
        if nth > 0 {
            qb.push_bind(text);
        }
        qb.push(sql);
    }
}

/// First sort key of a search: the best match. A row found by a part of a word only has rank 0.
/// Nothing for a text with a sign: the usual order stays.
pub(crate) fn push_rank(qb: &mut QueryBuilder<Postgres>, text: &str) {
    if separate_words(text) {
        qb.push("ts_rank(search, (SELECT search_query(")
            .push_bind(text)
            .push("))) DESC, ");
    }
}

/// Rows a list returns at most, whatever `limit` says.
const MAX_LIMIT: i64 = 5000;

/// `limit` and `offset` of a list, inside their bounds.
pub(crate) fn page(limit: Option<i64>, offset: Option<i64>, default: i64) -> (i64, i64) {
    (
        limit.unwrap_or(default).clamp(1, MAX_LIMIT),
        offset.unwrap_or(0).max(0),
    )
}

/// Header with the number of rows that match the filters, on every page.
pub(crate) fn total_count(total: i64) -> [(&'static str, String); 1] {
    [("x-total-count", total.to_string())]
}

/// The `WHERE` of the list: the same for the count and for the page.
fn push_filters(
    qb: &mut QueryBuilder<Postgres>,
    q: &TaskQuery,
    windows: RecentWindows,
) -> Result<(), AppError> {
    qb.push(" WHERE trashed_at IS NULL AND NOT purged AND ((")
        .push(status_filter(q, windows)?)
        .push(")");
    if q.recent_done {
        qb.push(format!(
            " OR (status = 'done' AND done_at >= now() - interval '{} hours')",
            windows.done_hours
        ));
    }
    qb.push(")");
    if let Some(p) = q.priority {
        qb.push(" AND priority = ").push_bind(p);
    }
    if let Some(p) = q.priority_min {
        qb.push(" AND priority >= ").push_bind(p);
    }
    if let Some(tag) = q.tag.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        qb.push(" AND EXISTS (SELECT 1 FROM json_list(tasks.labels) AS value WHERE lower(value) = lower(")
            .push_bind(tag.trim_start_matches('#').to_string())
            .push("))");
    }
    if let Some(c) = q.category.as_deref().filter(|c| !c.is_empty()) {
        qb.push(" AND category = ").push_bind(c.to_string());
    }
    if let Some(f) = q.due_from.as_deref() {
        qb.push(" AND due_at IS NOT NULL AND due_at >= (")
            .push_bind(iso(f)?)
            .push(")");
    }
    if let Some(t) = q.due_to.as_deref() {
        qb.push(" AND due_at IS NOT NULL AND due_at <= (")
            .push_bind(iso(t)?)
            .push(")");
    }
    match q.has_due {
        Some(true) => {
            qb.push(" AND due_at IS NOT NULL");
        }
        Some(false) => {
            qb.push(" AND due_at IS NULL");
        }
        None => {}
    }
    if let Some(e) = q.event_id {
        qb.push(" AND event_id = ").push_bind(e);
    }
    if let Some(text) = search_text(q) {
        // The stored vector has the words of the labels; a text with a sign is looked for in them as written.
        let columns = ["title", "description", "json_list(labels)"];
        push_search(qb, text, &columns[..if only_words(text) { 2 } else { 3 }]);
    }
    Ok(())
}

fn search_text(q: &TaskQuery) -> Option<&str> {
    q.q.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<TaskQuery>,
) -> Result<impl IntoResponse, AppError> {
    let windows = recent_windows(&state).await?;
    let mut count: QueryBuilder<Postgres> = QueryBuilder::new("SELECT count(*) FROM tasks");
    push_filters(&mut count, &q, windows)?;
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(TASK_SELECT);
    push_filters(&mut qb, &q, windows)?;
    let desc = match q.order.as_deref() {
        None => None,
        Some("asc") => Some(false),
        Some("desc") => Some(true),
        Some(_) => {
            return Err(AppError::bad(tr(
                "invalid order (asc or desc)",
                "ordre invalide (asc ou desc)",
            )));
        }
    };
    let dir = |default_desc: bool| {
        if desc.unwrap_or(default_desc) {
            "DESC"
        } else {
            "ASC"
        }
    };
    qb.push(" ORDER BY ");
    if let (Some(text), None) = (search_text(&q), &q.sort) {
        push_rank(&mut qb, text);
    }
    let order = match q.sort.as_deref().unwrap_or("due") {
        "due" => format!(
            "CASE WHEN due_at IS NULL THEN 1 ELSE 0 END, due_at {}, priority DESC, id",
            dir(false)
        ),
        "priority" => format!(
            "priority {}, CASE WHEN due_at IS NULL THEN 1 ELSE 0 END, due_at, id",
            dir(true)
        ),
        "created" => format!("id {}", dir(true)),
        "title" => format!("lower(title) {}, id", dir(false)),
        "manual" => format!("position {}, id", dir(false)),
        _ => {
            return Err(AppError::bad(tr(
                "invalid sort (due, priority, created, title, manual)",
                "tri invalide (due, priority, created, title, manual)",
            )));
        }
    };
    qb.push(order);
    let (limit, offset) = page(q.limit, q.offset, 300);
    qb.push(" LIMIT ").push_bind(limit);
    qb.push(" OFFSET ").push_bind(offset);
    let total: i64 = count.build_query_scalar().fetch_one(&state.pool).await?;
    let rows: Vec<Task> = qb.build_query_as().fetch_all(&state.pool).await?;
    let tasks = views(&state.pool, state.notifier.timezone(), rows).await?;
    Ok((total_count(total), Json(tasks)))
}

pub async fn tags(State(state): State<AppState>) -> Result<Json<Vec<Value>>, AppError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        // Case-insensitive: "Urgent" and "urgent" are one tag (first spelling wins).
        "SELECT min(value COLLATE \"C\"), count(*) FROM tasks, json_list(tasks.labels) AS value
         WHERE status IN ('open', 'late') AND trashed_at IS NULL AND NOT purged GROUP BY lower(value) ORDER BY count(*) DESC, lower(value) LIMIT 200",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(tag, count)| json!({ "tag": tag, "count": count }))
            .collect(),
    ))
}

// ---------- create ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCheck {
    text: String,
    #[serde(default)]
    done: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskCreate {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    due_at: Option<String>,
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    item_id: Option<i64>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    recurrence: Option<Recurrence>,
    #[serde(default)]
    estimate_minutes: Option<i64>,
    #[serde(default)]
    event_id: Option<i64>,
    #[serde(default)]
    checklist: Vec<NewCheck>,
}

pub async fn create(
    State(state): State<AppState>,
    body: Result<Json<TaskCreate>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<TaskView>), AppError> {
    let Json(req) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    let tz = state.notifier.timezone();
    let title = clean_title(&req.title)?;
    let description = clean_description(req.description)?;
    let priority = clean_priority(req.priority.unwrap_or(0))?;
    let category = clean_category(req.category)?;
    let tags = clean_tags(req.tags)?;
    let estimate = clean_estimate(req.estimate_minutes)?;
    let due = resolve_due(req.due_at.as_deref(), req.due_date.as_deref(), tz)?;
    let recurrence = clean_recurrence(req.recurrence, due.as_ref().map(|d| &*d.0), tz)?;
    check_event(&state.pool, req.event_id).await?;
    if req.checklist.len() > 100 {
        return Err(AppError::bad(tr(
            "100 checklist items max",
            "100 points de liste au maximum",
        )));
    }
    let checklist = req
        .checklist
        .into_iter()
        .map(|c| Ok((clean_check_text(&c.text)?, c.done)))
        .collect::<Result<Vec<_>, AppError>>()?;

    if let Some(item_id) = req.item_id {
        let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM items WHERE id = $1")
            .bind(item_id)
            .fetch_optional(&state.pool)
            .await?;
        if exists.is_none() {
            return Err(AppError::not_found());
        }
        let existing: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM tasks WHERE item_id = $1 LIMIT 1")
                .bind(item_id)
                .fetch_optional(&state.pool)
                .await?;
        if existing.is_some() {
            return Err(AppError::bad(tr(
                "this item already has a task",
                "cet élément possède déjà une tâche",
            )));
        }
    }

    let mut tx = state.pool.begin().await?;
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO tasks
         (item_id, title, description, due_at, due_all_day, priority, category, labels, recurrence,
          estimate_minutes, event_id, status, managed_by_source, origin, position, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'open', false, 'manual',
                 (SELECT coalesce(max(position), 0) + 1 FROM tasks),
                 now())
         RETURNING id",
    )
    .bind(req.item_id)
    .bind(title)
    .bind(description)
    .bind(due.as_ref().map(|d| d.0.clone()))
    .bind(due.as_ref().is_some_and(|d| d.1))
    .bind(priority)
    .bind(category)
    .bind(tags)
    .bind(recurrence)
    .bind(estimate)
    .bind(req.event_id)
    .fetch_one(&mut *tx)
    .await?;
    for (pos, (text, done)) in checklist.into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO task_checklist (task_id, text, done, position) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(text)
        .bind(done)
        .bind(pos as i64)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok((
        StatusCode::CREATED,
        Json(load(&state.pool, state.notifier.timezone(), id).await?),
    ))
}

// ---------- update ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskPatch {
    #[serde(default)]
    title: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    due_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    due_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    category: Option<Option<String>>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nullable")]
    recurrence: Option<Option<Recurrence>>,
    #[serde(default, deserialize_with = "nullable")]
    estimate_minutes: Option<Option<i64>>,
    #[serde(default, deserialize_with = "nullable")]
    event_id: Option<Option<i64>>,
    #[serde(default)]
    position: Option<i64>,
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<TaskPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TaskView>, AppError> {
    let Json(p) = body.map_err(|e| {
        let detail = e.body_text();
        AppError::bad(tr!(
            "invalid request: {detail}",
            "requête invalide : {detail}"
        ))
    })?;
    let current: Task = sqlx::query_as("SELECT * FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    let task_state = current.state();
    task_state
        .require_active()
        .map_err(|refusal| match refusal {
            TaskRefusal::Inactive => AppError::bad(tr(
                "only active tasks can be edited",
                "seules les tâches actives peuvent être modifiées",
            )),
            other => other.into(),
        })?;
    let tz = state.notifier.timezone();

    // Due date: either field may be sent; null on either clears.
    let due_change: Option<Option<(Stamp, bool)>> = match (&p.due_at, &p.due_date) {
        (None, None) => None,
        (Some(Some(at)), Some(Some(date))) => resolve_due(Some(at), Some(date), tz).map(Some)?,
        (Some(Some(at)), _) => Some(resolve_due(Some(at), None, tz)?),
        (_, Some(Some(date))) => Some(resolve_due(None, Some(date), tz)?),
        _ => Some(None),
    };
    let content_edit = p.title.is_some()
        || due_change.is_some()
        || p.category.is_some()
        || p.priority.is_some()
        || p.tags.is_some();

    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE tasks SET updated_at = now()");
    if let Some(t) = p.title {
        qb.push(", title = ").push_bind(clean_title(&t)?);
    }
    if let Some(d) = p.description {
        // Explicit clear stores '' (NULL would fall back to the item body).
        qb.push(", description = ")
            .push_bind(clean_description(d)?.unwrap_or_default());
    }
    if let Some(due) = &due_change {
        qb.push(", due_at = ")
            .push_bind(due.as_ref().map(|d| d.0.clone()));
        qb.push(", due_all_day = ")
            .push_bind(due.as_ref().is_some_and(|d| d.1));
        // A new date reopens a task kept "late" and drops its snooze.
        qb.push(", status = ").push_bind(transition(
            &task_state,
            TaskAction::Reschedule,
            Utc::now(),
        )?);
        qb.push(", done_at = NULL, remind_at = NULL");
    }
    if let Some(c) = p.category {
        qb.push(", category = ").push_bind(clean_category(c)?);
    }
    if let Some(pr) = p.priority {
        qb.push(", priority = ").push_bind(clean_priority(pr)?);
    }
    if let Some(tags) = p.tags {
        qb.push(", labels = ").push_bind(clean_tags(tags)?);
    }
    if p.recurrence.is_none()
        && let Some(Some((new_due, _))) = &due_change
        && let Some(mut rule) =
            effective_recurrence(current.recurrence.as_deref(), current.due_at.as_deref(), tz)
        && rule.freq == helvyx_core::recurrence::Freq::Monthly
        && rule.from == helvyx_core::recurrence::RecurFrom::Due
    {
        // The monthly anchor follows a new due date (31st → 15th).
        rule.month_day = DateTime::parse_from_rfc3339(new_due)
            .ok()
            .map(|d| d.with_timezone(&tz).day() as u8);
        qb.push(", recurrence = ")
            .push_bind(serde_json::to_string(&rule).unwrap_or_default());
    }
    if let Some(r) = p.recurrence {
        // Anchor on the new due date if one is sent, else the current one.
        let due_ref = match &due_change {
            Some(new) => new.as_ref().map(|d| d.0.clone()),
            None => current.due_at.clone(),
        };
        qb.push(", recurrence = ")
            .push_bind(clean_recurrence(r, due_ref.as_deref(), tz)?);
    }
    if let Some(e) = p.estimate_minutes {
        qb.push(", estimate_minutes = ")
            .push_bind(clean_estimate(e)?);
    }
    if let Some(e) = p.event_id {
        check_event(&state.pool, e).await?;
        qb.push(", event_id = ").push_bind(e);
    }
    if let Some(pos) = p.position {
        qb.push(", position = ").push_bind(pos);
    }
    if content_edit {
        // The user owns this task now: source updates stop overwriting it.
        qb.push(", managed_by_source = false");
    }
    qb.push(" WHERE id = ").push_bind(id);
    // Together: a dropped « Me rappeler » whose push still waits would be taken for one to give back.
    let mut tx = state.pool.begin().await?;
    qb.build().execute(&mut *tx).await?;
    if due_change.is_some() {
        cancel_pending_task_reminders(&mut *tx, id).await?;
    }
    tx.commit().await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        load(&state.pool, state.notifier.timezone(), id).await?,
    ))
}

/// Move a task to the trash (any origin; restorable for 30 days).
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, AppError> {
    let done = sqlx::query(
        "UPDATE tasks SET trashed_at = now(), remind_at = NULL
         WHERE id = $1 AND trashed_at IS NULL AND NOT purged",
    )
    .bind(id)
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        require_task(&state.pool, id).await?;
    }
    cancel_pending_task_reminders(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(json!({ "ok": true, "id": id, "trashed": true })))
}

// ---------- checklist ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckCreate {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckPatch {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    done: Option<bool>,
    #[serde(default)]
    position: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckOrder {
    ids: Vec<i64>,
}

async fn require_task(pool: &PgPool, id: i64) -> Result<(), AppError> {
    let found: Option<(i64,)> = sqlx::query_as("SELECT id FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    found.map(|_| ()).ok_or_else(AppError::not_found)
}

async fn touch(pool: &PgPool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tasks SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn check_add(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<CheckCreate>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<TaskView>), AppError> {
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    require_task(&state.pool, id).await?;
    let text = clean_check_text(&req.text)?;
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM task_checklist WHERE task_id = $1")
        .bind(id)
        .fetch_one(&state.pool)
        .await?;
    if count >= 100 {
        return Err(AppError::bad(tr(
            "100 checklist items max",
            "100 points de liste au maximum",
        )));
    }
    sqlx::query(
        "INSERT INTO task_checklist (task_id, text, position)
         VALUES ($1, $2, (SELECT coalesce(max(position), -1) + 1 FROM task_checklist WHERE task_id = $3))",
    )
    .bind(id)
    .bind(text)
    .bind(id)
    .execute(&state.pool)
    .await?;
    touch(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok((
        StatusCode::CREATED,
        Json(load(&state.pool, state.notifier.timezone(), id).await?),
    ))
}

pub async fn check_update(
    State(state): State<AppState>,
    Path((id, item)): Path<(i64, i64)>,
    body: Result<Json<CheckPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TaskView>, AppError> {
    let Json(p) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    let text = p.text.as_deref().map(clean_check_text).transpose()?;
    let done = sqlx::query(
        "UPDATE task_checklist SET text = coalesce($1, text), done = coalesce($2, done), position = coalesce($3, position)
         WHERE id = $4 AND task_id = $5",
    )
    .bind(text)
    .bind(p.done)
    .bind(p.position)
    .bind(item)
    .bind(id)
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    touch(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        load(&state.pool, state.notifier.timezone(), id).await?,
    ))
}

pub async fn check_delete(
    State(state): State<AppState>,
    Path((id, item)): Path<(i64, i64)>,
) -> Result<Json<TaskView>, AppError> {
    let done = sqlx::query("DELETE FROM task_checklist WHERE id = $1 AND task_id = $2")
        .bind(item)
        .bind(id)
        .execute(&state.pool)
        .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    touch(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        load(&state.pool, state.notifier.timezone(), id).await?,
    ))
}

pub async fn check_order(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Result<Json<CheckOrder>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<TaskView>, AppError> {
    let Json(req) = body.map_err(|_| AppError::bad(tr("invalid request", "requête invalide")))?;
    require_task(&state.pool, id).await?;
    let existing: Vec<(i64,)> = sqlx::query_as("SELECT id FROM task_checklist WHERE task_id = $1")
        .bind(id)
        .fetch_all(&state.pool)
        .await?;
    let mut have: Vec<i64> = existing.into_iter().map(|r| r.0).collect();
    let mut want = req.ids.clone();
    have.sort_unstable();
    want.sort_unstable();
    if have != want {
        return Err(AppError::bad(tr(
            "the order must contain each checklist item exactly once",
            "l'ordre doit contenir chaque point de la liste une seule fois",
        )));
    }
    let mut tx = state.pool.begin().await?;
    for (pos, item) in req.ids.iter().enumerate() {
        sqlx::query("UPDATE task_checklist SET position = $1 WHERE id = $2 AND task_id = $3")
            .bind(pos as i64)
            .bind(item)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    touch(&state.pool, id).await?;
    let _ = state.tx.send("refresh".into());
    Ok(Json(
        load(&state.pool, state.notifier.timezone(), id).await?,
    ))
}

// ---------- actions ----------

/// `POST /api/tasks/{id}/action`. The rules are in [`decide`].
pub async fn action(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<TaskActionRequest>,
) -> Result<Json<Value>, AppError> {
    let current: Task = sqlx::query_as("SELECT * FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(AppError::not_found)?;
    let tz = state.notifier.timezone();
    let change = decide(&current.state(), &req, Utc::now(), tz)?;
    let next_task_id = save(&state.pool, tz, &current, change).await?;

    let task = load(&state.pool, tz, id).await?;
    let _ = state.tx.send("refresh".into());
    let mut value = serde_json::to_value(task).map_err(AppError::internal)?;
    value["next_task_id"] = json!(next_task_id);
    Ok(Json(value))
}

/// Writes what [`decide`] has decided. Returns the next task of a repeat, if one is created.
async fn save(
    pool: &PgPool,
    tz: Tz,
    current: &Task,
    change: TaskChange,
) -> Result<Option<i64>, AppError> {
    let id = current.id;
    match change {
        TaskChange::Nothing => {}
        TaskChange::Complete => return complete(pool, tz, current).await,
        TaskChange::KeepOverdue(status) => {
            let mut tx = pool.begin().await?;
            sqlx::query("UPDATE tasks SET status = $1, remind_at = NULL WHERE id = $2")
                .bind(status)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            cancel_pending_task_reminders(&mut *tx, id).await?;
            tx.commit().await?;
        }
        TaskChange::Reschedule(status, due_at) => {
            let mut tx = pool.begin().await?;
            sqlx::query(
                "UPDATE tasks SET due_at = $1, due_all_day = false, status = $2, done_at = NULL,
                 remind_at = NULL, managed_by_source = false WHERE id = $3",
            )
            .bind(due_at)
            .bind(status)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            cancel_pending_task_reminders(&mut *tx, id).await?;
            tx.commit().await?;
        }
        TaskChange::Dismiss(status) => {
            sqlx::query("UPDATE tasks SET status = $1, remind_at = NULL, dismissed_at = now() WHERE id = $2")
                .bind(status)
                .bind(id)
                .execute(pool)
                .await?;
            cancel_pending_task_reminders(pool, id).await?;
        }
        TaskChange::Snooze(status, remind) => snooze_until(pool, id, status, remind).await?,
        TaskChange::CancelReminder => {
            let mut tx = pool.begin().await?;
            sqlx::query("UPDATE tasks SET remind_at = NULL WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            silence_task_reminders(&mut *tx, id).await?;
            tx.commit().await?;
        }
        TaskChange::Reopen(status) => {
            // A repeating task's next occurrence (if any) is kept.
            // A source task whose item still exists follows its source
            // again (title/date updates), like before it was closed.
            sqlx::query(
                "UPDATE tasks SET status = $1, done_at = NULL, remind_at = NULL,
                 managed_by_source = CASE
                     WHEN origin = 'source' AND item_id IS NOT NULL
                          AND EXISTS (SELECT 1 FROM items WHERE items.id = tasks.item_id)
                     THEN true ELSE managed_by_source END,
                 updated_at = now() WHERE id = $2 AND NOT purged",
            )
            .bind(status)
            .bind(id)
            .execute(pool)
            .await?;
        }
    }
    Ok(None)
}

/// Remind later: keep the due date, hide the task from the active lists until
/// `remind`. `status` comes from [`TaskAction::Snooze`].
pub(crate) async fn snooze_until(
    pool: &PgPool,
    task_id: i64,
    status: TaskStatus,
    remind: DateTime<Utc>,
) -> Result<(), AppError> {
    // Together: a push of before must not go out once the new reminder is saved.
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE tasks SET status = $1, remind_at = $2 WHERE id = $3")
        .bind(status)
        .bind(remind)
        .bind(task_id)
        .execute(&mut *tx)
        .await?;
    silence_task_reminders(&mut *tx, task_id).await?;
    tx.commit().await?;
    Ok(())
}

/// After a snooze or a cancel: see [`helvyx_ingest::reminders::silence_unsent`].
async fn silence_task_reminders(
    db: impl sqlx::PgExecutor<'_>,
    task_id: i64,
) -> Result<(), sqlx::Error> {
    helvyx_ingest::reminders::silence_unsent(db, &format!("task:{task_id}:")).await
}

/// After a change of the task: see [`helvyx_ingest::reminders::drop_unsent`].
async fn cancel_pending_task_reminders(
    db: impl sqlx::PgExecutor<'_>,
    task_id: i64,
) -> Result<(), sqlx::Error> {
    helvyx_ingest::reminders::drop_unsent(db, &format!("task:{task_id}:")).await
}

// ---------- completion + recurrence ----------

/// Mark a task done. If it repeats, create the next occurrence (same fields,
/// checklist reset, next future due date) and return its id. Already done: no effect.
pub async fn complete(pool: &PgPool, tz: Tz, task: &Task) -> Result<Option<i64>, AppError> {
    let id = task.id;
    let status = transition(&task.state(), TaskAction::Complete, Utc::now())?;
    if status == task.status {
        return Ok(None);
    }
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(
        // Still active: two requests at once must not create two next occurrences.
        "UPDATE tasks SET status = $1, done_at = now(),
         remind_at = NULL, updated_at = now()
         WHERE id = $2 AND status IN ('open', 'late')",
    )
    .bind(status)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let mut next_id = None;
    let rule = effective_recurrence(task.recurrence.as_deref(), task.due_at.as_deref(), tz);
    if let (1, Some(rule)) = (changed, rule) {
        let now = Utc::now();
        let due = task
            .due_at
            .as_deref()
            .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.with_timezone(&Utc));
        if let Some(next_due) = rule.next_occurrence(due, now, tz) {
            let (new_id,): (i64,) = sqlx::query_as(
                "INSERT INTO tasks
                 (title, description, due_at, due_all_day, priority, category, labels, recurrence,
                  estimate_minutes, event_id, status, managed_by_source, origin, position, updated_at)
                 SELECT title, description, $1, due_all_day, priority, category, labels, $2,
                        estimate_minutes, NULL, 'open', false, 'manual', position,
                        now()
                 FROM tasks WHERE id = $3
                 RETURNING id",
            )
            .bind(next_due)
            .bind(serde_json::to_string(&rule).unwrap_or_default())
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO task_checklist (task_id, text, done, position)
                 SELECT $1, text, false, position FROM task_checklist WHERE task_id = $2 ORDER BY position",
            )
            .bind(new_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            next_id = Some(new_id);
        }
    }
    tx.commit().await?;
    cancel_pending_task_reminders(pool, id).await?;
    Ok(next_id)
}

// ---------- postpone ----------

/// Move an active task to `due` (timed), reopen it if kept late, stop
/// source updates (managed_by_source = false: on purpose, otherwise the next
/// sync would put the source's date back and undo the snooze), drop pending
/// reminders and burn the lead reminder that
/// would otherwise fire right away for the new date. The overdue push then
/// comes when the new time passes (dedupe key includes the due time).
pub async fn reschedule_to(
    pool: &PgPool,
    tz: Tz,
    task: &Task,
    due: DateTime<Utc>,
) -> Result<(), AppError> {
    let id = task.id;
    let status = transition(&task.state(), TaskAction::Reschedule, Utc::now())?;
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE tasks SET due_at = $1, due_all_day = false, status = $2, done_at = NULL,
         remind_at = NULL, managed_by_source = false, updated_at = now()
         WHERE id = $3 AND status IN ('open', 'late')",
    )
    .bind(due)
    .bind(status)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(TaskRefusal::Inactive.into());
    }
    cancel_pending_task_reminders(&mut *tx, id).await?;
    tx.commit().await?;
    let days = (due.with_timezone(&tz).date_naive() - Utc::now().with_timezone(&tz).date_naive())
        .num_days();
    sqlx::query(
        "INSERT INTO notifications (task_id, kind, title, status, dedupe_key)
         SELECT id, 'reminder', $3 || title, 'skipped', $1 FROM tasks WHERE id = $2
                 ON CONFLICT DO NOTHING",
    )
    .bind(format!("task:{id}:{}:{days}", due.date_naive()))
    .bind(id)
    .bind(tr("Rescheduled: ", "Reporté : "))
    .execute(pool)
    .await?;
    Ok(())
}
