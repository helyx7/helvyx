//! One-shot copy of an old SQLite `helvyx.db` into an empty PostgreSQL database (ADR-018).
//! The file is opened read-only. Everything happens in one PostgreSQL transaction, schema included:
//! a dry run does the whole copy and its checks, then rolls back.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SubsecRound, Utc};
use futures::TryStreamExt;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::sqlite::{SqliteConnectOptions, SqliteRow};
use sqlx::{Connection, PgConnection, PgPool, Postgres, Row, SqliteConnection};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

/// The only SQLite schema that can be read: the last one.
const SQLITE_VERSION: i64 = 23;

/// Parents before children (foreign keys).
const TABLES: [&str; 19] = [
    "users",
    "sessions",
    "agent_tokens",
    "sources",
    "items",
    "sync_runs",
    "documents",
    "annotations",
    "events",
    "event_documents",
    "notes",
    "tasks",
    "task_checklist",
    "notifications",
    "notification_actions",
    "health_alerts",
    "categories",
    "settings",
    "secrets",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableReport {
    pub table: &'static str,
    /// Rows in the SQLite file.
    pub source: usize,
    /// Rows read back from PostgreSQL.
    pub copied: usize,
    /// Every value read back equals the converted source value.
    pub identical: bool,
}

#[derive(Debug)]
enum Value {
    Int(Option<i64>),
    Bool(Option<bool>),
    Time(Option<DateTime<Utc>>),
    Bytes(Option<Vec<u8>>),
    Text(Option<String>),
}

struct Column {
    name: String,
    kind: String,
    required: bool,
}

/// Copy and check. Commits only with `apply`, and only when every table is identical.
pub async fn import(file: &Path, pool: &PgPool, tz: &str, apply: bool) -> Result<Vec<TableReport>> {
    if !crate::db::is_empty(pool).await? {
        bail!("la base PostgreSQL est déjà utilisée : l'import demande une base vide");
    }
    let options = SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(false)
        .read_only(true);
    let mut source = SqliteConnection::connect_with(&options)
        .await
        .with_context(|| format!("ouverture de {}", file.display()))?;
    // One read transaction: every table is seen at the same moment.
    let mut source = source.begin().await?;
    check_source(&mut source).await?;

    let mut tx = pool.begin().await?;
    crate::db::MIGRATOR.run(&mut *tx).await?;
    // Before the rows: the triggers derive all-day dates from it.
    sqlx::query("UPDATE user_time_zone SET name = $1")
        .bind(tz)
        .execute(&mut *tx)
        .await?;

    let mut report = Vec::new();
    for table in TABLES {
        report.push(copy_table(&mut source, &mut tx, table).await?);
    }
    if let Some(bad) = report.iter().find(|t| !t.identical || t.source != t.copied) {
        bail!(
            "la table {} diffère après la copie ({} lignes lues, {} copiées) : rien n'est enregistré",
            bad.table,
            bad.source,
            bad.copied
        );
    }
    // The old file has no zone for its series (#142): read the calendars again in full.
    sqlx::query(
        "UPDATE sources SET http_etag = NULL, http_last_modified = NULL WHERE kind IN ('ics', 'caldav')",
    )
    .execute(&mut *tx)
    .await?;
    if apply {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(report)
}

async fn check_source(source: &mut SqliteConnection) -> Result<()> {
    let version: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&mut *source)
            .await
            .context("ce fichier n'est pas une base Helvyx")?;
    if version != Some(SQLITE_VERSION) {
        bail!(
            "schéma SQLite {}, attendu {SQLITE_VERSION} : démarrer une fois la dernière version de \
             Helvyx sur SQLite, puis relancer l'import",
            version.unwrap_or(0)
        );
    }
    let state: String = sqlx::query_scalar("PRAGMA quick_check(1)")
        .fetch_one(&mut *source)
        .await?;
    if state != "ok" {
        bail!("le fichier SQLite est abîmé : {state}");
    }
    let found: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
         AND name != '_sqlx_migrations' AND name NOT LIKE '%\\_fts%' ESCAPE '\\'",
    )
    .fetch_all(&mut *source)
    .await?;
    let unknown: Vec<_> = found
        .iter()
        .filter(|t| !TABLES.contains(&t.as_str()))
        .collect();
    if !unknown.is_empty() {
        bail!("tables inconnues dans le fichier SQLite : {unknown:?}");
    }
    Ok(())
}

async fn copy_table(
    source: &mut SqliteConnection,
    pg: &mut PgConnection,
    table: &'static str,
) -> Result<TableReport> {
    let old: BTreeSet<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info(?)")
        .bind(table)
        .fetch_all(&mut *source)
        .await?
        .into_iter()
        .collect();
    // Columns only PostgreSQL has (derived dates) are filled by its triggers.
    let columns: Vec<Column> = sqlx::query_as::<_, (String, String, bool)>(
        "SELECT column_name::text, data_type::text, is_nullable = 'NO'
         FROM information_schema.columns
         WHERE table_schema = current_schema() AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(&mut *pg)
    .await?
    .into_iter()
    .filter(|(name, _, _)| old.contains(name))
    .map(|(name, kind, required)| Column {
        name,
        kind,
        required,
    })
    .collect();
    if columns.len() != old.len() {
        bail!("{table} : des colonnes du fichier SQLite n'existent pas dans PostgreSQL");
    }

    let names: Vec<String> = columns.iter().map(|c| format!("\"{}\"", c.name)).collect();
    // SQLite columns can hold any type: ask for the one we want.
    let casts: Vec<String> = columns
        .iter()
        .map(|c| {
            let kind = match c.kind.as_str() {
                "bigint" | "boolean" => "INTEGER",
                "bytea" => "BLOB",
                _ => "TEXT",
            };
            format!("CAST(\"{}\" AS {kind})", c.name)
        })
        .collect();
    let marks: Vec<String> = (1..=columns.len()).map(|n| format!("${n}")).collect();
    let select = format!("SELECT {} FROM {table} ORDER BY rowid", casts.join(", "));
    let insert = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        names.join(", "),
        marks.join(", ")
    );

    // Notifications in old SQLite had no FKs on task_id/event_id; load imported parents to null orphans.
    let (task_ids, event_ids): (HashSet<i64>, HashSet<i64>) = if table == "notifications" {
        let tasks: Vec<i64> = sqlx::query_scalar("SELECT id FROM tasks")
            .fetch_all(&mut *pg)
            .await?;
        let events: Vec<i64> = sqlx::query_scalar("SELECT id FROM events")
            .fetch_all(&mut *pg)
            .await?;
        (tasks.into_iter().collect(), events.into_iter().collect())
    } else {
        (HashSet::new(), HashSet::new())
    };

    let mut sent = Vec::new();
    let mut rows = sqlx::query(&select).fetch(&mut *source);
    while let Some(row) = rows.try_next().await? {
        let place = || format!("{table}, ligne {}", sent.len() + 1);
        let mut values = columns
            .iter()
            .enumerate()
            .map(|(i, c)| from_sqlite(&row, i, c))
            .collect::<Result<Vec<_>>>()
            .with_context(place)?;
        normalize_legacy(table, &columns, &mut values, &task_ids, &event_ids);
        let mut query = sqlx::query(&insert);
        for value in &values {
            query = bind(query, value);
        }
        query.execute(&mut *pg).await.with_context(place)?;
        sent.push(digest(&values));
    }
    drop(rows);

    let select = format!("SELECT {} FROM {table}", names.join(", "));
    let mut stored = Vec::new();
    let mut rows = sqlx::query(&select).fetch(&mut *pg);
    while let Some(row) = rows.try_next().await? {
        let values = columns
            .iter()
            .enumerate()
            .map(|(i, c)| from_postgres(&row, i, c))
            .collect::<Result<Vec<_>>>()?;
        stored.push(digest(&values));
    }
    drop(rows);

    if old.contains("id") {
        // Deleted ids are not given again: notification keys hold them.
        let last: Option<i64> =
            sqlx::query_scalar("SELECT max(seq) FROM sqlite_sequence WHERE name = ?")
                .bind(table)
                .fetch_one(&mut *source)
                .await?;
        sqlx::query(&format!(
            "SELECT setval(pg_get_serial_sequence('{table}', 'id'), n)
             FROM (SELECT greatest($1, (SELECT max(id) FROM {table})) AS n) AS t WHERE n > 0"
        ))
        .bind(last.unwrap_or(0))
        .execute(&mut *pg)
        .await?;
    }

    // Order-free comparison: the two engines sort text differently.
    sent.sort_unstable();
    stored.sort_unstable();
    Ok(TableReport {
        table,
        source: sent.len(),
        copied: stored.len(),
        identical: sent == stored,
    })
}

/// Align unconstrained SQLite rows with the CHECK/FK rules of migrations 0008 and 0012 before insert and digest.
fn normalize_legacy(
    table: &str,
    columns: &[Column],
    values: &mut [Value],
    task_ids: &HashSet<i64>,
    event_ids: &HashSet<i64>,
) {
    for (col, val) in columns.iter().zip(values.iter_mut()) {
        match (table, col.name.as_str(), val) {
            ("notifications", "task_id", Value::Int(id @ Some(_)))
                if !task_ids.contains(&id.unwrap()) =>
            {
                *id = None;
            }
            ("notifications", "event_id", Value::Int(id @ Some(_)))
                if !event_ids.contains(&id.unwrap()) =>
            {
                *id = None;
            }
            ("notifications", "priority", Value::Int(Some(p))) => *p = (*p).clamp(1, 5),
            ("notifications", "status", Value::Text(Some(s)))
                if !matches!(
                    s.as_str(),
                    "pending" | "sending" | "sent" | "skipped" | "failed"
                ) =>
            {
                *s = "failed".into();
            }
            ("items", "status", Value::Text(Some(s)))
                if !matches!(
                    s.as_str(),
                    "new" | "read" | "sorted" | "archived" | "trashed" | "purged"
                ) =>
            {
                *s = "archived".into();
            }
            ("items" | "tasks", "priority", Value::Int(Some(p))) => *p = (*p).clamp(0, 3),
            ("tasks", "status", Value::Text(Some(s)))
                if !matches!(s.as_str(), "open" | "late" | "done" | "dismissed") =>
            {
                *s = "open".into();
            }
            ("tasks", "origin", Value::Text(Some(s)))
                if !matches!(s.as_str(), "source" | "manual") =>
            {
                *s = "source".into();
            }
            ("sync_runs", "status", Value::Text(Some(s)))
                if !matches!(s.as_str(), "running" | "ok" | "error") =>
            {
                *s = "error".into();
            }
            ("sources", "last_status", Value::Text(s))
                if !matches!(s.as_deref(), None | Some("ok" | "error")) =>
            {
                *s = None;
            }
            // IgnoredAny: only the syntax counts, as for `IS JSON ARRAY`.
            ("notes", "tags", Value::Text(s @ None))
            | ("tasks", "labels", Value::Text(s @ None)) => {
                *s = Some("[]".into());
            }
            ("notes", "tags", Value::Text(Some(s))) | ("tasks", "labels", Value::Text(Some(s)))
                if serde_json::from_str::<Vec<serde::de::IgnoredAny>>(s).is_err() =>
            {
                *s = "[]".into();
            }
            _ => {}
        }
    }
}

fn digest(values: &[Value]) -> [u8; 32] {
    Sha256::digest(format!("{values:?}").as_bytes()).into()
}

fn from_sqlite(row: &SqliteRow, i: usize, column: &Column) -> Result<Value> {
    Ok(match column.kind.as_str() {
        "bigint" => Value::Int(row.try_get(i)?),
        "boolean" => Value::Bool(row.try_get::<Option<i64>, _>(i)?.map(|n| n != 0)),
        "bytea" => Value::Bytes(row.try_get(i)?),
        "timestamp with time zone" => {
            let raw: Option<String> = row.try_get(i)?;
            Value::Time(match raw.as_deref().map(str::trim) {
                None => None,
                Some("") if !column.required => None,
                Some(raw) => Some(
                    instant(raw)
                        .with_context(|| format!("{} : date illisible « {raw} »", column.name))?,
                ),
            })
        }
        "text" => Value::Text(
            row.try_get::<Option<String>, _>(i)?
                // PostgreSQL text cannot hold it.
                .map(|s| s.replace('\0', "")),
        ),
        other => bail!("{} : type {other} non prévu", column.name),
    })
}

fn from_postgres(row: &PgRow, i: usize, column: &Column) -> Result<Value> {
    Ok(match column.kind.as_str() {
        "bigint" => Value::Int(row.try_get(i)?),
        "boolean" => Value::Bool(row.try_get(i)?),
        "bytea" => Value::Bytes(row.try_get(i)?),
        "timestamp with time zone" => Value::Time(row.try_get(i)?),
        _ => Value::Text(row.try_get(i)?),
    })
}

fn bind<'q>(
    query: sqlx::query::Query<'q, Postgres, PgArguments>,
    value: &'q Value,
) -> sqlx::query::Query<'q, Postgres, PgArguments> {
    match value {
        Value::Int(v) => query.bind(v),
        Value::Bool(v) => query.bind(v),
        Value::Time(v) => query.bind(v),
        Value::Bytes(v) => query.bind(v),
        Value::Text(v) => query.bind(v),
    }
}

/// The forms SQLite's own date functions accepted; without an offset they mean UTC.
fn instant(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .ok()
        .or_else(|| {
            ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"]
                .iter()
                .find_map(|f| NaiveDateTime::parse_from_str(raw, f).ok())
                .or_else(|| {
                    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                        .ok()?
                        .and_hms_opt(0, 0, 0)
                })
                .map(|naive| naive.and_utc())
        })
        // PostgreSQL keeps microseconds.
        .map(|at| at.trunc_subsecs(6))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stamp::Stamp;

    async fn old_database(name: &str) -> (std::path::PathBuf, SqliteConnection) {
        let file = std::env::temp_dir().join(format!("helvyx-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let options = SqliteConnectOptions::new()
            .filename(&file)
            .create_if_missing(true);
        let mut old = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::migrate!("./migrations").run(&mut old).await.unwrap();
        (file, old)
    }

    #[tokio::test]
    async fn a_dry_run_writes_nothing_and_apply_copies_every_row() {
        let (file, mut old) = old_database("import").await;
        sqlx::raw_sql(
            "INSERT INTO users (username, password_hash) VALUES ('alice', 'h');
             INSERT INTO sources (id, kind, name, config) VALUES (3, 'ics', 'École', '{\"url\":\"x\"}');
             INSERT INTO items (id, source_id, external_id, title, body_md, due_at)
                 VALUES (7, 3, 'a', 'Étude', 'avant' || char(0) || 'après', '2026-03-01T22:59:00+00:00');
             INSERT INTO tasks (id, item_id, title, due_at, source_due_at, due_all_day, remind_at)
                 VALUES (5, 7, 'Jour', '2026-03-01T23:59:00+01:00', '2026-03-01T22:59:00Z', 1, ''),
                        (9, NULL, 'Effacée', NULL, NULL, 0, NULL);
             DELETE FROM tasks WHERE id = 9;
             INSERT INTO task_checklist (task_id, text, done) VALUES (5, 'fait', 1);
             INSERT INTO events (uid, title, start_at, all_day) VALUES ('e', 'Congé', '2026-03-09T23:00:00Z', 1);
             INSERT INTO notes (title, pinned, tags) VALUES ('n', 1, '[\"été\"]');
             INSERT INTO secrets (key, value) VALUES ('k', x'00ff');
             INSERT INTO categories (name) VALUES ('Mienne');",
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let before = std::fs::read(&file).unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();

        let dry = import(&file, &pool, "Europe/Zurich", false).await.unwrap();
        assert!(crate::db::is_empty(&pool).await.unwrap(), "dry run");
        let done = import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        assert_eq!(dry, done);
        assert_eq!(before, std::fs::read(&file).unwrap(), "source untouched");
        for (table, rows) in [("users", 1), ("items", 1), ("tasks", 1), ("secrets", 1)] {
            let line = done.iter().find(|t| t.table == table).unwrap();
            assert_eq!((line.source, line.copied), (rows, rows), "{table}");
        }

        let (due, day, remind, body): (Stamp, String, Option<Stamp>, String) = sqlx::query_as(
            "SELECT t.due_at, t.due_date::text, t.remind_at, i.body_md
             FROM tasks t JOIN items i ON i.id = t.item_id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((&*due, &*day), ("2026-03-01T22:59:00Z", "2026-03-01"));
        assert_eq!((remind, &*body), (None, "avantaprès"));
        let day: String = sqlx::query_scalar("SELECT start_date::text FROM events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(day, "2026-03-10");
        let next: i64 =
            sqlx::query_scalar("INSERT INTO tasks (title) VALUES ('suivante') RETURNING id")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(next, 10, "the id of a deleted task is not used again");

        let again = import(&file, &pool, "Europe/Zurich", true).await;
        assert!(again.unwrap_err().to_string().contains("base vide"));
        let _ = std::fs::remove_file(&file);
    }

    /// SQLite has no limit; a PostgreSQL btree index refuses an entry over 2704 bytes (#91).
    #[tokio::test]
    async fn very_long_keys_are_imported_and_stay_unique() {
        let (file, mut old) = old_database("long-keys").await;
        sqlx::raw_sql(
            "INSERT INTO sources (id, kind, name, config) VALUES (3, 'rss', 'Blog', '{}');
             INSERT INTO items (source_id, external_id, title, category)
                 VALUES (3, hex(randomblob(3000)), 'Long', hex(randomblob(3000)));
             INSERT INTO events (uid, title, start_at)
                 VALUES (hex(randomblob(3000)), 'Long', '2026-03-09T23:00:00Z');",
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        for copy in [
            "INSERT INTO items (source_id, external_id, title) SELECT source_id, external_id, 'bis' FROM items",
            "INSERT INTO events (uid, title, start_at) SELECT uid, 'bis', start_at FROM events",
        ] {
            let error = sqlx::query(copy).execute(&pool).await.unwrap_err();
            assert!(error.as_database_error().unwrap().is_unique_violation());
        }
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn an_unreadable_date_or_an_older_schema_stops_the_import() {
        let (file, mut old) = old_database("import-bad").await;
        sqlx::query("INSERT INTO tasks (title, due_at) VALUES ('t', 'demain')")
            .execute(&mut old)
            .await
            .unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        let error = import(&file, &pool, "Europe/Zurich", true).await;
        let error = format!("{:#}", error.unwrap_err());
        assert!(
            error.contains("tasks, ligne 1") && error.contains("demain"),
            "{error}"
        );
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = 23")
            .execute(&mut old)
            .await
            .unwrap();
        let error = import(&file, &pool, "Europe/Zurich", true).await;
        assert!(error.unwrap_err().to_string().contains("attendu 23"));
        assert!(crate::db::is_empty(&pool).await.unwrap());
        old.close().await.unwrap();
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn legacy_orphans_and_out_of_range_values_import_cleanly() {
        let (file, mut old) = old_database("legacy-0008").await;
        sqlx::raw_sql(
            "INSERT INTO items (id, external_id, title, status, priority)
                 VALUES (1, 'e1', 'Ancien', 'done', 9);
             INSERT INTO tasks (id, title, status, origin, priority)
                 VALUES (5, 'T', 'opne', 'import', -2), (6, 'U', 'done', 'manual', 1);
             INSERT INTO sources (id, kind, name, config, last_status)
                 VALUES (900, 'ics', 'Bad', '{}', 'failed'), (901, 'rss', 'Good', '{}', 'error');
             INSERT INTO sync_runs (source_id, status) VALUES (900, 'success'), (901, 'ok');
             INSERT INTO notifications (task_id, event_id, title, status, priority)
                 VALUES (999, 888, 'Orphelin', 'bogus', 99), (5, NULL, 'Valide', 'sent', 3);",
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        let report = import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        assert!(report.iter().all(|t| t.identical));

        let item: (String, i64) = sqlx::query_as("SELECT status, priority FROM items WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(item, ("archived".into(), 3));
        crate::testdb::assert_0008_cleaned(&pool).await;
        let notifs: Vec<(Option<i64>, Option<i64>, String, i64)> = sqlx::query_as(
            "SELECT task_id, event_id, status, priority FROM notifications ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            notifs,
            vec![
                (None, None, "failed".into(), 5),
                (Some(5), None, "sent".into(), 3),
            ]
        );
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn damaged_json_lists_import_as_empty_ones() {
        let (file, mut old) = old_database("legacy-0012").await;
        sqlx::raw_sql(
            r#"INSERT INTO notes (title, tags) VALUES
                   ('a', 'oops'), ('b', '{}'), ('c', '["cours", "\ud800"]'), ('d', ' [] ');
               INSERT INTO tasks (title, labels) VALUES
                   ('a', ''), ('b', '123'), ('c', '["cours"]'), ('d', '["a"] x');
               INSERT INTO sources (kind, name, config) VALUES ('ics', 's', 'oops');"#,
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        let report = import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        assert!(report.iter().all(|t| t.identical));
        for (sql, expected) in [
            (
                "SELECT tags FROM notes ORDER BY id",
                &["[]", "[]", r#"["cours", "\ud800"]"#, " [] "][..],
            ),
            (
                "SELECT labels FROM tasks ORDER BY id",
                &["[]", "[]", r#"["cours"]"#, "[]"],
            ),
            ("SELECT config FROM sources", &["oops"]),
        ] {
            let stored: Vec<String> = sqlx::query_scalar(sql).fetch_all(&pool).await.unwrap();
            assert_eq!(stored, expected, "{sql}");
        }
        let _ = std::fs::remove_file(&file);
    }

    /// The old file has no zone for its series: a « 304 Not Modified » would leave them without one (#142).
    #[tokio::test]
    async fn imported_calendars_are_read_again_in_full() {
        let (file, mut old) = old_database("etag").await;
        sqlx::raw_sql(
            "INSERT INTO sources (kind, name, config, http_etag, http_last_modified) VALUES
                 ('ics', 'agenda', '{}', 'v', 'lm'), ('rss', 'blog', '{}', 'v', 'lm');",
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        let report = import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        assert!(report.iter().all(|t| t.identical));
        let cached: Vec<(String, Option<String>, Option<String>)> =
            sqlx::query_as("SELECT name, http_etag, http_last_modified FROM sources ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            cached,
            [
                ("agenda".into(), None, None),
                ("blog".into(), Some("v".into()), Some("lm".into()))
            ]
        );
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn disabled_and_enabled_sources_import_as_booleans() {
        let (file, mut old) = old_database("sources-bool").await;
        sqlx::raw_sql(
            "INSERT INTO sources (kind, name, config, enabled) VALUES
                 ('ics', 'off', '[1]', 0), ('ics', 'on', '[2]', 1);",
        )
        .execute(&mut old)
        .await
        .unwrap();
        old.close().await.unwrap();
        let pool = sqlx::PgPool::connect(&crate::testdb::url().await)
            .await
            .unwrap();
        import(&file, &pool, "Europe/Zurich", true).await.unwrap();
        let states: Vec<(String, bool)> =
            sqlx::query_as("SELECT name, enabled FROM sources ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(states, [("off".into(), false), ("on".into(), true)]);
        let _ = std::fs::remove_file(&file);
    }
}
