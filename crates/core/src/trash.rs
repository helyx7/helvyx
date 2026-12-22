//! Trash bin and "À décider" inbox rules shared by the API and the worker.
//!
//! Synced rows (their source still has them) are never hard-deleted: the next
//! sync would recreate them. "Delete for good" leaves a tombstone
//! (`purged = 1`, plus `hidden = 1` / `status = 'dismissed'`) that no list
//! shows. Manual rows are really deleted. The sync never writes
//! `trashed_at`, `decided_at`, `archived`, `purged` or `hidden`.

use crate::task::{TaskAction, TaskState, TaskStatus, transition};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::PgPool;

/// Trashed rows older than this are deleted for good by the worker.
pub const PURGE_DAYS: i64 = 30;
/// Default window of the past-events inbox.
pub const INBOX_DEFAULT_DAYS: i64 = 14;
/// Maximum window of the past-events inbox.
pub const INBOX_MAX_DAYS: i64 = 60;
/// Done tasks stay in the lists (struck through) for this many hours.
pub const RECENT_DONE_HOURS: i64 = 24;

/// Events that ended in the window and wait for a decision (an all-day event
/// without an end lasts one day). Table alias `e`;
/// `$1` = now, `$2` = the start of the window (RFC 3339).
pub const PAST_EVENT_FILTER: &str = "e.rrule IS NULL AND e.hidden = 0 AND e.purged = 0
    AND e.archived = 0 AND e.trashed_at IS NULL AND e.decided_at IS NULL
    AND (CASE WHEN e.end_at IS NULL AND e.all_day = 1 THEN e.start_at + interval '1 day'
              ELSE coalesce(e.end_at, e.start_at) END) < $1
    AND (CASE WHEN e.end_at IS NULL AND e.all_day = 1 THEN e.start_at + interval '1 day'
              ELSE coalesce(e.end_at, e.start_at) END) >= $2
    AND NOT EXISTS (SELECT 1 FROM tasks t
                    WHERE t.event_id = e.id OR (e.item_id IS NOT NULL AND t.item_id = e.item_id))";

/// `(past events in the default inbox window, trashed tasks + events)`.
pub async fn counts(pool: &PgPool) -> Result<(i64, i64)> {
    let now = chrono::Utc::now();
    let since = now - chrono::Duration::days(INBOX_DEFAULT_DAYS);
    let (past,): (i64,) = sqlx::query_as(&format!(
        "SELECT count(*) FROM events e WHERE {PAST_EVENT_FILTER}"
    ))
    .bind(now)
    .bind(since)
    .fetch_one(pool)
    .await?;
    let (trash,): (i64,) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM tasks WHERE trashed_at IS NOT NULL AND purged = 0)
              + (SELECT count(*) FROM events WHERE trashed_at IS NOT NULL AND purged = 0)
              + (SELECT count(*) FROM items WHERE status = 'trashed')",
    )
    .fetch_one(pool)
    .await?;
    Ok((past, trash))
}

async fn cancel_pending(db: impl sqlx::PgExecutor<'_>, prefix: &str, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM notifications WHERE status = 'pending' AND dedupe_key LIKE $1")
        .bind(format!("{prefix}:{id}:%"))
        .execute(db)
        .await?;
    Ok(())
}

/// May the API delete this row for good? Only what the Corbeille shows: trashed
/// rows, archived events, done and retired tasks. `None` when the row does not
/// exist (or is already a tombstone) or the kind is unknown.
pub async fn can_delete_for_good(pool: &PgPool, kind: &str, id: i64) -> Result<Option<bool>> {
    let row: Option<(bool,)> = match kind {
        "task" => sqlx::query_as(
            "SELECT (trashed_at IS NOT NULL OR status IN ('done', 'dismissed')) FROM tasks WHERE id = $1 AND purged = 0",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?,
        "event" => sqlx::query_as(
            "SELECT (trashed_at IS NOT NULL OR archived = 1) FROM events WHERE id = $1 AND purged = 0",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?,
        "item" => sqlx::query_as("SELECT (status = 'trashed') FROM items WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?,
        _ => None,
    };
    Ok(row.map(|(ok,)| ok))
}

/// Delete a task for good: manual rows disappear, source rows keep a tombstone.
pub async fn delete_task_for_good(pool: &PgPool, id: i64) -> Result<bool> {
    let mut tx = pool.begin().await?;
    // FOR UPDATE: the status must not change between the read and the write.
    let Some((origin, status, trashed_at, due_at)): Option<(String, TaskStatus, _, _)> =
        sqlx::query_as(
            "SELECT origin, status, trashed_at, due_at FROM tasks WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(false);
    };
    cancel_pending(&mut *tx, "task", id).await?;
    if origin == "manual" {
        sqlx::query("DELETE FROM tasks WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    } else {
        let state = TaskState::new(status, trashed_at, due_at);
        let status = transition(&state, TaskAction::DeleteForGood, Utc::now())?;
        sqlx::query(
            "UPDATE tasks SET purged = 1, trashed_at = NULL, remind_at = NULL, status = $1,
             managed_by_source = 0 WHERE id = $2",
        )
        .bind(status)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Delete an event for good: manual rows disappear, synced rows keep a tombstone.
pub async fn delete_event_for_good(pool: &PgPool, id: i64) -> Result<bool> {
    let Some((manual,)): Option<(i64,)> = sqlx::query_as("SELECT manual FROM events WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
    else {
        return Ok(false);
    };
    cancel_pending(pool, "event", id).await?;
    if manual != 0 {
        sqlx::query("DELETE FROM events WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await?;
    } else {
        sqlx::query("UPDATE events SET purged = 1, hidden = 1, trashed_at = NULL, archived = 0 WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(true)
}

/// Delete an inbox item for good: its source still has it, so the row stays as
/// a tombstone (`status = 'purged'`) that no list shows and sync never revives.
pub async fn delete_item_for_good(pool: &PgPool, id: i64) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE items SET status = 'purged', trashed_at = NULL WHERE id = $1 AND status = 'trashed'",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Empty the trash (trashed rows only). Returns how many rows went away.
pub async fn empty(pool: &PgPool) -> Result<usize> {
    purge_older_than(pool, "1 = 1").await
}

/// Worker tick: trash older than [`PURGE_DAYS`] goes for good.
pub async fn purge_expired(pool: &PgPool) -> Result<usize> {
    purge_expired_after(pool, PURGE_DAYS).await
}

/// Trash older than `days` goes for good (the setting `trash_days`, #54).
pub async fn purge_expired_after(pool: &PgPool, days: i64) -> Result<usize> {
    purge_older_than(
        pool,
        &format!("trashed_at < now() - interval '{days} days'"),
    )
    .await
}

async fn purge_older_than(pool: &PgPool, cond: &str) -> Result<usize> {
    let mut count = 0;
    let tasks: Vec<(i64,)> = sqlx::query_as(&format!(
        "SELECT id FROM tasks WHERE trashed_at IS NOT NULL AND purged = 0 AND {cond}"
    ))
    .fetch_all(pool)
    .await?;
    for (id,) in tasks {
        count += delete_task_for_good(pool, id).await? as usize;
    }
    let events: Vec<(i64,)> = sqlx::query_as(&format!(
        "SELECT id FROM events WHERE trashed_at IS NOT NULL AND purged = 0 AND {cond}"
    ))
    .fetch_all(pool)
    .await?;
    for (id,) in events {
        count += delete_event_for_good(pool, id).await? as usize;
    }
    let items: Vec<(i64,)> = sqlx::query_as(&format!(
        "SELECT id FROM items WHERE status = 'trashed' AND {cond}"
    ))
    .fetch_all(pool)
    .await?;
    for (id,) in items {
        count += delete_item_for_good(pool, id).await? as usize;
    }
    Ok(count)
}

/// Auto-archive (#23): past events that ended more than `days` ago and were
/// never decided go to the Corbeille › Archivés, restorable. Recurring events,
/// events already linked to a task and hidden ones are left alone.
pub async fn archive_past_events(pool: &PgPool, now: DateTime<Utc>, days: i64) -> Result<usize> {
    let cutoff = now - chrono::Duration::days(days);
    let ids: Vec<(i64,)> = sqlx::query_as(&format!(
        "SELECT e.id FROM events e WHERE {PAST_EVENT_FILTER}"
    ))
    .bind(cutoff)
    .bind(DateTime::UNIX_EPOCH)
    .fetch_all(pool)
    .await?;
    for (id,) in &ids {
        sqlx::query("UPDATE events SET archived = 1, decided_at = $1 WHERE id = $2")
            .bind(now)
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    async fn pool() -> PgPool {
        let pool = crate::testdb::pool().await;
        pool
    }

    #[tokio::test]
    async fn only_old_undecided_one_off_events_are_archived() {
        let pool = pool().await;
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let ago = |d: i64| now - chrono::Duration::days(d);
        for (uid, end, rrule) in [
            ("old", ago(3), None),
            ("recent", ago(1), None),
            ("series", ago(3), Some("FREQ=WEEKLY")),
        ] {
            sqlx::query(
                "INSERT INTO events (uid, title, start_at, end_at, rrule) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(uid)
            .bind(uid)
            .bind(ago(3))
            .bind(end)
            .bind(rrule)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO events (uid, title, start_at, end_at) VALUES ('linked', 'L', $1, $2)",
        )
        .bind(ago(3))
        .bind(ago(3))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO tasks (title, event_id) VALUES ('Préparer', (SELECT id FROM events WHERE uid = 'linked'))")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(archive_past_events(&pool, now, 2).await.unwrap(), 1);
        let archived: Vec<(String,)> = sqlx::query_as("SELECT uid FROM events WHERE archived = 1")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(archived, vec![("old".to_string(),)]);
        // Second run: nothing new.
        assert_eq!(archive_past_events(&pool, now, 2).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn trash_waits_the_configured_days() {
        let pool = pool().await;
        for (title, days) in [("ancienne", 40), ("récente", 10)] {
            sqlx::query(
                "INSERT INTO tasks (title, origin, trashed_at) VALUES ($1, 'manual',
                 now() + $2::interval)",
            )
            .bind(title)
            .bind(format!("-{days} days"))
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(purge_expired_after(&pool, 30).await.unwrap(), 1);
        let left: Vec<(String,)> = sqlx::query_as("SELECT title FROM tasks")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(left, vec![("récente".to_string(),)]);
    }
}
