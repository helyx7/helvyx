//! Recurrence for tasks (JSON rule) and events (RRULE subset).
//!
//! Everything is computed in local wall-clock time (calendar timezone) so a
//! 08:00 weekly task stays at 08:00 across DST changes. A synced series uses the
//! timezone its calendar names instead (`series_tz`).

use crate::lang::tr;
use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc, Weekday,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
}

/// What the next occurrence is counted from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecurFrom {
    /// From the previous due date (fixed schedule: "every Monday").
    #[default]
    Due,
    /// From the day it was completed ("3 days after I last did it").
    Completion,
}

/// Task recurrence, stored as JSON in `tasks.recurrence`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recurrence {
    pub freq: Freq,
    #[serde(default = "one")]
    pub interval: u32,
    /// ISO weekdays, Monday = 1 … Sunday = 7. Weekly only.
    #[serde(default)]
    pub weekdays: Vec<u8>,
    /// Last date (local) an occurrence may fall on.
    #[serde(default)]
    pub until: Option<NaiveDate>,
    /// Monthly only: the day of month to aim for (1–31). Set from the first
    /// due date so the 31st stays the 31st after a short month (no drift).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_day: Option<u8>,
    #[serde(default)]
    pub from: RecurFrom,
}

fn one() -> u32 {
    1
}

fn weekday_from_iso(n: u8) -> Option<Weekday> {
    match n {
        1 => Some(Weekday::Mon),
        2 => Some(Weekday::Tue),
        3 => Some(Weekday::Wed),
        4 => Some(Weekday::Thu),
        5 => Some(Weekday::Fri),
        6 => Some(Weekday::Sat),
        7 => Some(Weekday::Sun),
        _ => None,
    }
}

impl Recurrence {
    /// User-facing validation errors in the active language.
    pub fn validate(&mut self) -> Result<(), String> {
        if !(1..=365).contains(&self.interval) {
            return Err(tr(
                "repeat interval must be between 1 and 365",
                "l'intervalle de répétition doit être entre 1 et 365",
            )
            .into());
        }
        if self.weekdays.iter().any(|d| weekday_from_iso(*d).is_none()) {
            return Err(tr(
                "invalid weekdays (1 = Monday … 7 = Sunday)",
                "jours de la semaine invalides (1 = lundi … 7 = dimanche)",
            )
            .into());
        }
        if !self.weekdays.is_empty() && self.freq != Freq::Weekly {
            return Err(tr(
                "weekdays can only be used with weekly repeats",
                "les jours de la semaine ne s'utilisent qu'avec une répétition hebdomadaire",
            )
            .into());
        }
        if let Some(d) = self.month_day {
            if !(1..=31).contains(&d) {
                return Err(tr(
                    "invalid day of month (1 to 31)",
                    "jour du mois invalide (1 à 31)",
                )
                .into());
            }
            if self.freq != Freq::Monthly {
                return Err(tr(
                    "day of month can only be used with monthly repeats",
                    "le jour du mois ne s'utilise qu'avec une répétition mensuelle",
                )
                .into());
            }
        }
        self.weekdays.sort_unstable();
        self.weekdays.dedup();
        Ok(())
    }

    fn step(&self, prev: NaiveDateTime) -> NaiveDateTime {
        let n = self.interval.max(1) as i64;
        match self.freq {
            Freq::Daily => prev + Duration::days(n),
            Freq::Weekly if self.weekdays.is_empty() => prev + Duration::weeks(n),
            Freq::Weekly => {
                let days: Vec<Weekday> = self
                    .weekdays
                    .iter()
                    .filter_map(|d| weekday_from_iso(*d))
                    .collect();
                next_weekly_byday(prev, &days, n)
            }
            Freq::Monthly => {
                let anchor = self.month_day.map(u32::from).unwrap_or(prev.day());
                add_months_anchored(prev, n as u32, anchor)
            }
        }
    }

    /// Next due date after completing at `now` a task due `due` (if any).
    ///
    /// `from: due` steps from the old due date (skipping missed ones);
    /// `from: completion` steps from today, keeping the due time of day.
    pub fn next_occurrence(
        &self,
        due: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        tz: Tz,
    ) -> Option<DateTime<Utc>> {
        match self.from {
            RecurFrom::Due => self.next_after(due.unwrap_or(now), now, tz),
            RecurFrom::Completion => {
                let today = now.with_timezone(&tz).date_naive();
                let base = match due {
                    Some(d) => {
                        to_utc(tz, today.and_time(d.with_timezone(&tz).time())).unwrap_or(now)
                    }
                    None => now,
                };
                // The anchor day belongs to fixed schedules only.
                let rule = Recurrence {
                    month_day: None,
                    ..self.clone()
                };
                let next = rule.step(base.with_timezone(&tz).naive_local());
                if self.until.is_some_and(|u| next.date() > u) {
                    return None;
                }
                to_utc(tz, next)
            }
        }
    }

    /// Next due date strictly after `now`, starting from `prev` (the due date
    /// of the occurrence that was just completed). `None` once past `until`.
    pub fn next_after(
        &self,
        prev: DateTime<Utc>,
        now: DateTime<Utc>,
        tz: Tz,
    ) -> Option<DateTime<Utc>> {
        let mut local = prev.with_timezone(&tz).naive_local();
        for _ in 0..10_000 {
            local = self.step(local);
            if self.until.is_some_and(|u| local.date() > u) {
                return None;
            }
            let utc = to_utc(tz, local)?;
            if utc > now {
                return Some(utc);
            }
        }
        None
    }
}

/// Next day after `prev` whose weekday is in `days`, in weeks that are a
/// multiple of `interval` away from `prev`'s week (weeks start on Monday).
fn next_weekly_byday(prev: NaiveDateTime, days: &[Weekday], interval: i64) -> NaiveDateTime {
    let week0 = prev.date() - Duration::days(prev.weekday().num_days_from_monday() as i64);
    for offset in 1..=(7 * interval + 7) {
        let candidate = prev + Duration::days(offset);
        let week =
            candidate.date() - Duration::days(candidate.weekday().num_days_from_monday() as i64);
        let weeks_apart = (week - week0).num_days() / 7;
        if weeks_apart % interval == 0 && days.contains(&candidate.weekday()) {
            return candidate;
        }
    }
    prev + Duration::weeks(interval)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

fn add_months(year: i32, month: u32, n: u32) -> (i32, u32) {
    let total = year as i64 * 12 + (month as i64 - 1) + n as i64;
    ((total / 12) as i32, (total % 12) as u32 + 1)
}

/// `anchor` day `n` months later, clamped to short months (31 → 28 Feb),
/// without drifting: the anchor, not `prev.day()`, is the target.
fn add_months_anchored(prev: NaiveDateTime, n: u32, anchor: u32) -> NaiveDateTime {
    let (y, m) = add_months(prev.year(), prev.month(), n);
    let day = anchor.clamp(1, 31).min(days_in_month(y, m));
    NaiveDate::from_ymd_opt(y, m, day)
        .map(|d| d.and_time(prev.time()))
        .unwrap_or(prev + Duration::days(30 * n as i64))
}

pub fn to_utc(tz: Tz, local: NaiveDateTime) -> Option<DateTime<Utc>> {
    tz.from_local_datetime(&local)
        .earliest()
        .or_else(|| {
            tz.from_local_datetime(&(local + Duration::hours(1)))
                .earliest()
        })
        .map(|d| d.with_timezone(&Utc))
}

/// Can `to_utc` give nothing between `first` and `last`? Only where clocks jump by more
/// than an hour (Troll each spring, Samoa's missing day in 2011).
/// shortcut: one offset every 90 days, enough for every zone from 1975 on; sample more often
/// if a zone ever undoes such a jump sooner.
fn drops_local_times(tz: Tz, first: NaiveDateTime, last: NaiveDateTime) -> bool {
    let offset = |t: NaiveDateTime| tz.offset_from_utc_datetime(&t).fix().local_minus_utc();
    let end = last + Duration::days(1);
    let mut at = first - Duration::days(1);
    let mut before = offset(at);
    while at < end {
        at += Duration::days(90);
        let after = offset(at);
        if after - before > 3600 {
            return true;
        }
        before = after;
    }
    false
}

// ---------------------------------------------------------------------------
// RRULE subset for events: see docs/domain/events.md
// ---------------------------------------------------------------------------

/// The stored columns that decide the dates of an event, beside its start.
#[derive(Debug, Default, Clone, Copy)]
pub struct Stored<'a> {
    pub rrule: Option<&'a str>,
    pub rrule_tz: Option<&'a str>,
    pub rdates: Option<&'a str>,
    pub exdates: Option<&'a str>,
}

/// Every date of an event, repeated or not: its start, its rule and its extra dates (`RDATE`), without
/// the deleted ones (`EXDATE`). The Agenda, the reminders, the digest and the statistics all ask here.
pub struct Series {
    start: DateTime<Utc>,
    all_day: bool,
    rule: Option<RRule>,
    extra: Vec<DateTime<Utc>>,
    excluded: Excluded,
    /// The zone the series is repeated in.
    pub tz: Tz,
    /// Why the rule cannot be read. The start stays, and the extra dates.
    pub unread: Option<String>,
}

impl Series {
    pub fn new(start: DateTime<Utc>, all_day: bool, stored: Stored, user: Tz) -> Self {
        let tz = series_tz(stored.rrule_tz, user);
        let (rule, unread) = match stored.rrule.map(|r| RRule::parse(r, tz)).transpose() {
            Ok(rule) => (rule, None),
            Err(error) => (None, Some(error)),
        };
        Series {
            start,
            all_day,
            rule,
            extra: parse_exdates(stored.rdates).instants,
            excluded: parse_exdates(stored.exdates),
            tz,
            unread,
        }
    }

    /// Starts (UTC), in order, of the occurrences that overlap `[from, to)` when each lasts `duration`.
    pub fn starts(
        &self,
        duration: Duration,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Vec<DateTime<Utc>> {
        let within = |at: &DateTime<Utc>| *at < to && *at + duration > from;
        let mut out = match &self.rule {
            Some(rule) => rule.occurrences(self.start, duration, self.tz, from, to, usize::MAX),
            None => Some(self.start).filter(within).into_iter().collect(),
        };
        if !self.extra.is_empty() {
            out.extend(self.extra.iter().copied().filter(within));
            out.sort_unstable();
            out.dedup();
        }
        out.retain(|at| !is_excluded(*at, self.all_day, &self.excluded, self.tz));
        out
    }
}

/// Log once per event (per process) that its synced RRULE is outside the
/// supported subset, so the worker does not spam the log every minute.
pub fn warn_unsupported_once(event_id: i64, error: &str) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
    if seen.lock().map(|mut s| s.insert(event_id)).unwrap_or(false) {
        tracing::warn!(
            "event #{event_id}: unsupported RRULE: only the first date is shown and reminded: {error}"
        );
    }
}

/// The zone a series is repeated in: `events.rrule_tz`, else the user's.
pub fn series_tz(stored: Option<&str>, user: Tz) -> Tz {
    stored.and_then(|name| name.parse().ok()).unwrap_or(user)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Freq,
    pub interval: u32,
    /// Weekly: the days of the week. Daily: only the steps that fall on one of these days.
    pub byday: Vec<Weekday>,
    /// Monthly steps of twelve: `interval` counts years.
    pub yearly: bool,
    /// Monthly: `2TU` is (2, Tue), the last Friday is (-1, Fri).
    pub nth: Option<Vec<(i8, Weekday)>>,
    /// Monthly: days of the month, when it is not simply the day of the start. -1 is the last one.
    pub month_day: Option<Vec<i8>>,
    /// Yearly: month, when it is not simply the month of the start.
    pub month: Option<u32>,
    pub count: Option<u32>,
    pub until: Option<DateTime<Utc>>,
}

fn parse_byday(v: &str) -> Option<Vec<Weekday>> {
    v.split(',')
        .map(|d| match d.trim() {
            "MO" => Some(Weekday::Mon),
            "TU" => Some(Weekday::Tue),
            "WE" => Some(Weekday::Wed),
            "TH" => Some(Weekday::Thu),
            "FR" => Some(Weekday::Fri),
            "SA" => Some(Weekday::Sat),
            "SU" => Some(Weekday::Sun),
            _ => None,
        })
        .collect()
}

/// `2TU` or `-1FR`, or a bare day placed by `BYSETPOS` (older Exchange).
fn parse_nth(byday: &str, setpos: Option<&str>) -> Option<(i8, Weekday)> {
    let byday = byday.trim();
    // `get`: the text comes from a feed and may cut inside a character.
    let split = byday.len().checked_sub(2)?;
    let (ordinal, day) = (byday.get(..split)?, byday.get(split..)?);
    let ordinal = match (ordinal, setpos) {
        ("", Some(pos)) => pos.trim(),
        (ordinal, None) => ordinal,
        _ => return None,
    };
    let n = ordinal.parse().ok().filter(|n| matches!(n, -1 | 1..=5))?;
    Some((n, *parse_byday(day)?.first()?))
}

/// Day `n` of a month, counted from its end when negative; `None` when it has no such day.
fn month_day(year: i32, month: u32, n: i8) -> Option<NaiveDate> {
    let day = match u32::try_from(n) {
        Ok(n) => n,
        Err(_) => (days_in_month(year, month) + 1).checked_sub(n.unsigned_abs().into())?,
    };
    NaiveDate::from_ymd_opt(year, month, day)
}

/// The `n`th `day` of a month (-1 = the last one); `None` when it has no such day.
fn nth_weekday(year: i32, month: u32, n: i8, day: Weekday) -> Option<NaiveDate> {
    if let Ok(n) = u8::try_from(n) {
        return NaiveDate::from_weekday_of_month_opt(year, month, day, n);
    }
    (4..=5)
        .rev()
        .find_map(|n| NaiveDate::from_weekday_of_month_opt(year, month, day, n))
}

fn byday_code(d: Weekday) -> &'static str {
    match d {
        Weekday::Mon => "MO",
        Weekday::Tue => "TU",
        Weekday::Wed => "WE",
        Weekday::Thu => "TH",
        Weekday::Fri => "FR",
        Weekday::Sat => "SA",
        Weekday::Sun => "SU",
    }
}

fn parse_until(v: &str, tz: Tz) -> Option<DateTime<Utc>> {
    let v = v.trim();
    if let Ok(d) = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S") {
        return if v.ends_with('Z') {
            Some(Utc.from_utc_datetime(&d))
        } else {
            to_utc(tz, d)
        };
    }
    // Date only: inclusive, the whole local day.
    NaiveDate::parse_from_str(v, "%Y%m%d")
        .ok()
        .and_then(|d| d.and_hms_opt(23, 59, 59))
        .and_then(|d| to_utc(tz, d))
}

impl RRule {
    /// Parse the supported subset: what Outlook and Moodle write for a repeat. Any
    /// other part or list is an error: synced events are then shown unexpanded.
    pub fn parse(raw: &str, tz: Tz) -> Result<Self, String> {
        let raw = raw.trim().trim_start_matches("RRULE:");
        let mut freq = None;
        let (mut byday, mut setpos) = (None, None);
        let mut rule = RRule {
            freq: Freq::Daily,
            interval: 1,
            byday: Vec::new(),
            yearly: false,
            nth: None,
            month_day: None,
            month: None,
            count: None,
            until: None,
        };
        for part in raw.split(';').filter(|p| !p.trim().is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| tr("invalid repeat rule", "règle de répétition invalide"))?;
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.trim().to_ascii_uppercase().as_str() {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => {
                            rule.yearly = true;
                            Freq::Monthly
                        }
                        _ => {
                            return Err(tr(
                                "repeat: FREQ must be DAILY, WEEKLY, MONTHLY, or YEARLY",
                                "répétition : FREQ doit être DAILY, WEEKLY, MONTHLY ou YEARLY",
                            )
                            .into());
                        }
                    })
                }
                "INTERVAL" => {
                    rule.interval = v
                        .trim()
                        .parse()
                        .ok()
                        .filter(|n| (1..=365).contains(n))
                        .ok_or_else(|| {
                            tr(
                                "repeat: INTERVAL must be between 1 and 365",
                                "répétition : INTERVAL entre 1 et 365",
                            )
                        })?
                }
                "BYDAY" => byday = Some(v.to_ascii_uppercase()),
                "BYSETPOS" => setpos = Some(v),
                "BYMONTHDAY" => {
                    rule.month_day = Some(
                        v.split(',')
                            .map(|n| n.trim().parse().ok())
                            .map(|n| n.filter(|n| matches!(n, -31..=-1 | 1..=31)))
                            .collect::<Option<_>>()
                            .ok_or_else(|| {
                                tr(
                                    "repeat: BYMONTHDAY must be between 1 and 31, or -31 and -1",
                                    "répétition : BYMONTHDAY entre 1 et 31, ou -31 et -1",
                                )
                            })?,
                    )
                }
                "BYMONTH" => {
                    rule.month = Some(
                        v.trim()
                            .parse()
                            .ok()
                            .filter(|n| (1..=12).contains(n))
                            .ok_or_else(|| {
                                tr(
                                    "repeat: BYMONTH must be between 1 and 12",
                                    "répétition : BYMONTH entre 1 et 12",
                                )
                            })?,
                    )
                }
                "COUNT" => {
                    rule.count = Some(
                        v.trim()
                            .parse()
                            .ok()
                            .filter(|n| (1..=1000).contains(n))
                            .ok_or_else(|| {
                                tr(
                                    "repeat: COUNT must be between 1 and 1000",
                                    "répétition : COUNT entre 1 et 1000",
                                )
                            })?,
                    )
                }
                "UNTIL" => {
                    rule.until = Some(parse_until(v, tz).ok_or_else(|| {
                        tr(
                            "repeat: invalid UNTIL (YYYYMMDD)",
                            "répétition : UNTIL invalide (AAAAMMJJ)",
                        )
                    })?)
                }
                "WKST" => {}
                other => {
                    return Err(tr!(
                        "repeat: “{other}” is not supported",
                        "répétition : « {other} » n'est pas pris en charge"
                    ));
                }
            }
        }
        rule.freq = freq.ok_or_else(|| tr("repeat: missing FREQ", "répétition : FREQ manquant"))?;
        match (rule.freq, byday) {
            (Freq::Daily | Freq::Weekly, Some(days)) => {
                rule.byday = parse_byday(&days).ok_or_else(|| {
                    tr(
                        "repeat: invalid BYDAY (MO,TU,…)",
                        "répétition : BYDAY invalide (MO,TU,…)",
                    )
                })?;
            }
            (Freq::Monthly, Some(days)) => {
                // BYSETPOS places one bare day only: `TU` with 2 is `2TU`.
                let setpos = setpos.take();
                let nth = match setpos {
                    Some(_) => parse_nth(&days, setpos).map(|one| vec![one]),
                    None => days.split(',').map(|day| parse_nth(day, None)).collect(),
                };
                rule.nth = Some(nth.ok_or_else(|| {
                    tr(
                        "repeat: invalid BYDAY (2TU, -1FR…)",
                        "répétition : BYDAY invalide (2TU, -1FR…)",
                    )
                })?);
            }
            (_, None) => {}
        }
        // Without BYMONTH, a yearly BYDAY or BYMONTHDAY means something else (RFC 5545).
        let placed = rule.nth.is_some() || rule.month_day.is_some();
        if setpos.is_some()
            || (rule.nth.is_some() && rule.month_day.is_some())
            || (rule.month_day.is_some() && rule.freq != Freq::Monthly)
            || (rule.month.is_some() && !rule.yearly)
            || (rule.yearly && placed && rule.month.is_none())
        {
            return Err(tr(
                "repeat: unsupported combination of rules",
                "répétition : combinaison de règles non prise en charge",
            )
            .into());
        }
        if rule.count.is_some() && rule.until.is_some() {
            return Err(tr(
                "repeat: COUNT and UNTIL cannot be combined",
                "répétition : COUNT et UNTIL ne peuvent pas être combinés",
            )
            .into());
        }
        Ok(rule)
    }

    /// Canonical text form stored in `events.rrule`.
    pub fn to_rrule_string(&self) -> String {
        let mut parts = vec![format!(
            "FREQ={}",
            match self.freq {
                Freq::Daily => "DAILY",
                Freq::Weekly => "WEEKLY",
                Freq::Monthly if self.yearly => "YEARLY",
                Freq::Monthly => "MONTHLY",
            }
        )];
        if self.interval != 1 {
            parts.push(format!("INTERVAL={}", self.interval));
        }
        if !self.byday.is_empty() {
            parts.push(format!(
                "BYDAY={}",
                self.byday
                    .iter()
                    .map(|d| byday_code(*d))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        if let Some(nth) = &self.nth {
            let days = nth
                .iter()
                .map(|(n, day)| format!("{n}{}", byday_code(*day)));
            parts.push(format!("BYDAY={}", days.collect::<Vec<_>>().join(",")));
        }
        if let Some(days) = &self.month_day {
            let days = days.iter().map(|day| day.to_string());
            parts.push(format!("BYMONTHDAY={}", days.collect::<Vec<_>>().join(",")));
        }
        if let Some(month) = self.month {
            parts.push(format!("BYMONTH={month}"));
        }
        if let Some(c) = self.count {
            parts.push(format!("COUNT={c}"));
        }
        if let Some(u) = self.until {
            parts.push(format!("UNTIL={}", u.format("%Y%m%dT%H%M%SZ")));
        }
        parts.join(";")
    }

    /// Occurrence starts (UTC) of a series starting at `start`, that overlap
    /// `[from, to)` given the event `duration`. At most `max` results.
    pub fn occurrences(
        &self,
        start: DateTime<Utc>,
        duration: Duration,
        tz: Tz,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        max: usize,
    ) -> Vec<DateTime<Utc>> {
        let mut out = Vec::new();
        let first = start.with_timezone(&tz).naive_local();
        // No date is looked for after this one: a rule may never match again.
        let last = to.naive_utc().checked_add_signed(Duration::days(2));
        let last = last.unwrap_or(NaiveDateTime::MAX);

        // Skip ahead by whole steps to the last one that surely ends before `from`.
        // The spare day covers any change of UTC offset.
        let lead = (from - duration - Duration::days(1))
            .with_timezone(&tz)
            .naive_local()
            .max(first);
        let step = match self.freq {
            Freq::Daily => Duration::days(self.interval as i64),
            _ => Duration::weeks(self.interval as i64),
        };
        let mut skipped = ((lead - first).num_seconds() / step.num_seconds().max(1)) as i32;
        if let Some(count) = self.count {
            // COUNT needs the number of dates passed: one per step, unless BYDAY or a month
            // decides (walked, 1000 dates at most) or the time zone dropped some of them.
            skipped = skipped.min(count as i32);
            if self.freq == Freq::Monthly
                || !self.byday.is_empty()
                || drops_local_times(tz, first, first + step * skipped)
            {
                skipped = 0;
            }
        }
        let mut emitted = skipped as u32; // only read with COUNT
        let mut push = |local: NaiveDateTime, out: &mut Vec<DateTime<Utc>>| -> bool {
            let Some(utc) = to_utc(tz, local) else {
                return true;
            };
            if self.until.is_some_and(|u| utc > u) || utc >= to {
                return false;
            }
            emitted += 1;
            if self.count.is_some_and(|c| emitted > c) {
                return false;
            }
            if utc + duration > from {
                out.push(utc);
            }
            out.len() < max
        };

        match self.freq {
            Freq::Weekly if !self.byday.is_empty() => {
                // The first instance is DTSTART itself, then every BYDAY day.
                if !push(first, &mut out) {
                    return out;
                }
                let mut cursor = first + step * skipped;
                for _ in 0..20_000 {
                    cursor = next_weekly_byday(cursor, &self.byday, self.interval as i64);
                    if !push(cursor, &mut out) {
                        break;
                    }
                }
            }
            Freq::Monthly => {
                // The first instance is DTSTART itself, then every matching day after it.
                if !push(first, &mut out) {
                    return out;
                }
                // RFC 5545: months without that day are skipped, not clamped.
                let own_day = [first.day() as i8];
                let days = self.month_day.as_deref().unwrap_or(&own_day);
                let month = self.month.unwrap_or(first.month());
                let step = self.interval * if self.yearly { 12 } else { 1 };
                // One step of margin. COUNT needs every date counted, so it walks from the start.
                let months = (lead.year() - first.year()) * 12 + lead.month() as i32 - month as i32;
                let k0 = match self.count {
                    Some(_) => 0,
                    None => (months.max(0) as u32 / step.max(1)).saturating_sub(1),
                };
                let mut dates: Vec<NaiveDate> = Vec::new();
                'months: for k in k0..5_000u32 {
                    let (y, m) = add_months(first.year(), month, k * step);
                    if (y, m) > (last.year(), last.month()) {
                        break;
                    }
                    dates.clear();
                    match &self.nth {
                        Some(nth) => {
                            dates.extend(nth.iter().filter_map(|(n, d)| nth_weekday(y, m, *n, *d)))
                        }
                        None => dates.extend(days.iter().filter_map(|n| month_day(y, m, *n))),
                    }
                    // Two parts of a list may name one day: the 31st and the last one.
                    dates.sort_unstable();
                    dates.dedup();
                    for date in &dates {
                        let next = date.and_time(first.time());
                        if next > first && !push(next, &mut out) {
                            break 'months;
                        }
                    }
                }
            }
            _ => {
                let mut cursor = first + step * skipped;
                for _ in 0..20_000 {
                    // The first instance is DTSTART itself, whatever its day.
                    let kept = self.byday.is_empty()
                        || cursor == first
                        || self.byday.contains(&cursor.weekday());
                    if cursor > last || (kept && !push(cursor, &mut out)) {
                        break;
                    }
                    cursor += step;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Zurich;

    fn local(s: &str) -> DateTime<Utc> {
        to_utc(
            TZ,
            NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap(),
        )
        .unwrap()
    }

    fn fmt(d: DateTime<Utc>) -> String {
        d.with_timezone(&TZ).format("%Y-%m-%d %H:%M %a").to_string()
    }

    fn rule(json: &str) -> Recurrence {
        let mut r: Recurrence = serde_json::from_str(json).unwrap();
        r.validate().unwrap();
        r
    }

    #[test]
    fn daily_task_skips_missed_days_and_keeps_local_time_across_dst() {
        let r = rule(r#"{"freq":"daily"}"#);
        // Due Sat 24.10 08:00 (summer time), completed on Tue 27.10 (winter).
        let next = r
            .next_after(local("2026-10-24 08:00"), local("2026-10-27 09:00"), TZ)
            .unwrap();
        assert_eq!(fmt(next), "2026-10-28 08:00 Wed");
    }

    #[test]
    fn weekly_with_weekdays_and_interval() {
        let r = rule(r#"{"freq":"weekly","weekdays":[1,4]}"#);
        let now = local("2026-11-30 07:00"); // Mon
        let a = r.next_after(local("2026-11-30 06:00"), now, TZ).unwrap();
        assert_eq!(fmt(a), "2026-12-03 06:00 Thu");
        let b = r.next_after(a, a, TZ).unwrap();
        assert_eq!(fmt(b), "2026-12-07 06:00 Mon");

        let every2 = rule(r#"{"freq":"weekly","interval":2,"weekdays":[3]}"#);
        let c = every2
            .next_after(local("2026-12-02 10:00"), local("2026-12-02 11:00"), TZ)
            .unwrap();
        assert_eq!(fmt(c), "2026-12-16 10:00 Wed");
    }

    #[test]
    fn monthly_clamps_short_months_and_until_stops() {
        let r = rule(r#"{"freq":"monthly"}"#);
        let n = r
            .next_after(local("2027-01-31 09:00"), local("2027-01-31 10:00"), TZ)
            .unwrap();
        assert_eq!(fmt(n), "2027-02-28 09:00 Sun");
        let ending = rule(r#"{"freq":"daily","until":"2026-12-01"}"#);
        assert!(
            ending
                .next_after(local("2026-12-01 09:00"), local("2026-12-01 10:00"), TZ)
                .is_none()
        );
    }

    #[test]
    fn monthly_anchor_does_not_drift_after_a_short_month() {
        let r = rule(r#"{"freq":"monthly","month_day":31}"#);
        let feb = r
            .next_after(local("2027-01-31 09:00"), local("2027-01-31 10:00"), TZ)
            .unwrap();
        assert_eq!(fmt(feb), "2027-02-28 09:00 Sun");
        let mar = r.next_after(feb, feb, TZ).unwrap();
        assert_eq!(fmt(mar), "2027-03-31 09:00 Wed");
        let apr = r.next_after(mar, mar, TZ).unwrap();
        assert_eq!(fmt(apr), "2027-04-30 09:00 Fri");
        let mut bad: Recurrence =
            serde_json::from_str(r#"{"freq":"daily","month_day":3}"#).unwrap();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn next_occurrence_table_month_ends_leap_years_and_weekdays() {
        // (rule, due, completed, expected next due) — all local time.
        let cases = [
            // Leap year: the 29th exists in Feb 2028 (Tue), then the anchor is back to 29.
            (
                r#"{"freq":"monthly","month_day":29}"#,
                "2028-01-29 09:00",
                "2028-01-29 10:00",
                "2028-02-29 09:00 Tue",
            ),
            (
                r#"{"freq":"monthly","month_day":29}"#,
                "2028-02-29 09:00",
                "2028-02-29 10:00",
                "2028-03-29 09:00 Wed",
            ),
            // Non-leap year: the 30th falls back to 28 Feb 2027 (Sun).
            (
                r#"{"freq":"monthly","month_day":30}"#,
                "2027-01-30 09:00",
                "2027-01-30 10:00",
                "2027-02-28 09:00 Sun",
            ),
            // Weekday rules: "du lundi au vendredi" from a Friday goes to Monday.
            (
                r#"{"freq":"weekly","weekdays":[1,2,3,4,5]}"#,
                "2026-12-04 08:00",
                "2026-12-04 09:00",
                "2026-12-07 08:00 Mon",
            ),
            // "toutes les 2 semaines le lundi": two weeks on from a Monday.
            (
                r#"{"freq":"weekly","interval":2,"weekdays":[1]}"#,
                "2026-12-07 08:00",
                "2026-12-07 09:00",
                "2026-12-21 08:00 Mon",
            ),
            // Sunday is ISO 7.
            (
                r#"{"freq":"weekly","weekdays":[7]}"#,
                "2026-12-12 08:00",
                "2026-12-12 09:00",
                "2026-12-13 08:00 Sun",
            ),
        ];
        for (json, due, now, expected) in cases {
            let r = rule(json);
            let next = r
                .next_after(local(due), local(now), TZ)
                .unwrap_or_else(|| panic!("no next occurrence for {json} from {due}"));
            assert_eq!(fmt(next), expected, "{json} from {due}");
        }
    }

    #[test]
    fn from_completion_counts_from_today_and_keeps_the_time() {
        let r = rule(r#"{"freq":"daily","interval":3,"from":"completion"}"#);
        // Due Mon 08:00, done late on Thu 19:00 -> Sun 08:00 (3 days after Thu).
        let next = r
            .next_occurrence(
                Some(local("2026-11-30 08:00")),
                local("2026-12-03 19:00"),
                TZ,
            )
            .unwrap();
        assert_eq!(fmt(next), "2026-12-06 08:00 Sun");
        // Counted from the due date instead: Mon + 3 = Thu 08:00, still ahead.
        let due_based = rule(r#"{"freq":"daily","interval":3}"#);
        let n2 = due_based
            .next_occurrence(
                Some(local("2026-11-30 08:00")),
                local("2026-12-03 07:00"),
                TZ,
            )
            .unwrap();
        assert_eq!(fmt(n2), "2026-12-03 08:00 Thu");
        let c2 = r
            .next_occurrence(
                Some(local("2026-11-30 08:00")),
                local("2026-12-03 07:00"),
                TZ,
            )
            .unwrap();
        assert_eq!(fmt(c2), "2026-12-06 08:00 Sun");
        // No due date: from now.
        let n3 = r
            .next_occurrence(None, local("2026-12-03 19:00"), TZ)
            .unwrap();
        assert_eq!(fmt(n3), "2026-12-06 19:00 Sun");
    }

    #[test]
    fn invalid_task_rules_are_refused() {
        for bad in [
            r#"{"freq":"daily","interval":0}"#,
            r#"{"freq":"daily","weekdays":[1]}"#,
            r#"{"freq":"weekly","weekdays":[8]}"#,
        ] {
            let mut r: Recurrence = serde_json::from_str(bad).unwrap();
            assert!(r.validate().is_err(), "{bad}");
        }
        assert!(serde_json::from_str::<Recurrence>(r#"{"freq":"yearly"}"#).is_err());
        assert!(serde_json::from_str::<Recurrence>(r#"{"freq":"daily","x":1}"#).is_err());
    }

    #[test]
    fn rrule_parse_round_trip_and_rejects_unsupported() {
        let r = RRule::parse("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=6", TZ).unwrap();
        assert_eq!(
            r.to_rrule_string(),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=6"
        );
        assert!(RRule::parse("RRULE:FREQ=DAILY;WKST=MO", TZ).is_ok());
        for bad in [
            "FREQ=HOURLY",
            "FREQ=MONTHLY;BYMONTHDAY=0",
            "FREQ=MONTHLY;BYMONTHDAY=1,32",
            "FREQ=MONTHLY;BYMONTHDAY=-32",
            "FREQ=MONTHLY;BYMONTHDAY=1,",
            "FREQ=MONTHLY;BYDAY=MO",
            "FREQ=MONTHLY;BYDAY=1MO,TU",
            "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
            "FREQ=MONTHLY;BYDAY=6MO",
            "FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=1",
            "FREQ=WEEKLY;BYDAY=2MO",
            "FREQ=WEEKLY;BYMONTHDAY=3",
            "FREQ=MONTHLY;BYMONTH=3",
            "FREQ=YEARLY;BYMONTH=13",
            "INTERVAL=2",
            "FREQ=DAILY;BYDAY=1MO",
            "FREQ=DAILY;BYMONTHDAY=1",
            "FREQ=DAILY;COUNT=2;UNTIL=20270101",
        ] {
            assert!(RRule::parse(bad, TZ).is_err(), "{bad}");
        }
    }

    #[test]
    fn outlook_monthly_and_yearly_rules_give_the_right_days() {
        for (raw, start, expected) in [
            (
                "FREQ=MONTHLY;BYDAY=2TU",
                "2026-09-08 10:00",
                ["2026-09-08", "2026-10-13", "2026-11-10"],
            ),
            // Older Exchange spelling of the same rule.
            (
                "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2",
                "2026-09-08 10:00",
                ["2026-09-08", "2026-10-13", "2026-11-10"],
            ),
            (
                "FREQ=MONTHLY;BYDAY=-1FR",
                "2026-09-25 10:00",
                ["2026-09-25", "2026-10-30", "2026-11-27"],
            ),
            // No fifth Monday in some months: skipped.
            (
                "FREQ=MONTHLY;BYDAY=5MO",
                "2026-08-31 10:00",
                ["2026-08-31", "2026-11-30", "2027-03-29"],
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=15",
                "2026-09-15 10:00",
                ["2026-09-15", "2026-10-15", "2026-11-15"],
            ),
            (
                "FREQ=YEARLY",
                "2026-03-04 10:00",
                ["2026-03-04", "2027-03-04", "2028-03-04"],
            ),
            (
                "FREQ=YEARLY;BYMONTHDAY=4;BYMONTH=3",
                "2026-03-04 10:00",
                ["2026-03-04", "2027-03-04", "2028-03-04"],
            ),
            (
                "FREQ=YEARLY;BYDAY=1MO;BYMONTH=9",
                "2026-09-07 10:00",
                ["2026-09-07", "2027-09-06", "2028-09-04"],
            ),
        ] {
            let r = RRule::parse(raw, TZ).unwrap();
            let from = local(start);
            let days: Vec<String> = r
                .occurrences(
                    from,
                    Duration::hours(1),
                    TZ,
                    from,
                    from + Duration::days(1200),
                    3,
                )
                .into_iter()
                .map(|d| d.with_timezone(&TZ).format("%Y-%m-%d").to_string())
                .collect();
            assert_eq!(days, expected, "{raw}");
            // The canonical text means the same rule.
            assert_eq!(RRule::parse(&r.to_rrule_string(), TZ).unwrap(), r, "{raw}");
        }
    }

    /// The examples of RFC 5545, 3.8.5.3 (9:00 in New York), and rules of the same shapes.
    #[test]
    fn common_rules_give_the_dates_of_the_rfc() {
        let new_york = chrono_tz::America::New_York;
        for (raw, start, expected) in [
            // Working days, over a clock change.
            (
                "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;COUNT=4",
                "1997-10-24",
                "1997-10-24 1997-10-27 1997-10-28 1997-10-29",
            ),
            (
                "FREQ=DAILY;INTERVAL=2;BYDAY=MO,FR;UNTIL=19970919T130000Z",
                "1997-09-01",
                "1997-09-01 1997-09-05 1997-09-15 1997-09-19",
            ),
            (
                "FREQ=MONTHLY;INTERVAL=2;COUNT=10;BYDAY=1SU,-1SU",
                "1997-09-07",
                "1997-09-07 1997-09-28 1997-11-02 1997-11-30 1998-01-04 1998-01-25 1998-03-01 \
                 1998-03-29 1998-05-03 1998-05-31",
            ),
            (
                "FREQ=MONTHLY;BYDAY=1MO,3MO;COUNT=4",
                "1997-09-01",
                "1997-09-01 1997-09-15 1997-10-06 1997-10-20",
            ),
            (
                "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=2,15",
                "1997-09-02",
                "1997-09-02 1997-09-15 1997-10-02 1997-10-15 1997-11-02 1997-11-15 1997-12-02 \
                 1997-12-15 1998-01-02 1998-01-15",
            ),
            (
                "FREQ=MONTHLY;COUNT=10;BYMONTHDAY=1,-1",
                "1997-09-30",
                "1997-09-30 1997-10-01 1997-10-31 1997-11-01 1997-11-30 1997-12-01 1997-12-31 \
                 1998-01-01 1998-01-31 1998-02-01",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=-3;COUNT=6",
                "1997-09-28",
                "1997-09-28 1997-10-29 1997-11-28 1997-12-29 1998-01-29 1998-02-26",
            ),
            // February, in a leap year and in others.
            (
                "FREQ=MONTHLY;INTERVAL=12;BYMONTHDAY=-1;COUNT=3",
                "2027-02-28",
                "2027-02-28 2028-02-29 2029-02-28",
            ),
            // 3.3.10: an invalid date is ignored and not counted.
            (
                "FREQ=MONTHLY;BYMONTHDAY=15,30;COUNT=5",
                "2007-01-15",
                "2007-01-15 2007-01-30 2007-02-15 2007-03-15 2007-03-30",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=-31;COUNT=4",
                "2027-01-01",
                "2027-01-01 2027-03-01 2027-05-01 2027-07-01",
            ),
        ] {
            let at = |date: &str| {
                NaiveDateTime::parse_from_str(&format!("{date} 09:00"), "%Y-%m-%d %H:%M")
                    .ok()
                    .and_then(|local| to_utc(new_york, local))
                    .unwrap()
            };
            let rule = RRule::parse(raw, new_york).unwrap();
            let start = at(start);
            let hour = Duration::hours(1);
            let end = start + Duration::days(1500);
            let expected: Vec<_> = expected.split_whitespace().map(at).collect();
            let found = rule.occurrences(start, hour, new_york, start, end, usize::MAX);
            assert_eq!(found, expected, "{raw}");
            let text = rule.to_rrule_string();
            assert_eq!(RRule::parse(&text, new_york).unwrap(), rule, "{raw}");
        }
    }

    #[test]
    fn a_late_period_of_a_long_weekly_series_equals_the_same_days_of_the_whole_series() {
        let start = local("2016-01-06 09:00"); // a Wednesday, not always one of the days
        let hour = Duration::hours(1);
        for text in [
            "FREQ=WEEKLY;BYDAY=MO,WE,FR",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU",
            "FREQ=WEEKLY;INTERVAL=3;BYDAY=SU",
            "FREQ=WEEKLY;BYDAY=MO,FR;UNTIL=20261028T090000Z",
            "FREQ=WEEKLY;BYDAY=MO;COUNT=565",
        ] {
            let rule = RRule::parse(text, TZ).unwrap();
            let read = |from, to| rule.occurrences(start, hour, TZ, from, to, usize::MAX);
            let whole = read(start, local("2026-12-01 00:00"));
            // 60 days around the change to winter time, one day at a time.
            for day in 0..60 {
                let from = local("2026-10-01 00:00") + Duration::days(day);
                let to = from + Duration::days(1);
                let expected: Vec<_> = whole
                    .iter()
                    .copied()
                    .filter(|s| *s < to && *s + hour > from)
                    .collect();
                assert_eq!(read(from, to), expected, "{text}, {from}");
            }
        }
    }

    #[test]
    fn weekly_byday_occurrences_in_range_with_count() {
        let r = RRule::parse("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=5", TZ).unwrap();
        let start = local("2026-11-30 08:15"); // Monday
        let occ = r.occurrences(
            start,
            Duration::minutes(45),
            TZ,
            local("2026-11-01 00:00"),
            local("2027-01-01 00:00"),
            100,
        );
        let got: Vec<String> = occ.into_iter().map(fmt).collect();
        assert_eq!(
            got,
            [
                "2026-11-30 08:15 Mon",
                "2026-12-02 08:15 Wed",
                "2026-12-07 08:15 Mon",
                "2026-12-09 08:15 Wed",
                "2026-12-14 08:15 Mon"
            ]
        );
    }

    #[test]
    fn daily_occurrences_window_and_until() {
        let r = RRule::parse("FREQ=DAILY;UNTIL=20261205", TZ).unwrap();
        let start = local("2026-11-01 18:00");
        let occ = r.occurrences(
            start,
            Duration::hours(1),
            TZ,
            local("2026-12-03 00:00"),
            local("2026-12-31 00:00"),
            100,
        );
        let got: Vec<String> = occ.into_iter().map(fmt).collect();
        assert_eq!(
            got,
            [
                "2026-12-03 18:00 Thu",
                "2026-12-04 18:00 Fri",
                "2026-12-05 18:00 Sat"
            ]
        );
    }

    #[test]
    fn monthly_occurrences_skip_months_without_the_day() {
        let r = RRule::parse("FREQ=MONTHLY", TZ).unwrap();
        let occ = r.occurrences(
            local("2027-01-31 10:00"),
            Duration::hours(1),
            TZ,
            local("2027-01-01 00:00"),
            local("2027-06-01 00:00"),
            10,
        );
        let got: Vec<String> = occ.into_iter().map(fmt).collect();
        assert_eq!(
            got,
            [
                "2027-01-31 10:00 Sun",
                "2027-03-31 10:00 Wed",
                "2027-05-31 10:00 Mon"
            ]
        );
    }

    #[test]
    fn ongoing_occurrence_overlapping_range_start_is_included() {
        let r = RRule::parse("FREQ=DAILY", TZ).unwrap();
        let occ = r.occurrences(
            local("2026-12-01 23:00"),
            Duration::hours(2),
            TZ,
            local("2026-12-02 00:30"),
            local("2026-12-02 23:30"),
            10,
        );
        let got: Vec<String> = occ.into_iter().map(fmt).collect();
        assert_eq!(got, ["2026-12-01 23:00 Tue", "2026-12-02 23:00 Wed"]);
    }

    /// The definition, with no shortcut: every date from the first one, then the window.
    fn plain_walk(
        rule: &RRule,
        start: DateTime<Utc>,
        tz: Tz,
        end: DateTime<Utc>,
    ) -> Vec<DateTime<Utc>> {
        let first = start.with_timezone(&tz).naive_local();
        let mut dates = vec![first];
        let mut day = first;
        while day.and_utc() < end + Duration::days(2) {
            let monday = |d: NaiveDateTime| {
                d.date() - Duration::days(d.weekday().num_days_from_monday() as i64)
            };
            day += Duration::days(1);
            let interval = rule.interval as i64;
            let days = (day - first).num_days();
            let months = (day.year() - first.year()) as i64 * 12 + day.month() as i64
                - rule.month.unwrap_or(first.month()) as i64;
            let hit = match rule.freq {
                Freq::Daily => {
                    days % interval == 0
                        && (rule.byday.is_empty() || rule.byday.contains(&day.weekday()))
                }
                Freq::Weekly if rule.byday.is_empty() => days % (7 * interval) == 0,
                Freq::Weekly => {
                    (monday(day) - monday(first)).num_days() / 7 % interval == 0
                        && rule.byday.contains(&day.weekday())
                }
                Freq::Monthly => {
                    months % (interval * if rule.yearly { 12 } else { 1 }) == 0
                        && match (&rule.nth, &rule.month_day) {
                            (Some(nth), _) => nth.iter().any(|(n, w)| {
                                day.weekday() == *w
                                    && match n {
                                        -1 => (day + Duration::days(7)).month() != day.month(),
                                        n => (day.day() as i8 - 1) / 7 + 1 == *n,
                                    }
                            }),
                            (None, Some(list)) => list.iter().any(|n| match n {
                                1.. => day.day() == *n as u32,
                                // -1 is the day before the 1st of the next month.
                                n => {
                                    let after = day - Duration::days(i64::from(*n));
                                    after.day() == 1 && after.month() != day.month()
                                }
                            }),
                            (None, None) => day.day() == first.day(),
                        }
                }
            };
            if hit {
                dates.push(day);
            }
        }
        dates
            .into_iter()
            .filter_map(|d| to_utc(tz, d))
            .take_while(|d| rule.until.is_none_or(|u| *d <= u))
            .take(rule.count.unwrap_or(u32::MAX) as usize)
            .collect()
    }

    fn assert_same_as_plain_walk(tz: Tz, starts: &[&str], windows: &[(&str, i64)]) {
        let at = |s: &str| {
            to_utc(
                tz,
                NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap(),
            )
            .unwrap()
        };
        let bases = [
            "FREQ=DAILY",
            "FREQ=DAILY;INTERVAL=3",
            "FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR",
            "FREQ=DAILY;INTERVAL=2;BYDAY=SU",
            "FREQ=WEEKLY",
            "FREQ=WEEKLY;INTERVAL=2",
            "FREQ=WEEKLY;BYDAY=MO,WE",
            "FREQ=WEEKLY;INTERVAL=3;BYDAY=SU",
            "FREQ=MONTHLY",
            "FREQ=MONTHLY;INTERVAL=5",
            "FREQ=MONTHLY;BYMONTHDAY=31",
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=31,-1,-30,15",
            "FREQ=MONTHLY;BYDAY=5FR",
            "FREQ=MONTHLY;BYDAY=-1SU,5SU,1MO",
            "FREQ=MONTHLY;INTERVAL=2;BYDAY=-1FR",
            "FREQ=YEARLY",
            "FREQ=YEARLY;INTERVAL=3",
            "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
            "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
            "FREQ=YEARLY;INTERVAL=2;BYMONTH=10;BYDAY=5SU",
        ];
        let limits = [
            "",
            ";COUNT=1",
            ";COUNT=7",
            ";COUNT=1000",
            ";UNTIL=20180325T003000Z",
            ";UNTIL=20201025",
        ];
        for start in starts.iter().map(|s| at(s)) {
            for text in bases
                .iter()
                .flat_map(|b| limits.iter().map(move |l| format!("{b}{l}")))
            {
                let rule = RRule::parse(&text, tz).unwrap();
                let whole = plain_walk(&rule, start, tz, at("2021-02-01 00:00"));
                for (from, days) in windows {
                    for day in 0..*days {
                        let from = at(from) + Duration::days(day);
                        // An hour, a stay over several days, one longer than a month.
                        for hours in [1, 80, 1000] {
                            let duration = Duration::hours(hours);
                            for (width, max) in [(1, usize::MAX), (45, 2)] {
                                let to = from + Duration::days(width);
                                let expected: Vec<_> = whole
                                    .iter()
                                    .copied()
                                    .filter(|s| *s < to && *s + duration > from)
                                    .take(max)
                                    .collect();
                                assert_eq!(
                                    rule.occurrences(start, duration, tz, from, to, max),
                                    expected,
                                    "{tz} {text} start {start} from {from} +{width} d, {hours} h"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 02:30 does not exist on the last Sunday of March and happens twice in October.
    const STARTS: [&str; 5] = [
        "2016-01-31 02:30",
        "2016-02-29 02:30",
        "2016-03-25 23:30",
        "2017-08-30 09:00",
        "2019-10-27 02:30",
    ];

    #[test]
    fn occurrences_equal_a_plain_walk_around_spring_changes() {
        let windows = [("2018-03-22 00:00", 6), ("2020-02-27 00:00", 6)];
        assert_same_as_plain_walk(TZ, &STARTS, &windows);
    }

    #[test]
    fn occurrences_equal_a_plain_walk_around_autumn_changes() {
        let windows = [("2016-01-28 00:00", 5), ("2020-10-22 00:00", 11)];
        assert_same_as_plain_walk(TZ, &STARTS, &windows);
    }

    #[test]
    fn occurrences_equal_a_plain_walk_where_the_clock_drops_a_date() {
        // Troll jumps two hours each spring, Samoa had no 30 December 2011.
        let windows = [("2018-03-22 00:00", 6), ("2020-10-28 00:00", 4)];
        assert_same_as_plain_walk(
            chrono_tz::Antarctica::Troll,
            &["2016-01-31 01:30", "2017-12-31 01:30"],
            &windows,
        );
        assert_same_as_plain_walk(
            chrono_tz::Pacific::Apia,
            &["2011-11-30 10:00", "2010-01-01 10:00"],
            &[("2011-12-28 00:00", 5), ("2012-09-24 00:00", 5)],
        );
    }

    /// `cargo test --release -p helvyx-core --lib -- --ignored --nocapture occurrences_benchmark`
    #[test]
    #[ignore = "benchmark, run by hand in a release build"]
    fn occurrences_benchmark() {
        let (from, to) = (local("2026-12-01 00:00"), local("2027-01-01 00:00"));
        for (text, first_year, years) in [
            ("FREQ=DAILY", 2011, 1),
            ("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR", 2011, 1),
            ("FREQ=MONTHLY", 2011, 1),
            ("FREQ=MONTHLY;BYMONTHDAY=1,-1", 2011, 1),
            ("FREQ=MONTHLY", 2006, 10),
            ("FREQ=MONTHLY;BYDAY=-1FR", 2006, 10),
            ("FREQ=YEARLY", 2006, 10),
            ("FREQ=DAILY;COUNT=1000", 2006, 10),
            ("FREQ=DAILY;COUNT=1000", 2024, 1),
            ("FREQ=WEEKLY;COUNT=1000", 2008, 10),
            ("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=30", 2016, 10),
            ("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=1000", 2016, 10),
            ("FREQ=MONTHLY;COUNT=1000", 2006, 10),
        ] {
            let rule = RRule::parse(text, TZ).unwrap();
            let starts: Vec<_> = (0..10_000)
                .map(|i| {
                    local(&format!("{first_year}-01-01 09:00")) + Duration::days(i % (365 * years))
                })
                .collect();
            let clock = std::time::Instant::now();
            let found: usize = starts
                .iter()
                .map(|s| {
                    rule.occurrences(*s, Duration::hours(1), TZ, from, to, 500)
                        .len()
                })
                .sum();
            let ms = clock.elapsed().as_secs_f64() * 1000.0;
            println!("{ms:9.3} ms  {found:6} found  10000 x {text} from {first_year}");
        }
    }
}

/// Deleted occurrences of a series, as stored in `events.exdates` (`events.rdates`: the extra ones,
/// instants only): RFC3339 instants, plus `YYYY-MM-DD` for an EXDATE given as a date.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Excluded {
    pub instants: Vec<DateTime<Utc>>,
    pub days: Vec<NaiveDate>,
}

pub fn parse_exdates(json: Option<&str>) -> Excluded {
    let mut out = Excluded::default();
    let Some(list) = json.and_then(|j| serde_json::from_str::<Vec<String>>(j).ok()) else {
        return out;
    };
    for s in list {
        if let Ok(at) = DateTime::parse_from_rfc3339(&s) {
            out.instants.push(at.with_timezone(&Utc));
        } else if let Ok(day) = NaiveDate::parse_from_str(&s, "%Y-%m-%d") {
            out.days.push(day);
        }
    }
    out
}

/// Is the occurrence starting at `occ` deleted? A date-only EXDATE deletes
/// every occurrence of its local day; an all-day series compares days only.
/// `tz`: the zone of the series, as for `occurrences`.
pub fn is_excluded(occ: DateTime<Utc>, all_day: bool, ex: &Excluded, tz: Tz) -> bool {
    let day = occ.with_timezone(&tz).date_naive();
    if all_day {
        ex.days.contains(&day)
            || ex
                .instants
                .iter()
                .any(|x| x.with_timezone(&tz).date_naive() == day)
    } else {
        ex.instants.contains(&occ) || ex.days.contains(&day)
    }
}

#[cfg(test)]
mod exdate_tests {
    use super::*;

    #[test]
    fn date_only_exdate_excludes_the_whole_local_day_of_a_timed_series() {
        let tz = chrono_tz::Europe::Zurich;
        let ex = parse_exdates(Some(r#"["2026-12-07","2026-12-14T07:00:00Z"]"#));
        let at = |h: u32, d: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        assert!(is_excluded(at(7, 7), false, &ex, tz), "the whole day goes");
        assert!(is_excluded(at(16, 7), false, &ex, tz));
        assert!(!is_excluded(at(7, 8), false, &ex, tz));
        assert!(
            is_excluded(at(7, 14), false, &ex, tz),
            "instant match still works"
        );
        assert!(!is_excluded(at(8, 14), false, &ex, tz));
    }
}
