//! `helvyx widget`: today's tasks and events for a desktop bar (#93). Guide: docs/guides/WIDGET.md.
//!
//! Prints JSON for Waybar, or SwiftBar lines when SwiftBar runs it (`SWIFTBAR=1`). `--panel` prints
//! the JSON of the Noctalia plugin. It only reads the API: no database, no config.toml.
//! The address and the token are never printed, so no error text of the network is shown.

use anyhow::Result;
use chrono::{DateTime, Datelike, Days, FixedOffset, Local, NaiveDate, NaiveTime, TimeDelta};
use chrono::{TimeZone, Utc};
use helvyx_core::lang::{self, Lang, plural, tr};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BYTES: usize = 8_000_000;
const MAX_ROWS: usize = 10;
const MAX_TITLE: usize = 60;
const MAX_PANEL_ROWS: usize = 30;
const PREVIEW_ROWS: usize = 3;

/// A title and its rows.
type Section = (String, Vec<String>);

/// What the bar shows: CSS class, text, sections. Plain text, not escaped.
#[derive(Debug, PartialEq)]
struct Summary {
    state: &'static str,
    text: String,
    sections: Vec<Section>,
}

/// A state to show instead of a day: CSS class, short text, one sentence of help.
#[derive(Debug, PartialEq)]
struct Problem {
    state: &'static str,
    text: String,
    hint: String,
}

impl Problem {
    fn new(state: &'static str, text: &str, hint: impl Into<String>) -> Self {
        Self {
            state,
            text: text.into(),
            hint: hint.into(),
        }
    }

    fn config(hint: &str) -> Self {
        Self::new("config", tr("Helvyx: setting", "Helvyx : réglage"), hint)
    }

    fn error(hint: impl Into<String>) -> Self {
        Self::new("offline", tr("Helvyx: error", "Helvyx : erreur"), hint)
    }

    fn unreachable() -> Self {
        Self::new(
            "offline",
            tr("Helvyx unreachable", "Helvyx inaccessible"),
            tr(
                "The server does not answer. Check the network and the address.",
                "Le serveur ne répond pas. Vérifie le réseau et l’adresse.",
            ),
        )
    }
}

#[derive(Deserialize)]
struct Task {
    id: i64,
    title: String,
    status: String,
    due_at: Option<DateTime<Utc>>,
    #[serde(default)]
    due_all_day: bool,
    category: Option<String>,
}

#[derive(Deserialize)]
struct Event {
    id: i64,
    title: String,
    occurrence_start: DateTime<Utc>,
    occurrence_end: Option<DateTime<Utc>>,
    all_day: bool,
    #[serde(default)]
    hidden: bool,
    location: Option<String>,
    source_name: Option<String>,
}

pub async fn run(for_panel: bool) -> Result<()> {
    let day = Day::new(Local, Utc::now());
    let output = match read(for_panel, &day).await {
        Ok((tasks, events, Some(past))) => panel(&tasks, &events, &past, &day).to_string(),
        Ok((tasks, events, None)) => bar(&summary(&tasks, &events, &day)),
        Err(problem) if for_panel => panel_problem(&problem, &day).to_string(),
        Err(Problem { state, text, hint }) => bar(&Summary {
            state,
            text,
            sections: vec![("Helvyx".into(), vec![hint])],
        }),
    };
    println!("{output}");
    Ok(())
}

fn bar(summary: &Summary) -> String {
    if env("SWIFTBAR").is_some() {
        swiftbar(summary)
    } else {
        waybar(summary).to_string()
    }
}

/// An empty variable counts as absent.
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// The address and the token. Sets the language on the way: `HELVYX_LANG`, else `lang` of the file.
fn load_config() -> Result<(String, String), Problem> {
    let forced = env("HELVYX_LANG").and_then(|raw| Lang::parse(&raw));
    lang::set_default(forced.unwrap_or_default());
    let (mut url, mut token) = (env("HELVYX_WIDGET_URL"), env("HELVYX_WIDGET_TOKEN"));
    // Read even with both variables, for `lang`: only then is a missing or refused file no error.
    let file = read_file();
    let lang = file.as_ref().ok().and_then(|values| values.get("lang"));
    if let (None, Some(lang)) = (forced, lang.and_then(|raw| Lang::parse(raw))) {
        lang::set_default(lang);
    }
    if url.is_none() || token.is_none() {
        let mut values = file?;
        url = url.or_else(|| values.remove("url"));
        token = token.or_else(|| values.remove("token"));
    }
    match (url, token) {
        (Some(url), Some(token)) if is_http(&url) && !token.is_empty() => {
            Ok((url.trim_end_matches('/').to_string(), token))
        }
        _ => Err(Problem::config(tr(
            "It needs an address (http or https) and a token.",
            "Il faut une adresse (http ou https) et un jeton.",
        ))),
    }
}

fn is_http(url: &str) -> bool {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| c != '/' && !c.is_whitespace())
}

/// The `key = value` lines of widget.conf.
fn read_file() -> Result<HashMap<String, String>, Problem> {
    let missing = || {
        Problem::config(tr(
            "The file widget.conf is missing or cannot be read.",
            "Fichier widget.conf introuvable ou illisible.",
        ))
    };
    let path = env("HELVYX_WIDGET_CONFIG").map(PathBuf::from).or_else(|| {
        let base = env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join(".config")))?;
        Some(base.join("helvyx/widget.conf"))
    });
    let mut file = std::fs::File::open(path.ok_or_else(missing)?).map_err(|_| missing())?;
    let info = file.metadata().map_err(|_| missing())?;
    // shortcut: the owner is compared on Linux only (/proc), add libc for getuid if macOS needs it.
    // Elsewhere the mode is enough: only root can read a 0600 file of another account.
    let foreign = std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() != info.uid());
    if foreign || info.mode() & 0o077 != 0 {
        return Err(Problem::config(tr(
            "Only you may read widget.conf: chmod 600.",
            "widget.conf doit être lisible par toi seul : chmod 600.",
        )));
    }
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(|_| missing())?;
    Ok(text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .collect())
}

type Answers = (Vec<Task>, Vec<Event>, Option<Vec<Event>>);

async fn read<Tz: TimeZone>(for_panel: bool, day: &Day<Tz>) -> Result<Answers, Problem> {
    let (url, token) = load_config()?;
    let client = reqwest::Client::builder()
        .user_agent("Helvyx widget")
        .timeout(TIMEOUT)
        // No proxy, whatever http_proxy says: it would read the token of an http:// address.
        .no_proxy()
        // A redirect is an error: the token goes to the address of the setting only.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Problem::unreachable())?;
    let get = async |path: &str, query: &[(&str, String)]| {
        let request = client.get(format!("{url}{path}")).query(query);
        fetch(request.bearer_auth(&token)).await
    };
    let tasks = get("/api/tasks", &[("view", "active".into())]).await?;
    let bounds = [
        ("from", day.start.to_rfc3339()),
        ("to", day.end.to_rfc3339()),
    ];
    let events = get("/api/events", &bounds).await?;
    let past = match for_panel {
        true => Some(get("/api/events/past", &[]).await?),
        false => None,
    };
    Ok((list(tasks)?, list(events)?, past.map(list).transpose()?))
}

async fn fetch(request: reqwest::RequestBuilder) -> Result<Value, Problem> {
    let offline = |_| Problem::unreachable();
    let mut response = request.send().await.map_err(offline)?;
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 => {
            return Err(Problem::new(
                "auth",
                tr("Helvyx: token refused", "Helvyx : jeton refusé"),
                tr(
                    "Create a new token on the server: helvyx agent token.",
                    "Crée un nouveau jeton sur le serveur : helvyx agent token.",
                ),
            ));
        }
        code => {
            return Err(Problem::error(tr!(
                "The server answered {code}.",
                "Le serveur a répondu {code}."
            )));
        }
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(offline)? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BYTES {
            return Err(Problem::unreachable());
        }
    }
    serde_json::from_slice(&body).map_err(|_| Problem::unreachable())
}

/// An answer that is not the expected list is an error, never an empty day.
fn list<T: DeserializeOwned>(answer: Value) -> Result<Vec<T>, Problem> {
    serde_json::from_value(answer).map_err(|_| {
        Problem::error(tr(
            "Unreadable answer: the server and the widget are not the same version.",
            "Réponse illisible : le serveur et le widget n’ont pas la même version.",
        ))
    })
}

/// Now, and the bounds of the local day.
struct Day<Tz: TimeZone> {
    tz: Tz,
    now: DateTime<FixedOffset>,
    start: DateTime<FixedOffset>,
    end: DateTime<FixedOffset>,
}

impl<Tz: TimeZone> Day<Tz> {
    fn new(tz: Tz, now: DateTime<Utc>) -> Self {
        let now = now.with_timezone(&tz).fixed_offset();
        let today = now.date_naive();
        Self {
            start: midnight(&tz, today),
            end: midnight(&tz, today + Days::new(1)),
            now,
            tz,
        }
    }

    fn local(&self, at: DateTime<Utc>) -> DateTime<FixedOffset> {
        at.with_timezone(&self.tz).fixed_offset()
    }

    /// The hour, with the date before it when it is of an earlier day.
    fn clock(&self, at: DateTime<FixedOffset>) -> String {
        if at >= self.start {
            hour(at)
        } else {
            format!("{} {}", day_month(at), hour(at))
        }
    }
}

/// The first instant of a day. Some zones skip midnight (the day starts after the gap), others have
/// it twice.
fn midnight<Tz: TimeZone>(tz: &Tz, day: NaiveDate) -> DateTime<FixedOffset> {
    let naive = day.and_time(NaiveTime::MIN);
    let found = tz.from_local_datetime(&naive);
    // `Local` gives the two instants of a doubled hour in the wrong order, and sees 00:00 twice when
    // the clocks go back at 24:00 to 23:00: keep the first one that is really on this day.
    [found.clone().earliest(), found.latest()]
        .into_iter()
        .flatten()
        .map(|at| at.with_timezone(&Utc).with_timezone(tz).fixed_offset())
        .filter(|at| at.date_naive() == day)
        .min()
        .or_else(|| {
            let before = tz.from_local_datetime(&(naive - TimeDelta::hours(1)));
            let at = before.latest()?.with_timezone(&Utc) + TimeDelta::hours(1);
            Some(at.with_timezone(tz).fixed_offset())
        })
        .unwrap_or_else(|| naive.and_utc().with_timezone(tz).fixed_offset())
}

fn hour(at: DateTime<FixedOffset>) -> String {
    at.format("%H:%M").to_string()
}

/// `21 Dec`, or `21.12` in French.
fn day_month(at: DateTime<FixedOffset>) -> String {
    at.format(tr("%d %b", "%d.%m")).to_string()
}

/// One printable line, cut when long. Titles come from outside.
fn clean(text: &str) -> String {
    let printable: String = text
        .chars()
        .map(|c| {
            if c == '\u{200d}' || is_printable(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let line = printable.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_TITLE {
        return line;
    }
    let cut: String = line.chars().take(MAX_TITLE - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Not a control character, an odd space, a format character (direction marks, zero-width characters)
/// or one for private use.
fn is_printable(c: char) -> bool {
    // The categories Cf and Co of Unicode 16: the standard library has no public test for them.
    let hidden = matches!(
        c,
        '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' |
        '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
        '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' |
        '\u{e000}'..='\u{f8ff}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' |
        '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' |
        '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' |
        '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}'
    );
    !(c.is_control() || c.is_whitespace() || hidden)
}

fn others(count: usize) -> String {
    let what = plural(count as i64, "more", "more", "autre", "autres");
    format!("{} {what}", tr("and", "et"))
}

fn events_count(count: usize) -> String {
    plural(count as i64, "event", "events", "événement", "événements")
}

fn nothing() -> &'static str {
    tr("Nothing planned", "Rien de prévu")
}

fn agenda_title() -> &'static str {
    tr("Calendar", "Agenda")
}

/// An event of the day, with its local hours.
struct Shown<'a> {
    event: &'a Event,
    begin: DateTime<FixedOffset>,
    finish: Option<DateTime<FixedOffset>>,
}

impl Shown<'_> {
    fn is_over(&self, now: DateTime<FixedOffset>) -> bool {
        self.finish.unwrap_or(self.begin) < now
    }
}

/// The events of the day, in the order received. An event begun on an earlier day stays until its end.
fn agenda<'a, Tz: TimeZone>(
    events: impl IntoIterator<Item = &'a Event>,
    day: &Day<Tz>,
) -> Vec<Shown<'a>> {
    events
        .into_iter()
        .map(|event| Shown {
            event,
            begin: day.local(event.occurrence_start),
            finish: event.occurrence_end.map(|at| day.local(at)),
        })
        .filter(|shown| {
            shown.begin < day.end
                && if shown.event.all_day {
                    shown.finish.unwrap_or(shown.begin + TimeDelta::days(1)) > day.start
                } else {
                    shown.begin >= day.start || !shown.is_over(day.now)
                }
        })
        .collect()
}

/// The next event with an hour, or the current one. One begun on an earlier day comes last: a
/// week-long event must not hide the next course.
fn following<'a, 'e, Tz: TimeZone>(
    agenda: &'a [Shown<'e>],
    day: &Day<Tz>,
) -> Option<&'a Shown<'e>> {
    agenda
        .iter()
        .filter(|shown| !shown.event.all_day && !shown.is_over(day.now))
        .min_by_key(|shown| (shown.begin < day.start, shown.begin))
}

/// The second half of each pair, in the order of the first. Equal keys keep their order.
fn ordered<K: Ord, T>(mut pairs: Vec<(K, T)>) -> Vec<T> {
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    pairs.into_iter().map(|(_, row)| row).collect()
}

/// Same day rules as the page Today.
fn summary<Tz: TimeZone>(tasks: &[Task], events: &[Event], day: &Day<Tz>) -> Summary {
    let (mut late, mut today) = (Vec::new(), Vec::new());
    for task in tasks {
        let Some(due) = task.due_at.map(|at| day.local(at)) else {
            continue;
        };
        if !["open", "late"].contains(&task.status.as_str()) {
            continue;
        }
        let title = clean(&task.title);
        if due < day.now {
            late.push((due, format!("{} {title}", day_month(due))));
        } else if due < day.end {
            let time = if task.due_all_day {
                tr("all day", "journée").into()
            } else {
                hour(due)
            };
            today.push((due, format!("{time} {title}")));
        }
    }
    let agenda = agenda(events, day);
    let mut text = Vec::new();
    if !late.is_empty() {
        text.push(tr!("{} late", "{} en retard", late.len()));
    }
    if !today.is_empty() {
        let count = today.len() as i64;
        text.push(plural(count, "task", "tasks", "tâche", "tâches"));
    }
    text.extend(following(&agenda, day).map(|next| day.clock(next.begin)));
    let rows = agenda
        .iter()
        .map(|shown| {
            let title = clean(&shown.event.title);
            if shown.event.all_day {
                (day.start, format!("{} {title}", tr("all day", "journée")))
            } else {
                (shown.begin, format!("{} {title}", day.clock(shown.begin)))
            }
        })
        .collect();
    let state = match (late.is_empty(), today.is_empty() && agenda.is_empty()) {
        (false, _) => "late",
        (true, false) => "normal",
        (true, true) => "empty",
    };
    let mut sections: Vec<Section> = [
        (tr("Overdue", "En retard"), ordered(late)),
        (tr("To do", "À faire"), ordered(today)),
        (agenda_title(), ordered(rows)),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .map(|(title, mut rows)| {
        let more = rows.len().saturating_sub(MAX_ROWS);
        rows.truncate(MAX_ROWS);
        rows.extend((more > 0).then(|| others(more)));
        (title.to_string(), rows)
    })
    .collect();
    if sections.is_empty() {
        sections.push((tr("Today", "Aujourd’hui").into(), vec![nothing().into()]));
    }
    Summary {
        state,
        text: match text.is_empty() {
            false => text.join(" · "),
            true if agenda.is_empty() => nothing().into(),
            true => agenda_title().into(),
        },
        sections,
    }
}

/// The word at this place of a list.
fn word(list: &'static str, index: u32) -> &'static str {
    list.split(' ').nth(index as usize).unwrap_or_default()
}

fn weekday(at: DateTime<FixedOffset>) -> &'static str {
    let names = tr(
        "Monday Tuesday Wednesday Thursday Friday Saturday Sunday",
        "Lundi Mardi Mercredi Jeudi Vendredi Samedi Dimanche",
    );
    word(names, at.weekday().num_days_from_monday())
}

fn month(at: DateTime<FixedOffset>) -> &'static str {
    let names = tr(
        "January February March April May June July August September October November December",
        "janvier février mars avril mai juin juillet août septembre octobre novembre décembre",
    );
    word(names, at.month0())
}

fn short_date(at: DateTime<FixedOffset>) -> String {
    let names = tr(
        "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec",
        "janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc.",
    );
    format!("{} {}", at.day(), word(names, at.month0()))
}

fn long_date(at: DateTime<FixedOffset>) -> String {
    let day = match at.day() {
        1 => tr("1", "1er").to_string(),
        day => day.to_string(),
    };
    format!("{} {day} {} {}", weekday(at), month(at), at.year())
}

/// The plugin's data: the date block of the page Today, then `rest`.
fn with_date(now: DateTime<FixedOffset>, mut rest: Value) -> Value {
    rest["date"] = long_date(now).into();
    rest["day"] = now.day().to_string().into();
    rest["weekday"] = weekday(now).into();
    rest["month"] = format!("{} {}", month(now), now.year()).into();
    rest["week"] = tr!(
        "Week {}, day {} of the year",
        "Semaine {}, jour {} de l’année",
        now.iso_week().week(),
        now.ordinal()
    )
    .into();
    rest
}

/// The Noctalia plugin's data: the page's words and day rules. Titles stay plain text.
fn panel<Tz: TimeZone>(tasks: &[Task], events: &[Event], past: &[Event], day: &Day<Tz>) -> Value {
    let Summary { state, text, .. } = summary(tasks, events, day);
    let row = |kind: &str, id: i64, title: &str, time: String, meta: &[Option<&str>]| {
        let meta: Vec<_> = meta
            .iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .map(|part| clean(part))
            .collect();
        json!({
            "kind": kind, "id": id, "time": time, "title": clean(title), "meta": meta.join(" · "),
            "alert": false, "warn": "",
        })
    };
    let (mut decide, mut late, mut todo) = (Vec::new(), Vec::new(), Vec::new());
    for task in tasks {
        let due = task.due_at.map(|at| day.local(at));
        let entry = |time| {
            row(
                "task",
                task.id,
                &task.title,
                time,
                &[task.category.as_deref()],
            )
        };
        match (task.status.as_str(), due) {
            ("late", _) => {
                let mut entry = entry(due.map(short_date).unwrap_or_default());
                entry["warn"] = tr("Kept overdue", "Gardée en retard").into();
                late.push((due.unwrap_or(day.end), entry));
            }
            ("open", Some(due)) if due < day.now => {
                let mut entry = entry(short_date(due));
                entry["alert"] = true.into();
                decide.push((due, entry));
            }
            ("open", Some(due)) if due < day.end => {
                let time = if task.due_all_day {
                    tr("All day", "Journée").into()
                } else {
                    hour(due)
                };
                todo.push((due, entry(time)));
            }
            _ => {}
        }
    }
    for event in past {
        let begin = day.local(event.occurrence_start);
        let meta = [event.location.as_deref(), event.source_name.as_deref()];
        let entry = row("event", event.id, &event.title, short_date(begin), &meta);
        decide.push((begin, entry));
    }
    let agenda = agenda(events.iter().filter(|event| !event.hidden), day);
    let time = |shown: &Shown| {
        if shown.begin >= day.start {
            hour(shown.begin)
        } else {
            short_date(shown.begin)
        }
    };
    let rows = agenda
        .iter()
        .map(|shown| {
            let Event { id, title, .. } = shown.event;
            let (key, time, ending) = if shown.event.all_day {
                let ending = tr("all day", "toute la journée").to_string();
                ((0, day.start), tr("All day", "Journée").into(), ending)
            } else {
                let ending = match shown.finish {
                    _ if shown.is_over(day.now) => tr("finished", "terminé").into(),
                    Some(finish) => tr!("until {}", "jusqu’à {}", hour(finish)),
                    None => String::new(),
                };
                ((1, shown.begin), time(shown), ending)
            };
            let meta = [shown.event.location.as_deref(), Some(ending.as_str())];
            (key, row("event", *id, title, time, &meta))
        })
        .collect();
    let (decide, late) = (ordered(decide), ordered(late));
    let (todo, rows) = (ordered(todo), ordered(rows));

    let today = if rows.is_empty() {
        nothing().to_string()
    } else {
        events_count(rows.len())
    };
    let decide_side = match decide.len() as i64 {
        0 => String::new(), // no count at 0, like the page
        count => plural(
            count,
            "date passed",
            "dates passed",
            "date passée",
            "dates passées",
        ),
    };
    let waiting = decide.len() + late.len();
    let todo_side = plural(todo.len() as i64, "left", "left", "restante", "restantes");
    let groups = [
        (
            tr("To decide", "À décider"),
            decide_side,
            json!([
                tr("Nothing to catch up on", "Rien à rattraper"),
                tr(
                    "Every past due date has been dealt with.",
                    "Toutes tes échéances passées ont une suite.",
                ),
            ]),
            decide,
        ),
        (
            tr("Kept overdue", "Gardées en retard"),
            late.len().to_string(),
            Value::Null, // only shows when it has something, like the page
            late,
        ),
        (
            tr("To do", "À faire"),
            todo_side,
            json!([tr("Nothing planned today", "Rien de prévu aujourd’hui"), ""]),
            todo,
        ),
        (
            agenda_title(),
            today.clone(),
            json!([tr("Free day", "Journée libre"), ""]),
            rows,
        ),
    ];

    let mut tooltip = vec![["Helvyx".to_string(), long_date(day.now)]];
    if let Some(next) = following(&agenda, day) {
        let line = format!("{} {}", time(next), clean(&next.event.title));
        tooltip.push([tr("Next", "Prochain").into(), line]);
    }
    for (title, _, _, rows) in &groups[..3] {
        let more = rows.len().saturating_sub(PREVIEW_ROWS);
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or_default().to_string();
        let lines = rows.iter().take(PREVIEW_ROWS).map(|row| {
            let line = format!("{} {}", text(row, "time"), text(row, "title"));
            line.trim().to_string()
        });
        let lines = lines.chain((more > 0).then(|| others(more)));
        tooltip.extend(lines.enumerate().map(|(index, line)| {
            let title = if index == 0 { *title } else { "" };
            [title.to_string(), line]
        }));
    }
    if tooltip.len() == 1 {
        tooltip.push([tr("Today", "Aujourd’hui").into(), today]);
    }
    let sections: Vec<_> = groups
        .into_iter()
        .filter(|(_, _, empty, rows)| !rows.is_empty() || !empty.is_null())
        .map(|(title, side, empty, mut rows)| {
            let more = rows.len().saturating_sub(MAX_PANEL_ROWS);
            rows.truncate(MAX_PANEL_ROWS);
            json!({"title": title, "side": side, "empty": empty, "rows": rows, "more": more})
        })
        .collect();
    let rest = json!({
        "state": state, "bar": text, "message": "", "tooltip": tooltip, "waiting": waiting,
        "sections": sections,
    });
    with_date(day.now, rest)
}

fn panel_problem<Tz: TimeZone>(problem: &Problem, day: &Day<Tz>) -> Value {
    let Problem { state, text, hint } = problem;
    let rest = json!({
        "state": state, "bar": text, "message": hint, "tooltip": [["Helvyx", hint]], "waiting": 0,
        "sections": [],
    });
    with_date(day.now, rest)
}

fn waybar(summary: &Summary) -> Value {
    // Pango markup.
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let sections: Vec<_> = summary
        .sections
        .iter()
        .map(|(title, rows)| {
            let title = format!("<b>{}</b>", escape(title));
            let rows = rows.iter().map(|row| escape(row));
            std::iter::once(title)
                .chain(rows)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    json!({
        "text": escape(&summary.text), "tooltip": sections.join("\n\n"), "class": summary.state,
    })
}

fn swiftbar(summary: &Summary) -> String {
    // After "|" SwiftBar reads options, and one of them runs a command: a title must never bring its own.
    let line = |text: &str| format!("{} | emojize=false symbolize=false", text.replace('|', "¦"));
    let mut out = vec![line(&summary.text)];
    for (title, rows) in &summary.sections {
        out.push("---".into());
        out.push(line(title));
        out.extend(rows.iter().map(|row| line(row)));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America, Europe, Tz};
    use helvyx_core::lang::with_lang;

    fn day_in(tz: Tz, now: &str) -> Day<Tz> {
        Day::new(tz, now.parse().unwrap())
    }

    /// Tuesday 22 December 2026, 14:00 in Zurich.
    fn day() -> Day<Tz> {
        day_in(Europe::Zurich, "2026-12-22T13:00:00Z")
    }

    fn task(id: i64, title: &str, due: Option<&str>, more: Value) -> Task {
        let mut task = json!({"id": id, "title": title, "due_at": due, "status": "open"});
        task.as_object_mut()
            .unwrap()
            .extend(more.as_object().cloned().unwrap_or_default());
        serde_json::from_value(task).unwrap()
    }

    fn due(title: &str, due: &str) -> Task {
        task(1, title, Some(due), Value::Null)
    }

    fn event(id: i64, title: &str, begin: &str, finish: Option<&str>, all_day: bool) -> Event {
        serde_json::from_value(json!({
            "id": id, "title": title, "occurrence_start": begin, "occurrence_end": finish,
            "all_day": all_day,
        }))
        .unwrap()
    }

    fn timed(title: &str, begin: &str, finish: &str) -> Event {
        event(1, title, begin, Some(finish), false)
    }

    /// The French summary: class, bar text, sections as `title: row, row`.
    fn shown(tasks: &[Task], events: &[Event], day: &Day<Tz>) -> (&'static str, String, String) {
        let all = with_lang(Lang::Fr, || summary(tasks, events, day));
        let sections = all.sections.iter();
        let sections = sections.map(|(title, rows)| format!("{title}: {}", rows.join(", ")));
        (
            all.state,
            all.text,
            sections.collect::<Vec<_>>().join(" / "),
        )
    }

    fn is(state: &'static str, text: &str, sections: &str) -> (&'static str, String, String) {
        (state, text.into(), sections.into())
    }

    #[test]
    fn tasks_follow_the_local_day() {
        let day = day();
        let nothing = is("empty", "Rien de prévu", "Aujourd’hui: Rien de prévu");
        assert_eq!(shown(&[], &[], &day), nothing);
        assert_eq!(
            shown(&[task(1, "x", None, Value::Null)], &[], &day),
            nothing
        );
        // 22:59Z is 23:59 here, 23:00Z is tomorrow. Fractions are read.
        let tasks = [
            due("a", "2026-12-22T22:59:00.123456789Z"),
            due("b", "2026-12-22T23:00:00Z"),
        ];
        let one = is("normal", "1 tâche", "À faire: 23:59 a");
        assert_eq!(shown(&tasks, &[], &day), one);
        // Late: open or kept late; done never counts.
        let with = |title, at, status| task(1, title, Some(at), json!({"status": status}));
        let tasks = [
            due("a", "2026-12-21T09:00:00Z"),
            with("b", "2026-12-20T09:00:00+01:00", "late"),
            with("c", "2026-12-20T09:00:00Z", "done"),
        ];
        let late = is("late", "2 en retard", "En retard: 20.12 b, 21.12 a");
        assert_eq!(shown(&tasks, &[], &day), late);
        let whole = json!({"due_all_day": true});
        let whole = task(1, "a", Some("2026-12-22T22:59:00Z"), whole);
        assert_eq!(shown(&[whole], &[], &day).2, "À faire: journée a");
        let far = "9999-12-31T23:59:59Z";
        let events = [event(1, "y", far, None, true)];
        assert_eq!(shown(&[due("x", far)], &events, &day), nothing);
    }

    #[test]
    fn events_follow_the_local_day() {
        let day = day();
        // The end of a whole day is exclusive, and the last day of a long event still shows.
        let (start, end) = ("2026-12-20T23:00:00Z", "2026-12-21T23:00:00Z");
        let yesterday = event(1, "hier", start, Some(end), true);
        assert_eq!(shown(&[], &[yesterday], &day).0, "empty");
        let long = event(1, "long", start, Some("2026-12-22T23:00:00Z"), true);
        let agenda = is("normal", "Agenda", "Agenda: journée long");
        assert_eq!(shown(&[], &[long], &day), agenda);
        // 00:00 belongs to the day that starts. The bar shows the next event that is not over.
        let events = [
            timed("nuit", "2026-12-21T23:00:00Z", "2026-12-22T00:00:00Z"),
            timed("cours", "2026-12-22T12:30:00Z", "2026-12-22T14:00:00Z"),
            event(1, "demain", "2026-12-22T23:00:00Z", None, false),
        ];
        let want = is("normal", "13:30", "Agenda: 00:00 nuit, 13:30 cours");
        assert_eq!(shown(&[], &events, &day), want);
        // Begun on an earlier day: shown with its date until it is over, and never before the next one.
        let camp = || timed("camp", "2026-12-20T08:00:00Z", "2026-12-24T16:00:00Z");
        let over = || timed("fini", "2026-12-21T22:00:00Z", "2026-12-22T01:00:00Z");
        let later = || timed("cours", "2026-12-22T15:00:00Z", "2026-12-22T16:00:00Z");
        let want = is("normal", "16:00", "Agenda: 20.12 09:00 camp, 16:00 cours");
        assert_eq!(shown(&[], &[camp(), over(), later()], &day), want);
        assert_eq!(shown(&[], &[later(), camp()], &day), want);
        let night = day_in(Europe::Zurich, "2026-12-21T23:30:00Z");
        let want = is("normal", "21.12 23:00", "Agenda: 21.12 23:00 fini");
        assert_eq!(shown(&[], &[over()], &night), want);
    }

    #[test]
    fn a_day_starts_at_its_first_instant_when_the_clocks_change() {
        let bounds = |tz, now| {
            let day = day_in(tz, now);
            (day.start.to_rfc3339(), day.end.to_rfc3339())
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        for (tz, now, start, end) in [
            // 23 hours, then 25.
            (
                Europe::Zurich,
                "2026-03-29T10:00:00Z",
                "2026-03-29T00:00:00+01:00",
                "2026-03-30T00:00:00+02:00",
            ),
            (
                Europe::Zurich,
                "2026-10-25T11:00:00Z",
                "2026-10-25T00:00:00+02:00",
                "2026-10-26T00:00:00+01:00",
            ),
            // Santiago skips midnight, and in autumn goes back from 24:00 to 23:00.
            (
                America::Santiago,
                "2027-09-05T12:00:00Z",
                "2027-09-05T01:00:00-03:00",
                "2027-09-06T00:00:00-03:00",
            ),
            (
                America::Santiago,
                "2027-04-04T12:00:00Z",
                "2027-04-04T00:00:00-04:00",
                "2027-04-05T00:00:00-04:00",
            ),
            // Havana has midnight twice: the day starts at the first.
            (
                America::Havana,
                "2026-11-01T12:00:00Z",
                "2026-11-01T00:00:00-04:00",
                "2026-11-02T00:00:00-05:00",
            ),
        ] {
            assert_eq!(bounds(tz, now), pair(start, end), "{tz} {now}");
        }
        let october = day_in(Europe::Zurich, "2026-10-25T11:00:00Z");
        let tasks = [due("a", "2026-10-25T22:30:00Z")];
        assert_eq!(shown(&tasks, &[], &october).1, "1 tâche");
    }

    #[test]
    fn an_answer_that_is_not_the_expected_list_is_an_error() {
        for wrong in [
            json!({}),
            json!(""),
            json!(null),
            json!({"error": "x"}),
            json!([{"id": 1}]),
            json!([{"id": 1, "title": "x", "status": "open", "due_at": "soon"}]),
        ] {
            let problem = list::<Task>(wrong.clone()).err().map(|p| p.state);
            assert_eq!(problem, Some("offline"), "{wrong}");
            assert!(list::<Event>(wrong).is_err());
        }
    }

    #[test]
    fn titles_from_outside_bring_no_markup_no_line_and_no_option() {
        let nasty = "<b>R&D</b>\n\u{202e}| bash=/bin/true";
        let tasks = [due(nasty, "2026-12-22T15:00:00Z")];
        let result = with_lang(Lang::Fr, || summary(&tasks, &[], &day()));
        assert_eq!(
            waybar(&result)["tooltip"],
            "<b>À faire</b>\n16:00 &lt;b&gt;R&amp;D&lt;/b&gt; | bash=/bin/true"
        );
        let bar = swiftbar(&result);
        assert_eq!(bar.lines().count(), 4);
        for line in bar.lines() {
            assert!(line == "---" || line.matches('|').count() == 1, "{line}");
        }
        assert_eq!(clean(&"é".repeat(200)).chars().count(), MAX_TITLE);
        for kept in [
            "👨\u{200d}👩\u{200d}👧 famille",
            "❤\u{fe0f} e\u{301}",
            "\\ \" '",
        ] {
            assert_eq!(clean(kept), kept);
        }
        assert_eq!(clean("\u{a0}a\u{2003}b\t\0c\u{feff}"), "a b c");
        let many: Vec<_> = (0..12).map(|_| due("x", "2026-12-22T15:00:00Z")).collect();
        assert!(shown(&many, &[], &day()).2.ends_with(", et 2 autres"));
    }

    fn french_panel(tasks: &[Task], events: &[Event], past: &[Event]) -> Value {
        with_lang(Lang::Fr, || panel(tasks, events, past, &day()))
    }

    #[test]
    fn the_panel_of_an_empty_day() {
        let empty = french_panel(&[], &[], &[]);
        assert_eq!(
            (&empty["state"], &empty["waiting"]),
            (&json!("empty"), &json!(0))
        );
        let tooltip = json!([
            ["Helvyx", "Mardi 22 décembre 2026"],
            ["Aujourd’hui", "Rien de prévu"]
        ]);
        assert_eq!(empty["tooltip"], tooltip);
        let sections = json!([
            {"title": "À décider", "side": "", "rows": [], "more": 0,
             "empty": ["Rien à rattraper", "Toutes tes échéances passées ont une suite."]},
            {"title": "À faire", "side": "0 restante", "rows": [], "more": 0,
             "empty": ["Rien de prévu aujourd’hui", ""]},
            {"title": "Agenda", "side": "Rien de prévu", "rows": [], "more": 0,
             "empty": ["Journée libre", ""]},
        ]);
        assert_eq!(empty["sections"], sections);
        let date = ["day", "weekday", "month", "week"].map(|key| empty[key].clone());
        let week = "Semaine 52, jour 356 de l’année";
        assert_eq!(date, ["22", "Mardi", "décembre 2026", week]);
    }

    #[test]
    fn the_panel_sorts_the_day_in_four_sections() {
        let late = json!({"status": "late"});
        let done = json!({"status": "done"});
        let nasty = "<b>x</b>\n$(reboot) `id` \u{202e}";
        let tasks = [
            task(1, "vieux", Some("2026-12-20T09:00:00Z"), Value::Null),
            task(2, "gardé", Some("2026-12-19T09:00:00Z"), late),
            task(3, nasty, Some("2026-12-22T16:00:00Z"), Value::Null),
            task(4, "fait", Some("2026-12-20T09:00:00Z"), done),
            task(5, "sans date", None, Value::Null),
        ];
        let mut hidden = event(12, "masqué", "2026-12-22T17:00:00Z", None, false);
        hidden.hidden = true;
        let events = [
            timed("cours", "2026-12-22T14:00:00Z", "2026-12-22T15:00:00Z"),
            timed("fini", "2026-12-22T07:00:00Z", "2026-12-22T08:00:00Z"),
            hidden,
            event(13, "férié", "2026-12-21T23:00:00Z", None, true),
        ];
        let past = [event(20, "passé", "2026-12-21T09:00:00Z", None, false)];
        let data = french_panel(&tasks, &events, &past);
        let titles: Vec<_> = data["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|section| {
                let rows = section["rows"].as_array().unwrap().iter();
                let rows: Vec<_> = rows.map(|row| row["title"].as_str().unwrap()).collect();
                (section["title"].as_str().unwrap(), rows)
            })
            .collect();
        assert_eq!(
            titles,
            [
                ("À décider", vec!["vieux", "passé"]),
                ("Gardées en retard", vec!["gardé"]),
                // Text as it is, one line, no direction mark.
                ("À faire", vec!["<b>x</b> $(reboot) `id`"]),
                ("Agenda", vec!["férié", "fini", "cours"]),
            ]
        );
        let agenda = &data["sections"][3]["rows"];
        assert_eq!(agenda[1]["meta"], "terminé");
        assert_eq!(agenda[2]["meta"], "jusqu’à 16:00");
        let decide = &data["sections"][0];
        assert_eq!(decide["side"], "2 dates passées");
        assert_eq!(decide["rows"][0]["alert"], true);
        assert_eq!(decide["rows"][0]["time"], "20 déc.");
        assert_eq!(data["sections"][1]["rows"][0]["warn"], "Gardée en retard");
        assert_eq!(data["state"], "late");
        assert_eq!(data["tooltip"][1], json!(["Prochain", "15:00 cours"]));
        assert_eq!(data["waiting"], 3);
    }

    #[test]
    fn the_panel_cuts_long_lists() {
        let tasks: Vec<_> = (0..40).map(|_| due("x", "2026-12-22T16:00:00Z")).collect();
        let many = french_panel(&tasks, &[], &[]);
        let tooltip = many["tooltip"].as_array().unwrap();
        assert_eq!(tooltip.len(), 5);
        assert_eq!(tooltip[4], json!(["", "et 37 autres"]));
        let todo = &many["sections"][1];
        assert_eq!(
            (&todo["side"], &todo["more"]),
            (&json!("40 restantes"), &json!(10))
        );
        assert_eq!(todo["rows"].as_array().unwrap().len(), 30);
    }

    #[test]
    fn the_panel_says_what_is_wrong() {
        for state in ["offline", "auth", "config"] {
            let data = panel_problem(&Problem::new(state, "texte", "aide"), &day());
            assert_eq!(data["state"], state);
            assert_eq!(
                (&data["message"], &data["bar"]),
                (&json!("aide"), &json!("texte"))
            );
            assert_eq!(data["sections"], json!([]));
        }
    }

    #[test]
    fn english_is_the_default() {
        let tasks = [
            due("a", "2026-12-20T09:00:00Z"),
            due("b", "2026-12-21T09:00:00Z"),
            due("c", "2026-12-22T15:00:00Z"),
        ];
        let events = [timed("d", "2026-12-22T13:00:00Z", "2026-12-22T14:00:00Z")];
        let result = summary(&tasks, &events, &day());
        assert_eq!(result.text, "2 late · 1 task · 14:00");
        assert_eq!(result.sections[0].1, ["20 Dec a", "21 Dec b"]);
        let data = panel(&tasks, &events, &[], &day());
        assert_eq!(data["date"], "Tuesday 22 December 2026");
        assert_eq!(data["sections"][0]["side"], "2 dates passed");
        assert_eq!(others(1), "and 1 more");
    }
}
