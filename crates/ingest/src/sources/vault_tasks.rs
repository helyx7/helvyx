//! Deadlines written in Obsidian notes become Helvyx tasks.
//!
//! Three shapes are read from every Markdown note of a local source:
//! - a table under a heading that contains « Échéances » (columns
//!   `Quand | Quoi | Où`), as in the vault's `Home.md`;
//! - checkboxes with a date, in the Tasks plugin or Dataview form:
//!   `- [ ] Rendre le dossier 📅 2026-12-16`, `[due:: 2026-12-16]`, `@due(2026-12-16)`;
//! - the note itself, when its properties hold `due`.
//!
//! Each deadline is one item with a due date, so the engine turns it into a
//! source-managed task (title and date follow the note until the user edits
//! the task). Dates without a time are all-day (end of the local day). Lines that must
//! not create a task (far in the past, no date, cancelled) are marked `only_known`: they
//! still update the task they made earlier. Nothing is ever written to the vault.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use helvyx_core::lang::{Lang, tr, with_lang};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

use super::IncomingItem;
use super::obsidian_parse::{Fields, Mark, Note, When, checkbox, date, fields, heading, plain};

/// Deadlines older than this do not create a task.
const PAST_DAYS: i64 = 7;
const TITLE_MAX: usize = 240;

/// What the engine needs to know about a task that comes from a note.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VaultTask {
    pub priority: i64,
    pub scheduled: Option<NaiveDate>,
    pub start: Option<NaiveDate>,
    /// `[-]` in the note: the task is retired.
    pub cancelled: bool,
    /// Updates a task that exists, never creates one.
    pub only_known: bool,
    /// Title and text as written by 0.3.3.1 or older: tells a real change of the note from a
    /// better reading of the same line.
    pub before: (String, String),
}

/// One deadline found in a note.
#[derive(Debug, Clone, Default, PartialEq)]
struct Deadline {
    key: String,
    title: String,
    /// Lines shown under the task.
    details: Vec<String>,
    due: Option<DateTime<Utc>>,
    day: Option<NaiveDate>,
    all_day: bool,
    /// Ticked in the note (`- [x]`): the task is done in Helvyx too.
    done: bool,
    labels: Vec<String>,
    raw: String,
    section: String,
    vault: VaultTask,
}

/// Category of a new task when its source has none.
pub fn default_category() -> &'static str {
    tr("School", "École")
}

/// Label of a new task.
pub fn due_label() -> &'static str {
    tr("due", "échéance")
}

/// One of the two words above in English and in French: a stored task may have either.
pub fn in_both(word: fn() -> &'static str) -> [&'static str; 2] {
    [Lang::En, Lang::Fr].map(|lang| with_lang(lang, word))
}

/// Deadlines of one note, as engine items (`kind = "task"`).
pub fn items(
    rel: &str,
    note: &Note,
    tz: Tz,
    now: DateTime<Utc>,
    category: Option<&str>,
) -> Vec<IncomingItem> {
    let origin = tr!("From the note “{rel}”.", "Depuis la note « {rel} ».");
    // What 0.3.3.1 stored: French, whatever the language is now.
    let origin_before = format!("Depuis la note « {rel} ».");
    extract(rel, note, tz, now)
        .into_iter()
        .map(|mut d| {
            let mut item = IncomingItem::new(format!("{rel}#{}", d.key), "task", d.title);
            item.due_at = d.due;
            item.all_day = d.all_day;
            item.done = d.done;
            d.vault.before.1 = match d.vault.before.1.as_str() {
                "" => origin_before.clone(),
                details => format!("{details}\n\n{origin_before}"),
            };
            d.details.push(origin.clone());
            item.body_md = Some(d.details.join("\n\n"));
            // None: the engine keeps the one of a stored task, or gives [`default_category`].
            item.category = category.map(str::to_string);
            item.labels = vec!["obsidian".into(), due_label().into()];
            for label in d.labels {
                // A tag of the note may be the same word in the other language.
                if !item.labels.contains(&label) && !in_both(due_label).contains(&label.as_str()) {
                    item.labels.push(label);
                }
            }
            item.raw = Some(
                serde_json::json!({ "line": d.raw, "section": d.section, "done": d.done })
                    .to_string(),
            );
            item.vault = Some(d.vault);
            item
        })
        .collect()
}

fn extract(rel: &str, note: &Note, tz: Tz, now: DateTime<Utc>) -> Vec<Deadline> {
    let mut out: Vec<Deadline> = Vec::new();
    out.extend(note_deadline(rel, note, tz));
    // Titles of the headings above the current line, from the first level down.
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut in_deadlines = false;
    let mut header: Option<Vec<String>> = None;
    // Dated tasks the current line may be under: indent, and position in `out`.
    let mut parents: Vec<(usize, usize)> = Vec::new();
    for line in &note.lines {
        let Some(line) = line else {
            header = None;
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            header = None;
            continue;
        }
        if let Some((level, title)) = heading(trimmed) {
            in_deadlines = title.to_lowercase().contains("chéances");
            path.retain(|(l, _)| *l < level);
            path.push((level, plain(title)));
            parents.clear();
            continue;
        }
        let section = path
            .iter()
            .map(|(_, title)| title.as_str())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" › ");
        if in_deadlines && trimmed.starts_with('|') {
            let names = header.get_or_insert_with(|| cells(trimmed));
            if let Some(d) = table_row(trimmed, names, tz) {
                out.push(Deadline { section, ..d });
            }
            continue;
        }
        let indent = line
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum();
        let task = checkbox(line);
        let indent = task.map_or(indent, |t| t.indent);
        parents.retain(|(above, _)| *above < indent);
        let parent = parents.last().map(|(_, at)| *at);
        if let Some(at) = parent {
            // A line under a task belongs to it; a dated one is also a task of its own.
            let depth = parents.len() - 1;
            out[at]
                .details
                .push(format!("{}{trimmed}", "  ".repeat(depth)));
        }
        let Some(task) = task else { continue };
        let Some(mut d) = todo(task.mark, task.text, tz) else {
            continue;
        };
        if let Some(at) = parent {
            let above = tr!("Subtask of “{}”", "Sous-tâche de « {} »", out[at].title);
            d.details.insert(0, above);
        }
        if d.due.is_some() {
            parents.push((indent, out.len()));
        }
        out.push(Deadline { section, ..d });
    }
    let oldest = now - Duration::days(PAST_DAYS);
    for d in &mut out {
        d.vault.only_known |= d.due.is_none_or(|due| due < oldest);
        d.details = finish_details(d);
    }
    distinct_keys(&mut out);
    out
}

/// Text under the task: the lines of the note first, in one list, then where it was.
fn finish_details(d: &Deadline) -> Vec<String> {
    let mut out = Vec::new();
    if !d.details.is_empty() {
        out.push(d.details.join("\n"));
    }
    if !d.section.is_empty() {
        out.push(tr!("Section: {}", "Section : {}", d.section));
    }
    out
}

/// Two lines with the same title are two tasks. The oldest date keeps the key the title
/// alone gives (all there was before), the others add their date: when the Tasks plugin
/// writes the next occurrence above the one just ticked, neither changes its key.
fn distinct_keys(all: &mut [Deadline]) {
    let mut same: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, d) in all.iter().enumerate() {
        same.entry(d.key.clone()).or_default().push(at);
    }
    for (key, mut lines) in same {
        lines.sort_by_key(|at| (all[*at].due.is_none(), all[*at].due, *at));
        let mut used = HashSet::from([key.clone()]);
        for at in lines.into_iter().skip(1) {
            let day = all[at]
                .day
                .map_or("sans-date".to_string(), |d| d.format("%Y%m%d").to_string());
            let mut new = format!("{key}-{day}");
            let mut n = 2;
            while !used.insert(new.clone()) {
                new = format!("{key}-{day}-{n}");
                n += 1;
            }
            all[at].key = new;
        }
    }
}

/// `due` in the properties: one task for the note. `date` is the day of the note, never this.
fn note_deadline(rel: &str, note: &Note, tz: Tz) -> Option<Deadline> {
    let when = date(note.get("due")?)?;
    let title = note
        .lines
        .iter()
        .flatten()
        .find_map(|l| heading(l).filter(|(level, _)| *level == 1))
        .and_then(|(_, title)| clean_title(&plain(title)))
        .or_else(|| {
            let name = rel.rsplit(['/', '\\']).next()?;
            clean_title(name.rsplit_once('.').map_or(name, |(stem, _)| stem))
        })?;
    let field = |key: &str| note.get(key).and_then(date);
    let found = Fields {
        due: Some(when),
        scheduled: field("scheduled"),
        start: field("start"),
        priority: note
            .get("priority")
            .and_then(super::obsidian_parse::priority),
        project: note.get("project").map(plain),
        tags: note.tags(),
        ..Fields::default()
    };
    let mark = note
        .get("status")
        .and_then(super::obsidian_parse::status)
        .unwrap_or(Mark::Open);
    let mut d = deadline("note".into(), title, mark, found, tz)?;
    // A finished note is not a new task, unlike a line someone ticked.
    d.vault.only_known |= d.done;
    Some(d)
}

/// Cells of a table row. `\|` is a bar inside a cell, as in `[[Note\|Alias]]`.
fn cells(line: &str) -> Vec<String> {
    line.trim_matches('|')
        .replace("\\|", "\0")
        .split('|')
        .map(|c| c.trim().replace('\0', "\\|"))
        .collect()
}

fn table_row(line: &str, header: &[String], tz: Tz) -> Option<Deadline> {
    let row = cells(line);
    if row.len() < 2
        || row[0]
            .chars()
            .all(|c| c == '-' || c == ':' || c.is_whitespace())
    {
        return None;
    }
    let (due, all_day) = parse_when(&plain(&row[0]), tz)?;
    let title = clean_title(&plain(&row[1]))?;
    let details = row
        .iter()
        .enumerate()
        .skip(2)
        .filter(|(_, cell)| !cell.is_empty())
        .map(|(at, cell)| {
            let name = header.get(at).map(|h| plain(h)).filter(|h| !h.is_empty());
            let name = name.unwrap_or(
                if at == 2 {
                    tr("Where", "Où")
                } else {
                    tr("Detail", "Détail")
                }
                .into(),
            );
            tr!("{name}: {cell}", "{name} : {cell}")
        })
        .collect();
    // Up to 0.3.3.1 every bar split a cell, even `\|`: the key must not change.
    let old: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
    let old_title = clean_title(&plain(old[1])).unwrap_or_else(|| title.clone());
    let old_details = old
        .get(2)
        .filter(|c| !c.is_empty())
        .map_or(String::new(), |c| format!("Où : {c}"));
    Some(Deadline {
        key: key("table", &old_title),
        title,
        details,
        due: Some(due),
        day: Some(due.with_timezone(&tz).date_naive()),
        all_day,
        raw: line.to_string(),
        vault: VaultTask {
            before: (old_title, old_details),
            ..VaultTask::default()
        },
        ..Deadline::default()
    })
}

fn todo(mark: Mark, text: &str, tz: Tz) -> Option<Deadline> {
    let found = fields(text);
    // A line with only fields has no title of its own: nothing to show.
    let title = clean_title(&plain(&found.text))?;
    // Up to 0.3.3.1 the title, and so the key, was all the text before the date.
    let old = text
        .find("📅")
        .or_else(|| text.find("@due("))
        .and_then(|at| clean_title(&plain(&text[..at])))
        .or_else(|| clean_title(&plain(text)).filter(|_| found.due.is_none()))
        .unwrap_or_else(|| title.clone());
    let mark = match (mark, found.status) {
        (Mark::Open, Some(status)) => status,
        _ => mark,
    };
    let mut d = deadline(key("todo", &old), title, mark, found, tz)?;
    d.raw = text.to_string();
    d.vault.before = (old, String::new());
    Some(d)
}

/// What is common to a line and to a note with properties.
fn deadline(key: String, title: String, mark: Mark, found: Fields, tz: Tz) -> Option<Deadline> {
    let due = match found.due {
        Some((day, Some(time))) => Some(
            tz.from_local_datetime(&day.and_time(time))
                .earliest()?
                .with_timezone(&Utc),
        ),
        Some((day, None)) => Some(end_of_day(day, tz)?),
        None => None,
    };
    let day = |when: When| when.0.format(tr("%-d %b %Y", "%d.%m.%Y"));
    let mut details = Vec::new();
    details.extend(
        found
            .scheduled
            .map(|w| tr!("Planned {}", "Prévue le {}", day(w))),
    );
    details.extend(
        found
            .start
            .map(|w| tr!("Starts {}", "À commencer le {}", day(w))),
    );
    details.extend(
        found
            .repeat
            .map(|r| tr!("Repeats in Obsidian: {r}", "Se répète dans Obsidian : {r}")),
    );
    details.extend(found.project.map(|p| tr!("Project: {p}", "Projet : {p}")));
    details.extend(
        found
            .other
            .iter()
            // The state of the line already says these, and an id is for the plugin.
            .filter(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "completion" | "cancelled" | "created" | "id" | "dependson" | "oncompletion"
                )
            })
            .map(|(k, v)| tr!("{k}: {v}", "{k} : {v}")),
    );
    // The title shows the alias: the link itself is kept here.
    let links = super::obsidian_parse::links(&found.text);
    if !links.is_empty() {
        let links: Vec<String> = links.iter().map(|l| format!("[[{l}]]")).collect();
        details.push(tr!(
            "Linked notes: {}",
            "Notes liées : {}",
            links.join(", ")
        ));
    }
    let mut labels = found.tags;
    match mark {
        Mark::InProgress => labels.push(tr("in progress", "en cours").into()),
        Mark::Forwarded => labels.push(tr("forwarded", "transférée").into()),
        _ => {}
    }
    Some(Deadline {
        key,
        title,
        details,
        all_day: found.due.is_some_and(|(_, time)| time.is_none()),
        due,
        day: found.due.map(|(day, _)| day),
        done: mark == Mark::Done,
        labels,
        vault: VaultTask {
            priority: found.priority.unwrap_or(0),
            scheduled: found.scheduled.map(|w| w.0),
            start: found.start.map(|w| w.0),
            cancelled: mark == Mark::Cancelled,
            only_known: mark == Mark::Cancelled,
            ..VaultTask::default()
        },
        ..Deadline::default()
    })
}

/// A task of this source already in the database.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub item_id: i64,
    pub external_id: String,
    /// As the note gave it, not as the user may have changed it.
    pub title: String,
    /// `items.raw`: the line as written. None before 0.3.3.2.
    pub raw: Option<String>,
    pub due_at: Option<DateTime<Utc>>,
    /// Its task comes from the note and is not finished, retired or in the trash.
    pub active: bool,
    /// That task is finished or retired.
    pub ended: bool,
    /// Its line was already gone at the last sync.
    pub missing: bool,
}

/// What a sync must do before it writes the tasks of the notes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Rows whose line has another key now: item id, new external id.
    pub renamed: Vec<(i64, String)>,
    /// Rows whose line is no longer in the vault.
    pub gone: Vec<i64>,
}

/// Which stored task is which line. A line keeps its task when the title is edited or the
/// note is moved, as long as only one task can be meant: any doubt leaves both as they are.
/// `notes` are the notes just read; tasks of any other note are gone, unless moved.
pub fn reconcile(known: &[Known], lines: &[IncomingItem], notes: &HashSet<String>) -> Plan {
    matching(known, lines, notes, true)
}

/// `strict` is false in the tests only: the passes without the two rules for lines with the same title,
/// [`only_priorities`] and [`new_round`], to prove that these change nothing else.
fn matching(
    known: &[Known],
    lines: &[IncomingItem],
    notes: &HashSet<String>,
    strict: bool,
) -> Plan {
    let mut owner: Vec<Option<usize>> = vec![None; lines.len()];
    let mut taken = vec![false; known.len()];
    // Each pass pairs a line with a task when their value is the same and unique on both sides.
    // Pass 1 may see twice the same date: there the key decides first (pass 0).
    type Pass<'a> = (
        &'a dyn Fn(&Known) -> Option<String>,
        &'a dyn Fn(&IncomingItem) -> Option<String>,
    );
    let due = |d: Option<DateTime<Utc>>| d.map(|d| d.timestamp().to_string());
    let line_due = |i: &IncomingItem| due(i.due_at);
    let passes: [Pass<'_>; 7] = [
        // Same key, same date.
        (
            &|k| Some(format!("{} {}", k.external_id, due(k.due_at)?)),
            &|i| Some(format!("{} {}", i.external_id, line_due(i)?)),
        ),
        // Same title, same date.
        (
            &|k| Some(format!("{} {}", base(&k.external_id), due(k.due_at)?)),
            &|i| Some(format!("{} {}", base(&i.external_id), line_due(i)?)),
        ),
        // Same key: the date changed.
        (&|k| Some(k.external_id.clone()), &|i| {
            Some(i.external_id.clone())
        }),
        // Same title, one left on each side: the date changed.
        (&|k| Some(base(&k.external_id).into()), &|i| {
            Some(base(&i.external_id).into())
        }),
        // Same note, same date: the title changed.
        (
            &|k| {
                let due = due(k.due_at)?;
                (!k.missing).then(|| format!("{} {}", note_of(&k.external_id), due))
            },
            &|i| Some(format!("{} {}", note_of(&i.external_id), line_due(i)?)),
        ),
        // Same title, same date, and the old note is gone: the note was moved.
        (
            &|k| {
                (!k.missing && !notes.contains(note_of(&k.external_id)))
                    .then(|| Some(format!("{} {}", key_of(&k.external_id), due(k.due_at)?)))?
            },
            &|i| Some(format!("{} {}", key_of(&i.external_id), line_due(i)?)),
        ),
        // Last: one task that would be marked missing and one line that would make a task say the same
        // without their date and priority: both were changed.
        (
            &|k| {
                (k.active && !k.missing)
                    .then(|| undated(&k.external_id, &k.title, k.raw.as_deref()))?
            },
            &|i| makes_a_task(i).then(|| undated(&i.external_id, &i.title, i.raw.as_deref()))?,
        ),
    ];
    let last = passes.len() - 1;
    // 8 and 15 are now 1 and 8: the 15 was edited, or both lines moved by a week. Nothing says which.
    // Two hours of margin: a clock change moves the end of a day.
    let all_moved = |owner: &[Option<usize>],
                     text: &str,
                     old: Option<DateTime<Utc>>,
                     new: Option<DateTime<Utc>>| {
        owner.iter().flatten().any(|row| {
            let k = &known[*row];
            let same = undated(&k.external_id, &k.title, k.raw.as_deref()).as_deref() == Some(text);
            let (Some(old), Some(new), Some(other)) = (old, new, k.due_at) else {
                return false;
            };
            same && ((new - other) - (other - old)).num_hours().abs() <= 2
        })
    };
    // Finished tasks whose line is a new round, and these lines: only the last pass, for open tasks, sees them.
    let mut ended = vec![false; known.len()];
    let mut fresh = vec![false; lines.len()];
    for (pass, (of_known, of_line)) in passes.into_iter().enumerate() {
        if strict && pass == SAME_KEY {
            for (line, row) in only_priorities(known, lines, &owner, &taken) {
                owner[line] = Some(row);
                taken[row] = true;
            }
        }
        // The last pass guesses nothing about a text whose other task was given another line than its own.
        let moved: HashSet<String> = owner
            .iter()
            .zip(lines)
            .filter(|_| pass == last)
            .filter_map(|(row, line)| {
                let k = &known[(*row)?];
                let text = undated(&k.external_id, &k.title, k.raw.as_deref())?;
                let now = undated(&line.external_id, &line.title, line.raw.as_deref());
                (k.due_at != line.due_at || now.as_ref() != Some(&text)).then_some(text)
            })
            .collect();
        let mut rows: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, k) in known
            .iter()
            .enumerate()
            .filter(|(at, _)| !taken[*at] && !ended[*at])
        {
            if let Some(value) = of_known(k) {
                rows.entry(value).or_default().push(at);
            }
        }
        let mut found: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, line) in lines
            .iter()
            .enumerate()
            .filter(|(at, _)| owner[*at].is_none() && (!fresh[*at] || pass == last))
        {
            if let Some(value) = of_line(line) {
                found.entry(value).or_default().push(at);
            }
        }
        for (value, at) in found {
            if let ([line], Some([row])) = (at.as_slice(), rows.get(&value).map(Vec::as_slice))
                && !moved.contains(&value)
                && !(pass == last
                    && all_moved(&owner, &value, known[*row].due_at, lines[*line].due_at))
            {
                if strict && new_round(&known[*row], &lines[*line]) {
                    (ended[*row], fresh[*line]) = (true, true);
                    continue;
                }
                owner[*line] = Some(*row);
                taken[*row] = true;
            }
        }
    }
    let mut plan = Plan::default();
    let mut names: HashSet<&str> = HashSet::new();
    for (line, row) in lines.iter().zip(&owner) {
        names.insert(&line.external_id);
        if let Some(row) = row
            && known[*row].external_id != line.external_id
        {
            plan.renamed
                .push((known[*row].item_id, line.external_id.clone()));
        }
    }
    for (k, _) in known.iter().zip(&taken).filter(|(_, taken)| !**taken) {
        plan.gone.push(k.item_id);
        // Another line has this key now: the task that lost its line gives it up.
        if names.contains(k.external_id.as_str()) {
            plan.renamed.push((
                k.item_id,
                format!("{}-absente-{}", k.external_id, k.item_id),
            ));
        }
    }
    plan
}

/// Position in `passes` of « Same key: the date changed ».
const SAME_KEY: usize = 2;

/// An open line that makes a task.
fn makes_a_task(line: &IncomingItem) -> bool {
    !line.done && line.vault.as_ref().is_some_and(|v| !v.only_known)
}

/// Lines with the same text whose keys were exchanged: when each task still has one line on its own date,
/// and each new line is on the date of a task, only the priorities changed. Pairs of line and task.
fn only_priorities(
    known: &[Known],
    lines: &[IncomingItem],
    owner: &[Option<usize>],
    taken: &[bool],
) -> Vec<(usize, usize)> {
    type Group = (Vec<usize>, Vec<usize>);
    let mut groups: HashMap<String, Group> = HashMap::new();
    for (at, k) in known.iter().enumerate().filter(|(at, _)| !taken[*at]) {
        if let (Some(_), Some(text)) = (
            k.due_at,
            undated(&k.external_id, &k.title, k.raw.as_deref()),
        ) {
            groups.entry(text).or_default().0.push(at);
        }
    }
    for (at, i) in lines
        .iter()
        .enumerate()
        .filter(|(at, _)| owner[*at].is_none())
    {
        if let Some(text) = undated(&i.external_id, &i.title, i.raw.as_deref()) {
            groups.entry(text).or_default().1.push(at);
        }
    }
    let mut out = Vec::new();
    for (rows, found) in groups.into_values() {
        let exchanged = found.iter().any(|line| {
            rows.iter().any(|row| {
                base(&known[*row].external_id) == base(&lines[*line].external_id)
                    && known[*row].due_at != lines[*line].due_at
            })
        });
        let pairs: Vec<(usize, usize)> = found
            .iter()
            .flat_map(|line| rows.iter().map(move |row| (*line, *row)))
            .filter(|(line, row)| known[*row].due_at == lines[*line].due_at)
            .collect();
        let once_line = |at: &usize| pairs.iter().filter(|(line, _)| line == at).count();
        let once_row = |at: &usize| pairs.iter().filter(|(_, row)| row == at).count();
        if exchanged
            && found
                .iter()
                .all(|at| once_line(at) == 1 || once_line(at) == 0 && !makes_a_task(&lines[*at]))
            && rows.iter().all(|at| {
                let k = &known[*at];
                once_row(at) == 1 || once_row(at) == 0 && (k.missing || !k.active)
            })
        {
            out.extend(pairs);
        }
    }
    out
}

/// A finished or retired task does not take a new deadline: the line is open and on another day.
fn new_round(k: &Known, line: &IncomingItem) -> bool {
    // The day as written: a new time zone or a new hour is not another day.
    let day = |raw: &Option<String>| {
        let raw: serde_json::Value = serde_json::from_str(raw.as_deref()?).ok()?;
        Some(fields(raw["line"].as_str()?).due?.0)
    };
    let (Some(old), Some(new)) = (k.due_at, line.due_at) else {
        return false;
    };
    k.ended
        && makes_a_task(line)
        && match (day(&k.raw), day(&line.raw)) {
            (Some(old), Some(new)) => old != new,
            // A table or a property. A day may have 23 hours.
            _ => (new - old).num_hours().abs() >= 23,
        }
}

/// What a checkbox line says without its dates and its priority: note, title, tags and other fields.
fn undated(id: &str, title: &str, raw: Option<&str>) -> Option<String> {
    if !key_of(id).starts_with("todo-") {
        return None;
    }
    let raw: serde_json::Value = serde_json::from_str(raw?).ok()?;
    let mut found = fields(raw["line"].as_str()?);
    found.tags.sort();
    // Written by the Tasks plugin when it makes or ticks the line.
    found
        .other
        .retain(|(k, _)| !matches!(k.as_str(), "completion" | "cancelled" | "created"));
    let rest = (found.tags, found.repeat, found.project, found.other);
    Some(format!("{}\n{title}\n{rest:?}", note_of(id)))
}

/// `Home.md` in `Home.md#todo-0123`.
pub fn note_of(external_id: &str) -> &str {
    external_id.rsplit_once('#').map_or(external_id, |(n, _)| n)
}

fn key_of(external_id: &str) -> &str {
    base(external_id).rsplit_once('#').map_or("", |(_, k)| k)
}

/// The id without what [`distinct_keys`] adds: `Home.md#todo-0123`.
fn base(external_id: &str) -> &str {
    let start = external_id.rfind('#').map_or(0, |at| at + 1);
    let end = external_id[start..]
        .match_indices('-')
        .nth(1)
        .map_or(external_id.len(), |(at, _)| start + at);
    &external_id[..end]
}

/// `22.11.2026 22:00`, `6.12.2026`, `30.11 → 11.12.2026` (due at the end of
/// the range: an exam period is not overdue while it runs).
/// Anything else (« Fin 2026 », « à confirmer ») is not a date: skipped.
fn parse_when(raw: &str, tz: Tz) -> Option<(DateTime<Utc>, bool)> {
    let raw = raw.trim();
    let when = match raw.split_once('→').or_else(|| raw.split_once("->")) {
        Some((_, end)) => end.trim(),
        None => raw,
    };
    let mut words = when.split_whitespace();
    let date_word = words.next()?;
    let parts: Vec<&str> = date_word.trim_end_matches('.').split('.').collect();
    let day: u32 = parts.first()?.parse().ok()?;
    let month: u32 = parts.get(1)?.parse().ok()?;
    let year: i32 = parts.get(2)?.parse().ok()?;
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    match words
        .next()
        .and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
    {
        Some(time) => Some((
            tz.from_local_datetime(&date.and_time(time))
                .earliest()?
                .with_timezone(&Utc),
            false,
        )),
        None => Some((end_of_day(date, tz)?, true)),
    }
}

/// All-day deadlines are due at 23:59 local, like tasks created with a date only.
pub(super) fn end_of_day(date: NaiveDate, tz: Tz) -> Option<DateTime<Utc>> {
    let t = NaiveTime::from_hms_opt(23, 59, 0)?;
    Some(
        tz.from_local_datetime(&date.and_time(t))
            .earliest()?
            .with_timezone(&Utc),
    )
}

/// Leading symbols (⚠️ 🔴 📄) and spaces dropped; empty titles rejected.
fn clean_title(raw: &str) -> Option<String> {
    let t = raw
        .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '«' && c != '(')
        .trim();
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return None;
    }
    Some(t.chars().take(TITLE_MAX).collect())
}

/// Stable id from the text, so a changed date updates the same task.
fn key(kind: &str, title: &str) -> String {
    // SHA-256, not `DefaultHasher`: the std hasher may change between Rust
    // releases, which would re-create every imported task after a rebuild.
    let digest = Sha256::digest(title.to_lowercase().as_bytes());
    format!("{kind}-{}", hex::encode(&digest[..8]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TZ: Tz = chrono_tz::Europe::Zurich;

    fn now() -> DateTime<Utc> {
        TZ.with_ymd_and_hms(2026, 12, 2, 12, 0, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    const HOME: &str = r"# Home
## ⏰ Échéances

| Quand | Quoi | Où |
|---|---|---|
| **22.11.2026 22:00** | ⚠️ **PDS — projet Exemple (162)** — en retard | [[Échéances projet Exemple\|Détails]] |
| **29.11.2026 22:00** | 🔴 **Rendu final MPD** — `.drawio` sur Moodle | [Moodle](https://moodle.example/x) |
| **30.11 → 11.12.2026** | **Examen oral 162** (semaines 14–15) | |
| **9.12.2026** | 📄 **Brochure sécurité (231)** — PDF imprimable | [[231 related]] |
| **Fin 2026** *(date à confirmer)* | **2 tests ECG** | |

## 🎓 Modules
| **122** | Introduction au scripting | |
- [ ] Rendre le dossier 293 📅 2026-12-16
- [x] Déjà fait 📅 2026-12-03
- [ ] Sans date
";

    /// Lines that create a task, as (key, title, due day).
    fn read(text: &str) -> Vec<Deadline> {
        extract("Home.md", &Note::parse(text), TZ, now())
            .into_iter()
            .filter(|d| !d.vault.only_known)
            .collect()
    }

    fn lines(note: &str, text: &str) -> Vec<IncomingItem> {
        items(note, &Note::parse(text), TZ, now(), None)
    }

    #[test]
    fn keys_are_stable_across_builds() {
        assert_eq!(key("todo", "Rendre le dossier"), "todo-98b3adec704742aa");
        assert_eq!(key("todo", "ÉCOLE"), key("todo", "école"));
    }

    #[test]
    fn reads_the_deadline_table_and_dated_checkboxes() {
        let found = read(HOME);
        let titles: Vec<&str> = found.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Rendu final MPD — .drawio sur Moodle",
                "Examen oral 162 (semaines 14–15)",
                "Brochure sécurité (231) — PDF imprimable",
                "Rendre le dossier 293",
                "Déjà fait",
            ]
        );
        // A checked box is the same deadline (same key), flagged done.
        assert_eq!(
            found.iter().map(|d| d.done).collect::<Vec<_>>(),
            [false, false, false, false, true]
        );
        assert_eq!(
            found[3].key,
            read("- [x] Rendre le dossier 293 📅 2026-12-16")[0].key
        );
        // 22.11 is more than 7 days old: skipped. Module table: not a deadline table.
        let mpd = &found[0];
        assert!(!mpd.all_day);
        assert_eq!(
            mpd.due
                .unwrap()
                .with_timezone(&TZ)
                .format("%d.%m %H:%M")
                .to_string(),
            "29.11 22:00"
        );
        assert_eq!(
            mpd.details,
            [
                "Où: [Moodle](https://moodle.example/x)",
                "Section: Home › ⏰ Échéances"
            ]
        );
        let oral = &found[1];
        assert!(oral.all_day);
        assert_eq!(
            oral.due
                .unwrap()
                .with_timezone(&TZ)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-12-11 23:59"
        );
        assert_eq!(
            found[3]
                .due
                .unwrap()
                .with_timezone(&TZ)
                .format("%Y-%m-%d")
                .to_string(),
            "2026-12-16"
        );
    }

    #[test]
    fn two_tasks_with_the_same_title_are_both_kept() {
        let found =
            read("- [ ] Rendre le rapport 📅 2026-12-08\n- [ ] Rendre le rapport 📅 2026-12-15");
        assert_eq!(found.len(), 2);
        assert_ne!(found[0].key, found[1].key);
    }

    #[test]
    fn keys_follow_the_text_not_the_date() {
        let a = read("## Échéances\n| 9.12.2026 | Brochure |  |");
        let b = read("## Échéances\n| 10.12.2026 | Brochure |  |");
        assert_eq!(a[0].key, b[0].key);
        assert_ne!(a[0].due, b[0].due);
    }

    #[test]
    fn items_are_tasks_with_category_and_labels() {
        let mut items = lines("Home.md", HOME);
        items.retain(|i| !i.vault.as_ref().unwrap().only_known);
        assert_eq!(items.len(), 5);
        assert!(items[4].done && !items[3].done);
        assert!(items.iter().all(|i| i.kind == "task" && i.due_at.is_some()));
        assert!(items[0].external_id.starts_with("Home.md#table-"));
        assert_eq!(items[0].category, None);
        assert!(items[0].body_md.as_deref().unwrap().contains("Home.md"));
    }

    #[test]
    fn a_french_server_gives_french_words() {
        with_lang(Lang::Fr, || {
            assert_eq!(default_category(), "École");
            let items = lines(
                "Home.md",
                "- [ ] A #due 📅 2099-12-08\n- [ ] B 📅 2099-12-09",
            );
            let labels: Vec<_> = items.iter().map(|item| item.labels.clone()).collect();
            assert_eq!(labels, [["obsidian", "échéance"], ["obsidian", "échéance"]]);
        });
        assert_eq!(in_both(default_category), ["School", "École"]);
        // The state of the box is a word of the hub too (#196).
        let states = || {
            let items = lines("Home.md", "- [/] A 📅 2099-12-08\n- [>] B 📅 2099-12-09");
            items
                .iter()
                .map(|i| i.labels[2].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(states(), ["in progress", "forwarded"]);
        assert_eq!(with_lang(Lang::Fr, states), ["en cours", "transférée"]);
    }

    fn days(found: &[Deadline]) -> Vec<(String, String)> {
        let day = |d: &Deadline| d.day.map_or("-".into(), |d| d.format("%d.%m").to_string());
        let mut out: Vec<_> = found.iter().map(|d| (day(d), d.key.clone())).collect();
        out.sort();
        out
    }

    #[test]
    fn the_oldest_of_two_same_titles_keeps_the_key_it_always_had() {
        let one = read("- [ ] Rapport 📅 2026-12-08");
        // The Tasks plugin writes the next occurrence above the one just ticked.
        let two = read("- [ ] Rapport 📅 2026-12-15\n- [x] Rapport 📅 2026-12-08");
        assert_eq!(two[1].key, one[0].key);
        let three = read(
            "- [ ] Rapport 📅 2026-12-22\n- [x] Rapport 📅 2026-12-15\n- [x] Rapport 📅 2026-12-08",
        );
        assert_eq!(days(&three)[..2], days(&two)[..]);
        // The order of the lines does not count, even for two equal ones.
        let swapped = read("- [x] Rapport 📅 2026-12-08\n- [ ] Rapport 📅 2026-12-15");
        assert_eq!(days(&swapped), days(&two));
        let twins = read("- [ ] Rapport 📅 2026-12-08\n- [ ] Rapport 📅 2026-12-08");
        assert_eq!(twins.len(), 2);
        assert_ne!(twins[0].key, twins[1].key);
    }

    #[test]
    fn a_better_title_keeps_the_key_of_the_old_one() {
        // Keys written by 0.3.3.1 for these lines.
        for (line, old_title, title) in [
            (
                "- [ ] Rendre le plan ⏫ #cours 📅 2026-12-16 🔁 every week",
                "Rendre le plan ⏫ #cours",
                "Rendre le plan",
            ),
            (
                "- [ ] Rendre @due(2026-12-16) au bureau",
                "Rendre",
                "Rendre au bureau",
            ),
            (
                "- [ ] Lire [[231|le cours]] 📅 2026-12-16",
                "Lire le cours",
                "Lire le cours",
            ),
        ] {
            let d = &read(line)[0];
            assert_eq!(d.title, title);
            assert_eq!(d.key, key("todo", old_title), "{line}");
            assert_eq!(d.vault.before.0, old_title);
        }
        let row = "## Échéances\n| 9.12.2026 | [[231\\|Brochure]] | [[A\\|b]] | B12 |";
        let d = &read(row)[0];
        assert_eq!(d.title, "Brochure");
        assert_eq!(d.key, key("table", "231\\"));
    }

    #[test]
    fn a_table_keeps_all_its_columns() {
        let found = read(
            "## Échéances\n| Quand | Quoi | Salle | Prof |\n|---|---|---|---|\n| 9.12.2026 | Oral | [[Plan\\|B12]] | A. |",
        );
        assert_eq!(
            found[0].details,
            ["Salle: [[Plan\\|B12]]\nProf: A.", "Section: Échéances"]
        );
    }

    #[test]
    fn a_task_line_gives_all_it_says() {
        let item = &lines(
            "Cours/Home.md",
            "# Projet\n## À faire\n1. [/] Rendre [[Plan#Fin|le plan]] ⏫ #cours/bd 📅 2026-12-16 ⏳ 2026-12-14 🛫 2026-12-10 🔁 every week [salle:: B12]\n   - [ ] Relire\n     - [x] Page 1\n   Une remarque",
        )[0];
        assert_eq!(item.title, "Rendre le plan");
        assert_eq!(item.labels, ["obsidian", "due", "cours/bd", "in progress"]);
        assert_eq!(
            item.body_md.as_deref(),
            Some(
                "Planned 14 Dec 2026\nStarts 10 Dec 2026\nRepeats in Obsidian: every week\nsalle: B12\nLinked notes: [[Plan]]\n- [ ] Relire\n- [x] Page 1\nUne remarque\n\nSection: Projet › À faire\n\nFrom the note “Cours/Home.md”."
            )
        );
        let vault = item.vault.as_ref().unwrap();
        assert_eq!(vault.priority, 2);
        assert_eq!(vault.scheduled, NaiveDate::from_ymd_opt(2026, 12, 14));
        assert_eq!(vault.start, NaiveDate::from_ymd_opt(2026, 12, 10));
        assert!(
            item.raw.as_deref().unwrap().contains("⏫"),
            "the sign is kept"
        );
    }

    #[test]
    fn a_dated_line_under_a_task_is_a_task_and_names_its_parent() {
        let found = read(
            "- [ ] Dossier 📅 2026-12-16\n\t- [ ] Plan 📅 2026-12-10\n\t- [ ] Photos\n- [ ] Autre 📅 2026-12-17",
        );
        let titles: Vec<_> = found.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(titles, ["Dossier", "Plan", "Autre"]);
        assert_eq!(found[1].details, ["Subtask of “Dossier”"]);
        assert!(found[0].details[0].contains("Photos"));
        assert!(found[2].details.is_empty());
    }

    #[test]
    fn code_comments_and_undated_lines_create_nothing() {
        let text = "```\n- [ ] Code 📅 2026-12-16\n```\n~~~md\n- [ ] Code 📅 2026-12-16\n~~~\n%%\n- [ ] Caché 📅 2026-12-16\n%%\n<!-- - [ ] Caché 📅 2026-12-16 -->\n- [ ] Sans date\n- [-] Annulée 📅 2026-12-16\n- [ ] Vieille 📅 2026-11-01\n- [ ] Fausse 📅 2026-13-45";
        assert_eq!(read(text), []);
        // The last four still speak for a task made earlier.
        let known = lines("Home.md", text);
        assert_eq!(known.len(), 4);
        assert!(known[1].vault.as_ref().unwrap().cancelled);
    }

    #[test]
    fn due_in_the_properties_is_one_task_and_date_is_not() {
        let note = |yaml: &str| lines("Cours/Exposé.md", &format!("---\n{yaml}\n---\nTexte"));
        let item =
            &note("due: 2026-12-16\npriority: high\ntags: [cours]\nproject: \"[[Projet A]]\"")[0];
        assert_eq!(item.external_id, "Cours/Exposé.md#note");
        assert_eq!(item.title, "Exposé");
        assert_eq!(item.vault.as_ref().unwrap().priority, 2);
        assert!(item.labels.contains(&"cours".to_string()));
        assert!(
            item.body_md
                .as_deref()
                .unwrap()
                .contains("Project: Projet A")
        );
        assert_eq!(
            lines("a.md", "---\ndue: 2026-12-16\n---\n# Mon exposé")[0].title,
            "Mon exposé"
        );
        assert_eq!(note("date: 2026-12-16"), []);
        assert_eq!(note("due: demain"), []);
        // Finished: it closes its task but never makes one.
        let done = &note("due: 2026-12-16\nstatus: done")[0];
        assert!(done.done && done.vault.as_ref().unwrap().only_known);
    }

    fn known(item_id: i64, line: &IncomingItem) -> Known {
        Known {
            item_id,
            external_id: line.external_id.clone(),
            title: line.title.clone(),
            raw: line.raw.clone(),
            due_at: line.due_at,
            active: true,
            ended: false,
            missing: false,
        }
    }

    fn plan(before: &[IncomingItem], after: &[IncomingItem], notes: &[&str]) -> Plan {
        let rows: Vec<Known> = (1..).zip(before).map(|(id, l)| known(id, l)).collect();
        reconcile(&rows, after, &notes.iter().map(|n| n.to_string()).collect())
    }

    #[test]
    fn an_edited_line_keeps_its_task() {
        let before = lines(
            "Home.md",
            "- [ ] Rapport 📅 2026-12-08\n- [ ] Oral 📅 2026-12-09",
        );
        let same = plan(&before, &before, &["Home.md"]);
        assert_eq!(same, Plan::default());
        let date = lines(
            "Home.md",
            "- [ ] Rapport 📅 2026-12-10\n- [ ] Oral 📅 2026-12-09",
        );
        assert_eq!(plan(&before, &date, &["Home.md"]), Plan::default());
        let title = lines(
            "Home.md",
            "- [ ] Rapport final 📅 2026-12-08\n- [ ] Oral 📅 2026-12-09",
        );
        let found = plan(&before, &title, &["Home.md"]);
        assert_eq!(found.renamed, [(1, title[0].external_id.clone())]);
        assert_eq!(found.gone, Vec::<i64>::new());
    }

    #[test]
    fn a_doubt_is_not_guessed() {
        let before = lines("Home.md", "- [ ] A 📅 2026-12-08\n- [ ] B 📅 2026-12-08");
        let after = lines("Home.md", "- [ ] C 📅 2026-12-08\n- [ ] D 📅 2026-12-08");
        let mut found = plan(&before, &after, &["Home.md"]);
        found.gone.sort();
        assert_eq!((found.renamed.len(), found.gone), (0, vec![1, 2]));
        // Another task written in place of the first one is not the first one renamed.
        let other = lines("Home.md", "- [ ] Z 📅 2026-12-20\n- [ ] B 📅 2026-12-08");
        assert_eq!(plan(&before, &other, &["Home.md"]).gone, [1]);
    }

    #[test]
    fn a_moved_note_keeps_its_tasks_and_a_copy_does_not_take_them() {
        let text = "- [ ] A 📅 2026-12-08";
        let (before, after) = (lines("a.md", text), lines("Archives/a.md", text));
        let moved = plan(&before, &after, &["Archives/a.md"]);
        assert_eq!(moved.renamed, [(1, after[0].external_id.clone())]);
        assert!(moved.gone.is_empty());
        let both: Vec<_> = before.iter().chain(&after).cloned().collect();
        assert_eq!(
            plan(&before, &both, &["a.md", "Archives/a.md"]),
            Plan::default()
        );
    }

    #[test]
    fn removing_the_oldest_of_two_same_titles_leaves_the_other_alone() {
        let before = lines("Home.md", "- [ ] A 📅 2026-12-15\n- [x] A 📅 2026-12-08");
        let after = lines("Home.md", "- [ ] A 📅 2026-12-15");
        let found = plan(&before, &after, &["Home.md"]);
        assert_eq!(found.gone, [2]);
        assert_eq!(
            found.renamed,
            [
                (1, after[0].external_id.clone()),
                (2, format!("{}-absente-2", before[1].external_id)),
            ]
        );
    }

    /// 0.3.3.1 skipped a line more than 7 days old before it looked for the same title:
    /// the newer line had the short key. It must not become a second task.
    #[test]
    fn a_task_whose_older_twin_was_skipped_is_not_duplicated() {
        let after = lines("Home.md", "- [ ] A 📅 2026-11-01\n- [ ] A 📅 2026-12-15");
        let row = Known {
            item_id: 1,
            external_id: after[0].external_id.clone(),
            title: after[0].title.clone(),
            raw: after[0].raw.clone(),
            due_at: after[1].due_at,
            active: true,
            ended: false,
            missing: false,
        };
        let found = reconcile(&[row], &after, &HashSet::from(["Home.md".to_string()]));
        assert_eq!(found.renamed, [(1, after[1].external_id.clone())]);
        assert!(found.gone.is_empty());
    }

    /// The task (position in `before`) that each line gets.
    fn owners(before: &[Known], after: &[IncomingItem]) -> Vec<Option<usize>> {
        owners_by(before, after, true)
    }

    fn owners_by(before: &[Known], after: &[IncomingItem], strict: bool) -> Vec<Option<usize>> {
        let plan = matching(
            before,
            after,
            &HashSet::from(["Home.md".to_string()]),
            strict,
        );
        let id = |k: &Known| {
            let new = plan.renamed.iter().find(|(id, _)| *id == k.item_id);
            new.map_or(k.external_id.clone(), |(_, name)| name.clone())
        };
        let kept = |k: &Known| !plan.gone.contains(&k.item_id);
        let owner = |l: &IncomingItem| {
            before
                .iter()
                .position(|k| kept(k) && id(k) == l.external_id)
        };
        after.iter().map(owner).collect()
    }

    fn rows(text: &str) -> Vec<Known> {
        let mut lines = lines("Home.md", text);
        lines.retain(makes_a_task);
        (1..).zip(&lines).map(|(id, l)| known(id, l)).collect()
    }

    #[test]
    fn a_line_whose_date_and_priority_change_keeps_its_task() {
        let check = |before: &str, after: &str, expected: &[Option<usize>]| {
            let found = owners(&rows(before), &lines("Home.md", after));
            assert_eq!(found, expected, "\n{before}\n->\n{after}");
        };
        let one = "- [ ] Report 📅 2026-12-10";
        check(one, "- [ ] Report ⏫ 📅 2026-12-12", &[Some(0)]);
        // Another subject or another field is another line, and two lines or two tasks are a doubt.
        check(
            "- [ ] Report #maths 📅 2026-12-10",
            "- [ ] Report #bio 📅 2026-12-19",
            &[None],
        );
        check(one, "- [ ] Report 🔁 every week ⏫ 📅 2026-12-12", &[None]);
        check(
            one,
            "- [ ] Report ⏫ 📅 2026-12-12\n- [ ] Report 🔽 📅 2026-12-14",
            &[None, None],
        );
        let two = "- [ ] Report 📅 2026-12-10\n- [ ] Report ⏫ 📅 2026-12-17";
        check(two, "- [ ] Report 🔽 📅 2026-12-19", &[None]);
        // Only the priorities changed, and one key went from a line to the other: the dates tell.
        check(
            two,
            "- [ ] Report 🔽 📅 2026-12-10\n- [ ] Report 📅 2026-12-17",
            &[Some(0), Some(1)],
        );
        check(
            two,
            "- [ ] Report 📅 2026-12-10\n- [ ] Report 🔽 📅 2026-12-19",
            &[Some(0), Some(1)],
        );
        // A line that makes no task does not count, whatever it is.
        for other in [
            "- [ ] Report",
            "- [-] Report 📅 2026-12-20",
            "- [ ] Report 📅 2026-11-01",
        ] {
            check(
                &format!("{other}\n- [ ] Report ⏫ 📅 2026-12-10"),
                &format!("{other}\n- [ ] Report 🔽 📅 2026-12-12"),
                &[None, Some(0)],
            );
        }
        check(
            &format!("- [ ] Report\n{one}"),
            "- [ ] Report\n- [ ] Report 📅 2026-12-12",
            &[None, Some(0)],
        );
        check(
            &format!("- [-] Report 📅 2026-12-20\n{one}"),
            "- [-] Report 📅 2026-12-20\n- [ ] Report 📅 2026-12-12",
            &[None, Some(0)],
        );
    }

    /// Every note of one or two lines with the same title, beside a line without a task, and every edit of it.
    /// The last pass changes one thing only: a task that lost its line and a new line, alone with the same
    /// text, are one task. An inactive task has no part in it, so it shows what the other passes do.
    #[test]
    fn the_last_pass_only_joins_a_lost_task_and_a_new_line() {
        /// Day, priority, tag.
        type Line = (i64, bool, bool);
        let mut all: Vec<Line> = Vec::new();
        for day in [8, 15, 22] {
            all.extend([
                (day, false, false),
                (day, true, false),
                (day, false, true),
                (day, true, true),
            ]);
        }
        let write = |(day, priority, tag): &Line| {
            let signs = [(*priority, "⏫ "), (*tag, "#maths ")];
            let signs: String = signs.iter().filter(|s| s.0).map(|s| s.1).collect();
            format!("- [ ] Report {signs}📅 2026-12-{day:02}")
        };
        let mut notes: Vec<Vec<Line>> = all.iter().map(|a| vec![*a]).collect();
        notes.extend(all.iter().flat_map(|a| all.iter().map(|b| vec![*a, *b])));
        let mut read: HashMap<String, Vec<IncomingItem>> = HashMap::new();
        let mut joined = 0;
        for before in &notes {
            // Each line after the edit, with the position of the line it was.
            let mut edits: Vec<Vec<(usize, Line)>> = Vec::new();
            let same: Vec<_> = before.iter().copied().enumerate().collect();
            for at in 0..before.len() {
                for new in &all {
                    let mut after = same.clone();
                    after[at].1 = *new;
                    edits.push(vec![after[at]]);
                    edits.push(after);
                }
                edits.push(same.iter().filter(|(n, _)| *n != at).copied().collect());
            }
            for days in [-7, -1, 1, 7] {
                edits.push(
                    same.iter()
                        .map(|(n, l)| (*n, (l.0 + days, l.1, l.2)))
                        .collect(),
                );
            }
            edits.sort();
            edits.dedup();
            for other in [
                "Texte",
                "- [ ] Report",
                "- [-] Report 📅 2026-12-20",
                "- [ ] Report 📅 2026-11-01",
            ] {
                let text = |note: &[Line]| {
                    let lines = note.iter().map(write);
                    [other.to_string()]
                        .into_iter()
                        .chain(lines)
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let active = rows(&text(before));
                let mut inactive = active.clone();
                inactive.iter_mut().for_each(|k| k.active = false);
                for edit in &edits {
                    let edited: Vec<Line> = edit.iter().map(|(_, line)| *line).collect();
                    let after = text(&edited);
                    let lines = read
                        .entry(after.clone())
                        .or_insert_with(|| lines("Home.md", &after));
                    let old = owners_by(&inactive, lines, false);
                    let mut expected = old.clone();
                    for tag in [false, true] {
                        let has = |raw: &Option<String>| {
                            raw.as_deref().unwrap().contains("#maths") == tag
                        };
                        // An old pass gave a task of this text another line than its own: no guess after that.
                        let moved = old.iter().zip(lines.iter()).any(|(row, line)| {
                            row.is_some_and(|row| {
                                has(&active[row].raw)
                                    && (active[row].due_at != line.due_at || !has(&line.raw))
                            })
                        });
                        let lost: Vec<_> = (0..active.len())
                            .filter(|at| !old.contains(&Some(*at)) && has(&active[*at].raw))
                            .collect();
                        let new: Vec<_> = (0..lines.len())
                            .filter(|at| {
                                old[*at].is_none()
                                    && makes_a_task(&lines[*at])
                                    && has(&lines[*at].raw)
                            })
                            .collect();
                        // 8 and 15 are now 1 and 8: one edit, or both lines moved.
                        let both = |row: usize, line: usize| {
                            old.iter().flatten().any(|other| {
                                let day =
                                    |due: Option<DateTime<Utc>>| due.unwrap().timestamp() / 86_400;
                                let other = &active[*other];
                                has(&other.raw)
                                    && day(lines[line].due_at) - day(other.due_at)
                                        == day(other.due_at) - day(active[row].due_at)
                            })
                        };
                        if let (false, [row], [line]) = (moved, lost.as_slice(), new.as_slice())
                            && !both(*row, *line)
                        {
                            expected[*line] = Some(*row);
                            joined += 1;
                        }
                    }
                    let found = owners_by(&active, lines, false);
                    let story = format!("\n{}\n->\n{after}\n{edit:?}", text(before));
                    assert_eq!(found, expected, "{story}");
                    // Two tasks with the same text: the last pass never gives one the line of the other. The first
                    // line of the note is not one of them; two lines that are now equal are the same.
                    let two = before.len() == 2 && before[0].2 == before[1].2;
                    for (at, (was, line)) in edit.iter().enumerate() {
                        let now = found[found.len() - edit.len() + at];
                        if two && now.is_some() && now != old[old.len() - edit.len() + at] {
                            let equal = edit.iter().any(|(n, l)| Some(*n) == now && l == line);
                            assert!(
                                now == Some(*was) || equal || before[0] == before[1],
                                "{story}\n{found:?}"
                            );
                        }
                    }
                }
            }
        }
        assert!(joined > 0);
    }

    /// The table, the properties and an hour have their own way to say a day.
    #[test]
    fn a_finished_task_takes_another_day_only_with_a_ticked_line() {
        let row =
            |day: &str| format!("## Échéances\n| Quand | Quoi |\n|---|---|\n| {day} | Report |");
        let one = "- [ ] Report 📅 2026-12-10";
        for (before, after, kept) in [
            (one, "- [ ] Report 📅 2026-12-17", false),
            (one, "- [ ] Report ⏫ 📅 2026-12-17", false),
            (one, "- [x] Report 📅 2026-12-17", true),
            (one, "- [-] Report 📅 2026-12-17", true),
            (one, "- [ ] Report", true),
            (one, "- [ ] Report 📅 2026-12-10 08:00", true),
            (one, "- [ ] Report 📅 2026-12-11 08:00", false),
            (&row("10.12.2026"), &row("10.12.2026 08:00"), true),
            (&row("10.12.2026"), &row("11.12.2026"), false),
            (
                "---\ndue: 2026-12-10\n---",
                "---\ndue: 2026-12-17\n---",
                false,
            ),
        ] {
            let mut tasks = rows(before);
            (tasks[0].active, tasks[0].ended) = (false, true);
            let found = owners(&tasks, &lines("Home.md", after));
            assert_eq!(found, [kept.then_some(0)], "\n{before}\n->\n{after}");
        }
    }

    /// Every note of one or two dated lines with the same title, their tasks open or finished, beside a line
    /// without a task, and every edit of it. Unlike `reconcile`, this test knows which line was which.
    #[test]
    fn a_line_never_takes_the_task_of_another_one() {
        // `cargo test -p helvyx-ingest never_takes -- --nocapture` shows the table.
        let others = [
            "Texte",
            "- [ ] Report",
            "- [-] Report 📅 2026-12-20",
            "- [ ] Report 📅 2026-11-01",
        ];
        let mut table = Table::new();
        std::thread::scope(|scope| {
            let parts: Vec<_> = others
                .iter()
                .enumerate()
                .flat_map(|other| (0..3).map(move |part| (other, part)))
                .map(|(other, part)| scope.spawn(move || every_edit_beside(other, part)))
                .collect();
            for part in parts {
                for (row, counts) in part.join().unwrap() {
                    let sum = table.entry(row).or_default();
                    (0..7).for_each(|at| sum[at] += counts[at]);
                }
            }
        });
        println!(
            "| edit | tasks | right | new task | wrong task | right now | new now | wrong now | of these, between dated lines |"
        );
        println!("|---|---|---|---|---|---|---|---|---|");
        for ((edit, tasks), n) in &table {
            let n = n.map(|n| n.to_string()).join(" | ");
            println!("| {edit} | {tasks} | {n} |");
        }
    }

    /// Edit and state of the tasks: lines right, new task, wrong task without the two rules, the same with them,
    /// and the last wrong ones where the line without a task has no part.
    type Table = std::collections::BTreeMap<(&'static str, &'static str), [usize; 7]>;

    /// `part`: one third of the notes, for a thread of its own.
    fn every_edit_beside((beside, other): (usize, &&str), part: usize) -> Table {
        /// Day, sign of the priority, tag, ticked.
        type Line = (i64, &'static str, bool, bool);
        /// Kind of edit, and each line after it with the position of the line it was.
        type Edit = (&'static str, Vec<(usize, Line)>);
        const SIGNS: [&str; 3] = ["", "⏫ ", "🔽 "];
        const RIGHT: usize = 0;
        const NEW: usize = 1;
        const WRONG: usize = 2;
        let text = |lines: &[Line]| {
            let mut out = other.to_string();
            for (day, sign, tag, ticked) in lines {
                let mark = if *ticked { 'x' } else { ' ' };
                let tag = if *tag { "#maths " } else { "" };
                out += &format!("\n- [{mark}] Report {sign}{tag}📅 2026-12-{day:02}");
            }
            out
        };
        let mut all: Vec<Line> = Vec::new();
        for day in [8, 15, 22] {
            for sign in SIGNS {
                for tag in [false, true] {
                    all.extend([(day, sign, tag, false), (day, sign, tag, true)]);
                }
            }
        }
        let first = all.iter().filter(|l| !l.3 && l.1 != SIGNS[2]);
        let mut notes: Vec<Vec<Line>> = first.clone().map(|a| vec![*a]).collect();
        for (i, a) in first.clone().enumerate() {
            for (j, b) in first.clone().enumerate() {
                // Every pair, beside one of the four other lines in turn. All of them passed too, but take four times as long.
                if (i + j + j / 4) % 4 == beside {
                    notes.push(vec![*a, *b]);
                }
            }
        }
        let mut read: HashMap<String, Vec<IncomingItem>> = HashMap::new();
        let mut table = Table::new();
        for before in notes.iter().skip(part).step_by(3) {
            let same: Vec<(usize, Line)> = before.iter().copied().enumerate().collect();
            let mut edits: Vec<Edit> = Vec::new();
            for at in 0..before.len() {
                for new in all.iter().filter(|new| **new != before[at]) {
                    let mut after = same.clone();
                    after[at].1 = *new;
                    edits.push(("one line changed", after));
                }
                let left = same.iter().filter(|(n, _)| *n != at).copied().collect();
                edits.push(("one line deleted", left));
            }
            if let [a, b] = before.as_slice() {
                for (x, y) in SIGNS.iter().flat_map(|x| SIGNS.map(|y| (*x, y))) {
                    if x != a.1 && y != b.1 {
                        let after = vec![(0, (a.0, x, a.2, a.3)), (1, (b.0, y, b.2, b.3))];
                        edits.push(("both priorities changed", after));
                    }
                }
            }
            for days in [-7, -1, 1, 7] {
                let after = same.iter().map(|(n, l)| (*n, (l.0 + days, l.1, l.2, l.3)));
                edits.push(("all lines moved", after.collect()));
            }
            // The same note after two different edits: nothing can tell them apart.
            let mut alike: HashMap<String, Vec<Edit>> = HashMap::new();
            for edit in edits {
                let after: Vec<Line> = edit.1.iter().map(|(_, line)| *line).collect();
                alike.entry(text(&after)).or_default().push(edit);
            }
            let open = rows(&text(before));
            for finished in 0..1 << before.len() {
                let ended = |at: usize| finished >> at & 1 == 1;
                let mut tasks = open.clone();
                for (at, task) in tasks.iter_mut().enumerate() {
                    (task.active, task.ended) = (!ended(at), ended(at));
                }
                let state = ["all open", "one or two finished"][usize::from(finished > 0)];
                for (after, edits) in &alike {
                    let lines = read
                        .entry(after.clone())
                        .or_insert_with(|| lines("Home.md", after));
                    let results = |found: &[Option<usize>], edit: &[(usize, Line)]| -> Vec<usize> {
                        let (others, found) = found.split_at(found.len() - edit.len());

                        let result = |((was, line), got): (&(usize, Line), &Option<usize>)| {
                            let new_round =
                                |at: usize| ended(at) && !line.3 && line.0 != before[at].0;
                            let Some(got) = *got else {
                                return if new_round(*was) { RIGHT } else { NEW };
                            };
                            // Two lines that were equal, or are now, are the same.
                            let twin = edit.contains(&(got, *line)) || before[got] == before[*was];
                            if (got == *was || twin) && !new_round(got) {
                                RIGHT
                            } else {
                                WRONG
                            }
                        };
                        // The line without a task takes none.
                        let other = others
                            .iter()
                            .map(|got| if got.is_none() { RIGHT } else { WRONG });
                        edit.iter().zip(found).map(result).chain(other).collect()
                    };
                    let old = owners_by(&tasks, lines, false);
                    let now = owners_by(&tasks, lines, true);
                    let was_right = |(_, edit): &Edit| !results(&old, edit).contains(&WRONG);
                    let story = || {
                        let before = text(before);
                        format!(
                            "\n{before}\n->\n{after}\nfinished {finished:02b}, {old:?} then {now:?}\n{edits:?}"
                        )
                    };
                    // What was right for one of the edits stays exactly as it was.
                    let keep = edits.iter().any(was_right);
                    assert!(!keep || old == now, "{}", story());
                    for (kind, edit) in edits {
                        let counts = table.entry((*kind, state)).or_default();
                        let is = results(&now, edit);
                        for (was, is) in results(&old, edit).into_iter().zip(&is) {
                            counts[was] += 1;
                            counts[3 + is] += 1;
                        }
                        let dated = is[..edit.len()].iter().filter(|r| **r == WRONG);
                        counts[6] += dated.count();
                        // The two faults. On one day, nothing says which of the two lines is which.
                        let days = edit.len() == 2 && before[0].0 != before[1].0;
                        if *kind == "both priorities changed" && days {
                            assert!(!is.contains(&WRONG), "{}", story());
                        }
                        let found = &now[now.len() - edit.len()..];
                        for ((_, line), got) in edit.iter().zip(found) {
                            let new_round =
                                |at: usize| ended(at) && !line.3 && line.0 != before[at].0;
                            assert!(!got.is_some_and(new_round), "{}", story());
                        }
                    }
                }
            }
        }
        table
    }
}
