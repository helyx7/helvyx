//! Language of every text the server and the command line write: answers, notifications, logs.
//! One setting for the whole program: `lang = "fr"` at the top of config.toml, or `HELVYX_LANG=fr`.
//! English without it. Each text is written once in both languages, side by side:
//! `tr("Overdue", "En retard")`, or `tr!("{n} days", "{n} jours")` when it has values.
//! The test below fails on French text that has no English.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Fr,
}

impl Lang {
    pub fn parse(raw: &str) -> Option<Self> {
        let head = raw.trim().split(['-', '_']).next()?;
        match head.to_ascii_lowercase().as_str() {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            _ => None,
        }
    }
}

static DEFAULT_LANG: AtomicU8 = AtomicU8::new(0); // 0 = En, 1 = Fr

tokio::task_local! {
    static TEST_LANG: Lang;
}

/// Set the language of the program, when it starts.
pub fn set_default(lang: Lang) {
    DEFAULT_LANG.store(u8::from(lang == Lang::Fr), Ordering::Relaxed);
}

pub fn is_fr() -> bool {
    TEST_LANG
        .try_with(|lang| *lang == Lang::Fr)
        .unwrap_or_else(|_| DEFAULT_LANG.load(Ordering::Relaxed) == 1)
}

/// Run `f` in one language. For tests: they share one process, and so one default.
pub fn with_lang<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    TEST_LANG.sync_scope(lang, f)
}

/// A fixed text in the language of the program.
pub fn tr<'a>(en: &'a str, fr: &'a str) -> &'a str {
    if is_fr() { fr } else { en }
}

/// "1 day", "3 days", "3 jours": the number and its word. At 0 English takes the plural, French the
/// singular.
pub fn plural(n: i64, one: &str, many: &str, fr_one: &str, fr_many: &str) -> String {
    let word = match (is_fr(), n.abs()) {
        (true, 0 | 1) => fr_one,
        (true, _) => fr_many,
        (false, 1) => one,
        (false, _) => many,
    };
    format!("{n} {word}")
}

/// The same for a text with values: two format strings, then their arguments, as in `format!`.
#[macro_export]
macro_rules! tr {
    ($en:literal, $fr:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::is_fr() {
            format!($fr $(, $($arg)*)?)
        } else {
            format!($en $(, $($arg)*)?)
        }
    };
}
pub use crate::tr;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_the_default_and_a_language_tag_is_read() {
        assert_eq!(tr("hello", "bonjour"), "hello");
        with_lang(Lang::Fr, || {
            assert_eq!(tr("hello", "bonjour"), "bonjour");
            assert_eq!(tr!("{} left", "reste {}", 2), "reste 2");
        });
        assert_eq!(tr!("{} left", "reste {}", 2), "2 left");
        for (raw, lang) in [
            ("en-US", Some(Lang::En)),
            ("FR_CH", Some(Lang::Fr)),
            ("de", None),
        ] {
            assert_eq!(Lang::parse(raw), lang, "{raw}");
        }
    }

    #[test]
    fn zero_is_plural_in_english_and_singular_in_french() {
        let days = |n| plural(n, "day", "days", "jour", "jours");
        assert_eq!([days(0), days(1), days(2)], ["0 days", "1 day", "2 days"]);
        with_lang(Lang::Fr, || {
            assert_eq!([days(0), days(1), days(2)], ["0 jour", "1 jour", "2 jours"]);
        });
    }

    /// French that is read or stored, never shown as a sentence: the file and the function or
    /// constant that holds it. Stored words stay the same in every language: the page and the
    /// database compare them.
    const KEPT: &[(&str, &str)] = &[
        // What a user types or writes in a note.
        ("server/src/enrichment.rs", "STOPWORDS"),
        ("server/src/enrichment.rs", "known_label"),
        ("server/src/enrichment.rs", "document"),
        ("ingest/src/sources/rss.rs", "plain_text"),
        ("server/src/quick_add.rs", "filler_at"),
        ("server/src/quick_add.rs", "negated"),
        ("server/src/quick_add.rs", "of_month"),
        ("server/src/quick_add.rs", "other_month"),
        ("server/src/quick_add.rs", "piece_at"),
        ("server/src/quick_add.rs", "repeat_at"),
        ("notify/src/lib.rs", "SECRET_MARKERS"),
        // Stored: names of categories, labels, titles, and what older versions wrote.
        ("ingest/src/lib.rs", "MISSING_LABEL"),
        ("ingest/src/sources/vault_tasks.rs", "deadline"),
        ("ingest/src/sources/vault_tasks.rs", "distinct_keys"),
        ("ingest/src/sources/vault_tasks.rs", "items"),
        ("ingest/src/sources/vault_tasks.rs", "table_row"),
        ("server/src/lib.rs", "dashboard"),
        ("server/src/notes.rs", "UNTITLED"),
        // Names of places and of the French parts of the documentation.
        ("core/src/ics.rs", "WINDOWS_ZONES"),
    ];

    /// The string literals of `code`: position, text, and whether it is the English or the French
    /// side of a call to `tr`, `tr!` or `plural`.
    /// A text the code only compares (`has(&["…"])`, `"…" => `) is left out.
    fn literals(code: &str) -> Vec<(usize, String, Option<bool>)> {
        // One entry for each open bracket: the call it belongs to, and the argument we are in.
        let mut open: Vec<(&str, usize)> = Vec::new();
        let mut found = Vec::new();
        let b = code.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let rest = &code[i..];
            if rest.starts_with("//") {
                i += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            // A char literal can hold a quote or a bracket; a lifetime has no closing quote.
            if b[i] == b'\'' {
                let len = match rest[1..].chars().next() {
                    Some('\\') => rest[3..].find('\'').map(|n| n + 4),
                    Some(c) => rest[1 + c.len_utf8()..]
                        .starts_with('\'')
                        .then_some(2 + c.len_utf8()),
                    None => None,
                };
                i += len.unwrap_or(1);
                continue;
            }
            let hashes = rest[1.min(rest.len())..]
                .bytes()
                .take_while(|c| *c == b'#')
                .count();
            let glued = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
            let raw = b[i] == b'r' && !glued && rest[1 + hashes..].starts_with('"');
            if raw || b[i] == b'"' {
                let start = i + if raw { hashes + 2 } else { 1 };
                let end = if raw {
                    let close = format!("\"{}", "#".repeat(hashes));
                    start + code[start..].find(&close).unwrap()
                } else {
                    let mut j = start;
                    while b[j] != b'"' {
                        j += if b[j] == b'\\' { 2 } else { 1 };
                    }
                    j
                };
                let side = open
                    .iter()
                    .rev()
                    .find_map(|(call, arg)| match (*call, *arg) {
                        ("tr", 0) | ("plural", 1 | 2) => Some(false),
                        ("tr", 1) | ("plural", 3 | 4) => Some(true),
                        _ => None,
                    });
                let after = end + if raw { hashes + 1 } else { 1 };
                let next = code[after..].trim_start();
                let compared = next.starts_with("=>")
                    || next.starts_with('|')
                    || code[..i].trim_end().ends_with(" |")
                    || open.iter().any(|(call, _)| {
                        ["has", "matches", "contains", "split", "strip_prefix"].contains(call)
                    });
                if !compared {
                    found.push((i, code[start..end].to_string(), side));
                }
                i = after;
                continue;
            }
            match b[i] {
                b'(' | b'[' | b'{' => {
                    let before = code[..i].trim_end_matches('!');
                    let name = before
                        .rfind(|c: char| !c.is_alphanumeric() && c != '_')
                        .map_or(before, |n| &before[n + 1..]);
                    open.push((name, 0));
                }
                b')' | b']' | b'}' => {
                    open.pop();
                }
                b',' => {
                    if let Some(last) = open.last_mut() {
                        last.1 += 1;
                    }
                }
                _ => {}
            }
            i += rest.chars().next().unwrap().len_utf8();
        }
        found
    }

    fn looks_french(text: &str) -> bool {
        const WORDS: &str = " le la les un une des du de au aux et est pas pour dans sur avec sans \
            aucun aucune ou par en ce cette ces invalide invalides illisible introuvable injoignable \
            impossible refus requis inconnu inconnue manquant manquante erreur dossier fichier \
            jeton adresse tâche synchro hier demain lundi jour jours mois semaine vide oui non ";
        // “…” in an English text quotes a name, such as a part of the French documentation.
        let parts: Vec<&str> = text
            .split('“')
            .map(|t| t.rsplit('”').next().unwrap())
            .collect();
        let text = parts.join("“”");
        text.contains(" : ")
            || text.contains(" ; ")
            || text.chars().any(|c| "àâçéèêëîïôùûœÀÉÈÊ«»".contains(c))
            || text
                .split(|c: char| !c.is_alphabetic())
                .any(|w| !w.is_empty() && WORDS.contains(&format!(" {} ", w.to_lowercase())))
    }

    #[test]
    fn every_french_text_of_the_server_and_the_cli_has_its_english() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut wrong = Vec::new();
        let mut pairs = 0;
        let mut kept = std::collections::HashSet::new();
        let mut files: Vec<_> = ["cli", "core", "ingest", "notify", "server"]
            .map(|name| crates.join(name).join("src"))
            .into();
        while let Some(file) = files.pop() {
            if file.is_dir() {
                files.extend(file.read_dir().unwrap().map(|entry| entry.unwrap().path()));
                continue;
            }
            let path = file.strip_prefix(&crates).unwrap().to_str().unwrap();
            if !path.ends_with(".rs") || path == "core/src/lang.rs" {
                continue;
            }
            let code = std::fs::read_to_string(&file).unwrap();
            // The tests of a file come last.
            let code = code.split("#[cfg(test)]\nmod ").next().unwrap();
            let code = code.split("#[cfg(test)]\npub(super) mod ").next().unwrap();
            for (at, text, side) in literals(code) {
                pairs += usize::from(side == Some(true));
                if side == Some(true) || !looks_french(&text) {
                    continue;
                }
                let item = ["fn ", "const "]
                    .iter()
                    .filter_map(|word| code[..at].rfind(word).map(|n| n + word.len()))
                    .max()
                    .map_or("", |n| code[n..].split([':', '(', '<']).next().unwrap());
                if let Some(at) = KEPT.iter().position(|k| *k == (path, item)) {
                    kept.insert(at);
                } else {
                    let line = code[..at].matches('\n').count() + 1;
                    wrong.push(format!("{path}:{line} [{item}] {text}"));
                }
            }
        }
        assert!(pairs > 400, "only {pairs} texts were read");
        let unused: Vec<_> = (0..KEPT.len())
            .filter(|at| !kept.contains(at))
            .map(|at| KEPT[at])
            .collect();
        assert!(unused.is_empty(), "KEPT has lines without use: {unused:?}");
        assert!(
            wrong.is_empty(),
            "French without English:\n{}",
            wrong.join("\n")
        );
    }
}
