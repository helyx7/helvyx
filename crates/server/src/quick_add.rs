//! Quick add: one line of French text becomes a task or an event (`POST /api/quick-add`).
//! The parser is pure (fixed `now` in tests); the handler hands the result to the
//! existing task and event creation, so validation and storage stay in one place.

use crate::events::{self, EventCreate};
use crate::tasks::{self, TaskCreate};
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc, Weekday,
};
use chrono_tz::Tz;
use helvyx_core::recurrence::{Freq, RRule, RecurFrom, Recurrence, to_utc};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Task,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    /// A whole day (task due date).
    Day(NaiveDate),
    /// A local date and time.
    At(NaiveDateTime),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Quick {
    pub kind: Kind,
    pub title: String,
    /// Task: due date or time. Event: start.
    pub when: Option<When>,
    /// Event only: local end time.
    pub end: Option<NaiveDateTime>,
    pub tags: Vec<String>,
    /// 0..=3, as tasks store it. "!" and "urgent" give 3.
    pub priority: i64,
    /// Task only: "tous les lundis", "chaque jour", "le 1er du mois"… (the task's `recurrence`).
    pub recurrence: Option<Recurrence>,
    /// A date that does not exist, as typed ("31 février"). Then nothing is dated or repeated.
    pub impossible: Option<String>,
}

impl Quick {
    /// What the user must know, in French.
    fn warning(&self) -> Option<String> {
        let date = self.impossible.as_ref()?;
        Some(format!("« {date} » n’existe pas"))
    }
}

/// A token: the original text, and its lowercase, accent-free form for matching.
struct Tok<'a> {
    orig: &'a str,
    n: String,
}

enum Piece {
    Day(NaiveDate),
    Time(NaiveTime),
    Range(NaiveTime, NaiveTime),
    Tag(String),
    Urgent,
    /// A repeat rule, and the first date it implies when the line gives none.
    Repeat(Recurrence, Option<NaiveDate>),
}

/// Parse one line of French. Times are local to `tz`; a time with no date goes to
/// today, or tomorrow when it has already passed. A time range makes an event.
pub fn parse_quick_add(text: &str, now: DateTime<Utc>, tz: Tz) -> Quick {
    let local_now = now.with_timezone(&tz).naive_local();
    let today = local_now.date();
    let toks: Vec<Tok> = text
        .split_whitespace()
        .map(|orig| Tok {
            orig,
            n: normalize(orig),
        })
        .collect();

    // A day that does not exist never becomes another one: the words stay in the title, without
    // date, hour or repeat, and the answer says so. Tags and priority are still read.
    let impossible = (0..toks.len()).find_map(|i| match date_at(&toks, i, today) {
        Some((used, None)) => Some(join(&toks[i..i + used])),
        _ => None,
    });

    let mut kept: Vec<&str> = Vec::new();
    let mut day: Option<NaiveDate> = None;
    let mut start: Option<NaiveTime> = None;
    let mut end: Option<NaiveTime> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut priority = 0;
    let mut repeat: Option<Recurrence> = None;
    let mut repeat_start: Option<NaiveDate> = None;

    let mut i = 0;
    while i < toks.len() {
        let found = piece_at(&toks, i, today)
            .or_else(|| filler_at(&toks, i, today))
            .filter(|(_, piece)| {
                impossible.is_none() || matches!(piece, Piece::Tag(_) | Piece::Urgent)
            });
        let Some((used, piece)) = found else {
            kept.push(toks[i].orig);
            i += 1;
            continue;
        };
        match piece {
            Piece::Day(d) => {
                day.get_or_insert(d);
            }
            Piece::Time(t) => {
                start.get_or_insert(t);
            }
            Piece::Range(a, b) => {
                start = Some(a);
                // "22h-2h" is overnight (an evening start); "14h-13h" stays a plain task, as before.
                end = (b > a || (b < a && a.hour() >= 18)).then_some(b);
            }
            Piece::Tag(t) => tags.push(t),
            Piece::Urgent => priority = 3,
            Piece::Repeat(rule, start) => {
                repeat.get_or_insert(rule);
                repeat_start = repeat_start.or(start);
            }
        }
        i += used;
    }

    let title = kept.join(" ");
    // A repeat without a date starts on its first occurrence (next matching day), or today.
    let explicit_day = day.is_some();
    let day = day
        .or(repeat_start)
        .or_else(|| repeat.as_ref().map(|_| today));
    let date = match (day, start) {
        // A repeat whose first occurrence is today but whose time has passed starts at the next one.
        (Some(d), Some(s)) if !explicit_day && d.and_time(s) < local_now => match &repeat {
            Some(rule) => repeat_step(rule, d),
            None => d + Duration::days(1),
        },
        (Some(d), _) => d,
        // A bare time that has already passed means the next occurrence.
        (None, Some(s)) if today.and_time(s) < local_now => today + Duration::days(1),
        _ => today,
    };
    match (start, end) {
        (Some(s), Some(e)) => Quick {
            kind: Kind::Event,
            title,
            when: Some(When::At(date.and_time(s))),
            end: Some(if e > s {
                date.and_time(e)
            } else {
                date.and_time(e) + Duration::days(1)
            }),
            tags,
            priority,
            recurrence: repeat.clone(),
            impossible,
        },
        (Some(s), None) => Quick {
            kind: Kind::Task,
            title,
            when: Some(When::At(date.and_time(s))),
            end: None,
            tags,
            priority,
            recurrence: repeat.clone(),
            impossible,
        },
        (None, _) => Quick {
            kind: Kind::Task,
            title,
            when: day.map(When::Day),
            end: None,
            tags,
            priority,
            recurrence: repeat,
            impossible,
        },
    }
}

/// The words as typed, without the punctuation that ends them.
fn join(toks: &[Tok]) -> String {
    let words: Vec<&str> = toks.iter().map(|t| t.orig).collect();
    let text = words.join(" ");
    text.trim_end_matches([',', ';', ':', '?', '.', '!'])
        .to_string()
}

/// The next occurrence after `from` (used when today's time has already passed).
fn repeat_step(rule: &Recurrence, from: NaiveDate) -> NaiveDate {
    let n = i64::from(rule.interval.max(1));
    match rule.freq {
        Freq::Daily => from + Duration::days(n),
        Freq::Weekly if rule.weekdays.is_empty() => from + Duration::weeks(n),
        Freq::Weekly => (1..=7)
            .map(|k| from + Duration::days(k))
            .find(|d| {
                rule.weekdays
                    .contains(&(d.weekday().number_from_monday() as u8))
            })
            .unwrap_or(from + Duration::days(7)),
        Freq::Monthly => rule
            .month_day
            .map(|md| month_day_clamped(u32::from(md), from + Duration::days(1)))
            .unwrap_or(from + Duration::days(1)),
    }
}

/// An event's RRULE from a repeat. Refuses what the calendar cannot expand, in French.
fn event_rrule(rule: &Recurrence, start: NaiveDate) -> Result<String, String> {
    let start_iso = start.weekday().number_from_monday() as u8;
    if !rule.weekdays.is_empty() && !rule.weekdays.contains(&start_iso) {
        return Err(
            "la répétition ne tombe pas le premier jour : choisis une date d'un des jours répétés"
                .into(),
        );
    }
    if let Some(md) = rule.month_day.filter(|md| start.day() != u32::from(*md)) {
        return Err(format!(
            "répétition mensuelle : la date doit être le {md} du mois"
        ));
    }
    let rrule = RRule {
        freq: rule.freq,
        interval: rule.interval,
        byday: rule.weekdays.iter().map(|d| weekday_from_iso(*d)).collect(),
        yearly: false,
        nth: None,
        month_day: None,
        month: None,
        count: None,
        until: None,
    };
    Ok(rrule.to_rrule_string())
}

/// Lowercase, accents folded, trailing sentence punctuation dropped.
fn normalize(token: &str) -> String {
    let folded: String = token
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c)) // accents typed as separate characters
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' => 'a',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'û' | 'ù' | 'ü' => 'u',
            'ç' => 'c',
            '’' => '\'',
            c => c,
        })
        .collect();
    folded
        .trim_end_matches([',', ';', ':', '?', '.'])
        .to_string()
}

/// A piece starting at token `i`: how many tokens it uses, and what it means.
fn piece_at(toks: &[Tok], i: usize, today: NaiveDate) -> Option<(usize, Piece)> {
    let t = toks.get(i)?;
    let n = t.n.as_str();

    // "!" and "urgent" (also "urgent!", "!!").
    if n.trim_end_matches('!') == "urgent" || (!n.is_empty() && n.chars().all(|c| c == '!')) {
        return Some((1, Piece::Urgent));
    }
    if let Some(tag) = tag_of(t.orig) {
        return Some((1, Piece::Tag(tag)));
    }
    if let Some(found) = repeat_at(toks, i, today) {
        return Some(found);
    }
    // "14h-16h" in one token.
    if let Some((a, b)) = split_range(n) {
        return Some((1, Piece::Range(a, b)));
    }
    if let Some((used, a)) = time_at(toks, i) {
        // "14h - 16h", "14h à 16h", "14:00-16:00" spaced out.
        let sep_ok = toks
            .get(i + used)
            .is_some_and(|sep| matches!(sep.n.as_str(), "-" | "–" | "a"));
        if let (true, Some((more, b))) = (sep_ok, time_at(toks, i + used + 1)) {
            return Some((used + 1 + more, Piece::Range(a, b)));
        }
        return Some((used, Piece::Time(a)));
    }

    match n {
        "aujourd'hui" | "aujourdhui" => return Some((1, Piece::Day(today))),
        "demain" => return Some((1, Piece::Day(today + Duration::days(1)))),
        "apres-demain" | "apresdemain" => return Some((1, Piece::Day(today + Duration::days(2)))),
        _ => {}
    }
    if let Some(wd) = weekday_of(n) {
        // Bare weekday: the next one, today included. "... prochain": never today.
        let mut days = (wd.num_days_from_monday() as i64
            - today.weekday().num_days_from_monday() as i64)
            .rem_euclid(7);
        let next = toks
            .get(i + 1)
            .is_some_and(|x| matches!(x.n.as_str(), "prochain" | "prochaine"));
        if next {
            if days == 0 {
                days = 7;
            }
            return Some((2, Piece::Day(today + Duration::days(days))));
        }
        return Some((1, Piece::Day(today + Duration::days(days))));
    }
    let (used, date) = date_at(toks, i, today)?;
    date.map(|d| (used, Piece::Day(d)))
}

/// "18.12", "18/12/2027", "18 décembre", "1er mars 2027" at token `i`: how many tokens it uses,
/// and the date, `None` when that day does not exist. `None` outside: not written as a date.
fn date_at(toks: &[Tok], i: usize, today: NaiveDate) -> Option<(usize, Option<NaiveDate>)> {
    let n = toks[i].n.as_str();
    if let Some((day_no, month, year)) = numeric_date(n) {
        return Some((1, full_date(day_no, month, year, today)));
    }
    let day_no = ordinal(n).filter(|d| *d < 100)?;
    let month = month_of(&toks.get(i + 1)?.n)?;
    // #105: two digits are a year only when nothing but times, tags, priority or the end follows:
    // "3 mars 14 personnes" and "3 mars 14 h" keep their 14.
    let year = toks
        .get(i + 2)
        .filter(|y| y.n.len() == 4 || (time_at(toks, i + 2).is_none() && only_extras(toks, i + 3)))
        .and_then(|y| year_of(&y.n));
    let used = if year.is_some() { 3 } else { 2 };
    Some((used, full_date(day_no, month, year, today)))
}

/// Whether from token `i` on there are only times (with their filler words), tags and priority.
fn only_extras(toks: &[Tok], mut i: usize) -> bool {
    while let Some(t) = toks.get(i) {
        let n = t.n.as_str();
        if let Some((used, _)) = time_at(toks, i) {
            i += used;
            continue;
        }
        let extra = split_range(n).is_some()
            || matches!(n, "a" | "de" | "vers" | "-" | "–" | "!1" | "!2" | "!3")
            || tag_of(t.orig).is_some()
            || n.trim_end_matches('!') == "urgent"
            || (!n.is_empty() && n.chars().all(|c| c == '!'));
        if !extra {
            return false;
        }
        i += 1;
    }
    true
}

/// A filler word ("le", "de", "vers", "à") just before a date or time is dropped with it.
/// "le 18" alone is the 18th of this month, or of next month when that day has passed.
fn filler_at(toks: &[Tok], i: usize, today: NaiveDate) -> Option<(usize, Piece)> {
    let word = toks[i].n.as_str();
    if !matches!(word, "le" | "de" | "vers" | "a") {
        return None;
    }
    if let Some((used, piece)) = piece_at(toks, i + 1, today) {
        return Some((used + 1, piece));
    }
    // "le 5 de ce mois" is one date.
    let w = |k: usize| toks.get(i + k).map(|t| t.n.as_str());
    if word == "le" && (w(2), w(3), w(4)) == (Some("de"), Some("ce"), Some("mois")) {
        let day_no = ordinal(w(1)?).filter(|d| (1..=31).contains(d))?;
        return day_of_month(day_no, today).map(|d| (5, Piece::Day(d)));
    }
    // "le 12 du mois dernier" keeps all its words.
    if word == "le" && of_month(toks, i + 2).is_none() {
        let day_no = toks
            .get(i + 1)
            .and_then(|x| num(&x.n))
            .filter(|d| (1..=31).contains(d))?;
        return day_of_month(day_no, today).map(|d| (2, Piece::Day(d)));
    }
    None
}

/// "du mois" or "de chaque mois" at token `i`: how many tokens.
fn of_month(toks: &[Tok], i: usize) -> Option<usize> {
    let w = |k: usize| toks.get(i + k).map(|t| t.n.as_str());
    match (w(0), w(1), w(2)) {
        (Some("du"), Some("mois"), _) => Some(2),
        (Some("de"), Some("chaque"), Some("mois")) => Some(3),
        _ => None,
    }
}

/// Whether the words at token `i`, after "du mois", say which month: then nothing repeats.
fn other_month(toks: &[Tok], i: usize) -> bool {
    let w = |k: usize| toks.get(i + k).map(|t| t.n.as_str());
    match w(0) {
        Some("dernier" | "prochain") => true,
        Some("de") => w(1).and_then(month_of).is_some(),
        Some(word) => word.strip_prefix("d'").and_then(month_of).is_some(),
        None => false,
    }
}

/// Repeats: "tous les lundis", "chaque jour", "toutes les 2 semaines", "chaque mois",
/// "le 1er du mois", "du lundi au vendredi". Same rules as the browser quick add.
fn repeat_at(toks: &[Tok], i: usize, today: NaiveDate) -> Option<(usize, Piece)> {
    let w = |k: usize| toks.get(i + k).map(|t| t.n.as_str());
    // "le 12 du mois", "1er du mois", "14 h 12 du mois". Not "Top 10 du mois", and never
    // "du mois dernier", "du mois prochain", "du mois de mars".
    let after_hour = i > 0
        && ((0..i).any(|j| time_at(toks, j).is_some_and(|(used, _)| j + used == i))
            || split_range(&toks[i - 1].n).is_some());
    let le = usize::from(w(0) == Some("le"));
    if let Some((day_no, words)) = w(le)
        .and_then(ordinal)
        .zip(of_month(toks, i + le + 1))
        .filter(|(_, words)| {
            // "de chaque mois" says it repeats by itself; "du mois" needs a sign.
            (*words == 3 || le == 1 || w(0) == Some("1er") || after_hour)
                && !other_month(toks, i + le + 1 + words)
        })
    {
        let used = le + 1 + words;
        if !(1..=31).contains(&day_no) {
            return None;
        }
        let start = month_day_clamped(day_no, today);
        return Some((
            used,
            Piece::Repeat(
                rule(Freq::Monthly, 1, vec![], Some(day_no as u8)),
                Some(start),
            ),
        ));
    }
    // "du lundi au vendredi".
    if w(0) == Some("du") && w(2) == Some("au") {
        let a = iso_day(w(1)?)?;
        let b = iso_day(w(3)?)?;
        if a > b {
            return None;
        }
        let days: Vec<u8> = (a..=b).collect();
        let start = next_weekday(weekday_from_iso(a), today);
        return Some((
            4,
            Piece::Repeat(rule(Freq::Weekly, 1, days, None), Some(start)),
        ));
    }
    // "tous les …" / "toutes les …" / "chaque …".
    let lead = match (w(0), w(1)) {
        (Some("tous" | "toutes"), Some("les")) => 2,
        (Some("chaque"), _) => 1,
        _ => return None,
    };
    // "12 de chaque mois" without « le » is not « chaque mois » either.
    let numbered = i >= 2 && toks[i - 1].n == "de" && ordinal(&toks[i - 2].n).is_some();
    if numbered && w(lead) == Some("mois") {
        return None;
    }
    let x = w(lead)?;
    // "tous les 2 mois", "toutes les 2 semaines".
    if let Some(n) = num(x).filter(|n| (1..=365).contains(n)) {
        let freq = unit_freq(w(lead + 1)?)?;
        return Some((lead + 2, Piece::Repeat(rule(freq, n, vec![], None), None)));
    }
    if let Some(freq) = unit_freq(x) {
        if freq == Freq::Daily {
            // "jours de la semaine", "jours de semaine", "jours ouvrés": Monday to Friday.
            let used = match (w(lead + 1), w(lead + 2), w(lead + 3)) {
                (Some("de"), Some("la"), Some("semaine")) => Some(4),
                (Some("de"), Some("semaine"), _) => Some(3),
                (Some("ouvres" | "ouvrables"), _, _) => Some(2),
                _ => None,
            };
            if let Some(used) = used {
                let days: Vec<u8> = (1..=5).collect();
                let start = next_weekday(Weekday::Mon, today);
                return Some((
                    lead + used,
                    Piece::Repeat(rule(Freq::Weekly, 1, days, None), Some(start)),
                ));
            }
        }
        return Some((lead + 1, Piece::Repeat(rule(freq, 1, vec![], None), None)));
    }
    // "tous les lundis", "chaque mardi".
    let iso = iso_day(x)?;
    let start = next_weekday(weekday_from_iso(iso), today);
    Some((
        lead + 1,
        Piece::Repeat(rule(Freq::Weekly, 1, vec![iso], None), Some(start)),
    ))
}

fn rule(freq: Freq, interval: u32, weekdays: Vec<u8>, month_day: Option<u8>) -> Recurrence {
    Recurrence {
        freq,
        interval,
        weekdays,
        until: None,
        month_day,
        from: RecurFrom::Due,
    }
}

fn unit_freq(word: &str) -> Option<Freq> {
    Some(match word {
        "jour" | "jours" => Freq::Daily,
        "semaine" | "semaines" => Freq::Weekly,
        "mois" => Freq::Monthly,
        _ => return None,
    })
}

/// ISO weekday number (lundi = 1 … dimanche = 7), singular or plural ("lundis").
fn iso_day(word: &str) -> Option<u8> {
    let w = word.strip_suffix('s').unwrap_or(word);
    weekday_of(w).map(|wd| wd.number_from_monday() as u8)
}

fn weekday_from_iso(n: u8) -> Weekday {
    match n {
        1 => Weekday::Mon,
        2 => Weekday::Tue,
        3 => Weekday::Wed,
        4 => Weekday::Thu,
        5 => Weekday::Fri,
        6 => Weekday::Sat,
        _ => Weekday::Sun,
    }
}

/// The next such weekday, today included.
fn next_weekday(wd: Weekday, today: NaiveDate) -> NaiveDate {
    let days = (wd.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64)
        .rem_euclid(7);
    today + Duration::days(days)
}

/// "1er", "2e", "31" -> the day number.
fn ordinal(word: &str) -> Option<u32> {
    let digits = word
        .strip_suffix("er")
        .or_else(|| word.strip_suffix("eme"))
        .or_else(|| word.strip_suffix('e'))
        .unwrap_or(word);
    num(digits)
}

fn tag_of(orig: &str) -> Option<String> {
    let rest = orig
        .strip_prefix('#')?
        .trim_end_matches([',', ';', ':', '.', '!', '?']);
    let ok = !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    ok.then(|| rest.to_string())
}

fn split_range(n: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (a, b) = n.split_once(['-', '–'])?;
    Some((parse_time(a)?, parse_time(b)?))
}

/// A time at token `i`, also spaced out like on the page ("14 h", "14 h 30", "14h 30"):
/// how many tokens it uses, and the time.
fn time_at(toks: &[Tok], i: usize) -> Option<(usize, NaiveTime)> {
    let mut text = toks.get(i)?.n.clone();
    let mut used = 1;
    let next = |used: usize| toks.get(i + used).map(|t| t.n.as_str());
    if num(&text).is_some() {
        let h = next(used).filter(|h| h.starts_with('h'))?;
        text.push_str(h);
        used += 1;
    }
    if text.ends_with('h')
        && parse_time(&text).is_some()
        && let Some(m) = next(used).filter(|m| m.len() == 2 && num(m).is_some_and(|m| m < 60))
        // In "8h 12 mars" and "14 h 12 du mois" the 12 is a day, never minutes.
        && next(used + 1).and_then(month_of).is_none()
        && of_month(toks, i + used + 1).is_none()
    {
        text.push_str(m);
        used += 1;
    }
    parse_time(&text).map(|t| (used, t))
}

/// "14h", "14h30", "14:30". Hours 0–23, minutes 0–59.
fn parse_time(n: &str) -> Option<NaiveTime> {
    let (h, m) = if let Some((h, m)) = n.split_once(':') {
        (num(h)?, num(m)?)
    } else {
        let (h, m) = n.split_once('h')?;
        (num(h)?, if m.is_empty() { 0 } else { num(m)? })
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// "18.12", "18/12", "18/12/2027", "18.12.27": day, month, year. Numbers that cannot be a day and
/// a month ("10.50", "16/99") are not a date.
fn numeric_date(n: &str) -> Option<(u32, u32, Option<i32>)> {
    let parts: Vec<&str> = n.split(['/', '.']).collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let day_no = num(parts[0])?;
    let month = num(parts[1])?;
    let year = match parts.get(2) {
        None => None,
        Some(y) => Some(year_of(y)?),
    };
    ((1..=31).contains(&day_no) && (1..=12).contains(&month)).then_some((day_no, month, year))
}

fn year_of(s: &str) -> Option<i32> {
    match s.len() {
        2 => Some(2000 + num(s)? as i32),
        4 => Some(num(s)? as i32),
        _ => None,
    }
}

/// Without a year: this year or the next, whichever has that day and is not over.
fn full_date(day_no: u32, month: u32, year: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    match year {
        Some(y) => NaiveDate::from_ymd_opt(y, month, day_no),
        None => (today.year()..=today.year() + 1)
            .filter_map(|y| NaiveDate::from_ymd_opt(y, month, day_no))
            .find(|d| *d >= today),
    }
}

/// Day of the current month, or of next month when that day has passed.
/// A repeat's monthly day, on or after `from`: clamped to the last day of a short month (28 Feb),
/// the same rule as the task recurrence.
fn month_day_clamped(day_no: u32, from: NaiveDate) -> NaiveDate {
    let (mut y, mut m) = (from.year(), from.month());
    for _ in 0..2 {
        let last = days_in_month(y, m);
        let d = NaiveDate::from_ymd_opt(y, m, day_no.min(last));
        if let Some(d) = d.filter(|d| *d >= from) {
            return d;
        }
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    from
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map_or(28, |d| d.day())
}

/// A one-off "le 31": the next month that has that day (February has no 31st).
fn day_of_month(day_no: u32, today: NaiveDate) -> Option<NaiveDate> {
    let (mut y, mut m) = (today.year(), today.month());
    // This month, then up to 12 more: every day from 1 to 31 exists within a year.
    for _ in 0..=12 {
        if let Some(d) = NaiveDate::from_ymd_opt(y, m, day_no).filter(|d| *d >= today) {
            return Some(d);
        }
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    None
}

fn weekday_of(n: &str) -> Option<Weekday> {
    Some(match n {
        "lundi" => Weekday::Mon,
        "mardi" => Weekday::Tue,
        "mercredi" => Weekday::Wed,
        "jeudi" => Weekday::Thu,
        "vendredi" => Weekday::Fri,
        "samedi" => Weekday::Sat,
        "dimanche" => Weekday::Sun,
        _ => return None,
    })
}

fn month_of(n: &str) -> Option<u32> {
    Some(match n {
        "janvier" => 1,
        "fevrier" => 2,
        "mars" => 3,
        "avril" => 4,
        "mai" => 5,
        "juin" => 6,
        "juillet" => 7,
        "aout" => 8,
        "septembre" => 9,
        "octobre" => 10,
        "novembre" => 11,
        "decembre" => 12,
        _ => return None,
    })
}

/// Digits only, at most 4 of them.
fn num(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 4 || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

// ---------- handler ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickAddBody {
    text: String,
}

/// Longest accepted line, in characters. Checked before any parsing.
const MAX_TEXT_CHARS: usize = 400;

fn check_length(text: &str) -> Result<(), AppError> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(AppError::bad(format!(
            "texte trop long : {MAX_TEXT_CHARS} caractères maximum"
        )));
    }
    Ok(())
}

/// Returns `{"kind": "task", "task": …}` or `{"kind": "event", "event": …}`. A task whose text
/// holds an impossible date also has `"warning"`: the French sentence to show.
pub async fn create(
    State(state): State<AppState>,
    body: Result<Json<QuickAddBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let Json(req) =
        body.map_err(|e| AppError::bad(format!("requête invalide : {}", e.body_text())))?;
    let tz = state.notifier.timezone();
    check_length(&req.text)?;
    let parsed = parse_quick_add(&req.text, Utc::now(), tz);
    let warning = parsed.warning();
    match parsed.kind {
        Kind::Task => {
            let (due_at, due_date) = match parsed.when {
                Some(When::At(t)) => (Some(local_rfc3339(tz, t)?), None),
                Some(When::Day(d)) => (None, Some(d.format("%Y-%m-%d").to_string())),
                None => (None, None),
            };
            let body: TaskCreate = serde_json::from_value(json!({
                "title": parsed.title,
                "due_at": due_at,
                "due_date": due_date,
                "tags": parsed.tags,
                "priority": parsed.priority,
                "recurrence": parsed.recurrence,
            }))
            .map_err(|_| AppError::bad("texte invalide"))?;
            let (status, Json(task)) = tasks::create(State(state.clone()), Ok(Json(body))).await?;
            let mut answer = json!({ "kind": "task", "task": task });
            if let Some(warning) = warning {
                answer["warning"] = warning.into();
            }
            Ok((status, Json(answer)))
        }
        Kind::Event => {
            let Some(When::At(start)) = parsed.when else {
                return Err(AppError::bad("heure de début manquante"));
            };
            let rrule = match &parsed.recurrence {
                Some(rule) => Some(event_rrule(rule, start.date()).map_err(AppError::bad)?),
                None => None,
            };
            let body: EventCreate = serde_json::from_value(json!({
                "title": parsed.title,
                "start_at": local_rfc3339(tz, start)?,
                "end_at": parsed.end.map(|e| local_rfc3339(tz, e)).transpose()?,
                "rrule": rrule,
            }))
            .map_err(|_| AppError::bad("texte invalide"))?;
            let (status, Json(event)) =
                events::create(State(state.clone()), Ok(Json(body))).await?;
            Ok((status, Json(json!({ "kind": "event", "event": event }))))
        }
    }
}

fn local_rfc3339(tz: Tz, local: NaiveDateTime) -> Result<String, AppError> {
    let at = to_utc(tz, local).ok_or_else(|| AppError::bad("date invalide"))?;
    Ok(at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Zurich;

    // Monday 2026-12-14, 10:00 in Zurich.
    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-14T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn show(q: &Quick) -> String {
        let kind = match q.kind {
            Kind::Task => "task",
            Kind::Event => "event",
        };
        let when = match &q.when {
            None => "-".to_string(),
            Some(When::Day(d)) => d.to_string(),
            Some(When::At(t)) => t.format("%Y-%m-%d %H:%M").to_string(),
        };
        let end = q
            .end
            .map(|e| match &q.when {
                Some(When::At(s)) if s.date() != e.date() => {
                    format!(" -> {} (lendemain)", e.format("%H:%M"))
                }
                _ => format!(" -> {}", e.format("%H:%M")),
            })
            .unwrap_or_default();
        let tags = if q.tags.is_empty() {
            String::new()
        } else {
            format!(" #{}", q.tags.join(" #"))
        };
        let prio = if q.priority > 0 {
            format!(" p{}", q.priority)
        } else {
            String::new()
        };
        let rep = q
            .recurrence
            .as_ref()
            .map(|r| {
                format!(
                    " rep[{:?} x{} {:?} md {:?}]",
                    r.freq, r.interval, r.weekdays, r.month_day
                )
            })
            .unwrap_or_default();
        format!("{kind} | {} | {when}{end}{tags}{prio}{rep}", q.title)
    }

    #[test]
    fn table() {
        let cases: &[(&str, &str)] = &[
            ("Acheter du pain", "task | Acheter du pain | -"),
            (
                "Rendre le devoir demain",
                "task | Rendre le devoir | 2026-12-15",
            ),
            ("Réviser après-demain", "task | Réviser | 2026-12-16"),
            (
                "Mail au prof aujourd'hui",
                "task | Mail au prof | 2026-12-14",
            ),
            ("Dentiste lundi", "task | Dentiste | 2026-12-14"),
            ("Dentiste mardi", "task | Dentiste | 2026-12-15"),
            ("Dentiste lundi prochain", "task | Dentiste | 2026-12-21"),
            ("Revue vendredi prochain", "task | Revue | 2026-12-18"),
            ("Payer le 18", "task | Payer | 2026-12-18"),
            ("Payer le 3", "task | Payer | 2027-01-03"),
            ("Déclaration 18.12", "task | Déclaration | 2026-12-18"),
            ("Facture 18/12/2027", "task | Facture | 2027-12-18"),
            ("Remise 18 décembre", "task | Remise | 2026-12-18"),
            ("Remise le 18 janvier", "task | Remise | 2027-01-18"),
            ("Appel 14h", "task | Appel | 2026-12-14 14:00"),
            ("Appel demain 14:30", "task | Appel | 2026-12-15 14:30"),
            (
                "Cours demain 14h-16h",
                "event | Cours | 2026-12-15 14:00 -> 16:00",
            ),
            (
                "Labo de 14h à 16h",
                "event | Labo | 2026-12-14 14:00 -> 16:00",
            ),
            (
                "Sport 14h30-15h30 #sport",
                "event | Sport | 2026-12-14 14:30 -> 15:30 #sport",
            ),
            (
                "Réunion jeudi 9h - 10h",
                "event | Réunion | 2026-12-17 09:00 -> 10:00",
            ),
            (
                "Rapport urgent demain #cours #projet",
                "task | Rapport | 2026-12-15 #cours #projet p3",
            ),
            ("Appeler maman !", "task | Appeler maman | - p3"),
            ("Acheter 3 pains", "task | Acheter 3 pains | -"),
            ("Café 9h", "task | Café | 2026-12-15 09:00"),
            ("Cours 25.12 14h", "task | Cours | 2026-12-25 14:00"),
            ("Note le 20/12 8h30", "task | Note | 2026-12-20 08:30"),
            ("Lire le livre", "task | Lire le livre | -"),
            ("Sortie 31.02", "task | Sortie 31.02 | -"),
            (
                "Dîner 19h-21h30 vendredi",
                "event | Dîner | 2026-12-18 19:00 -> 21:30",
            ),
            ("Revue 14h-13h", "task | Revue | 2026-12-14 14:00"),
            (
                "Réunion à 14h #equipe",
                "task | Réunion | 2026-12-14 14:00 #equipe",
            ),
            // Repeats fill the task's recurrence (events: dropped, see parse_quick_add).
            (
                "Sport tous les lundis 14h",
                "task | Sport | 2026-12-14 14:00 rep[Weekly x1 [1] md None]",
            ),
            (
                "Rapport tous les mardis",
                "task | Rapport | 2026-12-15 rep[Weekly x1 [2] md None]",
            ),
            (
                "Lire chaque jour",
                "task | Lire | 2026-12-14 rep[Daily x1 [] md None]",
            ),
            (
                "Courses toutes les 2 semaines",
                "task | Courses | 2026-12-14 rep[Weekly x2 [] md None]",
            ),
            (
                "Revue chaque 3 mois",
                "task | Revue | 2026-12-14 rep[Monthly x3 [] md None]",
            ),
            (
                "Payer le 1er du mois",
                "task | Payer | 2027-01-01 rep[Monthly x1 [] md Some(1)]",
            ),
            (
                "Sortie le 31 de chaque mois",
                "task | Sortie | 2026-12-31 rep[Monthly x1 [] md Some(31)]",
            ),
            (
                "Stand du lundi au vendredi",
                "task | Stand | 2026-12-14 rep[Weekly x1 [1, 2, 3, 4, 5] md None]",
            ),
            (
                "Cours chaque jour de semaine",
                "task | Cours | 2026-12-14 rep[Weekly x1 [1, 2, 3, 4, 5] md None]",
            ),
            (
                "Sport tous les lundis 14h-15h",
                "event | Sport | 2026-12-14 14:00 -> 15:00 rep[Weekly x1 [1] md None]",
            ),
            (
                "Note toutes les 0 semaines",
                "task | Note toutes les 0 semaines | -",
            ),
            (
                "Veille 22h-2h",
                "event | Veille | 2026-12-14 22:00 -> 02:00 (lendemain)",
            ),
            ("Tâche #", "task | Tâche # | -"),
        ];
        for (input, expected) in cases {
            let got = show(&parse_quick_add(input, now(), TZ));
            assert_eq!(&got, expected, "input: {input}");
        }
        assert!(cases.len() >= 20);
    }

    /// Shared with the page's parser (`scripts/test-quick-add.mjs`): same input, same answer.
    #[test]
    fn dates_agree_with_the_page() {
        let late = DateTime::parse_from_rfc3339("2027-12-14T09:00:00Z").unwrap();
        let cases: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "Rendre dossier aujourd'hui 18h",
                "Rendre dossier",
                "2026-12-14 18:00",
                None,
            ),
            (
                "Rendre dossier aujourd’hui 18h",
                "Rendre dossier",
                "2026-12-14 18:00",
                None,
            ),
            (
                "Mail au prof aujourd’hui",
                "Mail au prof",
                "2026-12-14",
                None,
            ),
            (
                "L’exposé d’été 3 mars",
                "L’exposé d’été",
                "2027-03-03",
                None,
            ),
            ("Loyer 1er mars", "Loyer", "2027-03-01", None),
            ("Loyer le 1er mars", "Loyer", "2027-03-01", None),
            ("Loyer 1er mars 14h", "Loyer", "2027-03-01 14:00", None),
            ("Loyer 1 mars", "Loyer", "2027-03-01", None),
            ("Loyer 1er mars 2028", "Loyer", "2028-03-01", None),
            ("Remise 18 décembre", "Remise", "2026-12-18", None),
            ("Remise 18 décembre 2027", "Remise", "2027-12-18", None),
            (
                "Dossier le 31 février",
                "Dossier le 31 février",
                "-",
                Some("« 31 février » n’existe pas"),
            ),
            (
                "Dossier 31 février 14h",
                "Dossier 31 février 14h",
                "-",
                Some("« 31 février » n’existe pas"),
            ),
            (
                "Dossier 30 février 2028",
                "Dossier 30 février 2028",
                "-",
                Some("« 30 février 2028 » n’existe pas"),
            ),
            (
                "Dossier 31 avril #cours",
                "Dossier 31 avril",
                "-",
                Some("« 31 avril » n’existe pas"),
            ),
            (
                "Dossier 32 mars",
                "Dossier 32 mars",
                "-",
                Some("« 32 mars » n’existe pas"),
            ),
            (
                "Sortie 31.02",
                "Sortie 31.02",
                "-",
                Some("« 31.02 » n’existe pas"),
            ),
            (
                "Sortie 31/02/2027",
                "Sortie 31/02/2027",
                "-",
                Some("« 31/02/2027 » n’existe pas"),
            ),
            (
                "Dossier 29 février 2027",
                "Dossier 29 février 2027",
                "-",
                Some("« 29 février 2027 » n’existe pas"),
            ),
            ("Dossier 29 février 2028", "Dossier", "2028-02-29", None),
            (
                "Dossier 29 février",
                "Dossier 29 février",
                "-",
                Some("« 29 février » n’existe pas"),
            ),
            ("Acheter 10.50 de pain", "Acheter 10.50 de pain", "-", None),
            ("Écran 16/99", "Écran 16/99", "-", None),
            ("Révision 24h du Mans", "Révision 24h du Mans", "-", None),
            (
                "Révision 24h du Mans 3 mars",
                "Révision 24h du Mans",
                "2027-03-03",
                None,
            ),
            ("Appel 14h75", "Appel 14h75", "-", None),
            ("Appel 25:00", "Appel 25:00", "-", None),
            ("Appel 23h59", "Appel", "2026-12-14 23:59", None),
            ("Facture 18/12/2027", "Facture", "2027-12-18", None),
            ("Déclaration 18.12", "Déclaration", "2026-12-18", None),
            ("Payer le 1er du mois", "Payer", "2027-01-01", None),
            ("Réunion 3 mars 14 h", "Réunion", "2027-03-03 14:00", None),
            (
                "Réunion 3 mars à 14 h 30",
                "Réunion",
                "2027-03-03 14:30",
                None,
            ),
            ("Réunion 3 mars 14 h30", "Réunion", "2027-03-03 14:30", None),
            ("Réunion 3 mars 14h 30", "Réunion", "2027-03-03 14:30", None),
            ("Dossier 3 mars, 14h", "Dossier", "2027-03-03 14:00", None),
            ("Réunion 3 mars 2027", "Réunion", "2027-03-03", None),
            (
                "Réunion 3 mars 2027 14 h",
                "Réunion",
                "2027-03-03 14:00",
                None,
            ),
            ("Réunion 3 mars 27", "Réunion", "2027-03-03", None),
            (
                "Cours 3 mars 14 h - 16 h",
                "Cours",
                "2027-03-03 14:00",
                None,
            ),
            ("Révision 24 h du Mans", "Révision 24 h du Mans", "-", None),
            ("Appel 8h 12 mars", "Appel", "2027-03-12 08:00", None),
            ("Appel 8 h 12 mars", "Appel", "2027-03-12 08:00", None),
            ("Appel 14 h 30 mars", "Appel", "2027-03-30 14:00", None),
            ("Appel 8h - 9h 12 mars", "Appel", "2027-03-12 08:00", None),
            ("Appel 8 h à 9 h 12 mars", "Appel", "2027-03-12 08:00", None),
            ("Appel 8h 30 12 mars", "Appel", "2027-03-12 08:30", None),
            (
                "Réunion 3 mars 14 personnes",
                "Réunion 14 personnes",
                "2027-03-03",
                None,
            ),
            ("Garde 3 mars 24 h", "Garde 24 h", "2027-03-03", None),
            (
                "Réunion 3 mars 28 salle B",
                "Réunion 28 salle B",
                "2027-03-03",
                None,
            ),
            (
                "Dîner 3 mars 14 personnes 20h",
                "Dîner 14 personnes",
                "2027-03-03 20:00",
                None,
            ),
            ("Réunion 3 mars 28", "Réunion", "2028-03-03", None),
            ("Réunion 3 mars 28.", "Réunion", "2028-03-03", None),
            ("Réunion 3 mars 28 14h", "Réunion", "2028-03-03 14:00", None),
            (
                "Réunion 3 mars 28 à 14 h",
                "Réunion",
                "2028-03-03 14:00",
                None,
            ),
            (
                "Réunion 3 mars 28 de 14h à 16h",
                "Réunion",
                "2028-03-03 14:00",
                None,
            ),
            (
                "Réunion 3 mars 28 14h-16h",
                "Réunion",
                "2028-03-03 14:00",
                None,
            ),
            (
                "Réunion 3 mars 28 #cours urgent",
                "Réunion",
                "2028-03-03",
                None,
            ),
            ("Réunion 3 mars 28 !2", "Réunion !2", "2028-03-03", None),
            ("Appel 14 h 12 du mois", "Appel", "2027-01-12 14:00", None),
            (
                "Appel 14h 12 de chaque mois",
                "Appel",
                "2027-01-12 14:00",
                None,
            ),
            (
                "Lire chapitre 12 du mois",
                "Lire chapitre 12 du mois",
                "-",
                None,
            ),
            ("Top 10 du mois", "Top 10 du mois", "-", None),
            ("Facture n° 7 du mois", "Facture n° 7 du mois", "-", None),
            (
                "Loyer le 1er du mois prochain",
                "Loyer le 1er du mois prochain",
                "-",
                None,
            ),
            (
                "Bilan le 12 du mois dernier",
                "Bilan le 12 du mois dernier",
                "-",
                None,
            ),
            (
                "Bilan le 3 du mois de mars",
                "Bilan le 3 du mois de mars",
                "-",
                None,
            ),
            (
                "Rapport 1er du mois d’août",
                "Rapport 1er du mois d’août",
                "-",
                None,
            ),
            (
                "Top 10 du mois dernier",
                "Top 10 du mois dernier",
                "-",
                None,
            ),
            ("Payer le 12 du mois", "Payer", "2027-01-12", None),
            ("Payer 1er du mois", "Payer", "2027-01-01", None),
            (
                "Loyer 14h30 12 de chaque mois",
                "Loyer",
                "2027-01-12 14:30",
                None,
            ),
            (
                "Appel 14h 12 du mois prochain",
                "Appel 12 du mois prochain",
                "2026-12-14 14:00",
                None,
            ),
            ("Payer 2 de chaque mois", "Payer", "2027-01-02", None),
            ("Bilan 12 de chaque mois", "Bilan", "2027-01-12", None),
            ("Payer le 20 de ce mois", "Payer", "2026-12-20", None),
            ("Payer le 5 de ce mois", "Payer", "2027-01-05", None),
            ("Payer le 1er de ce mois", "Payer", "2027-01-01", None),
            (
                "Payer le 20 de ce mois 14h",
                "Payer",
                "2026-12-20 14:00",
                None,
            ),
            // Accents typed as separate characters.
            ("Dossier 1er fe\u{301}vrier", "Dossier", "2027-02-01", None),
        ];
        let mut wrong = Vec::new();
        let mut check = |input: &str, now, title: &str, due: &str, warning: Option<&str>| {
            let q = parse_quick_add(input, now, TZ);
            let when = match &q.when {
                None => "-".to_string(),
                Some(When::Day(d)) => d.to_string(),
                Some(When::At(t)) => t.format("%Y-%m-%d %H:%M").to_string(),
            };
            let got = (q.title.as_str(), when.as_str(), q.warning());
            if got != (title, due, warning.map(String::from)) {
                wrong.push(format!("{input}: {got:?}"));
            }
        };
        for (input, title, due, warning) in cases {
            check(input, now(), title, due, *warning);
        }
        check(
            "Payer le 31 de ce mois",
            DateTime::parse_from_rfc3339("2027-04-10T09:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            "Payer",
            "2027-05-31",
            None,
        );
        for (input, repeats) in [
            ("Payer le 20 de ce mois", false),
            ("Payer le 1er de ce mois", false),
            ("Payer 2 de chaque mois", true),
        ] {
            let q = parse_quick_add(input, now(), TZ);
            assert_eq!(q.recurrence.is_some(), repeats, "{input}");
        }
        check(
            "Dossier 29 février",
            late.with_timezone(&Utc),
            "Dossier",
            "2028-02-29",
            None,
        );
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn an_impossible_date_makes_no_event_and_no_repeat() {
        for (input, expected) in [
            (
                "Cours 31 février 14h-16h",
                "task | Cours 31 février 14h-16h | -",
            ),
            (
                "Bilan tous les lundis 31.02",
                "task | Bilan tous les lundis 31.02 | -",
            ),
            (
                "Dossier 31 avril #cours urgent",
                "task | Dossier 31 avril | - #cours p3",
            ),
        ] {
            assert_eq!(
                show(&parse_quick_add(input, now(), TZ)),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn repeat_default_start_and_passed_time() {
        // Mon 14 Dec, 10:00: "lundi 8h" is past today, so the next Monday.
        let q = parse_quick_add("Sport tous les lundis 8h", now(), TZ);
        assert_eq!(
            show(&q),
            "task | Sport | 2026-12-21 08:00 rep[Weekly x1 [1] md None]"
        );
        // Daily at 8h, already past: tomorrow.
        let q = parse_quick_add("Lire chaque jour 8h", now(), TZ);
        assert_eq!(
            show(&q),
            "task | Lire | 2026-12-15 08:00 rep[Daily x1 [] md None]"
        );
    }

    #[test]
    fn event_repeats_map_to_rrule_or_refuse() {
        let rule = |json: &str| -> Recurrence { serde_json::from_str(json).unwrap() };
        let mon = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
        let ok = |r: &str, d: NaiveDate| event_rrule(&rule(r), d);
        assert_eq!(
            ok(r#"{"freq":"weekly","weekdays":[1]}"#, mon).unwrap(),
            "FREQ=WEEKLY;BYDAY=MO"
        );
        assert_eq!(
            ok(
                r#"{"freq":"weekly","interval":2,"weekdays":[1,2,3,4,5]}"#,
                mon
            )
            .unwrap(),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU,WE,TH,FR"
        );
        assert_eq!(ok(r#"{"freq":"daily"}"#, mon).unwrap(), "FREQ=DAILY");
        assert_eq!(
            ok(r#"{"freq":"monthly","month_day":14}"#, mon).unwrap(),
            "FREQ=MONTHLY"
        );
        // Refused: start day outside the repeated days, or monthly day not the start date.
        assert!(ok(r#"{"freq":"weekly","weekdays":[2]}"#, mon).is_err());
        assert!(ok(r#"{"freq":"monthly","month_day":31}"#, mon).is_err());
    }

    #[test]
    fn monthly_repeat_clamps_short_months_one_off_skips() {
        // Now: 1 Feb 2027, 10:00 Zurich.
        let feb = DateTime::parse_from_rfc3339("2027-02-01T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let rep = parse_quick_add("Payer le 31 du mois", feb, TZ);
        assert_eq!(
            show(&rep),
            "task | Payer | 2027-02-28 rep[Monthly x1 [] md Some(31)]"
        );
        let once = parse_quick_add("Payer le 31", feb, TZ);
        assert_eq!(show(&once), "task | Payer | 2027-03-31");
    }

    #[test]
    fn day_of_month_skips_months_without_that_day() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // 30 Jan 2027 is not passed yet; 31 Jan exists too.
        assert_eq!(day_of_month(31, d(2027, 1, 14)), Some(d(2027, 1, 31)));
        // In February, "le 31" and "le 30" go to March (31) and March (30).
        assert_eq!(day_of_month(31, d(2027, 2, 1)), Some(d(2027, 3, 31)));
        assert_eq!(day_of_month(30, d(2027, 2, 1)), Some(d(2027, 3, 30)));
        // Leap year: 29 Feb 2028 exists.
        assert_eq!(day_of_month(29, d(2028, 2, 1)), Some(d(2028, 2, 29)));
        // Today's day counts, and a passed day moves on to the next month.
        assert_eq!(day_of_month(14, d(2026, 12, 14)), Some(d(2026, 12, 14)));
        assert_eq!(day_of_month(13, d(2026, 12, 14)), Some(d(2027, 1, 13)));
    }

    #[test]
    fn overlong_text_is_refused_before_parsing() {
        assert!(check_length(&"a".repeat(MAX_TEXT_CHARS)).is_ok());
        assert!(check_length(&"é".repeat(MAX_TEXT_CHARS + 1)).is_err());
    }

    #[test]
    fn bare_time_already_passed_goes_to_tomorrow() {
        // 10:00 now: "9h" is past, so tomorrow; "11h" is still today.
        let q = parse_quick_add("Café 9h", now(), TZ);
        assert_eq!(
            q.when,
            Some(When::At(
                NaiveDate::from_ymd_opt(2026, 12, 15)
                    .unwrap()
                    .and_hms_opt(9, 0, 0)
                    .unwrap()
            ))
        );
        let q = parse_quick_add("Café 11h", now(), TZ);
        assert_eq!(
            q.when,
            Some(When::At(
                NaiveDate::from_ymd_opt(2026, 12, 14)
                    .unwrap()
                    .and_hms_opt(11, 0, 0)
                    .unwrap()
            ))
        );
    }

    #[test]
    fn no_text_can_stop_the_server() {
        // The release build aborts on a panic: "Vitamine A" used to stop the whole server.
        for (input, title) in [("Vitamine A", "Vitamine A"), ("Aller à", "Aller à")] {
            assert_eq!(parse_quick_add(input, now(), TZ).title, title, "{input}");
        }
        let words = [
            "a", "à", "le", "de", "du", "vers", "chaque", "tous", "toutes", "les", "lundi", "au",
            "dans", "2", "12", "14h", "14h-16h", "-", "h", "jours", "mois", "ce", "soir", "mars",
            "1er", "3/3", "#x", "#", "!", "!1", "urgent", "x", "",
        ];
        for a in words {
            for b in words {
                for c in words {
                    parse_quick_add(&format!("{a} {b} {c}"), now(), TZ);
                    parse_quick_add(&format!("x {a} {b} {c}"), now(), TZ);
                }
            }
        }
    }
}
