use anyhow::Result;
use chrono::{DateTime, Utc};
use helvyx_core::lang::{plural, tr};
use helvyx_core::task::{TaskAction, TaskState, TaskStatus, transition};
use helvyx_core::{config::Config, models::Source, stamp::Stamp};
use helvyx_notify::Notifier;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::broadcast;

pub mod dav_secret;
pub mod manage;
pub mod reminders;
pub mod scheduler;
pub mod sources;

pub use reminders::{
    build_digest, dispatch_notifications, enqueue_daily_digest, enqueue_due_reminders, run_cycle,
    send_digest_now, send_now, test_notice,
};

pub use sources::{IncomingDoc, IncomingItem, SourceFetcher, fetcher, kinds};
use sources::{
    pdf_text,
    vault_tasks::{self, Known},
};

#[derive(Debug, Default, Clone)]
pub struct SyncOutcome {
    pub new: i64,
    pub updated: i64,
    pub skipped: i64,
    pub failed: i64,
    pub error: Option<String>,
    /// What the source holds but could not be imported; the sync itself went well.
    pub warning: Option<String>,
}

pub struct Engine {
    pub cfg: Arc<Config>,
    pub pool: PgPool,
    pub notifier: Notifier,
    pub tx: broadcast::Sender<String>,
    /// One sync at a time in this process: the scheduler, `sync_all` and
    /// the web routes all take it, so two runs never upsert concurrently.
    sync_lock: Arc<tokio::sync::Mutex<()>>,
    /// Last health report and when it was built (see [`Engine::health_report`]).
    health_cache: std::sync::Mutex<Option<(std::time::Instant, helvyx_core::health::Health)>>,
}

/// Readiness spawns tailscale and systemctl and runs database checks: the report
/// is reused for this long, by the dot, the pane and the alert loop.
const HEALTH_TTL: std::time::Duration = std::time::Duration::from_secs(60);

/// PDF files read at each sync, and the time after which no other one is started.
const MAX_PDF_READS: usize = 50;
const MAX_PDF_TIME: std::time::Duration = std::time::Duration::from_secs(10);
/// Readings of one content that were stopped, before it stays without text.
const MAX_PDF_TRIES: u32 = 3;

/// `items.raw` of a PDF: the reader and the content, and the number of stopped readings if there will be
/// another one. It ends with the hash: `drop_old_pdf_texts` reads it there.
fn pdf_state(stopped: Option<u32>, sha: &str) -> String {
    let tries = stopped.map(|n| format!("-try{n}")).unwrap_or_default();
    format!(r#"{{"pdf_text":"v{}{tries}:{sha}"}}"#, pdf_text::VERSION)
}

/// Proof that the caller holds the sync lock: the in-process mutex plus an
/// OS file lock on `<data_dir>/sync.lock`, so a separate `helvyx sync` and
/// the service never overlap. The OS releases the file lock if the process
/// dies, so there is no stale lock to clean up.
pub struct SyncGuard {
    _mutex: tokio::sync::OwnedMutexGuard<()>,
    _file: std::fs::File,
}

fn open_lock_file(data_dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(data_dir)?;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join("sync.lock"))
}

/// id, status, trashed_at, due_at, source_due_at.
type SourceTaskRow = (
    i64,
    TaskStatus,
    Option<Stamp>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);

impl Engine {
    pub fn new(
        cfg: Arc<Config>,
        pool: PgPool,
        notifier: Notifier,
        tx: broadcast::Sender<String>,
    ) -> Self {
        Self {
            cfg,
            pool,
            notifier,
            tx,
            sync_lock: Arc::new(tokio::sync::Mutex::new(())),
            health_cache: std::sync::Mutex::new(None),
        }
    }

    /// The health report, reused for [`HEALTH_TTL`] and dropped after each sync.
    pub async fn health_report(&self) -> helvyx_core::health::Health {
        self.cached_health(false).await
    }

    /// Build a fresh report now (ignoring the cache) and store it for the next callers.
    pub async fn health_report_refresh(&self) -> helvyx_core::health::Health {
        self.cached_health(true).await
    }

    async fn cached_health(&self, force: bool) -> helvyx_core::health::Health {
        if !force
            && let Some((at, report)) = self.health_cache.lock().ok().and_then(|c| c.clone())
            && at.elapsed() < HEALTH_TTL
        {
            return report;
        }
        let report = helvyx_core::health::report(&self.cfg, &self.pool, Utc::now()).await;
        if let Ok(mut cache) = self.health_cache.lock() {
            *cache = Some((std::time::Instant::now(), report.clone()));
        }
        report
    }

    /// True while a sync runs in this process.
    pub fn is_syncing(&self) -> bool {
        self.sync_lock.try_lock().is_err()
    }

    /// Take the sync lock without waiting (`None` = a sync is running here
    /// or in another process, or the lock file cannot be opened).
    pub fn try_lock_sync(&self) -> Option<SyncGuard> {
        let mutex = self.sync_lock.clone().try_lock_owned().ok()?;
        let file = match open_lock_file(&self.cfg.paths.data_dir) {
            Ok(f) => f,
            Err(e) => {
                tracing::error!("cannot open sync lock file: {e}");
                return None;
            }
        };
        match file.try_lock() {
            Ok(()) => Some(SyncGuard {
                _mutex: mutex,
                _file: file,
            }),
            Err(std::fs::TryLockError::WouldBlock) => None,
            Err(std::fs::TryLockError::Error(e)) => {
                tracing::error!("cannot lock sync lock file: {e}");
                None
            }
        }
    }

    /// Wait for the sync lock (in this process, then across processes).
    pub async fn lock_sync(&self) -> anyhow::Result<SyncGuard> {
        let mutex = self.sync_lock.clone().lock_owned().await;
        let data_dir = self.cfg.paths.data_dir.clone();
        let file = tokio::task::spawn_blocking(move || -> std::io::Result<std::fs::File> {
            let file = open_lock_file(&data_dir)?;
            file.lock()?;
            Ok(file)
        })
        .await??;
        Ok(SyncGuard {
            _mutex: mutex,
            _file: file,
        })
    }

    /// Sync one source, waiting for any running sync to finish first.
    pub async fn sync_source(&self, source: &Source) -> SyncOutcome {
        let guard = match self.lock_sync().await {
            Ok(g) => g,
            Err(e) => {
                tracing::error!("sync lock failed: {e}");
                return SyncOutcome {
                    error: Some(
                        tr(
                            "sync lock unavailable",
                            "verrou de synchronisation indisponible",
                        )
                        .into(),
                    ),
                    ..Default::default()
                };
            }
        };
        self.sync_sources_locked(&guard, std::slice::from_ref(source))
            .await
            .remove(0)
    }

    pub async fn sync_all(&self) -> Vec<(String, SyncOutcome)> {
        // Lock first: the source list must be read by the run that owns it.
        let guard = match self.lock_sync().await {
            Ok(g) => g,
            Err(e) => {
                tracing::error!("sync lock failed: {e}");
                return Vec::new();
            }
        };
        let sources = match sqlx::query_as::<_, Source>(
            "SELECT * FROM sources WHERE enabled = true ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await
        {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("cannot list sources: {e}");
                return Vec::new();
            }
        };
        let outcomes = self.sync_sources_locked(&guard, &sources).await;
        let out = sources.into_iter().map(|s| s.name).zip(outcomes).collect();
        match self.prune_sync_runs().await {
            Ok(0) => {}
            Ok(n) => tracing::info!(
                "{}",
                tr!(
                    "old syncs removed from the history: {n}",
                    "{n} ancienne(s) synchro(s) retirée(s) de l'historique"
                )
            ),
            Err(e) => tracing::warn!("sync history purge failed: {e}"),
        }
        let _ = self.tx.send("refresh".into());
        out
    }

    /// Delete the runs older than 90 days, except the last one of each source and status: the health
    /// report reads the last success, and the last error explains a source that stopped working.
    async fn prune_sync_runs(&self) -> Result<u64, sqlx::Error> {
        let r = sqlx::query(
            "DELETE FROM sync_runs WHERE started_at < now() - interval '90 days'
             AND id NOT IN (SELECT max(id) FROM sync_runs GROUP BY source_id, status)",
        )
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected())
    }

    /// Sync these sources while already holding the lock (see [`Engine::try_lock_sync`]): one outcome for
    /// each, in the same order. A finished sync changes the facts, so the cached health report is dropped.
    pub async fn sync_sources_locked(
        &self,
        guard: &SyncGuard,
        sources: &[Source],
    ) -> Vec<SyncOutcome> {
        let mut outcomes = Vec::with_capacity(sources.len());
        for source in sources {
            outcomes.push(self.sync_source_inner(guard, source).await);
        }
        // After every source: a slow file makes none of them wait.
        if sources.iter().any(|s| s.kind == "local") {
            self.read_pdf_texts(guard, MAX_PDF_READS).await;
        }
        self.forget_health();
        outcomes
    }

    fn forget_health(&self) {
        if let Ok(mut cache) = self.health_cache.lock() {
            *cache = None;
        }
    }

    /// Reads the PDF files of the local folders whose text is not known yet, for the search: a few at each
    /// sync, one at a time. `raw` remembers the result (see [`pdf_state`]). Hash and dates of the item stay: to
    /// the user nothing has changed.
    async fn read_pdf_texts(&self, _guard: &SyncGuard, most: usize) {
        if !pdf_text::installed() {
            return;
        }
        let waiting: Vec<(i64, String, String, Option<String>)> = match sqlx::query_as(
            "SELECT i.id, i.external_id, d.sha256, i.raw
             FROM items i
             JOIN sources s ON s.id = i.source_id AND s.kind = 'local' AND s.enabled
             JOIN documents d ON d.id = (SELECT max(id) FROM documents WHERE item_id = i.id)
             WHERE i.kind = 'document' AND i.status NOT IN ('trashed', 'purged')
               AND d.mime = 'application/pdf'
               AND i.raw IS DISTINCT FROM '{\"pdf_text\":\"v' || $1 || ':' || d.sha256 || '\"}'
             -- A file that was stopped waits behind the others: it can take all the time of a sync.
             ORDER BY (i.raw LIKE '{\"pdf_text\":\"v%-try%') IS TRUE, d.id DESC",
        )
        .bind(pdf_text::VERSION.to_string())
        .fetch_all(&self.pool)
        .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!("list of the PDF files to read: {e}");
                return;
            }
        };
        let start = std::time::Instant::now();
        let mut read = 0;
        for (id, name, sha, raw) in waiting {
            if read == most || start.elapsed() >= MAX_PDF_TIME {
                break;
            }
            let file = match std::fs::File::open(self.cfg.blobs_dir().join(&sha)) {
                Ok(file) => file,
                // The next sync writes it again if the folder still has it.
                Err(e) => {
                    tracing::warn!("no text read from {name}: {e}");
                    continue;
                }
            };
            read += 1;
            let mut state = pdf_state(None, &sha);
            let text = match pdf_text::read(file).await {
                pdf_text::Reading::Text(text) => Some(text),
                pdf_text::Reading::NoText(reason) => {
                    tracing::warn!("no text read from {name}: {reason}");
                    None
                }
                pdf_text::Reading::Stopped(reason) => {
                    let before = (1..MAX_PDF_TRIES)
                        .find(|n| raw.as_deref() == Some(&pdf_state(Some(*n), &sha)));
                    let tries = before.unwrap_or(0) + 1;
                    tracing::warn!("no text read from {name}: {reason} ({tries}/{MAX_PDF_TRIES})");
                    if tries < MAX_PDF_TRIES {
                        state = pdf_state(Some(tries), &sha);
                    }
                    None
                }
                pdf_text::Reading::Unavailable(reason) => {
                    tracing::warn!("PDF files are not read: {reason}");
                    return;
                }
            };
            if let Err(e) = self.save_pdf_text(id, &sha, &state, text).await {
                tracing::warn!("text of {name} not saved: {e}");
            }
        }
    }

    /// Only if the item still has the content that was read, and was not thrown away meanwhile.
    async fn save_pdf_text(
        &self,
        id: i64,
        sha: &str,
        state: &str,
        text: Option<String>,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        // Its own statement: one that waits for the row would then compare with the documents of before.
        sqlx::query("SELECT id FROM items WHERE id = $1 FOR UPDATE")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE items SET body_md = $1, raw = $2
             WHERE id = $4 AND status NOT IN ('trashed', 'purged')
               AND $3 = (SELECT sha256 FROM documents WHERE item_id = $4 ORDER BY id DESC LIMIT 1)",
        )
        .bind(text)
        .bind(state)
        .bind(sha)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    /// The text of the earlier content of a PDF goes as soon as the file has another one.
    async fn drop_old_pdf_texts(&self, source: &Source) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE items i SET body_md = NULL, raw = NULL
             WHERE i.source_id = $1 AND i.raw LIKE '{\"pdf_text\":%'
               AND right(i.raw, 66) IS DISTINCT FROM
                   (SELECT sha256 FROM documents WHERE item_id = i.id ORDER BY id DESC LIMIT 1) || '\"}'",
        )
        .bind(source.id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn sync_source_inner(&self, _guard: &SyncGuard, source: &Source) -> SyncOutcome {
        let run_id: i64 = sqlx::query_scalar(
            "INSERT INTO sync_runs (source_id, started_at, status)
             VALUES ($1, now(), 'running') RETURNING id",
        )
        .bind(source.id)
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0);

        let fetcher = match fetcher(&self.cfg, source) {
            Ok(f) => f,
            Err(e) => return self.fail(run_id, source, e.to_string()).await,
        };

        let fetched = match fetcher.fetch().await {
            Ok(f) => f,
            Err(e) => return self.fail(run_id, source, e.to_string()).await,
        };

        // 304 Not Modified: the stored items are still the feed. Nothing is
        // upserted and nothing is removed, so an unchanged feed never deletes events.
        let mut outcome = SyncOutcome::default();
        for file in &fetched.skipped {
            tracing::warn!(
                "{}",
                tr!(
                    "{}: file not imported: {file}",
                    "{} : fichier non importé : {file}",
                    source.name
                )
            );
        }
        outcome.warning = (fetched.unreadable > 0)
            .then(|| {
                plural(
                    fetched.unreadable as i64,
                    "unreadable event in the feed",
                    "unreadable events in the feed",
                    "événement(s) illisible(s) dans le flux",
                    "événement(s) illisible(s) dans le flux",
                )
            })
            .or_else(|| fetched.skipped_note())
            .or_else(|| fetched.notice.clone());
        let refreshed = fetched.items.is_some();
        if let Some(mut items) = fetched.items {
            if source.kind == "local" {
                let read_all = fetched.complete;
                match self
                    .follow_vault(source, &mut items, &fetched.keep, read_all)
                    .await
                {
                    Ok(0) => {}
                    Ok(n) => {
                        tracing::info!(
                            "{}",
                            tr!(
                                "{}: tasks missing from their note: {n}",
                                "{}: {n} tâche(s) absente(s) de leur note",
                                source.name
                            )
                        )
                    }
                    // Without this step every edited line would make a second task.
                    Err(e) => {
                        items.retain(|i| i.vault.is_none());
                        outcome.failed += 1;
                        tracing::warn!(
                            "{}",
                            tr!(
                                "{}: tasks of the notes not read: {e}",
                                "{}: tâches des notes non lues : {e}",
                                source.name
                            )
                        );
                    }
                }
            }
            // An ICS feed or a CalDAV answer is a full snapshot: remember what it still contains,
            // and what it could not read (those events are not vanished).
            let seen: Vec<String> = if matches!(source.kind.as_str(), "ics" | "caldav") {
                items
                    .iter()
                    .map(|i| i.external_id.clone())
                    .chain(fetched.keep.iter().cloned())
                    // As stored (`strip_nul`): PostgreSQL would refuse the whole list.
                    .map(|id| id.replace('\0', ""))
                    .collect()
            } else {
                Vec::new()
            };
            if matches!(source.kind.as_str(), "github" | "gitlab") {
                match self.without_old_tickets(source, items).await {
                    Ok(kept) => items = kept,
                    Err(e) => return self.fail(run_id, source, e.to_string()).await,
                }
            }
            for item in items {
                match self.upsert(source, item).await {
                    Ok((created, changed, _title, _due)) => {
                        if created {
                            outcome.new += 1;
                        } else if changed {
                            outcome.updated += 1;
                        } else {
                            outcome.skipped += 1;
                        }
                    }
                    Err(e) => {
                        outcome.failed += 1;
                        tracing::warn!("item failed: {e}");
                    }
                }
            }

            if source.kind == "local"
                && let Err(e) = self.drop_old_pdf_texts(source).await
            {
                outcome.failed += 1;
                tracing::warn!("old texts of PDF files not removed: {e}");
            }

            let mut removal_ok = true;
            if !fetched.complete {
                tracing::warn!(
                    "{}",
                    tr!(
                        "{}: part of the feed is unreadable, no event removed",
                        "{}: flux partiellement illisible, aucun événement retiré",
                        source.name
                    )
                );
            } else if !seen.is_empty() {
                match self.remove_vanished_events(source, &seen).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!(
                        "{}",
                        tr!(
                            "{}: events removed from the feed: {n}",
                            "{}: {n} événement(s) retiré(s) du flux",
                            source.name
                        )
                    ),
                    Err(e) => {
                        removal_ok = false;
                        tracing::warn!(
                            "{}",
                            tr!(
                                "{}: cleaning up removed events: {e}",
                                "{}: nettoyage des événements retirés : {e}",
                                source.name
                            )
                        );
                    }
                }
            }

            // Validators only once the items are stored: after a partial failure
            // the next fetch must not be a 304 that skips the missed items.
            // Same for a failed removal: left unretried, the next 304 would skip it.
            if outcome.failed == 0 && removal_ok && fetched.complete {
                let _ = sqlx::query(
                    "UPDATE sources SET http_etag = $1, http_last_modified = $2 WHERE id = $3",
                )
                .bind(&fetched.etag)
                .bind(&fetched.last_modified)
                .bind(source.id)
                .execute(&self.pool)
                .await;
            }
        }

        if run_id != 0 {
            let _ = sqlx::query(
                "UPDATE sync_runs SET finished_at = now(),
                 status = 'ok', items_new = $1, items_updated = $2 WHERE id = $3",
            )
            .bind(outcome.new)
            .bind(outcome.updated)
            .bind(run_id)
            .execute(&self.pool)
            .await;

            // Only a full read (200) renews the notice; a 304 keeps the one from the last full read.
            let _ = sqlx::query(
                "UPDATE sources SET last_sync_at = now(), last_status = 'ok', last_error = NULL,
                 unreadable_note = CASE WHEN $1 THEN $2 ELSE unreadable_note END
                 WHERE id = $3",
            )
            .bind(refreshed)
            .bind(&outcome.warning)
            .bind(source.id)
            .execute(&self.pool)
            .await;
        }

        match reminders::run_cycle(&self.pool, &self.notifier, &self.cfg.server.base_url).await {
            Ok((sent, failed)) if sent + failed > 0 => {
                tracing::info!(
                    "{}",
                    tr!(
                        "notifications: {sent} sent, {failed} failed",
                        "notifications: {sent} envoyée(s), {failed} échec(s)"
                    )
                );
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("dispatch notifications failed: {e}"),
        }
        outcome
    }

    /// Tickets already closed when Helvyx first sees them are left out: years of them would
    /// fill the inbox.
    async fn without_old_tickets(
        &self,
        source: &Source,
        mut items: Vec<IncomingItem>,
    ) -> Result<Vec<IncomingItem>> {
        let known: std::collections::HashSet<String> =
            sqlx::query_scalar("SELECT external_id FROM items WHERE source_id = $1")
                .bind(source.id)
                .fetch_all(&self.pool)
                .await?
                .into_iter()
                .collect();
        items.retain(|item| !item.done || known.contains(&item.external_id));
        Ok(items)
    }

    /// Delete events of `source` the feed no longer lists (deleted or cancelled
    /// upstream). Future events only: feeds such as Moodle drop past events on
    /// their own, and those must stay in the agenda, recurring ones included. Events the user
    /// trashed, archived, hid or wrote a note on are left alone, and so are
    /// events a task or a note points to, or with an attached document. Never called with an empty feed.
    async fn remove_vanished_events(&self, source: &Source, seen: &[String]) -> Result<u64> {
        // Lock, then decide: a DELETE that waits for a row does not read the other tables
        // again, so it would miss the task or note just saved. The second statement sees it.
        let mut tx = self.pool.begin().await?;
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT i.id FROM items i JOIN events e ON e.item_id = i.id
             WHERE i.source_id = $1 AND i.kind = 'event' AND i.external_id <> ALL($2)
             AND e.start_at > now()
             ORDER BY i.id, e.id FOR UPDATE",
        )
        .bind(source.id)
        .bind(seen)
        .fetch_all(&mut *tx)
        .await?;
        // Another source may hold the same event: read it in full next time, a 304 would hide it.
        sqlx::query(
            "UPDATE sources SET http_etag = NULL, http_last_modified = NULL
             WHERE id <> $2 AND id IN (
                 SELECT other.source_id FROM items other
                 JOIN items mine ON mine.external_id = other.external_id
                 WHERE mine.id = ANY($1) AND other.kind = 'event')",
        )
        .bind(&ids)
        .bind(source.id)
        .execute(&mut *tx)
        .await?;
        let r = sqlx::query(
            "DELETE FROM items WHERE id = ANY($1)
             AND id IN (SELECT item_id FROM events
                        WHERE start_at > now()
                        AND trashed_at IS NULL AND NOT archived AND NOT purged AND NOT hidden
                        AND coalesce(note, '') = '')
             AND NOT EXISTS (SELECT 1 FROM tasks t WHERE t.item_id = items.id)
             AND NOT EXISTS (SELECT 1 FROM notes n WHERE n.item_id = items.id)
             AND NOT EXISTS (SELECT 1 FROM notes n JOIN events e ON e.id = n.event_id WHERE e.item_id = items.id)
             AND NOT EXISTS (SELECT 1 FROM event_documents l JOIN events e ON e.id = l.event_id WHERE e.item_id = items.id)
             AND NOT EXISTS (SELECT 1 FROM tasks t JOIN events e ON e.id = t.event_id WHERE e.item_id = items.id)",
        )
        .bind(&ids)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(r.rows_affected())
    }

    /// Before the tasks of Obsidian notes are written: a task follows its line when the line
    /// is edited or moved, and a task whose line is gone is marked, never removed. The user
    /// decides: `source_missing_since` is set and its item comes back to the inbox.
    /// `keep` are the notes that could not be read; with `read_all` false nothing is marked.
    /// Returns the number of tasks marked now.
    async fn follow_vault(
        &self,
        source: &Source,
        items: &mut Vec<IncomingItem>,
        keep: &[String],
        read_all: bool,
    ) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        type Row = (
            i64,
            String,
            String,
            Option<String>,
            Option<DateTime<Utc>>,
            bool,
            bool,
            bool,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT i.id, i.external_id, i.title, i.raw, i.due_at,
                    EXISTS (SELECT 1 FROM tasks t WHERE t.item_id = i.id AND t.origin = 'source'
                            AND t.status IN ('open', 'late') AND t.trashed_at IS NULL AND NOT t.purged),
                    EXISTS (SELECT 1 FROM tasks t WHERE t.item_id = i.id AND t.origin = 'source'
                            AND t.status IN ('done', 'dismissed')),
                    EXISTS (SELECT 1 FROM tasks t WHERE t.item_id = i.id
                            AND t.source_missing_since IS NOT NULL)
             FROM items i WHERE i.source_id = $1 AND i.kind = 'task' ORDER BY i.id FOR UPDATE",
        )
        .bind(source.id)
        .fetch_all(&mut *tx)
        .await?;
        // An empty folder is an unmounted disk, not a vault without notes.
        let read_all = read_all && !items.is_empty();
        let mut notes: HashSet<String> = items
            .iter()
            .filter(|i| i.kind == "document")
            .map(|i| i.external_id.clone())
            .chain(keep.iter().cloned())
            .collect();
        if !read_all {
            // A note that was not seen may still be there: none counts as moved.
            notes.extend(
                rows.iter()
                    .map(|(_, id, ..)| vault_tasks::note_of(id).to_string()),
            );
        }
        let known: Vec<Known> = rows
            .into_iter()
            .map(
                |(item_id, external_id, title, raw, due_at, active, ended, missing)| Known {
                    item_id,
                    external_id,
                    title,
                    raw,
                    due_at,
                    active,
                    ended,
                    missing,
                },
            )
            // The lines of an unread note are unknown: its tasks take no part.
            .filter(|k| {
                !keep
                    .iter()
                    .any(|note| note == vault_tasks::note_of(&k.external_id))
            })
            .collect();
        let lines: Vec<IncomingItem> = items.extract_if(.., |i| i.vault.is_some()).collect();
        let plan = vault_tasks::reconcile(&known, &lines, &notes);

        // Two steps: a new id may still belong to a row that is about to leave it.
        for (id, _) in &plan.renamed {
            sqlx::query("UPDATE items SET external_id = 'renaming:' || id WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        for (id, name) in &plan.renamed {
            sqlx::query("UPDATE items SET external_id = $1 WHERE id = $2")
                .bind(name)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        let present: Vec<i64> = known
            .iter()
            .map(|k| k.item_id)
            .filter(|id| !plan.gone.contains(id))
            .collect();
        sqlx::query(
            "UPDATE tasks SET source_missing_since = NULL
             WHERE item_id = ANY($1) AND source_missing_since IS NOT NULL",
        )
        .bind(&present)
        .execute(&mut *tx)
        .await?;
        let mut marked: Vec<i64> = Vec::new();
        if read_all {
            marked = sqlx::query_scalar(
                "UPDATE tasks SET source_missing_since = now()
                 WHERE item_id = ANY($1) AND origin = 'source' AND source_missing_since IS NULL
                   AND status IN ('open', 'late') AND trashed_at IS NULL AND NOT purged
                 RETURNING item_id",
            )
            .bind(&plan.gone)
            .fetch_all(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE items SET status = 'new', read_at = NULL, decided_at = NULL
                 WHERE id = ANY($1) AND status IN ('read', 'sorted', 'archived')",
            )
            .bind(&marked)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;

        let stored: HashSet<&str> = known
            .iter()
            .filter(|k| present.contains(&k.item_id))
            .map(|k| k.external_id.as_str())
            .chain(plan.renamed.iter().map(|(_, name)| name.as_str()))
            .collect();
        items.extend(lines.into_iter().filter(|line| {
            stored.contains(line.external_id.as_str())
                || !line.vault.as_ref().is_some_and(|v| v.only_known)
        }));
        Ok(marked.len() as u64)
    }

    async fn fail(&self, run_id: i64, source: &Source, error: String) -> SyncOutcome {
        // Error texts may quote a feed URL (and its token): mask before
        // logging or storing.
        let error = manage::mask_urls(&error);
        tracing::error!("sync {} failed: {error}", source.name);
        if run_id != 0 {
            let _ = sqlx::query(
                "UPDATE sync_runs SET finished_at = now(),
                 status = 'error', error = $1 WHERE id = $2",
            )
            .bind(&error)
            .bind(run_id)
            .execute(&self.pool)
            .await;
        }
        let _ = sqlx::query(
            "UPDATE sources SET last_sync_at = now(),
             last_status = 'error', last_error = $1 WHERE id = $2",
        )
        .bind(&error)
        .bind(source.id)
        .execute(&self.pool)
        .await;
        SyncOutcome {
            error: Some(error),
            ..Default::default()
        }
    }

    async fn upsert(
        &self,
        source: &Source,
        mut item: IncomingItem,
    ) -> Result<(bool, bool, String, Option<DateTime<Utc>>)> {
        strip_nul(&mut item);
        let hash = content_hash(&item);
        type Stored = (i64, Option<String>, Option<String>, Option<String>, String);
        let existing: Option<Stored> = sqlx::query_as(
            "SELECT id, content_hash, raw,
                    COALESCE((SELECT t.category FROM tasks t WHERE t.item_id = items.id
                              ORDER BY t.managed_by_source DESC, t.id LIMIT 1), category),
                    labels
             FROM items
             WHERE source_id = $1 AND md5(external_id) = md5($2) AND external_id = $2",
        )
        .bind(source.id)
        .bind(&item.external_id)
        .fetch_optional(&self.pool)
        .await?;
        let category = match (&item.category, &existing) {
            (Some(c), _) => Some(c.clone()),
            // A task of a note keeps the category it has. The item may still hold an older one: a new category
            // of the source reaches the tasks at once, the item only when its text changes.
            (None, Some((_, _, _, Some(stored), _))) if item.vault.is_some() => {
                Some(stored.clone())
            }
            (None, _) if item.vault.is_some() => Some(self.vault_category().await?),
            (None, _) => {
                self.classify(&item.title, item.body_md.as_deref(), item.author.as_deref())
                    .await
            }
        };
        // So does its label « échéance » or "due".
        if let (Some(_), Some((.., stored))) = (&item.vault, &existing) {
            let stored: Vec<String> = serde_json::from_str(stored).unwrap_or_default();
            let words = vault_tasks::in_both(vault_tasks::due_label);
            if let Some(kept) = stored.iter().find(|l| words.contains(&l.as_str())) {
                for label in &mut item.labels {
                    if words.contains(&label.as_str()) {
                        label.clone_from(kept);
                    }
                }
            }
        }
        let labels = serde_json::to_string(&item.labels).unwrap_or_else(|_| "[]".into());

        // Was the line already ticked (or the ticket closed) at the last sync? Then a task reopened in Helvyx stays open,
        // whatever else changes on it.
        let was_done = existing.as_ref().is_some_and(|(_, old_hash, raw, ..)| {
            match raw
                .as_deref()
                .map(serde_json::from_str::<serde_json::Value>)
            {
                Some(raw) => raw.is_ok_and(|raw| raw["done"] == true),
                // Stored by 0.3.3.1 or older: the hash of the same line, as it was read then.
                None => item.vault.as_ref().is_some_and(|vault| {
                    let before = IncomingItem {
                        title: vault.before.0.clone(),
                        body_md: Some(vault.before.1.clone()),
                        raw: None,
                        ..item.clone()
                    };
                    item.done && *old_hash == Some(content_hash(&before))
                }),
            }
        });
        let (id, created, changed) = if let Some((id, old_hash, ..)) = existing {
            let changed = old_hash.as_deref() != Some(hash.as_str());
            if changed {
                sqlx::query(
                    "UPDATE items SET title = $1, summary = $2, body_md = $3, url = $4, author = $5,
                     category = $6, labels = $7, due_at = $8, start_at = $9, end_at = $10, content_hash = $11,
                     raw = $12, fetched_at = now(),
                     updated_at = now() WHERE id = $13",
                )
                .bind(&item.title)
                .bind(&item.summary)
                .bind(&item.body_md)
                .bind(&item.url)
                .bind(&item.author)
                .bind(&category)
                .bind(&labels)
                .bind(item.due_at)
                .bind(item.start_at)
                .bind(item.end_at)
                .bind(&hash)
                .bind(&item.raw)
                .bind(id)
                .execute(&self.pool)
                .await?;
            }
            (id, false, changed)
        } else {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO items (source_id, external_id, kind, title, summary, body_md, url, author,
                 category, labels, due_at, start_at, end_at, content_hash, raw)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING id",
            )
            .bind(source.id)
            .bind(&item.external_id)
            .bind(&item.kind)
            .bind(&item.title)
            .bind(&item.summary)
            .bind(&item.body_md)
            .bind(&item.url)
            .bind(&item.author)
            .bind(&category)
            .bind(&labels)
            .bind(item.due_at)
            .bind(item.start_at)
            .bind(item.end_at)
            .bind(&hash)
            .bind(&item.raw)
            .fetch_one(&self.pool)
            .await?;
            (id, true, true)
        };

        for doc in item.docs {
            self.store_document(id, doc).await?;
        }

        if let Some(uid) = &item.event_uid
            && let Some(start_at) = item.start_at
        {
            // The ICS source carries RRULE and EXDATE in `raw` (sources never touch SQL).
            let raw: Option<serde_json::Value> = item
                .raw
                .as_deref()
                .and_then(|r| serde_json::from_str(r).ok());
            let rrule = raw
                .as_ref()
                .and_then(|v| v["rrule"].as_str().map(String::from));
            let rrule_tz = raw.as_ref().and_then(|v| v["rrule_tz"].as_str());
            let has_rdate = raw.as_ref().is_some_and(|v| v["has_rdate"] == true);
            let dates = |key: &str| {
                raw.as_ref()
                    .and_then(|v| v[key].as_array().filter(|a| !a.is_empty()))
                    .map(|a| serde_json::Value::Array(a.clone()).to_string())
            };
            let (rdates, exdates) = (dates("rdates"), dates("exdates"));
            // One transaction: a crash cannot leave the new dates with a reminder at the old hour.
            let mut tx = self.pool.begin().await?;
            let before: Option<EventDates> = sqlx::query_as(
                "SELECT start_at, rrule, rrule_tz, rdates, exdates FROM events
                 WHERE md5(uid) = md5($1) AND uid = $1 FOR NO KEY UPDATE",
            )
            .bind(uid)
            .fetch_optional(&mut *tx)
            .await?;
            let existed = before.is_some();
            // No row when another source keeps the event.
            let written: Option<i64> = sqlx::query_scalar(
                "INSERT INTO events
                 (item_id, uid, title, description, start_at, end_at, all_day, location, category, labels, rrule, exdates, rrule_tz, has_rdate, rdates)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $14, $15, $16)
                 ON CONFLICT(md5(uid)) DO UPDATE SET item_id = excluded.item_id, title = excluded.title,
                 description = excluded.description, start_at = excluded.start_at,
                 end_at = excluded.end_at, all_day = excluded.all_day, location = excluded.location,
                 category = excluded.category, labels = excluded.labels, rrule = excluded.rrule,
                 exdates = excluded.exdates, rrule_tz = excluded.rrule_tz,
                 has_rdate = excluded.has_rdate, rdates = excluded.rdates
                 -- The first source keeps the event until it is switched off or removed; a manual one
                 -- (no item) is never overwritten.
                 WHERE events.item_id = excluded.item_id
                    OR ($13 AND EXISTS (SELECT 1 FROM items i JOIN sources s ON s.id = i.source_id
                                        WHERE i.id = events.item_id AND s.enabled = false))
                 RETURNING id",
            )
            .bind(id)
            .bind(uid)
            .bind(&item.title)
            .bind(&item.body_md)
            .bind(start_at)
            .bind(item.end_at)
            .bind(item.all_day)
            .bind(&item.location)
            .bind(&category)
            .bind(&labels)
            .bind(&rrule)
            .bind(&exdates)
            .bind(source.enabled)
            .bind(rrule_tz)
            .bind(has_rdate)
            .bind(&rdates)
            .fetch_optional(&mut *tx)
            .await?;
            if let (Some(event_id), Some((old_start, old_rrule, old_tz, old_rdates, old_exdates))) =
                (written, before)
                && (old_start != start_at
                    || old_rrule != rrule
                    || old_tz.as_deref() != rrule_tz
                    || old_rdates != rdates
                    || deleted_dates(old_exdates.as_deref()) != deleted_dates(exdates.as_deref()))
            {
                reminders::cancel_event_reminders(&mut *tx, event_id).await?;
            }
            tx.commit().await?;

            // First import of an all-day event or series: today's occurrence may have
            // its 07:00 push already passed (#17, #42).
            if !existed && item.all_day {
                let now = Utc::now();
                let occurrences = reminders::todays_all_day_occurrences(
                    self.notifier.timezone(),
                    start_at,
                    helvyx_core::recurrence::Stored {
                        rrule: rrule.as_deref(),
                        rrule_tz,
                        rdates: rdates.as_deref(),
                        exdates: exdates.as_deref(),
                    },
                    now,
                );
                if !occurrences.is_empty() {
                    let (event_id,): (i64,) = sqlx::query_as(
                        "SELECT id FROM events WHERE md5(uid) = md5($1) AND uid = $1",
                    )
                    .bind(uid)
                    .fetch_one(&self.pool)
                    .await?;
                    for occ in occurrences {
                        reminders::skip_missed_all_day_reminder(
                            &self.pool,
                            &self.notifier,
                            Some(id),
                            event_id,
                            occ,
                            None,
                            now,
                        )
                        .await?;
                    }
                }
            }
        }

        if item.kind != "event" {
            let mut new_task = false;
            if let Some(due_at) = item.due_at {
                // The item's row is held: the inbox can create its task at the same moment.
                let mut tx = self.pool.begin().await?;
                sqlx::query("SELECT 1 FROM items WHERE id = $1 FOR UPDATE")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                let created_task: Option<i64> = sqlx::query_scalar(
                    "INSERT INTO tasks
                     (item_id, title, due_at, source_due_at, due_all_day, category, labels, managed_by_source)
                     SELECT $1, $2, $3, $4, $5, $6, $7, true
                     WHERE NOT EXISTS (SELECT 1 FROM tasks WHERE item_id = $8) RETURNING id",
                )
                .bind(id)
                .bind(&item.title)
                .bind(due_at)
                .bind(due_at)
                .bind(item.all_day)
                .bind(&category)
                .bind(&labels)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
                tx.commit().await?;
                new_task = created_task.is_some();
                // First import: deadlines already past must not push "en retard" (#17).
                if let Some(task_id) = created_task {
                    reminders::skip_new_task_reminders(
                        &self.pool,
                        &self.notifier,
                        Some(id),
                        task_id,
                        due_at,
                        item.all_day,
                        Utc::now(),
                    )
                    .await?;
                }

                self.follow_source_due(id, Some(due_at), item.all_day)
                    .await?;
                // Title, category and labels follow the source until the user
                // edits the task (managed_by_source = false). The date has its own owner (#81).
                sqlx::query(
                    "UPDATE tasks SET title = $1, category = $2, labels = $3
                     WHERE item_id = $4 AND managed_by_source AND status = 'open'
                       AND (title IS DISTINCT FROM $5 OR category IS DISTINCT FROM $6
                            OR labels IS DISTINCT FROM $7)",
                )
                .bind(&item.title)
                .bind(&category)
                .bind(&labels)
                .bind(id)
                .bind(&item.title)
                .bind(&category)
                .bind(&labels)
                .execute(&self.pool)
                .await?;
                if let Some(vault) = &item.vault {
                    sqlx::query(
                        "UPDATE tasks SET priority = $1, scheduled_date = $2, start_date = $3
                         WHERE item_id = $4 AND managed_by_source AND status = 'open'
                           AND (priority IS DISTINCT FROM $1 OR scheduled_date IS DISTINCT FROM $2
                                OR start_date IS DISTINCT FROM $3)",
                    )
                    .bind(vault.priority)
                    .bind(vault.scheduled)
                    .bind(vault.start)
                    .bind(id)
                    .execute(&self.pool)
                    .await?;
                }
            } else {
                // A source may remove a deadline; don't leave a stale due date.
                self.follow_source_due(id, None, false).await?;
            }
            // A closed ticket or a ticked line (`- [x]`) finishes the task it made, dated or not, a cancelled one (`- [-]`)
            // retires it. Only when the item changed (or is new), so a task reopened in
            // Helvyx stays open.
            let ended = match &item.vault {
                Some(vault) if vault.cancelled => Some(TaskAction::Dismiss),
                _ if item.done && (!was_done || new_task) => Some(TaskAction::CompleteFromSource),
                _ => None,
            };
            let open_task: Option<(i64, TaskStatus, Option<Stamp>, Option<Stamp>)> =
                sqlx::query_as(
                    "SELECT id, status, trashed_at, due_at FROM tasks
                     WHERE item_id = $1 AND managed_by_source AND status IN ('open', 'late')
                     LIMIT 1",
                )
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
            if let (true, Some(action), Some((task_id, status, trashed_at, due_at))) =
                (changed, ended, open_task)
                && let Ok(status) = transition(
                    &TaskState::new(status, trashed_at, due_at),
                    action,
                    Utc::now(),
                )
            {
                reminders::drop_unsent(&self.pool, &format!("task:{task_id}:")).await?;
                sqlx::query(
                    "UPDATE tasks SET status = $1,
                     done_at = CASE WHEN $1 = 'done' THEN now() END,
                     dismissed_at = CASE WHEN $1 = 'dismissed' THEN now() END,
                     updated_at = now()
                     WHERE id = $2 AND managed_by_source AND status IN ('open', 'late')",
                )
                .bind(status)
                .bind(task_id)
                .execute(&self.pool)
                .await?;
            }
            // A closed ticket without a date leaves the inbox.
            if changed && item.done && item.due_at.is_none() && item.vault.is_none() {
                sqlx::query(
                    "UPDATE items SET status = 'archived', decided_at = now(), updated_at = now()
                     WHERE id = $1 AND status IN ('new', 'read')",
                )
                .bind(id)
                .execute(&self.pool)
                .await?;
            }
        }

        Ok((created, changed, item.title, item.due_at))
    }

    /// Which date wins (#81, ADR in `docs/decisions/DECISIONS.md`). The source owns
    /// the due date until the user changes it: `due_at` equal to `source_due_at`
    /// (same instant) means never changed. Editing the title, priority, category or
    /// labels, or a snooze, does not take the date. A new source date is applied,
    /// and moves a kept-late task back to `open` when it is in the future. A date
    /// the user owns is kept; the new source date is stored and the item comes
    /// back to the inbox, so the change is not silent.
    async fn follow_source_due(
        &self,
        item_id: i64,
        new_due: Option<DateTime<Utc>>,
        all_day: bool,
    ) -> Result<()> {
        // Locked: a date the user sets meanwhile must not be read as untouched.
        // The item first, like the removal of a source, which goes from the item to its task.
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT 1 FROM items WHERE id = $1 FOR UPDATE")
            .bind(item_id)
            .execute(&mut *tx)
            .await?;
        let task: Option<SourceTaskRow> = sqlx::query_as(
            "SELECT id, status, trashed_at, due_at, source_due_at FROM tasks
                 WHERE item_id = $1 AND origin = 'source' AND NOT purged LIMIT 1 FOR UPDATE",
        )
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((task_id, status, trashed_at, due_at, source_due)) = task else {
            return Ok(());
        };
        if source_due == new_due {
            return Ok(());
        }
        if due_at != source_due {
            sqlx::query("UPDATE tasks SET source_due_at = $1 WHERE id = $2")
                .bind(new_due)
                .bind(task_id)
                .execute(&mut *tx)
                .await?;
            if due_at != new_due {
                sqlx::query(
                    "UPDATE items SET status = 'new', read_at = NULL, decided_at = NULL
                     WHERE id = $1 AND status IN ('read', 'sorted', 'archived')",
                )
                .bind(item_id)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            return Ok(());
        }
        let state = TaskState::new(status, trashed_at, new_due.map(Into::into));
        // Done or dismissed: the date follows, the status does not move.
        let status = transition(&state, TaskAction::SourceDueChange, Utc::now()).unwrap_or(status);
        // Only the keys that start with a date (`AAAA-`), not a « Me rappeler » already queued (`remind:`):
        // `drop_outdated` gives that one back to the task.
        reminders::drop_unsent(&mut *tx, &format!("task:{task_id}:____-")).await?;
        sqlx::query(
            // The title too, by the rule of `upsert`: a push never shows the new date with the old title.
            "UPDATE tasks SET due_at = $1, source_due_at = $2, due_all_day = $3, status = $4,
             title = CASE WHEN $1 IS NOT NULL AND managed_by_source AND $4 = 'open'
                          THEN (SELECT title FROM items WHERE items.id = tasks.item_id) ELSE title END,
             updated_at = now() WHERE id = $5",
        )
        .bind(new_due)
        .bind(new_due)
        .bind(all_day && new_due.is_some())
        .bind(status)
        .bind(task_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn store_document(&self, item_id: i64, doc: IncomingDoc) -> Result<()> {
        let mut hasher = Sha256::new();
        hasher.update(&doc.bytes);
        let sha = hex::encode(hasher.finalize());
        let path = self.cfg.blobs_dir().join(&sha);
        if !path.exists() {
            tokio::fs::write(&path, &doc.bytes).await?;
        }
        // The last row of an item is its current content. A file put back to an earlier content gets a new last
        // row; the earlier one keeps its links and annotations.
        // shortcut: one document per item, compare per file name once a source gives several.
        let current: Option<String> = sqlx::query_scalar(
            "SELECT sha256 FROM documents WHERE item_id = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(item_id)
        .fetch_optional(&self.pool)
        .await?;
        if current.as_deref() != Some(sha.as_str()) {
            sqlx::query(
                "INSERT INTO documents (item_id, title, path, mime, sha256, size)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(item_id)
            .bind(&doc.filename)
            .bind(format!("blobs/{sha}"))
            .bind(&doc.mime)
            .bind(&sha)
            .bind(doc.bytes.len() as i64)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Category of a new task of a note: « École » or "School", the one the hub already uses. Its tasks
    /// say it before its list of categories, and the language of the server decides last.
    async fn vault_category(&self) -> Result<String> {
        let used: Option<String> = sqlx::query_scalar(
            "SELECT name FROM (SELECT category AS name, 0 AS rank FROM tasks WHERE NOT purged
                               UNION ALL SELECT name, 1 FROM categories) AS used
             WHERE name = ANY($1) ORDER BY rank, name <> $2 LIMIT 1",
        )
        .bind(&vault_tasks::in_both(vault_tasks::default_category)[..])
        .bind(vault_tasks::default_category())
        .fetch_optional(&self.pool)
        .await?;
        Ok(used.unwrap_or_else(|| vault_tasks::default_category().into()))
    }

    async fn classify(
        &self,
        title: &str,
        body: Option<&str>,
        author: Option<&str>,
    ) -> Option<String> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT name, rules FROM categories")
            .fetch_all(&self.pool)
            .await
            .ok()?;
        let haystack = format!(
            "{} {} {}",
            title.to_lowercase(),
            body.unwrap_or("").to_lowercase(),
            author.unwrap_or("").to_lowercase()
        );
        for (name, rules) in rows {
            let Ok(list) = serde_json::from_str::<Vec<String>>(&rules) else {
                continue;
            };
            if list
                .iter()
                .any(|k| !k.is_empty() && haystack.contains(&k.to_lowercase()))
            {
                return Some(name);
            }
        }
        None
    }
}

fn content_hash(item: &IncomingItem) -> String {
    let mut h = Sha256::new();
    h.update(item.title.as_bytes());
    h.update(item.summary.as_deref().unwrap_or("").as_bytes());
    h.update(item.body_md.as_deref().unwrap_or("").as_bytes());
    h.update(
        item.due_at
            .map(|d| d.to_rfc3339())
            .unwrap_or_default()
            .as_bytes(),
    );
    h.update(
        item.start_at
            .map(|d| d.to_rfc3339())
            .unwrap_or_default()
            .as_bytes(),
    );
    // Only a ticked item hashes differently: existing items keep their hash.
    if item.done {
        h.update(b"done");
    }
    // The line of an Obsidian task as written, the properties of a note. The `raw` of an
    // event is not counted: every stored event would look changed.
    if let Some(raw) = item.raw.as_deref().filter(|_| item.kind != "event") {
        h.update(raw.as_bytes());
    }
    hex::encode(h.finalize())
}

pub fn default_lead_days(cfg: &Config) -> Vec<i64> {
    helvyx_core::config::parse_lead_days(&cfg.notifications.lead_days)
}

pub fn resolve_path(data_dir: &Path, rel: &str) -> PathBuf {
    data_dir.join(rel)
}

/// What decides the dates of a stored event: start, rule, zone, extra dates, deleted dates.
type EventDates = (
    DateTime<Utc>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The deleted dates of a series in a fixed order: a feed may list them in another one.
fn deleted_dates(json: Option<&str>) -> helvyx_core::recurrence::Excluded {
    let mut dates = helvyx_core::recurrence::parse_exdates(json);
    dates.instants.sort_unstable();
    dates.days.sort_unstable();
    dates
}

/// PostgreSQL text cannot hold a NUL character: one in a feed would lose the whole item.
fn strip_nul(item: &mut IncomingItem) {
    let optional = [
        &mut item.summary,
        &mut item.body_md,
        &mut item.url,
        &mut item.author,
        &mut item.category,
        &mut item.location,
        &mut item.event_uid,
        &mut item.raw,
    ];
    for text in [&mut item.external_id, &mut item.kind, &mut item.title]
        .into_iter()
        .chain(optional.into_iter().flatten())
        .chain(&mut item.labels)
        .chain(item.docs.iter_mut().map(|d| &mut d.filename))
    {
        if text.contains('\0') {
            text.retain(|c| c != '\0');
        }
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[tokio::test]
    async fn sync_lock_is_shared_across_engines_on_the_same_data_dir() {
        let dir = std::env::temp_dir().join(format!("helvyx-lock-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.clone();
        cfg.notifications.desktop = false;
        let cfg = Arc::new(cfg);
        let pool = helvyx_core::testdb::pool().await;
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        // Two engines = two processes sharing one data dir (separate mutexes).
        let a = Engine::new(cfg.clone(), pool.clone(), notifier.clone(), tx.clone());
        let b = Engine::new(cfg, pool, notifier, tx);

        let held = a.try_lock_sync().expect("first lock");
        assert!(a.try_lock_sync().is_none(), "same engine, already held");
        assert!(
            b.try_lock_sync().is_none(),
            "other engine must see the file lock"
        );
        drop(held);
        assert!(b.try_lock_sync().is_some(), "released on drop");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod trash_sync_tests {
    use super::*;
    use chrono::{TimeZone, Timelike};

    async fn engine() -> (Engine, Source) {
        let mut cfg = Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-trash-sync-{}", std::process::id()));
        cfg.notifications.desktop = false;
        let cfg = Arc::new(cfg);
        let pool = helvyx_core::testdb::pool().await;
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'S', '{}')")
            .execute(&pool)
            .await
            .unwrap();
        let source: Source = sqlx::query_as("SELECT * FROM sources WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        (Engine::new(cfg, pool, notifier, tx), source)
    }

    fn event(title: &str) -> IncomingItem {
        let mut item = IncomingItem::new("ev-1", "event", title);
        item.event_uid = Some("uid-1".into());
        item.start_at = Some(Utc.with_ymd_and_hms(2026, 5, 1, 8, 0, 0).unwrap());
        item.end_at = Some(Utc.with_ymd_and_hms(2026, 5, 1, 10, 0, 0).unwrap());
        item
    }

    fn assignment(title: &str) -> IncomingItem {
        let mut item = IncomingItem::new("as-1", "assignment", title);
        item.due_at = Some(Utc.with_ymd_and_hms(2026, 5, 2, 8, 0, 0).unwrap());
        item
    }

    fn at(uid: &str, days: i64) -> IncomingItem {
        let mut item = IncomingItem::new(uid, "event", uid);
        item.event_uid = Some(uid.into());
        item.start_at = Some(Utc::now() + chrono::Duration::days(days));
        item
    }

    #[tokio::test]
    async fn a_sync_deletes_old_runs_but_the_last_of_each_result() {
        let (engine, _) = engine().await;
        // Disabled sources: the sync adds no run of its own.
        sqlx::raw_sql(
            "UPDATE sources SET enabled = false;
             INSERT INTO sources (id, kind, name, config, enabled) VALUES
                 (2, 'ics', 'En panne', '[2]', false), (3, 'ics', 'Arrêtée', '[3]', false);
             INSERT INTO sync_runs (source_id, started_at, finished_at, status, error)
             SELECT source, now() - days * interval '1 day', now() - days * interval '1 day', status, name
             FROM (VALUES
                 (1, 300, 'error', 'old error'), (1, 200, 'error', 'last error'),
                 (1, 150, 'ok', 'old ok'), (1, 91, 'ok', 'old ok'), (1, 89, 'ok', 'recent'), (1, 1, 'ok', 'recent'),
                 (2, 400, 'ok', 'old ok'), (2, 300, 'ok', 'last success'),
                 (2, 120, 'error', 'old error'), (2, 2, 'error', 'recent'), (2, 1, 'error', 'recent'),
                 (3, 500, 'ok', 'old ok'), (3, 400, 'ok', 'last run')
             ) AS run (source, days, status, name);",
        )
        .execute(&engine.pool)
        .await
        .unwrap();
        assert!(engine.sync_all().await.is_empty());
        let left: Vec<(i64, String)> =
            sqlx::query_as("SELECT source_id, error FROM sync_runs ORDER BY id")
                .fetch_all(&engine.pool)
                .await
                .unwrap();
        let left: Vec<(i64, &str)> = left.iter().map(|(id, name)| (*id, &**name)).collect();
        assert_eq!(
            left,
            [
                (1, "last error"),
                (1, "recent"),
                (1, "recent"),
                (2, "last success"),
                (2, "recent"),
                (2, "recent"),
                (3, "last run"),
            ]
        );
    }

    /// A weekly event as the calendar source gives it, with a reminder that waits.
    async fn waiting_reminder(engine: &Engine, source: &Source, raw: &str) -> IncomingItem {
        let mut item = event("Cours");
        item.raw = Some(raw.into());
        engine.upsert(source, item.clone()).await.unwrap();
        let queued = reminders::enqueue_event_reminders_at(
            &engine.pool,
            &engine.notifier,
            "https://helvyx.example.test",
            item.start_at.unwrap() - chrono::Duration::minutes(10),
        )
        .await
        .unwrap();
        assert_eq!(queued, 1);
        item
    }

    async fn waiting(engine: &Engine) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(&engine.pool)
            .await
            .unwrap()
    }

    const WEEKLY: &str = r#"{"rrule":"FREQ=WEEKLY","rrule_tz":"Europe/Zurich","exdates":["2026-05-08T08:00:00+00:00","2026-05-15"]}"#;

    #[tokio::test]
    async fn a_sync_that_moves_an_event_withdraws_its_waiting_reminder() {
        let no_zone = WEEKLY.replace(r#""Europe/Zurich""#, "null");
        let start = event("").start_at.unwrap();
        for (case, before, after, new_start) in [
            (
                "start",
                WEEKLY,
                WEEKLY.to_string(),
                start + chrono::Duration::hours(1),
            ),
            ("rule", WEEKLY, WEEKLY.replace("WEEKLY", "DAILY"), start),
            (
                "deleted dates",
                WEEKLY,
                WEEKLY.replace("05-08", "05-01"),
                start,
            ),
            ("zone", WEEKLY, WEEKLY.replace("Zurich", "London"), start),
            ("first zone", &no_zone, WEEKLY.to_string(), start),
        ] {
            let (engine, source) = engine().await;
            let mut item = waiting_reminder(&engine, &source, before).await;
            item.raw = Some(after);
            item.start_at = Some(new_start);
            engine.upsert(&source, item).await.unwrap();
            assert_eq!(waiting(&engine).await, 0, "{case}");
        }
    }

    #[tokio::test]
    async fn a_sync_that_moves_nothing_keeps_the_waiting_reminder() {
        let (engine, source) = engine().await;
        let mut item = waiting_reminder(&engine, &source, WEEKLY).await;
        item.title = "Cours de chimie".into();
        item.location = Some("Salle 2".into());
        // The same deleted dates, in another order.
        item.raw = Some(WEEKLY.replace(
            r#""2026-05-08T08:00:00+00:00","2026-05-15""#,
            r#""2026-05-15","2026-05-08T08:00:00+00:00""#,
        ));
        engine.upsert(&source, item.clone()).await.unwrap();
        assert_eq!(waiting(&engine).await, 1);

        // Another source with the same event does not own it: its other hour changes nothing.
        let second: Source = sqlx::query_as(
            "INSERT INTO sources (id, kind, name, config) VALUES (2, 'ics', 'T', '[2]') RETURNING *",
        )
        .fetch_one(&engine.pool)
        .await
        .unwrap();
        item.start_at = item.start_at.map(|at| at + chrono::Duration::hours(1));
        engine.upsert(&second, item).await.unwrap();
        assert_eq!(waiting(&engine).await, 1);
    }

    #[tokio::test]
    async fn first_import_of_a_past_deadline_is_not_pushed_as_overdue() {
        let (engine, source) = engine().await;
        // assignment() is due 2 May 2026: already past for any run date after it.
        engine
            .upsert(&source, assignment("Rendu passé"))
            .await
            .unwrap();
        let (status, kind): (String, String) = sqlx::query_as(
            "SELECT n.status, n.kind FROM notifications n JOIN tasks t ON t.id = n.task_id",
        )
        .fetch_one(&engine.pool)
        .await
        .unwrap();
        assert_eq!((status.as_str(), kind.as_str()), ("skipped", "overdue"));
        // A later sync of the same item does not create a second row.
        engine
            .upsert(&source, assignment("Rendu passé"))
            .await
            .unwrap();
        let (rows,): (i64,) = sqlx::query_as("SELECT count(*) FROM notifications")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[tokio::test]
    async fn a_nul_character_in_a_feed_does_not_lose_the_item() {
        let (engine, source) = engine().await;
        let mut item = assignment("Ren\0du");
        item.body_md = Some("a\0b".into());
        item.labels = vec!["x\0".into()];
        engine.upsert(&source, item).await.unwrap();
        let stored: (String, String, String) =
            sqlx::query_as("SELECT title, body_md, labels FROM items")
                .fetch_one(&engine.pool)
                .await
                .unwrap();
        assert_eq!(stored, ("Rendu".into(), "ab".into(), r#"["x"]"#.into()));
    }

    #[tokio::test]
    async fn ticked_line_completes_its_source_task_once() {
        let (engine, source) = engine().await;
        let mut ticked = assignment("Rendu coché");
        ticked.done = true;
        engine.upsert(&source, ticked).await.unwrap();
        let status = |pool: sqlx::PgPool| async move {
            let (s,): (String,) = sqlx::query_as("SELECT status FROM tasks")
                .fetch_one(&pool)
                .await
                .unwrap();
            s
        };
        assert_eq!(status(engine.pool.clone()).await, "done");

        // The user reopens it in Helvyx: the same ticked line does not undo that.
        sqlx::query("UPDATE tasks SET status = 'open', done_at = NULL")
            .execute(&engine.pool)
            .await
            .unwrap();
        let mut again = assignment("Rendu coché");
        again.done = true;
        engine.upsert(&source, again).await.unwrap();
        assert_eq!(status(engine.pool.clone()).await, "open");
    }

    #[tokio::test]
    async fn ticked_line_completes_active_tasks_only_even_in_the_trash() {
        for (from, trashed_at, expected) in [
            ("open", None, "done"),
            ("late", None, "done"),
            ("late", Some("2026-05-03T00:00:00Z"), "done"),
            ("dismissed", None, "dismissed"),
        ] {
            let (engine, source) = engine().await;
            engine.upsert(&source, assignment("Rendu")).await.unwrap();
            sqlx::query("UPDATE tasks SET status = $1, trashed_at = $2")
                .bind(from)
                .bind(trashed_at.and_then(Stamp::parse))
                .execute(&engine.pool)
                .await
                .unwrap();
            let mut ticked = assignment("Rendu");
            ticked.done = true;
            engine.upsert(&source, ticked).await.unwrap();
            let (status, trash): (String, Option<Stamp>) =
                sqlx::query_as("SELECT status, trashed_at FROM tasks")
                    .fetch_one(&engine.pool)
                    .await
                    .unwrap();
            assert_eq!(
                (status.as_str(), trash.as_deref()),
                (expected, trashed_at),
                "from {from}"
            );
        }
    }

    #[tokio::test]
    async fn ticked_line_leaves_a_manual_task_alone() {
        let (engine, source) = engine().await;
        engine.upsert(&source, assignment("Mien")).await.unwrap();
        sqlx::query("UPDATE tasks SET managed_by_source = false")
            .execute(&engine.pool)
            .await
            .unwrap();
        let mut ticked = assignment("Mien");
        ticked.done = true;
        engine.upsert(&source, ticked).await.unwrap();
        let (status,): (String,) = sqlx::query_as("SELECT status FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(status, "open");
    }

    // #81: one test per row of the issue table. User actions are written the
    // way the API writes them (`…Z` dates, see `parse_task_due`).

    fn due_in(days: i64) -> IncomingItem {
        let mut item = IncomingItem::new("as-1", "assignment", "Devoir");
        let at = Utc::now() + chrono::Duration::days(days);
        item.due_at = Some(at.with_nanosecond(0).unwrap());
        item
    }

    fn api_date(item: &IncomingItem) -> Stamp {
        item.due_at.unwrap().into()
    }

    async fn task_row(pool: &sqlx::PgPool) -> (String, Stamp, Option<Stamp>) {
        sqlx::query_as("SELECT status, due_at, source_due_at FROM tasks")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn run(pool: &sqlx::PgPool, sql: &str) {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(pool)
            .await
            .unwrap();
    }

    fn same(a: &Stamp, b: &IncomingItem) -> bool {
        *a == api_date(b)
    }

    #[tokio::test]
    async fn source_date_change_applies_to_an_untouched_task() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        let moved = due_in(3);
        engine.upsert(&source, moved.clone()).await.unwrap();
        let (status, due, _) = task_row(&engine.pool).await;
        assert_eq!(status, "open");
        assert!(same(&due, &moved));
    }

    /// The source changes a title and a date at once: no reminder pass can read one without the other.
    #[tokio::test]
    async fn a_new_title_is_saved_with_the_new_date_of_the_source() {
        let (engine, source) = engine().await;
        engine.upsert(&source, assignment("Ancien")).await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION title_with_date() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
                 IF NEW.due_at <> OLD.due_at AND NEW.title = OLD.title THEN
                     RAISE EXCEPTION 'new date, old title';
                 END IF;
                 RETURN NULL;
             END $$;
             CREATE TRIGGER title_with_date AFTER UPDATE ON tasks FOR EACH ROW EXECUTE FUNCTION title_with_date();",
        )
        .execute(&engine.pool)
        .await
        .unwrap();
        let mut moved = assignment("Nouveau");
        moved.due_at = moved.due_at.map(|d| d + chrono::Duration::days(1));
        engine.upsert(&source, moved).await.unwrap();
        let title: String = sqlx::query_scalar("SELECT title FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(title, "Nouveau");
    }

    #[tokio::test]
    async fn source_date_change_applies_after_a_reminder_snooze() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        run(
            &engine.pool,
            "UPDATE tasks SET remind_at = '2099-01-01T08:00:00Z'",
        )
        .await;
        let moved = due_in(2);
        engine.upsert(&source, moved.clone()).await.unwrap();
        let (status, due, _) = task_row(&engine.pool).await;
        assert_eq!(status, "open");
        assert!(same(&due, &moved));
        let (remind,): (Option<Stamp>,) = sqlx::query_as("SELECT remind_at FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(remind.as_deref(), Some("2099-01-01T08:00:00Z"));
    }

    #[tokio::test]
    async fn source_date_change_keeps_a_date_the_user_changed_and_shows_it() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        let mine = api_date(&due_in(9));
        sqlx::query("UPDATE tasks SET due_at = $1, managed_by_source = false")
            .bind(&mine)
            .execute(&engine.pool)
            .await
            .unwrap();
        run(&engine.pool, "UPDATE items SET status = 'sorted'").await;
        let moved = due_in(2);
        engine.upsert(&source, moved.clone()).await.unwrap();
        let (status, due, source_due) = task_row(&engine.pool).await;
        assert_eq!((status.as_str(), due), ("open", mine));
        assert!(same(&source_due.unwrap(), &moved), "both dates are kept");
        let (item_status,): (String,) = sqlx::query_as("SELECT status FROM items")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(
            item_status, "new",
            "the ignored change is back in the inbox"
        );
    }

    #[tokio::test]
    async fn source_date_change_applies_after_a_title_priority_category_or_labels_edit() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        // `PATCH` of title, priority, category or labels (`content_edit`).
        run(
            &engine.pool,
            "UPDATE tasks SET title = 'Mon titre', priority = 3, category = 'Urgent',
             labels = '[\"x\"]', managed_by_source = false",
        )
        .await;
        let mut moved = due_in(1);
        moved.title = "Titre de la source".into();
        engine.upsert(&source, moved.clone()).await.unwrap();
        let (status, due, _) = task_row(&engine.pool).await;
        assert_eq!(status, "open");
        assert!(same(&due, &moved), "the date still follows the source");
        let (title, priority): (String, i64) = sqlx::query_as("SELECT title, priority FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(
            (title.as_str(), priority),
            ("Mon titre", 3),
            "the edits stay"
        );
    }

    #[tokio::test]
    async fn source_extension_takes_a_late_task_back_to_open() {
        // « Garder en retard », or a snooze after the due date: both give `late`.
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(-2)).await.unwrap();
        run(&engine.pool, "UPDATE tasks SET status = 'late'").await;
        let still_past = due_in(-1);
        engine.upsert(&source, still_past.clone()).await.unwrap();
        let (status, due, _) = task_row(&engine.pool).await;
        assert_eq!(status, "late", "a date still past keeps it late");
        assert!(same(&due, &still_past));
        let extended = due_in(4);
        engine.upsert(&source, extended.clone()).await.unwrap();
        let (status, due, _) = task_row(&engine.pool).await;
        assert_eq!(status, "open");
        assert!(same(&due, &extended));
    }

    #[tokio::test]
    async fn a_user_date_equal_to_the_source_in_another_text_format_is_not_owned() {
        let (engine, source) = engine().await;
        let first = due_in(5);
        engine.upsert(&source, first.clone()).await.unwrap();
        // The API rewrites the same instant as `…Z`; the sync stored `…+00:00`.
        sqlx::query("UPDATE tasks SET due_at = $1")
            .bind(api_date(&first))
            .execute(&engine.pool)
            .await
            .unwrap();
        let moved = due_in(2);
        engine.upsert(&source, moved.clone()).await.unwrap();
        let (_, due, _) = task_row(&engine.pool).await;
        assert!(same(&due, &moved));
    }

    #[tokio::test]
    async fn a_date_the_user_sets_during_the_sync_wins() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        let user = "UPDATE tasks SET due_at = '2099-01-01T08:00:00Z', managed_by_source = false";
        let sync = engine.upsert(&source, due_in(2));
        helvyx_core::testdb::save_during(&engine.pool, user, sync)
            .await
            .unwrap();
        let kept: bool = sqlx::query_scalar("SELECT due_at = '2099-01-01T08:00:00Z' FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert!(kept, "the source date replaced the user's");
    }

    #[tokio::test]
    async fn a_new_source_date_never_blocks_the_removal_of_the_source() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        // A decided item and a date the user owns: the sync writes both rows.
        run(&engine.pool, "UPDATE items SET status = 'sorted'").await;
        run(
            &engine.pool,
            "UPDATE tasks SET due_at = '2099-01-01T08:00:00Z'",
        )
        .await;
        let (item_id,): (i64,) = sqlx::query_as("SELECT id FROM items")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        // The removal of a source takes the item, then its task.
        helvyx_core::testdb::save_twice_during(
            &engine.pool,
            "SELECT 1 FROM items FOR UPDATE",
            "SELECT 1 FROM tasks FOR UPDATE",
            engine.follow_source_due(item_id, due_in(2).due_at, false),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_removed_source_date_clears_an_untouched_task_only() {
        let (engine, source) = engine().await;
        engine.upsert(&source, due_in(5)).await.unwrap();
        let mut none = due_in(5);
        none.due_at = None;
        engine.upsert(&source, none).await.unwrap();
        let (due,): (Option<Stamp>,) = sqlx::query_as("SELECT due_at FROM tasks")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(due, None);
    }

    async fn uids(pool: &sqlx::PgPool) -> Vec<String> {
        sqlx::query_as::<_, (String,)>("SELECT uid FROM events ORDER BY uid")
            .fetch_all(pool)
            .await
            .unwrap()
            .into_iter()
            .map(|r| r.0)
            .collect()
    }

    #[tokio::test]
    async fn moved_occurrence_is_kept_while_its_feed_lists_it() {
        let (engine, source) = engine().await;
        engine
            .upsert(&source, at("s#20261116T090000Z", 3))
            .await
            .unwrap();
        // Still in the feed under its own uid: nothing is removed.
        let n = engine
            .remove_vanished_events(&source, &["s".into(), "s#20261116T090000Z".into()])
            .await
            .unwrap();
        assert_eq!(n, 0);
        // Once the feed drops it, it goes like any other event.
        let n = engine
            .remove_vanished_events(&source, &["s".into()])
            .await
            .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn vanished_event_with_a_task_linked_by_event_id_stays() {
        let (engine, source) = engine().await;
        engine.upsert(&source, at("linked", 3)).await.unwrap();
        engine.upsert(&source, at("free", 3)).await.unwrap();
        sqlx::query("INSERT INTO tasks (title, event_id) VALUES ('Préparer', (SELECT id FROM events WHERE uid = 'linked'))")
            .execute(&engine.pool)
            .await
            .unwrap();

        let n = engine
            .remove_vanished_events(&source, &["other".into()])
            .await
            .unwrap();
        assert_eq!(n, 1, "only the event without a task goes");
        assert_eq!(uids(&engine.pool).await, vec!["linked"]);
    }

    #[tokio::test]
    async fn vanished_future_events_go_past_and_annotated_ones_stay() {
        let (engine, source) = engine().await;
        for (uid, days) in [("future", 3), ("past", -3), ("noted", 4), ("kept", 5)] {
            engine.upsert(&source, at(uid, days)).await.unwrap();
        }
        sqlx::query("UPDATE events SET note = 'apporter le PC' WHERE uid = 'noted'")
            .execute(&engine.pool)
            .await
            .unwrap();

        let n = engine
            .remove_vanished_events(&source, &["kept".into()])
            .await
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(uids(&engine.pool).await, ["kept", "noted", "past"]);
        let (items,): (i64,) = sqlx::query_as("SELECT count(*) FROM items")
            .fetch_one(&engine.pool)
            .await
            .unwrap();
        assert_eq!(items, 3, "the item row goes with its event");
    }

    #[tokio::test]
    async fn closed_tickets_do_not_fill_the_inbox() {
        let (engine, source) = engine().await;
        let pool = &engine.pool;
        sqlx::query("UPDATE sources SET kind = 'github'")
            .execute(pool)
            .await
            .unwrap();
        let ticket = |id: &str, due: bool, done: bool| {
            let mut item = IncomingItem::new(id, "task", id);
            item.due_at = due.then(|| Utc::now() + chrono::Duration::days(3));
            item.done = done;
            item
        };
        let source = Source {
            kind: "github".into(),
            ..source
        };
        let sync = async |items: Vec<IncomingItem>| {
            for item in engine.without_old_tickets(&source, items).await.unwrap() {
                engine.upsert(&source, item).await.unwrap();
            }
            sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT i.external_id, i.status, t.status FROM items i
                 LEFT JOIN tasks t ON t.item_id = i.id ORDER BY 1",
            )
            .fetch_all(pool)
            .await
            .unwrap()
        };
        let row = |id: &str, item: &str, task: Option<&str>| {
            (id.to_string(), item.to_string(), task.map(String::from))
        };
        // Closed before Helvyx knew them: left out.
        let first = sync(vec![
            ticket("dated", true, false),
            ticket("undated", false, false),
            ticket("old", false, true),
            ticket("old dated", true, true),
        ])
        .await;
        assert_eq!(first.len(), 2, "{first:?}");
        assert_eq!(first[1], row("undated", "new", None));
        // Closed since: the task is finished, the ticket without a date leaves the inbox.
        let mut dated = ticket("dated", true, true);
        dated.title = "dated".into();
        let second = sync(vec![dated, ticket("undated", false, true)]).await;
        assert_eq!(second[0].2.as_deref(), Some("done"));
        assert_eq!(second[1], row("undated", "archived", None));
    }

    #[tokio::test]
    async fn a_ticket_task_ends_once_whatever_happens_to_its_date() {
        let (engine, source) = engine().await;
        let pool = &engine.pool;
        let sync = async |id: &str, title: &str, due: bool, done: bool| {
            let mut item = IncomingItem::new(id, "task", title);
            item.due_at = due.then(|| Utc::now() + chrono::Duration::days(3));
            item.done = done;
            // As `sources/forge.rs` writes it.
            item.raw = Some(serde_json::json!({ "done": done }).to_string());
            engine.upsert(&source, item).await.unwrap();
            sqlx::query_scalar::<_, String>(
                "SELECT t.status FROM tasks t JOIN items i ON i.id = t.item_id WHERE i.external_id = $1",
            )
            .bind(id)
            .fetch_optional(pool)
            .await
            .unwrap()
            .unwrap_or_default()
        };
        // The date goes, then the ticket is closed; or both in one sync.
        assert_eq!(sync("slow", "A", true, false).await, "open");
        assert_eq!(sync("slow", "A", false, false).await, "open");
        assert_eq!(sync("slow", "A", false, true).await, "done");
        assert_eq!(sync("fast", "B", true, false).await, "open");
        assert_eq!(sync("fast", "B", false, true).await, "done");

        // Reopened in Helvyx: a new title on the closed ticket does not finish it again.
        sqlx::query("UPDATE tasks SET status = 'open', done_at = NULL")
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(sync("slow", "A bis", false, true).await, "open");
        assert_eq!(sync("fast", "B bis", true, true).await, "open");
        // Reopened and closed again on the server: finished again.
        assert_eq!(sync("slow", "A bis", false, false).await, "open");
        assert_eq!(sync("slow", "A bis", false, true).await, "done");

        // A date given to a ticket that is already closed makes no open task.
        assert_eq!(sync("late", "C", false, false).await, "");
        assert_eq!(sync("late", "C", false, true).await, "");
        assert_eq!(sync("late", "C", true, true).await, "done");
    }

    #[tokio::test]
    async fn another_source_takes_the_events_of_a_source_switched_off() {
        let (engine, first) = engine().await;
        let pool = &engine.pool;
        sqlx::raw_sql(
            r#"INSERT INTO sources (id, kind, name, config, http_etag, http_last_modified) VALUES
                 (2, 'ics', 'Deux', '{"url":"2"}', 'v', 'lm'), (3, 'ics', 'Autre', '{"url":"3"}', 'v', 'lm');
             INSERT INTO events (uid, title, start_at) VALUES ('mine', 'À moi', now());"#,
        )
        .execute(pool)
        .await
        .unwrap();
        let second: Source = sqlx::query_as("SELECT * FROM sources WHERE id = 2")
            .fetch_one(pool)
            .await
            .unwrap();
        let named = |uid: &str, title: &str| {
            let mut item = at(uid, 3);
            item.title = title.into();
            item
        };
        let owned = |title: &str, source| Some((title.to_string(), source));
        engine.upsert(&first, named("cours", "Un")).await.unwrap();
        engine
            .upsert(&second, named("cours", "Deux"))
            .await
            .unwrap();
        assert_eq!(owner(pool, "cours").await, owned("Un", Some(1)));

        manage::update(pool, 1, None, None, Some(false), None)
            .await
            .unwrap();
        // Only the source that shares an event is read in full again.
        let cached: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM sources WHERE http_etag IS NOT NULL")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(cached, [3]);
        // A source that is off too takes nothing; a manual event is still never overwritten.
        let off = Source {
            enabled: false,
            ..second.clone()
        };
        engine.upsert(&off, named("cours", "Deux")).await.unwrap();
        assert_eq!(owner(pool, "cours").await, owned("Un", Some(1)));
        engine
            .upsert(&second, named("cours", "Deux"))
            .await
            .unwrap();
        engine.upsert(&second, named("mine", "Deux")).await.unwrap();
        assert_eq!(owner(pool, "cours").await, owned("Deux", Some(2)));
        assert_eq!(owner(pool, "mine").await, owned("À moi", None));

        // Switched on again, the first source does not take it back, and leaves it when removed.
        manage::update(pool, 1, None, None, Some(true), None)
            .await
            .unwrap();
        engine.upsert(&first, named("cours", "Un")).await.unwrap();
        manage::remove(pool, &engine.cfg.paths.data_dir, 1)
            .await
            .unwrap();
        assert_eq!(owner(pool, "cours").await, owned("Deux", Some(2)));
    }

    async fn owner(pool: &PgPool, uid: &str) -> Option<(String, Option<i64>)> {
        sqlx::query_as(
            "SELECT e.title, i.source_id FROM events e LEFT JOIN items i ON i.id = e.item_id WHERE e.uid = $1",
        )
        .bind(uid)
        .fetch_optional(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn an_event_has_one_owner_and_the_second_source_takes_over() {
        let (engine, first) = engine().await;
        let pool = &engine.pool;
        sqlx::raw_sql(
            r#"INSERT INTO sources (id, kind, name, config, http_etag, http_last_modified) VALUES
                 (2, 'ics', 'Deux', '{"url":"2"}', 'v', 'lm'), (3, 'ics', 'Autre', '{"url":"3"}', 'v', 'lm');
             INSERT INTO events (uid, title, start_at) VALUES ('mine', 'À moi', now());"#,
        )
        .execute(pool)
        .await
        .unwrap();
        let second: Source = sqlx::query_as("SELECT * FROM sources WHERE id = 2")
            .fetch_one(pool)
            .await
            .unwrap();
        let named = |uid: &str, title: &str| {
            let mut item = at(uid, 3);
            item.title = title.into();
            item
        };
        let validators = async || -> Vec<i64> {
            sqlx::query_scalar(
                "SELECT id FROM sources WHERE http_etag IS NOT NULL AND http_last_modified IS NOT NULL ORDER BY id",
            )
            .fetch_all(pool)
            .await
            .unwrap()
        };
        let owned = |title: &str, source| Some((title.to_string(), source));

        for uid in ["vanishes", "removed"] {
            engine.upsert(&first, named(uid, "Un")).await.unwrap();
            engine.upsert(&second, named(uid, "Deux")).await.unwrap();
            assert_eq!(owner(pool, uid).await, owned("Un", Some(1)));
            // Its owner still updates it.
            engine.upsert(&first, named(uid, "Un bis")).await.unwrap();
            assert_eq!(owner(pool, uid).await, owned("Un bis", Some(1)));
        }
        // A manual event is never overwritten.
        engine.upsert(&first, named("mine", "Flux")).await.unwrap();
        assert_eq!(owner(pool, "mine").await, owned("À moi", None));

        // Gone from the first feed: the second is read in full, so a 304 cannot hide it.
        assert_eq!(validators().await, [2, 3]);
        let kept = ["removed".to_string(), "mine".to_string()];
        assert_eq!(
            engine.remove_vanished_events(&first, &kept).await.unwrap(),
            1
        );
        assert_eq!(validators().await, [3]);
        assert_eq!(owner(pool, "vanishes").await, None);
        engine
            .upsert(&second, named("vanishes", "Deux"))
            .await
            .unwrap();
        assert_eq!(owner(pool, "vanishes").await, owned("Deux", Some(2)));

        // The same when the first source is removed.
        sqlx::query("UPDATE sources SET http_etag = 'v', http_last_modified = 'lm' WHERE id = 2")
            .execute(pool)
            .await
            .unwrap();
        let dir = &engine.cfg.paths.data_dir;
        // Removing another source changes nothing for this event.
        manage::remove(pool, dir, 3).await.unwrap();
        assert_eq!(owner(pool, "removed").await, owned("Un bis", Some(1)));
        assert_eq!(validators().await, [2]);
        manage::remove(pool, dir, 1).await.unwrap();
        assert!(validators().await.is_empty());
        engine
            .upsert(&second, named("removed", "Deux"))
            .await
            .unwrap();
        assert_eq!(owner(pool, "removed").await, owned("Deux", Some(2)));
        assert_eq!(owner(pool, "mine").await, owned("À moi", None));
    }

    #[tokio::test]
    async fn vanished_past_recurring_event_stays() {
        let (engine, source) = engine().await;
        let mut series = at("series", -3);
        series.raw = Some(r#"{"rrule":"FREQ=WEEKLY"}"#.into());
        engine.upsert(&source, series).await.unwrap();
        engine.upsert(&source, at("kept", 5)).await.unwrap();

        let n = engine
            .remove_vanished_events(&source, &["kept".into()])
            .await
            .unwrap();
        assert_eq!(n, 0);
        assert_eq!(uids(&engine.pool).await, ["kept", "series"]);
    }

    #[tokio::test]
    async fn vanished_future_event_with_task_or_note_stays() {
        let (engine, source) = engine().await;
        for (uid, days) in [
            ("tasked", 3),
            ("noted", 4),
            ("kept", 5),
            ("page", 6),
            ("filed", 7),
        ] {
            engine.upsert(&source, at(uid, days)).await.unwrap();
        }
        sqlx::query("INSERT INTO tasks (item_id, title) SELECT item_id, 'Préparer' FROM events WHERE uid = 'tasked'")
            .execute(&engine.pool).await.unwrap();
        sqlx::query("INSERT INTO notes (item_id, title) SELECT item_id, 'Cours' FROM events WHERE uid = 'noted'")
            .execute(&engine.pool).await.unwrap();
        // The page links an event's note by event only.
        sqlx::query(
            "INSERT INTO notes (event_id, title) SELECT id, 'Cours' FROM events WHERE uid = 'page'",
        )
        .execute(&engine.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO documents (title, path, sha256) VALUES ('Fiche', 'fiche.md', 'x')",
        )
        .execute(&engine.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO event_documents (event_id, document_id)
             SELECT e.id, d.id FROM events e, documents d WHERE e.uid = 'filed'",
        )
        .execute(&engine.pool)
        .await
        .unwrap();

        let n = engine
            .remove_vanished_events(&source, &["kept".into()])
            .await
            .unwrap();
        assert_eq!(n, 0);
        assert_eq!(
            uids(&engine.pool).await,
            ["filed", "kept", "noted", "page", "tasked"]
        );
    }

    /// What the user saves while the cleanup waits for the row must survive it (#91).
    async fn cleanup_during(user_saves: &str) -> (u64, i64, Vec<String>) {
        let (engine, source) = engine().await;
        engine.upsert(&source, at("gone", 3)).await.unwrap();
        let seen = ["other".to_string()];
        let cleanup = engine.remove_vanished_events(&source, &seen);
        let removed = helvyx_core::testdb::save_during(&engine.pool, user_saves, cleanup)
            .await
            .unwrap();
        let linked = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM tasks) + (SELECT count(*) FROM notes WHERE item_id IS NOT NULL)",
        )
        .fetch_one(&engine.pool)
        .await
        .unwrap();
        (removed, linked, uids(&engine.pool).await)
    }

    #[tokio::test]
    async fn a_task_made_during_the_cleanup_keeps_its_event() {
        let kept = (0, 1, vec!["gone".to_string()]);
        // Like the inbox: the item is locked, then the task is created.
        let inbox = "SELECT 1 FROM items FOR UPDATE;
                     INSERT INTO tasks (item_id, title) SELECT id, 'Préparer' FROM items";
        assert_eq!(cleanup_during(inbox).await, kept, "task of the item");
        let task = "INSERT INTO tasks (title, event_id) SELECT 'Préparer', id FROM events";
        assert_eq!(cleanup_during(task).await, kept, "task of the event");
        let note = "INSERT INTO notes (title, item_id) SELECT 'Cours', id FROM items";
        assert_eq!(cleanup_during(note).await, kept, "note of the item");
    }

    #[tokio::test]
    async fn a_note_written_on_an_event_during_the_cleanup_keeps_it() {
        let note = "UPDATE events SET note = 'important'";
        assert_eq!(cleanup_during(note).await, (0, 0, vec!["gone".to_string()]));
    }

    #[tokio::test]
    async fn synced_exdates_are_stored_and_cleared() {
        let (engine, source) = engine().await;
        let mut item = event("Cours");
        item.raw =
            Some(r#"{"rrule":"FREQ=WEEKLY","exdates":["2026-05-08T08:00:00+00:00"]}"#.into());
        engine.upsert(&source, item).await.unwrap();
        let exdates = || {
            sqlx::query_as::<_, (Option<String>,)>("SELECT exdates FROM events")
                .fetch_one(&engine.pool)
        };
        assert_eq!(
            exdates().await.unwrap().0.as_deref(),
            Some(r#"["2026-05-08T08:00:00+00:00"]"#)
        );
        // No EXDATE any more: nothing stored.
        engine.upsert(&source, event("Cours")).await.unwrap();
        assert_eq!(exdates().await.unwrap().0, None);
    }

    #[tokio::test]
    async fn synced_rrule_is_stored_and_cleared() {
        let (engine, source) = engine().await;
        let mut item = event("Cours");
        item.raw = Some(r#"{"rrule":"FREQ=WEEKLY;COUNT=3"}"#.into());
        engine.upsert(&source, item).await.unwrap();
        let rrule = || {
            sqlx::query_as::<_, (Option<String>,)>("SELECT rrule FROM events")
                .fetch_one(&engine.pool)
        };
        assert_eq!(
            rrule().await.unwrap().0.as_deref(),
            Some("FREQ=WEEKLY;COUNT=3")
        );
        // Rule removed from the feed: the event becomes single again.
        engine.upsert(&source, event("Cours")).await.unwrap();
        assert_eq!(rrule().await.unwrap().0, None);
    }

    #[tokio::test]
    async fn weekly_all_day_series_imported_after_0700_marks_todays_push_skipped() {
        use chrono::Timelike;
        let (engine, source) = engine().await;
        let tz = engine.notifier.timezone();
        // The engine reads the real clock, so the series is built from today:
        // it started 13 weeks ago on today's weekday, so today is an occurrence.
        // Before the 07:00 slot nothing has passed yet, so no skip is expected.
        let now = Utc::now();
        let today = now.with_timezone(&tz).date_naive();
        let series_day = today - chrono::Duration::weeks(13);
        let start = helvyx_notify::local_to_utc(tz, series_day.and_hms_opt(0, 0, 0).unwrap())
            .expect("local midnight exists");
        let mut item = event("Congé");
        item.all_day = true;
        item.start_at = Some(start);
        item.end_at = Some(start + chrono::Duration::days(1));
        item.raw = Some(r#"{"rrule":"FREQ=WEEKLY"}"#.into());
        engine.upsert(&source, item).await.unwrap();
        let skipped: (i64,) = sqlx::query_as(
            "SELECT count(*) FROM notifications WHERE kind = 'event' AND status = 'skipped'",
        )
        .fetch_one(&engine.pool)
        .await
        .unwrap();
        let morning = engine.notifier.settings().morning_hour as u32;
        let expected = i64::from(now.with_timezone(&tz).hour() >= morning);
        assert_eq!(skipped.0, expected);
    }

    #[tokio::test]
    async fn purged_inbox_item_stays_purged_when_the_source_changes_it() {
        let (engine, source) = engine().await;
        engine.upsert(&source, assignment("Devoir")).await.unwrap();
        sqlx::query("UPDATE items SET status = 'purged' WHERE external_id = 'as-1'")
            .execute(&engine.pool)
            .await
            .unwrap();
        // The source changes the content: the row is refreshed, the tombstone is kept.
        engine
            .upsert(&source, assignment("Devoir 2"))
            .await
            .unwrap();
        let (title, status): (String, String) =
            sqlx::query_as("SELECT title, status FROM items WHERE external_id = 'as-1'")
                .fetch_one(&engine.pool)
                .await
                .unwrap();
        assert_eq!((title.as_str(), status.as_str()), ("Devoir 2", "purged"));
    }

    #[tokio::test]
    async fn sync_keeps_trash_archive_and_decisions_and_never_resurrects() {
        let (engine, source) = engine().await;
        let pool = &engine.pool;
        engine.upsert(&source, event("Cours")).await.unwrap();
        engine.upsert(&source, assignment("Devoir")).await.unwrap();

        // The user archived the event and trashed the task.
        sqlx::query("UPDATE events SET archived = true, decided_at = '2026-05-02T00:00:00Z', trashed_at = '2026-05-03T00:00:00Z', hidden = true")
            .execute(pool).await.unwrap();
        sqlx::query("UPDATE tasks SET trashed_at = '2026-05-03T00:00:00Z'")
            .execute(pool)
            .await
            .unwrap();

        // The source changes both items: the sync updates source fields only.
        engine
            .upsert(&source, event("Cours (salle B)"))
            .await
            .unwrap();
        engine
            .upsert(&source, assignment("Devoir 2"))
            .await
            .unwrap();

        let (title, archived, decided, trashed, hidden): (
            String,
            bool,
            Option<Stamp>,
            Option<Stamp>,
            bool,
        ) = sqlx::query_as("SELECT title, archived, decided_at, trashed_at, hidden FROM events")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            (title.as_str(), archived, hidden),
            ("Cours (salle B)", true, true)
        );
        assert!(decided.is_some() && trashed.is_some());
        let tasks: Vec<(String, Option<Stamp>)> =
            sqlx::query_as("SELECT title, trashed_at FROM tasks")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(
            tasks.len(),
            1,
            "no second task is created for a trashed one"
        );
        assert!(tasks[0].1.is_some());

        // Deleted for good: tombstones stay, so the next sync cannot bring them back.
        let (event_id,): (i64,) = sqlx::query_as("SELECT id FROM events")
            .fetch_one(pool)
            .await
            .unwrap();
        let (task_id,): (i64,) = sqlx::query_as("SELECT id FROM tasks")
            .fetch_one(pool)
            .await
            .unwrap();
        let mut db = pool.acquire().await.unwrap();
        assert!(
            helvyx_core::trash::delete_event_for_good(&mut db, event_id)
                .await
                .unwrap()
        );
        assert!(
            helvyx_core::trash::delete_task_for_good(&mut db, task_id)
                .await
                .unwrap()
        );
        engine.upsert(&source, event("Cours")).await.unwrap();
        engine.upsert(&source, assignment("Devoir")).await.unwrap();
        let (events, purged_events): (i64, i64) =
            sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE purged) FROM events")
                .fetch_one(pool)
                .await
                .unwrap();
        let (tasks, purged_tasks, status): (i64, i64, String) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE purged), max(status) FROM tasks",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            (events, purged_events, tasks, purged_tasks, status.as_str()),
            (1, 1, 1, 1, "dismissed")
        );
    }
}

#[cfg(test)]
mod http_cache_tests {
    use super::*;
    use std::sync::Mutex;

    const FEED_TWO: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:cours-1\r\nSUMMARY:Cours\r\n\
        DTSTART:20990501T080000Z\r\nDTEND:20990501T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:cours-2\r\nSUMMARY:Suite\r\n\
        DTSTART:20990502T080000Z\r\nDTEND:20990502T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    const FEED: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:cours-1\r\nSUMMARY:Cours\r\n\
        DTSTART:20990501T080000Z\r\nDTEND:20990501T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    /// Local feed: 200 with validators, then 304 when `If-None-Match` comes back.
    /// Returns the port and the raw requests seen (lower-cased).
    fn feed_server() -> (u16, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let reply = if request.contains("if-none-match: \"v1\"") {
                    "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nLast-Modified: Mon, 01 Jun 2026 08:00:00 GMT\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{FEED}",
                        FEED.len()
                    )
                };
                log.lock().unwrap().push(request);
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (port, seen)
    }

    /// First request: 200 with an ETag and `body`; then 304 for `If-None-Match: "v1"`.
    fn cached_feed_server(body: String) -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let not_modified = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = not_modified.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let reply = if request.contains("if-none-match: \"v1\"") {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    "HTTP/1.1 304 Not Modified\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (port, not_modified)
    }

    /// Serves whatever `body` holds at each connection (200 with an ETag, never 304).
    fn body_server(body: Arc<Mutex<String>>) -> u16 {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let text = body.lock().unwrap().clone();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nETag: \"v\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        port
    }

    #[tokio::test]
    async fn unreadable_entry_in_the_feed_removes_nothing() {
        let body = Arc::new(Mutex::new(FEED_TWO.to_string()));
        let port = body_server(body.clone());
        let mut cfg = Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-incomplete-{}", std::process::id()));
        cfg.notifications.desktop = false;
        cfg.sources.allow_private_ics = true;
        let pool = helvyx_core::testdb::pool().await;
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Moodle', $1)")
            .bind(
                serde_json::json!({ "url": format!("http://127.0.0.1:{port}/cal.ics") })
                    .to_string(),
            )
            .execute(&pool)
            .await
            .unwrap();
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        let engine = Engine::new(Arc::new(cfg), pool.clone(), notifier, tx);
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);

        let first = engine.sync_source(&reload().await.unwrap()).await;
        assert_eq!(first.new, 2, "{first:?}");

        // cours-2 now has a DTSTART that cannot be read: it is not a vanished event.
        *body.lock().unwrap() =
            FEED_TWO.replace("DTSTART:20990502T080000Z", "DTSTART:n-importe-quoi");
        let second = engine.sync_source(&reload().await.unwrap()).await;
        assert!(second.error.is_none(), "{second:?}");
        let (events,): (i64,) = sqlx::query_as("SELECT count(*) FROM events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            events, 2,
            "an incomplete feed must not remove a future event"
        );
    }

    const FEED_THREE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:cours-1\r\nSUMMARY:Cours\r\n\
        DTSTART:20990501T080000Z\r\nDTEND:20990501T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:cours-2\r\nSUMMARY:Suite\r\n\
        DTSTART:20990502T080000Z\r\nDTEND:20990502T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:cours-3\r\nSUMMARY:Fin\r\n\
        DTSTART:20990503T080000Z\r\nDTEND:20990503T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[tokio::test]
    async fn unreadable_entry_with_uid_protects_only_its_own_event() {
        let body = Arc::new(Mutex::new(FEED_THREE.to_string()));
        let port = body_server(body.clone());
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        assert_eq!(engine.sync_source(&reload().await.unwrap()).await.new, 3);

        // cours-2 becomes unreadable (it has a UID, so it is protected) and cours-3 leaves the feed.
        *body.lock().unwrap() =
            FEED_TWO.replace("DTSTART:20990502T080000Z", "DTSTART:n-importe-quoi");
        let second = engine.sync_source(&reload().await.unwrap()).await;
        assert!(second.error.is_none(), "{second:?}");
        let uids: Vec<(String,)> = sqlx::query_as("SELECT uid FROM events ORDER BY uid")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(
            uids,
            vec![("cours-1".to_string(),), ("cours-2".to_string(),)]
        );
        let (err,): (Option<String>,) =
            sqlx::query_as("SELECT unreadable_note FROM sources WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(err.as_deref(), Some("1 unreadable event in the feed"));
    }

    #[tokio::test]
    async fn unreadable_entry_without_uid_removes_nothing() {
        let body = Arc::new(Mutex::new(FEED_THREE.to_string()));
        let port = body_server(body.clone());
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        assert_eq!(engine.sync_source(&reload().await.unwrap()).await.new, 3);

        // cours-3 leaves the feed, but a block without UID is unreadable: nothing can be trusted.
        *body.lock().unwrap() = FEED_TWO.replace(
            "END:VCALENDAR",
            "BEGIN:VEVENT\r\nDTSTART:n-importe-quoi\r\nEND:VEVENT\r\nEND:VCALENDAR",
        );
        let second = engine.sync_source(&reload().await.unwrap()).await;
        assert!(second.error.is_none(), "{second:?}");
        let (events,): (i64,) = sqlx::query_as("SELECT count(*) FROM events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(events, 3);
    }

    /// Engine and pool on a feed served by `body_server`, one source (id 1).
    async fn feed_engine(port: u16) -> (Engine, PgPool) {
        let mut cfg = Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-validators-{}-{port}", std::process::id()));
        cfg.notifications.desktop = false;
        cfg.sources.allow_private_ics = true;
        let pool = helvyx_core::testdb::pool().await;
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Moodle', $1)")
            .bind(
                serde_json::json!({ "url": format!("http://127.0.0.1:{port}/cal.ics") })
                    .to_string(),
            )
            .execute(&pool)
            .await
            .unwrap();
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        (Engine::new(Arc::new(cfg), pool.clone(), notifier, tx), pool)
    }

    async fn etag_of(pool: &PgPool) -> Option<String> {
        sqlx::query_as::<_, (Option<String>,)>("SELECT http_etag FROM sources WHERE id = 1")
            .fetch_one(pool)
            .await
            .unwrap()
            .0
    }

    #[tokio::test]
    async fn a_nul_in_a_feed_uid_does_not_stop_the_cleanup() {
        let event = |uid: &str| {
            format!("BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART:20990501T080000Z\r\nEND:VEVENT\r\n")
        };
        let calendar = |events: String| format!("BEGIN:VCALENDAR\r\n{events}END:VCALENDAR\r\n");
        let body = Arc::new(Mutex::new(calendar(event("a\0b") + &event("gone"))));
        let (engine, pool) = feed_engine(body_server(body.clone())).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        assert_eq!(engine.sync_source(&reload().await.unwrap()).await.new, 2);
        assert_eq!(etag_of(&pool).await.as_deref(), Some("\"v\""));
        *body.lock().unwrap() = calendar(event("a\0b"));
        engine.sync_source(&reload().await.unwrap()).await;
        let uids: Vec<String> = sqlx::query_scalar("SELECT uid FROM events")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(uids, ["ab"]);
    }

    #[tokio::test]
    async fn sources_sync_in_id_order_whatever_was_updated_last() {
        let (engine, pool) = feed_engine(1).await;
        sqlx::raw_sql(
            "INSERT INTO sources (id, kind, name, config) VALUES (2, 'ics', 'B', '{}'), (3, 'rss', 'C', '{}');
             UPDATE sources SET last_status = 'ok' WHERE id = 1",
        )
        .execute(&pool)
        .await
        .unwrap();
        let names: Vec<String> = engine.sync_all().await.into_iter().map(|s| s.0).collect();
        assert_eq!(names, ["Moodle", "B", "C"]);
    }

    #[tokio::test]
    async fn an_event_with_a_very_long_uid_is_stored_then_updated() {
        let (engine, pool) = feed_engine(1).await;
        let source: Source = sqlx::query_as("SELECT * FROM sources")
            .fetch_one(&pool)
            .await
            .unwrap();
        // Hashes: the index would shrink a repeated text below its limit.
        let uid: String = (0..100)
            .map(|i| hex::encode(Sha256::digest([i as u8])))
            .collect();
        for title in ["Avant", "Après"] {
            let mut item = IncomingItem::new(uid.clone(), "event", title);
            item.event_uid = Some(uid.clone());
            item.start_at = Some(Utc::now() + chrono::Duration::days(3));
            engine.upsert(&source, item).await.unwrap();
        }
        let titles: Vec<String> =
            sqlx::query_scalar("SELECT title FROM events UNION ALL SELECT title FROM items")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(titles, ["Après", "Après"]);
    }

    #[tokio::test]
    async fn a_file_too_large_is_named_in_the_result_of_the_sync() {
        let (engine, pool) = feed_engine(1).await;
        let dir = std::env::temp_dir().join(format!("helvyx-large-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Cours")).unwrap();
        std::fs::write(dir.join("petit.txt"), "ok").unwrap();
        std::fs::create_dir_all(engine.cfg.blobs_dir()).unwrap();
        // Sparse: a size, no data on the disk.
        let film = std::fs::File::create(dir.join("Cours/film.pdf")).unwrap();
        film.set_len((50 << 20) + 1).unwrap();
        sqlx::query("UPDATE sources SET kind = 'local', config = $1 WHERE id = 1")
            .bind(serde_json::json!({ "path": dir }).to_string())
            .execute(&pool)
            .await
            .unwrap();
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        let expected = "1 file not imported: Cours/film.pdf (51 MB, 50 MB at most)";
        let outcome = engine.sync_source(&reload().await.unwrap()).await;
        assert_eq!((outcome.new, outcome.failed), (1, 0));
        assert_eq!(outcome.warning.as_deref(), Some(expected));
        // Kept on the source: the page and `helvyx doctor` show it.
        let stored = reload().await.unwrap().unreadable_note;
        assert_eq!(stored.as_deref(), Some(expected));
        // Gone with the file.
        std::fs::remove_file(dir.join("Cours/film.pdf")).unwrap();
        assert_eq!(
            engine.sync_source(&reload().await.unwrap()).await.warning,
            None
        );
        assert_eq!(reload().await.unwrap().unreadable_note, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn unreadable_master_keeps_its_moved_rows() {
        let master = "BEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20990501T080000Z\r\nEND:VEVENT\r\n";
        let slot = "BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20990508T080000Z\r\nDTSTART:20990508T100000Z\r\nEND:VEVENT\r\n";
        let body = Arc::new(Mutex::new(format!(
            "BEGIN:VCALENDAR\r\n{master}{slot}END:VCALENDAR\r\n"
        )));
        let port = body_server(body.clone());
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        engine.sync_source(&reload().await.unwrap()).await;
        // Sync 2: the master's DTSTART is unreadable, its override still is.
        let broken = master.replace("DTSTART:20990501T080000Z", "DTSTART:n-importe-quoi");
        *body.lock().unwrap() = format!("BEGIN:VCALENDAR\r\n{broken}{slot}END:VCALENDAR\r\n");
        let outcome = engine.sync_source(&reload().await.unwrap()).await;
        assert!(outcome.error.is_none(), "{outcome:?}");
        let (rules,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM events WHERE uid = 's' AND rrule = 'FREQ=WEEKLY'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rules, 1, "the master row is untouched");
        let (moved,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM events WHERE uid = 's#20990508T080000Z'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(moved, 1, "the moved row is kept, not removed as vanished");
    }

    #[tokio::test]
    async fn override_alone_never_overwrites_its_master_row() {
        let body = Arc::new(Mutex::new(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20990501T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20990508T080000Z\r\nDTSTART:20990508T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".to_string(),
        ));
        let port = body_server(body.clone());
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        engine.sync_source(&reload().await.unwrap()).await;
        // Sync 2: the master is gone from the feed, only the override remains.
        *body.lock().unwrap() = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20990508T080000Z\r\nDTSTART:20990508T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".to_string();
        engine.sync_source(&reload().await.unwrap()).await;
        let (moved,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM events WHERE uid = 's#20990508T080000Z'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(moved, 1, "the moved row is kept");
        // Whatever still has the master's uid must not have lost its rule.
        let (rules,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM events WHERE uid = 's' AND rrule IS NULL")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rules, 0);
    }

    #[tokio::test]
    async fn validators_are_not_stored_after_a_failed_item() {
        let port = body_server(Arc::new(Mutex::new(FEED_TWO.to_string())));
        let (engine, pool) = feed_engine(port).await;
        sqlx::raw_sql("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refus''; END';
            CREATE TRIGGER refuse_cours1 BEFORE INSERT ON events FOR EACH ROW WHEN (NEW.uid = 'cours-1') EXECUTE FUNCTION refuse()")
            .execute(&pool)
            .await
            .unwrap();
        let outcome = engine
            .sync_source(
                &sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1")
                    .fetch_one(&pool)
                    .await
                    .unwrap(),
            )
            .await;
        assert_eq!(outcome.failed, 1, "{outcome:?}");
        assert_eq!(
            etag_of(&pool).await,
            None,
            "a 304 would skip the item that failed"
        );
    }

    #[tokio::test]
    async fn validators_are_not_stored_after_a_failed_removal() {
        let body = Arc::new(Mutex::new(FEED_TWO.to_string()));
        let port = body_server(body.clone());
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        engine.sync_source(&reload().await.unwrap()).await;
        // Known state: no validators. Cours-2 leaves the feed and its removal fails.
        sqlx::query("UPDATE sources SET http_etag = NULL WHERE id = 1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refus''; END';
            CREATE TRIGGER refuse_delete BEFORE DELETE ON items FOR EACH ROW EXECUTE FUNCTION refuse()")
            .execute(&pool)
            .await
            .unwrap();
        *body.lock().unwrap() = FEED_TWO
            .split("BEGIN:VEVENT\r\nUID:cours-2")
            .next()
            .unwrap()
            .to_string()
            + "END:VCALENDAR\r\n";
        let outcome = engine.sync_source(&reload().await.unwrap()).await;
        assert!(outcome.error.is_none(), "{outcome:?}");
        assert_eq!(
            etag_of(&pool).await,
            None,
            "the removal must be retried, not skipped by a 304"
        );
    }

    #[tokio::test]
    async fn category_change_forgets_the_validators() {
        let port = body_server(Arc::new(Mutex::new(FEED_TWO.to_string())));
        let (_engine, pool) = feed_engine(port).await;
        sqlx::query("UPDATE sources SET http_etag = 'v', http_last_modified = 'lm' WHERE id = 1")
            .execute(&pool)
            .await
            .unwrap();
        crate::manage::update(&pool, 1, None, Some(Some("Cours")), None, None)
            .await
            .unwrap();
        let (etag, last_modified): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT http_etag, http_last_modified FROM sources WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((etag, last_modified), (None, None));
    }

    #[tokio::test]
    async fn not_modified_keeps_events_and_validators_are_sent_back() {
        let (port, requests) = feed_server();
        let mut cfg = Config::default();
        cfg.paths.data_dir =
            std::env::temp_dir().join(format!("helvyx-http-cache-{}", std::process::id()));
        cfg.notifications.desktop = false;
        cfg.sources.allow_private_ics = true;
        let pool = helvyx_core::testdb::pool().await;
        let url = format!("http://127.0.0.1:{port}/cal.ics");
        sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Moodle', $1)")
            .bind(serde_json::json!({ "url": url }).to_string())
            .execute(&pool)
            .await
            .unwrap();
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        let engine = Engine::new(Arc::new(cfg), pool.clone(), notifier, tx);
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);

        // First sync: full download, validators stored.
        let first = engine.sync_source(&reload().await.unwrap()).await;
        assert_eq!(first.new, 1, "{first:?}");
        let (etag, last_modified): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT http_etag, http_last_modified FROM sources WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(etag.as_deref(), Some("\"v1\""));
        assert_eq!(
            last_modified.as_deref(),
            Some("Mon, 01 Jun 2026 08:00:00 GMT")
        );

        // An event the feed does not list (and that would be removed on a full sync).
        engine
            .upsert(&reload().await.unwrap(), {
                let mut item = IncomingItem::new("gone", "event", "Retiré");
                item.event_uid = Some("gone".into());
                item.start_at = Some(Utc::now() + chrono::Duration::days(3));
                item
            })
            .await
            .unwrap();

        // Second sync: the server answers 304, the feed is not parsed.
        let second = engine.sync_source(&reload().await.unwrap()).await;
        assert!(second.error.is_none(), "{second:?}");
        assert_eq!(second.new + second.updated + second.skipped, 0);
        let sent = requests.lock().unwrap().clone();
        assert!(
            !sent[0].contains("if-none-match"),
            "first request is unconditional"
        );
        assert!(sent[1].contains("if-none-match: \"v1\""), "{}", sent[1]);
        assert!(
            sent[1].contains("if-modified-since: mon, 01 jun 2026 08:00:00 gmt"),
            "{}",
            sent[1]
        );

        let (events,): (i64,) = sqlx::query_as("SELECT count(*) FROM items WHERE source_id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(events, 2, "a 304 must not remove anything");
        let (rows,): (i64,) = sqlx::query_as("SELECT count(*) FROM events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows, 2, "the events row must survive too");
        let (status, last_sync): (String, Option<Stamp>) =
            sqlx::query_as("SELECT last_status, last_sync_at FROM sources WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "ok");
        assert!(last_sync.is_some());
    }

    #[tokio::test]
    async fn unreadable_notice_survives_an_error_and_a_304() {
        // cours-2 keeps its UID but its DTSTART is unreadable: one unreadable event.
        let broken = FEED_TWO.replace("DTSTART:20990502T080000Z", "DTSTART:n-importe-quoi");
        let (port, not_modified) = cached_feed_server(broken);
        let (engine, pool) = feed_engine(port).await;
        let reload =
            || sqlx::query_as::<_, Source>("SELECT * FROM sources WHERE id = 1").fetch_one(&pool);
        let state = |pool: sqlx::PgPool| async move {
            let (status, error, note): (String, Option<String>, Option<String>) = sqlx::query_as(
                "SELECT last_status, last_error, unreadable_note FROM sources WHERE id = 1",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            (status, error, note)
        };
        let notice = Some("1 unreadable event in the feed".to_string());

        // 200: the notice is written.
        let first = engine.sync_source(&reload().await.unwrap()).await;
        assert!(first.error.is_none(), "{first:?}");
        assert_eq!(
            state(pool.clone()).await,
            ("ok".into(), None, notice.clone())
        );

        // Network error: an error, and the notice from the last full read stays.
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        sqlx::query("UPDATE sources SET config = $1 WHERE id = 1")
            .bind(
                serde_json::json!({ "url": format!("http://127.0.0.1:{dead}/cal.ics") })
                    .to_string(),
            )
            .execute(&pool)
            .await
            .unwrap();
        let failed = engine.sync_source(&reload().await.unwrap()).await;
        assert!(failed.error.is_some(), "{failed:?}");
        assert_eq!(state(pool.clone()).await.0, "error");
        assert_eq!(state(pool.clone()).await.2, notice);

        // Back online: 304 with the stored validators. The broken event is still there, so the notice stays.
        sqlx::query("UPDATE sources SET config = $1 WHERE id = 1")
            .bind(
                serde_json::json!({ "url": format!("http://127.0.0.1:{port}/cal.ics") })
                    .to_string(),
            )
            .execute(&pool)
            .await
            .unwrap();
        let second = engine.sync_source(&reload().await.unwrap()).await;
        assert!(second.error.is_none(), "{second:?}");
        assert_eq!(
            not_modified.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the last sync must be the 304"
        );
        assert_eq!(state(pool.clone()).await, ("ok".into(), None, notice));
    }
}

#[cfg(test)]
mod health_cache_tests {
    use super::*;

    #[tokio::test]
    async fn a_sync_clears_the_cached_health_report() {
        let dir = std::env::temp_dir().join(format!("helvyx-health-sync-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.clone();
        cfg.notifications.desktop = false;
        let pool = helvyx_core::testdb::pool().await;
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        let engine = Engine::new(Arc::new(cfg), pool.clone(), notifier, tx);
        // A source of an unknown kind fails at once, without any network access.
        sqlx::query("INSERT INTO sources (kind, name, config, enabled, schedule_hours, created_at) VALUES ('inconnu', 'test', '{}', true, 24, now())")
            .execute(&pool)
            .await
            .unwrap();
        let source: Source = sqlx::query_as("SELECT * FROM sources LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        *engine.health_cache.lock().unwrap() =
            Some((std::time::Instant::now(), engine.health_report().await));
        assert!(engine.health_cache.lock().unwrap().is_some());
        let _ = engine.sync_source(&source).await;
        assert!(
            engine.health_cache.lock().unwrap().is_none(),
            "a finished sync drops the cached report"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn health_report_is_served_from_cache_until_it_expires() {
        let dir = std::env::temp_dir().join(format!("helvyx-health-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.clone();
        cfg.notifications.desktop = false;
        let pool = helvyx_core::testdb::pool().await;
        let (tx, _) = broadcast::channel(4);
        let notifier = Notifier::new(cfg.notifications.clone());
        let engine = Engine::new(Arc::new(cfg), pool, notifier, tx);

        let fresh = engine.health_report().await;
        // A stored report is what the next caller gets, while it is fresh.
        let mut marked = fresh.clone();
        marked.summary = "depuis le cache".into();
        *engine.health_cache.lock().unwrap() = Some((std::time::Instant::now(), marked));
        assert_eq!(engine.health_report().await.summary, "depuis le cache");

        // A refresh ignores the stored report and stores the new one.
        *engine.health_cache.lock().unwrap() = Some((std::time::Instant::now(), fresh.clone()));
        let mut marked2 = fresh.clone();
        marked2.summary = "avant refresh".into();
        *engine.health_cache.lock().unwrap() = Some((std::time::Instant::now(), marked2));
        assert_ne!(
            engine.health_report_refresh().await.summary,
            "avant refresh"
        );
        // Once older than the TTL, it is rebuilt.
        let old = std::time::Instant::now() - HEALTH_TTL - std::time::Duration::from_secs(1);
        let mut stale = fresh.clone();
        stale.summary = "trop vieux".into();
        *engine.health_cache.lock().unwrap() = Some((old, stale));
        assert_ne!(engine.health_report().await.summary, "trop vieux");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod vault_sync_tests {
    use super::*;

    /// A vault of its own, synced for real: files, parser, database.
    struct Vault {
        engine: Engine,
        source: Source,
        dir: PathBuf,
    }

    impl Vault {
        async fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("helvyx-vault-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("notes")).unwrap();
            let mut cfg = Config::default();
            cfg.paths.data_dir = dir.join("data");
            cfg.notifications.desktop = false;
            std::fs::create_dir_all(cfg.blobs_dir()).unwrap();
            let pool = helvyx_core::testdb::pool().await;
            let config = serde_json::json!({ "path": dir.join("notes") }).to_string();
            let source: Source = sqlx::query_as(
                "INSERT INTO sources (id, kind, name, config) VALUES (1, 'local', 'Notes', $1) RETURNING *",
            )
            .bind(config)
            .fetch_one(&pool)
            .await
            .unwrap();
            let (tx, _) = broadcast::channel(4);
            let notifier = Notifier::new(cfg.notifications.clone());
            let engine = Engine::new(Arc::new(cfg), pool, notifier, tx);
            Self {
                engine,
                source,
                dir,
            }
        }

        fn write(&self, note: &str, text: &str) {
            std::fs::write(self.dir.join("notes").join(note), text).unwrap();
        }

        async fn sync(&self) -> SyncOutcome {
            let outcome = self.engine.sync_source(&self.source).await;
            assert_eq!((&outcome.error, outcome.failed), (&None, 0));
            outcome
        }

        async fn run(&self, sql: &str) {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&self.engine.pool)
                .await
                .unwrap();
        }

        /// Id, title, status, day it is due.
        async fn tasks(&self) -> Vec<(i64, String, String, String)> {
            sqlx::query_as(
                "SELECT id, title, status, to_char(due_at AT TIME ZONE 'Europe/Zurich', 'DD.MM')
                 FROM tasks ORDER BY id",
            )
            .fetch_all(&self.engine.pool)
            .await
            .unwrap()
        }

        async fn tasks_without_date(&self) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM tasks WHERE due_at IS NULL")
                .fetch_one(&self.engine.pool)
                .await
                .unwrap()
        }

        /// Id, and whether the line is gone from its note.
        async fn missing(&self) -> Vec<(i64, bool)> {
            sqlx::query_as("SELECT id, source_missing_since IS NOT NULL FROM tasks ORDER BY id")
                .fetch_all(&self.engine.pool)
                .await
                .unwrap()
        }
    }

    impl Drop for Vault {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn row(id: i64, title: &str, status: &str, due: &str) -> (i64, String, String, String) {
        (id, title.into(), status.into(), due.into())
    }

    #[tokio::test]
    async fn two_tasks_with_the_same_title_are_both_imported_once() {
        let vault = Vault::new("twins").await;
        vault.write(
            "Home.md",
            "- [ ] Rapport 📅 2099-12-08\n- [ ] Rapport 📅 2099-12-15",
        );
        vault.sync().await;
        let first = vault.tasks().await;
        assert_eq!(
            first,
            [
                row(1, "Rapport", "open", "08.12"),
                row(2, "Rapport", "open", "15.12")
            ]
        );
        let again = vault.sync().await;
        assert_eq!((again.new, again.updated), (0, 0), "nothing changed");
        assert_eq!(vault.tasks().await, first);
    }

    #[tokio::test]
    async fn the_next_occurrence_is_a_new_task_and_the_ticked_one_is_done() {
        let vault = Vault::new("repeat").await;
        vault.write("Home.md", "- [ ] Rapport 🔁 every week 📅 2099-12-08");
        vault.sync().await;
        vault.write(
            "Home.md",
            "- [ ] Rapport 🔁 every week 📅 2099-12-15\n- [x] Rapport 🔁 every week 📅 2099-12-08 ✅ 2099-12-07",
        );
        vault.sync().await;
        let mut tasks = vault.tasks().await;
        assert_eq!(
            tasks,
            [
                row(1, "Rapport", "done", "08.12"),
                row(2, "Rapport", "open", "15.12")
            ]
        );
        // The user takes the ticked line out: the open task keeps its state.
        vault.write("Home.md", "- [ ] Rapport 🔁 every week 📅 2099-12-15");
        vault.sync().await;
        assert_eq!(vault.tasks().await, tasks);
        assert_eq!(vault.missing().await, [(1, false), (2, false)]);
        vault.write("Home.md", "- [x] Rapport 🔁 every week 📅 2099-12-15");
        vault.sync().await;
        tasks[1].2 = "done".into();
        assert_eq!(vault.tasks().await, tasks);
    }

    /// Rows as 0.3.3.1 wrote them for the same note (keys from its own test and rule).
    #[tokio::test]
    async fn an_update_from_0_3_3_1_keeps_every_task() {
        let vault = Vault::new("upgrade").await;
        let line =
            "- [ ] Rendre le dossier 📅 2099-12-16 🔁 every week\n- [x] Fini ⏫ 📅 2099-12-17";
        vault.write("Home.md", line);
        let fini = hex::encode(&Sha256::digest("fini ⏫".as_bytes())[..8]);
        let mut old = IncomingItem::new(format!("Home.md#todo-{fini}"), "task", "Fini ⏫");
        old.due_at = Some("2099-12-17T22:59:00Z".parse().unwrap());
        old.done = true;
        old.body_md = Some("Depuis la note « Home.md ».".into());
        vault
            .run(&format!(
                "INSERT INTO items (id, source_id, external_id, kind, title, body_md, due_at, content_hash)
                 VALUES (101, 1, 'Home.md#todo-98b3adec704742aa', 'task', 'Rendre le dossier',
                         'Depuis la note « Home.md ».', '2099-12-16T22:59:00Z', 'x'),
                        (102, 1, '{}', 'task', 'Fini ⏫', 'Depuis la note « Home.md ».',
                         '2099-12-17T22:59:00Z', '{}')",
                old.external_id,
                content_hash(&old)
            ))
            .await;
        // The first task has a date the user chose; the second was ticked in the note, then
        // reopened in Helvyx.
        vault
            .run(
                "INSERT INTO tasks (id, item_id, title, due_at, source_due_at, due_all_day, managed_by_source)
                 VALUES (901, 101, 'Rendre le dossier', '2099-12-20T22:59:00Z', '2099-12-16T22:59:00Z', true, false),
                        (902, 102, 'Fini ⏫', '2099-12-17T22:59:00Z', '2099-12-17T22:59:00Z', true, true)",
            )
            .await;
        for _ in 0..2 {
            vault.sync().await;
            assert_eq!(
                vault.tasks().await,
                [
                    row(901, "Rendre le dossier", "open", "20.12"),
                    row(902, "Fini", "open", "17.12"),
                ]
            );
        }
    }

    #[tokio::test]
    async fn a_line_that_disappears_is_marked_and_comes_back() {
        let vault = Vault::new("gone").await;
        let both = "- [ ] A 📅 2099-12-08\n- [ ] B 📅 2099-12-09";
        vault.write("Home.md", both);
        vault.sync().await;
        vault.run("UPDATE items SET status = 'sorted'").await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        for _ in 0..2 {
            vault.sync().await;
            assert_eq!(vault.missing().await, [(1, false), (2, true)]);
        }
        assert_eq!(vault.tasks().await[1], row(2, "B", "open", "09.12"));
        let inbox: Vec<String> =
            sqlx::query_scalar("SELECT status FROM items WHERE kind = 'task' ORDER BY id")
                .fetch_all(&vault.engine.pool)
                .await
                .unwrap();
        assert_eq!(inbox, ["sorted", "new"], "the user is asked");
        vault.write("Home.md", both);
        vault.sync().await;
        assert_eq!(vault.missing().await, [(1, false), (2, false)]);
        // A date taken out is not a line taken out.
        vault.write("Home.md", "- [ ] A\n- [ ] B 📅 2099-12-09");
        vault.sync().await;
        assert_eq!(vault.missing().await, [(1, false), (2, false)]);
        assert_eq!(vault.tasks_without_date().await, 1);
    }

    #[tokio::test]
    async fn a_folder_that_was_not_read_marks_nothing() {
        let vault = Vault::new("unread").await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        vault.sync().await;
        // Unmounted disk: the folder is there, empty.
        std::fs::remove_file(vault.dir.join("notes/Home.md")).unwrap();
        vault.sync().await;
        assert_eq!(vault.missing().await, [(1, false)]);
        // A note that cannot be read, next to one that can.
        vault.write("Autre.md", "Texte");
        std::os::unix::fs::symlink("/nowhere", vault.dir.join("notes/lien.md")).unwrap();
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        use std::os::unix::fs::PermissionsExt;
        let locked = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(vault.dir.join("notes/Home.md"), locked).unwrap();
        vault.sync().await;
        assert_eq!(vault.missing().await, [(1, false)]);
        // The note itself is deleted.
        std::fs::remove_file(vault.dir.join("notes/Home.md")).unwrap();
        vault.sync().await;
        assert_eq!(vault.missing().await, [(1, true)]);
    }

    #[tokio::test]
    async fn an_edited_or_moved_line_keeps_its_task() {
        let vault = Vault::new("edit").await;
        vault.write("Home.md", "- [ ] Rapport 📅 2099-12-08");
        vault.sync().await;
        vault.write(
            "Home.md",
            "- [ ] Rapport final ⏫ ⏳ 2099-12-06 📅 2099-12-08",
        );
        vault.sync().await;
        let tasks = [row(1, "Rapport final", "open", "08.12")];
        assert_eq!(vault.tasks().await, tasks);
        let (priority, scheduled): (i64, String) =
            sqlx::query_as("SELECT priority, scheduled_date::text FROM tasks")
                .fetch_one(&vault.engine.pool)
                .await
                .unwrap();
        assert_eq!((priority, scheduled.as_str()), (2, "2099-12-06"));
        std::fs::rename(
            vault.dir.join("notes/Home.md"),
            vault.dir.join("notes/Ailleurs.md"),
        )
        .unwrap();
        vault.sync().await;
        assert_eq!(vault.tasks().await, tasks);
        assert_eq!(vault.missing().await, [(1, false)]);
        // An edit in Helvyx wins over the note.
        vault
            .run("UPDATE tasks SET title = 'Le mien', priority = 3, managed_by_source = false")
            .await;
        vault.write("Ailleurs.md", "- [ ] Rapport final 🔽 📅 2099-12-08");
        vault.sync().await;
        let mine: (String, i64) = sqlx::query_as("SELECT title, priority FROM tasks")
            .fetch_one(&vault.engine.pool)
            .await
            .unwrap();
        assert_eq!(mine, ("Le mien".into(), 3));
    }

    /// #196: the state is in its column, not in a label: the labels stay as they are, the user's own too.
    #[tokio::test]
    async fn a_missing_line_changes_no_label() {
        let vault = Vault::new("no-label").await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        vault.sync().await;
        let mine = r#"["absente de la note","obsidian"]"#;
        vault
            .run(&format!(
                "UPDATE tasks SET labels = '{mine}', managed_by_source = false"
            ))
            .await;
        for (text, missing) in [("Texte", true), ("- [ ] A 📅 2099-12-08", false)] {
            vault.write("Home.md", text);
            vault.sync().await;
            assert_eq!(vault.missing().await, [(1, missing)]);
            let labels: String = sqlx::query_scalar("SELECT labels FROM tasks")
                .fetch_one(&vault.engine.pool)
                .await
                .unwrap();
            assert_eq!(labels, mine);
        }
    }

    /// #199: the sign of the priority is a part of the key, so no key and no date is left to follow.
    #[tokio::test]
    async fn a_line_keeps_its_task_when_its_date_and_its_priority_change_together() {
        let vault = Vault::new("date-priority").await;
        vault.write("Home.md", "- [ ] Report 📅 2099-01-10");
        vault.sync().await;
        vault.write("Home.md", "- [ ] Report ⏫ 📅 2099-01-12");
        vault.sync().await;
        assert_eq!(vault.tasks().await, [row(1, "Report", "open", "12.01")]);
        assert_eq!(vault.missing().await, [(1, false)]);
        // Finished here, then another line with the same title in its place: a new round, not the old one.
        vault.run("UPDATE tasks SET status = 'done'").await;
        vault.write("Home.md", "- [ ] Report 🔽 📅 2099-01-19");
        vault.sync().await;
        let tasks = [
            row(1, "Report", "done", "12.01"),
            row(2, "Report", "open", "19.01"),
        ];
        assert_eq!(vault.tasks().await, tasks);
    }

    /// Two lines with the same title: a line that may be either takes none of the two tasks.
    #[tokio::test]
    async fn a_line_that_may_be_either_of_two_tasks_makes_a_third() {
        let vault = Vault::new("same-title").await;
        vault.write(
            "Home.md",
            "- [ ] Report 📅 2099-01-10\n- [ ] Report ⏫ 📅 2099-01-20",
        );
        vault.sync().await;
        let mut tasks = vec![
            row(1, "Report", "open", "10.01"),
            row(2, "Report", "open", "20.01"),
        ];
        assert_eq!(vault.tasks().await, tasks);
        // One line is left, and nothing says which.
        vault.write("Home.md", "- [ ] Report 🔺 📅 2099-01-30");
        vault.sync().await;
        tasks.push(row(3, "Report", "open", "30.01"));
        assert_eq!(vault.tasks().await, tasks);
        assert_eq!(vault.missing().await, [(1, true), (2, true), (3, false)]);
    }

    #[tokio::test]
    async fn two_lines_with_the_same_title_keep_their_tasks_when_the_priorities_change() {
        let vault = Vault::new("same-title-priorities").await;
        vault.write(
            "Home.md",
            "- [ ] Report 📅 2099-01-10\n- [ ] Report ⏫ 📅 2099-01-20",
        );
        vault.sync().await;
        vault.write(
            "Home.md",
            "- [ ] Report 🔽 📅 2099-01-10\n- [ ] Report 📅 2099-01-20",
        );
        for _ in 0..2 {
            vault.sync().await;
            let tasks = [
                row(1, "Report", "open", "10.01"),
                row(2, "Report", "open", "20.01"),
            ];
            assert_eq!(vault.tasks().await, tasks);
            assert_eq!(vault.missing().await, [(1, false), (2, false)]);
        }
    }

    /// A finished or retired task keeps its day: the line on another day is a new round, unless it is ticked.
    #[tokio::test]
    async fn a_finished_task_never_takes_a_new_deadline() {
        let vault = Vault::new("new-round").await;
        vault.write("Home.md", "- [ ] Report 📅 2099-01-10");
        vault.sync().await;
        vault
            .run("UPDATE tasks SET status = 'done', done_at = now()")
            .await;
        vault.write("Home.md", "Texte");
        vault.sync().await;
        vault.write("Home.md", "- [ ] Report 📅 2099-01-17");
        let mut tasks = vec![
            row(1, "Report", "done", "10.01"),
            row(2, "Report", "open", "17.01"),
        ];
        for _ in 0..2 {
            vault.sync().await;
            assert_eq!(vault.tasks().await, tasks);
            assert_eq!(vault.missing().await, [(1, false), (2, false)]);
        }
        vault
            .run("UPDATE tasks SET status = 'dismissed', dismissed_at = now() WHERE id = 2")
            .await;
        vault.write("Home.md", "- [ ] Report 📅 2099-01-24");
        vault.sync().await;
        tasks[1].2 = "dismissed".into();
        tasks.push(row(3, "Report", "open", "24.01"));
        assert_eq!(vault.tasks().await, tasks);
        // Ticked, then its date corrected: the same task.
        vault.write("Home.md", "- [x] Report 📅 2099-01-24");
        vault.sync().await;
        vault.write("Home.md", "- [x] Report 📅 2099-01-25");
        vault.sync().await;
        tasks[2] = row(3, "Report", "done", "25.01");
        assert_eq!(vault.tasks().await, tasks);
    }

    #[tokio::test]
    async fn a_cancelled_line_retires_its_task_and_creates_none() {
        let vault = Vault::new("cancel").await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08\n- [-] B 📅 2099-12-08");
        vault.sync().await;
        assert_eq!(vault.tasks().await, [row(1, "A", "open", "08.12")]);
        vault.write("Home.md", "- [-] A 📅 2099-12-08 ❌ 2099-12-01");
        vault.sync().await;
        assert_eq!(vault.tasks().await, [row(1, "A", "dismissed", "08.12")]);
    }

    #[tokio::test]
    async fn a_task_reopened_in_helvyx_stays_open_when_its_ticked_line_is_edited() {
        let vault = Vault::new("reopen").await;
        vault.write("Home.md", "- [x] A 📅 2099-12-08");
        vault.sync().await;
        assert_eq!(vault.tasks().await[0].2, "done");
        vault
            .run("UPDATE tasks SET status = 'open', done_at = NULL")
            .await;
        vault.write("Home.md", "# Partie\n- [x] A ⏫ 📅 2099-12-08");
        vault.sync().await;
        assert_eq!(vault.tasks().await[0].2, "open");
    }

    #[tokio::test]
    async fn the_category_and_label_of_a_note_task_are_kept_and_never_doubled() {
        let categories = async |vault: &Vault| -> Vec<(String, Option<String>)> {
            sqlx::query_as("SELECT title, category FROM tasks ORDER BY id")
                .fetch_all(&vault.engine.pool)
                .await
                .unwrap()
        };
        let labels = async |vault: &Vault| -> Vec<String> {
            sqlx::query_scalar("SELECT labels FROM tasks ORDER BY id")
                .fetch_all(&vault.engine.pool)
                .await
                .unwrap()
        };
        let is = |title: &str, category: &str| (title.to_string(), Some(category.to_string()));
        // The tests run in English. A hub with neither name: the language decides.
        let mut vault = Vault::new("category").await;
        vault.run("DELETE FROM categories").await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "School")]);
        assert_eq!(labels(&vault).await, [r#"["obsidian","due"]"#]);

        // A hub filled by an older version, which always wrote French; its list says "School".
        for table in ["items", "tasks"] {
            vault
                .run(&format!(
                    "UPDATE {table} SET category = 'École', labels = replace(labels, 'due', 'échéance')
                     WHERE title = 'A'"
                ))
                .await;
        }
        vault
            .run("INSERT INTO categories (name, color, rules) VALUES ('School', '#123456', '[]')")
            .await;
        // The line changes too, so the row is written again.
        vault.write("Home.md", "- [ ] A 📅 2099-12-09");
        vault.sync().await;
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "École")]);
        assert_eq!(labels(&vault).await, [r#"["obsidian","échéance"]"#]);
        // The tag of the note is the label in the other language: one is enough.
        vault.write(
            "Home.md",
            "- [ ] A 📅 2099-12-09\n- [ ] B #échéance 📅 2099-12-10",
        );
        vault.sync().await;
        assert_eq!(
            categories(&vault).await,
            [is("A", "École"), is("B", "École")]
        );
        assert_eq!(
            labels(&vault).await,
            [r#"["obsidian","échéance"]"#, r#"["obsidian","due"]"#]
        );

        // The category of the source wins, for every open task.
        vault.source.config =
            serde_json::json!({ "path": vault.dir.join("notes"), "category": "Work" }).to_string();
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "Work"), is("B", "Work")]);

        // The source loses it again: the tasks keep it, with their line as it was and with a new date.
        vault.source.config = serde_json::json!({ "path": vault.dir.join("notes") }).to_string();
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "Work"), is("B", "Work")]);
        vault.write(
            "Home.md",
            "- [ ] A 📅 2099-12-11\n- [ ] B #échéance 📅 2099-12-10",
        );
        vault.sync().await;
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "Work"), is("B", "Work")]);

        // No task yet, but the hub has the category.
        let vault = Vault::new("category-list").await;
        vault.run("DELETE FROM categories").await;
        vault
            .run("INSERT INTO categories (name, color, rules) VALUES ('École', '#123456', '[]')")
            .await;
        vault.write("Home.md", "- [ ] A 📅 2099-12-08");
        vault.sync().await;
        assert_eq!(categories(&vault).await, [is("A", "École")]);
    }

    impl Vault {
        fn write_pdf(&self, name: &str, text: &str) {
            let bytes = pdf_text::pdf(&[(50, 700, text)]);
            std::fs::write(self.dir.join("notes").join(name), bytes).unwrap();
        }

        async fn texts(&self) -> Vec<(String, Option<String>)> {
            sqlx::query_as("SELECT title, body_md FROM items ORDER BY title")
                .fetch_all(&self.engine.pool)
                .await
                .unwrap()
        }

        /// PDF files that a sync has read, with or without a text.
        async fn read(&self) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM items WHERE raw LIKE '{\"pdf_text\":%'")
                .fetch_one(&self.engine.pool)
                .await
                .unwrap()
        }

        /// The whole row, its place on the disk, its documents and the notifications.
        async fn everything(&self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT ctid::text || xmin::text || row_to_json(items)::text FROM items
                 UNION ALL SELECT row_to_json(documents)::text FROM documents
                 UNION ALL SELECT row_to_json(notifications)::text FROM notifications",
            )
            .fetch_all(&self.engine.pool)
            .await
            .unwrap()
        }
    }

    fn text(title: &str, body: Option<&str>) -> (String, Option<String>) {
        (title.into(), body.map(String::from))
    }

    #[tokio::test]
    async fn an_old_pdf_gets_its_text_and_nothing_else_changes() {
        const REST: &str =
            "SELECT (to_jsonb(items) - 'body_md' - 'raw' - 'search')::text FROM items";
        let vault = Vault::new("pdf-text").await;
        vault.write_pdf("cours.pdf", "photosynthese");
        vault.sync().await;
        // As an earlier version of Helvyx left it.
        vault
            .run("UPDATE items SET body_md = NULL, raw = NULL")
            .await;
        let rest = || sqlx::query_scalar::<_, String>(REST).fetch_one(&vault.engine.pool);
        let before = rest().await.unwrap();
        let outcome = vault.sync().await;
        assert_eq!((outcome.new, outcome.updated, outcome.skipped), (0, 0, 1));
        assert_eq!(
            vault.texts().await,
            [text("cours.pdf", Some("photosynthese"))]
        );
        assert_eq!(rest().await.unwrap(), before);

        let before = vault.everything().await;
        assert_eq!(before.len(), 2, "one item, one document, no notification");
        vault.sync().await;
        vault.engine.sync_all().await;
        assert_eq!(vault.everything().await, before);
    }

    #[tokio::test]
    async fn a_new_content_never_keeps_the_text_of_the_old_one() {
        let vault = Vault::new("pdf-change").await;
        vault.write_pdf("cours.pdf", "ancien");
        vault.sync().await;
        assert_eq!(vault.texts().await, [text("cours.pdf", Some("ancien"))]);
        vault.write_pdf("cours.pdf", "nouveau");
        // Before any file is read.
        let guard = vault.engine.lock_sync().await.unwrap();
        vault.engine.sync_source_inner(&guard, &vault.source).await;
        assert_eq!(vault.texts().await, [text("cours.pdf", None)]);
        vault.engine.read_pdf_texts(&guard, 10).await;
        assert_eq!(vault.texts().await, [text("cours.pdf", Some("nouveau"))]);
    }

    #[tokio::test]
    async fn a_text_is_not_written_on_an_item_that_changed_meanwhile() {
        for change in [
            "UPDATE items SET status = 'trashed'",
            "UPDATE items SET status = 'purged'",
            "INSERT INTO documents (item_id, title, path, mime, sha256, size)
             SELECT id, 'cours.pdf', 'p', 'application/pdf', 'other', 1 FROM items",
        ] {
            let vault = Vault::new("pdf-race").await;
            vault.write_pdf("cours.pdf", "photosynthese");
            let guard = vault.engine.lock_sync().await.unwrap();
            vault.engine.sync_source_inner(&guard, &vault.source).await;
            // The row is held, so the text is read and its update waits for the change.
            let mut tx = vault.engine.pool.begin().await.unwrap();
            sqlx::query("SELECT id FROM items FOR UPDATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let other = async {
                loop {
                    let waits: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                         WHERE datname = current_database() AND wait_event_type = 'Lock')",
                    )
                    .fetch_one(&vault.engine.pool)
                    .await
                    .unwrap();
                    if waits {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                sqlx::query(change).execute(&mut *tx).await.unwrap();
                sqlx::query("UPDATE items SET priority = priority")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            };
            tokio::join!(vault.engine.read_pdf_texts(&guard, 10), other);
            assert_eq!(vault.texts().await, [text("cours.pdf", None)], "{change}");
            assert_eq!(vault.read().await, 0, "{change}");
        }
    }

    #[tokio::test]
    async fn pdf_files_are_read_a_few_at_a_time_and_a_bad_one_only_once() {
        let vault = Vault::new("pdf-many").await;
        for i in 0..10 {
            vault.write_pdf(&format!("{i}.pdf"), "photosynthese");
        }
        std::fs::write(vault.dir.join("notes/bad.pdf"), "%PDF-1.7 broken").unwrap();
        let guard = vault.engine.lock_sync().await.unwrap();
        vault.engine.sync_source_inner(&guard, &vault.source).await;
        // The newest file is read first: the bad one comes before all the others.
        vault
            .run("UPDATE documents SET id = id + 100 WHERE title = 'bad.pdf'")
            .await;
        vault.engine.read_pdf_texts(&guard, 10).await;
        assert_eq!(vault.read().await, 10);
        vault.engine.read_pdf_texts(&guard, 10).await;
        assert_eq!(vault.read().await, 11);
        drop(guard);
        let texts = vault.texts().await;
        let without: Vec<_> = texts.iter().filter(|(_, body)| body.is_none()).collect();
        assert_eq!(without, [&text("bad.pdf", None)]);
        let before = vault.everything().await;
        vault.sync().await;
        assert_eq!(vault.everything().await, before, "not tried again");
    }

    #[tokio::test]
    async fn a_stopped_reading_is_tried_three_times_for_each_content() {
        let vault = Vault::new("pdf-retry").await;
        let file = vault.dir.join("notes/slow.pdf");
        let state = || {
            sqlx::query_scalar::<_, String>("SELECT raw FROM items").fetch_one(&vault.engine.pool)
        };
        std::fs::write(&file, pdf_text::endless()).unwrap();
        vault.sync().await;
        let first = state().await.unwrap();
        vault.sync().await;
        let second = state().await.unwrap();
        assert_ne!(first, second);

        // A new content starts again: its first two tries are not the last one.
        let mut other = pdf_text::endless();
        other.push(b'\n');
        std::fs::write(&file, other).unwrap();
        let mut states = Vec::new();
        for _ in 0..4 {
            vault.sync().await;
            states.push(state().await.unwrap());
        }
        assert!(
            states[0] != states[1] && states[1] != states[2],
            "{states:?}"
        );
        assert_eq!(states[2], states[3], "final after three tries");
        let before = vault.everything().await;
        vault.sync().await;
        assert_eq!(vault.everything().await, before, "not read again");
    }

    #[tokio::test]
    async fn a_file_to_try_again_comes_after_the_new_ones() {
        let vault = Vault::new("pdf-retry-order").await;
        std::fs::write(vault.dir.join("notes/slow.pdf"), pdf_text::endless()).unwrap();
        vault.sync().await;
        vault.write_pdf("cours.pdf", "photosynthese");
        let guard = vault.engine.lock_sync().await.unwrap();
        vault.engine.sync_source_inner(&guard, &vault.source).await;
        // The newest file is read first, except one that was stopped before.
        vault
            .run("UPDATE documents SET id = id + 100 WHERE title = 'slow.pdf'")
            .await;
        vault.engine.read_pdf_texts(&guard, 1).await;
        assert_eq!(
            vault.texts().await,
            [
                text("cours.pdf", Some("photosynthese")),
                text("slow.pdf", None)
            ]
        );
    }
}
