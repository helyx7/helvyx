//! Reads one Obsidian note: properties, Dataview fields, Tasks plugin signs, links.
//!
//! Shared by the local source (tasks) and the server's note index, so both understand
//! a note the same way. Nothing here fails: what is not understood stays as text, with
//! a warning. Nothing here writes to the vault.

use chrono::{NaiveDate, NaiveTime};
use helvyx_core::lang::tr;

/// One note, split into its parts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    /// Frontmatter keys in lowercase, in the order of the file, each with its values.
    pub properties: Vec<(String, Vec<String>)>,
    /// `key:: value` alone on its line: a field of the note.
    pub fields: Vec<(String, String)>,
    /// Lines after the frontmatter. `None` is code; comments are taken out.
    pub lines: Vec<Option<String>>,
    /// In French, shown to the user.
    pub warnings: Vec<String>,
}

impl Note {
    pub fn parse(raw: &str) -> Self {
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let (yaml, body) = split_frontmatter(raw);
        let mut note = Self {
            lines: visible_lines(body),
            ..Self::default()
        };
        if let Some(yaml) = yaml {
            (note.properties, note.warnings) = properties(yaml);
        }
        note.fields = note
            .lines
            .iter()
            .flatten()
            .filter_map(|line| line_field(line))
            .collect();
        note
    }

    /// First value of a property, else of a field written in the text.
    pub fn get(&self, key: &str) -> Option<&str> {
        let property = self
            .properties
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, values)| values.first());
        property
            .or_else(|| self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v))
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    fn list(&self, names: [&str; 2]) -> impl Iterator<Item = &String> {
        self.properties
            .iter()
            .filter(move |(k, _)| names.contains(&k.as_str()))
            .flat_map(|(_, values)| values)
    }

    /// Tags of the frontmatter, without `#`; `a/b` stays whole.
    pub fn tags(&self) -> Vec<String> {
        self.list(["tags", "tag"])
            .flat_map(|v| v.split(|c: char| c == ',' || c.is_whitespace()))
            .map(|t| t.trim_start_matches('#').to_string())
            .filter(|t| !t.is_empty())
            .collect()
    }

    pub fn aliases(&self) -> Vec<String> {
        self.list(["aliases", "alias"]).cloned().collect()
    }

    /// Notes and files the text points to, without heading or alias.
    pub fn links(&self) -> Vec<String> {
        self.lines.iter().flatten().flat_map(|l| links(l)).collect()
    }
}

/// The YAML between two `---` lines, and what follows. No closing line: all is text.
fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let mut lines = raw.split_inclusive('\n');
    let Some(first) = lines.next().filter(|l| l.trim_end() == "---") else {
        return (None, raw);
    };
    let start = first.len();
    let mut at = start;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return (Some(&raw[start..at]), &raw[at + line.len()..]);
        }
        at += line.len();
    }
    (None, raw)
}

/// The YAML that Obsidian writes: `key: value`, `[a, b]` and `- a` lists, quotes, blocks.
/// Read line by line, so one bad line loses nothing else.
/// shortcut: nested maps stay one text value, use a YAML crate if a rule needs them.
fn properties(yaml: &str) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut warnings = Vec::new();
    let lines: Vec<&str> = yaml.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let (line, number) = (lines[i], i + 2);
        i += 1;
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let entry = (!line.starts_with([' ', '\t', '-']))
            .then(|| line.split_once(':'))
            .flatten()
            .filter(|(k, v)| !k.trim().is_empty() && (v.is_empty() || v.starts_with([' ', '\t'])));
        let Some((key, value)) = entry else {
            warnings.push(tr!(
                "Unreadable properties, line {number}",
                "Propriétés illisibles, ligne {number}"
            ));
            out.push((String::new(), vec![line.trim().to_string()]));
            continue;
        };
        let key = unquote(key).to_lowercase();
        let value = uncomment(value.trim());
        // The lines that belong to this key: indented, or a list.
        let from = i;
        while i < lines.len()
            && (lines[i].trim().is_empty()
                || lines[i].starts_with([' ', '\t'])
                || lines[i].starts_with("- ")
                || lines[i].trim_end() == "-")
        {
            i += 1;
        }
        let below = &lines[from..i];
        let values = if value.starts_with('[') && !value.starts_with("[[") {
            let whole = format!("{value} {}", below.join(" "));
            if !whole.trim_end().ends_with(']') {
                warnings.push(tr!(
                    "Unreadable properties, line {number}",
                    "Propriétés illisibles, ligne {number}"
                ));
            }
            split_list(whole.trim())
        } else if value.is_empty() || matches!(value, "|" | ">" | "|-" | ">-") {
            let items: Vec<String> = below
                .iter()
                .filter_map(|l| l.trim_start().strip_prefix("- "))
                .map(|v| unquote(uncomment(v.trim())))
                .filter(|v| !v.is_empty())
                .collect();
            let text = below.iter().map(|l| l.trim()).collect::<Vec<_>>();
            match (items.is_empty(), text.join("\n").trim()) {
                (true, "") => Vec::new(),
                (true, text) => vec![text.to_string()],
                _ => items,
            }
        } else {
            if let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\''))
                && (value.len() < 2 || !value.ends_with(quote))
            {
                warnings.push(tr!(
                    "Unreadable properties, line {number}",
                    "Propriétés illisibles, ligne {number}"
                ));
            }
            let mut text = unquote(value);
            for more in below.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
                text = format!("{text} {more}");
            }
            vec![text]
        };
        if out.iter().any(|(k, _)| *k == key) {
            warnings.push(tr!(
                "Duplicate property “{key}”, line {number}",
                "Propriété « {key} » en double, ligne {number}"
            ));
        }
        out.push((key, values));
    }
    (out, warnings)
}

fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    ['"', '\'']
        .iter()
        .find_map(|q| raw.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(raw)
        .to_string()
}

/// ` # comment` after a value that is not quoted.
fn uncomment(value: &str) -> &str {
    if value.starts_with(['"', '\'']) {
        return value;
    }
    value.find(" #").map_or(value, |at| value[..at].trim_end())
}

/// `[a, "b, c", [[Note, x]]]`: commas inside quotes or links do not split.
fn split_list(raw: &str) -> Vec<String> {
    let inner = raw.strip_prefix('[').unwrap_or(raw);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    let mut out = vec![String::new()];
    let (mut quote, mut depth) = (None, 0);
    for c in inner.chars() {
        match c {
            '"' | '\'' if quote == Some(c) => quote = None,
            '"' if quote.is_none() => quote = Some(c),
            // An apostrophe inside a word is not a quote.
            '\'' if quote.is_none() && out.last().is_some_and(|w| w.trim().is_empty()) => {
                quote = Some(c);
            }
            '[' if quote.is_none() => depth += 1,
            ']' if quote.is_none() => depth -= 1,
            ',' if quote.is_none() && depth <= 0 => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(word) = out.last_mut() {
            word.push(c);
        }
    }
    out.iter()
        .map(|v| unquote(v))
        .filter(|v| !v.is_empty())
        .collect()
}

/// Lines a reader sees: `None` for code, `%% %%` and `<!-- -->` comments taken out.
/// A comment that is never closed stays as text: it must not hide the rest of the note.
fn visible_lines(body: &str) -> Vec<Option<String>> {
    let lines: Vec<&str> = body.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut fence: Option<(char, usize)> = None;
    let mut closer: Option<&str> = None;
    let mut unclosed = [false; 2];
    for (i, line) in lines.iter().enumerate() {
        if closer.is_none() {
            let inner = unquoted(line).trim();
            let mark = inner.chars().next().filter(|c| matches!(c, '`' | '~'));
            let count = mark.map_or(0, |m| inner.chars().take_while(|c| *c == m).count());
            match (fence, mark) {
                (Some((open, size)), _) => {
                    let closes = mark == Some(open) && count >= size && inner.len() == count;
                    if closes {
                        fence = None;
                    }
                    out.push(None);
                    continue;
                }
                (None, Some(mark)) if count >= 3 && !inner[count..].contains('`') => {
                    fence = Some((mark, count));
                    out.push(None);
                    continue;
                }
                _ => {}
            }
        }
        let mut seen = String::new();
        let mut rest = *line;
        loop {
            if let Some(end) = closer {
                let Some(at) = rest.find(end) else { break };
                rest = &rest[at + end.len()..];
                closer = None;
            }
            let next = [("%%", "%%"), ("<!--", "-->")]
                .into_iter()
                .enumerate()
                .filter(|(n, _)| !unclosed[*n])
                .filter_map(|(n, (open, close))| Some((rest.find(open)?, n, open, close)))
                // Between backquotes it is code, not a comment.
                .filter(|(at, ..)| rest[..*at].matches('`').count() % 2 == 0)
                .min();
            let Some((at, n, open, close)) = next else {
                seen.push_str(rest);
                break;
            };
            let after = &rest[at + open.len()..];
            if after.contains(close) || lines[i + 1..].iter().any(|l| l.contains(close)) {
                seen.push_str(&rest[..at]);
                rest = after;
                closer = Some(close);
            } else {
                unclosed[n] = true;
            }
        }
        out.push(Some(seen));
    }
    out
}

/// The line without its `>` marks (quotes and callouts).
pub fn unquoted(line: &str) -> &str {
    let mut line = line;
    while let Some(rest) = line.trim_start().strip_prefix('>') {
        line = rest.strip_prefix(' ').unwrap_or(rest);
    }
    line
}

/// `## Title` gives (2, "Title"). `#tag` is not a heading.
pub fn heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line.chars().take_while(|c| *c == '#').count();
    let text = &line[level..];
    ((1..=6).contains(&level) && (text.is_empty() || text.starts_with([' ', '\t'])))
        .then(|| (level, text.trim().trim_end_matches('#').trim_end()))
}

/// State of a checkbox, from the character between its brackets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Open,
    InProgress,
    Done,
    Cancelled,
    Forwarded,
}

/// A date, with its time when one is written.
pub type When = (NaiveDate, Option<NaiveTime>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkbox<'a> {
    pub indent: usize,
    pub mark: Mark,
    pub text: &'a str,
}

/// `- [ ]`, `* [ ]`, `+ [ ]`, `1. [ ]`, `1) [ ]`, also inside a quote. An unknown
/// character (`[?]`, `[!]`) is an open task: themes give them their own meaning.
pub fn checkbox(line: &str) -> Option<Checkbox<'_>> {
    let line = unquoted(line);
    let item = line.trim_start();
    let indent = line[..line.len() - item.len()]
        .chars()
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    let digits = item.chars().take_while(char::is_ascii_digit).count();
    let rest = if digits > 0 {
        item[digits..].strip_prefix(['.', ')'])?
    } else {
        item.strip_prefix(['-', '*', '+'])?
    };
    let boxed = rest.trim_start().strip_prefix('[')?;
    let mark = boxed.chars().next()?;
    let text = boxed[mark.len_utf8()..].strip_prefix(']')?;
    // `- [x](address)` is a link.
    if rest.len() == rest.trim_start().len() || text.starts_with('(') || mark == '[' {
        return None;
    }
    Some(Checkbox {
        indent,
        mark: match mark {
            'x' | 'X' => Mark::Done,
            '/' => Mark::InProgress,
            '-' => Mark::Cancelled,
            '>' => Mark::Forwarded,
            _ => Mark::Open,
        },
        text: text.trim(),
    })
}

/// What a task line says besides its title.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields {
    /// The text without fields, tags and block id. Still Markdown.
    pub text: String,
    pub due: Option<When>,
    pub scheduled: Option<When>,
    pub start: Option<When>,
    pub priority: Option<i64>,
    pub status: Option<Mark>,
    pub repeat: Option<String>,
    pub project: Option<String>,
    pub tags: Vec<String>,
    /// Fields without a rule here, as written.
    pub other: Vec<(String, String)>,
}

impl Fields {
    /// `false` when the value is not understood: the caller keeps the text.
    fn set(&mut self, key: &str, value: &str) -> bool {
        fn put<T>(slot: &mut Option<T>, value: Option<T>) -> bool {
            let ok = value.is_some();
            if slot.is_none() {
                *slot = value;
            }
            ok
        }
        match key {
            "due" => put(&mut self.due, date(value)),
            "scheduled" => put(&mut self.scheduled, date(value)),
            "start" => put(&mut self.start, date(value)),
            "priority" => put(&mut self.priority, priority(value)),
            "status" => put(&mut self.status, status(value)),
            "repeat" => put(&mut self.repeat, Some(value.to_string())),
            "project" => put(&mut self.project, Some(plain(value))),
            _ => {
                self.other.push((key.to_string(), value.to_string()));
                true
            }
        }
    }
}

/// Signs of the Tasks plugin that carry a date.
const DATES: [(&str, &str); 9] = [
    ("📅", "due"),
    ("📆", "due"),
    ("🗓", "due"),
    ("⏳", "scheduled"),
    ("⌛", "scheduled"),
    ("🛫", "start"),
    ("✅", "completion"),
    ("❌", "cancelled"),
    ("➕", "created"),
];
/// Helvyx has four levels, the plugin six: the sign itself is kept in `items.raw`.
const PRIORITIES: [(&str, i64); 5] = [("🔺", 3), ("⏫", 2), ("🔼", 2), ("🔽", 1), ("⏬", 1)];
const WORDS: [(&str, &str); 4] = [
    ("🔁", "repeat"),
    ("🆔", "id"),
    ("⛔", "dependson"),
    ("🏁", "oncompletion"),
];

/// Reads a task line. A field may be anywhere in the line, not only at its end.
pub fn fields(raw: &str) -> Fields {
    let mut out = Fields::default();
    let text = bracket_fields(raw, &mut out);
    let mut kept = String::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        // Some keyboards add an invisible variation mark after the sign.
        let after = |sign: &str| {
            Some(
                rest.strip_prefix(sign)?
                    .trim_start_matches(['\u{fe0f}', '\u{fe0e}'])
                    .trim_start(),
            )
        };
        if let Some((key, tail)) = DATES.iter().find_map(|(s, key)| Some((*key, after(s)?)))
            && let Some((when, len)) = leading_date(tail)
        {
            match key {
                "due" | "scheduled" | "start" => {
                    let slot = match key {
                        "due" => &mut out.due,
                        "scheduled" => &mut out.scheduled,
                        _ => &mut out.start,
                    };
                    slot.get_or_insert(when);
                }
                _ => out.other.push((key.into(), when.0.to_string())),
            }
            rest = &tail[len..];
        } else if let Some((level, tail)) = PRIORITIES
            .iter()
            .find_map(|(s, level)| Some((*level, after(s)?)))
        {
            out.priority.get_or_insert(level);
            rest = tail;
        } else if let Some((key, tail)) = WORDS.iter().find_map(|(s, key)| Some((*key, after(s)?)))
        {
            let len = tail
                .find(|c: char| {
                    !(c.is_ascii_alphanumeric()
                        || matches!(c, ',' | '-' | '_')
                        || (key == "repeat" && matches!(c, ' ' | '!')))
                })
                .unwrap_or(tail.len());
            if len > 0 {
                out.set(key, tail[..len].trim());
            }
            rest = &tail[len..];
        } else {
            kept.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        kept.push(' ');
    }
    out.text = take_tags(&kept, &mut out.tags);
    out
}

/// Takes `[key:: value]`, `(key:: value)` and `@due(date)` out of the text.
fn bracket_fields(raw: &str, out: &mut Fields) -> String {
    let mut kept = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find(['[', '(', '@']) {
        kept.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(tail) = rest.strip_prefix("@due(")
            && let Some(end) = tail.find(')')
            && out.set("due", &tail[..end])
        {
            rest = &tail[end + 1..];
            kept.push(' ');
            continue;
        }
        let close = match &rest[..1] {
            "[" => ']',
            "(" => ')',
            _ => '\0',
        };
        if let Some(end) = closing(rest, close)
            && let Some((key, value)) = rest[1..end].split_once("::")
            && let Some(key) = field_key(key)
            && out.set(&key, value.trim())
        {
            rest = &rest[end + 1..];
            kept.push(' ');
        } else if let Some(end) = rest.strip_prefix("[[").and_then(|r| r.find("]]")) {
            kept.push_str(&rest[..end + 4]);
            rest = &rest[end + 4..];
        } else {
            kept.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    kept + rest
}

/// Position of the bracket that closes the first one of `text`.
fn closing(text: &str, close: char) -> Option<usize> {
    let open = text.chars().next()?;
    let mut depth = 0;
    // A field is short: without a limit, a line of 100 000 brackets would take minutes.
    for (i, c) in text.char_indices().take(1_000) {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Dataview: case, bold and spaces do not count (`**Due Date**` is `due-date`).
fn field_key(raw: &str) -> Option<String> {
    let key = raw.replace(['*', '_', '~'], "").trim().to_lowercase();
    let words = key.split_whitespace().collect::<Vec<_>>().join("-");
    (!words.is_empty()
        && words
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/')))
    .then_some(words)
}

/// `key:: value` alone on its line, or as a list item that is not a task.
fn line_field(line: &str) -> Option<(String, String)> {
    let line = unquoted(line).trim();
    if checkbox(line).is_some() {
        return None;
    }
    let line = line.strip_prefix("- ").unwrap_or(line);
    let (key, value) = line.split_once("::")?;
    let value = value.trim();
    (!value.is_empty()).then_some((field_key(key)?, value.to_string()))
}

/// Tags out of the text. One in the middle of a sentence keeps its word.
fn take_tags(text: &str, tags: &mut Vec<String>) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let tag = |word: &str| {
        word.strip_prefix('#')
            .map(|t| t.trim_end_matches([',', '.', ';', ':', '!', '?']))
            .filter(|t| {
                t.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
                    && t.chars().any(|c| !c.is_ascii_digit())
            })
            .map(str::to_string)
    };
    let is_block_id = |word: &str| {
        word.len() > 1
            && word.starts_with('^')
            && word[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let end = words
        .iter()
        .rposition(|w| tag(w).is_none() && !is_block_id(w))
        .map_or(0, |at| at + 1);
    tags.extend(words.iter().filter_map(|w| tag(w)));
    words[..end]
        .iter()
        .map(|w| tag(w).map_or(*w, |_| &w[1..]))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A whole value that is a date: `2026-12-16`, `2026-12-16T14:00`, `16.12.2026`,
/// quoted or as a link to a daily note.
pub fn date(raw: &str) -> Option<When> {
    let raw = unquote(raw.trim().trim_start_matches("[[").trim_end_matches("]]"));
    let (when, len) = leading_date(&raw)?;
    // Seconds and a time zone may follow a time; words may not follow a date.
    let tail = &raw[len..];
    (tail.is_empty() || (when.1.is_some() && !tail.contains(char::is_whitespace))).then_some(when)
}

/// The date at the start of `text`, and its length in bytes.
fn leading_date(text: &str) -> Option<(When, usize)> {
    let len = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '.')))
        .unwrap_or(text.len());
    let day = ["%Y-%m-%d", "%d.%m.%Y"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(text[..len].trim_end_matches('.'), f).ok())
        // `%Y` also reads the year 26.
        .filter(|d| (1970..=9999).contains(&chrono::Datelike::year(d)))?;
    let time = text[len..]
        .strip_prefix(['T', ' '])
        .and_then(|t| t.get(..5))
        .filter(|t| t.as_bytes()[2] == b':')
        .and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok());
    Some(((day, time), if time.is_some() { len + 6 } else { len }))
}

/// Level of Helvyx (0 to 3) for a word of the Tasks plugin, in English or French.
pub fn priority(raw: &str) -> Option<i64> {
    let raw = raw.trim().to_lowercase();
    if let Some((_, level)) = PRIORITIES.iter().find(|(sign, _)| raw.starts_with(sign)) {
        return Some(*level);
    }
    Some(match raw.as_str() {
        "highest" | "urgent" | "urgente" | "très importante" | "très haute" => 3,
        "high" | "medium" | "importante" | "haute" | "moyenne" => 2,
        "low" | "lowest" | "basse" => 1,
        "none" | "normal" | "normale" => 0,
        _ => return None,
    })
}

pub fn status(raw: &str) -> Option<Mark> {
    let words = raw.trim().to_lowercase().replace(['-', '_'], " ");
    Some(match words.as_str() {
        "done" | "complete" | "completed" | "fini" | "finie" | "fait" | "faite" | "terminé"
        | "terminée" | "x" => Mark::Done,
        "cancelled" | "canceled" | "annulé" | "annulée" => Mark::Cancelled,
        "in progress" | "doing" | "en cours" => Mark::InProgress,
        "todo" | "to do" | "open" | "à faire" => Mark::Open,
        _ => return None,
    })
}

/// Targets of `[[Note#Heading|Alias]]`, `![[file]]` and links to a file of the vault.
pub fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else { break };
        let target = rest[..end].split(['|', '#']).next().unwrap_or_default();
        let target = target.trim_end_matches('\\').trim();
        if !target.is_empty() {
            out.push(target.to_string());
        }
        rest = &rest[end + 2..];
    }
    let mut rest = text;
    while let Some(start) = rest.find("](") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].trim();
        let lower = target.to_ascii_lowercase();
        if !lower.starts_with("http") && [".pdf", ".md", ".docx"].iter().any(|e| lower.ends_with(e))
        {
            out.push(target.to_string());
        }
        rest = &rest[end + 1..];
    }
    out
}

/// Markdown to plain text: wikilinks, links, emphasis, code. The keys of imported
/// tasks come from this text: a change here re-creates them.
pub fn plain(raw: &str) -> String {
    let mut s = raw.replace("\\|", "|");
    // [[target|label]] -> label, [[target]] -> target
    while let Some(start) = s.find("[[") {
        let Some(len) = s[start..].find("]]") else {
            break;
        };
        let inner = &s[start + 2..start + len];
        let label = inner.rsplit('|').next().unwrap_or(inner).to_string();
        s.replace_range(start..start + len + 2, &label);
    }
    // [text](url) -> text
    while let Some(mid) = s.find("](") {
        let Some(open) = s[..mid].rfind('[') else {
            break;
        };
        let Some(close) = s[mid..].find(')') else {
            break;
        };
        let label = s[open + 1..mid].to_string();
        s.replace_range(open..mid + close + 1, &label);
    }
    s.replace(['*', '`'], "").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> When {
        (NaiveDate::from_ymd_opt(y, m, d).unwrap(), None)
    }

    #[test]
    fn reads_the_properties_obsidian_writes() {
        let note = Note::parse(
            "\u{feff}---\r\ntitle: \"Un : deux\"\r\ntags:\r\n  - cours/maths\r\n  - \"#examen\"\r\naliases: [Maths, \"Algèbre, bases\"]\r\nup: \"[[Accueil]]\"\r\nproject: [[Projet A]]\r\ndue: 2026-12-16 # rendu\r\ncssclasses:\r\n---\r\nTexte\r\n",
        );
        assert_eq!(note.warnings, Vec::<String>::new());
        assert_eq!(note.get("title"), Some("Un : deux"));
        assert_eq!(note.tags(), ["cours/maths", "examen"]);
        assert_eq!(note.aliases(), ["Maths", "Algèbre, bases"]);
        assert_eq!(note.get("up"), Some("[[Accueil]]"));
        assert_eq!(note.get("project"), Some("[[Projet A]]"));
        assert_eq!(note.get("due"), Some("2026-12-16"));
        assert_eq!(note.get("cssclasses"), None);
        assert_eq!(note.lines, [Some("Texte".to_string())]);
    }

    #[test]
    fn tags_may_be_one_text_or_an_inline_list_and_never_hold_aliases() {
        let tags = |yaml: &str| Note::parse(&format!("---\n{yaml}\n---\n")).tags();
        assert_eq!(tags("tags: cours"), ["cours"]);
        assert_eq!(tags("tags: [a, b/c]"), ["a", "b/c"]);
        assert_eq!(tags("tags: a, b"), ["a", "b"]);
        assert_eq!(tags("tags:\n- a\naliases:\n- Pas un tag"), ["a"]);
        assert_eq!(tags("aliases:\n  - Pas un tag"), Vec::<String>::new());
    }

    #[test]
    fn a_broken_property_loses_neither_the_others_nor_the_text() {
        let note = Note::parse(
            "---\ntags: [a, b\nn'importe quoi\ndue: 2026-12-16\n---\n# Titre\n- [ ] Rendre 📅 2026-12-20",
        );
        assert_eq!(note.get("due"), Some("2026-12-16"));
        assert_eq!(note.warnings.len(), 2);
        assert!(
            note.properties
                .iter()
                .any(|(_, v)| v == &["n'importe quoi"])
        );
        assert_eq!(note.lines.len(), 2);
        // Never closed: all of it is text.
        let open = Note::parse("---\ndue: 2026-12-16\nTexte");
        assert!(open.properties.is_empty());
        assert_eq!(open.lines.len(), 3);
    }

    #[test]
    fn code_and_comments_are_not_read() {
        let seen = |raw: &str| {
            Note::parse(raw)
                .lines
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        assert_eq!(seen("a\n```md\nb\n~~~\n```\nc"), ["a", "c"]);
        assert_eq!(seen("~~~~\nb\n~~~\nb\n~~~~\nc"), ["c"]);
        assert_eq!(seen("> ```\n> b\n> ```\nc"), ["c"]);
        assert_eq!(seen("a %%b%% c\n%%\nb\n%%\nd"), ["a  c", "", "", "", "d"]);
        assert_eq!(seen("a <!-- b\nb --> c"), ["a ", " c"]);
        assert_eq!(seen("50 %% de plus\nsuite"), ["50 %% de plus", "suite"]);
        assert_eq!(seen("`%%` a\n`%%` b"), ["`%%` a", "`%%` b"]);
    }

    #[test]
    fn every_list_mark_and_state_is_a_checkbox() {
        for (line, mark) in [
            ("- [ ] A", Mark::Open),
            ("* [x] A", Mark::Done),
            ("+ [X] A", Mark::Done),
            ("1. [/] A", Mark::InProgress),
            ("12) [-] A", Mark::Cancelled),
            ("> - [>] A", Mark::Forwarded),
            ("- [?] A", Mark::Open),
        ] {
            let found = checkbox(line).unwrap_or_else(|| panic!("{line}"));
            assert_eq!((found.mark, found.text), (mark, "A"), "{line}");
        }
        assert_eq!(checkbox("\t- [ ] A").unwrap().indent, 4);
        for line in [
            "- A",
            "- [x](https://a.example)",
            "[ ] A",
            "-[ ] A",
            "2026. A",
        ] {
            assert_eq!(checkbox(line), None, "{line}");
        }
    }

    #[test]
    fn tasks_signs_and_dataview_fields_say_the_same() {
        let signs = fields(
            "Rendre le **plan** ⏫ #cours/bd 📅 2026-12-16 ⏳ 2026-12-14 🛫 2026-12-10 🔁 every week",
        );
        assert_eq!(signs.text, "Rendre le **plan**");
        assert_eq!(signs.priority, Some(2));
        assert_eq!(signs.tags, ["cours/bd"]);
        assert_eq!(signs.due, Some(day(2026, 12, 16)));
        assert_eq!(signs.scheduled, Some(day(2026, 12, 14)));
        assert_eq!(signs.start, Some(day(2026, 12, 10)));
        assert_eq!(signs.repeat.as_deref(), Some("every week"));
        let dataview = fields(
            "Rendre le **plan** [priority:: high] #cours/bd [due:: 2026-12-16] (scheduled:: 2026-12-14) [Start:: 2026-12-10] [repeat:: every week]",
        );
        assert_eq!(dataview, signs);
    }

    #[test]
    fn text_after_a_field_and_unknown_fields_are_kept() {
        let f = fields("📅 2026-12-16 14:30 Rendre au #secrétariat le dossier [salle:: B12] ^abc1");
        assert_eq!(f.text, "Rendre au secrétariat le dossier");
        assert_eq!(f.tags, ["secrétariat"]);
        assert_eq!(f.due.unwrap().1, NaiveTime::from_hms_opt(14, 30, 0));
        assert_eq!(f.other, [("salle".to_string(), "B12".to_string())]);
        // Not a date: the text stays as written.
        assert_eq!(fields("Rendre 📅 demain").text, "Rendre 📅 demain");
        assert_eq!(fields("Voir [due:: demain]").text, "Voir [due:: demain]");
        assert_eq!(fields("Ticket #42").text, "Ticket #42");
        assert_eq!(
            fields("Lire [[Note, a|b]] (vite)").text,
            "Lire [[Note, a|b]] (vite)"
        );
    }

    #[test]
    fn invisible_marks_and_wide_spaces_do_not_hide_a_field() {
        let f = fields("Rendre\u{a0}🗓\u{fe0f}\u{a0}2026-12-16 ⏫\u{fe0f}");
        assert_eq!(f.due, Some(day(2026, 12, 16)));
        assert_eq!((f.text.as_str(), f.priority), ("Rendre", Some(2)));
    }

    #[test]
    fn dates_are_read_whole_or_not_at_all() {
        assert_eq!(date("[[2026-12-16]]"), Some(day(2026, 12, 16)));
        assert_eq!(date("\"16.12.2026\""), Some(day(2026, 12, 16)));
        assert_eq!(
            date("2026-12-16T14:00:00Z").unwrap().1,
            NaiveTime::from_hms_opt(14, 0, 0)
        );
        for bad in ["demain", "2026-13-45", "2026-12-16 environ", "26-1-1", ""] {
            assert_eq!(date(bad), None, "{bad}");
        }
    }

    #[test]
    fn note_fields_stand_alone_on_their_line() {
        let note = Note::parse(
            "**Due**:: 2026-12-16\n- projet:: X\n- [ ] A [due:: 2026-12-20]\nstd::vec est un module",
        );
        assert_eq!(note.get("due"), Some("2026-12-16"));
        assert_eq!(note.get("projet"), Some("X"));
    }

    #[test]
    fn links_lose_their_heading_and_alias() {
        assert_eq!(
            links(
                "[[Note#Partie|Alias]] ![[plan.pdf]] [[231\\|x]] [a](b.md) [c](https://d.example/e.pdf)"
            ),
            ["Note", "plan.pdf", "231", "b.md"]
        );
    }

    /// Random text built from the pieces that matter: no panic, whatever the order.
    #[test]
    fn any_text_is_read_without_a_crash() {
        const PIECES: [&str; 32] = [
            "---",
            "\n",
            "- [ ] ",
            "[",
            "]",
            "[[",
            "]]",
            "(",
            ")",
            "::",
            "%%",
            "<!--",
            "-->",
            "```",
            "~~~",
            "📅",
            "⏫",
            "🔁",
            "é",
            "\u{fe0f}",
            "\u{a0}",
            " ",
            "2026-12-16",
            "T14:0é",
            "#",
            "^",
            "@due(",
            "|",
            "\"",
            "'",
            ":",
            ">",
        ];
        let mut seed: u32 = 7;
        for _ in 0..20_000 {
            let mut raw = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                raw.push_str(PIECES[(seed >> 16) as usize % PIECES.len()]);
            }
            let note = Note::parse(&raw);
            for line in note.lines.iter().flatten() {
                fields(line);
                heading(line);
                links(line);
                plain(line);
            }
        }
    }
}
