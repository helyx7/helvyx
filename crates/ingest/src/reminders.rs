//! Reminder generation, daily digest and the notification dispatcher.
//!
//! Every row of `notifications` is one push. Generation is idempotent thanks
//! to the unique `dedupe_key`; dispatch claims a row (`sending`) before the
//! network call. Together they guarantee a reminder is never sent twice, even
//! across restarts.

use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use helvyx_core::config::{KindSettings, parse_hhmm};
use helvyx_core::ics::{all_day_end, whole_days_end};
use helvyx_core::lang::{plural, tr};
use helvyx_core::notifications::{
    self as store, ACTION_COMPLETE, ACTION_IGNORE, ACTION_REMIND_AGAIN, ACTION_SNOOZE_HOUR,
    ACTION_SNOOZE_TOMORROW, ActionTarget,
};
use helvyx_core::recurrence::{Series, Stored};
use helvyx_core::stamp::Stamp;
use helvyx_notify::{Action, Delivery, Notice, Notifier, local_to_utc, public_text};
use sqlx::{AssertSqlSafe, PgPool};

/// Failed sends are retried this many times in total, then marked `failed`.
const MAX_ATTEMPTS: i64 = 3;
/// The digest is only generated this long after `digest_time` (a server that
/// boots in the evening must not send a "morning" summary).
const DIGEST_WINDOW_MINUTES: i64 = 240;
/// Overdue pushes are only generated for deadlines missed recently.
const OVERDUE_LOOKBACK_DAYS: i64 = 7;
/// Key of the morning push of a whole-day event (it had a lead of 30 minutes at first).
const ALL_DAY_KEY: &str = "30";
/// A reminder set « À l'heure » is still sent this long after the start.
const AT_START_GRACE_MINUTES: i64 = 10;
/// « Rappeler 10 min », and how long after that the push is still worth sending.
const REMIND_AGAIN_MINUTES: i64 = 10;
const REMIND_AGAIN_GRACE_MINUTES: i64 = 60;
/// `tasks.priority` of « Très importante ».
const VERY_IMPORTANT: i64 = 3;
/// Longest description carried in a push body (public topic: keep it short).
const DESCRIPTION_MAX: usize = 500;
/// Only this much of a description is read for its Markdown: a huge imported body stays cheap.
const MARKDOWN_MAX: usize = 20_000;

/// A snoozed task: id, item id, title, due, remind at, description, all-day flag, row version, words shown.
type SnoozedRow = (
    i64,
    Option<i64>,
    String,
    Option<DateTime<Utc>>,
    Stamp,
    Option<String>,
    bool,
    String,
    String,
);
/// A task due soon: id, item id, title, due, description, all-day flag, row version, words shown.
type DueRow = (
    i64,
    Option<i64>,
    String,
    DateTime<Utc>,
    Option<String>,
    bool,
    String,
    String,
);
/// An event for the digest: title, start, end, all-day flag, place, rule and its zone, extra and deleted occurrences.
type DigestEventRow = (
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
/// The task's own description, else its item body; '' (cleared) gives NULL.
/// Same rule as the API (`TASK_SELECT` in helvyx-server).
const TASK_DESCRIPTION_SQL: &str = "CASE WHEN tasks.description IS NULL
    THEN (SELECT body_md FROM items WHERE items.id = tasks.item_id)
    ELSE NULLIF(tasks.description, '') END";
/// True while the item `$1` of a push is there. Asked by each insert below before it locks the task or
/// the event: item first, the order of the sync and of the removal of a source, so no deadlock.
const ITEM_LOCKED_SQL: &str =
    "($1::bigint IS NULL OR EXISTS (SELECT 1 FROM items WHERE id = $1 FOR KEY SHARE))";
/// Description of an event `e`, else its item body.
const EVENT_DESCRIPTION_SQL: &str = "coalesce(NULLIF(e.description, ''),
    (SELECT body_md FROM items WHERE items.id = e.item_id))";

/// Fingerprint of what a push shows of its task: kept in `notifications.actions`, a column nothing else
/// uses, and compared again before the send. The flag stays 0 or 1 here, as in the pushes that already wait.
fn task_shown() -> String {
    format!(
        "md5(ROW(tasks.title, tasks.due_at, tasks.due_all_day::int, {TASK_DESCRIPTION_SQL})::text)"
    )
}

/// The same for an event `e`. Without its deleted and extra dates: whoever writes them drops the waiting pushes.
fn event_shown() -> String {
    format!(
        "md5(ROW(e.title, e.location, e.start_at, e.all_day::int, e.rrule, e.rrule_tz, {EVENT_DESCRIPTION_SQL})::text)"
    )
}

/// True while a waiting push `n` still says the truth: its task is active, its event is shown, and what it
/// shows of them has not changed. A push of an older version has no fingerprint: only the state counts.
/// Other pushes always pass: health, and the digest, which [`refresh_digest`] has just written again.
fn still_true() -> String {
    format!(
        "CASE
         WHEN n.dedupe_key LIKE 'task:%' THEN EXISTS (
             SELECT 1 FROM tasks WHERE tasks.id = n.task_id AND tasks.trashed_at IS NULL AND NOT tasks.purged
               AND (tasks.status = 'open' OR (tasks.status = 'late' AND n.dedupe_key LIKE 'task:%:remind:%'))
               AND coalesce(n.actions = {}, true))
         WHEN n.dedupe_key LIKE 'event:%' THEN EXISTS (
             SELECT 1 FROM events e WHERE e.id = n.event_id
               AND NOT e.hidden AND e.trashed_at IS NULL AND NOT e.archived
               AND coalesce(n.actions = {}, true))
         ELSE true END",
        task_shown(),
        event_shown()
    )
}

/// Removes the waiting pushes that no longer say the truth: their keys are free, the next pass decides again.
/// What the user asked for has no other trace, so a « Me rappeler » goes back to its task (the time is in
/// its key), and the pass rewrites a « Rappeler 10 min ».
async fn drop_outdated(pool: &PgPool) -> Result<()> {
    let still_true = still_true();
    let mut tx = pool.begin().await?;
    // The tasks to give a time back to, before their pushes: the order of a snooze. The next statement then
    // sees what the user has just saved, a cancelled reminder too.
    let locked: Vec<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT id FROM tasks WHERE id IN (
             SELECT task_id FROM notifications n
             WHERE status = 'pending' AND dedupe_key LIKE 'task:%:remind:%' AND NOT ({still_true}))
         ORDER BY id FOR NO KEY UPDATE"
    )))
    .fetch_all(&mut *tx)
    .await?;
    // A « Me rappeler » outdated since then waits for the next call: its task is not locked.
    sqlx::query(AssertSqlSafe(format!(
        "WITH outdated AS MATERIALIZED (
             SELECT id, task_id, dedupe_key FROM notifications n
             WHERE status = 'pending' AND dedupe_key NOT LIKE 'event:%:again%' AND NOT ({still_true})
               AND (dedupe_key NOT LIKE 'task:%:remind:%' OR task_id IS NULL OR task_id = ANY($1))),
         asked AS (
             UPDATE tasks t SET remind_at = split_part(o.dedupe_key, ':remind:', 2)::timestamptz
             FROM outdated o
             WHERE t.id = o.task_id AND o.dedupe_key LIKE 'task:%:remind:%' AND t.remind_at IS NULL
               AND t.status IN ('open', 'late') AND t.trashed_at IS NULL AND NOT t.purged)
         DELETE FROM notifications
         WHERE status = 'pending' AND id IN (SELECT id FROM outdated)"
    )))
    .bind(&locked)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Position of the first `close` that has no `open` before it in `chars`.
fn unmatched(chars: impl Iterator<Item = (usize, char)>, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in chars {
        if c == open {
            depth += 1;
        } else if c == close {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

/// Length of a link address, its `)` included, in the text after `](`. Without a `)`, the address stops at
/// the first space: it never takes the text or the link that follows.
fn address_len(rest: &str) -> usize {
    let rest = rest.lines().next().unwrap_or("");
    // `<an address with spaces>`
    let start = match rest.starts_with('<') {
        true => rest.find('>').map_or(0, |i| i + 1),
        false => 0,
    };
    let end = rest[start..]
        .find(char::is_whitespace)
        .map_or(rest.len(), |i| start + i);
    let word = &rest[start..end];
    if let Some(close) = unmatched(word.char_indices(), '(', ')') {
        return start + close + 1;
    }
    // A title, or spaces in the address: the `)` comes later, before any other bracket.
    match rest[end..].find(['(', '[', ')']).map(|i| end + i) {
        Some(close) if !word.contains(')') && rest[close..].starts_with(')') => close + 1,
        _ => end,
    }
}

/// `[label](url)` and `![label](url)` give `label`; `[[target|alias]]` gives `alias`, `[[target]]` `target`.
/// Inline code keeps its text (`tab[i](x)`).
fn strip_links(text: &str) -> String {
    let in_code = |s: &str, i: usize| code_spans(s).iter().any(|span| span.contains(&i));
    let mut s = text.to_string();
    let mut from = 0;
    while let Some(mid) = s[from..].find("](").map(|i| from + i) {
        let end = mid + 2 + address_len(&s[mid + 2..]);
        // `public_text` finds `https://` glued to a label, but not `www.`: that address goes, even in code.
        if in_code(&s, mid) && !s[mid..end].to_lowercase().contains("www.") {
            from = mid + 2;
            continue;
        }
        let Some(open) = unmatched(s[..mid].char_indices().rev(), ']', '[') else {
            // Not a link, but still an address.
            s.replace_range(mid..end, "");
            from = mid;
            continue;
        };
        let label = s[open + 1..mid].to_string();
        from = open - usize::from(s[..open].ends_with('!'));
        s.replace_range(from..end, &label);
    }
    let mut from = 0;
    while let Some(start) = s[from..].find("[[").map(|i| from + i) {
        if in_code(&s, start) {
            from = start + 2;
            continue;
        }
        // On one line only: `names_a_secret` reads the target line by line.
        let line = s[start..].lines().next().unwrap_or("");
        let Some(len) = line.find("]]") else {
            from = start + line.len();
            continue;
        };
        let inner = &s[start + 2..start + len];
        let label = inner.rsplit('|').next().unwrap_or(inner).to_string();
        let first = start - usize::from(s[..start].ends_with('!'));
        s.replace_range(first..start + len + 2, &label);
    }
    s
}

/// Inline code: from a run of backticks to the next run of the same length.
fn code_spans(s: &str) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, _) in s.match_indices('`') {
        match runs.last_mut() {
            Some(run) if run.end == i => run.end += 1,
            _ => runs.push(i..i + 1),
        }
    }
    let mut spans = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        let close = (i + 1..runs.len()).find(|j| runs[*j].len() == runs[i].len());
        if let Some(j) = close {
            spans.push(runs[i].start..runs[j].end);
            i = j;
        }
        i += 1;
    }
    spans
}

/// Removes the pairs of `mark` that frame a text, except in inline code. As in Markdown, a mark next to a
/// space frames nothing (`2 * 3`), nor does an underscore inside a word (`file_name_v2`).
fn strip_emphasis(s: &str, mark: &str) -> String {
    let gap = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let in_word = |c: Option<char>| mark.starts_with('_') && c.is_some_and(char::is_alphanumeric);
    let code = code_spans(s);
    let mut cuts = Vec::new();
    let mut open: Option<usize> = None;
    for (i, _) in s.match_indices(mark) {
        if code.iter().any(|span| span.contains(&i)) {
            continue;
        }
        let before = s[..i].chars().next_back();
        let after = s[i + mark.len()..].chars().next();
        let framed = open.filter(|o| {
            let inside = &s[o + mark.len()..i];
            !gap(before) && !in_word(after) && inside.chars().any(|c| !mark.contains(c))
        });
        if let Some(start) = framed {
            cuts.extend([start, i]);
            open = None;
        } else if !gap(after) && !in_word(before) {
            open = Some(i);
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    for cut in cuts {
        out.push_str(&s[from..cut]);
        from = cut + mark.len();
    }
    out + &s[from..]
}

/// True when `public_text` drops this line for a password or a meeting code. The address of a link counts
/// (`[[Mot de passe wifi|Wifi]] : 1234`), also written with `%20`. So does a word cut by marks, in inline
/// code too (`pass**word**`), but `_` inside a word stays: `cmd_path` does not name `mdp`.
fn names_a_secret(line: &str) -> bool {
    let line = percent_encoding::percent_decode_str(line)
        .decode_utf8_lossy()
        .replace(['\n', '\r'], " ");
    // The leading word survives unless the whole line is dropped.
    let dropped = |line: &str| public_text(&format!("x {line}"), 1).is_empty();
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let unmarked: String = line
        .char_indices()
        .filter(|(i, c)| match c {
            '*' | '`' => false,
            '_' => word(line[..*i].chars().next_back()) && word(line[i + 1..].chars().next()),
            _ => true,
        })
        .map(|(_, c)| c)
        .collect();
    dropped(&line) || dropped(&unmarked)
}

/// Markdown of a task description to plain text. Not `obsidian_parse::plain`: that one makes the keys of
/// imported tasks, and drops every `*`.
fn plain_description(raw: &str) -> String {
    let raw: String = raw.chars().take(MARKDOWN_MAX).collect();
    // Links and emphasis may run over the lines of one paragraph, not further.
    let mut paragraphs: Vec<String> = Vec::new();
    let mut open = false;
    // Before the links go: their address may be what names the secret.
    for line in raw.lines().filter(|l| !names_a_secret(l)) {
        let mut text = line.trim();
        while let Some(quoted) = text.strip_prefix('>') {
            text = quoted.trim_start();
        }
        let after_marks = text.trim_start_matches('#');
        let heading = (1..=6).contains(&(text.len() - after_marks.len()))
            && (after_marks.is_empty() || after_marks.starts_with(char::is_whitespace));
        if heading {
            text = after_marks.trim_start();
        }
        let item = text
            .strip_prefix(['-', '*', '+'])
            .filter(|rest| rest.starts_with(char::is_whitespace));
        if let Some(task) = item.and_then(|rest| {
            ["[ ]", "[x]", "[X]"]
                .iter()
                .find_map(|mark| rest.trim_start().strip_prefix(mark))
                .filter(|task| task.is_empty() || task.starts_with(char::is_whitespace))
        }) {
            text = task.trim_start();
        }
        let blank = text.is_empty();
        match paragraphs.last_mut() {
            Some(last) if open && !heading && item.is_none() && !blank => {
                last.push('\n');
                last.push_str(text);
            }
            _ => paragraphs.push(text.to_string()),
        }
        open = !heading && !blank;
    }
    paragraphs
        .into_iter()
        .map(|text| {
            ["**", "__", "*", "_"]
                .iter()
                .fold(strip_links(&text), |text, mark| strip_emphasis(&text, mark))
                .replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Appends the description of a task to a push body, if there is one. `public_text` comes last: it must
/// see `password`, not `pass**word**`.
fn with_description(body: String, description: Option<&str>) -> String {
    match description
        .map(|d| public_text(&plain_description(d), DESCRIPTION_MAX))
        .filter(|d| !d.is_empty())
    {
        Some(d) => format!("{body}\n{d}"),
        None => body,
    }
}

pub fn task_link(base_url: &str, task_id: i64) -> String {
    format!("{}/?task={task_id}", base_url.trim_end_matches('/'))
}

pub fn today_link(base_url: &str) -> String {
    format!("{}/?view=today", base_url.trim_end_matches('/'))
}

/// Dedupe key of the overdue push. Whole seconds, UTC, "+00:00". Keep this format:
/// the keys already stored are what prevents a second push.
pub fn overdue_key(task_id: i64, due: DateTime<Utc>) -> String {
    format!(
        "task:{task_id}:{}:overdue",
        due.format("%Y-%m-%dT%H:%M:%S+00:00")
    )
}

/// True when a task due in `days_until` days should produce a reminder.
/// Day 0 always reminds, even if the user configured only 7/3/1.
pub fn reminder_due(days_until: i64, leads: &[i64]) -> bool {
    days_until == 0 || leads.contains(&days_until)
}

/// What a reminder looks like: (title, body, priority, tag).
fn reminder_text(
    title: &str,
    days: i64,
    due_local: DateTime<Tz>,
    all_day: bool,
) -> (String, String, i64, &'static str) {
    // A task with a date only is stored at 23:59: nobody chose that hour.
    let hour = if all_day {
        String::new()
    } else {
        due_local.format(tr(" at %H:%M", " à %H:%M")).to_string()
    };
    let date = due_local.format(tr("%-d %b", "%d.%m"));
    match days {
        0 => (
            tr!("Today: {title}", "Aujourd'hui : {title}"),
            tr!("Due today{hour}.", "Échéance aujourd'hui{hour}."),
            4,
            "alarm_clock",
        ),
        1 => (
            tr!("Tomorrow: {title}", "Demain : {title}"),
            tr!(
                "Due tomorrow ({date}){hour}.",
                "Échéance demain ({date}){hour}."
            ),
            4,
            "hourglass_flowing_sand",
        ),
        n => (
            tr!("In {n} days: {title}", "Dans {n} jours : {title}"),
            tr!(
                "Due on {} {date}{hour}.",
                "Échéance le {} {date}{hour}.",
                weekday_name(due_local.weekday())
            ),
            3,
            "date",
        ),
    }
}

/// "45 min", "3 h", "2 days" (or "2 jours" in French).
fn duration_words(minutes: i64) -> String {
    match minutes {
        m if m >= 2 * 24 * 60 => {
            let days = m / (24 * 60);
            tr!("{days} days", "{days} jours")
        }
        m if m >= 2 * 60 => format!("{} h", m / 60),
        m => format!("{m} min"),
    }
}

fn weekday_name(d: chrono::Weekday) -> &'static str {
    use chrono::Weekday::*;
    match d {
        Mon => tr("Monday", "lundi"),
        Tue => tr("Tuesday", "mardi"),
        Wed => tr("Wednesday", "mercredi"),
        Thu => tr("Thursday", "jeudi"),
        Fri => tr("Friday", "vendredi"),
        Sat => tr("Saturday", "samedi"),
        Sun => tr("Sunday", "dimanche"),
    }
}

/// An error-level health problem is alerted once it lasts this long.
const HEALTH_GRACE_MINUTES: i64 = 60;
/// And at most once per this many hours while it lasts.
const HEALTH_REALERT_HOURS: i64 = 24;

/// Rows a reminder insert added. None when its task, event or item was deleted for good since the pass
/// read it: that one is skipped, the others still get theirs.
fn unless_deleted(result: sqlx::Result<sqlx::postgres::PgQueryResult>) -> sqlx::Result<usize> {
    match result {
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Ok(0),
        result => Ok(result?.rows_affected() as usize),
    }
}

/// Create upcoming reminders and one overdue push for open tasks.
///
/// Idempotent: the due-date-specific dedupe key makes a second run a no-op,
/// and rescheduling a task produces new keys (new due date) on purpose.
pub async fn enqueue_due_reminders(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
) -> Result<usize> {
    enqueue_due_reminders_at(pool, notifier, base_url, Utc::now()).await
}

pub async fn enqueue_due_reminders_at(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
    now: DateTime<Utc>,
) -> Result<usize> {
    let tz = notifier.timezone();
    let settings = notifier.settings();
    let leads = settings.lead_days;
    let minutes_before = settings.kinds.task_lead_minutes;
    let horizon = leads
        .iter()
        .copied()
        .chain(minutes_before.iter().map(|m| m / (24 * 60) + 1))
        .max()
        .unwrap_or(0)
        .max(0);

    // User-chosen snoozes ("me rappeler") fire at their exact time, whatever the
    // configured lead days. The row is cleared once the push is queued so a
    // later cycle cannot repeat it.
    let mut created = 0usize;
    let shown_sql = task_shown();
    let snoozed: Vec<SnoozedRow> = sqlx::query_as(
        AssertSqlSafe(format!(
            "SELECT id, item_id, title, due_at, remind_at, {TASK_DESCRIPTION_SQL}, due_all_day, xmin::text, {shown_sql} FROM tasks
             WHERE status IN ('open', 'late') AND remind_at IS NOT NULL AND trashed_at IS NULL AND NOT purged
               AND remind_at <= $1
             ORDER BY remind_at LIMIT 100"
        )),
    )
    .bind(now)
    .fetch_all(pool)
    .await?;

    for (task_id, item_id, title, due_at, remind_at, description, due_all_day, version, shown) in
        snoozed
    {
        let format = if due_all_day {
            tr("%-d %b", "%d.%m")
        } else {
            tr("%-d %b %H:%M", "%d.%m %H:%M")
        };
        let due_text = due_at
            .map(|due| due.with_timezone(&tz).format(format).to_string())
            .unwrap_or_else(|| tr("no due date", "sans échéance").into());
        // Cleared and queued together, if the task is still the one read above (`xmin`).
        let result = sqlx::query(AssertSqlSafe(format!(
            "WITH task AS (
                 UPDATE tasks SET remind_at = NULL
                 WHERE id = $2 AND xmin::text = $7 AND {ITEM_LOCKED_SQL} RETURNING id)
             INSERT INTO notifications
             (item_id, task_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, actions)
             SELECT $1, id, 'reminder', $3, $4, 'ntfy', 4, 'alarm_clock', $5, $6, 'pending', $8 FROM task
             ON CONFLICT DO NOTHING"
        )))
        .bind(item_id)
        .bind(task_id)
        .bind(tr!("Reminder: {title}", "Rappel : {title}"))
        .bind(with_description(
            tr!("You asked for this reminder. Due: {due_text}.", "Tu as demandé ce rappel. Échéance : {due_text}."),
            description.as_deref(),
        ))
        .bind(task_link(base_url, task_id))
        .bind(format!("task:{task_id}:remind:{remind_at}"))
        .bind(version)
        .bind(shown)
        .execute(pool)
        .await;
        created += unless_deleted(result)?;
    }

    // The switch stops what Helvyx decides, not a « Me rappeler » asked by the user.
    if !settings.kinds.tasks_enabled {
        return Ok(created);
    }

    let rows: Vec<DueRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, item_id, title, due_at, {TASK_DESCRIPTION_SQL}, due_all_day, xmin::text, {shown_sql} FROM tasks
             WHERE status = 'open' AND due_at IS NOT NULL AND trashed_at IS NULL AND NOT purged
               AND due_at >= $1
               AND due_at <= $2
             ORDER BY due_at"
    )))
    .bind(now - Duration::days(OVERDUE_LOOKBACK_DAYS))
    .bind(now + Duration::days(horizon + 2))
    .fetch_all(pool)
    .await?;

    let today = now.with_timezone(&tz).date_naive();
    for (task_id, item_id, title, due_utc, description, due_all_day, version, shown) in rows {
        let due_local = due_utc.with_timezone(&tz);
        let click = task_link(base_url, task_id);

        if due_utc < now {
            let when = due_local.format(if due_all_day {
                tr("%-d %b", "%d.%m")
            } else {
                tr("%-d %b at %H:%M", "%d.%m à %H:%M")
            });
            let result = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO notifications
                 (item_id, task_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, actions)
                 SELECT $1, id, 'overdue', $3, $4, 'ntfy', 5, 'rotating_light', $5, $6, 'pending', $8
                 FROM tasks WHERE id = $2 AND xmin::text = $7 AND {ITEM_LOCKED_SQL} FOR SHARE
                 ON CONFLICT DO NOTHING"
            )))
            .bind(item_id)
            .bind(task_id)
            .bind(tr!("Overdue: {title}", "En retard : {title}"))
            .bind(with_description(
                tr!("Overdue since {when}.\nMark it done, keep it overdue or reschedule it.", "Échéance dépassée depuis le {when}.\nTermine, garde en retard ou reporte cette tâche."),
                description.as_deref(),
            ))
            .bind(&click)
            // Full due time in the key: a task snoozed to later the same
            // day gets its own push when the new time passes.
            .bind(overdue_key(task_id, due_utc))
            .bind(&version)
            .bind(&shown)
            .execute(pool)
            .await;
            created += unless_deleted(result)?;
            continue;
        }

        // Timed task: one push per chosen lead (#9). Several open at once: only the closest one.
        let lead = minutes_before
            .iter()
            .filter(|m| !due_all_day && due_utc - now <= Duration::minutes(**m))
            .min();
        if let Some(lead) = lead {
            let left = duration_words((due_utc - now).num_minutes().max(1));
            let suffix = if *lead == 30 {
                String::new()
            } else {
                lead.to_string()
            };
            let result = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO notifications
                 (item_id, task_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, expires_at, actions)
                 SELECT $1, id, 'reminder', $3, $4, 'ntfy', 4, 'alarm_clock', $5, $6, 'pending', due_at, $8
                 FROM tasks WHERE id = $2 AND xmin::text = $7 AND {ITEM_LOCKED_SQL} FOR SHARE
                 ON CONFLICT DO NOTHING"
            )))
            .bind(item_id)
            .bind(task_id)
            .bind(format!("{} · {}", due_local.format("%H:%M"), public_text(&title, 200)))
            .bind(with_description(
                tr!("Due in {left}.", "À rendre dans {left}."),
                description.as_deref(),
            ))
            .bind(&click)
            .bind(format!("task:{task_id}:{}:soon{suffix}", due_utc.to_rfc3339()))
            .bind(&version)
            .bind(&shown)
            .execute(pool)
            .await;
            created += unless_deleted(result)?;
        }

        let days = (due_local.date_naive() - today).num_days();
        if !reminder_due(days, &leads) {
            continue;
        }
        let (title, body, priority, tag) = reminder_text(&title, days, due_local, due_all_day);
        let body = with_description(body, description.as_deref());
        let result = sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO notifications
             (item_id, task_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, actions)
             SELECT $1, id, 'reminder', $3, $4, 'ntfy', $5, $6, $7, $8, 'pending', $10
             FROM tasks WHERE id = $2 AND xmin::text = $9 AND {ITEM_LOCKED_SQL} FOR SHARE
             ON CONFLICT DO NOTHING"
        )))
        .bind(item_id)
        .bind(task_id)
        .bind(title)
        .bind(body)
        .bind(priority)
        .bind(tag)
        .bind(&click)
        .bind(format!("task:{task_id}:{}:{days}", due_utc.date_naive()))
        .bind(&version)
        .bind(&shown)
        .execute(pool)
        .await;
        created += unless_deleted(result)?;
    }
    Ok(created)
}

/// A task the sync just created: its pushes that already passed at creation
/// are stored as `skipped`, so the first import does not flood the phone.
/// That is the overdue push when the deadline is past, and the all-day day-0
/// reminder when it is due today but the 07:00 slot is over. The keys are the
/// ones `enqueue_due_reminders_at` builds, so it never queues them.
pub async fn skip_new_task_reminders(
    pool: &PgPool,
    notifier: &Notifier,
    item_id: Option<i64>,
    task_id: i64,
    due: DateTime<Utc>,
    all_day: bool,
    now: DateTime<Utc>,
) -> Result<usize> {
    let tz = notifier.timezone();
    let morning = notifier.settings().morning_hour.clamp(0, 23) as u32;
    let today = now.with_timezone(&tz).date_naive();
    let days = (due.with_timezone(&tz).date_naive() - today).num_days();
    let mut missed: Vec<(&str, String)> = Vec::new();
    if due < now {
        missed.push(("overdue", overdue_key(task_id, due)));
    } else if all_day && days == 0 && now.with_timezone(&tz).hour() >= morning {
        missed.push(("reminder", format!("task:{task_id}:{}:0", due.date_naive())));
    }
    let mut created = 0usize;
    for (kind, key) in missed {
        let result = sqlx::query(
            "INSERT INTO notifications
             (item_id, task_id, kind, title, channel, priority, status, error, dedupe_key)
             VALUES ($1, $2, $3, $5, 'ntfy', 3, 'skipped', $6, $4)
                 ON CONFLICT DO NOTHING",
        )
        .bind(item_id)
        .bind(task_id)
        .bind(kind)
        .bind(key)
        .bind(tr(
            "Due date already past at the first sync",
            "Échéance déjà passée à la première synchro",
        ))
        .bind(tr(
            "not sent: created by the sync after the due date",
            "non envoyé : créée par la synchro après l’échéance",
        ))
        .execute(pool)
        .await;
        created += unless_deleted(result)?;
    }
    Ok(created)
}

/// Ntfy alert for an error-level health problem that lasts: one push after
/// an hour, then at most one per day while it lasts. A problem that clears
/// is forgotten, so its next occurrence starts a new grace period. Quiet
/// hours are enforced by the dispatcher, like every other push.
pub async fn enqueue_health_alerts(
    pool: &PgPool,
    base_url: &str,
    problems: &[helvyx_core::health::Problem],
    now: DateTime<Utc>,
) -> Result<usize> {
    use helvyx_core::health::Level;
    // Readiness problems (`readiness:*`) show in the UI only: no push for them.
    let errors: Vec<&helvyx_core::health::Problem> = problems
        .iter()
        .filter(|p| p.level == Level::Error && !p.id.starts_with("readiness:"))
        .collect();
    let watched: Vec<(String, DateTime<Utc>, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT problem_id, first_seen, last_alert FROM health_alerts")
            .fetch_all(pool)
            .await?;
    for (id, _, _) in &watched {
        if !errors.iter().any(|p| &p.id == id) {
            sqlx::query("DELETE FROM health_alerts WHERE problem_id = $1")
                .bind(id)
                .execute(pool)
                .await?;
        }
    }
    let mut created = 0usize;
    for problem in errors {
        let row = watched.iter().find(|(id, _, _)| *id == problem.id);
        let first_seen = match row {
            Some((_, first, _)) => *first,
            None => {
                sqlx::query("INSERT INTO health_alerts (problem_id, first_seen) VALUES ($1, $2)")
                    .bind(&problem.id)
                    .bind(now)
                    .execute(pool)
                    .await?;
                now
            }
        };
        if now - first_seen < Duration::minutes(HEALTH_GRACE_MINUTES) {
            continue;
        }
        let last = row.and_then(|(_, _, last)| *last);
        if last.is_some_and(|t| now - t < Duration::hours(HEALTH_REALERT_HOURS)) {
            continue;
        }
        let result = sqlx::query(
            "INSERT INTO notifications
             (kind, title, body, channel, priority, tags, click, dedupe_key, status)
             VALUES ('health', $1, $2, 'ntfy', 4, 'warning', $3, $4, 'pending')
                 ON CONFLICT DO NOTHING",
        )
        .bind(tr!(
            "Helvyx: {}",
            "Helvyx : {}",
            public_text(&problem.title, 200)
        ))
        .bind(format!(
            "{}\n{}",
            public_text(&problem.detail, 300),
            public_text(&problem.action, 300)
        ))
        .bind(base_url)
        .bind(format!("health:{}:{}", problem.id, now.timestamp()))
        .execute(pool)
        .await?;
        created += result.rows_affected() as usize;
        sqlx::query("UPDATE health_alerts SET last_alert = $1 WHERE problem_id = $2")
            .bind(now)
            .bind(&problem.id)
            .execute(pool)
            .await?;
    }
    Ok(created)
}

/// An all-day event the sync just created for today: when 07:00 local has
/// already passed, its morning push is stored as `skipped` (same key as
/// `enqueue_event_reminders_at`). Custom `reminder_minutes` and other days are
/// left alone.
pub async fn skip_missed_all_day_reminder(
    pool: &PgPool,
    notifier: &Notifier,
    item_id: Option<i64>,
    event_id: i64,
    start: DateTime<Utc>,
    reminder_minutes: Option<i64>,
    now: DateTime<Utc>,
) -> Result<usize> {
    let tz = notifier.timezone();
    let morning = notifier.settings().morning_hour.clamp(0, 23) as u32;
    let local_now = now.with_timezone(&tz);
    if reminder_minutes.is_some()
        || start.with_timezone(&tz).date_naive() != local_now.date_naive()
        || local_now.hour() < morning
    {
        return Ok(0);
    }
    let result = sqlx::query(
        "INSERT INTO notifications
         (item_id, event_id, kind, title, channel, priority, status, error, dedupe_key)
         VALUES ($1, $2, 'event', $4, 'ntfy', 4, 'skipped', $5, $3)
                 ON CONFLICT DO NOTHING",
    )
    .bind(item_id)
    .bind(event_id)
    .bind(format!(
        "event:{event_id}:{}:{ALL_DAY_KEY}",
        start.to_rfc3339()
    ))
    .bind(tr("Missed the 07:00 reminder", "Rappel de 07:00 manqué"))
    .bind(tr(
        "not sent: event created by the sync after 07:00",
        "non envoyé : événement créé par la synchro après 07:00",
    ))
    .execute(pool)
    .await;
    Ok(unless_deleted(result)?)
}

/// Starts (UTC) of the occurrences of an all-day event or series that fall on
/// today's local date, EXDATE'd ones left out. An unsupported RRULE gives its first
/// date and the extra ones only, as for the reminders.
pub fn todays_all_day_occurrences(
    tz: Tz,
    start: DateTime<Utc>,
    stored: Stored,
    now: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    let today = now.with_timezone(&tz).date_naive();
    let Some(tomorrow) = today.succ_opt() else {
        return Vec::new();
    };
    // A local midnight that does not exist (DST gap) yields nothing, so no skip is stored.
    let (Some(from), Some(to)) = (
        today.and_hms_opt(0, 0, 0).and_then(|n| local_to_utc(tz, n)),
        tomorrow
            .and_hms_opt(0, 0, 0)
            .and_then(|n| local_to_utc(tz, n)),
    ) else {
        return Vec::new();
    };
    Series::new(start, true, stored, tz)
        .starts(Duration::zero(), from - Duration::seconds(1), to)
        .into_iter()
        .filter(|s| s.with_timezone(&tz).date_naive() == today)
        .collect()
}

/// End of the occurrence of an event `start..end` that starts at `at`, in local time so that a clock change
/// does not move it. Whole days end at the midnight after the last one.
fn occurrence_end(
    tz: Tz,
    start: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
    all_day: bool,
    at: DateTime<Utc>,
) -> DateTime<Utc> {
    let local = |t: DateTime<Utc>| t.with_timezone(&tz).naive_local();
    let Some(end) = end.filter(|e| *e > start) else {
        return match all_day {
            true => all_day_end(at, 1, tz).unwrap_or(at),
            false => at,
        };
    };
    if all_day {
        let last = local(whole_days_end(start, end, tz)).date();
        let days = (last - local(start).date()).num_days().max(1);
        return all_day_end(at, days, tz).unwrap_or(at + (end - start));
    }
    let days = local(end).date() - local(start).date();
    local_to_utc(tz, (local(at).date() + days).and_time(local(end).time()))
        .filter(|e| *e > at)
        .unwrap_or(at + (end - start))
}

/// A rendered daily digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    pub title: String,
    pub body: String,
    pub priority: i64,
    pub overdue: usize,
}

impl Digest {
    fn tags(&self) -> &'static str {
        if self.overdue > 0 {
            "sunny,warning"
        } else {
            "sunny"
        }
    }
}

/// Build today's digest (local day in the notifier timezone), or `None` when
/// there is nothing to say.
pub async fn build_digest(
    pool: &PgPool,
    tz: Tz,
    kinds: &KindSettings,
    now: DateTime<Utc>,
) -> Result<Option<Digest>> {
    // "Today" = from now to local midnight; anything already past is overdue.
    let today = now.with_timezone(&tz).date_naive();
    let end = local_to_utc(tz, (today + Duration::days(1)).and_time(NaiveTime::MIN))
        .unwrap_or(now + Duration::days(1));

    let due_today: Vec<(String, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT title, due_at, due_all_day FROM tasks
         WHERE status IN ('open', 'late') AND due_at IS NOT NULL AND trashed_at IS NULL
           AND due_at >= $1 AND due_at < $2 AND $3
         ORDER BY due_at",
    )
    .bind(now)
    .bind(end)
    .bind(kinds.digest_tasks)
    .fetch_all(pool)
    .await?;

    let overdue: Vec<(String,)> = sqlx::query_as(
        "SELECT title FROM tasks
         WHERE status IN ('open', 'late') AND due_at IS NOT NULL AND trashed_at IS NULL
           AND due_at < $1 AND $2
         ORDER BY due_at DESC",
    )
    .bind(now)
    .bind(kinds.digest_tasks)
    .fetch_all(pool)
    .await?;

    let from = local_to_utc(tz, today.and_time(NaiveTime::MIN)).unwrap_or(now);
    let rows: Vec<DigestEventRow> = sqlx::query_as(
        "SELECT title, start_at, end_at, all_day, location, rrule, rrule_tz, rdates, exdates FROM events
         WHERE NOT hidden AND trashed_at IS NULL AND NOT archived AND $3
           AND (rdates IS NOT NULL OR (rrule IS NOT NULL AND start_at < $2) OR span && tstzrange($1, $2, '[)'))
         ORDER BY start_at, id",
    )
    .bind(from)
    .bind(end)
    .bind(kinds.digest_events)
    .fetch_all(pool)
    .await?;
    let mut events = Vec::new();
    for (title, start_at, end_at, all_day, location, rrule, rrule_tz, rdates, exdates) in rows {
        let stored = Stored {
            rrule: rrule.as_deref(),
            rrule_tz: rrule_tz.as_deref(),
            rdates: rdates.as_deref(),
            exdates: exdates.as_deref(),
        };
        let series = Series::new(start_at, all_day, stored, tz);
        let end_of = |at| occurrence_end(series.tz, start_at, end_at, all_day, at);
        // Two hours further back: a clock change can make an occurrence longer than the first.
        let lasts = end_of(start_at) - start_at;
        for at in series.starts(lasts, from - Duration::hours(2), end) {
            let until = end_of(at);
            if at < from && until <= from {
                continue;
            }
            let until = until.with_timezone(&tz);
            let when = match (at < from, all_day) {
                (false, true) => tr("all day", "journée").to_string(),
                (false, false) => at.with_timezone(&tz).format("%H:%M").to_string(),
                // The end of whole days is exclusive: the last day is the one before.
                (true, true) => {
                    let last = until.date_naive() - Duration::days(1);
                    tr!("until {}", "jusqu'à {}", weekday_name(last.weekday()))
                }
                (true, false) => tr!("until {}", "jusqu'à {}", until.format("%H:%M")),
            };
            events.push((title.clone(), at, when, location.clone()));
        }
    }
    // What starts today comes first: long events must not push it behind « et N autre(s) ».
    events.sort_by_key(|(_, at, _, _)| (*at < from, *at));

    if due_today.is_empty() && overdue.is_empty() && events.is_empty() {
        return Ok(None);
    }

    let more = |count: usize| tr!("… and {count} more", "… et {count} autre(s)");
    let mut lines = Vec::new();
    if !due_today.is_empty() {
        lines.push(tr("Due today:", "À rendre aujourd'hui :").to_string());
        for (title, due, all_day) in due_today.iter().take(6) {
            if *all_day {
                lines.push(format!("• {title}"));
            } else {
                let hour = due.with_timezone(&tz).format("%H:%M");
                lines.push(format!("• {hour} {title}"));
            }
        }
        if due_today.len() > 6 {
            lines.push(more(due_today.len() - 6));
        }
    }
    if !overdue.is_empty() {
        lines.push(tr("Overdue:", "En retard :").to_string());
        for (title,) in overdue.iter().take(3) {
            lines.push(format!("• {title}"));
        }
        if overdue.len() > 3 {
            lines.push(more(overdue.len() - 3));
        }
    }
    if !events.is_empty() {
        lines.push(tr("Calendar:", "Agenda :").to_string());
        for (title, _, when, location) in events.iter().take(6) {
            match location.as_deref().filter(|l| !l.trim().is_empty()) {
                Some(l) => lines.push(format!("• {when} {title} ({l})")),
                None => lines.push(format!("• {when} {title}")),
            }
        }
        if events.len() > 6 {
            lines.push(more(events.len() - 6));
        }
    }

    let mut parts = Vec::new();
    if !due_today.is_empty() {
        parts.push(plural(
            due_today.len() as i64,
            "due today",
            "due today",
            "échéance",
            "échéances",
        ));
    }
    if !overdue.is_empty() {
        parts.push(tr!("{} overdue", "{} en retard", overdue.len()));
    }
    if !events.is_empty() {
        parts.push(plural(
            events.len() as i64,
            "event",
            "events",
            "événement",
            "événements",
        ));
    }
    Ok(Some(Digest {
        title: tr!("Your day: {}", "Ta journée : {}", parts.join(", ")),
        body: lines.join("\n"),
        priority: if overdue.is_empty() { 3 } else { 4 },
        overdue: overdue.len(),
    }))
}

/// True when `now` (local) is in `[digest_time, digest_time + window)`.
pub fn in_digest_window(now_local: NaiveTime, digest_time: &str) -> bool {
    let Some(at) = parse_hhmm(digest_time) else {
        return false;
    };
    let minutes = (now_local - at).num_minutes().rem_euclid(24 * 60);
    minutes < DIGEST_WINDOW_MINUTES
}

/// Queue today's digest once (key `digest:YYYY-MM-DD`). Quiet hours are
/// enforced by the dispatcher, which holds the row until the window ends.
pub async fn enqueue_daily_digest(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let settings = notifier.settings();
    if !settings.digest_enabled {
        return Ok(false);
    }
    let tz = notifier.timezone();
    let local = now.with_timezone(&tz);
    if !in_digest_window(local.time(), &settings.digest_time) {
        return Ok(false);
    }
    let key = format!("digest:{}", local.date_naive());
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM notifications WHERE dedupe_key = $1")
            .bind(&key)
            .fetch_optional(pool)
            .await?;
    if exists.is_some() {
        return Ok(false);
    }
    let Some(digest) = build_digest(pool, tz, &settings.kinds, now).await? else {
        return Ok(false);
    };
    let result = sqlx::query(
        "INSERT INTO notifications
         (kind, title, body, channel, priority, tags, click, dedupe_key, status)
         VALUES ('digest', $1, $2, 'ntfy', $3, $4, $5, $6, 'pending')
                 ON CONFLICT DO NOTHING",
    )
    .bind(&digest.title)
    .bind(&digest.body)
    .bind(digest.priority)
    .bind(digest.tags())
    .bind(today_link(base_url))
    .bind(key)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Writes a waiting digest again with the state of now, just before it is sent. One without any line
/// left is skipped, not deleted: its key stays, so the day gets no second digest.
async fn refresh_digest(pool: &PgPool, notifier: &Notifier, id: i64) -> Result<()> {
    let kinds = notifier.settings().kinds;
    let Some(digest) = build_digest(pool, notifier.timezone(), &kinds, Utc::now()).await? else {
        sqlx::query(
            "UPDATE notifications SET status = 'skipped', error = $2
             WHERE id = $1 AND status = 'pending'",
        )
        .bind(id)
        .bind(tr("nothing left to say", "plus rien à annoncer"))
        .execute(pool)
        .await?;
        return Ok(());
    };
    sqlx::query(
        "UPDATE notifications SET title = $2, body = $3, priority = $4, tags = $5
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(id)
    .bind(&digest.title)
    .bind(&digest.body)
    .bind(digest.priority)
    .bind(digest.tags())
    .execute(pool)
    .await?;
    Ok(())
}

/// Turn a stored row into a push: tags, click link, "Ouvrir" and, for tasks,
/// single-use "Terminer" / "+1 h" / "Demain 8h" buttons.
async fn notice_for_row(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
    row: &PendingRow,
) -> Result<Notice> {
    let base = base_url.trim_end_matches('/');
    let mut notice = Notice::new(row.title.clone(), row.body.clone().unwrap_or_default())
        .priority(row.priority as i32);
    for tag in row
        .tags
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        notice = notice.tag(tag);
    }
    let click = row.click.clone().unwrap_or_else(|| format!("{base}/"));
    notice = notice.click(click.clone());

    // ntfy shows 3 buttons max. Task pushes: Terminer, +1 h, Demain 8h (the
    // notification itself opens Helvyx). Others: Ouvrir.
    // Event pushes: Ouvrir, Rappeler 10 min, Ignorer.
    let buttons = notifier.config().ntfy_actions && notifier.ntfy_configured();
    let mut http = Vec::new();
    let task_kind = matches!(row.kind.as_str(), "reminder" | "overdue");
    let mut task_buttons = false;
    if let (true, Some(task_id)) = (task_kind, row.task_id)
        && buttons
    {
        let active: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM tasks WHERE id = $1 AND status IN ('open', 'late') AND trashed_at IS NULL")
                .bind(task_id)
                .fetch_optional(pool)
                .await?;
        if active.is_some() {
            let task = ActionTarget::Task(task_id);
            let done_label = tr("Done", "Terminer");
            let tomorrow_label = tr("Tomorrow 8:00", "Demain 8h");
            for (label, action) in [
                (done_label, ACTION_COMPLETE),
                ("+1 h", ACTION_SNOOZE_HOUR),
                (tomorrow_label, ACTION_SNOOZE_TOMORROW),
            ] {
                http.push((label, store::create_token(pool, &task, action).await?));
            }
            task_buttons = true;
        }
    }
    if !task_buttons {
        notice = notice.action(Action::View {
            label: tr("Open", "Ouvrir").into(),
            url: click,
            clear: true,
        });
        if let ("event", Some(event_id), Some(start), true) = (
            row.kind.as_str(),
            row.event_id,
            row.occurrence_start,
            buttons,
        ) {
            let event = ActionTarget::Event(event_id, start);
            let remind_label = tr("Remind in 10 min", "Rappeler 10 min");
            let ignore_label = tr("Ignore", "Ignorer");
            for (label, action) in [
                (remind_label, ACTION_REMIND_AGAIN),
                (ignore_label, ACTION_IGNORE),
            ] {
                http.push((label, store::create_token(pool, &event, action).await?));
            }
        }
    }
    for (label, token) in http {
        notice = notice.action(Action::Http {
            label: label.into(),
            url: format!("{base}/api/notifications/action"),
            body: serde_json::json!({ "token": token }).to_string(),
            clear: true,
        });
    }
    Ok(notice)
}

#[derive(sqlx::FromRow)]
struct PendingRow {
    id: i64,
    kind: String,
    task_id: Option<i64>,
    title: String,
    body: Option<String>,
    priority: i64,
    tags: Option<String>,
    click: Option<String>,
    attempts: i64,
    event_id: Option<i64>,
    occurrence_start: Option<DateTime<Utc>>,
}

/// Send the pending notifications that are due now.
///
/// A row is claimed with `status = 'sending'` before the network call so two
/// concurrent dispatchers cannot send it twice, and only if its task or event is still
/// as the push says. During quiet hours nothing is
/// sent, except the very important tasks when the user allows it; rows stay
/// pending and go out when the window closes. A failed send
/// is retried later (up to [`MAX_ATTEMPTS`]), never after a success.
pub async fn dispatch_notifications(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
) -> Result<(usize, usize)> {
    let now = Utc::now();
    drop_outdated(pool).await?;
    // An event reminder that missed its event (e.g. held by quiet hours) is dropped, never late.
    sqlx::query(
        "UPDATE notifications SET status = 'skipped', error = $2
         WHERE status = 'pending' AND expires_at IS NOT NULL AND expires_at <= $1",
    )
    .bind(now)
    .bind(tr(
        "too late: the event has already started",
        "trop tard : événement déjà commencé",
    ))
    .execute(pool)
    .await?;
    // Several digests can wait after a stop of the server: they would all say the same, so only the newest
    // goes out. The keys hold the day.
    sqlx::query(
        "UPDATE notifications AS n SET status = 'skipped', error = $1
         WHERE status = 'pending' AND dedupe_key LIKE 'digest:%' AND EXISTS (
             SELECT 1 FROM notifications newer WHERE newer.dedupe_key LIKE 'digest:%'
               AND newer.dedupe_key COLLATE \"C\" > n.dedupe_key COLLATE \"C\")",
    )
    .bind(tr(
        "a newer digest replaces it",
        "remplacé par un résumé plus récent",
    ))
    .execute(pool)
    .await?;
    // A switch turned off also empties the queue, except what the user asked for by hand:
    // « Me rappeler » and « Rappeler 10 min ». Deleted, so turning it on again can queue what is still useful.
    let kinds = notifier.settings().kinds;
    sqlx::query(
        "DELETE FROM notifications
         WHERE status = 'pending'
           AND ((NOT $1 AND kind IN ('reminder', 'overdue') AND dedupe_key NOT LIKE 'task:%:remind:%')
             OR (NOT $2 AND kind = 'event' AND dedupe_key NOT LIKE 'event:%:again%'))",
    )
    .bind(kinds.tasks_enabled)
    .bind(kinds.events_enabled)
    .execute(pool)
    .await?;
    let quiet = notifier.quiet();
    if quiet && !kinds.tasks_pierce_quiet {
        return Ok((0, 0));
    }
    let rows: Vec<PendingRow> = sqlx::query_as(
        "SELECT id, kind, task_id, title, body, priority, tags, click, attempts, event_id, occurrence_start
         FROM notifications
         WHERE status = 'pending'
           AND (NOT $3 OR (kind IN ('reminder', 'overdue') AND EXISTS (
                SELECT 1 FROM tasks t WHERE t.id = notifications.task_id AND t.priority = $4)))
           AND (scheduled_at IS NULL OR scheduled_at <= $1)
           AND (expires_at IS NULL OR expires_at > $2)
         ORDER BY priority DESC, id LIMIT 20",
    )
    .bind(now)
    .bind(now)
    .bind(quiet)
    .bind(VERY_IMPORTANT)
    .fetch_all(pool)
    .await?;

    let still_true = still_true();
    let mut sent = 0usize;
    let mut failed = 0usize;
    for row in rows {
        if row.kind == "digest"
            && let Err(e) = refresh_digest(pool, notifier, row.id).await
        {
            // A digest that cannot be written again must not hold the pushes after it.
            tracing::error!("digest {}: {e:#}", row.id);
            continue;
        }
        // The words come back from the claim: those are the ones it has just checked.
        let claimed: Option<(String, Option<String>, i64, Option<String>)> = sqlx::query_as(AssertSqlSafe(format!(
            "UPDATE notifications AS n SET status = 'sending', attempts = attempts + 1
             WHERE id = $1 AND status = 'pending' AND {still_true} RETURNING title, body, priority, tags"
        )))
        .bind(row.id)
        .fetch_optional(pool)
        .await?;
        let Some((title, body, priority, tags)) = claimed else {
            // Its task or event has just changed: the next pass decides. Or an empty digest.
            continue;
        };
        let row = PendingRow {
            title,
            body,
            priority,
            tags,
            ..row
        };

        let result = match notice_for_row(pool, notifier, base_url, &row).await {
            Ok(notice) => notifier.send(&notice).await,
            Err(e) => Err(e),
        };
        // ntfy is the phone channel: a push that only reached the desktop
        // is not "sent". Take the retry/failed path instead.
        let result = match result {
            Ok(delivery) => match partial_failure(notifier.ntfy_configured(), &delivery) {
                Some(e) => Err(e),
                None => Ok(delivery),
            },
            Err(e) => Err(e),
        };
        match result {
            Ok(delivery) => {
                mark_sent(pool, row.id, &delivery).await?;
                sent += 1;
            }
            Err(e) => {
                tracing::warn!("notification {} failed: {e}", row.id);
                let attempts = row.attempts + 1;
                // Still `sending`: the user has not stopped it meanwhile (#198).
                let kept = if attempts < MAX_ATTEMPTS {
                    let retry = Utc::now() + Duration::minutes(10 * attempts);
                    sqlx::query(
                        "UPDATE notifications SET status = 'pending', scheduled_at = $1, error = $2
                         WHERE id = $3 AND status = 'sending'",
                    )
                    .bind(retry)
                    .bind(e.to_string())
                    .bind(row.id)
                    .execute(pool)
                    .await?
                } else {
                    sqlx::query(
                        "UPDATE notifications SET status = 'failed', error = $1
                         WHERE id = $2 AND status = 'sending'",
                    )
                    .bind(e.to_string())
                    .bind(row.id)
                    .execute(pool)
                    .await?
                };
                if kept.rows_affected() == 0 {
                    // Stopped meanwhile, and nobody got it. By a snooze: over, its key stays.
                    sqlx::query(
                        "UPDATE notifications SET error = $1 WHERE id = $2 AND status = 'skipped'",
                    )
                    .bind(e.to_string())
                    .bind(row.id)
                    .execute(pool)
                    .await?;
                    // By any other change: the next cycle decides again.
                    sqlx::query("DELETE FROM notifications WHERE id = $1 AND status = 'failed'")
                        .bind(row.id)
                        .execute(pool)
                        .await?;
                }
                failed += 1;
            }
        }
    }
    Ok((sent, failed))
}

/// `Some(error)` when ntfy is enabled and configured but failed, even though
/// another channel (desktop) delivered.
fn partial_failure(ntfy_configured: bool, delivery: &Delivery) -> Option<anyhow::Error> {
    (ntfy_configured && delivery.ntfy_failed()).then(|| {
        let channels = delivery.channels.join(",");
        let errors = delivery.errors.join(", ");
        anyhow::anyhow!(tr!(
            "partial delivery (received: {channels}): {errors}",
            "envoi partiel (reçu : {channels}) : {errors}"
        ))
    })
}

async fn mark_sent(pool: &PgPool, id: i64, delivery: &Delivery) -> Result<()> {
    let error = (!delivery.errors.is_empty()).then(|| delivery.errors.join(", "));
    sqlx::query(
        "UPDATE notifications SET status = 'sent', channel = $1, error = $2,
         sent_at = now() WHERE id = $3",
    )
    .bind(delivery.channels.join(","))
    .bind(error)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Send a notice right now (ignores quiet hours) and record it in the
/// history. Used by the test button and `helvyx notify test|digest`.
pub async fn send_now(
    pool: &PgPool,
    notifier: &Notifier,
    kind: &str,
    notice: &Notice,
) -> Result<(i64, Delivery)> {
    let id: (i64,) = sqlx::query_as(
        "INSERT INTO notifications (kind, title, body, channel, priority, tags, click, status, attempts)
         VALUES ($1, $2, $3, 'ntfy', $4, $5, $6, 'sending', 1) RETURNING id",
    )
    .bind(kind)
    .bind(&notice.title)
    .bind(&notice.body)
    .bind(notice.priority as i64)
    .bind(notice.tags.join(","))
    .bind(&notice.click)
    .fetch_one(pool)
    .await?;
    match notifier.send(notice).await {
        Ok(delivery) => {
            mark_sent(pool, id.0, &delivery).await?;
            Ok((id.0, delivery))
        }
        Err(e) => {
            sqlx::query("UPDATE notifications SET status = 'failed', error = $1 WHERE id = $2")
                .bind(e.to_string())
                .bind(id.0)
                .execute(pool)
                .await?;
            Err(e)
        }
    }
}

pub fn test_notice(base_url: &str) -> Notice {
    let base = base_url.trim_end_matches('/');
    Notice::new(
        tr("Helvyx: test notification", "Helvyx : notification de test"),
        tr(
            "If you can read this, notifications work. Tap to open Helvyx.",
            "Si tu lis ceci, les notifications fonctionnent. Touche pour ouvrir Helvyx.",
        ),
    )
    .priority(3)
    .tag("white_check_mark")
    .click(today_link(base))
    .action(Action::View {
        label: tr("Open", "Ouvrir").into(),
        url: today_link(base),
        clear: true,
    })
}

/// Send today's digest immediately (CLI preview). `Ok(None)` if empty.
pub async fn send_digest_now(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
) -> Result<Option<(i64, Delivery)>> {
    let Some(d) = build_digest(
        pool,
        notifier.timezone(),
        &notifier.settings().kinds,
        Utc::now(),
    )
    .await?
    else {
        return Ok(None);
    };
    let link = today_link(base_url);
    let notice = Notice::new(d.title, d.body)
        .priority(d.priority as i32)
        .tag("sunny")
        .click(link.clone())
        .action(Action::View {
            label: tr("Open", "Ouvrir").into(),
            url: link,
            clear: true,
        });
    Ok(Some(send_now(pool, notifier, "digest", &notice).await?))
}

/// When one reminder of an occurrence may go out, and the end of its key.
struct Window {
    opens: DateTime<Utc>,
    closes: DateTime<Utc>,
    key: String,
}

/// The reminders of one occurrence. An event with hours: so many minutes before, until it starts.
/// A whole day: so many days before at `morning`, or minutes before its midnight, until it ends.
fn reminder_windows(
    occ: DateTime<Utc>,
    all_day: bool,
    own: Option<&[i64]>,
    kinds: &KindSettings,
    morning: u32,
    tz: Tz,
) -> Vec<Window> {
    const DAY: i64 = 24 * 60;
    if !all_day {
        return own
            .unwrap_or(&kinds.event_lead_minutes)
            .iter()
            .map(|m| Window {
                opens: occ - Duration::minutes(*m),
                closes: match m {
                    0 => occ + Duration::minutes(AT_START_GRACE_MINUTES),
                    _ => occ,
                },
                key: m.to_string(),
            })
            .collect();
    }
    let day = occ.with_timezone(&tz).date_naive();
    let at = |d: chrono::NaiveDate, h: u32| {
        d.and_hms_opt(h, 0, 0)
            .and_then(|n| local_to_utc(tz, n))
            .unwrap_or(occ)
    };
    let closes = at(day.succ_opt().unwrap_or(day), 0);
    let on_day = |days: i64, key: String| Window {
        opens: at(day - Duration::days(days), morning),
        closes,
        key,
    };
    match own {
        None => kinds
            .event_all_day_lead_days
            .iter()
            .map(|d| match d {
                0 => on_day(0, ALL_DAY_KEY.into()),
                d => on_day(*d, format!("d{d}")),
            })
            .collect(),
        Some(own) => own
            .iter()
            .map(|m| match m % DAY {
                0 => on_day(m / DAY, format!("d{}", m / DAY)),
                _ => Window {
                    opens: at(day, 0) - Duration::minutes(*m),
                    closes,
                    key: m.to_string(),
                },
            })
            .collect(),
    }
}

/// One push per reminder and event occurrence, inside its window (see
/// [`reminder_windows`]). Reminders come from the event (`reminders`), else from
/// the setting shared by every event. Recurring events are expanded (RRULE),
/// hidden ones skipped. A deploy never floods: only windows open now count, and
/// when several are, the latest one alone. The row expires with its window.
/// Key `event:<id>:<start>:<lead>`.
pub async fn enqueue_event_reminders_at(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
    now: DateTime<Utc>,
) -> Result<usize> {
    let tz = notifier.timezone();
    let settings = notifier.settings();
    // « Rappeler 10 min » still waiting: it follows its event, even with the switch off.
    let again: std::collections::HashSet<(i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT event_id, occurrence_start FROM notifications
         WHERE status = 'pending' AND dedupe_key LIKE 'event:%:again%'
           AND event_id IS NOT NULL AND occurrence_start IS NOT NULL",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    if !settings.kinds.events_enabled && again.is_empty() {
        return Ok(0);
    }
    // The all-day reminder hour is a setting (default 07:00).
    let morning = settings.morning_hour.clamp(0, 23) as u32;
    let rows: Vec<EventReminderRow> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT e.id, e.uid, e.item_id, e.title, e.start_at, e.location, e.rrule, e.rrule_tz, e.all_day,
                coalesce(e.reminders, CASE WHEN e.reminder_minutes IS NOT NULL THEN ARRAY[e.reminder_minutes] END) AS reminders,
                {EVENT_DESCRIPTION_SQL} AS description, e.rdates, e.exdates, e.xmin::text AS version, {} AS shown
         FROM events e
         WHERE NOT e.hidden AND e.trashed_at IS NULL AND NOT e.archived AND (e.rrule IS NOT NULL OR e.rdates IS NOT NULL OR e.start_at > $1 - interval '1 day')",
        event_shown()
    )))
    .bind(now)
    .fetch_all(pool)
    .await?;

    let mut created = 0usize;
    for row in rows {
        let start = row.start_at;
        let all_day = row.all_day;
        let from = now - Duration::days(1);
        // Far enough for the longest reminder (7 days), at any hour of the day.
        let to = now + Duration::days(9);
        let stored = Stored {
            rrule: row.rrule.as_deref(),
            rrule_tz: row.rrule_tz.as_deref(),
            rdates: row.rdates.as_deref(),
            exdates: row.exdates.as_deref(),
        };
        let series = Series::new(start, all_day, stored, tz);
        if let Some(error) = &series.unread {
            helvyx_core::recurrence::warn_unsupported_once(row.id, error);
        }
        for occ in series
            .starts(Duration::zero(), from, to)
            .into_iter()
            .take(64)
        {
            let local = occ.with_timezone(&tz);
            let days = (local.date_naive() - now.with_timezone(&tz).date_naive()).num_days();
            let day = match days {
                ..=0 => tr("Today", "Aujourd'hui").to_string(),
                1 => tr("Tomorrow", "Demain").to_string(),
                n => tr!("In {n} days", "Dans {n} jours"),
            };
            let when = match (all_day, days) {
                (true, _) => day,
                (false, ..=0) => local.format("%H:%M").to_string(),
                (false, _) => format!("{day} {}", local.format("%H:%M")),
            };
            let title = format!("{when} · {}", public_text(&row.title, 200));
            let mut body = Vec::new();
            if let Some(loc) = row
                .location
                .as_deref()
                .map(|l| public_text(l, 200))
                .filter(|l| !l.is_empty())
            {
                body.push(loc);
            }
            if let Some(desc) = row
                .description
                .as_deref()
                .map(|d| public_text(d, DESCRIPTION_MAX))
                .filter(|d| !d.is_empty())
            {
                body.push(desc);
            }
            let body = body.join("\n");
            if again.contains(&(row.id, occ)) {
                sqlx::query(
                    "UPDATE notifications SET title = $3, body = $4, actions = $5
                     WHERE status = 'pending' AND event_id = $1 AND occurrence_start = $2
                       AND dedupe_key LIKE 'event:%:again%' AND actions IS DISTINCT FROM $5",
                )
                .bind(row.id)
                .bind(occ)
                .bind(&title)
                .bind(&body)
                .bind(&row.shown)
                .execute(pool)
                .await?;
            }
            if !settings.kinds.events_enabled {
                continue;
            }
            let own = row.reminders.as_deref();
            let Some(window) = reminder_windows(occ, all_day, own, &settings.kinds, morning, tz)
                .into_iter()
                .filter(|w| w.opens <= now && now < w.closes)
                .max_by_key(|w| w.opens)
            else {
                continue;
            };
            let occ_key = occ.to_rfc3339();
            // Servers before the merge keyed pushes `event:<uid>:<start>`.
            let legacy_key = format!("event:{}:{}", row.uid, start.to_rfc3339());
            let result = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO notifications
                 (item_id, event_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, expires_at, occurrence_start, actions)
                 SELECT $1, e.id, 'event', $3, $4, 'ntfy', 4, 'calendar', $5, $6, 'pending', $7, $9, $11
                 FROM events e WHERE e.id = $2 AND e.xmin::text = $10 AND {ITEM_LOCKED_SQL}
                   AND NOT EXISTS (SELECT 1 FROM notifications WHERE dedupe_key = $8)
                   AND NOT EXISTS (SELECT 1 FROM event_reminder_dismissals
                                   WHERE event_id = $2 AND occurrence_start = $9)
                 FOR SHARE OF e
                 ON CONFLICT DO NOTHING"
            )))
            .bind(row.item_id)
            .bind(row.id)
            .bind(title)
            .bind(body)
            .bind(format!("{}/?event={}", base_url.trim_end_matches('/'), row.id))
            .bind(format!("event:{}:{occ_key}:{}", row.id, window.key))
            .bind(window.closes)
            .bind(legacy_key)
            .bind(occ)
            .bind(&row.version)
            .bind(&row.shown)
            .execute(pool)
            .await;
            created += unless_deleted(result)?;
        }
    }
    Ok(created)
}

pub async fn enqueue_event_reminders(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
    now: DateTime<Utc>,
) -> Result<usize> {
    enqueue_event_reminders_at(pool, notifier, base_url, now).await
}

#[derive(sqlx::FromRow)]
struct EventReminderRow {
    id: i64,
    uid: String,
    item_id: Option<i64>,
    title: String,
    start_at: DateTime<Utc>,
    location: Option<String>,
    rrule: Option<String>,
    rrule_tz: Option<String>,
    all_day: bool,
    reminders: Option<Vec<i64>>,
    description: Option<String>,
    rdates: Option<String>,
    exdates: Option<String>,
    version: String,
    shown: String,
}

/// « Rappeler 10 min » : the last push of this occurrence, once more. The event does not move.
/// False when there is nothing left to remind of (deleted, hidden, archived).
pub async fn remind_event_again(
    pool: &PgPool,
    event_id: i64,
    occurrence: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<bool> {
    let at = now + Duration::minutes(REMIND_AGAIN_MINUTES);
    let done = sqlx::query(
        "INSERT INTO notifications
         (item_id, event_id, kind, title, body, channel, priority, tags, click, dedupe_key, status, scheduled_at, expires_at, occurrence_start, actions)
         SELECT n.item_id, n.event_id, 'event', n.title, n.body, 'ntfy', n.priority, n.tags, n.click, $3, 'pending', $4, $5, $2, n.actions
         FROM notifications n JOIN events e ON e.id = n.event_id
         WHERE n.event_id = $1 AND n.occurrence_start = $2
           AND NOT e.hidden AND e.trashed_at IS NULL AND NOT e.archived
         ORDER BY n.id DESC LIMIT 1
         ON CONFLICT DO NOTHING",
    )
    .bind(event_id)
    .bind(occurrence)
    .bind(format!("event:{event_id}:{}:again{}", occurrence.to_rfc3339(), at.timestamp()))
    .bind(at)
    .bind(at + Duration::minutes(REMIND_AGAIN_GRACE_MINUTES))
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// « Ignorer » : no more reminder for this occurrence, waiting or to come.
pub async fn ignore_event_occurrence(
    pool: &PgPool,
    event_id: i64,
    occurrence: DateTime<Utc>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO event_reminder_dismissals (event_id, occurrence_start) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(event_id)
    .bind(occurrence)
    .execute(&mut *tx)
    .await?;
    drop_unsent(
        &mut *tx,
        &format!("event:{event_id}:{}:", occurrence.to_rfc3339()),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Drop the reminders of an event that are not out yet (edited, moved by its source, hidden or deleted).
pub async fn cancel_event_reminders(db: impl sqlx::PgExecutor<'_>, event_id: i64) -> Result<()> {
    Ok(drop_unsent(db, &format!("event:{event_id}:")).await?)
}

/// Something changed: drops every push not out yet whose key starts with `prefix` (a LIKE pattern), and frees its key, so the
/// next cycle writes again what is still wanted. One being sent only becomes `failed` for now: its key must
/// stay if it arrives, and [`dispatch_notifications`] deletes it if it does not (#198). It has no error until then:
/// that tells it apart from one given up, also for a snooze that comes after.
pub async fn drop_unsent(db: impl sqlx::PgExecutor<'_>, prefix: &str) -> sqlx::Result<()> {
    // Locked first, in one statement: the dispatcher may take a push or give it back meanwhile.
    // One silenced by a snooze is dropped too; without an error, its send has not ended.
    sqlx::query(
        "WITH unsent AS MATERIALIZED (
             SELECT id, status = 'sending' OR (status = 'skipped' AND error IS NULL) AS under_way
             FROM notifications
             WHERE dedupe_key LIKE $1
               AND (status IN ('pending', 'sending') OR (status = 'skipped' AND attempts > 0))
             ORDER BY id FOR UPDATE),
         dropped AS (
             DELETE FROM notifications n USING unsent u WHERE n.id = u.id AND NOT u.under_way)
         UPDATE notifications n SET status = 'failed', error = NULL
         FROM unsent u WHERE n.id = u.id AND u.under_way",
    )
    .bind(format!("{prefix}%"))
    .execute(db)
    .await?;
    Ok(())
}

/// A snooze or a cancel: every push already tried, or being sent, is over. It becomes `skipped` and keeps its
/// key, so no cycle writes it again. One never tried is deleted: an automatic one comes back.
pub async fn silence_unsent(db: impl sqlx::PgExecutor<'_>, prefix: &str) -> sqlx::Result<()> {
    // Locked first, as above. No error yet on the one being sent: its send will write it. One that a change has made
    // `failed` during its send has none either: a snooze ends it too.
    sqlx::query(
        "WITH unsent AS MATERIALIZED (
             SELECT id, status, attempts FROM notifications
             WHERE dedupe_key LIKE $1
               AND (status IN ('pending', 'sending') OR (status = 'failed' AND error IS NULL))
             ORDER BY id FOR UPDATE),
         dropped AS (
             DELETE FROM notifications n USING unsent u
             WHERE n.id = u.id AND u.status = 'pending' AND u.attempts = 0)
         UPDATE notifications n SET status = 'skipped',
             error = CASE WHEN u.status = 'pending' THEN n.error END
         FROM unsent u WHERE n.id = u.id AND (u.status <> 'pending' OR u.attempts > 0)",
    )
    .bind(format!("{prefix}%"))
    .execute(db)
    .await?;
    Ok(())
}

/// One worker tick: generate reminders and the digest, send what is due,
/// prune old action tokens.
pub async fn run_cycle(
    pool: &PgPool,
    notifier: &Notifier,
    base_url: &str,
) -> Result<(usize, usize)> {
    // First, so that this same tick queues the new words.
    if let Err(e) = drop_outdated(pool).await {
        tracing::warn!("drop outdated pushes failed: {e}");
    }
    if let Err(e) = enqueue_due_reminders(pool, notifier, base_url).await {
        tracing::warn!("enqueue reminders failed: {e}");
    }
    if let Err(e) = enqueue_event_reminders(pool, notifier, base_url, Utc::now()).await {
        tracing::warn!("enqueue event reminders failed: {e}");
    }
    if let Err(e) = enqueue_daily_digest(pool, notifier, base_url, Utc::now()).await {
        tracing::warn!("enqueue digest failed: {e}");
    }
    let out = dispatch_notifications(pool, notifier, base_url).await?;
    if let Err(e) = store::prune_action_tokens(pool).await {
        tracing::warn!("prune action tokens failed: {e}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Engine, IncomingItem};
    use chrono::{SubsecRound, TimeZone};
    use helvyx_core::config::NotificationsConfig;
    use helvyx_core::db::MIGRATOR;
    use helvyx_core::models::Source;
    use serde_json::Value;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const BASE: &str = "https://helvyx.example.test";

    /// Requests seen by the fake ntfy: (headers, JSON body).
    type Seen = Arc<Mutex<Vec<(String, Value)>>>;

    /// Fake ntfy that answers `statuses` in order and records JSON bodies.
    fn fake_ntfy(statuses: Vec<&'static str>) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for status in statuses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                let mut len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                log.lock().unwrap().push((
                    head.to_ascii_lowercase(),
                    serde_json::from_slice(&body).unwrap(),
                ));
                let reply =
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        (format!("http://{address}"), seen)
    }

    async fn setup(ntfy_url: String) -> (PgPool, Notifier) {
        let pool = helvyx_core::testdb::pool().await;
        let cfg = NotificationsConfig {
            desktop: false,
            ntfy_url,
            ntfy_topic: "helvyx-test".into(),
            quiet_start: String::new(),
            quiet_end: String::new(),
            ..Default::default()
        };
        (pool, Notifier::with_timezone(cfg, "Europe/Zurich"))
    }

    async fn add_task(pool: &PgPool, title: &str, due: DateTime<Utc>) -> i64 {
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO tasks (title, due_at, status) VALUES ($1, $2, 'open') RETURNING id",
        )
        .bind(title)
        .bind(due)
        .fetch_one(pool)
        .await
        .unwrap();
        id
    }

    #[test]
    fn reminder_matches_configured_days_and_the_day_itself() {
        let leads = [7, 3, 1];
        assert!(reminder_due(7, &leads));
        assert!(reminder_due(1, &leads));
        assert!(reminder_due(0, &leads));
        assert!(!reminder_due(5, &leads));
        assert!(!reminder_due(-2, &leads));
    }

    #[test]
    fn digest_window_handles_midnight_wrap() {
        let t = |h, m| NaiveTime::from_hms_opt(h, m, 0).unwrap();
        assert!(in_digest_window(t(7, 30), "07:30"));
        assert!(in_digest_window(t(11, 0), "07:30"));
        assert!(!in_digest_window(t(7, 29), "07:30"));
        assert!(!in_digest_window(t(18, 0), "07:30"));
        assert!(in_digest_window(t(0, 30), "23:00"));
        assert!(!in_digest_window(t(8, 0), "bad"));
    }

    #[tokio::test]
    async fn reminders_are_idempotent_and_dispatched_once_with_actions() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let id = add_task(&pool, "Devoir", Utc::now() + Duration::hours(1)).await;

        let created = enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        assert_eq!(created, 1);
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            0
        );

        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (1, 0)
        );
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (0, 0)
        );

        // Clone out so no std Mutex guard is held across the awaits below.
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        let v = &seen[0].1;
        assert!(v["priority"].as_i64().unwrap() >= 4);
        assert_eq!(v["click"], format!("{BASE}/?task={id}"));
        let actions = v["actions"].as_array().unwrap();
        let labels: Vec<&str> = actions
            .iter()
            .map(|a| a["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["Done", "+1 h", "Tomorrow 8:00"]);
        assert!(actions.iter().all(|a| a["action"] == "http"));
        assert_eq!(
            actions[0]["url"],
            format!("{BASE}/api/notifications/action")
        );
        let body: Value = serde_json::from_str(actions[0]["body"].as_str().unwrap()).unwrap();
        let token = body["token"].as_str().unwrap();
        assert_eq!(
            store::redeem_action_token(&pool, token).await.unwrap(),
            Some((ActionTarget::Task(id), ACTION_COMPLETE.to_string()))
        );

        let (status, kind, task_id): (String, String, Option<i64>) =
            sqlx::query_as("SELECT status, kind, task_id FROM notifications")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            (status.as_str(), kind.as_str(), task_id),
            ("sent", "reminder", Some(id))
        );
    }

    #[tokio::test]
    async fn overdue_task_gets_one_urgent_push() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        add_task(&pool, "Dossier à rendre", Utc::now() - Duration::hours(3)).await;

        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            1
        );
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            0
        );
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (1, 0)
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].1["priority"], 5);
        assert_eq!(seen[0].1["tags"][0], "rotating_light");
        assert!(seen[0].1["title"].as_str().unwrap().starts_with("Overdue"));
    }

    async fn new_sync_task(
        pool: &PgPool,
        notifier: &Notifier,
        title: &str,
        due: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> usize {
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO tasks (title, due_at, due_all_day, status, origin, managed_by_source)
             VALUES ($1, $2, true, 'open', 'source', true) RETURNING id",
        )
        .bind(title)
        .bind(due)
        .fetch_one(pool)
        .await
        .unwrap();
        skip_new_task_reminders(pool, notifier, None, id, due, true, now)
            .await
            .unwrap()
    }

    /// Tasks and an event deleted for good while the pass runs: no error, and the others are still reminded of.
    #[tokio::test]
    async fn a_row_deleted_during_the_pass_does_not_stop_the_others() {
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let now = Utc::now();
        let left = async || {
            sqlx::query_scalar::<_, String>("SELECT title FROM notifications ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap()
        };

        // Overdue, read in the order of their due dates: the deleted one comes first.
        add_task(&pool, "Effacée", now - Duration::hours(3)).await;
        add_task(&pool, "Gardée", now - Duration::hours(2)).await;
        let created = helvyx_core::testdb::save_during(
            &pool,
            "DELETE FROM tasks WHERE title = 'Effacée'",
            enqueue_due_reminders_at(&pool, &notifier, BASE, now),
        )
        .await
        .unwrap();
        assert_eq!((created, left().await), (1, vec!["Overdue: Gardée".into()]));

        // The same for « Me rappeler », then for events.
        sqlx::raw_sql(
            "DELETE FROM notifications; DELETE FROM tasks;
             INSERT INTO tasks (title, remind_at) VALUES
                 ('Effacée', now() - interval '2 minutes'), ('Gardée', now() - interval '1 minute');
             INSERT INTO events (uid, title, start_at, manual) VALUES
                 ('a', 'Effacé', now() + interval '5 minutes', true), ('b', 'Gardé', now() + interval '6 minutes', true);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let created = helvyx_core::testdb::save_during(
            &pool,
            "DELETE FROM tasks WHERE title = 'Effacée'",
            enqueue_due_reminders_at(&pool, &notifier, BASE, Utc::now()),
        )
        .await
        .unwrap();
        assert_eq!(
            (created, left().await),
            (1, vec!["Reminder: Gardée".into()])
        );
        let created = helvyx_core::testdb::save_during(
            &pool,
            "DELETE FROM events WHERE title = 'Effacé'",
            enqueue_event_reminders_at(&pool, &notifier, BASE, Utc::now()),
        )
        .await
        .unwrap();
        assert_eq!(created, 1);
        assert_eq!(left().await.len(), 2);
    }

    async fn queued(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar("SELECT title FROM notifications WHERE status = 'pending' ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    /// A task and an event of a source, at local noon: due today, starting in 5 minutes.
    async fn one_task_one_event(pool: &PgPool, now: DateTime<Utc>) {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO sources (id, kind, name) VALUES (1, 'ics', 'S');
             INSERT INTO items (id, source_id, external_id, kind, title) VALUES (1, 1, 'a', 'event', 'I');
             INSERT INTO tasks (item_id, title, due_at) VALUES (1, 'Devoir', '{0}'::timestamptz + interval '3 hours');
             INSERT INTO events (item_id, uid, title, start_at) VALUES (1, 'e', 'Cours', '{0}'::timestamptz + interval '5 minutes');",
            now.to_rfc3339()
        )))
        .execute(pool)
        .await
        .unwrap();
    }

    fn noon() -> DateTime<Utc> {
        chrono_tz::Europe::Zurich
            .with_ymd_and_hms(2026, 5, 4, 12, 0, 0)
            .unwrap()
            .to_utc()
    }

    /// The sync or the user changes the row after the pass read it and before the push is stored: the
    /// change cannot see that push, so the pass must not store it. The next pass decides again.
    #[tokio::test]
    async fn a_change_during_the_pass_leaves_no_push_about_the_past() {
        let now = noon();
        for (change, then) in [
            (
                "UPDATE tasks SET due_at = due_at + interval '1 day'",
                vec!["Tomorrow: Devoir"],
            ),
            (
                "UPDATE tasks SET due_at = due_at + interval '1 hour'",
                vec!["Today: Devoir"],
            ),
            ("UPDATE tasks SET title = 'Rapport'", vec!["Today: Rapport"]),
            ("UPDATE tasks SET status = 'done', done_at = now()", vec![]),
            ("UPDATE tasks SET trashed_at = now()", vec![]),
            ("DELETE FROM tasks", vec![]),
        ] {
            let (pool, notifier) = setup(String::new()).await;
            one_task_one_event(&pool, now).await;
            // The item is locked first, as `follow_source_due` does.
            let user = format!(
                "SELECT 1 FROM items FOR UPDATE; {change}; DELETE FROM notifications WHERE status = 'pending'"
            );
            let pass = enqueue_due_reminders_at(&pool, &notifier, BASE, now);
            let created = helvyx_core::testdb::save_during(&pool, &user, pass)
                .await
                .unwrap();
            assert_eq!((created, queued(&pool).await), (0, vec![]), "{change}");
            enqueue_due_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap();
            assert_eq!(queued(&pool).await, then, "{change}");
        }
    }

    /// The same for « Me rappeler »: it is not lost when the due date moves, and not sent when it was cancelled.
    #[tokio::test]
    async fn a_change_during_the_pass_keeps_the_reminder_asked_for() {
        let now = noon();
        for (change, then) in [
            (
                "due_at = due_at + interval '1 day'",
                vec!["Reminder: Devoir"],
            ),
            ("remind_at = NULL", vec![]),
            ("status = 'done', remind_at = NULL", vec![]),
            ("trashed_at = now(), remind_at = NULL", vec![]),
        ] {
            let (pool, notifier) = setup(String::new()).await;
            one_task_one_event(&pool, now).await;
            sqlx::query("UPDATE tasks SET status = 'late', remind_at = $1")
                .bind(now)
                .execute(&pool)
                .await
                .unwrap();
            let user = format!("SELECT 1 FROM items FOR UPDATE; UPDATE tasks SET {change}");
            let pass = enqueue_due_reminders_at(&pool, &notifier, BASE, now);
            let created = helvyx_core::testdb::save_during(&pool, &user, pass)
                .await
                .unwrap();
            assert_eq!((created, queued(&pool).await), (0, vec![]), "{change}");
            for _ in 0..2 {
                enqueue_due_reminders_at(&pool, &notifier, BASE, now)
                    .await
                    .unwrap();
                assert_eq!(queued(&pool).await, then, "{change}");
            }
        }
    }

    #[tokio::test]
    async fn an_event_changed_during_the_pass_leaves_no_push_about_the_past() {
        let now = noon();
        for (change, then) in [
            (
                "UPDATE events SET start_at = start_at + interval '10 minutes'",
                vec!["12:15 · Cours"],
            ),
            (
                "UPDATE events SET start_at = start_at + interval '1 day'",
                vec![],
            ),
            ("UPDATE events SET trashed_at = now()", vec![]),
            ("DELETE FROM events", vec![]),
        ] {
            let (pool, notifier) = setup(String::new()).await;
            one_task_one_event(&pool, now).await;
            let user = format!("SELECT 1 FROM items FOR UPDATE; {change}");
            let pass = enqueue_event_reminders_at(&pool, &notifier, BASE, now);
            let created = helvyx_core::testdb::save_during(&pool, &user, pass)
                .await
                .unwrap();
            assert_eq!((created, queued(&pool).await), (0, vec![]), "{change}");
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap();
            assert_eq!(queued(&pool).await, then, "{change}");
        }
    }

    /// The change is saved, its waiting pushes are not deleted yet: the dispatch must drop them, not send
    /// them, and free their keys for the next pass.
    #[tokio::test]
    async fn the_claim_drops_a_push_whose_task_or_event_has_changed() {
        for change in [
            "UPDATE tasks SET due_at = due_at + interval '1 minute'",
            "UPDATE tasks SET status = 'done', done_at = now()",
            "UPDATE tasks SET status = 'late'",
            "UPDATE tasks SET trashed_at = now()",
            "DELETE FROM tasks",
            "UPDATE events SET start_at = start_at + interval '1 minute'",
            "UPDATE events SET trashed_at = now()",
            "UPDATE events SET archived = true",
            "DELETE FROM events",
        ] {
            let (url, seen) = fake_ntfy(vec!["200 OK"; 2]);
            let (pool, notifier) = setup(url).await;
            let now = Utc::now();
            one_task_one_event(&pool, now).await;
            // Overdue whatever the hour of the test.
            sqlx::raw_sql("UPDATE tasks SET due_at = now() - interval '1 hour'")
                .execute(&pool)
                .await
                .unwrap();
            let table = change.split(' ').find(|w| w.ends_with('s')).unwrap();
            let pass = async || match table {
                "tasks" => enqueue_due_reminders_at(&pool, &notifier, BASE, now).await,
                _ => enqueue_event_reminders_at(&pool, &notifier, BASE, now).await,
            };
            assert_eq!(pass().await.unwrap(), 1);
            sqlx::raw_sql(change).execute(&pool).await.unwrap();
            let sent = dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap();
            assert_eq!((sent, seen.lock().unwrap().len()), ((0, 0), 0), "{change}");
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(rows, 0, "{change}");
            // Moved only: the next pass sends the new date, once.
            let moved = change.contains("interval") as usize;
            for _ in 0..2 {
                pass().await.unwrap();
                dispatch_notifications(&pool, &notifier, BASE)
                    .await
                    .unwrap();
                assert_eq!(seen.lock().unwrap().len(), moved, "{change}");
            }
        }
    }

    /// What a calendar gives and what a school site gives, both shown by a push soon.
    fn synced(now: DateTime<Utc>) -> (IncomingItem, IncomingItem) {
        let mut event = IncomingItem::new("ev", "event", "Cours");
        event.event_uid = Some("uid".into());
        event.start_at = Some((now + Duration::minutes(5)).trunc_subsecs(0));
        event.location = Some("Salle B12".into());
        event.body_md = Some("Chapitre 4".into());
        let mut task = IncomingItem::new("as", "assignment", "Devoir");
        task.due_at = Some((now + Duration::minutes(20)).trunc_subsecs(0));
        task.body_md = Some("Pages 10 et 11".into());
        (event, task)
    }

    async fn engine(pool: &PgPool, notifier: &Notifier) -> (Engine, Source) {
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'S', '{}')")
            .execute(pool)
            .await
            .unwrap();
        let source = sqlx::query_as("SELECT * FROM sources WHERE id = 1")
            .fetch_one(pool)
            .await
            .unwrap();
        let (tx, _) = tokio::sync::broadcast::channel(4);
        let cfg = Arc::new(helvyx_core::Config::default());
        (Engine::new(cfg, pool.clone(), notifier.clone(), tx), source)
    }

    /// Pushes the fake ntfy got about an event (`event=`) or a task (`task=`), as text.
    fn received(seen: &Seen, link: &str) -> Vec<String> {
        let seen = seen.lock().unwrap();
        let about = seen
            .iter()
            .filter(|(_, v)| v["click"].as_str().is_some_and(|c| c.contains(link)));
        about
            .map(|(_, v)| format!("{} {}", v["title"], v["message"]))
            .collect()
    }

    /// The digest is one more push when the tests run in its hours, in the morning.
    fn without_digest(notifier: &Notifier) {
        let mut s = notifier.settings();
        s.digest_enabled = false;
        notifier.apply_settings(&s);
    }

    fn quiet_now(notifier: &Notifier, quiet: bool) {
        let mut s = notifier.settings();
        let now = notifier.local_now().time();
        let hour = |minutes| {
            (now + Duration::minutes(minutes))
                .format("%H:%M")
                .to_string()
        };
        (s.quiet_start, s.quiet_end) = match quiet {
            true => (hour(-5), hour(10)),
            false => Default::default(),
        };
        notifier.apply_settings(&s);
    }

    async fn waiting(pool: &PgPool) -> Vec<(i64, String)> {
        sqlx::query_as(
            "SELECT id, title || ' ' || body FROM notifications WHERE status = 'pending' ORDER BY id",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// A snooze has ended the push of the day, whose key says the day only. The source then moves the date
    /// within that day: the new hour is announced, once.
    #[tokio::test]
    async fn a_date_moved_by_the_source_is_announced_after_a_snooze() {
        let (url, seen) = fake_ntfy(vec!["500 Internal Server Error", "200 OK", "200 OK"]);
        let (pool, notifier) = setup(url).await;
        let (engine, source) = engine(&pool, &notifier).await;
        let day = notifier.local_now().date_naive() + Duration::days(3);
        let due = |hour| Some(day.and_hms_opt(hour, 0, 0).unwrap().and_utc());
        let (_, mut task) = synced(Utc::now());
        task.due_at = due(12);
        engine.upsert(&source, task.clone()).await.unwrap();
        run_cycle(&pool, &notifier, BASE).await.unwrap();
        silence_unsent(&pool, "task:").await.unwrap();
        run_cycle(&pool, &notifier, BASE).await.unwrap();
        assert_eq!(received(&seen, "task=").len(), 1, "ended by the snooze");

        task.due_at = due(13);
        engine.upsert(&source, task).await.unwrap();
        for _ in 0..2 {
            run_cycle(&pool, &notifier, BASE).await.unwrap();
        }
        let pushes = received(&seen, "task=");
        assert_eq!(pushes.len(), 2, "{pushes:?}");
        let hour = due(13).unwrap().with_timezone(&notifier.timezone());
        let hour = hour.format("%H:%M").to_string();
        assert!(pushes[1].contains(&hour), "{pushes:?}");
    }

    /// The sync changes one thing a push shows, while that push waits (quiet hours, or a send that failed):
    /// the old words are never sent, the new ones are, once.
    #[tokio::test]
    async fn a_waiting_push_never_shows_what_the_sync_has_changed() {
        type Change = fn(&mut IncomingItem);
        let cases: [(&str, &str, Change); 6] = [
            ("event=", "Cours", |i| i.title = "Neuf".into()),
            ("event=", "B12", |i| i.location = Some("Neuf".into())),
            ("event=", "Chapitre", |i| i.body_md = Some("Neuf".into())),
            ("task=", "Devoir", |i| i.title = "Neuf".into()),
            ("task=", "Pages", |i| i.body_md = Some("Neuf".into())),
            ("task=", "Due", |i| {
                i.title = "Neuf".into();
                i.due_at = i.due_at.map(|d| d + Duration::minutes(5));
            }),
        ];
        for (link, old, change) in cases {
            for failed_before in [false, true] {
                let (url, seen) = fake_ntfy(match failed_before {
                    true => [vec!["500 Oops"; 3], vec!["200 OK"; 9]].concat(),
                    false => vec!["200 OK"; 9],
                });
                let (pool, notifier) = setup(url).await;
                let (engine, source) = engine(&pool, &notifier).await;
                let (mut event, mut task) = synced(Utc::now());
                engine.upsert(&source, event.clone()).await.unwrap();
                engine.upsert(&source, task.clone()).await.unwrap();
                quiet_now(&notifier, !failed_before);
                run_cycle(&pool, &notifier, BASE).await.unwrap();
                let before = waiting(&pool).await;
                assert!(before.iter().any(|(_, text)| text.contains(old)), "{old}");
                seen.lock().unwrap().clear();

                match link {
                    "event=" => change(&mut event),
                    _ => change(&mut task),
                }
                engine.upsert(&source, event).await.unwrap();
                engine.upsert(&source, task).await.unwrap();
                sqlx::query("UPDATE notifications SET scheduled_at = NULL")
                    .execute(&pool)
                    .await
                    .unwrap();
                quiet_now(&notifier, false);
                // The send comes before the next pass: the dispatch cleans the queue itself.
                dispatch_notifications(&pool, &notifier, BASE)
                    .await
                    .unwrap();
                assert_eq!(received(&seen, link), [""; 0], "{old}, {failed_before}");
                for _ in 0..2 {
                    run_cycle(&pool, &notifier, BASE).await.unwrap();
                }
                let sent = received(&seen, link);
                assert!(!sent.is_empty(), "{old}, {failed_before}: lost");
                assert!(sent.iter().all(|text| text.contains("Neuf")), "{sent:?}");
                let once: std::collections::HashSet<_> = sent.iter().collect();
                assert_eq!(once.len(), sent.len(), "{sent:?}");
            }
        }
    }

    /// During quiet hours the queue itself follows the change; a sync that changes nothing shown leaves it alone.
    #[tokio::test]
    async fn the_queue_follows_a_sync_that_changes_what_is_shown_and_no_other() {
        let (pool, notifier) = setup(String::new()).await;
        let (engine, source) = engine(&pool, &notifier).await;
        let (mut event, mut task) = synced(Utc::now());
        quiet_now(&notifier, true);
        without_digest(&notifier);
        let sync = async |event: &IncomingItem, task: &IncomingItem| {
            engine.upsert(&source, event.clone()).await.unwrap();
            engine.upsert(&source, task.clone()).await.unwrap();
            run_cycle(&pool, &notifier, BASE).await.unwrap();
            waiting(&pool).await
        };
        let first = sync(&event, &task).await;
        assert!(first.len() >= 2, "{first:?}");
        assert_eq!(sync(&event, &task).await, first);
        // Written again, but no push shows this.
        for item in [&mut event, &mut task] {
            item.labels = vec!["neuf".into()];
            item.author = Some("Quelqu'un".into());
        }
        assert_eq!(sync(&event, &task).await, first);

        event.location = Some("Salle C04".into());
        task.body_md = Some("Page 12".into());
        let then = sync(&event, &task).await;
        assert_eq!(then.len(), first.len());
        for (_, text) in &then {
            assert!(text.contains("C04") || text.contains("Page 12"), "{text}");
        }
    }

    /// The date of the push is not the start of its event: it comes from the rule or from an extra date.
    #[tokio::test]
    async fn a_waiting_push_of_a_repeat_stays_until_its_event_changes() {
        let (pool, notifier) = setup(String::new()).await;
        // Wednesday 31 March 2027, the last day of the month, 20 minutes before each one.
        let occurrence: DateTime<Utc> = "2027-03-31T14:00:00Z".parse().unwrap();
        let now = occurrence - Duration::minutes(20);
        let repeats = [
            (None, Some(r#"["2027-03-31T14:00:00+00:00"]"#)),
            (Some("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR"), None),
            (Some("FREQ=MONTHLY;BYMONTHDAY=1,-1"), None),
            (Some("FREQ=MONTHLY;BYDAY=1MO,-1WE"), None),
            (Some("FREQ=MONTHLY;BYDAY=WE;BYSETPOS=-1"), None),
        ];
        for (n, (rrule, rdates)) in repeats.iter().enumerate() {
            sqlx::query(
                "INSERT INTO events (uid, title, start_at, all_day, rrule, rrule_tz, rdates)
                 VALUES ($1, 'Cours', '2027-02-26T14:00:00Z', false, $2, 'UTC', $3)",
            )
            .bind(format!("s{n}"))
            .bind(rrule)
            .bind(rdates)
            .execute(&pool)
            .await
            .unwrap();
        }
        let queued = async || -> Vec<DateTime<Utc>> {
            sqlx::query_scalar(
                "SELECT occurrence_start FROM notifications WHERE status = 'pending' ORDER BY event_id",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        let enqueue = async || {
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap()
        };
        assert_eq!(enqueue().await, repeats.len());
        drop_outdated(&pool).await.unwrap();
        assert_eq!(queued().await, vec![occurrence; repeats.len()]);
        assert_eq!(enqueue().await, 0);

        sqlx::query("UPDATE events SET title = 'Neuf'")
            .execute(&pool)
            .await
            .unwrap();
        drop_outdated(&pool).await.unwrap();
        assert!(queued().await.is_empty());
        assert_eq!(enqueue().await, repeats.len());
    }

    /// « Me rappeler » has no other trace than its push once queued: dropped for a change, it comes back.
    #[tokio::test]
    async fn a_reminder_asked_for_comes_back_after_a_change() {
        for change in ["zone", "source date", "title", "snoozed again", "done"] {
            let (url, seen) = fake_ntfy(vec!["200 OK"; 9]);
            let (pool, notifier) = setup(url).await;
            let (engine, source) = engine(&pool, &notifier).await;
            let (_, mut task) = synced(Utc::now());
            task.all_day = true;
            task.due_at = Some("2099-05-04T21:59:00Z".parse().unwrap());
            engine.upsert(&source, task.clone()).await.unwrap();
            let run = async |sql: &'static str| sqlx::query(sql).execute(&pool).await.unwrap();
            run("UPDATE tasks SET remind_at = now() - interval '1 minute'").await;
            quiet_now(&notifier, true);
            run_cycle(&pool, &notifier, BASE).await.unwrap();
            assert_eq!(waiting(&pool).await.len(), 1);
            match change {
                "zone" => {
                    let mut cfg = helvyx_core::Config::default();
                    cfg.calendar.timezone = "America/New_York".into();
                    helvyx_core::db::prepare(&pool, &cfg).await.unwrap();
                }
                "source date" => {
                    task.due_at = Some("2099-06-04T21:59:00Z".parse().unwrap());
                    engine.upsert(&source, task).await.unwrap();
                }
                "title" => {
                    task.title = "Neuf".into();
                    engine.upsert(&source, task).await.unwrap();
                }
                "snoozed again" => {
                    run("UPDATE tasks SET title = 'Neuf', remind_at = '2099-01-01T08:00Z'").await;
                }
                _ => {
                    run("UPDATE tasks SET status = 'done', done_at = now()").await;
                }
            }
            quiet_now(&notifier, false);
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap();
            assert_eq!(received(&seen, "task="), [""; 0], "{change}");
            for _ in 0..2 {
                run_cycle(&pool, &notifier, BASE).await.unwrap();
            }
            let back = !matches!(change, "snoozed again" | "done") as usize;
            assert_eq!(received(&seen, "task=").len(), back, "{change}");
            let remind_at: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT remind_at FROM tasks")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(remind_at.is_some(), change == "snoozed again", "{change}");
        }
    }

    /// The user cancels a « Me rappeler » whose outdated push is being dropped: it does not come back.
    #[tokio::test]
    async fn a_reminder_cancelled_while_its_push_is_dropped_stays_cancelled() {
        let (pool, notifier) = setup(String::new()).await;
        sqlx::raw_sql("INSERT INTO tasks (title, remind_at) VALUES ('Devoir', now())")
            .execute(&pool)
            .await
            .unwrap();
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        assert_eq!(waiting(&pool).await.len(), 1);
        sqlx::raw_sql("UPDATE tasks SET title = 'Neuf'")
            .execute(&pool)
            .await
            .unwrap();
        // The two statements of `cancel_reminder`.
        let user =
            "UPDATE tasks SET remind_at = NULL; DELETE FROM notifications WHERE status = 'pending'";
        helvyx_core::testdb::save_during(&pool, user, drop_outdated(&pool))
            .await
            .unwrap();
        let remind_at: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT remind_at FROM tasks")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!((remind_at, waiting(&pool).await), (None, vec![]));
    }

    /// The change comes after `drop_outdated` and before the claim: only the claim can refuse the push.
    #[tokio::test]
    async fn the_claim_refuses_a_push_changed_since_the_queue_was_cleaned() {
        for (link, change) in [
            ("task=", "UPDATE tasks SET title = 'Neuf'"),
            (
                "task=",
                "UPDATE items SET body_md = 'Neuf' WHERE kind = 'assignment'",
            ),
            ("event=", "UPDATE events SET location = 'Neuf'"),
        ] {
            let (url, seen) = fake_ntfy(vec!["200 OK"; 9]);
            let (pool, notifier) = setup(url).await;
            let (engine, source) = engine(&pool, &notifier).await;
            let (event, task) = synced(Utc::now());
            for item in [event, task] {
                engine.upsert(&source, item).await.unwrap();
            }
            quiet_now(&notifier, true);
            run_cycle(&pool, &notifier, BASE).await.unwrap();
            quiet_now(&notifier, false);
            // The dispatch cleans the queue, then waits here to skip this expired push.
            sqlx::raw_sql(
                "INSERT INTO notifications (title, kind, expires_at) VALUES ('Expirée', 'digest', now())",
            )
            .execute(&pool)
            .await
            .unwrap();
            helvyx_core::testdb::save_twice_during(
                &pool,
                "SELECT 1 FROM notifications WHERE title = 'Expirée' FOR UPDATE",
                change,
                dispatch_notifications(&pool, &notifier, BASE),
            )
            .await
            .unwrap();
            assert_eq!(received(&seen, link), [""; 0], "{change}");
            run_cycle(&pool, &notifier, BASE).await.unwrap();
            let sent = received(&seen, link);
            assert!(!sent.is_empty(), "{change}");
            assert!(sent.iter().all(|text| text.contains("Neuf")), "{sent:?}");
        }
    }

    /// « Rappeler 10 min » says the event as it is when it goes out, not as the first push did.
    #[tokio::test]
    async fn remind_again_follows_a_change_of_its_event() {
        let (url, seen) = fake_ntfy(vec!["200 OK"; 9]);
        let (pool, notifier) = setup(url).await;
        let (engine, source) = engine(&pool, &notifier).await;
        let (mut event, _) = synced(Utc::now());
        engine.upsert(&source, event.clone()).await.unwrap();
        run_cycle(&pool, &notifier, BASE).await.unwrap();
        assert_eq!(received(&seen, "event=").len(), 1);
        let start = event.start_at.unwrap();
        assert!(
            remind_event_again(&pool, 1, start, Utc::now())
                .await
                .unwrap()
        );
        event.location = Some("Salle C04".into());
        engine.upsert(&source, event).await.unwrap();
        sqlx::query("UPDATE notifications SET scheduled_at = NULL")
            .execute(&pool)
            .await
            .unwrap();
        dispatch_notifications(&pool, &notifier, BASE)
            .await
            .unwrap();
        assert_eq!(received(&seen, "event=").len(), 1);
        for _ in 0..2 {
            run_cycle(&pool, &notifier, BASE).await.unwrap();
        }
        let sent = received(&seen, "event=");
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(sent[1].contains("C04"), "{sent:?}");
    }

    #[tokio::test]
    async fn first_import_sends_no_overdue_or_missed_morning_push() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let at = |d: u32, h: u32, mi: u32| {
            tz.with_ymd_and_hms(2026, 12, d, h, mi, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        // Clock: 10 Dec 2026, 10:00 local (after the 07:00 morning reminder).
        let now = at(10, 10, 0);

        // Deadlines of the last week or today, created now: already-passed ones get no push.
        assert_eq!(
            new_sync_task(&pool, &notifier, "Hier", at(9, 23, 59), now).await,
            1
        );
        assert_eq!(
            new_sync_task(&pool, &notifier, "Ce matin", at(10, 23, 59), now).await,
            1
        );
        assert_eq!(
            enqueue_due_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            0,
            "no overdue or missed 07:00 push"
        );
        // A deadline tomorrow is still announced (control).
        assert_eq!(
            new_sync_task(&pool, &notifier, "Tomorrow", at(11, 23, 59), now).await,
            0
        );
        assert_eq!(
            enqueue_due_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            1
        );
    }

    fn health_problem(id: &str, level: helvyx_core::health::Level) -> helvyx_core::health::Problem {
        helvyx_core::health::Problem {
            id: id.into(),
            technical: None,
            area: "sources",
            level,
            title: format!("Source en erreur : {id}"),
            detail: "HTTP 404".into(),
            action: "Réglages → Sources".into(),
        }
    }

    #[tokio::test]
    async fn readiness_problems_never_push_even_at_error_level() {
        use helvyx_core::health::Level::Error;
        let (url, _seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, _notifier) = setup(url).await;
        let t0 = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let missing = vec![health_problem("readiness:ntfy", Error)];
        assert_eq!(
            enqueue_health_alerts(&pool, BASE, &missing, t0)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            enqueue_health_alerts(&pool, BASE, &missing, t0 + Duration::hours(2))
                .await
                .unwrap(),
            0
        );
        let watched: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM health_alerts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(watched, 0, "readiness problems are not tracked either");
    }

    #[tokio::test]
    async fn lasting_error_problem_alerts_after_an_hour_and_once_a_day() {
        use helvyx_core::health::Level::{Error, Warning};
        let (url, seen) = fake_ntfy(vec!["200 OK", "200 OK", "200 OK"]);
        let (pool, notifier) = setup(url).await;
        let t0 = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let error = vec![health_problem("source:Moodle", Error)];
        let alert = |at: DateTime<Utc>, problems: &[helvyx_core::health::Problem]| {
            let pool = pool.clone();
            let problems = problems.to_vec();
            async move {
                enqueue_health_alerts(&pool, BASE, &problems, at)
                    .await
                    .unwrap()
            }
        };
        // A warning is never alerted; a fresh error waits an hour.
        let warning = vec![health_problem("update", Warning)];
        assert_eq!(alert(t0, &warning).await, 0);
        assert_eq!(alert(t0 + Duration::hours(2), &warning).await, 0);
        assert_eq!(
            alert(t0 + Duration::hours(2), &error).await,
            0,
            "grace starts now"
        );
        assert_eq!(
            alert(t0 + Duration::hours(2) + Duration::minutes(59), &error).await,
            0
        );

        // Still there after an hour: one push, sent.
        assert_eq!(
            alert(t0 + Duration::hours(3) + Duration::minutes(1), &error).await,
            1
        );
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (1, 0)
        );
        assert_eq!(
            seen.lock().unwrap()[0].1["title"],
            "Helvyx: Source en erreur : source:Moodle"
        );
        // Not again the same day.
        assert_eq!(alert(t0 + Duration::hours(4), &error).await, 0);
        // 24 h after the last alert (03:01): again, at 28:00.
        assert_eq!(alert(t0 + Duration::hours(27), &error).await, 0);
        assert_eq!(alert(t0 + Duration::hours(28), &error).await, 1);

        // Cleared, then back: the grace starts again, no stale alert.
        assert_eq!(alert(t0 + Duration::hours(29), &[]).await, 0);
        assert_eq!(alert(t0 + Duration::hours(30), &error).await, 0);
        assert_eq!(
            alert(t0 + Duration::hours(31) + Duration::minutes(1), &error).await,
            1
        );
    }

    #[tokio::test]
    async fn all_day_task_due_today_still_reminds_before_0700() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let now = tz
            .with_ymd_and_hms(2026, 12, 10, 6, 30, 0)
            .unwrap()
            .with_timezone(&Utc);
        let due = tz
            .with_ymd_and_hms(2026, 12, 10, 23, 59, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            new_sync_task(&pool, &notifier, "Ce soir", due, now).await,
            0
        );
        assert_eq!(
            enqueue_due_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            1,
            "06:30: the morning reminder is not missed yet"
        );
    }

    #[tokio::test]
    async fn all_day_event_created_after_0700_skips_its_missed_morning_push() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let midnight = tz
            .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO events (uid, title, start_at, all_day) VALUES ('today', 'Congé', $1, true) RETURNING id",
        )
        .bind(midnight)
        .fetch_one(&pool)
        .await
        .unwrap();
        // Clock: 10 Dec 2026, 10:00 local, after the 07:00 slot.
        let now = tz
            .with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            skip_missed_all_day_reminder(&pool, &notifier, None, id, midnight, None, now)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            0,
            "the missed 07:00 push is not queued"
        );
    }

    #[tokio::test]
    async fn all_day_event_created_before_0700_keeps_its_morning_push() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let midnight = tz
            .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO events (uid, title, start_at, all_day) VALUES ('early', 'Congé', $1, true) RETURNING id",
        )
        .bind(midnight)
        .fetch_one(&pool)
        .await
        .unwrap();
        let early = tz
            .with_ymd_and_hms(2026, 12, 10, 6, 30, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            skip_missed_all_day_reminder(&pool, &notifier, None, id, midnight, None, early)
                .await
                .unwrap(),
            0
        );
        let seven = tz
            .with_ymd_and_hms(2026, 12, 10, 7, 5, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, seven)
                .await
                .unwrap(),
            1,
            "07:05: the morning push is still due"
        );
    }

    fn weekly(exdates: Option<&str>) -> Stored<'_> {
        Stored {
            rrule: Some("FREQ=WEEKLY"),
            exdates,
            ..Stored::default()
        }
    }

    #[tokio::test]
    async fn weekly_all_day_series_first_imported_after_0700_skips_todays_occurrence() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        // Series started three months ago; 10 Dec 2026 is one of its occurrences.
        let series_start = tz
            .with_ymd_and_hms(2026, 9, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO events (uid, title, start_at, all_day, rrule)
             VALUES ('weekly', 'Congé', $1, true, 'FREQ=WEEKLY') RETURNING id",
        )
        .bind(series_start)
        .fetch_one(&pool)
        .await
        .unwrap();
        // Clock: 10 Dec 2026, 10:00 local, after the 07:00 slot.
        let now = tz
            .with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today_midnight = tz
            .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let today = todays_all_day_occurrences(tz, series_start, weekly(None), now);
        assert_eq!(today, vec![today_midnight]);
        for occ in today {
            assert_eq!(
                skip_missed_all_day_reminder(&pool, &notifier, None, id, occ, None, now)
                    .await
                    .unwrap(),
                1
            );
        }
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            0,
            "today's occurrence: the missed 07:00 push is not queued"
        );
    }

    #[tokio::test]
    async fn series_occurrence_deleted_or_not_due_today_gets_no_skip() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let series_start = tz
            .with_ymd_and_hms(2026, 9, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let now = tz
            .with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        // Today's occurrence is deleted by an EXDATE: no skip, and no push either.
        let deleted = r#"["2026-12-10"]"#;
        assert!(
            todays_all_day_occurrences(tz, series_start, weekly(Some(deleted)), now).is_empty()
        );
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            0,
            "a deleted occurrence gets no push"
        );
        // Another day deleted: today's occurrence still counts.
        let other_day = r#"["2026-12-09"]"#;
        assert_eq!(
            todays_all_day_occurrences(tz, series_start, weekly(Some(other_day)), now).len(),
            1
        );
        // A series on Wednesdays only (9 Dec): today (Thursday) is not an occurrence.
        let wednesdays = tz
            .with_ymd_and_hms(2026, 9, 9, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(todays_all_day_occurrences(tz, wednesdays, weekly(None), now).is_empty());
    }

    #[tokio::test]
    async fn morning_reminder_hour_is_a_setting() {
        use chrono::TimeZone;
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let mut settings = notifier.settings();
        settings.morning_hour = 8;
        notifier.apply_settings(&settings);
        let midnight = tz
            .with_ymd_and_hms(2026, 12, 10, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, all_day) VALUES ('hour', 'Congé', $1, true)",
        )
        .bind(midnight)
        .execute(&pool)
        .await
        .unwrap();
        let at = |h: u32, m: u32| {
            tz.with_ymd_and_hms(2026, 12, 10, h, m, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, at(7, 30))
                .await
                .unwrap(),
            0,
            "07:30 is before the 08:00 setting"
        );
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, at(8, 5))
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn quiet_hours_hold_everything_until_the_window_closes() {
        let (url, seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        let mut s = notifier.settings();
        // A window that always contains "now".
        let now = notifier.local_now().time();
        s.quiet_start = (now - Duration::minutes(5)).format("%H:%M").to_string();
        s.quiet_end = (now + Duration::minutes(10)).format("%H:%M").to_string();
        notifier.apply_settings(&s);
        add_task(&pool, "Urgent", Utc::now() - Duration::hours(1)).await;
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();

        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (0, 0)
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status,): (String,) = sqlx::query_as("SELECT status FROM notifications")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "pending");
    }

    #[tokio::test]
    async fn quiet_hours_let_only_very_important_tasks_through_when_asked() {
        let (url, seen) = fake_ntfy(vec!["200 OK"; 2]);
        let (pool, notifier) = setup(url).await;
        let mut s = notifier.settings();
        let now = notifier.local_now().time();
        s.quiet_start = (now - Duration::minutes(5)).format("%H:%M").to_string();
        s.quiet_end = (now + Duration::minutes(10)).format("%H:%M").to_string();
        s.kinds.tasks_pierce_quiet = true;
        notifier.apply_settings(&s);
        for (title, priority) in [("Vital", 3), ("Important", 2)] {
            let id = add_task(&pool, title, Utc::now() + Duration::minutes(20)).await;
            sqlx::query("UPDATE tasks SET priority = $1 WHERE id = $2")
                .bind(priority)
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }
        insert_event(&pool, "e", Utc::now() + Duration::minutes(20), false).await;
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        enqueue_event_reminders_at(&pool, &notifier, BASE, Utc::now())
            .await
            .unwrap();
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (2, 0)
        );
        let sent = seen.lock().unwrap();
        // « Aujourd'hui » and « dans 20 min », both for the same task.
        assert_eq!(sent.len(), 2);
        assert!(
            sent.iter()
                .all(|(_, push)| push["title"].as_str().unwrap().contains("Vital"))
        );
    }

    #[tokio::test]
    async fn a_switch_turned_off_drops_what_waits_except_what_the_user_asked_for() {
        let (pool, notifier) = setup("http://127.0.0.1:9".into()).await;
        let now = Utc::now();
        let later = now + Duration::hours(1);
        let task = add_task(&pool, "T", now + Duration::minutes(20)).await;
        insert_event(&pool, "e", now + Duration::minutes(20), false).await;
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        enqueue_event_reminders_at(&pool, &notifier, BASE, now)
            .await
            .unwrap();
        let (event, start): (i64, DateTime<Utc>) =
            sqlx::query_as("SELECT id, start_at FROM events")
                .fetch_one(&pool)
                .await
                .unwrap();
        // Asked for by hand: « Rappeler 10 min » and « Me rappeler ».
        assert!(remind_event_again(&pool, event, start, now).await.unwrap());
        sqlx::query("UPDATE tasks SET remind_at = now() - interval '1 minute' WHERE id = $1")
            .bind(task)
            .execute(&pool)
            .await
            .unwrap();
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        // Nothing leaves during this test: only what stays in the queue counts.
        sqlx::query("UPDATE notifications SET scheduled_at = $1")
            .bind(later)
            .execute(&pool)
            .await
            .unwrap();
        let waiting = async || -> (i64, i64, i64) {
            sqlx::query_as(
                "SELECT count(*) FILTER (WHERE task_id IS NOT NULL AND dedupe_key NOT LIKE '%:remind:%'),
                        count(*) FILTER (WHERE event_id IS NOT NULL AND dedupe_key NOT LIKE '%:again%'),
                        count(*) FILTER (WHERE dedupe_key LIKE '%:remind:%' OR dedupe_key LIKE '%:again%')
                 FROM notifications WHERE status = 'pending'",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        };
        let dispatch = async || {
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap()
        };
        dispatch().await;
        let (tasks, events, asked) = waiting().await;
        assert!(tasks >= 1);
        assert_eq!((events, asked), (1, 2));

        let mut s = notifier.settings();
        s.kinds.events_enabled = false;
        // Dropped at once, not held until the end of the quiet hours.
        let clock = notifier.local_now().time();
        s.quiet_start = (clock - Duration::minutes(5)).format("%H:%M").to_string();
        s.quiet_end = (clock + Duration::minutes(10)).format("%H:%M").to_string();
        notifier.apply_settings(&s);
        dispatch().await;
        assert_eq!(waiting().await, (tasks, 0, 2));

        s.kinds.tasks_enabled = false;
        notifier.apply_settings(&s);
        dispatch().await;
        assert_eq!(waiting().await, (0, 0, 2));
    }

    #[tokio::test]
    async fn each_kind_has_its_own_switch_leads_and_digest() {
        let (pool, notifier) = setup("http://127.0.0.1:9".into()).await;
        let now = Utc.with_ymd_and_hms(2030, 3, 12, 8, 0, 0).unwrap();
        insert_event(&pool, "e", now + Duration::minutes(50), false).await;
        add_task(&pool, "T", Utc::now() + Duration::minutes(50)).await;
        let mut s = notifier.settings();
        s.lead_days.clear();
        s.kinds.event_lead_minutes = vec![60, 10];
        s.kinds.events_enabled = false;
        s.kinds.tasks_enabled = false;
        notifier.apply_settings(&s);
        let events = async |at| {
            enqueue_event_reminders_at(&pool, &notifier, BASE, at)
                .await
                .unwrap()
        };
        assert_eq!(events(now).await, 0);
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            0
        );
        s.kinds.events_enabled = true;
        s.kinds.tasks_enabled = true;
        s.kinds.task_lead_minutes = vec![60];
        notifier.apply_settings(&s);
        // One push per lead, never twice.
        assert_eq!(events(now).await, 1);
        assert_eq!(events(now + Duration::minutes(5)).await, 0);
        assert_eq!(events(now + Duration::minutes(41)).await, 1);
        assert!(enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap() >= 1);
        let (soon,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM notifications WHERE dedupe_key LIKE 'task:%:soon60'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(soon, 1);

        let digest = async |kinds: KindSettings| {
            build_digest(&pool, notifier.timezone(), &kinds, now)
                .await
                .unwrap()
        };
        assert!(digest(KindSettings::default()).await.is_some());
        assert!(
            digest(KindSettings {
                digest_events: false,
                digest_tasks: false,
                ..Default::default()
            })
            .await
            .is_none()
        );
    }

    #[test]
    fn whole_day_reminders_open_in_the_morning_or_before_midnight() {
        let tz: Tz = "Europe/Zurich".parse().unwrap();
        let day = Utc.with_ymd_and_hms(2030, 3, 11, 23, 0, 0).unwrap(); // 12 March, local midnight
        let kinds = KindSettings::default();
        let opens = |own: Option<&[i64]>| -> Vec<(String, String)> {
            reminder_windows(day, true, own, &kinds, 7, tz)
                .iter()
                .map(|w| {
                    let at = w.opens.with_timezone(&tz).format("%d %H:%M").to_string();
                    (w.key.clone(), at)
                })
                .collect()
        };
        let pair = |k: &str, at: &str| (k.to_string(), at.to_string());
        assert_eq!(opens(None), [pair("30", "12 07:00")]);
        assert_eq!(opens(Some(&[])), []);
        assert_eq!(
            opens(Some(&[1440, 360, 0])),
            [
                pair("d1", "11 07:00"),
                pair("360", "11 18:00"),
                pair("d0", "12 07:00")
            ]
        );
    }

    #[tokio::test]
    async fn event_push_buttons_remind_again_or_ignore_one_occurrence() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let start = Utc::now() + Duration::minutes(20);
        insert_event(&pool, "e", start, false).await;
        sqlx::query("UPDATE events SET rrule = 'FREQ=WEEKLY', url = 'https://meet.example.test/x'")
            .execute(&pool)
            .await
            .unwrap();
        let queue = async |at| {
            enqueue_event_reminders_at(&pool, &notifier, BASE, at)
                .await
                .unwrap()
        };
        assert_eq!(queue(Utc::now()).await, 1);
        dispatch_notifications(&pool, &notifier, BASE)
            .await
            .unwrap();
        let push = seen.lock().unwrap()[0].1.clone();
        let actions = push["actions"].as_array().unwrap();
        let labels: Vec<&str> = actions
            .iter()
            .map(|a| a["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["Open", "Remind in 10 min", "Ignore"]);
        assert!(!push.to_string().contains("meet.example.test"));

        let body: Value = serde_json::from_str(actions[1]["body"].as_str().unwrap()).unwrap();
        let token = body["token"].as_str().unwrap();
        let (target, action) = store::redeem_action_token(&pool, token)
            .await
            .unwrap()
            .unwrap();
        let ActionTarget::Event(id, occurrence) = target else {
            panic!("an event button acts on an event");
        };
        assert_eq!(action, ACTION_REMIND_AGAIN);
        let now = Utc::now();
        assert!(
            remind_event_again(&pool, id, occurrence, now)
                .await
                .unwrap()
        );
        let (at,): (DateTime<Utc>,) =
            sqlx::query_as("SELECT scheduled_at FROM notifications WHERE status = 'pending'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!((599..=600).contains(&(at - now).num_seconds()));

        // Ignored: the waiting push goes, this occurrence stays silent, next week's does not.
        ignore_event_occurrence(&pool, id, occurrence)
            .await
            .unwrap();
        sqlx::query("DELETE FROM notifications")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(queue(Utc::now()).await, 0);
        let week = occurrence.with_timezone(&notifier.timezone()) + chrono::Days::new(7);
        assert_eq!(
            queue(week.with_timezone(&Utc) - Duration::minutes(20)).await,
            1
        );
    }

    #[tokio::test]
    async fn failed_send_is_retried_later_then_marked_failed() {
        let (url, _seen) = fake_ntfy(vec!["500 Internal Server Error"; 3]);
        let (pool, notifier) = setup(url).await;
        add_task(&pool, "Devoir", Utc::now() + Duration::hours(2)).await;
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();

        for attempt in 1..=3 {
            assert_eq!(
                dispatch_notifications(&pool, &notifier, BASE)
                    .await
                    .unwrap(),
                (0, 1)
            );
            // Make the retry due immediately.
            sqlx::query("UPDATE notifications SET scheduled_at = NULL")
                .execute(&pool)
                .await
                .unwrap();
            let (status, attempts, error): (String, i64, Option<String>) =
                sqlx::query_as("SELECT status, attempts, error FROM notifications")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(attempts, attempt);
            assert!(error.unwrap().contains("500"));
            assert_eq!(status, if attempt < 3 { "pending" } else { "failed" });
        }
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (0, 0)
        );
    }

    #[test]
    fn partial_delivery_without_ntfy_is_a_failure() {
        let partial = Delivery {
            channels: vec!["desktop"],
            errors: vec!["ntfy : connexion impossible".into()],
        };
        let err = partial_failure(true, &partial).unwrap().to_string();
        assert!(err.contains("partial delivery"));
        assert!(err.contains("ntfy : connexion impossible"));
        // ntfy disabled or not configured: the desktop alone is enough.
        assert!(partial_failure(false, &partial).is_none());
        // Desktop failed, ntfy delivered: the phone got it, that is a success.
        let ok = Delivery {
            channels: vec!["ntfy"],
            errors: vec!["bureau : notify-send".into()],
        };
        assert!(partial_failure(true, &ok).is_none());
    }

    #[tokio::test]
    async fn rescheduled_task_gets_fresh_reminders_but_old_ones_never_repeat() {
        let (url, _seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let id = add_task(&pool, "Devoir", Utc::now() + Duration::hours(1)).await;
        enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap();
        dispatch_notifications(&pool, &notifier, BASE)
            .await
            .unwrap();

        // Simulate a restart: nothing new for the same due date.
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            0
        );

        // Local noon tomorrow: exactly one day ahead (lead day 1), whatever
        // the time of day. `now + 1d + 1h` crossed midnight after 23:00 and
        // landed two days out, which no lead day covers.
        let tz = notifier.timezone();
        let tomorrow = Utc::now().with_timezone(&tz).date_naive() + Duration::days(1);
        let noon = local_to_utc(tz, tomorrow.and_hms_opt(12, 0, 0).unwrap()).unwrap();
        sqlx::query("UPDATE tasks SET due_at = $1 WHERE id = $2")
            .bind(noon)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn digest_groups_today_and_overdue_and_is_sent_once_per_day() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let tz = notifier.timezone();
        let today = Utc::now().with_timezone(&tz).date_naive();
        let at = |h| local_to_utc(tz, today.and_hms_opt(h, 0, 0).unwrap()).unwrap();
        add_task(&pool, "Rendre TP", at(16)).await;
        add_task(&pool, "Vieux devoir", at(16) - Duration::days(2)).await;
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, location) VALUES ('e1', 'Cours', $1, 'B12')",
        )
        .bind(at(9))
        .execute(&pool)
        .await
        .unwrap();

        let digest = build_digest(&pool, tz, &KindSettings::default(), at(8))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(digest.title, "Your day: 1 due today, 1 overdue, 1 event");
        assert!(digest.body.contains("• 16:00 Rendre TP"));
        assert!(digest.body.contains("• Vieux devoir"));
        assert!(digest.body.contains("• 09:00 Cours (B12)"));
        assert_eq!(digest.priority, 4);

        let mut s = notifier.settings();
        s.digest_time = "07:30".into();
        notifier.apply_settings(&s);
        assert!(
            !enqueue_daily_digest(&pool, &notifier, BASE, at(6))
                .await
                .unwrap()
        );
        assert!(
            enqueue_daily_digest(&pool, &notifier, BASE, at(8))
                .await
                .unwrap()
        );
        assert!(
            !enqueue_daily_digest(&pool, &notifier, BASE, at(9))
                .await
                .unwrap()
        );

        // Only the digest row is sendable here (no reminders were enqueued).
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (1, 0)
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].1["click"], format!("{BASE}/?view=today"));
        assert!(seen[0].1["actions"].as_array().unwrap().len() == 1);
    }

    /// #194: the digest waits (quiet hours) while one of its two tasks is finished: the push shows what is left.
    #[tokio::test]
    async fn a_waiting_digest_shows_the_state_of_the_moment_it_is_sent() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let done = waiting_digest(&pool, &notifier).await;
        sqlx::query("UPDATE tasks SET status = 'done' WHERE id = $1")
            .bind(done)
            .execute(&pool)
            .await
            .unwrap();
        let sent = dispatch_notifications(&pool, &notifier, BASE).await;
        assert_eq!(sent.unwrap(), (1, 0));
        let push = seen.lock().unwrap()[0].1.clone();
        assert_eq!(push["title"], "Your day: 1 overdue");
        assert_eq!(push["message"], "Overdue:\n• Still open");
        // The history keeps the words that went out.
        let kept: (String, String) = sqlx::query_as("SELECT title, body FROM notifications")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(kept.0, "Your day: 1 overdue");
        assert_eq!(kept.1, "Overdue:\n• Still open");
    }

    #[tokio::test]
    async fn a_waiting_digest_without_any_line_left_is_not_sent() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        waiting_digest(&pool, &notifier).await;
        sqlx::query("UPDATE tasks SET status = 'done'")
            .execute(&pool)
            .await
            .unwrap();
        let sent = dispatch_notifications(&pool, &notifier, BASE).await;
        assert_eq!(sent.unwrap(), (0, 0));
        assert!(seen.lock().unwrap().is_empty());
        let status: String = sqlx::query_scalar("SELECT status FROM notifications")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "skipped");
    }

    /// The server was down since yesterday: today has its own digest, so the old one is not sent beside it.
    #[tokio::test]
    async fn of_two_waiting_digests_only_the_newest_is_sent() {
        let (url, seen) = fake_ntfy(vec!["200 OK", "200 OK"]);
        let (pool, notifier) = setup(url).await;
        let now = Utc::now();
        add_task(&pool, "Overdue", now - Duration::days(2)).await;
        for at in [now - Duration::days(1), now] {
            queue_digest(&pool, &notifier, at).await;
        }
        let sent = dispatch_notifications(&pool, &notifier, BASE).await;
        assert_eq!(sent.unwrap(), (1, 0));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let rows: Vec<String> =
            sqlx::query_scalar("SELECT status FROM notifications ORDER BY dedupe_key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(rows, ["skipped", "sent"]);
    }

    /// A digest set in the evening, held by quiet hours over midnight: it goes out with the state of the morning.
    #[tokio::test]
    async fn an_evening_digest_goes_out_after_the_night() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let evening = Utc::now() - Duration::days(1);
        let done = add_task(&pool, "Finished meanwhile", evening - Duration::hours(1)).await;
        add_task(&pool, "Still open", evening - Duration::hours(2)).await;
        queue_digest(&pool, &notifier, evening).await;
        quiet_now(&notifier, true);
        let held = dispatch_notifications(&pool, &notifier, BASE).await;
        assert_eq!(held.unwrap(), (0, 0));
        sqlx::query("UPDATE tasks SET status = 'done' WHERE id = $1")
            .bind(done)
            .execute(&pool)
            .await
            .unwrap();
        quiet_now(&notifier, false);
        let sent = dispatch_notifications(&pool, &notifier, BASE).await;
        assert_eq!(sent.unwrap(), (1, 0));
        let push = seen.lock().unwrap()[0].1.clone();
        assert_eq!(push["message"], "Overdue:\n• Still open");
    }

    /// Queues the digest of the day of `at`, set at that hour.
    async fn queue_digest(pool: &PgPool, notifier: &Notifier, at: DateTime<Utc>) {
        let mut s = notifier.settings();
        let local = at.with_timezone(&notifier.timezone());
        s.digest_time = local.format("%H:%M").to_string();
        notifier.apply_settings(&s);
        assert!(
            enqueue_daily_digest(pool, notifier, BASE, at)
                .await
                .unwrap()
        );
    }

    /// Queues a digest of two overdue tasks and gives the id of one of them.
    async fn waiting_digest(pool: &PgPool, notifier: &Notifier) -> i64 {
        let now = Utc::now();
        let id = add_task(pool, "Finished meanwhile", now - Duration::hours(1)).await;
        add_task(pool, "Still open", now - Duration::hours(2)).await;
        queue_digest(pool, notifier, now).await;
        id
    }

    /// A weekly series created months ago is in today's digest, at its hour of today; a deleted
    /// occurrence and another weekday's series are not.
    #[tokio::test]
    async fn digest_lists_the_occurrences_of_today() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        // Tuesday 17 March 2026, 07:00 in Zurich. The series started on Tuesday 6 January.
        let now = Utc.with_ymd_and_hms(2026, 3, 17, 6, 0, 0).unwrap();
        for (uid, start, all_day, exdates) in [
            ("Cours", "2026-01-06T09:00:00+00:00", false, None),
            ("Ménage", "2026-01-05T23:00:00+00:00", true, None),
            ("Piscine", "2026-01-07T09:00:00+00:00", false, None),
            (
                "Annulé",
                "2026-01-06T13:00:00+00:00",
                false,
                Some(r#"["2026-03-17T13:00:00+00:00"]"#),
            ),
        ] {
            sqlx::query(
                "INSERT INTO events (uid, title, start_at, all_day, rrule, exdates)
                 VALUES ($1, $1, $2, $3, 'FREQ=WEEKLY', $4)",
            )
            .bind(uid)
            .bind(Stamp::parse(start))
            .bind(all_day)
            .bind(exdates)
            .execute(&pool)
            .await
            .unwrap();
        }
        let digest = build_digest(&pool, notifier.timezone(), &KindSettings::default(), now)
            .await
            .unwrap()
            .expect("a day with a repeated event has a digest");
        assert_eq!(digest.title, "Your day: 2 events");
        assert_eq!(digest.body, "Calendar:\n• all day Ménage\n• 10:00 Cours");
    }

    #[tokio::test]
    async fn empty_day_has_no_digest() {
        let (url, _seen) = fake_ntfy(vec![]);
        let (pool, notifier) = setup(url).await;
        assert!(
            build_digest(
                &pool,
                notifier.timezone(),
                &KindSettings::default(),
                Utc::now()
            )
            .await
            .unwrap()
            .is_none()
        );
    }

    #[tokio::test]
    async fn send_now_records_history_even_on_failure() {
        let (url, _seen) = fake_ntfy(vec!["200 OK", "502 Bad Gateway"]);
        let (pool, notifier) = setup(url).await;
        let (id, delivery) = send_now(&pool, &notifier, "test", &test_notice(BASE))
            .await
            .unwrap();
        assert_eq!(delivery.channels, vec!["ntfy"]);
        assert!(
            send_now(&pool, &notifier, "test", &test_notice(BASE))
                .await
                .is_err()
        );
        let rows: Vec<(i64, String, String)> =
            sqlx::query_as("SELECT id, kind, status FROM notifications ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(rows[0], (id, "test".into(), "sent".into()));
        assert_eq!(rows[1].2, "failed");
    }

    #[tokio::test]
    async fn snoozed_task_sends_its_reminder_at_the_chosen_time() {
        let (url, seen) = fake_ntfy(vec!["200 OK"]);
        let (pool, notifier) = setup(url).await;
        let (task_id,): (i64,) = sqlx::query_as(
            "INSERT INTO tasks (title, due_at, remind_at, status)
             VALUES ('Dossier à reprendre', $1, $2, 'late') RETURNING id",
        )
        .bind(Utc::now() - Duration::days(1))
        .bind(Utc::now() - Duration::minutes(1))
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            1
        );
        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            0
        );
        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (1, 0)
        );

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let v = &seen[0].1;
        assert!(v["priority"].as_i64().unwrap() >= 4);
        assert_eq!(v["click"], format!("{BASE}/?task={task_id}"));
        assert!(v["title"].as_str().unwrap().contains("Dossier à reprendre"));
        assert!(
            v["message"]
                .as_str()
                .unwrap()
                .contains("You asked for this reminder")
        );
    }

    /// #135: a push queued before 0018 is still true after it. Otherwise it is dropped or sent again.
    #[tokio::test]
    async fn a_waiting_push_outlives_the_boolean_flags() {
        let pool = PgPool::connect(&helvyx_core::testdb::url().await)
            .await
            .unwrap();
        for migration in MIGRATOR.iter().filter(|m| m.version < 18) {
            sqlx::raw_sql(migration.sql.clone())
                .execute(&pool)
                .await
                .unwrap();
        }
        // As the version before 0018 wrote them: the flag without a cast.
        let old = |shown: String| shown.replace("::int", "");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO tasks (id, title, due_at, due_all_day) VALUES (1, 'T', '2027-01-05T22:59Z', 1), (2, 'U', '2027-01-05T09:00Z', 0);
             INSERT INTO events (id, uid, title, start_at, all_day) VALUES (1, 'a', 'E', '2027-01-04T23:00Z', 1), (2, 'b', 'F', '2027-01-05T09:00Z', 0);
             INSERT INTO notifications (task_id, title, dedupe_key, actions) SELECT id, title, 'task:' || id, {} FROM tasks;
             INSERT INTO notifications (event_id, title, dedupe_key, actions) SELECT id, title, 'event:' || id, {} FROM events e;",
            old(task_shown()),
            old(event_shown()),
        )))
        .execute(&pool)
        .await
        .unwrap();
        let migration = MIGRATOR.iter().find(|m| m.version == 18).unwrap();
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
        let still: Vec<bool> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT {} FROM notifications n",
            still_true()
        )))
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(still, [true; 4]);
    }

    async fn insert_event(pool: &PgPool, uid: &str, start: DateTime<Utc>, all_day: bool) {
        sqlx::query("INSERT INTO events (uid, title, start_at, all_day) VALUES ($1, $2, $3, $4)")
            .bind(uid)
            .bind(uid)
            .bind(start)
            .bind(all_day)
            .execute(pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn event_reminder_is_one_push_inside_the_30_minute_window_only() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 11, 0, 0).unwrap();
        insert_event(&pool, "in-window", now + Duration::minutes(10), false).await;
        insert_event(&pool, "edge", now + Duration::minutes(30), false).await;
        insert_event(&pool, "too-far", now + Duration::minutes(31), false).await;
        insert_event(&pool, "starts-now", now, false).await;
        insert_event(&pool, "past", now - Duration::minutes(5), false).await;

        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            2
        );
        // A repeated sync never resends the same event.
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            0
        );
        // One minute later the 31-minute event enters the window; only it is new.
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now + Duration::minutes(1))
                .await
                .unwrap(),
            1
        );
        let (count,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM notifications WHERE kind = 'event'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 3);
    }

    #[tokio::test]
    async fn moved_occurrence_is_reminded_at_its_new_time_only() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        // Weekly 10:00 Zurich (09:00Z); the 17 March occurrence moved to 11:00 Zurich
        // (10:00Z) and its original slot is in the series' exdates, as the parser writes it.
        sqlx::query("INSERT INTO events (uid, title, start_at, all_day, rrule, exdates) VALUES ('s', 'Cours', $1, false, 'FREQ=WEEKLY;COUNT=3', $2)")
            .bind(Stamp::parse("2026-03-10T09:00:00+00:00"))
            .bind(r#"["2026-03-17T09:00:00+00:00"]"#)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO events (uid, title, start_at, all_day) VALUES ('s#20260317T090000Z', 'Cours (déplacé)', $1, false)")
            .bind(Stamp::parse("2026-03-17T10:00:00+00:00"))
            .execute(&pool)
            .await
            .unwrap();
        // 30 minutes before the original time: no reminder for it.
        let original = Utc.with_ymd_and_hms(2026, 3, 17, 8, 40, 0).unwrap();
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, original)
                .await
                .unwrap(),
            0
        );
        // 30 minutes before the new time: one reminder, for the moved event.
        let moved = Utc.with_ymd_and_hms(2026, 3, 17, 9, 40, 0).unwrap();
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, moved)
                .await
                .unwrap(),
            1
        );
        let (title,): (String,) =
            sqlx::query_as("SELECT title FROM notifications WHERE kind = 'event'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(title.contains("11:00"), "{title}");
    }

    #[tokio::test]
    async fn deleted_occurrence_of_a_series_gets_no_reminder() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        // Weekly 10:00 Zurich (09:00Z), the 17 March occurrence deleted.
        sqlx::query("INSERT INTO events (uid, title, start_at, all_day, rrule, exdates) VALUES ('series', 'Cours', $1, false, 'FREQ=WEEKLY;COUNT=3', $2)")
            .bind(Stamp::parse("2026-03-10T09:00:00+00:00"))
            .bind(r#"["2026-03-17T09:00:00+00:00"]"#)
            .execute(&pool)
            .await
            .unwrap();
        // 30 minutes before the deleted occurrence: nothing.
        let deleted = Utc.with_ymd_and_hms(2026, 3, 17, 8, 50, 0).unwrap();
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, deleted)
                .await
                .unwrap(),
            0
        );
        // The next occurrence still gets its reminder.
        let next = Utc.with_ymd_and_hms(2026, 3, 24, 8, 50, 0).unwrap();
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, next)
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn all_day_event_is_announced_at_0700_local_on_its_day_only() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        // Europe/Zurich, winter: local midnight of 2026-03-10 = 23:00Z the day before.
        let midnight = Utc.with_ymd_and_hms(2026, 3, 9, 23, 0, 0).unwrap();
        insert_event(&pool, "all-day", midnight, true).await;

        let at = |h, m| Utc.with_ymd_and_hms(2026, 3, 10, h, m, 0).unwrap();
        // 06:59 local: too early. The day before: too early.
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, at(5, 59))
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, midnight - Duration::hours(3))
                .await
                .unwrap(),
            0
        );
        // 07:00 local: one push, then idempotent.
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, at(6, 0))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, at(10, 0))
                .await
                .unwrap(),
            0
        );
        // Expires at the end of the local day.
        let (expires,): (DateTime<Utc>,) =
            sqlx::query_as("SELECT expires_at FROM notifications WHERE kind = 'event'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            expires,
            Utc.with_ymd_and_hms(2026, 3, 10, 23, 0, 0).unwrap()
        );
    }

    #[tokio::test]
    async fn event_push_has_local_time_location_and_sanitized_description() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let now = Utc.with_ymd_and_hms(2026, 3, 10, 11, 0, 0).unwrap();
        let start = now + Duration::minutes(10);
        let (item_id,): (i64,) = sqlx::query_as(
            "INSERT INTO items (external_id, title, body_md)
             VALUES ('e-1', 'Cours', 'Ordre du jour\nhttps://teams.microsoft.com/x\nCode secret: 1234') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO events (item_id, uid, title, start_at, location) VALUES ($1, 'e-body', 'Cours', $2, 'Salle B12')")
            .bind(item_id)
            .bind(start)
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(
            enqueue_event_reminders_at(&pool, &notifier, BASE, now)
                .await
                .unwrap(),
            1
        );
        let (title, body, click): (String, String, String) =
            sqlx::query_as("SELECT title, body, click FROM notifications WHERE kind = 'event'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let tz: Tz = "Europe/Zurich".parse().unwrap();
        let hhmm = start.with_timezone(&tz).format("%H:%M").to_string();
        assert_eq!(title, format!("{hhmm} · Cours"));
        assert_eq!(body, "Salle B12\nOrdre du jour");
        assert_eq!(click, format!("{BASE}/?event=1"));
    }

    #[tokio::test]
    async fn event_reminder_is_never_sent_after_its_event_started() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        // Held (e.g. by quiet hours) past the start: the dispatcher must drop it.
        sqlx::query(
            "INSERT INTO notifications (kind, title, channel, priority, status, expires_at)
             VALUES ('event', '10:00 · Cours', 'ntfy', 4, 'pending', $1)",
        )
        .bind(Utc::now() - Duration::minutes(1))
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(
            dispatch_notifications(&pool, &notifier, BASE)
                .await
                .unwrap(),
            (0, 0)
        );
        let (status,): (String,) =
            sqlx::query_as("SELECT status FROM notifications WHERE kind = 'event'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "skipped");
    }

    #[tokio::test]
    async fn task_push_appends_sanitized_description_and_cleared_stays_cleared() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let due = Utc::now() + Duration::hours(2);
        let kept = add_task(&pool, "Avec note", due).await;
        let cleared = add_task(&pool, "Note effacée", due).await;
        sqlx::query(
            "UPDATE tasks SET description = 'Apporter le classeur https://x.test/a' WHERE id = $1",
        )
        .bind(kept)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE tasks SET description = '' WHERE id = $1")
            .bind(cleared)
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(
            enqueue_due_reminders(&pool, &notifier, BASE).await.unwrap(),
            2
        );
        let bodies: Vec<(String, String)> = sqlx::query_as(
            "SELECT title, body FROM notifications WHERE kind = 'reminder' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let with_note = bodies
            .iter()
            .find(|(t, _)| t.contains("Avec note"))
            .unwrap();
        assert!(
            with_note.1.ends_with("\nApporter le classeur"),
            "{}",
            with_note.1
        );
        let no_note = bodies
            .iter()
            .find(|(t, _)| t.contains("Note effacée"))
            .unwrap();
        assert!(!no_note.1.contains('\n'), "{}", no_note.1);
    }

    /// #144: a task with a date only is stored at 23:59, an hour nobody chose. A real 23:59 is shown.
    #[tokio::test]
    async fn only_a_chosen_hour_is_written_in_the_four_texts() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let tz = notifier.timezone();
        // Thursday 10 December 2026, 08:00 in Zurich.
        let at = |d, h, m| {
            tz.with_ymd_and_hms(2026, 12, d, h, m, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let now = at(10, 8, 0);
        for (all_day, name) in [(true, "date"), (false, "heure")] {
            for (day, remind) in [
                (9, None),
                (10, None),
                (11, None),
                (13, None),
                (20, Some(now)),
            ] {
                sqlx::query(
                    "INSERT INTO tasks (title, due_at, due_all_day, remind_at, status)
                     VALUES ($1, $2, $3, $4, 'open')",
                )
                .bind(format!("{name} {day}"))
                .bind(at(day, 23, 59))
                .bind(all_day)
                .bind(remind)
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        enqueue_due_reminders_at(&pool, &notifier, BASE, now)
            .await
            .unwrap();
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT title, body, dedupe_key FROM notifications ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        let body = |title: &str| {
            let row = rows.iter().find(|(t, _, _)| t == title);
            row.unwrap_or_else(|| panic!("{title}: {rows:?}")).1.clone()
        };
        let late = "\nMark it done, keep it overdue or reschedule it.";
        for (title, text, hour) in [
            ("Today: # 10", "Due today", " at 23:59"),
            ("Tomorrow: # 11", "Due tomorrow (11 Dec)", " at 23:59"),
            ("In 3 days: # 13", "Due on Sunday 13 Dec", " at 23:59"),
            (
                "Reminder: # 20",
                "You asked for this reminder. Due: 20 Dec",
                " 23:59",
            ),
            ("Overdue: # 9", "Overdue since 9 Dec", " at 23:59"),
        ] {
            let end = if title.starts_with("Overdue") {
                late
            } else {
                ""
            };
            assert_eq!(body(&title.replace('#', "date")), format!("{text}.{end}"));
            assert_eq!(
                body(&title.replace('#', "heure")),
                format!("{text}{hour}.{end}")
            );
        }
        // The keys keep the stored hour: they are what stops a second push.
        for key in [
            "task:1:2026-12-09T22:59:00+00:00:overdue",
            "task:2:2026-12-10:0",
            "task:3:2026-12-11:1",
        ] {
            assert!(rows.iter().any(|(_, _, k)| k == key), "{key}: {rows:?}");
        }

        let digest = build_digest(&pool, tz, &KindSettings::default(), now)
            .await
            .unwrap()
            .unwrap();
        assert!(digest.body.contains("• date 10\n"), "{}", digest.body);
        assert!(
            digest.body.contains("• 23:59 heure 10\n"),
            "{}",
            digest.body
        );
    }

    /// #145: an event is in the digest of each day it touches.
    #[tokio::test]
    async fn digest_lists_an_event_on_each_of_its_days() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let tz = notifier.timezone();
        // March 2026: the 16th is a Monday, clocks change on the 29th.
        let at = |d, h| {
            tz.with_ymd_and_hms(2026, 3, d, h, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        for (title, start, end, all_day, rrule, exdates) in [
            ("Voyage", at(16, 0), at(19, 0), true, None, None),
            ("Nuit", at(20, 22), at(21, 9), false, None, None),
            ("Soirée", at(22, 20), at(23, 0), false, None, None),
            (
                "Stage",
                at(3, 0),
                at(5, 0),
                true,
                Some("FREQ=WEEKLY;UNTIL=20260331T000000Z"),
                Some(r#"["2026-03-10","2026-03-17"]"#),
            ),
            (
                "Garde",
                at(7, 22),
                at(8, 9),
                false,
                Some("FREQ=WEEKLY;INTERVAL=3"),
                None,
            ),
        ] {
            sqlx::query(
                "INSERT INTO events (uid, title, start_at, end_at, all_day, rrule, exdates)
                 VALUES ($1, $1, $2, $3, $4, $5, $6)",
            )
            .bind(title)
            .bind(start)
            .bind(end)
            .bind(all_day)
            .bind(rrule)
            .bind(exdates)
            .execute(&pool)
            .await
            .unwrap();
        }
        for (day, lines) in [
            (15, None),
            (16, Some("• all day Voyage")),
            (17, Some("• until Wednesday Voyage")),
            (18, Some("• until Wednesday Voyage")),
            (19, None),
            (20, Some("• 22:00 Nuit")),
            (21, Some("• until 09:00 Nuit")),
            (22, Some("• 20:00 Soirée")),
            (23, None),
            (24, Some("• all day Stage")),
            (25, Some("• until Wednesday Stage")),
            (26, None),
            (28, Some("• 22:00 Garde")),
            (29, Some("• until 09:00 Garde")),
            (30, None),
        ] {
            let digest = build_digest(&pool, tz, &KindSettings::default(), at(day, 7))
                .await
                .unwrap();
            assert_eq!(
                digest.map(|d| d.body),
                lines.map(|l| format!("Calendar:\n{l}")),
                "{day} March"
            );
        }
    }

    /// Six long events do not hide what starts today.
    #[tokio::test]
    async fn digest_puts_what_starts_today_before_running_events() {
        let (pool, notifier) = setup("http://127.0.0.1:1".into()).await;
        let now = Utc.with_ymd_and_hms(2026, 3, 17, 6, 0, 0).unwrap();
        for i in 0..6 {
            sqlx::query(
                "INSERT INTO events (uid, title, start_at, end_at) VALUES ($1, $1, $2, $3)",
            )
            .bind(format!("Long {i}"))
            .bind(now - Duration::days(2))
            .bind(now + Duration::hours(2))
            .execute(&pool)
            .await
            .unwrap();
        }
        insert_event(&pool, "Examen", now + Duration::hours(3), false).await;
        let digest = build_digest(&pool, notifier.timezone(), &KindSettings::default(), now)
            .await
            .unwrap()
            .unwrap();
        assert!(
            digest
                .body
                .starts_with("Calendar:\n• 10:00 Examen\n• until 09:00 Long 0\n"),
            "{}",
            digest.body
        );
        assert!(digest.body.ends_with("… and 1 more"), "{}", digest.body);
    }

    /// #155: the phone gets the text of the description, not its Markdown.
    #[test]
    fn task_description_is_sent_without_its_markdown() {
        for (raw, sent) in [
            ("**Apporter** le __classeur__", "Apporter le classeur"),
            (
                "*vite* et _bien_, ***très*** bien",
                "vite et bien, très bien",
            ),
            ("lancer `cargo test`", "lancer cargo test"),
            (
                "le [formulaire](https://x.test/a_(b)?c=1) signé",
                "le formulaire signé",
            ),
            (
                "[**plan**](www.x.test/a), ![photo](img/a.png)",
                "plan, photo",
            ),
            (
                "[![logo](https://x.test/i)](https://x.test/b) ici",
                "logo ici",
            ),
            ("[écrire](mailto:prof@ecole.test)", "écrire"),
            ("[ouvert](https://x.test/a", "ouvert"),
            (
                "[ouvert](www.x.test/a puis la suite",
                "ouvert puis la suite",
            ),
            (
                "[Voir le\nformulaire](www.x.test/a) signé",
                "Voir le\nformulaire signé",
            ),
            ("[un](www.x.test/(a) et [deux](www.x.test/b)", "un et deux"),
            ("perdu](www.x.test/a) ici", "perdu ici"),
            (
                "[a](www.x.test/a \"Un titre\"), [b](<www.x.test/b c>), [c](mon plan.md)",
                "a, b, c",
            ),
            ("`__init__` et `2*3*4`, **`a_b`**", "__init__ et 2*3*4, a_b"),
            ("``x`*y*`` et *`z`* `seul *ici*", "x*y* et z seul ici"),
            ("`pass**word**` : 1234\nSalle 4", "Salle 4"),
            (
                "pass**word** : 1234\npass__word__ : 1234\nSalle 4",
                "Salle 4",
            ),
            ("_pass_*word* : 1234\nSalle 4", "Salle 4"),
            (
                "Corriger cmd_path avant lundi\nmy_md_page et `md_parser`",
                "Corriger cmd_path avant lundi\nmy_md_page et md_parser",
            ),
            (
                "`tab[i](x)` puis `[[ -f x ]]` et [[Cours|le cours]]",
                "tab[i](x) puis [[ -f x ]] et le cours",
            ),
            (
                "`[a](www.x.test/a)` et `[b](https://x.test/b)` fin",
                "a et fin",
            ),
            (
                "voir [[Cours/Maths|les maths]] et [[Accueil]]",
                "voir les maths et Accueil",
            ),
            ("## Titre\n> cité\n> > # deux", "Titre\ncité\ndeux"),
            ("- [ ] un\n- [x] deux\n  * [ ] trois", "un\ndeux\ntrois"),
            ("un\n- [x]", "un"),
            ("-[ ] collé\n- [x]y", "-[ ] collé\n- [x]y"),
            (
                "**Apporter le\nclasseur** et\n> _le\n> livre_",
                "Apporter le\nclasseur et\nle\nlivre",
            ),
            ("*un\n\ndeux*\n- *a\n- b*", "*un\n\ndeux*\n- *a\n- b*"),
            ("Salle 4\n[Accès salle](mdp.md) : 4321", "Salle 4"),
            ("[Accès](Mot%20de%20passe.md) : 4321\nSalle 4", "Salle 4"),
            ("[[Mot de passe wifi|Wifi]] : 1234\nSalle 4", "Salle 4"),
            (
                "[Cours 1234](https://x.test/j?passcode=99)\nSalle 4",
                "Salle 4",
            ),
            ("- puce\n* puce\n#tag", "- puce\n* puce\n#tag"),
            ("2 * 3 * 4 et file_name_v2", "2 * 3 * 4 et file_name_v2"),
            ("5*3, __debut et a ** b", "5*3, __debut et a ** b"),
            (
                "Salle 4\npass**word** : 1234\nmot de `passe` : x",
                "Salle 4",
            ),
        ] {
            let body = if sent.is_empty() {
                "Corps.".to_string()
            } else {
                format!("Corps.\n{sent}")
            };
            assert_eq!(with_description("Corps.".into(), Some(raw)), body, "{raw}");
        }
        // Cut after the cleaning: the marks and the address do not count.
        let long = format!(
            "[a](https://x.test/{}) {}",
            "u".repeat(600),
            "**é** ".repeat(600)
        );
        let sent = with_description(String::new(), Some(&long));
        assert_eq!(sent.chars().count(), 1 + DESCRIPTION_MAX);
        assert!(sent.starts_with("\na é é"), "{sent}");
    }
}
