//! Recurse a local folder and ingest its files.
//!
//! This is also the Obsidian adapter: point it at a vault and every `.md` note becomes
//! an item, with its properties and links in `raw` (see [`super::obsidian_parse`]).
//! Deadlines inside notes become tasks: see [`super::vault_tasks`]. The folder is only read.

use anyhow::{Context, Result, bail};
use chrono::Utc;
use chrono_tz::Tz;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use super::obsidian_parse::Note;
use super::{Fetched, IncomingDoc, IncomingItem, SourceFetcher};

/// A file is read whole into memory.
const MAX_FILE_MB: u64 = 50;

#[derive(Deserialize)]
pub struct LocalCfg {
    pub path: PathBuf,
    #[serde(default)]
    pub category: Option<String>,
}

pub struct LocalFolder {
    cfg: LocalCfg,
    tz: Tz,
}

impl LocalFolder {
    pub fn from_config(raw: &str, tz: Tz) -> Result<Self> {
        Ok(Self {
            cfg: serde_json::from_str(raw).context("parsing local source config")?,
            tz,
        })
    }
}

#[async_trait::async_trait]
impl SourceFetcher for LocalFolder {
    fn kind(&self) -> &'static str {
        "local"
    }

    async fn fetch(&self) -> Result<Fetched> {
        let root = &self.cfg.path;
        if !root.exists() {
            bail!("local folder does not exist: {}", root.display());
        }
        let mut out = Vec::new();
        let mut skipped = Vec::new();
        // Notes that are there but were not read: their tasks are not gone.
        let mut keep = Vec::new();
        let mut complete = true;
        let now = Utc::now();
        // Hidden files and folders inside the source are not entered. The path to the source may be hidden.
        let walk = WalkDir::new(root)
            .max_depth(6)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for entry in walk {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    tracing::warn!("skip {}: {e}", root.display());
                    complete = false;
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .to_string();
            let size = entry.metadata().map_or(0, |m| m.len());
            if size > MAX_FILE_MB << 20 {
                let mb = size.div_ceil(1 << 20);
                skipped.push(format!("{rel} ({mb} Mo, {MAX_FILE_MB} Mo au plus)"));
                keep.push(rel);
                continue;
            }
            let title = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| rel.clone());
            let mime = mime_guess::from_path(path)
                .first_or_octet_stream()
                .to_string();
            let bytes = match tokio::fs::read(path).await {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("skip {}: {e}", path.display());
                    skipped.push(format!("{rel} (illisible)"));
                    keep.push(rel);
                    continue;
                }
            };
            let whole = is_text(&mime).then(|| String::from_utf8_lossy(&bytes));
            let mut item = IncomingItem::new(rel, "document", title);
            if let Some(md) = whole.as_deref().filter(|_| is_note(path)) {
                let note = Note::parse(md);
                out.extend(super::vault_tasks::items(
                    &item.external_id,
                    &note,
                    self.tz,
                    now,
                    self.cfg.category.as_deref(),
                ));
                item.labels = note.tags();
                item.summary = (!note.warnings.is_empty()).then(|| note.warnings.join(". "));
                item.raw = note_raw(&note);
            }
            item.body_md = whole.map(|t| t.chars().take(200_000).collect());
            item.category = self.cfg.category.clone();
            item.url = Some(format!("file://{}", path.display()));
            item.docs.push(IncomingDoc {
                filename: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                mime: Some(mime),
                bytes,
            });
            out.push(item);
        }
        Ok(Fetched {
            items: Some(out),
            etag: None,
            last_modified: None,
            complete,
            keep,
            unreadable: 0,
            skipped,
            notice: None,
        })
    }
}

fn is_note(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Properties and links of a note, for the pages that will show them. `None` when it has none.
fn note_raw(note: &Note) -> Option<String> {
    let links = note.links();
    if note.properties.is_empty() && note.fields.is_empty() && links.is_empty() {
        return None;
    }
    Some(
        serde_json::json!({
            "properties": note.properties,
            "fields": note.fields,
            "aliases": note.aliases(),
            "links": links,
        })
        .to_string(),
    )
}

fn is_text(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.contains("csv")
        || mime.contains("markdown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn notes_give_tasks_properties_and_links_whatever_the_case_of_md() {
        let root = std::env::temp_dir().join(format!("helvyx-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Cours")).unwrap();
        let text = "---\ntags: [cours]\naliases: [Autre]\nup: \"[[Accueil]]\"\n---\n- [ ] A 📅 2099-12-16\nVoir [[Plan|le plan]]";
        std::fs::write(root.join("Cours/NOTE.MD"), text).unwrap();
        std::fs::write(root.join("a.txt"), "- [ ] Pas une note 📅 2099-12-16").unwrap();
        // Not UTF-8, then a broken property.
        std::fs::write(
            root.join("b.md"),
            b"---\nx\n---\n- [ ] B\xff @due(2099-12-16)",
        )
        .unwrap();
        let cfg = serde_json::json!({ "path": root }).to_string();
        let source = LocalFolder::from_config(&cfg, chrono_tz::Europe::Zurich).unwrap();
        let fetched = source.fetch().await.unwrap();
        let read_again = std::fs::read_to_string(root.join("Cours/NOTE.MD")).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(read_again, text, "the vault is never written");

        assert!(fetched.complete && fetched.skipped.is_empty());
        let items = fetched.items.unwrap();
        let mut tasks: Vec<_> = items.iter().filter(|i| i.kind == "task").collect();
        tasks.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(tasks.len(), 2);
        assert!(tasks[0].external_id.starts_with("Cours/NOTE.MD#todo-"));
        let doc = |id: &str| items.iter().find(|i| i.external_id == id).unwrap();
        let note = doc("Cours/NOTE.MD");
        assert_eq!(note.labels, ["cours"]);
        assert_eq!(note.body_md.as_deref(), Some(text));
        let raw: serde_json::Value = serde_json::from_str(note.raw.as_deref().unwrap()).unwrap();
        assert_eq!(raw["links"], serde_json::json!(["Plan"]));
        assert_eq!(raw["aliases"], serde_json::json!(["Autre"]));
        assert_eq!(
            raw["properties"][2],
            serde_json::json!(["up", ["[[Accueil]]"]])
        );
        assert_eq!(
            doc("b.md").summary.as_deref(),
            Some("Propriétés illisibles, ligne 2")
        );
        assert_eq!(doc("a.txt").raw, None);
    }

    #[tokio::test]
    async fn a_hidden_path_to_the_source_is_read_and_hidden_entries_inside_are_not() {
        let base = std::env::temp_dir().join(format!("helvyx-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join(".share/.notes");
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        std::fs::write(root.join("hello.md"), "# Hello").unwrap();
        std::fs::write(root.join(".secret.md"), "no").unwrap();
        std::fs::write(root.join(".obsidian/plugin.md"), "no").unwrap();
        let mut roots = vec![root.clone()];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, base.join("link")).unwrap();
            roots.push(base.join("link"));
        }
        for root in roots {
            let cfg = serde_json::json!({ "path": root }).to_string();
            let source = LocalFolder::from_config(&cfg, chrono_tz::Europe::Zurich).unwrap();
            let items = source.fetch().await.unwrap().items.unwrap();
            let ids: Vec<_> = items.iter().map(|i| i.external_id.as_str()).collect();
            assert_eq!(ids, ["hello.md"], "{}", root.display());
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
