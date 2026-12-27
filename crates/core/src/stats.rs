//! Statistiques: read-only aggregates, computed from the tables at request time. Nothing is stored.
//!
//! Each figure has one definition, written in `docs/domain/statistics.md`. A figure over days says which
//! ones ([`Figure`], both included, in the calendar timezone); a figure as of now says its instant ([`Now`]).

use crate::lang::tr;
use std::collections::HashMap;

use anyhow::{Result, anyhow};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgPool;

use crate::recurrence::{RRule, is_excluded, parse_exdates, series_tz, to_utc};

/// Finished tasks with a due date needed before a percentage or an average is given.
pub const MIN_SAMPLE: i64 = 5;
/// Days of « Qu’est-ce qui arrive ? », today included.
pub const COMING_DAYS: i64 = 7;

/// The one period of the page: whole days, the last one is today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Days7,
    Days30,
    Weeks12,
}

impl Period {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "7d" => Some(Self::Days7),
            "30d" => Some(Self::Days30),
            "12w" => Some(Self::Weeks12),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Weeks12 => "12w",
        }
    }

    fn days(self) -> i64 {
        match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
            Self::Weeks12 => 84,
        }
    }
}

/// A value over days, both included.
#[derive(Debug, PartialEq, Serialize)]
pub struct Figure<T> {
    pub value: T,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// A count at one instant.
#[derive(Debug, PartialEq, Serialize)]
pub struct Now {
    pub value: i64,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct Stats {
    pub timezone: String,
    pub period: &'static str,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// [`MIN_SAMPLE`], for the text that says what is missing.
    pub min_sample: i64,
    pub punctuality: Punctuality,
    pub coming: Coming,
    pub time: TimeSpent,
    pub sources: SourceHealth,
    /// Series whose repeat cannot be read whole: some of their hours are missing.
    pub unread_series: i64,
}

/// « Est-ce que je suis à l’heure ? » `finished` = `on_time` + `late` + `no_due`.
#[derive(Debug, Serialize)]
pub struct Punctuality {
    pub finished: Figure<i64>,
    pub on_time: Figure<i64>,
    pub late: Figure<i64>,
    pub no_due: Figure<i64>,
    /// Percent of the finished tasks with a due date. None under [`MIN_SAMPLE`].
    pub on_time_rate: Figure<Option<i64>>,
    /// Positive: after the due date. None under [`MIN_SAMPLE`].
    pub average_delay_days: Figure<Option<f64>>,
    /// Days with a finished task.
    pub active_days: Figure<i64>,
    pub days: Figure<Vec<DoneDay>>,
}

/// The tasks finished on one day, each in one state.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DoneDay {
    pub day: NaiveDate,
    pub on_time: i64,
    pub late: i64,
    pub no_due: i64,
}

/// « Qu’est-ce qui arrive ? »
#[derive(Debug, Serialize)]
pub struct Coming {
    pub open: Now,
    pub overdue: Now,
    pub due: Figure<i64>,
    pub hours: Figure<f64>,
    pub days: Figure<Vec<ComingDay>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComingDay {
    pub day: NaiveDate,
    pub due: i64,
    pub hours: f64,
}

/// « Où passe mon temps ? » The largest first; no name for what has none.
#[derive(Debug, Serialize)]
pub struct TimeSpent {
    pub categories: Figure<Vec<CategoryCount>>,
    pub modules: Figure<Vec<ModuleHours>>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct CategoryCount {
    pub name: Option<String>,
    pub finished: i64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ModuleHours {
    pub name: Option<String>,
    pub hours: f64,
}

#[derive(Debug, Serialize)]
pub struct SourceHealth {
    pub enabled: Now,
    pub in_error: Now,
}

/// The days of the page: the period, then the days to come. Today is in both.
struct Days {
    from: NaiveDate,
    today: NaiveDate,
    now: DateTime<Utc>,
    tz: Tz,
}

impl Days {
    fn period<T>(&self, value: T) -> Figure<T> {
        Figure {
            value,
            from: self.from,
            to: self.today,
        }
    }

    fn coming<T>(&self, value: T) -> Figure<T> {
        Figure {
            value,
            from: self.today,
            to: self.today + Duration::days(COMING_DAYS - 1),
        }
    }

    fn now(&self, value: i64) -> Now {
        Now {
            value,
            at: self.now,
        }
    }

    /// Index of today, from the first day of the period.
    fn today_index(&self) -> usize {
        (self.today - self.from).num_days() as usize
    }

    fn midnight(&self, day: NaiveDate) -> Result<DateTime<Utc>> {
        to_utc(self.tz, day.and_time(NaiveTime::MIN)).ok_or_else(|| {
            anyhow!(tr!(
                "midnight not found for {day}",
                "minuit introuvable pour {day}"
            ))
        })
    }
}

/// Compute every figure. `module_of` maps an event title to its school module, when the server knows one.
pub async fn compute(
    pool: &PgPool,
    tz: Tz,
    now: DateTime<Utc>,
    period: Period,
    module_of: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Stats> {
    let today = local_date(now, tz);
    let days = Days {
        from: today - Duration::days(period.days() - 1),
        today,
        now,
        tz,
    };
    let (punctuality, categories) = finished(pool, &days).await?;
    let hours = hours(pool, &days, module_of).await?;
    let (enabled, in_error): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE last_status = 'error') FROM sources WHERE enabled",
    )
    .fetch_one(pool)
    .await?;
    Ok(Stats {
        timezone: tz.name().to_string(),
        period: period.name(),
        from: days.from,
        to: days.today,
        min_sample: MIN_SAMPLE,
        punctuality,
        coming: coming(pool, &days, &hours.coming).await?,
        time: TimeSpent {
            categories: days.period(categories),
            modules: days.period(hours.modules),
        },
        sources: SourceHealth {
            enabled: days.now(enabled),
            in_error: days.now(in_error),
        },
        unread_series: hours.unread_series,
    })
}

/// done, due, due all day (0 or 1), category.
type DoneRow = (DateTime<Utc>, Option<DateTime<Utc>>, i64, Option<String>);

/// The tasks finished in the period: their state is decided here only.
async fn finished(pool: &PgPool, days: &Days) -> Result<(Punctuality, Vec<CategoryCount>)> {
    let rows: Vec<DoneRow> = sqlx::query_as(
        "SELECT done_at, due_at, due_all_day, NULLIF(trim(category), '') FROM tasks
         WHERE status = 'done' AND done_at >= $1 AND done_at < $2
           AND trashed_at IS NULL AND purged = 0",
    )
    .bind(days.midnight(days.from)?)
    .bind(days.midnight(days.today + Duration::days(1))?)
    .fetch_all(pool)
    .await?;

    let mut per_day: Vec<DoneDay> = days
        .from
        .iter_days()
        .take(days.today_index() + 1)
        .map(|day| DoneDay {
            day,
            on_time: 0,
            late: 0,
            no_due: 0,
        })
        .collect();
    let mut categories: HashMap<Option<String>, i64> = HashMap::new();
    let mut total_delay = 0.0;
    for (done, due, all_day, category) in rows {
        let slot = &mut per_day[(local_date(done, days.tz) - days.from).num_days() as usize];
        match due.map(|due| delay_days(days.tz, due, done, all_day != 0)) {
            None => slot.no_due += 1,
            Some(delay) => {
                total_delay += delay;
                if delay > 0.0 {
                    slot.late += 1;
                } else {
                    slot.on_time += 1;
                }
            }
        }
        *categories.entry(category).or_default() += 1;
    }

    let sum = |part: fn(&DoneDay) -> i64| per_day.iter().map(part).sum::<i64>();
    let (on_time, late, no_due) = (sum(|d| d.on_time), sum(|d| d.late), sum(|d| d.no_due));
    let with_due = on_time + late;
    let enough = with_due >= MIN_SAMPLE;
    let active = per_day
        .iter()
        .filter(|d| d.on_time + d.late + d.no_due > 0)
        .count() as i64;

    let mut categories: Vec<CategoryCount> = categories
        .into_iter()
        .map(|(name, finished)| CategoryCount { name, finished })
        .collect();
    categories.sort_by(|a, b| {
        b.finished
            .cmp(&a.finished)
            .then_with(|| by_name(&a.name, &b.name))
    });

    Ok((
        Punctuality {
            finished: days.period(with_due + no_due),
            on_time: days.period(on_time),
            late: days.period(late),
            no_due: days.period(no_due),
            on_time_rate: days
                .period(enough.then(|| (on_time as f64 * 100.0 / with_due as f64).round() as i64)),
            average_delay_days: days
                .period(enough.then(|| round(total_delay / with_due as f64, 10.0))),
            active_days: days.period(active),
            days: days.period(per_day),
        },
        categories,
    ))
}

/// The active tasks: overdue, or due in the days to come, never both.
async fn coming(pool: &PgPool, days: &Days, hours: &[f64]) -> Result<Coming> {
    let (open, overdue): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE due_at < $1) FROM tasks
         WHERE status IN ('open', 'late') AND trashed_at IS NULL AND purged = 0",
    )
    .bind(days.now)
    .fetch_one(pool)
    .await?;
    let due: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT due_at FROM tasks
         WHERE status IN ('open', 'late') AND trashed_at IS NULL AND purged = 0
           AND due_at >= $1 AND due_at < $2",
    )
    .bind(days.now)
    .bind(days.midnight(days.today + Duration::days(COMING_DAYS))?)
    .fetch_all(pool)
    .await?;

    let mut per_day: Vec<ComingDay> = days
        .today
        .iter_days()
        .zip(hours)
        .map(|(day, hours)| ComingDay {
            day,
            due: 0,
            hours: round(*hours, 100.0),
        })
        .collect();
    for at in &due {
        per_day[(local_date(*at, days.tz) - days.today).num_days() as usize].due += 1;
    }
    Ok(Coming {
        open: days.now(open),
        overdue: days.now(overdue),
        due: days.coming(due.len() as i64),
        hours: days.coming(round(hours.iter().sum(), 100.0)),
        days: days.coming(per_day),
    })
}

/// title, start, end, rrule, its zone, extra dates, category, exdates.
type EventRow = (
    String,
    DateTime<Utc>,
    DateTime<Utc>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
    Option<String>,
);

struct Hours {
    modules: Vec<ModuleHours>,
    /// One value per day to come, today first.
    coming: Vec<f64>,
    unread_series: i64,
}

/// Hours of the events with a start and an end, cut at each midnight.
async fn hours(
    pool: &PgPool,
    days: &Days,
    module_of: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Hours> {
    let today = days.today_index();
    let midnights = days
        .from
        .iter_days()
        .take(today + COMING_DAYS as usize + 1)
        .map(|day| days.midnight(day))
        .collect::<Result<Vec<_>>>()?;
    let (from, to) = (midnights[0], midnights[midnights.len() - 1]);

    // Archived events stay: Helvyx archives a past event by itself after a few days.
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT title, start_at, end_at, rrule, rrule_tz, has_rdate, NULLIF(trim(category), ''), exdates
         FROM events
         WHERE hidden = 0 AND trashed_at IS NULL AND purged = 0 AND all_day = 0
           AND end_at > start_at AND start_at < $1
           AND (rrule IS NOT NULL OR has_rdate OR end_at > $2)",
    )
    .bind(to)
    .bind(from)
    .fetch_all(pool)
    .await?;

    let mut modules: HashMap<Option<String>, f64> = HashMap::new();
    let mut coming = vec![0.0; COMING_DAYS as usize];
    let mut unread_series = 0;
    for (title, start, end, rrule, rrule_tz, has_rdate, category, exdates) in rows {
        let own_tz = series_tz(rrule_tz.as_deref(), days.tz);
        let rule = rrule.as_deref().map(|r| RRule::parse(r, own_tz));
        if has_rdate || matches!(rule, Some(Err(_))) {
            unread_series += 1;
        }
        let starts = match rule {
            // An occurrence can last longer than the first one (clock change): search a little further back.
            Some(Ok(rule)) => rule.occurrences(
                start,
                end - start,
                own_tz,
                from - Duration::hours(2),
                to,
                usize::MAX,
            ),
            // No repeat, or one that cannot be read: the first date only.
            _ => vec![start],
        };
        let excluded = parse_exdates(exdates.as_deref());
        let module = module_of(&title).or(category);
        for at in starts {
            if is_excluded(at, false, &excluded, own_tz) {
                continue;
            }
            let until = end_of(start, end, at, own_tz);
            for (day, bounds) in midnights.windows(2).enumerate() {
                let part = until.min(bounds[1]) - at.max(bounds[0]);
                if part <= Duration::zero() {
                    continue;
                }
                let part = part.num_seconds() as f64 / 3600.0;
                if day <= today {
                    *modules.entry(module.clone()).or_default() += part;
                }
                if day >= today {
                    coming[day - today] += part;
                }
            }
        }
    }

    let mut modules: Vec<ModuleHours> = modules
        .into_iter()
        .map(|(name, hours)| ModuleHours {
            name,
            hours: round(hours, 100.0),
        })
        .collect();
    modules.sort_by(|a, b| {
        b.hours
            .total_cmp(&a.hours)
            .then_with(|| by_name(&a.name, &b.name))
    });
    Ok(Hours {
        modules,
        coming,
        unread_series,
    })
}

/// End of the occurrence starting at `at`: it keeps the local time of the series, as in the Agenda
/// (`end_of` in `crates/server/src/events.rs`).
fn end_of(start: DateTime<Utc>, end: DateTime<Utc>, at: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
    let days = local_date(end, tz) - local_date(start, tz);
    let time = end.with_timezone(&tz).time();
    to_utc(tz, (local_date(at, tz) + days).and_time(time))
        .filter(|kept| *kept > at)
        .unwrap_or(at + (end - start))
}

/// In alphabetical order, what has no name last.
fn by_name(a: &Option<String>, b: &Option<String>) -> std::cmp::Ordering {
    (a.is_none(), a).cmp(&(b.is_none(), b))
}

fn local_date(at: DateTime<Utc>, tz: Tz) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

/// Days from due to done. A whole-day task counts calendar days: finished on its day, it is on time.
/// A task with an hour counts the exact gap.
fn delay_days(tz: Tz, due: DateTime<Utc>, done: DateTime<Utc>, all_day: bool) -> f64 {
    if all_day {
        (local_date(done, tz) - local_date(due, tz)).num_days() as f64
    } else {
        (done - due).num_seconds() as f64 / 86_400.0
    }
}

/// `scale` 10 keeps one decimal, 100 two. Adding 0.0 turns -0.0 into 0.0.
fn round(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const ZURICH: Tz = chrono_tz::Europe::Zurich;

    /// Local time in Zurich, 2026.
    fn at(m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        ZURICH
            .with_ymd_and_hms(2026, m, d, h, min, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    /// Wednesday 28 October, 12:00. The clocks went back on Sunday 25, at 03:00.
    fn now() -> DateTime<Utc> {
        at(10, 28, 12, 0)
    }

    async fn pool() -> PgPool {
        crate::testdb::pool().await
    }

    async fn stats(pool: &PgPool, period: Period) -> Stats {
        let module = |title: &str| (title == "TP").then(|| "123 Réseaux".to_string());
        compute(pool, ZURICH, now(), period, &module).await.unwrap()
    }

    /// A task: status, due (and whole day), done, category. Returns its id.
    async fn task(
        pool: &PgPool,
        status: &str,
        due: Option<(DateTime<Utc>, bool)>,
        done: Option<DateTime<Utc>>,
        category: Option<&str>,
    ) -> i64 {
        sqlx::query_scalar(
            "INSERT INTO tasks (title, status, due_at, due_all_day, done_at, category, origin)
             VALUES ('t', $1, $2, $3, $4, $5, 'manual') RETURNING id",
        )
        .bind(status)
        .bind(due.map(|d| d.0))
        .bind(due.is_some_and(|d| d.1) as i64)
        .bind(done)
        .bind(category)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn event(
        pool: &PgPool,
        uid: &str,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        category: Option<&str>,
    ) {
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, end_at, category) VALUES ($1, $1, $2, $3, $4)",
        )
        .bind(uid)
        .bind(start)
        .bind(end)
        .bind(category)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn sql(pool: &PgPool, query: &str) {
        sqlx::raw_sql(query).execute(pool).await.unwrap();
    }

    /// The fixed data set. Its figures are counted by hand, here and nowhere else.
    ///
    /// Finished tasks (day finished, delay in days):
    ///   early          due Sun 1 Nov 09:00   done Mon 26 09:00   -6        on time  Maths
    ///   on time        due Tue 27 10:00      done Tue 27 10:00    0        on time  Maths
    ///   late           due Tue 27 10:00      done Wed 28 10:00   +1        late     none
    ///   whole day      due Sat 24            done Sat 24 23:59:30 0        on time  blank = none
    ///   whole day      due Thu 22            done Sat 24 08:00   +2        late     Réseaux
    ///   midnight       due Sun 25 23:30      done Mon 26 00:30   +1 h      late     Réseaux
    ///   clock change   due Sat 24 12:00      done Sun 25 12:00   +25 h     late     Réseaux
    ///   no due date                          done Thu 22 00:00             no due   Maths
    ///   no due date                          done Wed 21 23:59             no due   Perso  (not in 7d)
    ///   whole day      due Thu 6 Aug         done Thu 6 Aug 00:00 0        on time  Perso  (only 12w)
    ///   no due date                          done Wed 5 Aug 23:59          in no period
    ///   trashed, purged: done Tue 27, in no figure. Dismissed, due Tue 27: in no figure.
    ///
    /// Sum of the delays: -6 + 0 + 1 + 0 + 2 + 1/24 + 25/24 = -1.9167.
    ///   7d   8 = 3 on time + 4 late + 1 no due    3/7 = 43 %   -1.9167/7 = -0.3   6 days (not Fri 23)
    ///   30d  9 = 3 + 4 + 2                        43 %         -0.3               7 days
    ///   12w  10 = 4 + 4 + 2                       4/8 = 50 %   -1.9167/8 = -0.2   8 days
    ///
    /// Active tasks: 8 open.
    ///   overdue 3: Mon 26 18:00 (the day the early task was finished), Tue 27 09:00 snoozed to Thu 29,
    ///              Tue 20 whole day kept overdue
    ///   to come 3: Wed 28 whole day, Fri 30 10:00 snoozed, Tue 3 Nov whole day
    ///   neither 2: Wed 4 Nov 00:00 (eighth day), one without a date. A trashed one, Thu 29: in no figure.
    ///
    /// Events (hours of the period, then of the days to come):
    ///   Cours   Tue 20 08-10, archived, Études            30d 2
    ///   Garde   Wed 21 22:00 to Thu 22 02:00, none        7d 2, 30d 4
    ///   Veille  Sat 17 and Sat 24, 22:00 to 06:00, Perso  8, then 9 (25 h day): 7d 9, 30d 17
    ///   TP      Mondays 08-10 from 5 Oct, 12 deleted      7d 2 (26), 30d 6 (5, 19, 26); Mon 2 Nov 2
    ///   Été     Wed 5 Aug 23:00 to Thu 6 Aug 02:00, none  12w 2
    ///   Nuit    Thu 29 22:00 to Fri 30 01:00              Thu 2, Fri 1
    ///   Bord    Tue 3 Nov 23:00 to Wed 4 Nov 01:00        Tue 1
    ///   hidden, trashed, whole day, without an end: in no figure
    async fn data_set() -> PgPool {
        let pool = &pool().await;
        let whole = |m, d| Some((at(m, d, 23, 59), true));
        let timed = |m, d, h, min| Some((at(m, d, h, min), false));
        let (maths, net, perso) = (Some("Maths"), Some("Réseaux"), Some("Perso"));
        let last_minute = at(10, 24, 23, 59) + Duration::seconds(30);
        for (due, done, category) in [
            (timed(11, 1, 9, 0), at(10, 26, 9, 0), maths),
            (timed(10, 27, 10, 0), at(10, 27, 10, 0), maths),
            (timed(10, 27, 10, 0), at(10, 28, 10, 0), None),
            (whole(10, 24), last_minute, Some("  ")),
            (whole(10, 22), at(10, 24, 8, 0), net),
            (timed(10, 25, 23, 30), at(10, 26, 0, 30), net),
            (timed(10, 24, 12, 0), at(10, 25, 12, 0), net),
            (None, at(10, 22, 0, 0), maths),
            (None, at(10, 21, 23, 59), perso),
            (whole(8, 6), at(8, 6, 0, 0), perso),
            (None, at(8, 5, 23, 59), perso),
        ] {
            task(pool, "done", due, Some(done), category).await;
        }
        let trashed = task(
            pool,
            "done",
            timed(10, 27, 9, 0),
            Some(at(10, 27, 8, 0)),
            maths,
        )
        .await;
        let purged = task(
            pool,
            "done",
            timed(10, 27, 9, 0),
            Some(at(10, 27, 8, 0)),
            maths,
        )
        .await;
        task(pool, "dismissed", timed(10, 27, 9, 0), None, maths).await;

        task(pool, "open", timed(10, 26, 18, 0), None, maths).await;
        let snoozed_late = task(pool, "open", timed(10, 27, 9, 0), None, None).await;
        task(pool, "late", whole(10, 20), None, None).await;
        task(pool, "open", whole(10, 28), None, None).await;
        let snoozed = task(pool, "open", timed(10, 30, 10, 0), None, None).await;
        task(pool, "open", whole(11, 3), None, None).await;
        task(pool, "open", timed(11, 4, 0, 0), None, None).await;
        task(pool, "open", None, None, None).await;
        let trashed_open = task(pool, "open", timed(10, 29, 9, 0), None, None).await;
        sql(
            pool,
            &format!(
                "UPDATE tasks SET trashed_at = now() WHERE id IN ({trashed}, {trashed_open});
                 UPDATE tasks SET purged = 1 WHERE id = {purged};
                 UPDATE tasks SET remind_at = '2026-10-29T08:00:00Z' WHERE id IN ({snoozed_late}, {snoozed});"
            ),
        )
        .await;

        for (uid, start, end, category) in [
            ("Cours", at(10, 20, 8, 0), at(10, 20, 10, 0), Some("Études")),
            ("Garde", at(10, 21, 22, 0), at(10, 22, 2, 0), None),
            ("Veille", at(10, 17, 22, 0), at(10, 18, 6, 0), perso),
            ("TP", at(10, 5, 8, 0), at(10, 5, 10, 0), Some("Études")),
            ("Été", at(8, 5, 23, 0), at(8, 6, 2, 0), Some(" ")),
            ("Nuit", at(10, 29, 22, 0), at(10, 30, 1, 0), None),
            ("Bord", at(11, 3, 23, 0), at(11, 4, 1, 0), Some("Études")),
            ("Masqué", at(10, 27, 8, 0), at(10, 27, 9, 0), None),
            ("Jeté", at(10, 27, 8, 0), at(10, 27, 9, 0), None),
            ("Congé", at(10, 27, 0, 0), at(10, 28, 0, 0), None),
            ("Sans fin", at(10, 27, 8, 0), at(10, 27, 9, 0), None),
        ] {
            event(pool, uid, start, end, category).await;
        }
        sql(
            pool,
            r#"UPDATE events SET archived = 1 WHERE uid = 'Cours';
               UPDATE events SET rrule = 'FREQ=WEEKLY;COUNT=2' WHERE uid = 'Veille';
               UPDATE events SET rrule = 'FREQ=WEEKLY', exdates = '["2026-10-12T06:00:00Z"]' WHERE uid = 'TP';
               UPDATE events SET hidden = 1 WHERE uid = 'Masqué';
               UPDATE events SET trashed_at = now() WHERE uid = 'Jeté';
               UPDATE events SET all_day = 1 WHERE uid = 'Congé';
               UPDATE events SET end_at = NULL WHERE uid = 'Sans fin';
               INSERT INTO sources (kind, name, config, enabled, last_status) VALUES
                 ('ics', 'a', '1', true, 'ok'), ('ics', 'b', '2', true, 'error'), ('ics', 'c', '3', false, 'error');"#,
        )
        .await;
        pool.clone()
    }

    #[tokio::test]
    async fn punctuality_equals_the_figures_counted_by_hand() {
        let pool = data_set().await;
        for (period, from, counts, rate, delay, active) in [
            (Period::Days7, day(10, 22), [8, 3, 4, 1], 43, -0.3, 6),
            (Period::Days30, day(9, 29), [9, 3, 4, 2], 43, -0.3, 7),
            (Period::Weeks12, day(8, 6), [10, 4, 4, 2], 50, -0.2, 8),
        ] {
            let s = stats(&pool, period).await;
            let p = s.punctuality;
            assert_eq!((s.from, s.to), (from, day(10, 28)));
            assert_eq!(
                [
                    p.finished.value,
                    p.on_time.value,
                    p.late.value,
                    p.no_due.value
                ],
                counts,
                "{period:?}"
            );
            assert_eq!(p.on_time_rate.value, Some(rate), "{period:?}");
            assert_eq!(p.average_delay_days.value, Some(delay), "{period:?}");
            assert_eq!(p.active_days.value, active, "{period:?}");
            assert_eq!((p.late.from, p.late.to), (from, day(10, 28)));
            assert_eq!(p.days.value.len() as i64, period.days());
        }
    }

    #[tokio::test]
    async fn each_finished_task_is_in_one_state_on_the_day_it_was_finished() {
        let pool = data_set().await;
        let days = stats(&pool, Period::Days7).await.punctuality.days.value;
        let seen: Vec<_> = days
            .iter()
            .map(|d| (d.day, d.on_time, d.late, d.no_due))
            .collect();
        assert_eq!(
            seen,
            [
                (day(10, 22), 0, 0, 1),
                (day(10, 23), 0, 0, 0),
                (day(10, 24), 1, 1, 0),
                (day(10, 25), 0, 1, 0),
                (day(10, 26), 1, 1, 0),
                (day(10, 27), 1, 0, 0),
                (day(10, 28), 0, 1, 0),
            ]
        );
        // Aujourd’hui asks for 7 days, Statistiques for any period: the same days have the same figures.
        for period in [Period::Days30, Period::Weeks12] {
            let longer = stats(&pool, period).await.punctuality.days.value;
            assert_eq!(longer[longer.len() - 7..], days);
        }
    }

    #[tokio::test]
    async fn an_early_finish_never_hides_a_task_still_due() {
        let pool = data_set().await;
        // Mon 26: one task finished early, another one due that day and still open. Both are counted.
        let s = stats(&pool, Period::Days7).await;
        assert_eq!(s.punctuality.days.value[4].on_time, 1);
        assert_eq!(s.coming.overdue.value, 3);
    }

    #[tokio::test]
    async fn coming_equals_the_figures_counted_by_hand_whatever_the_period() {
        let pool = data_set().await;
        for period in [Period::Days7, Period::Days30, Period::Weeks12] {
            let c = stats(&pool, period).await.coming;
            assert_eq!((c.open.value, c.overdue.value, c.due.value), (8, 3, 3));
            assert_eq!(c.overdue.at, now());
            assert_eq!(c.hours.value, 6.0);
            assert_eq!((c.due.from, c.due.to), (day(10, 28), day(11, 3)));
            let days: Vec<_> = c.days.value.iter().map(|d| (d.due, d.hours)).collect();
            assert_eq!(
                days,
                [
                    (1, 0.0),
                    (0, 2.0),
                    (1, 1.0),
                    (0, 0.0),
                    (0, 0.0),
                    (0, 2.0),
                    (1, 1.0)
                ]
            );
        }
    }

    #[tokio::test]
    async fn time_equals_the_figures_counted_by_hand() {
        let pool = data_set().await;
        let (net, perso, study) = (Some("123 Réseaux"), Some("Perso"), Some("Études"));
        for (period, categories, modules) in [
            (
                Period::Days7,
                vec![(Some("Maths"), 3), (Some("Réseaux"), 3), (None, 2)],
                vec![(perso, 9.0), (net, 2.0), (None, 2.0)],
            ),
            (
                Period::Days30,
                vec![
                    (Some("Maths"), 3),
                    (Some("Réseaux"), 3),
                    (None, 2),
                    (perso, 1),
                ],
                vec![(perso, 17.0), (net, 6.0), (None, 4.0), (study, 2.0)],
            ),
            (
                Period::Weeks12,
                vec![
                    (Some("Maths"), 3),
                    (Some("Réseaux"), 3),
                    (perso, 2),
                    (None, 2),
                ],
                vec![(perso, 17.0), (net, 6.0), (None, 6.0), (study, 2.0)],
            ),
        ] {
            let time = stats(&pool, period).await.time;
            let seen: Vec<_> = time
                .categories
                .value
                .iter()
                .map(|c| (c.name.as_deref(), c.finished))
                .collect();
            assert_eq!(seen, categories, "{period:?}");
            let seen: Vec<_> = time
                .modules
                .value
                .iter()
                .map(|m| (m.name.as_deref(), m.hours))
                .collect();
            assert_eq!(seen, modules, "{period:?}");
        }
    }

    #[tokio::test]
    async fn only_enabled_sources_count() {
        let s = stats(&data_set().await, Period::Days7).await;
        assert_eq!((s.sources.enabled.value, s.sources.in_error.value), (2, 1));
        assert_eq!(s.unread_series, 0);
    }

    #[tokio::test]
    async fn an_empty_database_gives_zeros_and_no_percentage() {
        let s = stats(&pool().await, Period::Days30).await;
        let p = s.punctuality;
        assert_eq!((p.finished.value, p.active_days.value), (0, 0));
        assert_eq!(
            (p.on_time_rate.value, p.average_delay_days.value),
            (None, None)
        );
        assert_eq!(p.days.value.len(), 30);
        assert_eq!((s.coming.open.value, s.coming.days.value.len()), (0, 7));
        assert!(s.time.categories.value.is_empty() && s.time.modules.value.is_empty());
    }

    #[tokio::test]
    async fn a_percentage_needs_five_tasks_with_a_due_date() {
        let pool = pool().await;
        // Four with a due date, one without: the fifth does not help.
        for _ in 0..4 {
            task(
                &pool,
                "done",
                Some((at(10, 27, 9, 0), false)),
                Some(at(10, 27, 8, 0)),
                None,
            )
            .await;
        }
        task(&pool, "done", None, Some(at(10, 27, 8, 0)), None).await;
        let p = stats(&pool, Period::Days7).await.punctuality;
        assert_eq!((p.finished.value, p.on_time.value), (5, 4));
        assert_eq!(
            (p.on_time_rate.value, p.average_delay_days.value),
            (None, None)
        );
        task(
            &pool,
            "done",
            Some((at(10, 27, 8, 0), false)),
            Some(at(10, 27, 8, 0)),
            None,
        )
        .await;
        let p = stats(&pool, Period::Days7).await.punctuality;
        assert_eq!(p.on_time_rate.value, Some(100));
    }

    #[tokio::test]
    async fn the_automatic_archive_changes_no_hour() {
        let pool = pool().await;
        event(
            &pool,
            "Cours",
            at(10, 23, 10, 0),
            at(10, 23, 12, 0),
            Some("Études"),
        )
        .await;
        crate::trash::archive_past_events(&pool, now(), 2)
            .await
            .unwrap();
        let (archived,): (i64,) = sqlx::query_as("SELECT archived FROM events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(archived, 1);
        let modules = stats(&pool, Period::Days7).await.time.modules.value;
        assert_eq!(modules[0].hours, 2.0);
    }

    #[tokio::test]
    async fn a_repeat_that_cannot_be_read_is_flagged_and_its_first_date_counted() {
        let pool = pool().await;
        for uid in ["bogus", "rdate"] {
            event(&pool, uid, at(10, 27, 10, 0), at(10, 27, 11, 0), None).await;
        }
        sql(
            &pool,
            "UPDATE events SET rrule = 'FREQ=BOGUS' WHERE uid = 'bogus';
             UPDATE events SET has_rdate = true WHERE uid = 'rdate';",
        )
        .await;
        let s = stats(&pool, Period::Days7).await;
        assert_eq!(s.unread_series, 2);
        assert_eq!(s.time.modules.value[0].hours, 2.0);
    }

    #[tokio::test]
    async fn days_follow_the_configured_timezone() {
        let pool = pool().await;
        // Wed 28 00:30 in Zurich is Tue 27 23:30 UTC.
        task(&pool, "done", None, Some(at(10, 28, 0, 30)), None).await;
        let last = async |tz| {
            let s = compute(&pool, tz, now(), Period::Days7, &|_| None)
                .await
                .unwrap();
            let days = s.punctuality.days.value;
            (days[5].no_due, days[6].no_due)
        };
        assert_eq!(last(ZURICH).await, (0, 1));
        assert_eq!(last(chrono_tz::UTC).await, (1, 0));
    }
}
