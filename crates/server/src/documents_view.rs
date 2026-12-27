//! Server-side rendering for the document viewer (issue #25).
//!
//! Every function here takes untrusted bytes (a file synced from a folder or
//! an ICS/Obsidian source) and returns HTML or plain values that the browser
//! can show safely: Markdown and Word output go through an allow-list
//! sanitizer (ammonia), spreadsheets and text are returned as plain values
//! that the page writes with `textContent`. Nothing here runs scripts or
//! fetches anything.

use helvyx_core::lang::tr;
use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ammonia::UrlRelative;
use calamine::{Data, Reader};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use quick_xml::Reader as XmlReader;
use quick_xml::events::Event as XmlEvent;
use serde::Serialize;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Largest file we will parse for a preview.
pub const MAX_RENDER_BYTES: usize = 15 * 1024 * 1024;
/// Largest text (Markdown, code, CSV) read for a preview.
pub const MAX_TEXT_BYTES: usize = 512 * 1024;
/// Spreadsheet preview limits.
pub const MAX_SHEET_ROWS: usize = 500;
pub const MAX_SHEET_COLS: usize = 40;
pub const MAX_SHEETS: usize = 8;
/// Cells read from a spreadsheet (all sheets together) before we stop.
pub const MAX_SHEET_CELLS: usize = 50_000;
/// Word paragraphs and table rows kept in a preview.
const MAX_DOCX_BLOCKS: usize = 5_000;
/// Uncompressed size a zip-based document (docx, xlsx, ods) may expand to.
/// Checked from the zip directory before any parser inflates an entry.
pub const MAX_ZIP_UNCOMPRESSED: u64 = 50 * 1024 * 1024;
/// Entries a zip-based document may hold.
const MAX_ZIP_ENTRIES: usize = 5_000;
/// Renders running at once. Each may hold tens of MB while parsing.
pub const MAX_CONCURRENT_RENDERS: usize = 2;
/// Shown when a file is too big to preview safely.
pub fn too_large_note() -> &'static str {
    tr(
        "This file is too big for the preview: download it.",
        "Fichier trop gros pour l’aperçu, télécharge-le.",
    )
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct SheetView {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub truncated: bool,
}

/// Escape text for an HTML text node or quoted attribute.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// The allow-list used for every HTML fragment Helvyx shows from a file.
/// No scripts, frames, forms, images from elsewhere, event handlers, or
/// relative/`javascript:` links. Links open in a new tab without a referrer.
pub fn sanitizer() -> ammonia::Builder<'static> {
    let tags: HashSet<&'static str> = [
        "a",
        "p",
        "br",
        "hr",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "ul",
        "ol",
        "li",
        "blockquote",
        "pre",
        "code",
        "em",
        "strong",
        "del",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
        "span",
        "input",
        "div",
        "sup",
        "sub",
        "mark",
        "details",
        "summary",
        "dl",
        "dt",
        "dd",
    ]
    .into_iter()
    .collect();
    let mut builder = ammonia::Builder::default();
    builder
        .tags(tags)
        .clean_content_tags(
            [
                "script", "style", "iframe", "object", "embed", "svg", "math",
            ]
            .into_iter()
            .collect(),
        )
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .url_relative(UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer nofollow"))
        .set_tag_attribute_value("a", "target", "_blank")
        .add_tag_attributes("a", &["href", "title"])
        .add_tag_attributes("td", &["align"])
        .add_tag_attributes("th", &["align"])
        .add_tag_attributes("input", &["type", "checked", "disabled"])
        .add_tag_attributes("span", &["data-wikilink"])
        .add_tag_attributes("pre", &["data-lang"])
        .add_tag_attributes("div", &["data-callout"])
        .add_tag_attributes("details", &["data-callout", "open"])
        .add_allowed_classes("span", &["doc-wikilink", "is-image", "is-missing", "tag"])
        .add_allowed_classes("span", &crate::highlight::TOKEN_CLASSES)
        .add_allowed_classes(
            "div",
            &[
                "callout",
                "callout-title",
                "callout-content",
                "footnote-definition",
                "property",
            ],
        )
        .add_allowed_classes("details", &["callout"])
        .add_allowed_classes("dl", &["properties"])
        .add_allowed_classes("summary", &["callout-title"])
        .add_allowed_classes("sup", &["footnote-reference", "footnote-definition-label"]);
    builder
}

/// Sanitize an HTML fragment produced by a renderer or by a file.
pub fn sanitize_html(html: &str) -> String {
    sanitizer().clean(html).to_string()
}

/// Render Markdown (CommonMark, GFM tables, task lists, strikethrough, footnotes)
/// with Obsidian syntax: `[[wikilinks]]`, `![[embeds]]`, `==highlights==`, `#tags`,
/// `%%comments%%` and `> [!note]` callouts. Code is never touched by the Obsidian
/// rules. The result is sanitized before it is returned.
/// With `known` (see `known_link_names`), a `[[link]]` to a name that is not there
/// gets the `is-missing` class. `None` marks nothing.
pub fn render_markdown(source: &str, known: Option<&HashSet<String>>) -> String {
    let (yaml, source) = split_frontmatter(source);
    let mut html = yaml
        .map(|yaml| properties_html(yaml, known))
        .unwrap_or_default();
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    let parsed: Vec<Event> = Parser::new_ext(source, options).collect();
    let parsed = rewrite_callouts(&parsed);
    let mut in_code = false;
    let mut in_metadata = false;
    // `%%` comments can run over several paragraphs, so the state lives here.
    let mut in_comment = false;
    // Fenced code: collected whole so a known language can be colored.
    let mut fence: Option<(String, String)> = None;
    let mut events: Vec<Event> = Vec::new();
    // Consecutive text runs are joined first: `[[a|b]]` can arrive split over several events.
    let mut pending = String::new();
    // `last` is the character before the next text: a space at a paragraph start, something else after code or a link.
    let mut last = ' ';
    fn flush(
        pending: &mut String,
        events: &mut Vec<Event>,
        in_comment: &mut bool,
        last: &mut char,
        known: Option<&HashSet<String>>,
    ) {
        if pending.is_empty() {
            return;
        }
        let text = std::mem::take(pending);
        events.push(Event::Html(
            obsidian_text(&text, in_comment, *last, known).into(),
        ));
        if let Some(end) = text.chars().last() {
            *last = end;
        }
    }
    for event in parsed {
        match &event {
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::Start(Tag::MetadataBlock(_)) => {
                in_metadata = true;
                continue;
            }
            Event::End(TagEnd::MetadataBlock(_)) => {
                in_metadata = false;
                continue;
            }
            _ => {}
        }
        if in_metadata {
            continue;
        }
        // Inside a fence: gather the text, emit one block at the end.
        if let Some((lang, code)) = fence.as_mut() {
            match &event {
                Event::Text(text) => code.push_str(text),
                Event::End(TagEnd::CodeBlock) => {
                    let body = match crate::highlight::highlight(lang, code) {
                        Some(colored) => colored,
                        None => escape_html(code),
                    };
                    let attr = if lang.is_empty() {
                        String::new()
                    } else {
                        format!(" data-lang=\"{}\"", escape_html(lang))
                    };
                    events.push(Event::Html(
                        format!("<pre{attr}><code>{body}</code></pre>\n").into(),
                    ));
                    fence = None;
                }
                _ => {}
            }
            continue;
        }
        if let Event::Start(Tag::CodeBlock(kind)) = &event {
            flush(&mut pending, &mut events, &mut in_comment, &mut last, known);
            let lang = match kind {
                pulldown_cmark::CodeBlockKind::Fenced(info) => {
                    info.split([' ', ',', '{']).next().unwrap_or("").to_string()
                }
                pulldown_cmark::CodeBlockKind::Indented => String::new(),
            };
            fence = Some((lang, String::new()));
            continue;
        }
        match event {
            Event::Text(text) if !in_code => pending.push_str(&text),
            // Images would fetch from elsewhere; keep the alt text only.
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => {
                flush(&mut pending, &mut events, &mut in_comment, &mut last, known);
                last = '\0';
            }
            other => {
                flush(&mut pending, &mut events, &mut in_comment, &mut last, known);
                last = boundary_char(&other);
                events.push(other);
            }
        }
    }
    flush(&mut pending, &mut events, &mut in_comment, &mut last, known);
    pulldown_cmark::html::push_html(&mut html, events.into_iter());
    sanitize_html(&html)
}

/// Obsidian callouts: a blockquote whose first line is `[!type]`, `[!type]-`
/// (folded) or `[!type]+` (open), with an optional title. Rewritten into
/// `div.callout` (or `details.callout`) events; other blockquotes stay as they are.
fn rewrite_callouts<'a>(events: &[Event<'a>]) -> Vec<Event<'a>> {
    let mut out = Vec::with_capacity(events.len());
    let mut index = 0;
    while index < events.len() {
        match callout_at(events, index) {
            Some((next, rewritten)) => {
                out.extend(rewritten);
                index = next;
            }
            None => {
                out.push(events[index].clone());
                index += 1;
            }
        }
    }
    out
}

/// The callout starting at `start`, if any: the index after its blockquote and the replacement events.
fn callout_at<'a>(events: &[Event<'a>], start: usize) -> Option<(usize, Vec<Event<'a>>)> {
    if !matches!(events.get(start)?, Event::Start(Tag::BlockQuote(None)))
        || !matches!(events.get(start + 1)?, Event::Start(Tag::Paragraph))
    {
        return None;
    }
    let mut depth = 0usize;
    let quote_end = start
        + events[start..].iter().position(|event| {
            match event {
                Event::Start(Tag::BlockQuote(_)) => depth += 1,
                Event::End(TagEnd::BlockQuote(_)) => depth -= 1,
                _ => {}
            }
            depth == 0
        })?;
    let para_end = start
        + 1
        + events[start + 1..]
            .iter()
            .position(|event| matches!(event, Event::End(TagEnd::Paragraph)))?;
    // The marker is the text at the start of the first paragraph (it may arrive in pieces).
    let head = start + 2;
    let text_count = events[head..para_end]
        .iter()
        .take_while(|event| matches!(event, Event::Text(_)))
        .count();
    let marker_text: String = events[head..head + text_count]
        .iter()
        .filter_map(|event| match event {
            Event::Text(text) => Some(text.as_ref()),
            _ => None,
        })
        .collect();
    let after_open = marker_text.strip_prefix("[!")?;
    let close = after_open.find(']')?;
    let kind = &after_open[..close];
    if kind.is_empty()
        || !kind
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let kind = kind.to_lowercase();
    let (fold, rest) = match after_open[close + 1..].chars().next() {
        Some(sign @ ('+' | '-')) => (Some(sign == '+'), &after_open[close + 2..]),
        _ => (None, &after_open[close + 1..]),
    };
    let title_at = head + text_count;
    let break_at = (title_at..para_end)
        .find(|&i| matches!(events[i], Event::SoftBreak | Event::HardBreak))
        .unwrap_or(para_end);

    let mut title: Vec<Event<'a>> = Vec::new();
    if !rest.trim().is_empty() {
        title.push(Event::Text(rest.trim().to_string().into()));
    }
    title.extend(events[title_at..break_at].iter().cloned());
    let (family, default_title) = callout_style(&kind);
    if title.is_empty() {
        title.push(Event::Text(default_title.into()));
    }

    // Lines after the title line stay in the callout body, then the rest of the quote.
    let mut body: Vec<Event<'a>> = Vec::new();
    if break_at + 1 < para_end {
        body.push(Event::Start(Tag::Paragraph));
        body.extend(events[break_at + 1..para_end].iter().cloned());
        body.push(Event::End(TagEnd::Paragraph));
    }
    body.extend(rewrite_callouts(&events[para_end + 1..quote_end]));

    let mut out: Vec<Event<'a>> = Vec::new();
    let html = |text: String| Event::Html(text.into());
    match fold {
        Some(open) => {
            let open = if open { " open" } else { "" };
            out.push(html(format!(
                "<details class=\"callout\" data-callout=\"{family}\"{open}><summary class=\"callout-title\">"
            )));
            out.extend(title);
            out.push(html("</summary><div class=\"callout-content\">".into()));
            out.extend(body);
            out.push(html("</div></details>".into()));
        }
        None => {
            out.push(html(format!(
                "<div class=\"callout\" data-callout=\"{family}\"><div class=\"callout-title\">"
            )));
            out.extend(title);
            out.push(html("</div><div class=\"callout-content\">".into()));
            out.extend(body);
            out.push(html("</div></div>".into()));
        }
    }
    Some((quote_end + 1, out))
}

/// Callout family (CSS key in `data-callout`) and default title for an Obsidian type.
/// Unknown types keep their own name as the title and use the note style.
fn callout_style(kind: &str) -> (&'static str, String) {
    let (family, title) = match kind {
        "note" => ("note", "Note"),
        "info" => ("info", "Info"),
        "tip" | "hint" => ("tip", tr("Tip", "Astuce")),
        "success" | "check" | "done" => ("success", tr("Success", "Succès")),
        "question" | "help" | "faq" => ("question", "Question"),
        "warning" | "caution" | "attention" => ("warning", tr("Warning", "Attention")),
        "failure" | "fail" | "missing" => ("failure", tr("Failure", "Échec")),
        "danger" | "error" => ("danger", "Danger"),
        "bug" => ("bug", "Bug"),
        "example" => ("example", tr("Example", "Exemple")),
        "quote" | "cite" => ("quote", tr("Quote", "Citation")),
        "abstract" | "summary" | "tldr" => ("abstract", tr("Summary", "Résumé")),
        "todo" => ("todo", tr("To do", "À faire")),
        _ => {
            let mut chars = kind.chars();
            let title = chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
            return ("note", title);
        }
    };
    (family, title.to_string())
}

/// Splits a leading `---` YAML frontmatter block (Obsidian properties) from the body.
fn split_frontmatter(source: &str) -> (Option<&str>, &str) {
    let trimmed = source.trim_start_matches('\u{feff}');
    let rest = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"));
    match rest.and_then(|rest| {
        rest.find("\n---")
            .map(|end| (&rest[..end], &rest[end + 4..]))
    }) {
        Some((yaml, after)) => (Some(yaml), after.trim_start_matches(['\r', '\n'])),
        None => (None, trimmed),
    }
}

/// Properties block from frontmatter: `key: value`, `key: [a, b]`, or `key:` followed by `- item` lines.
/// Tags (and any list) show as chips. Nested mappings are skipped. Empty when there is nothing to show.
fn properties_html(yaml: &str, known: Option<&HashSet<String>>) -> String {
    let mut rows: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in yaml.lines() {
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some((_, items)) = rows.last_mut() {
                items.push(unquote(item));
            }
            continue;
        }
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() {
            continue;
        }
        let items = match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            Some(inner) => inner
                .split(',')
                .map(unquote)
                .filter(|v| !v.is_empty())
                .collect(),
            None if value.is_empty() => Vec::new(),
            None => vec![unquote(value)],
        };
        rows.push((key, items));
    }
    if rows.is_empty() {
        return String::new();
    }
    let value_html = |value: &str| match value.starts_with("[[") {
        true => inline_html(value, ' ', known),
        false => escape_html(value),
    };
    let mut html = String::from("<dl class=\"properties\">");
    for (key, items) in rows {
        html.push_str(&format!(
            "<div class=\"property\"><dt>{}</dt><dd>",
            escape_html(key)
        ));
        if key == "tags" || items.len() > 1 {
            for item in items.iter().filter(|v| !v.is_empty()) {
                html.push_str(&format!("<span class=\"tag\">{}</span> ", value_html(item)));
            }
        } else {
            html.push_str(&value_html(items.first().copied().unwrap_or("")));
        }
        html.push_str("</dd></div>");
    }
    html.push_str("</dl>\n");
    html
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
        .trim()
}

/// File extensions that Obsidian drops when it matches a link to a file name.
const LINK_EXTENSIONS: [&str; 15] = [
    "md", "markdown", "txt", "pdf", "docx", "xlsx", "csv", "odt", "ods", "png", "jpg", "jpeg",
    "gif", "webp", "svg",
];

/// Match key of a link target or a file name: the part after the last `/`, trimmed, lowercase.
pub fn link_key(name: &str) -> String {
    name.rsplit('/').next().unwrap_or("").trim().to_lowercase()
}

/// `cours.md` → `cours`; names without a known extension are returned as they are.
fn link_stem(key: &str) -> &str {
    match key.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && LINK_EXTENSIONS.contains(&ext) => stem,
        _ => key,
    }
}

/// Every name a `[[link]]` may resolve to: each title, and its file name without extension.
pub fn known_link_names<'a>(titles: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    let mut known = HashSet::new();
    for title in titles {
        let key = link_key(title);
        known.insert(link_stem(&key).to_string());
        known.insert(key);
    }
    known
}

/// The part of a name every link to it contains: the lowercase key without its extension.
/// SQL pre-filters on this (see `notes::backlinks` and `notes::resolve`).
pub fn link_search_stem(name: &str) -> String {
    link_stem(&link_key(name)).to_string()
}

/// Whether a link key points at a title (full name, or file name without extension).
pub fn link_matches(key: &str, title: &str) -> bool {
    let name = link_key(title);
    key == name || key == link_stem(&name)
}

/// Keys of every `[[link]]` in a Markdown source (embeds included), for backlinks.
pub fn link_target_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = source;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let key = link_key(link_target(&after[..end]).as_str());
        if !key.is_empty() {
            keys.push(key);
        }
        rest = &after[end + 2..];
    }
    keys
}

/// The character that counts as "before" the next text: a space after a
/// paragraph, line break or raw HTML, anything else after code, emphasis or a link.
fn boundary_char(event: &Event) -> char {
    match event {
        Event::SoftBreak
        | Event::HardBreak
        | Event::Html(_)
        | Event::Rule
        | Event::Start(
            Tag::Paragraph | Tag::Heading { .. } | Tag::Item | Tag::TableCell | Tag::BlockQuote(_),
        ) => ' ',
        _ => '\0',
    }
}

/// Escaped text with Obsidian rules. `%%comments%%` are dropped; the state carries
/// over, so a comment can span paragraphs. `before` is the character before `text`.
fn obsidian_text(
    text: &str,
    in_comment: &mut bool,
    before: char,
    known: Option<&HashSet<String>>,
) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, part) in text.split("%%").enumerate() {
        if index > 0 {
            *in_comment = !*in_comment;
        }
        if !*in_comment {
            // Text after a `%%` delimiter follows a `%`.
            let part_before = if index == 0 { before } else { '%' };
            out.push_str(&inline_html(part, part_before, known));
        }
    }
    out
}

/// Escaped text where `[[link]]`, `![[embed]]`, `==mark==` and `#tag` become HTML.
fn inline_html(text: &str, before: char, known: Option<&HashSet<String>>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(ch) = text[index..].chars().next() {
        let prev = text[..index].chars().next_back().unwrap_or(before);
        match inline_token(&text[index..], prev, known) {
            Some((html, used)) => {
                out.push_str(&html);
                index += used;
            }
            None => {
                push_escaped(&mut out, ch);
                index += ch.len_utf8();
            }
        }
    }
    out
}

/// The Obsidian token at the start of `at`: its HTML and its length in bytes.
/// `before` is the character before it (a tag needs a space or punctuation there).
fn inline_token(
    at: &str,
    before: char,
    known: Option<&HashSet<String>>,
) -> Option<(String, usize)> {
    if let Some(inner) = at.strip_prefix("![[") {
        let end = close_within(inner, "]]")?;
        let target = link_target(&inner[..end]);
        let mut class = String::from("doc-wikilink");
        if is_image_name(&target) {
            class.push_str(" is-image");
        }
        if known.is_some_and(|names| !names.contains(&link_key(&target))) {
            class.push_str(" is-missing");
        }
        return Some((wikilink_span(&inner[..end], &class), 3 + end + 2));
    }
    if let Some(inner) = at.strip_prefix("[[") {
        let end = close_within(inner, "]]")?;
        let target = link_target(&inner[..end]);
        let class = if known.is_some_and(|names| !names.contains(&link_key(&target))) {
            "doc-wikilink is-missing"
        } else {
            "doc-wikilink"
        };
        return Some((wikilink_span(&inner[..end], class), 2 + end + 2));
    }
    if let Some(inner) = at.strip_prefix("==") {
        let end = close_within(inner, "==")?;
        let mark = &inner[..end];
        if mark.is_empty() || mark.starts_with(' ') || mark.ends_with(' ') {
            return None;
        }
        return Some((format!("<mark>{}</mark>", escape_html(mark)), 2 + end + 2));
    }
    if let Some(name) = at.strip_prefix('#') {
        let valid_before = before.is_whitespace() || "([{\"'.,;:!?".contains(before);
        let body: String = name
            .chars()
            .take_while(|c| c.is_alphanumeric() || "/-_".contains(*c))
            .collect();
        // `#fff`, `#ffe5e8`, `#ff000080` are colours, not tags.
        let colour = matches!(body.len(), 3 | 6 | 8) && body.chars().all(|c| c.is_ascii_hexdigit());
        if valid_before && !colour && body.starts_with(char::is_alphabetic) {
            let html = format!("<span class=\"tag\">#{}</span>", escape_html(&body));
            return Some((html, 1 + body.len()));
        }
    }
    None
}

/// Offset of `pattern` in `text`, looking at most 300 characters ahead (a stray `[[` must not scan the whole note).
fn close_within(text: &str, pattern: &str) -> Option<usize> {
    let window = text
        .char_indices()
        .nth(300)
        .map_or(text, |(i, _)| &text[..i]);
    window.find(pattern).filter(|&end| end > 0)
}

/// The note name of a `[[Note#Section|alias]]` inner text.
fn link_target(inner: &str) -> String {
    let target = inner.split('|').next().unwrap_or("");
    target.split('#').next().unwrap_or("").trim().to_string()
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// `Note|alias` becomes a link-looking span. An image shows its file name, never the alias.
fn wikilink_span(inner: &str, class: &str) -> String {
    let (target, label) = match inner.split_once('|') {
        Some((target, label)) => (target, label),
        None => (inner, inner),
    };
    let target = link_target(target);
    let label = if class.contains("is-image") {
        target.as_str()
    } else {
        label.trim()
    };
    format!(
        "<span class=\"{class}\" data-wikilink=\"{}\">{}</span>",
        escape_html(&target),
        escape_html(label)
    )
}

fn push_escaped(out: &mut String, ch: char) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(ch),
    }
}

/// Plain text preview: lossy UTF-8, cut at `MAX_TEXT_BYTES` on a char boundary.
pub fn text_preview(bytes: &[u8]) -> (String, bool) {
    let truncated = bytes.len() > MAX_TEXT_BYTES;
    let slice = &bytes[..bytes.len().min(MAX_TEXT_BYTES)];
    (String::from_utf8_lossy(slice).into_owned(), truncated)
}

/// Separator of the first record. Excel writes `;` where the comma is the decimal sign, and .tsv
/// files use tabs. Quoted text does not count; on a tie the comma wins.
fn csv_delimiter(bytes: &[u8]) -> u8 {
    const SEPARATORS: [u8; 3] = *b"\t;,";
    let mut counts = [0usize; 3];
    let mut quoted = false;
    let mut previous = b'\n'; // start of a field
    for &byte in bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes) {
        match byte {
            // An escaped quote closes, then opens again.
            b'"' if quoted => quoted = false,
            // Elsewhere in a bare field a quote is an ordinary character.
            b'"' if previous == b'\n' || previous == b'"' || SEPARATORS.contains(&previous) => {
                quoted = true
            }
            b'\n' if !quoted => break,
            _ if !quoted => {
                if let Some(index) = SEPARATORS.iter().position(|sep| *sep == byte) {
                    counts[index] += 1;
                }
            }
            _ => {}
        }
        previous = byte;
    }
    let best = (0..3).max_by_key(|index| counts[*index]).unwrap_or(2);
    SEPARATORS[best]
}

/// Read a CSV file as rows of strings (first sheet only).
pub fn csv_table(bytes: &[u8]) -> Result<SheetView, String> {
    let delimiter = csv_delimiter(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(Cursor::new(bytes));
    let mut rows = Vec::new();
    let mut truncated = false;
    let mut cells_left = MAX_SHEET_CELLS;
    for record in reader.records() {
        let record = record.map_err(|e| tr!("Unreadable CSV: {e}", "CSV illisible : {e}"))?;
        if rows.len() >= MAX_SHEET_ROWS || cells_left == 0 {
            truncated = true;
            break;
        }
        let row: Vec<String> = record
            .iter()
            .take(MAX_SHEET_COLS.min(cells_left))
            .map(str::to_string)
            .collect();
        cells_left -= row.len();
        rows.push(row);
    }
    Ok(SheetView {
        name: "Feuille 1".into(),
        rows,
        truncated,
    })
}

/// Read a spreadsheet (xlsx, xlsm, xlsb, xls, ods): first `MAX_SHEETS` sheets,
/// capped rows, columns and total cells. Stops reading once the cell budget is spent.
pub fn xlsx_tables(bytes: &[u8]) -> Result<Vec<SheetView>, String> {
    check_zip_budget(bytes)?;
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| tr!("Unreadable workbook: {e}", "Classeur illisible : {e}"))?;
    let names: Vec<String> = workbook.sheet_names().to_vec();
    let mut sheets = Vec::new();
    let mut cells_left = MAX_SHEET_CELLS;
    for name in names.into_iter().take(MAX_SHEETS) {
        if cells_left == 0 {
            sheets.push(SheetView {
                name,
                rows: Vec::new(),
                truncated: true,
            });
            continue;
        }
        let range = workbook
            .worksheet_range(&name)
            .map_err(|e| tr!("Unreadable sheet: {e}", "Feuille illisible : {e}"))?;
        let mut rows = Vec::new();
        let mut truncated = false;
        for row in range.rows() {
            if rows.len() >= MAX_SHEET_ROWS || cells_left == 0 {
                truncated = true;
                break;
            }
            let cells: Vec<String> = row
                .iter()
                .take(MAX_SHEET_COLS.min(cells_left))
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    other => other.to_string(),
                })
                .collect();
            cells_left -= cells.len();
            rows.push(cells);
        }
        sheets.push(SheetView {
            name,
            rows,
            truncated,
        });
    }
    Ok(sheets)
}

/// Refuse a zip-based document whose entries would expand past `MAX_ZIP_UNCOMPRESSED`.
/// Reads only the zip directory (sizes are declared there), so no entry is inflated.
/// Files that are not zips pass through; their own parser reports the error.
pub fn check_zip_budget(bytes: &[u8]) -> Result<(), String> {
    // No magic-number shortcut: a zip with prepended bytes still opens, and must still be budgeted.
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Ok(());
    };
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(too_large_note().into());
    }
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| tr!("Unreadable document: {e}", "Document illisible : {e}"))?;
        total = total.saturating_add(entry.size());
        if total > MAX_ZIP_UNCOMPRESSED {
            return Err(too_large_note().into());
        }
    }
    Ok(())
}

/// Turn a .docx into sanitized HTML: headings, paragraphs, lists and tables.
pub fn docx_html(bytes: &[u8]) -> Result<String, String> {
    check_zip_budget(bytes)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| {
        tr!(
            "Unreadable Word document: {e}",
            "Document Word illisible : {e}"
        )
    })?;
    let mut xml = String::new();
    {
        let mut entry = archive.by_name("word/document.xml").map_err(|_| {
            tr(
                "This Word document has no text.",
                "Document Word sans contenu texte.",
            )
            .to_string()
        })?;
        entry
            .by_ref()
            .take(MAX_RENDER_BYTES as u64)
            .read_to_string(&mut xml)
            .map_err(|e| {
                tr!(
                    "Unreadable Word document: {e}",
                    "Document Word illisible : {e}"
                )
            })?;
    }
    let html = docx_xml_to_html(&xml)?;
    Ok(sanitize_html(&html))
}

/// Rows and the cell being filled, for one `w:tbl`. Tables nest, so each has its own buffer.
#[derive(Default)]
struct TableBuf {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    cell: Option<String>,
}

/// Convert the body of `word/document.xml` to HTML (not sanitized: the caller does it).
fn docx_xml_to_html(xml: &str) -> Result<String, String> {
    let mut reader = XmlReader::from_str(xml);
    let mut out = String::new();
    let mut blocks = 0usize;
    // Paragraph state.
    let mut para_text = String::new();
    let mut para_style = String::new();
    let mut para_list = false;
    // Open tables, innermost last.
    let mut tables: Vec<TableBuf> = Vec::new();
    let mut in_text = false;

    loop {
        match reader.read_event() {
            Err(e) => {
                return Err(tr!(
                    "Unreadable Word document: {e}",
                    "Document Word illisible : {e}"
                ));
            }
            Ok(XmlEvent::Eof) => break,
            Ok(XmlEvent::Start(e)) | Ok(XmlEvent::Empty(e)) => match e.local_name().as_ref() {
                "p" => {
                    para_text.clear();
                    para_style.clear();
                    para_list = false;
                }
                "pStyle" => {
                    if let Some(val) = attr(&e, "val") {
                        para_style = val;
                    }
                }
                "numPr" => para_list = true,
                "tbl" => tables.push(TableBuf::default()),
                "tr" => {
                    if let Some(table) = tables.last_mut() {
                        table.row.clear();
                    }
                }
                "tc" => {
                    if let Some(table) = tables.last_mut() {
                        table.cell = Some(String::new());
                    }
                }
                "t" => in_text = true,
                "tab" => para_text.push('\t'),
                "br" | "cr" => para_text.push('\n'),
                _ => {}
            },
            Ok(XmlEvent::Text(t)) => {
                if in_text {
                    let raw = t.into_inner();
                    let text = quick_xml::escape::unescape(&raw).map_err(|e| {
                        tr!(
                            "Unreadable Word document: {e}",
                            "Document Word illisible : {e}"
                        )
                    })?;
                    para_text.push_str(&text);
                }
            }
            Ok(XmlEvent::GeneralRef(r)) => {
                if in_text {
                    if let Ok(Some(ch)) = r.resolve_char_ref() {
                        para_text.push(ch);
                    } else {
                        para_text.push_str(match r.xml10_content().as_ref() {
                            "amp" => "&",
                            "lt" => "<",
                            "gt" => ">",
                            "quot" => "\"",
                            "apos" => "'",
                            _ => "",
                        });
                    }
                }
            }
            Ok(XmlEvent::End(e)) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => match tables.last_mut() {
                    Some(table) => {
                        if let Some(buf) = table.cell.as_mut() {
                            if !buf.is_empty() {
                                buf.push('\n');
                            }
                            buf.push_str(&para_text);
                        }
                    }
                    None => {
                        blocks += 1;
                        if blocks > MAX_DOCX_BLOCKS {
                            break;
                        }
                        out.push_str(&paragraph_html(&para_style, para_list, &para_text));
                    }
                },
                "tc" => {
                    if let Some(table) = tables.last_mut() {
                        let cell = table.cell.take().unwrap_or_default();
                        table.row.push(cell);
                    }
                }
                "tr" => {
                    if let Some(table) = tables.last_mut() {
                        let row = std::mem::take(&mut table.row);
                        if table.rows.len() < MAX_DOCX_BLOCKS {
                            table.rows.push(row);
                        }
                    }
                }
                "tbl" => {
                    let Some(done) = tables.pop() else { continue };
                    match tables.last_mut() {
                        // Nested table: flatten it into the enclosing cell as text lines.
                        Some(parent) => {
                            if let Some(buf) = parent.cell.as_mut() {
                                if !buf.is_empty() {
                                    buf.push('\n');
                                }
                                let flat: Vec<String> =
                                    done.rows.iter().map(|row| row.join(" | ")).collect();
                                buf.push_str(&flat.join("\n"));
                            }
                        }
                        None => {
                            blocks += 1;
                            out.push_str(&table_html(&done.rows));
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(out)
}

fn attr(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .and_then(|a| {
            quick_xml::escape::unescape(&a.value)
                .ok()
                .map(|v| v.into_owned())
        })
}

fn paragraph_html(style: &str, list: bool, text: &str) -> String {
    let body = escape_html(text.trim_end()).replace('\n', "<br>");
    if body.trim().is_empty() {
        return String::new();
    }
    let level = style
        .strip_prefix("Heading")
        .or_else(|| style.strip_prefix("Titre"))
        .and_then(|n| n.trim().parse::<u8>().ok())
        .filter(|n| (1..=6).contains(n));
    match (level, list) {
        (Some(level), _) => format!("<h{level}>{body}</h{level}>"),
        (None, true) => format!("<ul><li>{body}</li></ul>"),
        (None, false) => format!("<p>{body}</p>"),
    }
}

fn table_html(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let mut out = String::from("<table>");
    for (index, row) in rows.iter().enumerate() {
        out.push_str("<tr>");
        for cell in row {
            let tag = if index == 0 { "th" } else { "td" };
            out.push_str(&format!(
                "<{tag}>{}</{tag}>",
                escape_html(cell).replace('\n', "<br>")
            ));
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out
}

/// Which preview a document gets, from its name first, then its MIME type.
pub fn view_kind(title: &str, mime: &str) -> &'static str {
    let ext = title
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" => "markdown",
        "docx" => "docx",
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => "xlsx",
        "csv" | "tsv" => "csv",
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "bmp" => "image",
        "txt" | "log" | "json" | "yaml" | "yml" | "toml" | "ini" | "rs" | "py" | "js" | "ts"
        | "tsx" | "jsx" | "css" | "html" | "htm" | "xml" | "sh" | "sql" | "java" | "c" | "h"
        | "cpp" | "go" | "rb" | "php" => "text",
        _ => match mime {
            "application/pdf" => "pdf",
            m if m.starts_with("image/") => "image",
            "text/markdown" => "markdown",
            m if m.starts_with("text/") => "text",
            _ => "other",
        },
    }
}

/// Files a browser could run if opened directly from this origin.
pub fn is_active_content(title: &str, mime: &str) -> bool {
    let ext = title
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "html" | "htm" | "xhtml" | "xml" | "svg" | "svgz"
    ) || matches!(
        mime,
        "text/html" | "application/xhtml+xml" | "image/svg+xml" | "text/xml" | "application/xml"
    )
}

/// Render one document for the viewer. Runs on a blocking thread; the caller sets the timeout.
/// Preview of a file. `known` is the name set for `[[links]]` (Markdown only).
pub fn render(
    kind: &str,
    title: &str,
    bytes: &[u8],
    known: Option<&HashSet<String>>,
) -> Result<serde_json::Value, String> {
    use serde_json::json;
    match kind {
        "markdown" => {
            let (text, truncated) = text_preview(bytes);
            let html = render_markdown(&text, known);
            Ok(json!({ "kind": kind, "html": html, "truncated": truncated }))
        }
        "text" => {
            let (text, truncated) = text_preview(bytes);
            // Colored copy for the languages we know; `text` stays for the plain fallback.
            let ext = title.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            let html = crate::highlight::highlight(ext, &text)
                .map(|h| sanitize_html(&format!("<pre><code>{h}</code></pre>")));
            Ok(json!({ "kind": kind, "text": text, "html": html, "truncated": truncated }))
        }
        "csv" => {
            let table = csv_table(bytes)?;
            Ok(json!({ "kind": kind, "sheets": [table] }))
        }
        "xlsx" => {
            let sheets = xlsx_tables(bytes)?;
            Ok(json!({ "kind": kind, "sheets": sheets }))
        }
        "docx" => {
            let html = docx_html(bytes)?;
            Ok(json!({ "kind": kind, "html": html }))
        }
        other => Ok(json!({ "kind": other })),
    }
}

/// Shared render slots: parsing is CPU-heavy, so only `MAX_CONCURRENT_RENDERS` run at once.
static RENDER_SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();

/// Wait up to `wait` for a render slot. `None` means the server is busy.
pub async fn render_slot(wait: Duration) -> Option<OwnedSemaphorePermit> {
    let slots = RENDER_SLOTS
        .get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_RENDERS)))
        .clone();
    acquire_within(slots, wait).await
}

async fn acquire_within(slots: Arc<Semaphore>, wait: Duration) -> Option<OwnedSemaphorePermit> {
    tokio::time::timeout(wait, slots.acquire_owned())
        .await
        .ok()?
        .ok()
}

/// `Content-Disposition` value: an ASCII `filename=` fallback (no CR, LF, quotes or
/// backslashes; other non-ASCII becomes `_`) and an RFC 5987 `filename*=UTF-8''…`.
pub fn content_disposition(disposition: &str, title: &str) -> String {
    let mut fallback: String = title
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '"' | '\\'))
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() {
                c
            } else {
                '_'
            }
        })
        .collect();
    if fallback.trim().is_empty() {
        fallback = "document".into();
    }
    let encoded: String = title
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{disposition}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MALICIOUS_MD: &str = "# Titre\n\n<script>alert(1)</script>\n\n\
        <img src=x onerror=alert(2)>\n\n\
        [clic](javascript:alert(3)) [ok](https://example.org) [rel](../secret.md)\n\n\
        <a href=\"javascript:alert(4)\" onclick=\"alert(5)\">x</a>\n\n\
        <iframe src=\"https://evil.example\"></iframe>\n\n\
        Lien [[Cours Physique|physique]] et [[Note]].\n\n\
        ```\n[[dans le code]]\n```\n";

    #[test]
    fn markdown_strips_scripts_handlers_and_unsafe_urls() {
        let html = render_markdown(MALICIOUS_MD, None);
        let lower = html.to_lowercase();
        assert!(!lower.contains("<script"), "{html}");
        assert!(!lower.contains("<iframe"), "{html}");
        assert!(!lower.contains("<img"), "{html}");
        assert!(!lower.contains("onerror"), "{html}");
        assert!(!lower.contains("onclick"), "{html}");
        assert!(!lower.contains("javascript:"), "{html}");
        assert!(
            !lower.contains("../secret.md"),
            "relative link kept: {html}"
        );
        assert!(lower.contains("https://example.org"), "{html}");
        assert!(html.contains("<h1>Titre</h1>"), "{html}");
    }

    #[test]
    fn markdown_keeps_wikilinks_but_not_inside_code() {
        let html = render_markdown(MALICIOUS_MD, None);
        assert!(html.contains("data-wikilink=\"Cours Physique\""), "{html}");
        assert!(html.contains(">physique</span>"), "{html}");
        assert!(html.contains("data-wikilink=\"Note\""), "{html}");
        assert!(html.contains("[[dans le code]]"), "{html}");
    }

    #[test]
    fn markdown_tables_tasks_and_frontmatter() {
        let src = "---\ntags: [cours]\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] fait\n- [ ] reste\n";
        let html = render_markdown(src, None);
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<td>1</td>"), "{html}");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(!html.contains("tags: ["), "frontmatter leaked: {html}");
    }

    #[test]
    fn checkbox_items_render_checked_or_not_and_stay_disabled() {
        let html = render_markdown("- [x] fait\n- [ ] reste\n", None);
        assert_eq!(html.matches("type=\"checkbox\"").count(), 2, "{html}");
        assert_eq!(html.matches("disabled=\"\"").count(), 2, "{html}");
        assert_eq!(html.matches("checked=\"\"").count(), 1, "{html}");
    }

    #[test]
    fn frontmatter_becomes_a_properties_block_with_tag_chips() {
        let src = "---\ntitle: \"Cours 3\"\ntags: [physique, \"ondes\"]\naliases:\n  - ph3\n  - waves\nstatus: brouillon\n---\n\nCorps\n";
        let html = render_markdown(src, None);
        assert!(html.starts_with("<dl class=\"properties\">"), "{html}");
        assert!(html.contains("<dt>title</dt><dd>Cours 3</dd>"), "{html}");
        assert!(
            html.contains("<span class=\"tag\">physique</span>"),
            "{html}"
        );
        assert!(html.contains("<span class=\"tag\">ondes</span>"), "{html}");
        assert!(html.contains("<span class=\"tag\">ph3</span>"), "{html}");
        assert!(html.contains("<dd>brouillon</dd>"), "{html}");
        assert!(html.contains("<p>Corps</p>"), "{html}");
        // Values are escaped, and a script in a property is not kept.
        let evil = render_markdown("---\nx: \"<script>alert(1)</script>\"\n---\nok", None);
        assert!(!evil.contains("<script"), "{evil}");
    }

    #[test]
    fn wikilinks_resolve_case_insensitively_and_missing_ones_are_marked() {
        let known = known_link_names(["Cours Physique.md", "Note"]);
        let html = render_markdown(
            "[[cours physique]] [[NOTE#x|alias]] [[Absent]] [[cours physique.md]] [[dossier/Note]]",
            Some(&known),
        );
        assert!(
            html.contains("<span class=\"doc-wikilink\" data-wikilink=\"cours physique\">"),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"doc-wikilink\" data-wikilink=\"NOTE\">alias</span>"),
            "{html}"
        );
        assert!(
            html.contains(
                "<span class=\"doc-wikilink is-missing\" data-wikilink=\"Absent\">Absent</span>"
            ),
            "{html}"
        );
        assert!(
            html.contains("data-wikilink=\"cours physique.md\""),
            "{html}"
        );
        assert!(
            !html.contains("is-missing\" data-wikilink=\"Note"),
            "{html}"
        );
        // Without names (no resolver) nothing is marked missing.
        assert!(!render_markdown("[[Absent]]", None).contains("is-missing"));
    }

    #[test]
    fn link_targets_and_names_follow_obsidian_matching() {
        assert_eq!(
            link_target_keys("a [[Note#h|x]] b [[dossier/Cours.md]] ![[photo.png]]"),
            vec!["note", "cours.md", "photo.png"]
        );
        assert!(link_matches("cours", "Cours.md"));
        assert!(link_matches("cours.md", "Cours.md"));
        assert!(!link_matches("cours", "Cours 2.1"));
        assert!(link_matches("cours 2.1", "Cours 2.1"));
    }

    #[test]
    fn sanitizer_blocks_script_and_handlers_directly() {
        let html =
            sanitize_html("<p onclick=x>ok</p><script>bad()</script><a href='javascript:1'>l</a>");
        assert!(html.contains("<p>ok</p>"), "{html}");
        assert!(!html.contains("script"), "{html}");
        assert!(!html.contains("javascript"), "{html}");
    }

    fn docx_bytes(document_xml: &str) -> Vec<u8> {
        use std::io::Write;
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("word/document.xml", options).unwrap();
            zip.write_all(document_xml.as_bytes()).unwrap();
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn docx_renders_headings_lists_tables_and_neutralises_script() {
        let xml = r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapitre &amp; co</w:t></w:r></w:p>
          <w:p><w:r><w:t>Texte</w:t></w:r><w:r><w:t xml:space="preserve"> normal</w:t></w:r></w:p>
          <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t>Point</w:t></w:r></w:p>
          <w:p><w:r><w:t>&lt;script&gt;alert(1)&lt;/script&gt;</w:t></w:r></w:p>
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr>
          <w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        </w:body></w:document>"#;
        let html = sanitize_html(&docx_xml_to_html(xml).unwrap());
        assert!(html.contains("<h1>Chapitre &amp; co</h1>"), "{html}");
        assert!(html.contains("<p>Texte normal</p>"), "{html}");
        assert!(html.contains("<li>Point</li>"), "{html}");
        assert!(html.contains("<th>A</th>"), "{html}");
        assert!(html.contains("<td>2</td>"), "{html}");
        assert!(!html.to_lowercase().contains("<script"), "{html}");
        let full = docx_html(&docx_bytes(xml)).unwrap();
        assert!(full.contains("<h1>Chapitre"), "{full}");
    }

    #[test]
    fn docx_with_malicious_link_and_handler_is_clean() {
        let xml = r#"<w:document xmlns:w="x"><w:body>
          <w:p><w:r><w:t>Clique</w:t></w:r></w:p>
          <w:p><w:r><w:t>&lt;a href="javascript:alert(1)" onmouseover="alert(2)"&gt;x&lt;/a&gt;&lt;img src=x onerror=alert(3)&gt;</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let html = docx_html(&docx_bytes(xml)).unwrap();
        let lower = html.to_lowercase();
        // The markup is text here (escaped), so no live tag or attribute may exist.
        assert!(!lower.contains("<a "), "{html}");
        assert!(!lower.contains("<img"), "{html}");
        assert!(!lower.contains("<a"), "{html}");
        assert!(!lower.contains("<p onmouseover"), "{html}");
    }

    #[test]
    fn docx_rejects_garbage_and_missing_body() {
        assert!(docx_html(b"not a zip").is_err());
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            zip.start_file("other.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.finish().unwrap();
        }
        assert!(docx_html(&buffer.into_inner()).is_err());
    }

    fn xlsx_bytes(sheet_xml: &str) -> Vec<u8> {
        use std::io::Write;
        let parts = [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Notes" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            ("xl/worksheets/sheet1.xml", sheet_xml),
        ];
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            for (name, body) in parts {
                zip.start_file(name, options).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn xlsx_first_sheet_reads_as_plain_table() {
        let sheet = r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
          <row r="1"><c r="A1" t="inlineStr"><is><t>Nom</t></is></c><c r="B1"><v>12.5</v></c></row>
          <row r="2"><c r="A2" t="inlineStr"><is><t>&lt;script&gt;x&lt;/script&gt;</t></is></c><c r="B2"><v>3</v></c></row>
        </sheetData></worksheet>"#;
        let sheets = xlsx_tables(&xlsx_bytes(sheet)).unwrap();
        assert_eq!(sheets.len(), 1);
        assert_eq!(sheets[0].name, "Notes");
        assert_eq!(
            sheets[0].rows[0],
            vec!["Nom".to_string(), "12.5".to_string()]
        );
        assert_eq!(
            sheets[0].rows[1][0], "<script>x</script>",
            "cell text stays plain text"
        );
        assert!(!sheets[0].truncated);
    }

    #[test]
    fn csv_is_capped_and_plain() {
        let mut data = String::from("nom,note\n");
        for i in 0..(MAX_SHEET_ROWS + 10) {
            data.push_str(&format!("e{i},=1+1\n"));
        }
        let table = csv_table(data.as_bytes()).unwrap();
        assert_eq!(table.rows.len(), MAX_SHEET_ROWS);
        assert!(table.truncated);
        assert_eq!(table.rows[0], vec!["nom".to_string(), "note".to_string()]);
        assert_eq!(table.rows[2][1], "=1+1", "formulas stay plain text");
    }

    #[test]
    fn csv_separator_is_read_from_the_first_line() {
        let row = |data: &str| csv_table(data.as_bytes()).unwrap().rows[1].clone();
        assert_eq!(row("nom;prix\nCafé;2,50\n"), ["Café", "2,50"]);
        assert_eq!(row("nom\tprix\nCafé\t2,50\n"), ["Café", "2,50"]);
        assert_eq!(row("nom,prix\nCafé,2;50\n"), ["Café", "2;50"]);
        assert_eq!(row("nom\nCafé\n"), ["Café"]);
    }

    #[test]
    fn csv_separator_ignores_quoted_text() {
        let first = |data: &str| csv_table(data.as_bytes()).unwrap().rows[0].clone();
        assert_eq!(
            first("\"Nom; Prénom; Classe\",Note\n"),
            ["Nom; Prénom; Classe", "Note"]
        );
        // Excel starts a UTF-8 file with a byte order mark.
        assert_eq!(
            first("\u{feff}\"Nom; Prénom; Classe\",Note\n"),
            ["Nom; Prénom; Classe", "Note"]
        );
        assert_eq!(
            first("\"dit \"\"a;b;c\"\" ; fin\",Note\n"),
            ["dit \"a;b;c\" ; fin", "Note"]
        );
        assert_eq!(first("\"a;b\nc;d\",Note\n"), ["a;b\nc;d", "Note"]);
    }

    #[test]
    fn csv_semicolon_wins_over_quoted_commas() {
        let first = |data: &str| csv_table(data.as_bytes()).unwrap().rows[0].clone();
        assert_eq!(
            first("\"nom, prénom\";\"prix, ttc\"\n"),
            ["nom, prénom", "prix, ttc"]
        );
        // A quote inside a bare field is an ordinary character.
        assert_eq!(first("Tube 5\";a,b;c\n"), ["Tube 5\"", "a,b", "c"]);
        assert_eq!(first("a,b;c\n"), ["a", "b;c"]); // tie: the comma
    }

    #[test]
    fn properties_show_links_as_links() {
        let known = known_link_names(["Accueil.md"]);
        let html = render_markdown(
            "---\nup: \"[[Accueil]]\"\nvoir: [\"[[Absent|ici]]\", \"<b>\"]\n---\nx",
            Some(&known),
        );
        assert!(
            html.contains(
                "<dd><span class=\"doc-wikilink\" data-wikilink=\"Accueil\">Accueil</span></dd>"
            ),
            "{html}"
        );
        assert!(
            html.contains("is-missing\" data-wikilink=\"Absent\">ici<"),
            "{html}"
        );
        assert!(!html.contains("<b>"), "{html}");
    }

    #[test]
    fn xlsx_rejects_garbage_and_text_is_capped() {
        assert!(xlsx_tables(b"nope").is_err());
        let big = vec![b'a'; MAX_TEXT_BYTES + 10];
        let (text, truncated) = text_preview(&big);
        assert!(truncated);
        assert_eq!(text.len(), MAX_TEXT_BYTES);
    }

    /// A zip whose one entry inflates to just over the budget but compresses to a few KB.
    fn zip_bomb() -> Vec<u8> {
        use std::io::Write;
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("word/document.xml", options).unwrap();
            let zeros = vec![0u8; 1024 * 1024];
            for _ in 0..(MAX_ZIP_UNCOMPRESSED / (1024 * 1024) + 1) {
                zip.write_all(&zeros).unwrap();
            }
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn zip_bomb_is_refused_before_parsing() {
        let bomb = zip_bomb();
        assert!(
            bomb.len() < 1024 * 1024,
            "crafted bomb should be small: {}",
            bomb.len()
        );
        assert_eq!(check_zip_budget(&bomb).unwrap_err(), too_large_note());
        assert_eq!(docx_html(&bomb).unwrap_err(), too_large_note());
        assert_eq!(xlsx_tables(&bomb).unwrap_err(), too_large_note());
    }

    #[test]
    fn prefixed_zip_bomb_is_still_refused() {
        // A leading byte breaks the `PK` magic check, but the zip directory still opens.
        let mut prefixed = vec![b'x'];
        prefixed.extend(zip_bomb());
        assert!(
            zip::ZipArchive::new(Cursor::new(&prefixed)).is_ok(),
            "test premise: archive opens"
        );
        assert_eq!(check_zip_budget(&prefixed).unwrap_err(), too_large_note());
        assert_eq!(xlsx_tables(&prefixed).unwrap_err(), too_large_note());
    }

    #[test]
    fn normal_zip_documents_pass_the_budget() {
        let docx = docx_bytes(
            "<w:document><w:body><w:p><w:r><w:t>ok</w:t></w:r></w:p></w:body></w:document>",
        );
        assert!(check_zip_budget(&docx).is_ok());
        assert!(check_zip_budget(b"plain text, not a zip").is_ok());
    }

    #[test]
    fn content_disposition_is_ascii_safe_and_keeps_the_utf8_name() {
        let value = content_disposition("inline", "Rapport é\r\nSet-Cookie: x \"q\".md");
        assert!(
            value.is_ascii() && !value.contains('\r') && !value.contains('\n'),
            "{value}"
        );
        assert!(
            value.starts_with("inline; filename=\"Rapport _Set-Cookie: x q.md\"; "),
            "{value}"
        );
        assert!(
            value
                .ends_with("filename*=UTF-8''Rapport%20%C3%A9%0D%0ASet-Cookie%3A%20x%20%22q%22.md"),
            "{value}"
        );
        assert_eq!(
            content_disposition("attachment", "\r\n"),
            "attachment; filename=\"document\"; filename*=UTF-8''%0D%0A"
        );
    }

    #[tokio::test]
    async fn render_slots_are_bounded_and_released() {
        let slots = Arc::new(Semaphore::new(2));
        let first = acquire_within(slots.clone(), Duration::from_millis(20))
            .await
            .unwrap();
        let second = acquire_within(slots.clone(), Duration::from_millis(20))
            .await
            .unwrap();
        assert!(
            acquire_within(slots.clone(), Duration::from_millis(20))
                .await
                .is_none()
        );
        drop(first);
        assert!(
            acquire_within(slots, Duration::from_millis(20))
                .await
                .is_some()
        );
        drop(second);
    }

    #[test]
    fn legacy_and_open_spreadsheets_use_the_table_viewer() {
        assert_eq!(view_kind("bilan.xls", ""), "xlsx");
        assert_eq!(view_kind("bilan.ODS", ""), "xlsx");
        assert_eq!(view_kind("bilan.xlsb", ""), "xlsx");
        assert_eq!(view_kind("bilan.xlsx", ""), "xlsx");
    }

    #[test]
    fn nested_table_rows_stay_in_their_own_table() {
        let xml = r#"<w:document><w:body><w:tbl>
            <w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p>
                <w:tbl><w:tr><w:tc><w:p><w:r><w:t>X</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Y</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>C</w:t></w:r></w:p></w:tc></w:tr>
            </w:tbl><w:p><w:r><w:t>Fin</w:t></w:r></w:p></w:body></w:document>"#;
        let html = docx_xml_to_html(xml).unwrap();
        assert!(html.contains("<tr><th>A<br>X | Y</th></tr>"), "{html}");
        assert!(html.contains("<tr><td>B</td><td>C</td></tr>"), "{html}");
        assert!(
            !html.contains("<th>X</th>") && !html.contains("<td>X</td>"),
            "{html}"
        );
        assert!(html.ends_with("<p>Fin</p>"), "{html}");
    }

    #[test]
    fn fenced_code_is_colored_and_still_sanitized() {
        let md = "```rust\nfn main() { let x = 1; } // </span><script>alert(1)</script>\n```\n\n```\nplain <b>x</b>\n```\n\n```cobol\nMOVE 1\n```";
        let html = render_markdown(md, None);
        assert!(html.contains("<span class=\"tok-kw\">fn</span>"), "{html}");
        assert!(html.contains("<span class=\"tok-num\">1</span>"), "{html}");
        assert!(!html.contains("<script") && !html.contains("<b>"), "{html}");
        assert!(html.contains("plain &lt;b&gt;x&lt;/b&gt;"), "{html}");
        assert!(
            html.contains("MOVE 1") && !html.contains("tok-kw\">MOVE"),
            "{html}"
        );
        // The language is on the block for the page's copy header; no fence language, no attribute.
        assert!(html.contains("<pre data-lang=\"rust\"><code>"), "{html}");
        assert!(html.contains("<pre data-lang=\"cobol\"><code>"), "{html}");
        assert!(html.contains("<pre><code>plain"), "{html}");
        let h = render_markdown("```a\"onclick=\"x()\nhi\n```\n\n<button>no</button>", None);
        assert!(h.contains("data-lang=\"a&quot;onclick=&quot;x()\""), "{h}");
        assert!(!h.contains("<button"), "{h}");
        // A hand-written span with another class or a style is stripped.
        let h = render_markdown(
            "<span class=\"evil\" style=\"x:y\">a</span> <span class=\"tok-kw\" onclick=\"x()\">b</span>",
            None,
        );
        assert!(
            !h.contains("evil") && !h.contains("style") && !h.contains("onclick"),
            "{h}"
        );
    }

    #[test]
    fn text_documents_get_a_colored_copy_by_extension() {
        let v = render("text", "conf.toml", b"[a]\nport = 1\n", None).unwrap();
        assert!(v["html"].as_str().unwrap().contains("tok-key"), "{v}");
        assert_eq!(v["text"], "[a]\nport = 1\n");
        let v = render("text", "notes.txt", b"hello", None).unwrap();
        assert!(v["html"].is_null());
        let v = render(
            "text",
            "x.rs",
            b"let s = \"<img src=x onerror=alert(1)>\";",
            None,
        )
        .unwrap();
        assert!(!v["html"].as_str().unwrap().contains("<img"), "{v}");
    }

    #[test]
    fn callouts_plain_folded_open_and_default_titles() {
        let html = render_markdown("> [!note] Titre\n> Corps **gras**\n", None);
        assert!(
            html.contains("<div class=\"callout\" data-callout=\"note\"><div class=\"callout-title\">Titre</div><div class=\"callout-content\">\n<p>Corps <strong>gras</strong></p>"),
            "{html}"
        );
        let html = render_markdown("> [!tip]\n> Un conseil\n", None);
        assert!(
            html.contains("data-callout=\"tip\"><div class=\"callout-title\">Tip</div>"),
            "{html}"
        );
        let html = render_markdown("> [!warning]- Attention\n> Caché\n", None);
        assert!(
            html.contains("<details class=\"callout\" data-callout=\"warning\"><summary class=\"callout-title\">Attention</summary><div class=\"callout-content\">\n<p>Caché</p>"),
            "{html}"
        );
        let html = render_markdown("> [!question]+ Ouvert\n> Oui\n", None);
        assert!(
            html.contains("<details class=\"callout\" data-callout=\"question\" open=\"\">"),
            "{html}"
        );
        // Plain quotes and unknown markers stay blockquotes; markup in a title is escaped.
        let html = render_markdown(
            "> citation\n\n> [!nope?] x\n\n> [!note] <script>x</script>\n",
            None,
        );
        assert_eq!(html.matches("<blockquote>").count(), 2, "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn highlights_are_marks_but_not_in_code() {
        let html = render_markdown("Texte ==surligné== ici, `==pas==` et ==== vide.", None);
        assert!(html.contains("<mark>surligné</mark>"), "{html}");
        assert!(html.contains("<code>==pas==</code>"), "{html}");
        assert!(!html.contains("<mark>pas"), "{html}");
    }

    #[test]
    fn tags_need_a_letter_and_a_boundary() {
        let html = render_markdown(
            "# Titre\n\nTâche #cours/physique-2 et a#b, `#code`, #2026.\n",
            None,
        );
        assert!(
            html.contains("<span class=\"tag\">#cours/physique-2</span>"),
            "{html}"
        );
        assert!(!html.contains("tag\">#b"), "{html}");
        assert!(!html.contains("tag\">#2026"), "{html}");
        assert!(html.contains("<h1>Titre</h1>"), "{html}");
        assert!(html.contains("<code>#code</code>"), "{html}");
    }

    #[test]
    fn footnotes_render_as_references_and_definitions() {
        let html = render_markdown("Une phrase[^1].\n\n[^1]: La source.\n", None);
        assert!(html.contains("footnote-reference"), "{html}");
        assert!(html.contains("footnote-definition"), "{html}");
        assert!(html.contains("La source."), "{html}");
    }

    #[test]
    fn comments_are_hidden_inline_and_in_blocks() {
        let html = render_markdown(
            "Avant %%caché%% après.\n\n%%\nbloc secret\n\nsuite\n%%\n\nFin",
            None,
        );
        assert!(html.contains("Avant  après."), "{html}");
        assert!(
            !html.contains("caché") && !html.contains("secret") && !html.contains("suite"),
            "{html}"
        );
        assert!(html.contains("<p>Fin</p>"), "{html}");
    }

    #[test]
    fn embeds_show_images_as_labels_and_other_files_as_links() {
        let html = render_markdown("![[photo.PNG]] ![[Cours]] ![[doc.pdf|Sujet]]", None);
        assert!(
            html.contains(
                "<span class=\"doc-wikilink is-image\" data-wikilink=\"photo.PNG\">photo.PNG</span>"
            ),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"doc-wikilink\" data-wikilink=\"Cours\">Cours</span>"),
            "{html}"
        );
        assert!(
            html.contains("<span class=\"doc-wikilink\" data-wikilink=\"doc.pdf\">Sujet</span>"),
            "{html}"
        );
        assert!(!html.contains("<img"), "{html}");
    }

    #[test]
    fn tags_skip_colours_code_glued_words_c_sharp_and_urls() {
        let html = render_markdown("Couleurs #fff, #ffe5e8, #ff000080 et #cafe.", None);
        assert!(
            !html.contains("tag\">#fff")
                && !html.contains("tag\">#ffe5e8")
                && !html.contains("tag\">#ff000080"),
            "{html}"
        );
        assert!(html.contains("<span class=\"tag\">#cafe</span>"), "{html}");
        // A tag needs a space (or the start of the paragraph) before it: code and words glued to # are not tags.
        let html = render_markdown("`code`#x et a#b et C#", None);
        assert!(
            !html.contains("tag\">#x") && !html.contains("tag\">#b"),
            "{html}"
        );
        assert!(html.contains("C#"), "{html}");
        let html = render_markdown("Voir https://x.y/#frag ici.", None);
        assert!(!html.contains("tag\">#frag"), "{html}");
        let html = render_markdown("#début de paragraphe", None);
        assert!(html.contains("<span class=\"tag\">#début</span>"), "{html}");
    }
}
