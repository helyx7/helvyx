//! Enrichit les documents et les événements avec le vault Obsidian et le
//! dossier école.
//!
//! Le but n'est pas de modifier les sources : on ajoute seulement une
//! description lisible et des références (« note liée », « fichier école »)
//! au moment de la lecture. L'index est reconstruit au plus une fois par
//! minute pour suivre les notes sans redémarrer le serveur.

use helvyx_core::config::Config;
use helvyx_core::lang::tr;
use helvyx_ingest::sources::obsidian_parse;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

const CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_NOTE_BYTES: u64 = 256 * 1024;
const MAX_EXCERPT: usize = 240;
const MAX_RELATED_EXCERPT: usize = 180;

const KNOWN_CODES: &[&str] = &["122", "162", "231", "293", "431"];

const STOPWORDS: &[&str] = &[
    "les",
    "des",
    "une",
    "pour",
    "avec",
    "dans",
    "sur",
    "aux",
    "est",
    "que",
    "qui",
    "pas",
    "plus",
    "par",
    "son",
    "ses",
    "cette",
    "sont",
    "comme",
    "mais",
    "tout",
    "leur",
    "nous",
    "vous",
    "ils",
    "elle",
    "the",
    "and",
    "for",
    "with",
    "from",
    "this",
    "that",
    "pdf",
    "md",
    "docx",
    "png",
    "jpg",
    "jpeg",
    "xlsx",
    "pptx",
    "txt",
    "html",
    "json",
    "xml",
    "csv",
    "zip",
    "resume",
    "summary",
    "guide",
    "cheat",
    "sheet",
    "notes",
    "note",
    "cours",
    "course",
    "module",
    "document",
    "fichier",
    "file",
    "projet",
    "project",
    "support",
    "cahier",
    "charges",
    "instructions",
    "objectifs",
    "presentation",
    "introduction",
    "partie",
    "page",
    "pages",
    "jour",
    "date",
    "related",
    "moc",
    "index",
    "readme",
    "doit",
    "etre",
    "une",
    "dun",
    "dune",
    "ces",
    "cet",
    "leur",
    "leurs",
    "peut",
    "faire",
    "aussi",
    "entre",
    "chez",
    "gestion",
    "temps",
    "travail",
    "rapport",
    "place",
    "structure",
    "methode",
    "atelier",
    "emploi",
    "revision",
    "annee",
    "correction",
    "petite",
    "generale",
    "general",
];

const DEADLINE_HINTS: &[&str] = &[
    "rendu",
    "rendus",
    "pds",
    "remise",
    "echeance",
    "echeances",
    "deadline",
    "deadlines",
    "depot",
    "depots",
    "delai",
    "delais",
    "final",
];

#[derive(Debug, Clone, Serialize)]
pub struct RelatedNote {
    pub title: String,
    pub excerpt: String,
    /// `note` pour une note Obsidian, `fichier` pour un fichier école.
    pub kind: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DocEnrichment {
    pub description: Option<String>,
    pub module: Option<String>,
    pub module_label: Option<String>,
    pub related: Vec<RelatedNote>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct EventEnrichment {
    pub note_title: Option<String>,
    pub note_excerpt: Option<String>,
    pub module: Option<String>,
    pub module_label: Option<String>,
}

#[derive(Debug, Clone)]
struct Note {
    title: String,
    file_key: String,
    stem_key: String,
    module: Option<String>,
    codes: BTreeSet<String>,
    excerpt: String,
    links: Vec<String>,
    tokens: BTreeSet<String>,
    is_deadline: bool,
    low_quality: bool,
}

#[derive(Debug, Clone)]
struct SchoolFile {
    name: String,
    rel_path: String,
    file_key: String,
    stem_key: String,
    module: Option<String>,
    tokens: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    notes: Vec<Note>,
    files: Vec<SchoolFile>,
    modules: BTreeMap<String, String>,
}

/// Index paresseux, partagé par les handlers axum.
pub struct Enrichment {
    vault: Option<PathBuf>,
    school: Option<PathBuf>,
    cache: Mutex<Option<(Instant, Arc<Library>)>>,
}

impl Enrichment {
    pub fn new(cfg: &Config) -> Self {
        Self {
            vault: cfg.enrichment.vault_path.clone(),
            school: cfg.enrichment.school_path.clone(),
            cache: Mutex::new(None),
        }
    }

    pub fn library(&self) -> Arc<Library> {
        let mut guard = match self.cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some((loaded_at, library)) = guard.as_ref()
            && loaded_at.elapsed() < CACHE_TTL
        {
            return library.clone();
        }
        let library = Arc::new(Library::load(self.vault.as_deref(), self.school.as_deref()));
        *guard = Some((Instant::now(), library.clone()));
        library
    }
}

/// Hidden files and folders below the root are skipped. The path to the root may be hidden.
fn visible(entry: &walkdir::DirEntry) -> bool {
    entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
}

impl Library {
    fn load(vault: Option<&Path>, school: Option<&Path>) -> Self {
        let mut library = Self::default();
        if let Some(root) = vault {
            library.scan_modules(root);
            library.scan_notes(root);
        }
        if let Some(root) = school {
            library.scan_modules(root);
            library.scan_files(root);
        }
        library
    }

    fn scan_modules(&mut self, root: &Path) {
        if !root.is_dir() {
            return;
        }
        for entry in WalkDir::new(root)
            .min_depth(1)
            .max_depth(2)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(code) = module_code(&name) else {
                continue;
            };
            let label = name
                .split_once(" - ")
                .map(|(_, label)| label.trim().to_string())
                .filter(|label| !label.is_empty())
                .or_else(|| known_label(&code).map(str::to_string))
                .unwrap_or_else(|| name.clone());
            self.modules.entry(code).or_insert(label);
        }
    }

    fn scan_notes(&mut self, root: &Path) {
        if !root.is_dir() {
            return;
        }
        for entry in WalkDir::new(root)
            .max_depth(8)
            .into_iter()
            .filter_entry(visible)
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !has_extension(path, "md") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > MAX_NOTE_BYTES {
                continue;
            }
            let Ok(raw) = std::fs::read(path) else {
                continue;
            };
            // The same reading as the sync: properties, code and comments are not text.
            let parsed = obsidian_parse::Note::parse(&String::from_utf8_lossy(&raw));
            let tags = parsed.tags();
            let body = &parsed
                .lines
                .iter()
                .map(|line| line.as_deref().unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n");
            let file_name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let title = first_heading(body).unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            });
            let module = tags
                .iter()
                .find_map(|tag| tag.strip_prefix("module/").map(str::to_string))
                .or_else(|| {
                    path.components()
                        .find_map(|c| module_code(&c.as_os_str().to_string_lossy()))
                })
                .or_else(|| detect_module_in(&title, &self.modules));
            let excerpt = extract_excerpt(body);
            let mut links: Vec<String> = parsed.links().iter().map(|l| normalize_key(l)).collect();
            links.sort();
            links.dedup();
            let sample: String = body.chars().take(4_000).collect();
            let tokens = tokenize(&format!("{title} {sample}"));
            let is_deadline = tags
                .iter()
                .any(|tag| tag == "deadlines" || tag == "deadline")
                || normalize_key(&format!("{title} {sample}")).contains("rendu final")
                || normalize_key(&format!("{title} {sample}")).contains("echeance");
            let low_quality =
                tags.iter().any(|tag| tag == "moc") || normalize_key(&title).contains("related");
            let file_key = normalize_key(&file_name);
            self.notes.push(Note {
                codes: codes_in(&format!("{title} {file_name}")),
                stem_key: strip_extension_key(&file_key),
                file_key,
                title,
                module,
                excerpt,
                links,
                tokens,
                is_deadline,
                low_quality,
            });
        }
    }

    fn scan_files(&mut self, root: &Path) {
        if !root.is_dir() {
            return;
        }
        for entry in WalkDir::new(root)
            .max_depth(10)
            .into_iter()
            .filter_entry(visible)
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(
                extension.as_str(),
                "pdf" | "md" | "docx" | "pptx" | "drawio" | "html" | "txt"
            ) {
                continue;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let rel_path = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            let module = rel_path
                .split('/')
                .find_map(module_code)
                .or_else(|| module_code(&name))
                .or_else(|| detect_module_in(&name, &self.modules));
            let file_key = normalize_key(&name);
            let tokens = tokenize(&rel_path);
            self.files.push(SchoolFile {
                stem_key: strip_extension_key(&file_key),
                file_key,
                name,
                rel_path,
                module,
                tokens,
            });
        }
    }

    /// Description et références pour un document.
    pub fn document(&self, title: &str, _mime: Option<&str>) -> DocEnrichment {
        let key = normalize_key(title);
        let stem = strip_extension_key(&key);
        let tokens = tokenize(title);
        let mut module = detect_module_in(title, &self.modules);

        let school = self.best_file(&key, &stem, &tokens);
        if module.is_none() {
            module = school.as_ref().and_then(|file| file.module.clone());
        }
        let note = self.best_note(&key, &stem, &tokens, module.as_deref(), 15);
        if module.is_none() {
            module = note.as_ref().and_then(|note| note.module.clone());
        }

        let mut parts = Vec::new();
        let mut related = Vec::new();

        if let Some(code) = module.as_deref()
            && let Some(label) = self.module_label(code)
        {
            parts.push(format!("Module {code} · {label}."));
        }

        if let Some(note) = note.as_ref() {
            let same_file = note.file_key == key || note.stem_key == stem;
            if !note.excerpt.is_empty() {
                if same_file {
                    parts.push(tr!("Obsidian note: {}", "Note Obsidian : {}", note.excerpt));
                } else {
                    parts.push(tr!(
                        "Linked note “{}”: {}",
                        "Note liée « {} » : {}",
                        note.title,
                        note.excerpt
                    ));
                }
            }
            related.push(RelatedNote {
                title: note.title.clone(),
                excerpt: truncate_chars(&note.excerpt, MAX_RELATED_EXCERPT),
                kind: "note",
            });
        }

        if let Some(file) = school.as_ref() {
            if parts.is_empty() {
                parts.push(tr!(
                    "School folder file: {}.",
                    "Fichier du dossier école : {}.",
                    file.rel_path
                ));
            } else {
                parts.push(tr!(
                    "Also in the school folder: {}.",
                    "Aussi dans le dossier école : {}.",
                    file.rel_path
                ));
            }
            related.push(RelatedNote {
                title: file.name.clone(),
                excerpt: tr!("School folder · {}", "Dossier école · {}", file.rel_path),
                kind: "fichier",
            });
        }

        DocEnrichment {
            description: (!parts.is_empty()).then(|| parts.join(" ")),
            module_label: module.as_deref().and_then(|code| self.module_label(code)),
            module,
            related,
        }
    }

    /// Note liée à un événement de calendrier, sans toucher à la description ICS.
    pub fn event(&self, title: &str, _description: Option<&str>) -> EventEnrichment {
        let key = normalize_key(title);
        let tokens = tokenize(title);
        let module = detect_module_in(title, &self.modules);
        let event_codes = codes_in(title);
        let mut best: Option<(&Note, i32)> = None;
        for note in &self.notes {
            // « CIE 110 » ne doit pas hériter de la note « CIE 106 ».
            if !event_codes.is_empty()
                && !note.codes.is_empty()
                && event_codes.is_disjoint(&note.codes)
            {
                continue;
            }

            let overlap = tokens.intersection(&note.tokens).count() as i32;
            let module_match = module.is_some() && note.module.as_deref() == module.as_deref();
            let code_match = !event_codes.is_empty() && !event_codes.is_disjoint(&note.codes);
            let deadline = note.is_deadline
                && tokens
                    .iter()
                    .any(|token| DEADLINE_HINTS.contains(&token.as_str()));
            let note_stem = strip_extension_key(&note.stem_key);
            let title_contains = !note_stem.is_empty()
                && note_stem.chars().count() >= 4
                && if note_stem.split_whitespace().count() == 1 {
                    key.split_whitespace().any(|word| word == note_stem)
                } else {
                    key.contains(&note_stem)
                };

            // Sans code, module, échéance ou titre explicite, il faut au moins
            // quatre mots en commun : un simple « travail » ne suffit pas.
            if !module_match && !code_match && !deadline && !title_contains && overlap < 4 {
                continue;
            }

            let mut score = overlap * 8;
            if module_match {
                score += 12;
            }
            if code_match {
                score += 20;
            }
            if deadline {
                score += 25;
            }
            if title_contains {
                score += 24;
            }
            if note.low_quality {
                score -= 12;
            }
            if score > best.map(|(_, value)| value).unwrap_or(0) {
                best = Some((note, score));
            }
        }
        let note = best.filter(|(_, score)| *score >= 28).map(|(note, _)| note);
        EventEnrichment {
            note_title: note.map(|note| note.title.clone()),
            note_excerpt: note
                .map(|note| truncate_chars(&note.excerpt, MAX_EXCERPT))
                .filter(|excerpt| !excerpt.is_empty()),
            module_label: module.as_deref().and_then(|code| self.module_label(code)),
            module,
        }
    }

    fn best_note(
        &self,
        key: &str,
        stem: &str,
        tokens: &BTreeSet<String>,
        module: Option<&str>,
        threshold: i32,
    ) -> Option<&Note> {
        let mut best: Option<(&Note, i32)> = None;
        for note in &self.notes {
            let mut score = 0;
            if note.file_key == key {
                score += 140;
            } else if note.stem_key == stem {
                score += 120;
            }
            if note
                .links
                .iter()
                .any(|link| link == key || strip_extension_key(link) == stem)
            {
                score += 110;
            }
            let note_stem = strip_extension_key(&note.stem_key);
            if note_stem.chars().count() >= 4
                && if note_stem.split_whitespace().count() == 1 {
                    key.split_whitespace().any(|word| word == note_stem)
                } else {
                    key.contains(&note_stem)
                }
            {
                score += 20;
            }
            score += tokens.intersection(&note.tokens).count() as i32 * 7;
            if module.is_some() && note.module.as_deref() == module {
                score += 9;
            }
            if note.low_quality {
                score -= 15;
            }
            if score > best.map(|(_, value)| value).unwrap_or(0) {
                best = Some((note, score));
            }
        }
        best.filter(|(_, score)| *score >= threshold)
            .map(|(note, _)| note)
    }

    fn best_file(&self, key: &str, stem: &str, tokens: &BTreeSet<String>) -> Option<&SchoolFile> {
        let mut best: Option<(&SchoolFile, i32)> = None;
        for file in &self.files {
            let mut score = 0;
            if file.file_key == key {
                score += 100;
            } else if file.stem_key == stem {
                score += 90;
            }
            score += tokens.intersection(&file.tokens).count() as i32 * 5;
            if score > best.map(|(_, value)| value).unwrap_or(0) {
                best = Some((file, score));
            }
        }
        best.filter(|(_, score)| *score >= 15).map(|(file, _)| file)
    }

    fn module_label(&self, code: &str) -> Option<String> {
        self.modules
            .get(code)
            .cloned()
            .or_else(|| known_label(code).map(str::to_string))
    }
}

fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(wanted))
}

fn module_code(name: &str) -> Option<String> {
    let normalized = normalize_key(name);
    let first = normalized.split_whitespace().next()?;
    if first.len() == 3 && first.chars().all(|character| character.is_ascii_digit()) {
        return Some(first.to_string());
    }
    match first {
        "ecg" => Some("ECG".into()),
        "math" | "maths" => Some("MATH".into()),
        _ => None,
    }
}

fn detect_module_in(text: &str, modules: &BTreeMap<String, String>) -> Option<String> {
    for token in normalize_key(text).split_whitespace() {
        if token.len() == 3
            && token.chars().all(|character| character.is_ascii_digit())
            && (KNOWN_CODES.contains(&token) || modules.contains_key(token))
        {
            return Some(token.to_string());
        }
        if token == "ecg" {
            return Some("ECG".into());
        }
        if token == "math" || token == "maths" {
            return Some("MATH".into());
        }
    }
    None
}

fn known_label(code: &str) -> Option<&'static str> {
    match code {
        "122" => Some("Scripting"),
        "162" => Some("Modélisation des données"),
        "231" => Some("Sécurité"),
        "293" => Some("HTML & tableaux"),
        "431" => Some("Mandats autonomes"),
        "ECG" => Some("Droit & société"),
        "MATH" => Some("Mathématiques"),
        _ => None,
    }
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("# ").map(str::trim))
        .filter(|title| !title.is_empty())
        .map(clean_inline)
}

fn extract_excerpt(body: &str) -> String {
    let mut callout = Vec::new();
    let mut paragraph = Vec::new();

    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() {
            if !paragraph.is_empty() || !callout.is_empty() {
                break;
            }
            continue;
        }
        if line.starts_with('#') || line.starts_with('|') || line.starts_with("---") {
            if !paragraph.is_empty() || !callout.is_empty() {
                break;
            }
            continue;
        }
        if let Some(content) = line.strip_prefix('>') {
            let mut content = content.trim();
            for marker in ["[!warning]", "[!note]", "[!info]", "[!tip]", "[!important]"] {
                content = content.trim_start_matches(marker).trim();
            }
            if content.is_empty() {
                continue;
            }
            if let Some(rest) = content.strip_prefix("- ") {
                content = rest.trim();
            }
            callout.push(clean_inline(content));
            if callout.len() >= 3 {
                break;
            }
            continue;
        }
        if line.starts_with("- [ ]") || line.starts_with("- [x]") {
            if !paragraph.is_empty() || !callout.is_empty() {
                break;
            }
            continue;
        }
        let content = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        paragraph.push(clean_inline(content));
        if paragraph.join(" ").chars().count() > 220 {
            break;
        }
    }

    let text = if callout.is_empty() {
        paragraph.join(" ")
    } else {
        callout.join(" · ")
    };
    truncate_chars(&text, MAX_EXCERPT)
}

fn clean_inline(input: &str) -> String {
    let mut text = obsidian_parse::plain(input);
    for token in ["__", "==", "\\"] {
        text = text.replace(token, "");
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.trim().to_string();
    }
    let mut output: String = input.chars().take(max).collect();
    output.push('…');
    output.trim().to_string()
}

/// Minuscules, accents retirés, ponctuation remplacée par des espaces.
pub(crate) fn normalize_key(input: &str) -> String {
    let input = input
        .replace('œ', "oe")
        .replace('Œ', "OE")
        .replace('æ', "ae")
        .replace('Æ', "AE");
    let mut output = String::with_capacity(input.len());
    let mut pending_space = false;
    for character in input.chars() {
        let lower = character.to_lowercase().next().unwrap_or(character);
        let mapped = match lower {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            _ => lower,
        };
        if mapped.is_ascii_alphanumeric() {
            if pending_space && !output.is_empty() {
                output.push(' ');
            }
            output.push(mapped);
            pending_space = false;
        } else {
            pending_space = true;
        }
    }
    output.trim().to_string()
}

fn strip_extension_key(key: &str) -> String {
    let mut parts: Vec<&str> = key.split_whitespace().collect();
    if let Some(last) = parts.last()
        && matches!(
            *last,
            "pdf" | "md" | "docx" | "png" | "jpg" | "jpeg" | "xlsx" | "pptx" | "txt" | "html"
        )
    {
        parts.pop();
    }
    parts.join(" ")
}

fn codes_in(input: &str) -> BTreeSet<String> {
    normalize_key(input)
        .split_whitespace()
        .filter(|token| {
            token.len() == 3 && token.chars().all(|character| character.is_ascii_digit())
        })
        .map(str::to_string)
        .collect()
}

fn tokenize(input: &str) -> BTreeSet<String> {
    normalize_key(input)
        .split_whitespace()
        .filter(|token| token.chars().count() >= 3)
        .filter(|token| !STOPWORDS.contains(token))
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TempTree(PathBuf);

    impl TempTree {
        fn new() -> Self {
            let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("helvyx-enrichment-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp tree");
            Self(path)
        }

        fn write(&self, relative: &str, content: &str) -> PathBuf {
            let path = self.0.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create parent");
            }
            std::fs::write(&path, content).expect("write fixture");
            path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> TempTree {
        let tree = TempTree::new();
        tree.write(
            "20 - École/162 - Modélisation des données/Échéances projet Exemple.md",
            "---\ntags:\n  - school\n  - module/162\n  - deadlines\n---\n# ⏰ Échéances — Projet Exemple (162)\n\n> [!warning] État Moodle\n> - **PDS du 22.11.2026 22:00** → en retard\n> - **Rendu final du 29.11.2026 22:00** → à déposer\n\n## Document source\n- [[162 - Projet Exemple - Cahier des charges.pdf]]\n",
        );
        tree.write(
            "20 - École/122 - Scripting/122 - Présentation du module.md",
            "---\ntags:\n  - school\n  - module/122\n---\n# Module 122 — Introduction au scripting\n\n**Enseignants :** Enseignant A & Enseignant B\n**Type :** cours + labo + examens écrits\n",
        );
        tree.write(
            "162/project/doc/Projet - Instructions.pdf",
            "not a real pdf",
        );
        tree
    }

    #[test]
    fn a_hidden_path_to_the_root_is_read_and_hidden_entries_inside_are_not() {
        let tree = TempTree::new();
        tree.write(".share/.vault/note.md", "# Note");
        tree.write(".share/.vault/.secret.md", "# Secret");
        tree.write(".share/.vault/.obsidian/plugin.md", "# Plugin");
        let root = tree.0.join(".share/.vault");
        let library = Library::load(Some(&root), Some(&root));
        let notes: Vec<_> = library.notes.iter().map(|n| n.file_key.clone()).collect();
        let files: Vec<_> = library.files.iter().map(|f| f.name.clone()).collect();
        assert_eq!(notes, [normalize_key("note.md")]);
        assert_eq!(files, ["note.md"]);
    }

    #[test]
    fn normalizes_accents_and_keeps_module_codes() {
        assert_eq!(
            normalize_key("Échéances — Projet Exemple.pdf"),
            "echeances projet exemple pdf"
        );
        assert_eq!(
            detect_module_in("122_ICT.pdf", &BTreeMap::new()).as_deref(),
            Some("122")
        );
        assert_eq!(
            detect_module_in("ECG - Droit", &BTreeMap::new()).as_deref(),
            Some("ECG")
        );
        assert_eq!(detect_module_in("2026 - rapport", &BTreeMap::new()), None);
    }

    #[test]
    fn links_a_pdf_to_the_note_that_mentions_it() {
        let tree = fixture();
        let library = Library::load(Some(&tree.0), Some(&tree.0));
        let enrichment = library.document(
            "162 - Projet Exemple - Cahier des charges.pdf",
            Some("application/pdf"),
        );
        assert_eq!(enrichment.module.as_deref(), Some("162"));
        assert_eq!(
            enrichment.module_label.as_deref(),
            Some("Modélisation des données")
        );
        let description = enrichment.description.expect("description");
        assert!(description.contains("Échéances"), "{description}");
        assert!(description.contains("Rendu final"), "{description}");
        assert!(
            enrichment
                .related
                .iter()
                .any(|related| related.kind == "note")
        );
    }

    #[test]
    fn an_alias_is_not_a_tag_and_code_is_not_a_link() {
        let tree = TempTree::new();
        tree.write(
            "Projet.md",
            "---\naliases:\n  - module/162\n  - moc\ntags: [module/122]\n---\n# Projet\n\n~~~\n[[Secret.pdf]]\n~~~\nVoir [[Plan.pdf#page=2|le plan]].\n",
        );
        let library = Library::load(Some(&tree.0), None);
        let note = &library.notes[0];
        assert_eq!(note.module.as_deref(), Some("122"));
        assert!(!note.low_quality);
        assert_eq!(note.links, ["plan pdf"]);
        assert_eq!(note.excerpt, "Voir le plan.");
    }

    #[test]
    fn finds_a_file_in_the_school_tree() {
        let tree = fixture();
        let library = Library::load(Some(&tree.0), Some(&tree.0));
        let enrichment = library.document("Projet - Instructions.pdf", Some("application/pdf"));
        let description = enrichment.description.expect("description");
        assert!(description.contains("school folder"), "{description}");
        assert!(description.contains("162/project/doc"), "{description}");
        assert_eq!(enrichment.module.as_deref(), Some("162"));
    }

    #[test]
    fn matches_a_deadline_event_to_the_deadline_note() {
        let tree = fixture();
        let library = Library::load(Some(&tree.0), Some(&tree.0));
        let enrichment = library.event("RENDU FINAL - 29.11.26 22h doit être rendu", None);
        assert!(
            enrichment
                .note_title
                .as_deref()
                .is_some_and(|title| title.contains("Échéances"))
        );
        assert!(
            enrichment
                .note_excerpt
                .as_deref()
                .is_some_and(|excerpt| excerpt.contains("Rendu final"))
        );
    }
}
