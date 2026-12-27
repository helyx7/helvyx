//! Statistiques: read-only aggregates for the Statistiques view.
//!
//! Every number is computed from existing tables at request time. Nothing is
//! stored or cached. Weeks start on Monday, and days follow the calendar
//! timezone from the configuration.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Result, anyhow};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgPool;

use crate::recurrence::{RRule, is_excluded, parse_exdates, series_tz, to_utc};
use crate::stamp::Stamp;
use crate::task::TaskStatus;

/// Weeks of completed tasks shown, the current week included.
pub const DONE_WEEKS: i64 = 8;
/// Course weeks shown before the current week.
pub const COURSE_WEEKS_BACK: i64 = 4;
/// Course weeks shown after the current week.
pub const COURSE_WEEKS_FORWARD: i64 = 4;
/// Days of import history, the current day included.
pub const IMPORT_DAYS: i64 = 14;
/// Window of the average delay of done tasks.
pub const DELAY_DAYS: i64 = 90;
/// Window of the recent sync errors.
pub const ERROR_DAYS: i64 = 14;
/// Categories listed in the task breakdown.
pub const CATEGORY_LIMIT: usize = 10;
/// Sync errors listed.
pub const ERROR_LIMIT: i64 = 10;
/// Window of the "added in the last 30 days" counters.
pub const LIBRARY_DAYS: i64 = 30;
/// Days of the per-day task chart (`Stats::days`).
pub const DAYS_WINDOW: i64 = 14;
/// Days of the regularity heatmap (`Stats::heatmap`), 12 weeks.
pub const HEATMAP_DAYS: i64 = 84;
/// Look-back for the streak.
pub const STREAK_WINDOW: i64 = 366;

/// title, start, end, rrule, its zone, category, exdates.
type CourseRow = (
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// done, due, due all day (0 or 1).
type DoneRow = (DateTime<Utc>, Option<DateTime<Utc>>, i64);

const NO_CATEGORY: &str = "Sans catégorie";
const NO_MODULE: &str = "Sans module";
const NO_SOURCE: &str = "Sans source";
const MAX_OCCURRENCES: usize = 400;
const ERROR_MAX_CHARS: usize = 300;

#[derive(Debug, Serialize)]
pub struct Stats {
    pub generated_at: String,
    pub timezone: String,
    pub tasks: TaskStats,
    pub courses: CourseStats,
    pub imports: ImportStats,
    pub library: LibraryStats,
    /// Per day, oldest first, `DAYS_WINDOW` entries.
    pub days: Vec<DayStat>,
    /// Daily done counts, oldest first, `HEATMAP_DAYS` entries.
    pub heatmap: Vec<DayCount>,
    /// Totals over `DAYS_WINDOW`.
    pub window: DoneWindow,
    pub streak: Streak,
}

#[derive(Debug, Serialize)]
pub struct DayStat {
    pub day: String,
    /// Done on this day (calendar timezone).
    pub done: i64,
    /// Due on this day, any non-trashed status.
    pub planned: i64,
    /// Due on this day, due time passed, and still open/late or done after the due time.
    pub late: i64,
}

#[derive(Debug, Serialize)]
pub struct DoneWindow {
    /// Done in the last `DAYS_WINDOW` days.
    pub done: i64,
    /// Of those, the ones with a due date.
    pub with_due: i64,
    /// Of those with a due date: done on or before the due date.
    pub on_time: i64,
}

#[derive(Debug, Serialize)]
pub struct Streak {
    /// Consecutive days with at least one done, ending today or yesterday.
    pub days: i64,
    /// First day of the streak (`YYYY-MM-DD`), `None` when `days` is 0.
    pub since: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TaskStats {
    /// Oldest week first, `DONE_WEEKS` entries (zero weeks included).
    pub done_per_week: Vec<WeekCount>,
    /// Open and late tasks, overdue ones included.
    pub open: i64,
    /// Open tasks whose due date has passed and that are not snoozed.
    pub overdue: i64,
    /// Mean of `done_at - due_at` in days over the last `DELAY_DAYS`.
    /// Positive: finished after the due date. Negative: finished early.
    pub avg_done_delay_days: Option<f64>,
    /// Done tasks with a due date, used for the average.
    pub done_delay_sample: i64,
    pub by_category: Vec<CategoryCount>,
}

#[derive(Debug, Serialize)]
pub struct WeekCount {
    /// Monday of the week, `YYYY-MM-DD` in the calendar timezone.
    pub week_start: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct CategoryCount {
    pub category: String,
    pub open: i64,
    pub done: i64,
}

#[derive(Debug, Serialize)]
pub struct CourseStats {
    /// Oldest week first: `COURSE_WEEKS_BACK` + 1 + `COURSE_WEEKS_FORWARD` entries.
    pub weeks: Vec<WeekHours>,
    /// Busiest module first. `weeks` is aligned with `CourseStats::weeks`.
    pub modules: Vec<ModuleHours>,
    /// Series whose RRULE could not be read: counted once, not expanded.
    pub unparsed_series: i64,
}

#[derive(Debug, Serialize)]
pub struct WeekHours {
    pub week_start: String,
    pub hours: f64,
}

#[derive(Debug, Serialize)]
pub struct ModuleHours {
    pub module: String,
    pub hours: f64,
    pub weeks: Vec<f64>,
}

#[derive(Debug, Serialize)]
pub struct ImportStats {
    /// Oldest day first, `IMPORT_DAYS` entries (zero days included).
    pub days: Vec<DayCount>,
    /// Items created in the window, busiest source first.
    pub by_source: Vec<SourceCount>,
    /// Failed syncs in the last `ERROR_DAYS`, newest first.
    pub errors: Vec<SyncError>,
}

#[derive(Debug, Serialize)]
pub struct DayCount {
    pub day: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct SourceCount {
    pub source: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct SyncError {
    pub source: String,
    pub started_at: Stamp,
    /// Raw error text (masked when stored); the viewer shows `friendly` first.
    pub error: String,
    pub friendly: crate::syncerr::Friendly,
}

#[derive(Debug, Serialize)]
pub struct LibraryStats {
    pub documents: i64,
    pub documents_added: i64,
    pub notes: i64,
    pub notes_added: i64,
    pub added_days: i64,
}

/// Compute every aggregate. `module_of` maps an event title to its school
/// module label, when the server knows one; events without one fall back to
/// their category.
pub async fn compute(
    pool: &PgPool,
    tz: Tz,
    now: DateTime<Utc>,
    module_of: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Stats> {
    let today = now.with_timezone(&tz).date_naive();
    let this_monday = monday_of(today);
    // One read of the done tasks: the week, delay, heatmap and streak windows are all inside it.
    let since = midnight_utc(tz, today - Duration::days(STREAK_WINDOW - 1))?;
    let done: Vec<DoneRow> = sqlx::query_as(
        "SELECT done_at, due_at, due_all_day FROM tasks
         WHERE status = 'done' AND done_at >= $1 AND trashed_at IS NULL AND purged = 0",
    )
    .bind(since)
    .fetch_all(pool)
    .await?;
    let (days, heatmap, window, streak) = daily(pool, tz, now, today, &done).await?;
    Ok(Stats {
        generated_at: now.to_rfc3339(),
        timezone: tz.name().to_string(),
        tasks: tasks(pool, tz, now, this_monday, &done).await?,
        courses: courses(pool, tz, this_monday, module_of).await?,
        imports: imports(pool, tz, now, today).await?,
        library: library(pool, tz, today).await?,
        days,
        heatmap,
        window,
        streak,
    })
}

async fn tasks(
    pool: &PgPool,
    tz: Tz,
    now: DateTime<Utc>,
    this_monday: NaiveDate,
    done: &[DoneRow],
) -> Result<TaskStats> {
    let first_week = this_monday - Duration::weeks(DONE_WEEKS - 1);
    let mut per_week = vec![0i64; DONE_WEEKS as usize];
    for (at, _, _) in done {
        let index = (monday_of(local_date(*at, tz)) - first_week).num_days() / 7;
        if let Ok(index) = usize::try_from(index)
            && let Some(slot) = per_week.get_mut(index)
        {
            *slot += 1;
        }
    }
    let done_per_week = per_week
        .into_iter()
        .enumerate()
        .map(|(i, count)| WeekCount {
            week_start: (first_week + Duration::weeks(i as i64)).to_string(),
            count,
        })
        .collect();

    let delay_since = now - Duration::days(DELAY_DAYS);
    let delays: Vec<f64> = done
        .iter()
        .filter(|(at, _, _)| *at >= delay_since)
        .filter_map(|(at, due, all_day)| Some(delay_days(tz, (*due)?, *at, *all_day != 0)))
        .collect();
    let sample = delays.len() as i64;
    let avg = (!delays.is_empty()).then(|| delays.iter().sum::<f64>() / delays.len() as f64);

    let rows: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT coalesce(NULLIF(trim(category), ''), $1) AS category,
                count(*) FILTER (WHERE status IN ('open', 'late')) AS open,
                count(*) FILTER (WHERE status = 'done') AS done,
                count(*) FILTER (WHERE status IN ('open', 'late') AND due_at < $2
                  AND (remind_at IS NULL OR remind_at <= $2)) AS overdue
         FROM tasks
         WHERE status IN ('open', 'late', 'done') AND trashed_at IS NULL AND purged = 0
         GROUP BY 1",
    )
    .bind(NO_CATEGORY)
    .bind(now)
    .fetch_all(pool)
    .await?;
    let open: i64 = rows.iter().map(|(_, open, _, _)| open).sum();
    let overdue: i64 = rows.iter().map(|(_, _, _, overdue)| overdue).sum();
    let mut by_category: Vec<CategoryCount> = rows
        .into_iter()
        .map(|(category, open, done, _)| CategoryCount {
            category,
            open,
            done,
        })
        .collect();
    by_category.sort_by(|a, b| {
        (b.open + b.done)
            .cmp(&(a.open + a.done))
            .then(a.category.cmp(&b.category))
    });
    by_category.truncate(CATEGORY_LIMIT);

    Ok(TaskStats {
        done_per_week,
        open,
        overdue,
        avg_done_delay_days: avg.map(round1),
        done_delay_sample: sample,
        by_category,
    })
}

async fn courses(
    pool: &PgPool,
    tz: Tz,
    this_monday: NaiveDate,
    module_of: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<CourseStats> {
    let weeks_total = COURSE_WEEKS_BACK + 1 + COURSE_WEEKS_FORWARD;
    let first_week = this_monday - Duration::weeks(COURSE_WEEKS_BACK);
    let from = midnight_utc(tz, first_week)?;
    let to = midnight_utc(tz, first_week + Duration::weeks(weeks_total))?;
    let total = weeks_total as usize;

    // Recurring series can start long before the window: they are expanded below.
    let rows: Vec<CourseRow> = sqlx::query_as(
        "SELECT title, start_at, end_at, rrule, rrule_tz, category, exdates FROM events
             WHERE hidden = 0 AND archived = 0 AND trashed_at IS NULL AND purged = 0 AND all_day = 0
               AND start_at < $1
               AND (rrule IS NOT NULL OR start_at >= $2)",
    )
    .bind(to)
    .bind(from)
    .fetch_all(pool)
    .await?;

    let mut weeks = vec![0f64; total];
    let mut modules: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut unparsed_series = 0i64;
    for (title, start, end, rrule, rrule_tz, category, exdates) in rows {
        let own_tz = series_tz(rrule_tz.as_deref(), tz);
        let duration = end
            .map(|end| end - start)
            .filter(|d| *d > Duration::zero())
            .unwrap_or_else(Duration::zero);
        let module = module_of(&title)
            .or_else(|| category.filter(|c| !c.trim().is_empty()))
            .unwrap_or_else(|| NO_MODULE.to_string());
        let starts = match rrule.as_deref().map(|r| RRule::parse(r, own_tz)) {
            Some(Ok(rule)) => rule.occurrences(start, duration, own_tz, from, to, MAX_OCCURRENCES),
            // An unsupported rule: the first instance only, and the page says so.
            Some(Err(_)) => {
                unparsed_series += 1;
                vec![start]
            }
            None => vec![start],
        };
        let excluded = parse_exdates(exdates.as_deref());
        let hours = duration.num_seconds() as f64 / 3600.0;
        for occurrence in starts {
            if occurrence < from
                || occurrence >= to
                || is_excluded(occurrence, false, &excluded, own_tz)
            {
                continue;
            }
            let index = (monday_of(local_date(occurrence, tz)) - first_week).num_days() / 7;
            let Ok(index) = usize::try_from(index) else {
                continue;
            };
            if index >= total {
                continue;
            }
            weeks[index] += hours;
            modules
                .entry(module.clone())
                .or_insert_with(|| vec![0.0; total])[index] += hours;
        }
    }

    let week_hours = weeks
        .iter()
        .enumerate()
        .map(|(i, hours)| WeekHours {
            week_start: (first_week + Duration::weeks(i as i64)).to_string(),
            hours: round2(*hours),
        })
        .collect();

    let mut module_list: Vec<ModuleHours> = modules
        .into_iter()
        .map(|(module, weeks)| ModuleHours {
            module,
            hours: round2(weeks.iter().sum()),
            weeks: weeks.into_iter().map(round2).collect(),
        })
        .filter(|m| m.hours > 0.0)
        .collect();
    module_list.sort_by(|a, b| b.hours.total_cmp(&a.hours).then(a.module.cmp(&b.module)));

    Ok(CourseStats {
        weeks: week_hours,
        modules: module_list,
        unparsed_series,
    })
}

async fn imports(
    pool: &PgPool,
    tz: Tz,
    now: DateTime<Utc>,
    today: NaiveDate,
) -> Result<ImportStats> {
    let first_day = today - Duration::days(IMPORT_DAYS - 1);
    let since = midnight_utc(tz, first_day)?;

    let created: Vec<(DateTime<Utc>, Option<i64>)> = sqlx::query_as(
        "SELECT created_at, source_id FROM items \
         WHERE created_at >= $1 AND status NOT IN ('trashed', 'purged')",
    )
    .bind(since)
    .fetch_all(pool)
    .await?;
    let names: HashMap<i64, String> =
        sqlx::query_as::<_, (i64, String)>("SELECT id, name FROM sources")
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();

    let mut per_day = vec![0i64; IMPORT_DAYS as usize];
    let mut per_source: HashMap<String, i64> = HashMap::new();
    for (at, source_id) in created {
        let index = (local_date(at, tz) - first_day).num_days();
        let Ok(index) = usize::try_from(index) else {
            continue;
        };
        let Some(slot) = per_day.get_mut(index) else {
            continue;
        };
        *slot += 1;
        let source = source_id
            .and_then(|id| names.get(&id).cloned())
            .unwrap_or_else(|| NO_SOURCE.to_string());
        *per_source.entry(source).or_insert(0) += 1;
    }
    let days = per_day
        .into_iter()
        .enumerate()
        .map(|(i, count)| DayCount {
            day: (first_day + Duration::days(i as i64)).to_string(),
            count,
        })
        .collect();
    let mut by_source: Vec<SourceCount> = per_source
        .into_iter()
        .map(|(source, count)| SourceCount { source, count })
        .collect();
    by_source.sort_by(|a, b| b.count.cmp(&a.count).then(a.source.cmp(&b.source)));

    let error_since = now - Duration::days(ERROR_DAYS);
    let errors: Vec<(String, String, Stamp, Option<String>)> = sqlx::query_as(
        "SELECT s.name, s.kind, r.started_at, r.error FROM sync_runs r
         JOIN sources s ON s.id = r.source_id
         WHERE r.status = 'error' AND r.started_at >= $1
         ORDER BY r.started_at DESC LIMIT $2",
    )
    .bind(error_since)
    .bind(ERROR_LIMIT)
    .fetch_all(pool)
    .await?;
    let errors = errors
        .into_iter()
        .map(|(source, kind, started_at, error)| {
            // Explain the whole text first: cutting it could drop the words that
            // identify the case.
            let error = error.unwrap_or_default();
            let mut friendly = crate::syncerr::explain(&kind, &error);
            // Bound only what is returned; `detail` is already masked.
            friendly.detail = friendly.detail.chars().take(ERROR_MAX_CHARS).collect();
            SyncError {
                source,
                started_at,
                error: friendly.detail.clone(),
                friendly,
            }
        })
        .collect();

    Ok(ImportStats {
        days,
        by_source,
        errors,
    })
}

async fn library(pool: &PgPool, tz: Tz, today: NaiveDate) -> Result<LibraryStats> {
    let since = midnight_utc(tz, today - Duration::days(LIBRARY_DAYS - 1))?;
    let (documents, documents_added, notes, notes_added): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM documents),
           (SELECT count(*) FROM documents WHERE created_at >= $1),
           (SELECT count(*) FROM notes),
           (SELECT count(*) FROM notes WHERE created_at >= $2)",
    )
    .bind(since)
    .bind(since)
    .fetch_one(pool)
    .await?;
    Ok(LibraryStats {
        documents,
        documents_added,
        notes,
        notes_added,
        added_days: LIBRARY_DAYS,
    })
}

/// Monday of the week containing `day`.
/// Per-day done, planned and late counts, the heatmap, the window totals and the streak.
async fn daily(
    pool: &PgPool,
    tz: Tz,
    now: DateTime<Utc>,
    today: NaiveDate,
    done: &[DoneRow],
) -> Result<(Vec<DayStat>, Vec<DayCount>, DoneWindow, Streak)> {
    let window_first = today - Duration::days(DAYS_WINDOW - 1);
    let due: Vec<(DateTime<Utc>, TaskStatus, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT due_at, status, done_at FROM tasks
         WHERE due_at IS NOT NULL AND due_at >= $1
           AND trashed_at IS NULL AND purged = 0",
    )
    .bind(midnight_utc(tz, window_first)?)
    .fetch_all(pool)
    .await?;

    let mut done_per_day: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let (mut window_done, mut with_due, mut on_time) = (0i64, 0i64, 0i64);
    for (at, due_at, all_day) in done {
        let day = local_date(*at, tz);
        *done_per_day.entry(day).or_default() += 1;
        if day >= window_first {
            window_done += 1;
            if let Some(due_at) = due_at {
                with_due += 1;
                if delay_days(tz, *due_at, *at, *all_day != 0) <= 0.0 {
                    on_time += 1;
                }
            }
        }
    }

    let mut planned: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut late: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    for (due_at, status, done_at) in due {
        let day = local_date(due_at, tz);
        *planned.entry(day).or_default() += 1;
        let done_after_due = done_at.is_some_and(|d| d > due_at);
        let open = match status {
            TaskStatus::Open | TaskStatus::Late => true,
            TaskStatus::Done | TaskStatus::Dismissed => false,
        };
        if due_at < now && (open || done_after_due) {
            *late.entry(day).or_default() += 1;
        }
    }

    let days = (0..DAYS_WINDOW)
        .map(|i| {
            let d = window_first + Duration::days(i);
            DayStat {
                day: d.to_string(),
                done: done_per_day.get(&d).copied().unwrap_or(0),
                planned: planned.get(&d).copied().unwrap_or(0),
                late: late.get(&d).copied().unwrap_or(0),
            }
        })
        .collect();

    let heat_first = today - Duration::days(HEATMAP_DAYS - 1);
    let heatmap = (0..HEATMAP_DAYS)
        .map(|i| {
            let d = heat_first + Duration::days(i);
            DayCount {
                day: d.to_string(),
                count: done_per_day.get(&d).copied().unwrap_or(0),
            }
        })
        .collect();

    // Count back from today, or from yesterday when today has nothing done yet.
    let mut cursor = [today, today - Duration::days(1)]
        .into_iter()
        .find(|d| done_per_day.contains_key(d));
    let (mut len, mut since_day) = (0i64, None);
    while let Some(d) = cursor.filter(|d| done_per_day.contains_key(d)) {
        len += 1;
        since_day = Some(d);
        cursor = Some(d - Duration::days(1));
    }

    Ok((
        days,
        heatmap,
        DoneWindow {
            done: window_done,
            with_due,
            on_time,
        },
        Streak {
            days: len,
            since: since_day.map(|d| d.to_string()),
        },
    ))
}

fn monday_of(day: NaiveDate) -> NaiveDate {
    day - Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

fn local_date(at: DateTime<Utc>, tz: Tz) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

fn midnight_utc(tz: Tz, day: NaiveDate) -> Result<DateTime<Utc>> {
    to_utc(tz, day.and_time(NaiveTime::MIN)).ok_or_else(|| anyhow!("minuit introuvable pour {day}"))
}

/// Days from due to done. An all-day due date (stored at 23:59 local) counts
/// whole calendar days in the local timezone; a timed one counts the exact gap.
fn delay_days(tz: Tz, due: DateTime<Utc>, done: DateTime<Utc>, all_day: bool) -> f64 {
    if all_day {
        (local_date(done, tz) - local_date(due, tz)).num_days() as f64
    } else {
        (done - due).num_seconds() as f64 / 86_400.0
    }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn zurich() -> Tz {
        "Europe/Zurich".parse().unwrap()
    }

    /// Local wall-clock time in Zurich, as UTC.
    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        zurich()
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    /// Wednesday 9 Dec 2026, 12:00 in Zurich: every test uses this clock.
    fn now() -> DateTime<Utc> {
        at(2026, 12, 9, 12, 0)
    }

    async fn pool() -> PgPool {
        crate::testdb::pool().await
    }

    async fn stats_of(pool: &PgPool) -> Stats {
        compute(pool, zurich(), now(), &|_| None).await.unwrap()
    }

    async fn done_task(pool: &PgPool, due: DateTime<Utc>, done: DateTime<Utc>, all_day: bool) {
        sqlx::query(
            "INSERT INTO tasks (title, status, due_at, due_all_day, done_at, origin)
             VALUES ('t', 'done', $1, $2, $3, 'manual')",
        )
        .bind(due)
        .bind(all_day as i64)
        .bind(done)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn all_day_task_delay_counts_whole_days_even_when_done_early() {
        let pool = pool().await;
        // Due Thursday (stored at 23:59 local). Done Tuesday morning: two days early.
        done_task(&pool, at(2026, 12, 10, 23, 59), at(2026, 12, 8, 8, 0), true).await;
        // Due and done the same Tuesday: on time.
        done_task(&pool, at(2026, 12, 8, 23, 59), at(2026, 12, 8, 8, 0), true).await;
        let avg = stats_of(&pool).await.tasks.avg_done_delay_days;
        assert_eq!(avg, Some(-1.0), "whole days: (-2 + 0) / 2");
    }

    #[tokio::test]
    async fn timed_task_delay_is_the_exact_difference() {
        let pool = pool().await;
        // Due Thursday 09:00, done Tuesday 09:00: exactly two days early.
        done_task(&pool, at(2026, 12, 10, 9, 0), at(2026, 12, 8, 9, 0), false).await;
        let avg = stats_of(&pool).await.tasks.avg_done_delay_days;
        assert_eq!(avg, Some(-2.0));
    }

    #[tokio::test]
    async fn week_starts_on_monday_in_zurich_not_utc() {
        let pool = pool().await;
        // Sunday 23:30 Zurich: still the week of Mon 30 Nov.
        done_task(
            &pool,
            at(2026, 12, 6, 22, 0),
            at(2026, 12, 6, 23, 30),
            false,
        )
        .await;
        // Monday 00:30 Zurich is Sunday 23:30 UTC: already the week of Mon 7 Dec.
        done_task(&pool, at(2026, 12, 7, 22, 0), at(2026, 12, 7, 0, 30), false).await;
        let weeks = stats_of(&pool).await.tasks.done_per_week;
        let count = |week: &str| {
            weeks
                .iter()
                .find(|w| w.week_start == week)
                .map(|w| w.count)
                .unwrap()
        };
        assert_eq!(count("2026-11-30"), 1);
        assert_eq!(count("2026-12-07"), 1);
    }

    #[tokio::test]
    async fn recurring_course_honours_count_and_exdate() {
        let pool = pool().await;
        // Mondays 7, 14, 21 Dec (COUNT=3) and 28 Dec would follow: 14 Dec is deleted.
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, end_at, rrule, exdates)
             VALUES ('reseaux', 'Réseaux', $1, $2, 'FREQ=WEEKLY;COUNT=3', $3)",
        )
        .bind(at(2026, 12, 7, 10, 0))
        .bind(at(2026, 12, 7, 11, 0))
        .bind(r#"["2026-12-14T09:00:00Z"]"#)
        .execute(&pool)
        .await
        .unwrap();
        let courses = stats_of(&pool).await.courses;
        let total: f64 = courses.weeks.iter().map(|w| w.hours).sum();
        assert_eq!(
            total, 2.0,
            "7 and 21 Dec only: COUNT stops at 3, EXDATE drops 14"
        );
    }

    #[tokio::test]
    async fn unparsed_rrule_is_flagged_and_its_first_instance_kept() {
        let pool = pool().await;
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, end_at, rrule)
             VALUES ('bogus', 'Atelier', $1, $2, 'FREQ=BOGUS')",
        )
        .bind(at(2026, 12, 8, 10, 0))
        .bind(at(2026, 12, 8, 11, 0))
        .execute(&pool)
        .await
        .unwrap();
        let courses = stats_of(&pool).await.courses;
        assert_eq!(courses.unparsed_series, 1);
        let total: f64 = courses.weeks.iter().map(|w| w.hours).sum();
        assert_eq!(total, 1.0);
    }

    async fn insert_task(
        pool: &PgPool,
        status: &str,
        due: DateTime<Utc>,
        done: Option<DateTime<Utc>>,
    ) {
        sqlx::query(
            "INSERT INTO tasks (title, status, due_at, due_all_day, done_at, origin)
             VALUES ('t', $1, $2, 0, $3, 'manual')",
        )
        .bind(status)
        .bind(due)
        .bind(done)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn empty_database_gives_zeros_and_no_streak() {
        let pool = pool().await;
        let s = stats_of(&pool).await;
        assert_eq!(s.days.len(), 14);
        assert!(s.days.iter().all(|d| d.done + d.planned + d.late == 0));
        assert_eq!(s.heatmap.len(), 84);
        assert_eq!(s.window.done, 0);
        assert_eq!((s.streak.days, s.streak.since), (0, None));
    }

    #[tokio::test]
    async fn streak_counts_back_from_yesterday_and_breaks_on_a_gap() {
        let pool = pool().await;
        // Fri 4 (then a gap on Sat 5), then Sun 6, Mon 7, Tue 8. Today (Wed 9) has nothing yet.
        for d in [4, 6, 7, 8] {
            done_task(&pool, at(2026, 12, d, 9, 0), at(2026, 12, d, 12, 0), false).await;
        }
        let streak = stats_of(&pool).await.streak;
        assert_eq!(streak.days, 3);
        assert_eq!(streak.since.as_deref(), Some("2026-12-06"));
    }

    #[tokio::test]
    async fn streak_is_zero_when_neither_today_nor_yesterday_has_done() {
        let pool = pool().await;
        done_task(&pool, at(2026, 12, 7, 9, 0), at(2026, 12, 7, 12, 0), false).await;
        let streak = stats_of(&pool).await.streak;
        assert_eq!((streak.days, streak.since), (0, None));
    }

    #[tokio::test]
    async fn streak_includes_today_when_done_today() {
        let pool = pool().await;
        done_task(&pool, at(2026, 12, 8, 9, 0), at(2026, 12, 8, 10, 0), false).await;
        done_task(&pool, at(2026, 12, 9, 9, 0), at(2026, 12, 9, 10, 0), false).await;
        assert_eq!(stats_of(&pool).await.streak.days, 2);
    }

    #[tokio::test]
    async fn late_keeps_a_past_day_red_when_finished_late() {
        let pool = pool().await;
        // Due Tue 8 09:00, done Wed 9 10:00: late on the 8th, and it is not on time.
        done_task(&pool, at(2026, 12, 8, 9, 0), at(2026, 12, 9, 10, 0), false).await;
        // Due Tue 8 09:00, done Tue 8 08:00: on time, not late.
        done_task(&pool, at(2026, 12, 8, 9, 0), at(2026, 12, 8, 8, 0), false).await;
        let s = stats_of(&pool).await;
        let tue = s.days.iter().find(|d| d.day == "2026-12-08").unwrap();
        assert_eq!((tue.planned, tue.late), (2, 1));
        assert_eq!((s.window.with_due, s.window.on_time), (2, 1));
    }

    #[tokio::test]
    async fn open_past_due_is_late_and_later_today_is_not() {
        let pool = pool().await;
        insert_task(&pool, "open", at(2026, 12, 8, 9, 0), None).await;
        // Today at 18:00: due later, so planned but not late yet.
        insert_task(&pool, "open", at(2026, 12, 9, 18, 0), None).await;
        let s = stats_of(&pool).await;
        let tue = s.days.iter().find(|d| d.day == "2026-12-08").unwrap();
        let today = s.days.iter().find(|d| d.day == "2026-12-09").unwrap();
        assert_eq!((tue.planned, tue.late), (1, 1));
        assert_eq!((today.planned, today.late), (1, 0));
    }

    #[tokio::test]
    async fn day_buckets_use_the_configured_timezone() {
        let pool = pool().await;
        // Wed 9 00:30 Zurich is Tue 8 23:30 UTC.
        done_task(&pool, at(2026, 12, 9, 9, 0), at(2026, 12, 9, 0, 30), false).await;
        let zurich_last = stats_of(&pool).await.days.last().unwrap().done;
        assert_eq!(zurich_last, 1);
        let utc = compute(&pool, "UTC".parse().unwrap(), now(), &|_| None)
            .await
            .unwrap();
        assert_eq!(utc.days.last().unwrap().done, 0);
        assert_eq!(utc.days[utc.days.len() - 2].done, 1);
    }

    #[tokio::test]
    async fn open_and_overdue_count_the_categories_that_are_not_listed() {
        let pool = pool().await;
        // Twelve categories, ten are listed. The last task is snoozed until tomorrow.
        for n in 0..12 {
            sqlx::query(
                "INSERT INTO tasks (title, status, due_at, remind_at, category) VALUES ('t', 'open', $1, $2, $3)",
            )
            .bind(at(2026, 12, 8, 9, 0))
            .bind((n == 11).then(|| at(2026, 12, 10, 9, 0)))
            .bind(format!("c{n:02}"))
            .execute(&pool)
            .await
            .unwrap();
        }
        let tasks = stats_of(&pool).await.tasks;
        assert_eq!(tasks.by_category.len(), CATEGORY_LIMIT);
        assert_eq!((tasks.open, tasks.overdue), (12, 11));
    }
}
