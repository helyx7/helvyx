//! Recurse a local folder and ingest its files.
//!
//! This is also the Obsidian adapter for now: point it at a vault and every
//! `.md` note becomes an item. A dedicated `obsidian` kind will later parse
//! frontmatter and wikilinks. Deadlines inside notes (« Échéances » table,
//! dated checkboxes) become tasks: see [`super::vault_tasks`].

use anyhow::{Context, Result, bail};
use chrono::Utc;
use chrono_tz::Tz;
use serde::Deserialize;
use std::path::PathBuf;
use walkdir::WalkDir;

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
        let now = Utc::now();
        for entry in WalkDir::new(root)
            .max_depth(6)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if path
                .components()
                .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
            {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .to_string();
            let size = entry.metadata().map_or(0, |m| m.len());
            if size > MAX_FILE_MB << 20 {
                let mb = size.div_ceil(1 << 20);
                skipped.push(format!("{rel} ({mb} Mo, {MAX_FILE_MB} Mo au plus)"));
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
                    continue;
                }
            };
            let text: Option<String> = if is_text(&mime) {
                Some(
                    String::from_utf8_lossy(&bytes)
                        .chars()
                        .take(200_000)
                        .collect(),
                )
            } else {
                None
            };
            if let Some(md) = text.as_deref().filter(|_| rel.ends_with(".md")) {
                out.extend(super::vault_tasks::items(
                    &rel,
                    md,
                    self.tz,
                    now,
                    self.cfg.category.as_deref(),
                ));
            }
            let mut item = IncomingItem::new(rel, "document", title);
            item.body_md = text;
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
            complete: true,
            keep: Vec::new(),
            unreadable: 0,
            skipped,
        })
    }
}

fn is_text(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.contains("csv")
        || mime.contains("markdown")
}
