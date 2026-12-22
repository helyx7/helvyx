//! Inbox of imported items (#24). The inbox is what is not sorted yet: new or
//! read items of the sortable kinds. Documents and notes have their own views
//! and never enter it.

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::PgPool;

/// SQL condition (alias `i`) selecting the inbox.
pub const INBOX_WHERE: &str = "i.status IN ('new', 'read') AND i.kind NOT IN ('document', 'note')";

/// `(new, total)` items in the inbox.
pub async fn counts(pool: &PgPool) -> Result<(i64, i64)> {
    Ok(sqlx::query_as(&format!(
        "SELECT count(*) FILTER (WHERE i.status = 'new'), count(*) FROM items i WHERE {INBOX_WHERE}"
    ))
    .fetch_one(pool)
    .await?)
}

/// Read items older than `days` leave the inbox as archived. Returns the count.
pub async fn archive_read(pool: &PgPool, now: DateTime<Utc>, days: i64) -> Result<u64> {
    let cutoff = now - chrono::Duration::days(days);
    let done = sqlx::query(
        "UPDATE items SET status = 'archived', decided_at = $1
         WHERE status = 'read' AND read_at IS NOT NULL AND read_at < $2",
    )
    .bind(now)
    .bind(cutoff)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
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
    async fn only_items_read_more_than_the_delay_ago_are_archived() {
        let pool = pool().await;
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        let ago = |d: i64| now - chrono::Duration::days(d);
        for (id, status, read_at) in [
            (1, "read", Some(ago(8))),
            (2, "read", Some(ago(6))),
            (3, "new", None),
            (4, "sorted", Some(ago(30))),
        ] {
            sqlx::query(
                "INSERT INTO items (id, external_id, title, status, read_at) VALUES ($1, $2, 'x', $3, $4)",
            )
            .bind(id)
            .bind(format!("e{id}"))
            .bind(status)
            .bind(read_at)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(archive_read(&pool, now, 7).await.unwrap(), 1);
        let statuses: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, status FROM items ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            statuses,
            vec![
                (1, "archived".into()),
                (2, "read".into()),
                (3, "new".into()),
                (4, "sorted".into())
            ]
        );
        assert_eq!(archive_read(&pool, now, 7).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn migration_archives_old_unsorted_items_and_keeps_recent_ones() {
        // Run the schema up to 0018, then add rows as they were before triage.
        let mut migrator = sqlx::migrate!("./migrations");
        let before: Vec<_> = migrator
            .migrations
            .iter()
            .filter(|m| m.version < 19)
            .cloned()
            .collect();
        migrator.migrations = before.into();
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        migrator.run(&pool).await.unwrap();
        for (id, kind, days_old) in [(1, "event", 30), (2, "event", 1), (3, "document", 30)] {
            sqlx::query(
                "INSERT INTO items (id, external_id, kind, title, status, fetched_at)
                 VALUES (?, ?, ?, 'x', 'new',
                         strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?))",
            )
            .bind(id)
            .bind(format!("e{id}"))
            .bind(kind)
            .bind(format!("-{days_old} days"))
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let statuses: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, status FROM items ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            statuses,
            vec![
                (1, "archived".into()), // old unsorted item: history
                (2, "new".into()),      // recent: still to sort
                (3, "new".into()),      // documents never leave their own view
            ]
        );
    }

    #[tokio::test]
    async fn counts_skip_documents_notes_and_sorted_items() {
        let pool = pool().await;
        for (id, kind, status) in [
            (1, "event", "new"),
            (2, "task", "read"),
            (3, "document", "new"),
            (4, "note", "new"),
            (5, "event", "archived"),
        ] {
            sqlx::query(
                "INSERT INTO items (id, external_id, kind, title, status) VALUES ($1, $2, $3, 'x', $4)",
            )
            .bind(id)
            .bind(format!("e{id}"))
            .bind(kind)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert_eq!(counts(&pool).await.unwrap(), (1, 2));
    }
}
