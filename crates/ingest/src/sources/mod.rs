//! Source registry.
//!
//! To add a source kind:
//!   1. create `sources/<kind>.rs` implementing [`SourceFetcher`],
//!   2. declare it below with `mod <kind>;`,
//!   3. add its match arm in [`fetcher`],
//!   4. add one line to [`kinds`].
//!
//! See `docs/guides/ADDING-A-SOURCE.md` for the full walkthrough.

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use helvyx_core::lang::{plural, tr};
use helvyx_core::{config::Config, models::Source};

pub mod caldav;
pub mod caldav_discovery;
pub mod forge;
pub mod ics;
pub mod local;
pub mod obsidian_parse;
pub mod office_text;
pub mod pdf_text;
pub mod rss;
pub mod vault_tasks;
pub mod webdav;

pub use caldav::CalDav;
pub use ics::IcsFeed;
pub use local::LocalFolder;
pub use rss::RssFeed;
pub use webdav::WebDav;

/// One attachment discovered by a source.
#[derive(Debug, Clone, PartialEq)]
pub struct IncomingDoc {
    pub filename: String,
    pub mime: Option<String>,
    pub bytes: Vec<u8>,
}

/// Normalised unit of work handed to the sync engine.
///
/// Every source converts its own payload (mail, event, file, page…) into this.
/// The engine only knows about this shape, so a new source never touches the
/// database layer.
#[derive(Debug, Clone, PartialEq)]
pub struct IncomingItem {
    pub external_id: String,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub body_md: Option<String>,
    pub url: Option<String>,
    pub author: Option<String>,
    pub category: Option<String>,
    pub labels: Vec<String>,
    pub due_at: Option<DateTime<Utc>>,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub all_day: bool,
    /// The source marks the item as finished (a ticked checkbox).
    pub done: bool,
    pub location: Option<String>,
    pub event_uid: Option<String>,
    pub raw: Option<String>,
    pub docs: Vec<IncomingDoc>,
    /// Set for a task read in an Obsidian note only.
    pub vault: Option<vault_tasks::VaultTask>,
}

impl IncomingItem {
    pub fn new(
        external_id: impl Into<String>,
        kind: impl Into<String>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            external_id: external_id.into(),
            kind: kind.into(),
            title: title.into(),
            summary: None,
            body_md: None,
            url: None,
            author: None,
            category: None,
            labels: Vec::new(),
            due_at: None,
            start_at: None,
            end_at: None,
            all_day: false,
            done: false,
            location: None,
            event_uid: None,
            raw: None,
            docs: Vec::new(),
            vault: None,
        }
    }
}

/// Result of one fetch.
///
/// `items` is `None` when the server answered 304 Not Modified: the engine
/// then leaves the stored items alone. `etag` / `last_modified` are the
/// validators to send back next time. `complete` is false when part of the
/// feed could not be read: the engine then removes nothing, since a missing
/// entry is not proof that the event is gone.
#[derive(Debug, Clone, Default)]
pub struct Fetched {
    pub items: Option<Vec<IncomingItem>>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub complete: bool,
    /// Unreadable entries whose UID (or path) is known: what they made is protected from removal.
    pub keep: Vec<String>,
    /// Number of unreadable entries, shown to the user after the sync.
    pub unreadable: usize,
    /// Files that were not imported, each with its reason in French.
    pub skipped: Vec<String>,
    /// Why the reading stopped early, in one French sentence shown to the user.
    pub notice: Option<String>,
}

impl Fetched {
    /// The files left out, in one sentence; `None` when nothing was.
    pub fn skipped_note(&self) -> Option<String> {
        const SHOWN: usize = 5;
        let count = self.skipped.len();
        let names = self.skipped.iter().take(SHOWN).cloned().collect::<Vec<_>>();
        let more = match count.saturating_sub(SHOWN) {
            0 => String::new(),
            n => tr!(" and {n} more", " et {n} autre(s)"),
        };
        (count > 0).then(|| {
            tr!(
                "{}: {}{more}",
                "{} : {}{more}",
                plural(
                    count as i64,
                    "file not imported",
                    "files not imported",
                    "fichier(s) non importé(s)",
                    "fichier(s) non importé(s)"
                ),
                names.join(", ")
            )
        })
    }
}

/// Contract every source implements.
///
/// `kind()` must match the `kind` column stored in `sources` and the arm in
/// [`fetcher`]. `fetch()` is called from a background task: it must be
/// cancellation-safe and should respect HTTP timeouts.
#[async_trait::async_trait]
pub trait SourceFetcher: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn fetch(&self) -> Result<Fetched>;
    /// Lighter read for `POST /api/sources/test`: titles only, no file content.
    async fn probe(&self) -> Result<Fetched> {
        self.fetch().await
    }
}

/// Supported kinds, shown by `helvyx source kinds`.
pub fn kinds() -> [(&'static str, &'static str); 8] {
    [
        (
            "local",
            tr(
                "Local folder (Markdown, PDF, images…)",
                "Dossier local (Markdown, PDF, images…)",
            ),
        ),
        (
            "ics",
            tr(
                "iCalendar feed (Moodle, Outlook, any calendar)",
                "Flux iCalendar (Moodle, Outlook, tout agenda)",
            ),
        ),
        (
            "rss",
            tr(
                "RSS, Atom or JSON Feed (blog, news)",
                "Flux RSS, Atom ou JSON Feed (blog, actualités)",
            ),
        ),
        (
            "caldav",
            tr(
                "CalDAV calendar (Nextcloud, Fastmail, DavMail…)",
                "Agenda CalDAV (Nextcloud, Fastmail, DavMail…)",
            ),
        ),
        (
            "webdav",
            tr(
                "WebDAV folder (Markdown, text, PDF)",
                "Dossier WebDAV (Markdown, texte, PDF)",
            ),
        ),
        (
            "github",
            tr(
                "GitHub issues and pull requests assigned to you (read-only)",
                "Tickets et pull requests GitHub qui te sont assignés (lecture seule)",
            ),
        ),
        (
            "gitlab",
            tr(
                "GitLab issues and merge requests assigned to you (read-only)",
                "Tickets et merge requests GitLab qui te sont assignés (lecture seule)",
            ),
        ),
        (
            "graph",
            tr(
                "Microsoft Graph (Outlook, Teams, SharePoint) — not available yet",
                "Microsoft Graph (Outlook, Teams, SharePoint) — à venir",
            ),
        ),
    ]
}

/// Build a fetcher from the row stored in `sources`.
///
/// This is the only place that maps a stored `kind` string to an
/// implementation. Add new sources here.
pub fn fetcher(cfg: &Config, source: &Source) -> Result<Box<dyn SourceFetcher>> {
    let tz = cfg
        .calendar
        .timezone
        .parse()
        .unwrap_or(chrono_tz::Europe::Zurich);
    match source.kind.as_str() {
        "local" => Ok(Box::new(LocalFolder::from_config(&source.config, tz)?)),
        "ics" => Ok(Box::new(IcsFeed::from_config(
            &source.config,
            tz,
            cfg.sources.allow_private_ics,
            source.http_etag.clone(),
            source.http_last_modified.clone(),
        )?)),
        "rss" => Ok(Box::new(RssFeed::from_config(
            &source.config,
            cfg.sources.allow_private_ics,
            source.http_etag.clone(),
            source.http_last_modified.clone(),
        )?)),
        "caldav" => Ok(Box::new(CalDav::from_config(
            &crate::dav_secret::full_config(&cfg.paths.data_dir, source)?,
            tz,
            cfg.sources.allow_private_ics,
        )?)),
        "webdav" => Ok(Box::new(WebDav::from_config(
            &crate::dav_secret::full_config(&cfg.paths.data_dir, source)?,
            cfg.sources.allow_private_ics,
        )?)),
        kind @ ("github" | "gitlab") => Ok(Box::new(forge::Forge::from_config(
            kind,
            &crate::dav_secret::full_config(&cfg.paths.data_dir, source)?,
            tz,
            cfg.sources.allow_private_ics,
        )?)),
        other => bail!("source kind '{other}' is not implemented yet"),
    }
}
