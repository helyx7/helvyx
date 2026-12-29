//! Quick add: one line of French or English text becomes a task or an event (`POST /api/quick-add`).
//! The panel of the page asks how a title reads, and nothing is saved (`POST /api/quick-add/preview`).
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
    DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc,
    Weekday,
};
use chrono_tz::Tz;
use helvyx_core::lang::tr;
use helvyx_core::recurrence::{Freq, RRule, RecurFrom, Recurrence, to_utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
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
    /// The words that no field of a task holds.
    pub task_title: String,
    /// The same for an event, which has no tag and no level: those words stay too, at their place.
    pub event_title: String,
    /// For the panel: each typed word, and the fields it was read into; none for a word of both titles.
    pub words: Vec<(String, &'static [&'static str])>,
    /// Task: due date or time. Event: start.
    pub when: Option<When>,
    /// The text names a day or a repeat, not only an hour.
    pub day_named: bool,
    /// The second hour of a range, as written. Only an event has a field for it.
    pub until: Option<NaiveTime>,
    pub tags: Vec<String>,
    /// 0..=3, as tasks store it. "!", "urgent" and "!1" give 3, "!2" gives 2, "!3" gives 1.
    pub priority: i64,
    /// Task only: "tous les lundis", "chaque jour", "le 1er du mois"… (the task's `recurrence`).
    pub recurrence: Option<Recurrence>,
    /// A date that does not exist, as typed ("31 février"). Then nothing is dated or repeated.
    pub impossible: Option<String>,
}

impl Quick {
    /// The title as saved. A task has one hour: its title says the end of a range.
    fn title(&self, kind: Kind) -> String {
        match (kind, self.until) {
            (Kind::Event, _) => self.event_title.clone(),
            (Kind::Task, Some(end)) if !self.task_title.is_empty() => {
                let clock = end.format("%H:%M");
                let hour = match end.minute() {
                    0 => format!("{} h", end.hour()),
                    m => format!("{} h {m:02}", end.hour()),
                };
                let said = tr!("(until {clock})", "(jusqu’à {hour})");
                format!("{} {said}", self.task_title)
            }
            (Kind::Task, _) => self.task_title.clone(),
        }
    }

    /// What the user must know.
    fn warning(&self) -> Option<String> {
        let date = self.impossible.as_ref()?;
        Some(tr!("“{date}” does not exist", "« {date} » n’existe pas"))
    }
}

/// A token: the original text, and its lowercase, accent-free form for matching.
struct Tok<'a> {
    orig: &'a str,
    n: String,
}

#[derive(PartialEq, Eq)]
enum Piece {
    Day(NaiveDate),
    Time(NaiveTime),
    /// "ce soir", "tonight": today, at 19:00 when no hour is written.
    Evening,
    Range(NaiveTime, NaiveTime),
    Tag(String),
    Priority(i64),
    /// A repeat rule, and the first date it implies when the line gives none.
    Repeat(Recurrence, Option<NaiveDate>),
}

/// Parse one line, French or English: both are always read, whatever the language of the program. Times are local to `tz`; a time with no date goes to
/// today, or tomorrow when it has already passed. A time range makes an event.
/// No word is lost: one that no field holds stays in the title.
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

    // "Repas midi 14h30": a written hour wins, and "midi" (or "noon") stays in the title.
    let is_midi = |t: &Tok| matches!(t.n.as_str(), "midi" | "noon");
    let clock = (0..toks.len()).any(|i| {
        !is_midi(&toks[i]) && (time_at(&toks, i).is_some() || split_range(&toks[i].n).is_some())
    });

    // What each group of words says, `None` for a word of the title.
    let mut read: Vec<(&[Tok], Option<Piece>)> = Vec::new();
    let mut day: Option<NaiveDate> = None;
    // A written date wins over a weekday name: "lundi 5 mai", "5 mai 28 lundi".
    let mut day_is_weekday = false;
    let mut start: Option<NaiveTime> = None;
    let mut range: Option<(NaiveTime, NaiveTime)> = None;
    let mut tags: Vec<String> = Vec::new();
    let mut priority = 0;
    let mut repeat: Option<Recurrence> = None;
    let mut repeat_start: Option<NaiveDate> = None;
    let mut evening = false;

    let mut i = 0;
    while i < toks.len() {
        let found = piece_at(&toks, i, today)
            .or_else(|| filler_at(&toks, i, today))
            .filter(|(used, piece)| {
                !clock || !matches!(piece, Piece::Time(_)) || !toks[i..i + used].iter().any(is_midi)
            })
            .filter(|(_, piece)| {
                impossible.is_none() || matches!(piece, Piece::Tag(_) | Piece::Priority(_))
            });
        let Some((used, piece)) = found else {
            read.push((&toks[i..=i], None));
            i += 1;
            continue;
        };
        let words = &toks[i..i + used];
        match &piece {
            Piece::Day(d) => {
                let named = names_weekday(words);
                if day.is_none() || (day_is_weekday && !named) {
                    day = Some(*d);
                    day_is_weekday = named;
                }
            }
            Piece::Time(t) => {
                start.get_or_insert(*t);
            }
            Piece::Evening => {
                day = Some(today);
                day_is_weekday = false;
                evening = true;
            }
            Piece::Range(a, b) => {
                range = Some((*a, *b));
            }
            Piece::Tag(t) => tags.push(t.clone()),
            Piece::Priority(p) => priority = priority.max(*p),
            Piece::Repeat(rule, start) => {
                repeat.get_or_insert_with(|| rule.clone());
                repeat_start = repeat_start.or(*start);
            }
        }
        read.push((words, Some(piece)));
        i += used;
    }
    start = range.map(|(a, _)| a).or(start);
    // "22h-2h" is overnight (an evening start); "14h-13h" stays a plain task, as before.
    let end = range
        .filter(|(a, b)| b > a || (b < a && a.hour() >= 18))
        .map(|(_, b)| b);

    if evening {
        start = start.or_else(|| NaiveTime::from_hms_opt(19, 0, 0));
    }
    // The saved date, written with its number ("5 mai", "18/12", not "dans 3 jours"), is the group `i`.
    let written = |i: usize| {
        read.get(i).is_some_and(|(words, piece)| {
            matches!(piece, Some(Piece::Day(d)) if day == Some(*d))
                && !matches!(words[0].n.as_str(), "dans" | "in")
                && words
                    .iter()
                    .any(|t| t.n.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    // Words leave the title only for the value that a field keeps: in "demain lundi" the date is that of
    // "demain", and "lundi" stays unless it is that very day, or names the date beside it ("mercredi 5 mai").
    let saved = |i: usize, words: &[Tok], piece: &Piece| match piece {
        Piece::Day(d) => {
            day == Some(*d)
                || (names_weekday(words)
                    && day.is_some_and(|x| x.weekday() == d.weekday())
                    && (written(i + 1) || i.checked_sub(1).is_some_and(written)))
        }
        Piece::Time(t) => start == Some(*t),
        Piece::Evening => start.is_some_and(|t| t.hour() >= 18),
        Piece::Range(a, b) => range == Some((*a, *b)),
        Piece::Tag(_) => true,
        Piece::Priority(p) => priority == *p,
        Piece::Repeat(rule, _) => repeat.as_ref() == Some(rule),
    };
    let title = |kind: Kind| {
        let kept = read
            .iter()
            .enumerate()
            .filter(|(i, (words, piece))| match piece {
                Some(Piece::Tag(_) | Piece::Priority(_)) if kind == Kind::Event => true,
                Some(piece) => !saved(*i, words, piece),
                None => true,
            });
        let words: Vec<&str> = kept
            .flat_map(|(_, (w, _))| w.iter().map(|t| t.orig))
            .collect();
        words.join(" ")
    };
    let (task_title, event_title) = (title(Kind::Task), title(Kind::Event));
    let mut words = Vec::new();
    for (i, (group, piece)) in read.iter().enumerate() {
        let fields: &[&str] = match piece.as_ref().filter(|p| saved(i, group, p)) {
            None => &[],
            Some(Piece::Day(_)) => &["day"],
            Some(Piece::Time(_)) => &["time"],
            Some(Piece::Evening) => &["day", "time"],
            Some(Piece::Range(..)) => &["time", "end"],
            Some(Piece::Tag(_)) => &["tag"],
            Some(Piece::Priority(_)) => &["level"],
            Some(Piece::Repeat(..)) => &["repeat"],
        };
        words.extend(group.iter().map(|t| (t.orig.to_string(), fields)));
    }
    // A repeat without a date starts on its first occurrence (next matching day), or today.
    let explicit_day = day.is_some();
    let day_named = explicit_day || repeat.is_some();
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
    Quick {
        kind: if end.is_some() {
            Kind::Event
        } else {
            Kind::Task
        },
        task_title,
        event_title,
        words,
        when: match start {
            Some(s) => Some(When::At(date.and_time(s))),
            None => day.map(When::Day),
        },
        day_named,
        until: range.map(|(_, b)| b),
        tags,
        priority,
        recurrence: repeat,
        impossible,
    }
}

fn names_weekday(words: &[Tok]) -> bool {
    words.iter().any(|t| weekday_of(&t.n).is_some())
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
            .unwrap_or_else(|| from + Months::new(rule.interval.max(1))),
    }
}

/// An event's RRULE from a repeat. Refuses what the calendar cannot expand.
fn event_rrule(rule: &Recurrence, start: NaiveDate) -> Result<String, String> {
    let start_iso = start.weekday().number_from_monday() as u8;
    if !rule.weekdays.is_empty() && !rule.weekdays.contains(&start_iso) {
        return Err(tr(
            "the repeat does not fall on the first day: choose a date on one of the repeated days",
            "la répétition ne tombe pas le premier jour : choisis une date d'un des jours répétés",
        )
        .into());
    }
    if let Some(md) = rule.month_day.filter(|md| start.day() != u32::from(*md)) {
        return Err(tr!(
            "monthly repeat: the date must be day {md} of the month",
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

    // "!1" is the most urgent.
    if let Some(level) = ["!3", "!2", "!1"].iter().position(|mark| *mark == n) {
        return Some((1, Piece::Priority(level as i64 + 1)));
    }
    // "!" and "urgent" (also "urgent!", "!!").
    if (n.trim_end_matches('!') == "urgent" && !negated(toks, i))
        || (!n.is_empty() && n.chars().all(|c| c == '!'))
    {
        return Some((1, Piece::Priority(3)));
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
            .is_some_and(|sep| matches!(sep.n.as_str(), "-" | "–" | "a" | "to"));
        if let (true, Some((more, b))) = (sep_ok, time_at(toks, i + used + 1)) {
            return Some((used + 1 + more, Piece::Range(a, b)));
        }
        return Some((used, Piece::Time(a)));
    }

    let w = |k: usize| toks.get(i + k).map(|t| t.n.as_str());
    match (n, w(1)) {
        ("tonight", _) => return Some((1, Piece::Evening)),
        ("ce", Some("soir")) | ("this", Some("evening")) => return Some((2, Piece::Evening)),
        ("day", Some("after")) if w(2) == Some("tomorrow") => {
            return Some((3, Piece::Day(today + Duration::days(2))));
        }
        ("apres", Some("demain")) => return Some((2, Piece::Day(today + Duration::days(2)))),
        // "dans 3 jours", "in 2 weeks"
        ("dans" | "in", Some(count)) => {
            let days = match w(2) {
                Some("jour" | "jours" | "day" | "days") => 1,
                Some("semaine" | "semaines" | "week" | "weeks") => 7,
                _ => return None,
            };
            let count = num(count).filter(|n| *n < 100)?;
            return Some((
                3,
                Piece::Day(today + Duration::days(days * i64::from(count))),
            ));
        }
        _ => {}
    }
    match n {
        "aujourd'hui" | "aujourdhui" | "auj" | "today" => return Some((1, Piece::Day(today))),
        "demain" | "tomorrow" => return Some((1, Piece::Day(today + Duration::days(1)))),
        "apres-demain" | "apresdemain" => return Some((1, Piece::Day(today + Duration::days(2)))),
        _ => {}
    }
    if n == "next" && toks.get(i + 1).is_some_and(|d| weekday_of(&d.n).is_some()) {
        return piece_at(toks, i + 1, today).map(|(used, piece)| (used + 1, piece));
    }
    if let Some(wd) = weekday_of(n) {
        // A weekday name is the next such day, never today ("aujourd'hui" says today).
        let days = match (wd.num_days_from_monday() as i64
            - today.weekday().num_days_from_monday() as i64)
            .rem_euclid(7)
        {
            0 => 7,
            days => days,
        };
        let next = toks
            .get(i + 1)
            .is_some_and(|x| matches!(x.n.as_str(), "prochain" | "prochaine"));
        let used = if next { 2 } else { 1 };
        return Some((used, Piece::Day(today + Duration::days(days))));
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
    // "May 5", "May 5th, 2027": the English order. "march 2 pm" is not a day.
    if let Some(month) = english_month(n)
        && time_at(toks, i + 1).is_none()
        && let Some(day_no) = toks
            .get(i + 1)
            .and_then(|d| ordinal(&d.n))
            .filter(|d| *d < 100)
    {
        let year = toks.get(i + 2).filter(|y| y.n.len() == 4);
        let year = year.and_then(|y| year_of(&y.n));
        let used = if year.is_some() { 3 } else { 2 };
        return Some((used, full_date(day_no, month, year, today)));
    }
    let day_no = ordinal(n).filter(|d| *d < 100)?;
    // "5th of May"
    let of = usize::from(toks.get(i + 1)?.n == "of");
    let name = &toks.get(i + 1 + of)?.n;
    let month = if of == 1 {
        english_month(name)
    } else {
        month_of(name)
    }?;
    // #105: two digits are a year only when nothing but times, tags, priority or the end follows:
    // "3 mars 14 personnes" and "3 mars 14 h" keep their 14.
    let year = toks
        .get(i + 2 + of)
        .filter(|y| {
            y.n.len() == 4 || (time_at(toks, i + 2 + of).is_none() && only_extras(toks, i + 3 + of))
        })
        .and_then(|y| year_of(&y.n));
    let used = of + if year.is_some() { 3 } else { 2 };
    Some((used, full_date(day_no, month, year, today)))
}

/// "pas urgent", "non urgent", "peu urgent", "pas très urgent", "pas du tout urgent": token `i` keeps its words and gives
/// no priority. Punctuation between them ends the refusal: "Non, urgent" is urgent.
fn negated(toks: &[Tok], i: usize) -> bool {
    let before = |k: usize| {
        i.checked_sub(k)
            .map(|j| &toks[j])
            .filter(|t| !t.orig.ends_with([',', ';', ':', '?', '.']))
            .map_or("", |t| t.n.as_str())
    };
    let no = |word: &str| matches!(word, "pas" | "non" | "peu" | "not");
    no(before(1))
        || (matches!(
            before(1),
            "tres" | "trop" | "si" | "vraiment" | "very" | "too" | "so" | "really"
        ) && no(before(2)))
        || (before(3), before(2), before(1)) == ("pas", "du", "tout")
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
            || matches!(
                n,
                "a" | "de" | "vers" | "at" | "by" | "from" | "to" | "-" | "–" | "!1" | "!2" | "!3"
            )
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
    if matches!(word, "at" | "by" | "from" | "on" | "the") {
        return english_filler_at(toks, i, today);
    }
    if !matches!(word, "le" | "de" | "vers" | "a") {
        return None;
    }
    // "a" without its accent is a filler only before an hour: "groupe a demain" keeps its a. A capital A names
    // something ("groupe A 14h"), except as the first word ("A 14h dentiste").
    let bare = toks[i].orig.trim_end_matches([',', ';', ':', '?', '.']);
    if i > 0 && bare == "A" {
        return None;
    }
    let bare_a = bare.eq_ignore_ascii_case("a");
    if let Some((used, piece)) = piece_at(toks, i + 1, today)
        // "Parler de #budget": the tag does not hold the "de".
        && !matches!(piece, Piece::Tag(_) | Piece::Priority(_))
        && (!bare_a || matches!(piece, Piece::Time(_) | Piece::Range(..)))
    {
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

/// "at 14:00", "from 2pm to 4pm", "on Friday", "by Friday", "on the 5 May": the filler goes with an hour or with
/// a day, never with the other. "the 18th" alone is a day only when no other words follow it:
/// "the 5th floor" keeps its words.
fn english_filler_at(toks: &[Tok], i: usize, today: NaiveDate) -> Option<(usize, Piece)> {
    let word = toks[i].n.as_str();
    let on_the = matches!(word, "on" | "by") && toks.get(i + 1).is_some_and(|t| t.n == "the");
    let skip = if on_the { 2 } else { 1 };
    let found = piece_at(toks, i + skip, today).filter(|(_, piece)| match piece {
        Piece::Time(_) | Piece::Range(..) => matches!(word, "at" | "by" | "from"),
        Piece::Day(_) => matches!(word, "on" | "by" | "the"),
        _ => false,
    });
    if let Some((used, piece)) = found {
        return Some((used + skip, piece));
    }
    if !on_the && word != "the" {
        return None;
    }
    let day = toks.get(i + skip)?.n.as_str();
    let day_no = ordinal(day).filter(|d| num(day).is_none() && (1..=31).contains(d))?;
    if !only_extras(toks, i + skip + 1) {
        return None;
    }
    day_of_month(day_no, today).map(|d| (skip + 1, Piece::Day(d)))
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
/// "le 1er du mois", "du lundi au vendredi".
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
    // "the 1st of the month", "5th of every month", "on the 12 of each month".
    let on = usize::from(w(0) == Some("on"));
    let the = usize::from(w(on) == Some("the"));
    let day = on + the;
    let monthly = match (w(day + 1), w(day + 2), w(day + 3)) {
        (Some("of"), Some("every" | "each"), Some("month")) => true,
        (Some("of"), Some("the"), Some("month")) => the == 1,
        _ => false,
    };
    if monthly && let Some(day_no) = w(day).and_then(ordinal).filter(|d| (1..=31).contains(d)) {
        return Some((
            day + 4,
            Piece::Repeat(
                rule(Freq::Monthly, 1, vec![], Some(day_no as u8)),
                Some(month_day_clamped(day_no, today)),
            ),
        ));
    }
    // "du lundi au vendredi", "from Monday to Friday".
    if matches!(
        (w(0), w(2)),
        (Some("du"), Some("au")) | (Some("from"), Some("to"))
    ) {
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
        (Some("chaque" | "every" | "each"), _) => 1,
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
    if x == "weekday" {
        let start = next_weekday(Weekday::Mon, today);
        let days: Vec<u8> = (1..=5).collect();
        return Some((
            lead + 1,
            Piece::Repeat(rule(Freq::Weekly, 1, days, None), Some(start)),
        ));
    }
    if let Some(freq) = unit_freq(x) {
        if freq == Freq::Daily {
            // "jours de la semaine", "jours de semaine", "jours ouvrés": Monday to Friday.
            let used = match (w(lead + 1), w(lead + 2), w(lead + 3)) {
                (Some("de"), Some("la"), Some("semaine")) => Some(4),
                (Some("de"), Some("semaine"), _) => Some(3),
                (Some("ouvre" | "ouvres" | "ouvrable" | "ouvrables"), _, _) => Some(2),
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
        "jour" | "jours" | "day" | "days" => Freq::Daily,
        "semaine" | "semaines" | "week" | "weeks" => Freq::Weekly,
        "mois" | "month" | "months" => Freq::Monthly,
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

/// "1er", "2e", "1st", "5th", "31" -> the day number.
fn ordinal(word: &str) -> Option<u32> {
    let digits = word
        .strip_suffix("er")
        .or_else(|| word.strip_suffix("eme"))
        .or_else(|| word.strip_suffix('e'))
        .or_else(|| word.strip_suffix("st"))
        .or_else(|| word.strip_suffix("nd"))
        .or_else(|| word.strip_suffix("rd"))
        .or_else(|| word.strip_suffix("th"))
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

/// A time at token `i`, also spaced out ("14 h", "14 h 30", "14h 30"):
/// how many tokens it uses, and the time.
fn time_at(toks: &[Tok], i: usize) -> Option<(usize, NaiveTime)> {
    let mut text = toks.get(i)?.n.clone();
    let mut used = 1;
    let next = |used: usize| toks.get(i + used).map(|t| t.n.as_str());
    let noon = text.trim_end_matches([',', ';', ':', '?', '.']);
    if matches!(noon, "midi" | "noon") {
        return NaiveTime::from_hms_opt(12, 0, 0).map(|t| (1, t));
    }
    // "2 pm", "2:30 pm"
    if let Some(half) = next(used).filter(|h| matches!(*h, "am" | "pm"))
        && let Some(time) = parse_time(&format!("{text}{half}"))
    {
        return Some((used + 1, time));
    }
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

/// "14h", "14h30", "14:30", "2pm", "2:30pm". Hours 0–23 (1–12 with am or pm), minutes 0–59.
fn parse_time(n: &str) -> Option<NaiveTime> {
    if let Some((clock, noon)) = n
        .strip_suffix("am")
        .map(|c| (c, 0))
        .or_else(|| n.strip_suffix("pm").map(|c| (c, 12)))
    {
        let (h, m) = clock.split_once(':').unwrap_or((clock, "0"));
        let h = num(h).filter(|h| (1..=12).contains(h))?;
        return NaiveTime::from_hms_opt(h % 12 + noon, num(m)?, 0);
    }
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
        "lundi" | "monday" => Weekday::Mon,
        "mardi" | "tuesday" => Weekday::Tue,
        "mercredi" | "wednesday" => Weekday::Wed,
        "jeudi" | "thursday" => Weekday::Thu,
        "vendredi" | "friday" => Weekday::Fri,
        "samedi" | "saturday" => Weekday::Sat,
        "dimanche" | "sunday" => Weekday::Sun,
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
        _ => return english_month(n),
    })
}

fn english_month(n: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    MONTHS.iter().position(|m| *m == n).map(|at| at as u32 + 1)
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
        return Err(AppError::bad(tr!(
            "text too long: {MAX_TEXT_CHARS} characters at most",
            "texte trop long : {MAX_TEXT_CHARS} caractères maximum"
        )));
    }
    Ok(())
}

fn read(
    state: &AppState,
    body: Result<Json<QuickAddBody>, JsonRejection>,
) -> Result<Quick, AppError> {
    let Json(req) = body.map_err(|e| {
        AppError::bad(tr!(
            "invalid request: {}",
            "requête invalide : {}",
            e.body_text()
        ))
    })?;
    check_length(&req.text)?;
    Ok(parse_quick_add(
        &req.text,
        Utc::now(),
        state.notifier.timezone(),
    ))
}

/// How a sentence reads, for the panel. Date and hours are local to the configured time zone.
#[derive(Serialize)]
pub struct Preview {
    kind: Kind,
    /// The title for `kind`. That of a task is without the end of a range: the page says it in its own language.
    title: String,
    /// The title when the panel is on "Event".
    event_title: String,
    /// `[word, fields]`: the panel keeps in its title the words of a field that was picked by hand.
    words: Vec<(String, &'static [&'static str])>,
    date: Option<NaiveDate>,
    day_named: bool,
    time: Option<String>,
    end_time: Option<String>,
    /// The end of a range that makes no event ("17h-1h"): a task says it in its title, a panel on "Event" saves it.
    rejected_end: Option<String>,
    recurrence: Option<Recurrence>,
    priority: Option<i64>,
    tags: Vec<String>,
    impossible: Option<String>,
}

/// Reads the text and saves nothing.
pub async fn preview(
    State(state): State<AppState>,
    body: Result<Json<QuickAddBody>, JsonRejection>,
) -> Result<Json<Preview>, AppError> {
    let read = read(&state, body)?;
    let (date, time) = match read.when {
        Some(When::At(t)) => (Some(t.date()), Some(t.format("%H:%M").to_string())),
        Some(When::Day(d)) => (Some(d), None),
        None => (None, None),
    };
    let until = read.until.map(|e| e.format("%H:%M").to_string());
    Ok(Json(Preview {
        kind: read.kind,
        title: match read.kind {
            Kind::Task => read.task_title,
            Kind::Event => read.event_title.clone(),
        },
        event_title: read.event_title,
        words: read.words,
        date,
        day_named: read.day_named,
        time,
        end_time: until.clone().filter(|_| read.kind == Kind::Event),
        rejected_end: until.filter(|_| read.kind == Kind::Task),
        recurrence: read.recurrence,
        priority: (read.priority > 0).then_some(read.priority),
        tags: read.tags,
        impossible: read.impossible,
    }))
}

/// Returns `{"kind": "task", "task": …}` or `{"kind": "event", "event": …}`. A task whose text
/// holds an impossible date also has `"warning"`: the sentence to show.
pub async fn create(
    State(state): State<AppState>,
    body: Result<Json<QuickAddBody>, JsonRejection>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let tz = state.notifier.timezone();
    let parsed = read(&state, body)?;
    let warning = parsed.warning();
    match parsed.kind {
        Kind::Task => {
            let (due_at, due_date) = match parsed.when {
                Some(When::At(t)) => (Some(local_rfc3339(tz, t)?), None),
                Some(When::Day(d)) => (None, Some(d.format("%Y-%m-%d").to_string())),
                None => (None, None),
            };
            let body: TaskCreate = serde_json::from_value(json!({
                "title": parsed.title(Kind::Task),
                "due_at": due_at,
                "due_date": due_date,
                "tags": parsed.tags,
                "priority": parsed.priority,
                "recurrence": parsed.recurrence,
            }))
            .map_err(|_| AppError::bad(tr("invalid text", "texte invalide")))?;
            let (status, Json(task)) = tasks::create(State(state.clone()), Ok(Json(body))).await?;
            let mut answer = json!({ "kind": "task", "task": task });
            if let Some(warning) = warning {
                answer["warning"] = warning.into();
            }
            Ok((status, Json(answer)))
        }
        Kind::Event => {
            let Some(When::At(start)) = parsed.when else {
                return Err(AppError::bad(tr(
                    "missing start time",
                    "heure de début manquante",
                )));
            };
            let rrule = match &parsed.recurrence {
                Some(rule) => Some(event_rrule(rule, start.date()).map_err(AppError::bad)?),
                None => None,
            };
            let body: EventCreate = serde_json::from_value(json!({
                "title": parsed.title(Kind::Event),
                "start_at": local_rfc3339(tz, start)?,
                "end_at": parsed.until.map(|e| local_rfc3339(tz, end_after(start, e))).transpose()?,
                "rrule": rrule,
            }))
            .map_err(|_| AppError::bad(tr("invalid text", "texte invalide")))?;
            let (status, Json(event)) =
                events::create(State(state.clone()), Ok(Json(body))).await?;
            Ok((status, Json(json!({ "kind": "event", "event": event }))))
        }
    }
}

/// An end earlier than the start is on the next day.
fn end_after(start: NaiveDateTime, end: NaiveTime) -> NaiveDateTime {
    let next = Duration::days(i64::from(end <= start.time()));
    start.date().and_time(end) + next
}

fn local_rfc3339(tz: Tz, local: NaiveDateTime) -> Result<String, AppError> {
    let at = to_utc(tz, local).ok_or_else(|| AppError::bad(tr("invalid date", "date invalide")))?;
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
            .until
            .filter(|_| q.kind == Kind::Event)
            .map(|e| match &q.when {
                Some(When::At(s)) if s.date() != end_after(*s, e).date() => {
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
        format!(
            "{kind} | {} | {when}{end}{tags}{prio}{rep}",
            q.title(q.kind)
        )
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
            ("Dentiste lundi", "task | Dentiste | 2026-12-21"),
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
                "event | Sport #sport | 2026-12-14 14:30 -> 15:30 #sport",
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
            (
                "Revue 14h-13h",
                "task | Revue (until 13:00) | 2026-12-14 14:00",
            ),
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

    /// Both languages are read, whatever the language of the server.
    #[test]
    fn english_reads_like_french() {
        for (en, fr) in [
            ("Call tomorrow 14:00", "Call demain 14:00"),
            ("Call tomorrow at 2pm", "Call demain à 14h"),
            ("Call today 2:30 pm", "Call aujourd'hui 14h30"),
            ("Call on Tuesday at noon", "Call mardi à 12h"),
            ("Call next monday", "Call lundi prochain"),
            ("Call 18 December", "Call 18 décembre"),
            ("Call on the 5th of May", "Call le 5 mai"),
            ("Call May 5th, 2027", "Call 5 mai 2027"),
            ("Call from 14:00 to 16:00", "Call de 14h à 16h"),
            ("Call every day", "Call tous les jours"),
            ("Call every monday", "Call tous les lundis"),
            ("Call every 2 weeks", "Call toutes les 2 semaines"),
            ("Call the 1st of the month", "Call le 1er du mois"),
        ] {
            let (a, b) = (
                parse_quick_add(en, now(), TZ),
                parse_quick_add(fr, now(), TZ),
            );
            assert_eq!(show(&a), show(&b), "{en} / {fr}");
            assert_eq!(a.event_title, "Call", "{en}");
            assert!(a.when.is_some(), "{en}");
        }
        // Words that only look like a date stay in the title.
        for text in [
            "Read the May report",
            "March for peace",
            "Buy sun cream",
            "Second try",
        ] {
            let q = parse_quick_add(text, now(), TZ);
            assert_eq!((q.task_title.as_str(), q.when.is_none()), (text, true));
        }
    }

    #[test]
    fn every_sentence_of_the_table() {
        // A case with an "end" is an event, any other one a task. "title" is the one of that kind.
        let table: Vec<Value> =
            serde_json::from_str(include_str!("../../../scripts/quick-add-cases.json")).unwrap();
        let mut wrong = Vec::new();
        for row in &table {
            let text = row["text"].as_str().unwrap();
            let now = row["now"].as_str().unwrap_or("2026-12-14T10:00");
            let now = NaiveDateTime::parse_from_str(now, "%Y-%m-%dT%H:%M").unwrap();
            let q = parse_quick_add(text, to_utc(TZ, now).unwrap(), TZ);
            let (date, time) = match &q.when {
                None => (None, None),
                Some(When::Day(d)) => (Some(d.to_string()), None),
                Some(When::At(t)) => (
                    Some(t.date().to_string()),
                    Some(t.format("%H:%M").to_string()),
                ),
            };
            let repeat = q.recurrence.as_ref().map(|r| {
                let mut s = format!("{:?} {}", r.freq, r.interval).to_lowercase();
                if let Some(day) = r.month_day {
                    s.push_str(&format!(" day {day}"));
                }
                if !r.weekdays.is_empty() {
                    let days: Vec<String> = r.weekdays.iter().map(u8::to_string).collect();
                    s.push_str(&format!(" weekdays {}", days.join(",")));
                }
                s
            });
            let end = q.until.filter(|_| q.kind == Kind::Event);
            for (key, got) in [
                ("title", json!(q.title(q.kind))),
                ("end", json!(end.map(|e| e.format("%H:%M").to_string()))),
                ("date", json!(date)),
                ("time", json!(time)),
                ("repeat", json!(repeat)),
                ("impossible", json!(q.impossible)),
                ("priority", json!(q.priority)),
            ] {
                // "priority" is checked only where the case gives it.
                let expected = &row[key];
                if got != *expected && !(key == "priority" && expected.is_null()) {
                    wrong.push(format!("{text}: {key} {got}, expected {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The words of `text` that are neither in the title of this kind nor the value of one of its saved fields.
    /// Reads the fields only: it does not know how the parser found them.
    fn lost(text: &str, q: &Quick, kind: Kind, today: NaiveDate) -> Vec<String> {
        let title = q.title(kind);
        let mut kept: Vec<&str> = title.split_whitespace().collect();
        let (date, time) = match &q.when {
            None => (None, None),
            Some(When::Day(d)) => (Some(*d), None),
            Some(When::At(t)) => (Some(t.date()), Some(t.time())),
        };
        let told = |t: NaiveTime| title.ends_with(&format!("(until {})", t.format("%H:%M")));
        let end = q.until.filter(|t| kind == Kind::Event || told(*t));
        let mut numbers = Vec::new();
        for t in [time, end].into_iter().flatten() {
            numbers.extend([t.hour(), t.hour12().1, t.minute()]);
        }
        let days = date.map_or(0, |d| (d - today).num_days() as u32);
        let mut weekdays = Vec::new();
        if let Some(d) = date {
            let year = d.year() as u32;
            numbers.extend([d.day(), d.month(), year, year % 100, days]);
            if days.is_multiple_of(7) {
                numbers.push(days / 7);
            }
            weekdays.push(d.weekday().number_from_monday() as u8);
        }
        if let Some(rule) = &q.recurrence {
            numbers.extend([rule.interval, rule.month_day.unwrap_or(0).into()]);
            weekdays.extend(&rule.weekdays);
        }
        let known = |word: &str| match word {
            "midi" | "noon" => [time, end].contains(&NaiveTime::from_hms_opt(12, 0, 0)),
            "aujourd" | "hui" | "auj" | "today" => days == 0,
            "soir" | "tonight" => days == 0 && time.is_some_and(|t| t.hour() >= 18),
            "demain" | "tomorrow" => days == 1 || days == 2,
            _ => {
                if let Some(number) = num(word) {
                    numbers.contains(&number)
                } else if let Some(day) = iso_day(word) {
                    weekdays.contains(&day)
                } else if let Some(month) = month_of(word) {
                    date.is_some_and(|d| d.month() == month)
                } else {
                    // Words around a date, an hour or a repeat.
                    " le la les ce de du des a vers the on at by from to of h er e st nd rd th am pm au dans in \
                      after day days jour jours semaine semaines week weeks mois month tous toutes chaque every each \
                      weekday next "
                        .contains(&format!(" {word} "))
                }
            }
        };
        let typed: Vec<&str> = text.split_whitespace().collect();
        // "5" or "mai" next to a weekday: the day that it names is written there.
        let dated = |at: usize| {
            [at.checked_sub(1), Some(at + 1)]
                .into_iter()
                .flatten()
                .filter_map(|k| typed.get(k).map(|w| normalize(w)))
                .any(|w| num(&w).is_some() || month_of(&w).is_some())
        };
        let read = |at: usize, word: &str| {
            let n = normalize(word);
            // The A of "groupe A".
            if word == "A" && at > 0 {
                return false;
            }
            // "de #budget", "le !2": the small word belongs to the title, not to the date elsewhere in the line.
            if matches!(n.as_str(), "le" | "de" | "a" | "vers")
                && typed.get(at + 1).is_some_and(|w| {
                    tag_of(w).is_some() || w.starts_with('!') || normalize(w) == "urgent"
                })
            {
                return false;
            }
            // Without a date beside it, a weekday is the next one, 1 to 7 days from today.
            if let Some(day) = iso_day(&n)
                && !(1..=7).contains(&days)
                && !dated(at)
            {
                let repeated = q.recurrence.as_ref();
                return repeated.is_some_and(|rule| rule.weekdays.contains(&day));
            }
            if let Some(tag) = word.strip_prefix('#') {
                return kind == Kind::Task && q.tags.iter().any(|t| t == tag);
            }
            if n.contains('!') || n == "urgent" {
                let level = match n.as_str() {
                    "!2" => 2,
                    "!3" => 1,
                    _ => 3,
                };
                return kind == Kind::Task && q.priority == level;
            }
            // "14h30" is 14, h, 30.
            let mut parts = vec![String::new()];
            for c in n.chars() {
                let last = parts.last_mut().unwrap();
                let other = last
                    .chars()
                    .last()
                    .is_some_and(|l| l.is_ascii_digit() != c.is_ascii_digit());
                if !c.is_alphanumeric() {
                    parts.push(String::new());
                } else if other {
                    parts.push(c.into());
                } else {
                    last.push(c);
                }
            }
            date.is_some() && parts.iter().filter(|p| !p.is_empty()).all(|p| known(p))
        };
        let mut gone = Vec::new();
        for (i, word) in typed.iter().enumerate() {
            if let Some(at) = kept.iter().position(|k| k == word) {
                kept.remove(at);
            } else if !read(i, word) {
                gone.push(word.to_string());
            }
        }
        gone
    }

    #[test]
    fn no_word_disappears_unless_a_field_keeps_it() {
        let table: Vec<Value> =
            serde_json::from_str(include_str!("../../../scripts/quick-add-cases.json")).unwrap();
        let mut wrong = Vec::new();
        for row in &table {
            let text = row["text"].as_str().unwrap();
            let now = row["now"].as_str().unwrap_or("2026-12-14T10:00");
            let now = NaiveDateTime::parse_from_str(now, "%Y-%m-%dT%H:%M").unwrap();
            let q = parse_quick_add(text, to_utc(TZ, now).unwrap(), TZ);
            for kind in [Kind::Task, Kind::Event] {
                // A task without a title is refused: nothing is saved, nothing is lost.
                if kind == Kind::Task && q.task_title.is_empty() {
                    continue;
                }
                let gone = lost(text, &q, kind, now.date());
                if !gone.is_empty() {
                    wrong.push(format!(
                        "{text}, {kind:?}: {gone:?} lost, title {:?}",
                        q.title(kind)
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn the_end_of_a_range_is_said_in_both_languages() {
        for (text, en, fr) in [
            (
                "Cours 14h-16h",
                "Cours (until 16:00)",
                "Cours (jusqu’à 16 h)",
            ),
            (
                "Cours 14h-16h05",
                "Cours (until 16:05)",
                "Cours (jusqu’à 16 h 05)",
            ),
        ] {
            let q = parse_quick_add(text, now(), TZ);
            assert_eq!(q.title(Kind::Task), en);
            helvyx_core::lang::with_lang(helvyx_core::lang::Lang::Fr, || {
                assert_eq!(q.title(Kind::Task), fr);
            });
            assert_eq!(q.title(Kind::Event), "Cours");
        }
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
            assert_eq!(
                parse_quick_add(input, now(), TZ).task_title,
                title,
                "{input}"
            );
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
