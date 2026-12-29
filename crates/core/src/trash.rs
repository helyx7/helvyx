//! Trash bin and "À décider" inbox rules shared by the API and the worker.
//!
//! Synced rows (their source still has them) are never hard-deleted: the next
//! sync would recreate them. "Delete for good" leaves a tombstone
//! (`purged = true`, plus `hidden = true` / `status = 'dismissed'`) that no list
//! shows. Manual rows are really deleted. The sync never writes
//! `trashed_at`, `decided_at`, `archived`, `purged` or `hidden`.

use crate::task::{TaskAction, TaskState, TaskStatus, transition};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

/// Trashed rows older than this are deleted for good by the worker.
pub const PURGE_DAYS: i64 = 30;
/// History of the notes: a version older than this goes for good.
pub const NOTE_VERSION_DAYS: i32 = 180;
/// History of the notes: only the newest ones of each note stay.
pub const NOTE_VERSIONS_MAX: i64 = 50;
/// Default window of the past-events inbox.
pub const INBOX_DEFAULT_DAYS: i64 = 14;
/// Maximum window of the past-events inbox.
pub const INBOX_MAX_DAYS: i64 = 60;
/// Done tasks stay in the lists (struck through) for this many hours.
pub const RECENT_DONE_HOURS: i64 = 24;

/// Events that ended in the window and wait for a decision (an all-day event
/// without an end lasts one day). One with extra dates (`RDATE`, read or not) may not be over. Table alias `e`;
/// `$1` = now, `$2` = the start of the window (RFC 3339).
pub const PAST_EVENT_FILTER: &str =
    "e.rrule IS NULL AND e.rdates IS NULL AND NOT e.has_rdate AND NOT e.hidden AND NOT e.purged
    AND NOT e.archived AND e.trashed_at IS NULL AND e.decided_at IS NULL
    AND (CASE WHEN e.end_at IS NULL AND e.all_day THEN e.start_at + interval '1 day'
              ELSE coalesce(e.end_at, e.start_at) END) < $1
    AND (CASE WHEN e.end_at IS NULL AND e.all_day THEN e.start_at + interval '1 day'
              ELSE coalesce(e.end_at, e.start_at) END) >= $2
    AND NOT EXISTS (SELECT 1 FROM tasks t
                    WHERE t.event_id = e.id OR (e.item_id IS NOT NULL AND t.item_id = e.item_id))";

/// Past events in the inbox window (`past_days` days), then trashed tasks, events and items.
pub async fn counts(pool: &PgPool, past_days: i64) -> Result<(i64, i64)> {
    let now = chrono::Utc::now();
    let since = now - chrono::Duration::days(past_days);
    let (past,): (i64,) = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT count(*) FROM events e WHERE {PAST_EVENT_FILTER}"
    )))
    .bind(now)
    .bind(since)
    .fetch_one(pool)
    .await?;
    let (trash,): (i64,) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM tasks WHERE trashed_at IS NOT NULL AND NOT purged)
              + (SELECT count(*) FROM events WHERE trashed_at IS NOT NULL AND NOT purged)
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
/// exist (or is already a tombstone) or the kind is unknown. The row stays locked until the
/// transaction of `db` ends: delete in the same one, or a restore can come in between.
pub async fn can_delete_for_good(
    db: &mut PgConnection,
    kind: &str,
    id: i64,
) -> Result<Option<bool>> {
    let row: Option<(bool,)> = match kind {
        "task" => sqlx::query_as(
            "SELECT (trashed_at IS NOT NULL OR status IN ('done', 'dismissed')) FROM tasks WHERE id = $1 AND NOT purged FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(db)
        .await?,
        "event" => sqlx::query_as(
            "SELECT (trashed_at IS NOT NULL OR archived) FROM events WHERE id = $1 AND NOT purged FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(db)
        .await?,
        "item" => sqlx::query_as("SELECT (status = 'trashed') FROM items WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(db)
            .await?,
        _ => None,
    };
    Ok(row.map(|(ok,)| ok))
}

/// Delete a task for good: manual rows disappear, source rows keep a tombstone.
pub async fn delete_task_for_good(db: &mut PgConnection, id: i64) -> Result<bool> {
    // FOR UPDATE: the status must not change between the read and the write.
    let Some((origin, status, trashed_at, due_at)): Option<(String, TaskStatus, _, _)> =
        sqlx::query_as(
            "SELECT origin, status, trashed_at, due_at FROM tasks WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(false);
    };
    cancel_pending(&mut *db, "task", id).await?;
    if origin == "manual" {
        sqlx::query("DELETE FROM tasks WHERE id = $1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    } else {
        let state = TaskState::new(status, trashed_at, due_at);
        let status = transition(&state, TaskAction::DeleteForGood, Utc::now())?;
        sqlx::query(
            "UPDATE tasks SET purged = true, trashed_at = NULL, remind_at = NULL, status = $1,
             managed_by_source = false WHERE id = $2",
        )
        .bind(status)
        .bind(id)
        .execute(&mut *db)
        .await?;
    }
    Ok(true)
}

/// Delete an event for good: manual rows disappear, synced rows keep a tombstone.
pub async fn delete_event_for_good(db: &mut PgConnection, id: i64) -> Result<bool> {
    let Some((manual,)): Option<(bool,)> =
        sqlx::query_as("SELECT manual FROM events WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
    else {
        return Ok(false);
    };
    cancel_pending(&mut *db, "event", id).await?;
    if manual {
        sqlx::query("DELETE FROM events WHERE id = $1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    } else {
        sqlx::query("UPDATE events SET purged = true, hidden = true, trashed_at = NULL, archived = false WHERE id = $1")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    Ok(true)
}

/// Delete an inbox item for good: its source still has it, so the row stays as
/// a tombstone (`status = 'purged'`) that no list shows and sync never revives.
pub async fn delete_item_for_good(db: &mut PgConnection, id: i64) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE items SET status = 'purged', trashed_at = NULL WHERE id = $1 AND status = 'trashed'",
    )
    .bind(id)
    .execute(&mut *db)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Empty the trash (trashed rows only). Returns how many rows went away.
pub async fn empty(pool: &PgPool) -> Result<usize> {
    purge_older_than(pool, None).await
}

/// Worker tick: trash older than [`PURGE_DAYS`] goes for good.
pub async fn purge_expired(pool: &PgPool) -> Result<usize> {
    purge_expired_after(pool, PURGE_DAYS).await
}

/// Trash older than `days` goes for good (the setting `trash_days`, #54).
pub async fn purge_expired_after(pool: &PgPool, days: i64) -> Result<usize> {
    purge_older_than(pool, Some(days)).await
}

/// Worker tick: note versions past [`NOTE_VERSION_DAYS`] or beyond [`NOTE_VERSIONS_MAX`] go for good.
pub async fn purge_note_versions(pool: &PgPool) -> Result<u64> {
    let done = sqlx::query(
        "DELETE FROM note_versions WHERE saved_at < now() - make_interval(days => $1)
         OR id IN (SELECT id FROM (SELECT id, row_number() OVER (PARTITION BY note_id ORDER BY id DESC) AS place
                                   FROM note_versions) AS ranked WHERE place > $2)",
    )
    .bind(NOTE_VERSION_DAYS)
    .bind(NOTE_VERSIONS_MAX)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// `days`: `None` empties the trash whatever the age of its rows.
async fn purge_older_than(pool: &PgPool, days: Option<i64>) -> Result<usize> {
    // The rows are locked while listed: one restored in the meantime is no longer in the list.
    let mut count = 0;
    let mut tx = pool.begin().await?;
    let tasks: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM tasks WHERE trashed_at IS NOT NULL AND NOT purged
           AND ($1 IS NULL OR trashed_at < now() - $1 * interval '1 day')
         ORDER BY id FOR UPDATE",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    for id in tasks {
        count += delete_task_for_good(&mut tx, id).await? as usize;
    }
    tx.commit().await?;
    let mut tx = pool.begin().await?;
    let events: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM events WHERE trashed_at IS NOT NULL AND NOT purged
           AND ($1 IS NULL OR trashed_at < now() - $1 * interval '1 day')
         ORDER BY id FOR UPDATE",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    for id in events {
        count += delete_event_for_good(&mut tx, id).await? as usize;
    }
    tx.commit().await?;
    let mut tx = pool.begin().await?;
    let items: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM items WHERE status = 'trashed'
           AND ($1 IS NULL OR trashed_at < now() - $1 * interval '1 day')
         ORDER BY id FOR UPDATE",
    )
    .bind(days)
    .fetch_all(&mut *tx)
    .await?;
    for id in items {
        count += delete_item_for_good(&mut tx, id).await? as usize;
    }
    tx.commit().await?;
    Ok(count)
}

/// Auto-archive (#23): past events that ended more than `days` ago and were
/// never decided go to the Corbeille › Archivés, restorable. Recurring events,
/// events already linked to a task and hidden ones are left alone.
pub async fn archive_past_events(pool: &PgPool, now: DateTime<Utc>, days: i64) -> Result<usize> {
    let cutoff = now - chrono::Duration::days(days);
    // Lock, then decide: the UPDATE reads the tasks again, a task just made is seen.
    let mut tx = pool.begin().await?;
    let ids: Vec<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT e.id FROM events e WHERE {PAST_EVENT_FILTER} ORDER BY e.id FOR UPDATE"
    )))
    .bind(cutoff)
    .bind(DateTime::UNIX_EPOCH)
    .fetch_all(&mut *tx)
    .await?;
    let done = sqlx::query(AssertSqlSafe(format!(
        "UPDATE events AS e SET archived = true, decided_at = $3
         WHERE e.id = ANY($4) AND {PAST_EVENT_FILTER}"
    )))
    .bind(cutoff)
    .bind(DateTime::UNIX_EPOCH)
    .bind(now)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(done.rows_affected() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    async fn pool() -> PgPool {
        crate::testdb::pool().await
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
        let archived: Vec<(String,)> = sqlx::query_as("SELECT uid FROM events WHERE archived")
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

    #[tokio::test]
    async fn what_the_user_restores_during_the_purge_stays() {
        for (table, row) in [
            (
                "events",
                "(uid, title, start_at, manual, trashed_at) VALUES ('e', 'E', now(), true,",
            ),
            (
                "tasks",
                "(title, origin, trashed_at) VALUES ('T', 'manual',",
            ),
        ] {
            let pool = pool().await;
            let old = format!("INSERT INTO {table} {row} now() - interval '40 days')");
            sqlx::query(AssertSqlSafe(old))
                .execute(&pool)
                .await
                .unwrap();
            let restore = format!("UPDATE {table} SET trashed_at = NULL");
            crate::testdb::save_during(&pool, &restore, purge_expired_after(&pool, 30))
                .await
                .unwrap();
            let left: i64 =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(left, 1, "{table}");
        }
    }

    #[tokio::test]
    async fn an_event_that_gets_a_task_during_the_auto_archive_stays() {
        let pool = pool().await;
        sqlx::query(
            "INSERT INTO events (uid, title, start_at) VALUES ('e', 'E', now() - interval '9 days')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // Like the decision "task" of the past-events inbox.
        let task = "INSERT INTO tasks (title, event_id) SELECT 'Préparer', id FROM events;
                    UPDATE events SET decided_at = now()";
        let archive = archive_past_events(&pool, Utc::now(), 2);
        let archived = crate::testdb::save_during(&pool, task, archive).await;
        assert_eq!(archived.unwrap(), 0);
    }
}
