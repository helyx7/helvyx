use crate::config::Config;
use crate::lang::tr;
use anyhow::{Context, Result, bail};
use chrono_tz::Tz;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use std::time::Duration;

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations-pg");

/// PostgreSQL channel that tells a running hub that another process changed the data.
pub const REFRESH_CHANNEL: &str = "helvyx_refresh";

/// Limit of one statement in the running hub: below the 10 s a request waits for a free connection.
const STATEMENT_TIMEOUT: &str = "8s";

/// Open the hub's database, bring its schema up to date and fill in the defaults.
pub async fn connect(cfg: &Config) -> Result<PgPool> {
    cfg.ensure_dirs()?;
    // A migration may take longer than a request: it runs on connections without the limit.
    let setup = open(cfg).await?;
    let ready = set_up(&setup, cfg).await;
    setup.close().await;
    ready?;
    open_with(options(cfg)?.options([("statement_timeout", STATEMENT_TIMEOUT)])).await
}

async fn set_up(pool: &PgPool, cfg: &Config) -> Result<()> {
    // Never start from zero beside data that was not imported yet.
    let old = cfg.sqlite_path();
    if old.exists() && is_empty(pool).await? {
        bail!(tr!(
            "the PostgreSQL database is empty and an old SQLite database exists: {}\n\
                 → migrate through v0.4.1.3 first to import it (see the SQLite part of docs/exploitation/SERVER.md)\n\
                 → or start fresh: rename this file",
            "la base PostgreSQL est vide et une ancienne base SQLite existe : {}\n\
                 → passer d'abord par v0.4.1.3 pour l'importer (docs/exploitation/SERVER.md, « Venir de SQLite »)\n\
                 → ou repartir de zéro : renommer ce fichier",
            old.display()
        ));
    }
    prepare(pool, cfg).await
}

/// Connection only: no schema change, and no limit on the time of a statement.
pub async fn open(cfg: &Config) -> Result<PgPool> {
    open_with(options(cfg)?).await
}

fn options(cfg: &Config) -> Result<PgConnectOptions> {
    if cfg.database.url.trim().is_empty() {
        let env_file = Config::secrets_dir().join("database.env");
        bail!(tr!(
            "no PostgreSQL database configured: set HELVYX_DATABASE_URL=postgres://… in {} \
                 (see the database part of docs/exploitation/SERVER.md)",
            "aucune base PostgreSQL configurée : mettre HELVYX_DATABASE_URL=postgres://… dans {} \
                 (voir docs/exploitation/SERVER.md, « Base de données »)",
            env_file.display()
        ));
    }
    // The parse error could quote the address, and its password.
    let opts = PgConnectOptions::from_str(cfg.database.url.trim()).map_err(|_| {
        anyhow::anyhow!(tr(
            "invalid PostgreSQL address (HELVYX_DATABASE_URL)",
            "adresse PostgreSQL illisible (HELVYX_DATABASE_URL)"
        ))
    })?;
    // The listener of the hub takes the options of its pool: a server policy must not end it while it waits.
    Ok(opts
        .application_name("helvyx")
        .options([("idle_session_timeout", "0")]))
}

async fn open_with(opts: PgConnectOptions) -> Result<PgPool> {
    let place = format!("{}:{}", opts.get_host(), opts.get_port());
    PgPoolOptions::new()
        .max_connections(8)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(opts)
        .await
        .with_context(|| {
            tr!(
                "connecting to PostgreSQL ({place})",
                "connexion à PostgreSQL ({place})"
            )
        })
}

/// Ask the running hub, if any, to refresh its open pages. The payload stays empty: every role
/// of the database can listen. A failure is only logged, the change itself is already saved.
pub async fn notify_refresh(pool: &PgPool) {
    if let Err(e) = sqlx::query("SELECT pg_notify($1, '')")
        .bind(REFRESH_CHANNEL)
        .execute(pool)
        .await
    {
        tracing::warn!("asking the hub to refresh failed: {e}");
    }
}

/// `17.2`; `None` when the server does not answer.
pub async fn server_version(pool: &PgPool) -> Option<String> {
    sqlx::query_scalar("SELECT split_part(current_setting('server_version'), ' ', 1)")
        .fetch_one(pool)
        .await
        .ok()
}

/// True before the first migration.
pub async fn is_empty(pool: &PgPool) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NULL")
            .fetch_one(pool)
            .await?,
    )
}

/// Schema, default rows and the user's time zone.
pub async fn prepare(pool: &PgPool, cfg: &Config) -> Result<()> {
    MIGRATOR.run(pool).await.context("running migrations")?;
    seed(pool).await?;
    set_time_zone(pool, time_zone(cfg)).await
}

/// The configured time zone, or the default one when its name is unknown.
pub fn time_zone(cfg: &Config) -> Tz {
    cfg.calendar
        .timezone
        .parse()
        .unwrap_or(chrono_tz::Europe::Zurich)
}

/// The time zone that gives all-day rows their date. After a change, their instants move so that the
/// date stays the same; timed rows are instants and do not move.
async fn set_time_zone(pool: &PgPool, tz: Tz) -> Result<()> {
    let mut tx = pool.begin().await?;
    let old: String = sqlx::query_scalar("SELECT name FROM user_time_zone FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    if old == tz.name() {
        return Ok(());
    }
    sqlx::query("UPDATE user_time_zone SET name = $1")
        .bind(tz.name())
        .execute(&mut *tx)
        .await?;
    for sql in [
        "UPDATE tasks SET due_at = (due_at AT TIME ZONE $1) AT TIME ZONE $2,
             source_due_at = (source_due_at AT TIME ZONE $1) AT TIME ZONE $2 WHERE due_all_day",
        "UPDATE events SET start_at = (start_at AT TIME ZONE $1) AT TIME ZONE $2,
             end_at = (end_at AT TIME ZONE $1) AT TIME ZONE $2 WHERE all_day",
        // The extra dates of whole days, in the text the sync writes.
        r#"UPDATE events SET rdates = (
               SELECT '["' || string_agg(to_char(((at::timestamptz AT TIME ZONE $1) AT TIME ZONE $2) AT TIME ZONE 'UTC',
                                                 'YYYY-MM-DD"T"HH24:MI:SS"+00:00"'), '","' ORDER BY n) || '"]'
               FROM json_array_elements_text(rdates::json) WITH ORDINALITY AS extra (at, n))
           WHERE all_day AND rdates IS NOT NULL"#,
    ] {
        sqlx::query(sql)
            .bind(&old)
            .bind(tz.name())
            .execute(&mut *tx)
            .await?;
    }
    // Feeds are read again in full: their floating times and EXDATE depend on the zone too.
    sqlx::query("UPDATE sources SET http_etag = NULL, http_last_modified = NULL")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(
        "{}",
        tr!(
            "time zone: {old} replaced by {}",
            "fuseau horaire : {old} remplacé par {}",
            tz.name()
        )
    );
    Ok(())
}

/// Name and colour of the first categories, in the language of the server.
fn first_categories() -> [(&'static str, &'static str); 7] {
    [
        (tr("School", "École"), "#5b8def"),
        (tr("Work", "Travail"), "#e0a458"),
        (tr("Admin", "Administratif"), "#9b7ede"),
        (tr("Projects", "Projets"), "#4fb286"),
        (tr("Personal", "Personnel"), "#e06c75"),
        (tr("Urgent", "Urgent"), "#d9534f"),
        (tr("To sort", "À trier"), "#7d8590"),
    ]
}

/// Only for a hub that has no category: the names are the user's own from then on, and a later change of
/// language neither renames nor adds one.
async fn seed_categories(pool: &PgPool, first: [(&str, &str); 7]) -> Result<()> {
    let (names, colors): (Vec<&str>, Vec<&str>) = first.into_iter().unzip();
    sqlx::query(
        "INSERT INTO categories (name, color, rules, sort)
         SELECT name, color, '[]', place - 1
         FROM unnest($1::text[], $2::text[]) WITH ORDINALITY AS first (name, color, place)
         WHERE NOT EXISTS (SELECT 1 FROM categories)
         ON CONFLICT (name) DO NOTHING",
    )
    .bind(names)
    .bind(colors)
    .execute(pool)
    .await?;
    Ok(())
}

async fn seed(pool: &PgPool) -> Result<()> {
    seed_categories(pool, first_categories()).await?;

    let settings = [
        ("ui.locale", "\"fr\""),
        ("ui.theme", "\"dark\""),
        ("digest.time", "\"07:30\""),
        ("notify.enabled", "true"),
        ("notify.min_priority", "3"),
        ("calendar.token", "\"\""),
    ];
    for (k, v) in settings {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES ($1, $2) ON CONFLICT(key) DO NOTHING",
        )
        .bind(k)
        .bind(v)
        .execute(pool)
        .await?;
    }
    Ok(())
}

pub async fn get_setting(pool: &PgPool, key: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = $1")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.0))
}

pub async fn set_setting(pool: &PgPool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ($1, $2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{Lang, with_lang};
    use crate::stamp::Stamp;
    use sqlx::AssertSqlSafe;

    async fn category_names(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar("SELECT name FROM categories ORDER BY sort")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_new_hub_gets_its_categories_in_its_language() {
        for (lang, expected) in [
            (
                Lang::En,
                "School, Work, Admin, Projects, Personal, Urgent, To sort",
            ),
            (
                Lang::Fr,
                "École, Travail, Administratif, Projets, Personnel, Urgent, À trier",
            ),
        ] {
            let pool = crate::testdb::pool().await;
            sqlx::query("DELETE FROM categories")
                .execute(&pool)
                .await
                .unwrap();
            seed_categories(&pool, with_lang(lang, first_categories))
                .await
                .unwrap();
            assert_eq!(category_names(&pool).await.join(", "), expected);
        }
    }

    #[tokio::test]
    async fn a_restart_leaves_the_categories_of_a_hub_alone() {
        let pool = crate::testdb::pool().await;
        sqlx::raw_sql(
            "DELETE FROM categories; INSERT INTO categories (name, color, rules) VALUES ('École', '#123456', '[]')",
        )
        .execute(&pool)
        .await
        .unwrap();
        prepare(&pool, &Config::default()).await.unwrap();
        assert_eq!(category_names(&pool).await, ["École"]);
    }

    #[tokio::test]
    async fn an_all_day_row_keeps_its_date_when_the_time_zone_changes() {
        let pool = crate::testdb::pool().await;
        sqlx::raw_sql(
            "INSERT INTO tasks (title, due_at, due_all_day) VALUES
                 ('jour', '2026-12-24T22:59:00Z', true), ('heure', '2026-12-24T09:00:00Z', false);
             INSERT INTO events (uid, title, start_at, end_at, all_day) VALUES
                 ('noel', 'Noël', '2026-12-24T23:00:00Z', '2026-12-25T23:00:00Z', true);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let read = || async {
            let tasks: Vec<(Stamp, Option<String>)> =
                sqlx::query_as("SELECT due_at, due_date::text FROM tasks ORDER BY id")
                    .fetch_all(&pool)
                    .await
                    .unwrap();
            let event: (Stamp, String, String) =
                sqlx::query_as("SELECT start_at, start_date::text, end_date::text FROM events")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            (tasks, event)
        };
        let (tasks, event) = read().await;
        assert_eq!(tasks[0].1.as_deref(), Some("2026-12-24"));
        assert_eq!(tasks[1].1, None);
        assert_eq!((&*event.1, &*event.2), ("2026-12-25", "2026-12-26"));

        set_time_zone(&pool, chrono_tz::Asia::Tokyo).await.unwrap();
        let (tasks, event) = read().await;
        assert_eq!(&*tasks[0].0, "2026-12-24T14:59:00Z", "23:59 à Tokyo");
        assert_eq!(tasks[0].1.as_deref(), Some("2026-12-24"));
        assert_eq!(
            &*tasks[1].0, "2026-12-24T09:00:00Z",
            "une heure ne bouge pas"
        );
        assert_eq!(&*event.0, "2026-12-24T15:00:00Z");
        assert_eq!((&*event.1, &*event.2), ("2026-12-25", "2026-12-26"));
    }

    #[tokio::test]
    async fn extra_whole_days_keep_their_dates_when_the_time_zone_changes() {
        let pool = crate::testdb::pool().await;
        sqlx::raw_sql(
            r#"INSERT INTO events (uid, title, start_at, all_day, rdates) VALUES
                 ('jours', 'Congé', '2027-04-30T22:00:00Z', true,
                  '["2027-02-28T23:00:00+00:00","2027-05-01T22:00:00+00:00"]'),
                 ('heure', 'Cours', '2027-04-30T08:00:00Z', false, '["2027-05-01T22:00:00+00:00"]'),
                 ('seul', 'Fête', '2027-04-30T22:00:00Z', true, NULL);"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        set_time_zone(&pool, chrono_tz::America::New_York)
            .await
            .unwrap();
        let rdates: Vec<Option<String>> =
            sqlx::query_scalar("SELECT rdates FROM events ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        // 1 March and 2 May, at midnight in New York, written as the sync writes them.
        let days = r#"["2027-03-01T05:00:00+00:00","2027-05-02T04:00:00+00:00"]"#;
        let hour = r#"["2027-05-01T22:00:00+00:00"]"#;
        assert_eq!(rdates, [Some(days.into()), Some(hour.into()), None]);
    }

    #[tokio::test]
    async fn an_old_sqlite_file_beside_an_empty_database_stops_the_start() {
        let dir = std::env::temp_dir().join(format!("helvyx-old-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.clone();
        let error = connect(&cfg).await.unwrap_err().to_string();
        assert!(error.contains("HELVYX_DATABASE_URL"), "{error}");
        cfg.database.url = crate::testdb::url().await;
        std::fs::write(dir.join("helvyx.db"), "").unwrap();
        let error = connect(&cfg).await.unwrap_err().to_string();
        assert!(error.contains("v0.4.1.3"), "{error}");
        std::fs::remove_file(dir.join("helvyx.db")).unwrap();
        connect(&cfg).await.unwrap();
        // Once the schema is there, the old file no longer matters.
        std::fs::write(dir.join("helvyx.db"), "").unwrap();
        connect(&cfg).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Old data goes through 0005 unchanged, with or without the files of `pg_trgm`.
    #[tokio::test]
    async fn dates_and_search_migration_keeps_old_data() {
        for trigrams in [true, false] {
            let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
            for migration in MIGRATOR.iter().filter(|m| m.version < 5) {
                sqlx::raw_sql(migration.sql.clone())
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            sqlx::raw_sql(
                r#"INSERT INTO events (uid, title, start_at, end_at) VALUES
                       ('meeting', 'Réunion', '2026-10-25T09:00Z', '2026-10-25T10:00Z'),
                       ('trip', 'Voyage', '2026-10-24T09:00Z', '2026-10-26T09:00Z'),
                       ('open', 'Sans fin', '2026-10-25T09:00Z', NULL),
                       ('backwards', 'À l''envers', '2026-10-25T09:00Z', '2026-10-25T08:00Z');
                   INSERT INTO tasks (title, labels) VALUES
                       ('Études À DÉCIDER', '["a", "b"]'), ('100% prêt', 'pas du json'), ('Sans', '');
                   INSERT INTO notes (title, body_md, tags) VALUES ('N', '', 'pas du json');"#,
            )
            .execute(&pool)
            .await
            .unwrap();
            let text = async |sql: &str| -> Vec<String> {
                sqlx::query_scalar(AssertSqlSafe(sql))
                    .fetch_all(&pool)
                    .await
                    .unwrap()
            };
            let all = "SELECT to_jsonb(e)::text FROM events e UNION ALL SELECT to_jsonb(t)::text FROM tasks t
                       UNION ALL SELECT to_jsonb(n)::text FROM notes n ORDER BY 1";
            let before = text(all).await;
            assert_eq!(before.len(), 8);
            let migration = MIGRATOR.iter().find(|m| m.version == 5).unwrap();
            let mut sql = migration.sql.as_str().to_string();
            if !trigrams {
                sql = sql.replace("EXISTS pg_trgm", "EXISTS pg_trgm_absent");
            }
            sqlx::raw_sql(AssertSqlSafe(sql))
                .execute(&pool)
                .await
                .unwrap();
            assert_eq!(text(all).await, before);

            let overlap = async |from: &str, to: &str| {
                text(&format!(
                    "SELECT uid FROM events WHERE event_span(start_at, end_at) && tstzrange('{from}', '{to}', '[)') ORDER BY uid"
                ))
                .await
            };
            assert_eq!(
                overlap("2026-10-25T09:00Z", "2026-10-25T10:00Z").await,
                ["backwards", "meeting", "open", "trip"]
            );
            assert_eq!(
                overlap("2026-10-25T10:00Z", "2026-10-25T10:30Z").await,
                ["trip"]
            );

            // PostgreSQL 18 failed on a damaged list, also inside a query on a table.
            assert_eq!(
                text("SELECT value FROM tasks, json_list(tasks.labels) AS value ORDER BY 1").await,
                ["a", "b"]
            );
            for sql in [
                "SELECT json_list('pas du json')",
                "SELECT value FROM json_list(NULL) AS value",
                r#"SELECT value FROM json_list('{"a":1}') AS value"#,
                "SELECT title FROM notes n WHERE 'a' IN (SELECT json_list(n.tags))",
                r#"SELECT 'x' WHERE json_or_null('{"a":"\u0000"}') IS NOT NULL"#,
                "SELECT 'x' WHERE json_field('pas du json', 'a') IS NOT NULL",
            ] {
                assert!(text(sql).await.is_empty(), "{sql}");
            }
            assert_eq!(text(r#"SELECT json_field('{"a":"b"}', 'a')"#).await, ["b"]);

            assert_eq!(
                text("SELECT fold_text('Études À DÉCIDER œuvre Straße')").await,
                ["etudes a decider oeuvre strasse"]
            );
            assert_eq!(
                text("SELECT title FROM tasks WHERE fold_text(title) LIKE fold_text('%etude%')")
                    .await,
                ["Études À DÉCIDER"]
            );
            let index =
                "SELECT indexname::text FROM pg_indexes WHERE indexname = 'tasks_title_trgm'";
            assert_eq!(text(index).await.len(), usize::from(trigrams));
        }
    }

    /// 0006 on a database in use, with or without `pg_trgm`: same rows, and the vector follows each change.
    #[tokio::test]
    async fn ranked_search_migration_keeps_old_data() {
        for trigrams in [true, false] {
            let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
            for migration in MIGRATOR.iter().filter(|m| m.version < 6) {
                let sql = if trigrams {
                    migration.sql.as_str().to_string()
                } else {
                    migration
                        .sql
                        .as_str()
                        .replace("EXISTS pg_trgm", "EXISTS pg_trgm_absent")
                };
                sqlx::raw_sql(AssertSqlSafe(sql))
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            // The longest vectors: every word once, in letters of 1 and 3 bytes.
            sqlx::raw_sql(
                r#"INSERT INTO notes (title, body_md, tags) VALUES
                       ('Réseau', 'texte', '["cours"]'),
                       ('Long', (SELECT string_agg(to_hex(i), ' ') FROM generate_series(65536, 100000) i), 'pas du json'),
                       ('漢字', (SELECT string_agg(chr(19968 + i % 20000) || chr(19968 + i / 7), ' ') FROM generate_series(1, 66000) i), '[]');
                   INSERT INTO tasks (title, description) VALUES ('Tâche', NULL), ('Vide', '');
                   INSERT INTO documents (title, path, sha256) VALUES (repeat('Très long ', 2000), 'p', 'h');"#,
            )
            .execute(&pool)
            .await
            .unwrap();
            let text = async |sql: &str| -> Vec<String> {
                sqlx::query_scalar(AssertSqlSafe(sql))
                    .fetch_all(&pool)
                    .await
                    .unwrap()
            };
            let all = "SELECT md5((to_jsonb(n) - 'search')::text) FROM notes n
                       UNION ALL SELECT md5((to_jsonb(t) - 'search')::text) FROM tasks t
                       UNION ALL SELECT md5((to_jsonb(d) - 'search')::text) FROM documents d ORDER BY 1";
            let before = text(all).await;
            assert_eq!(before.len(), 6);
            let migration = MIGRATOR.iter().find(|m| m.version == 6).unwrap();
            sqlx::raw_sql(migration.sql.clone())
                .execute(&pool)
                .await
                .unwrap();
            assert_eq!(text(all).await, before);

            let found = "SELECT title FROM notes WHERE search @@ search_query('reseau')";
            assert_eq!(text(found).await, ["Réseau"]);
            sqlx::raw_sql("UPDATE notes SET title = 'Autre' WHERE title = 'Réseau'")
                .execute(&pool)
                .await
                .unwrap();
            assert!(text(found).await.is_empty());
            let index = "SELECT indexname::text FROM pg_indexes
                         WHERE indexname IN ('tasks_description_trgm', 'documents_title_trgm')";
            assert_eq!(text(index).await.len(), if trigrams { 2 } else { 0 });
        }
    }

    /// 0007 on a database in use: same rows, and the stored span follows each change.
    #[tokio::test]
    async fn event_span_migration_keeps_old_data() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        for migration in MIGRATOR.iter().filter(|m| m.version < 7) {
            sqlx::raw_sql(migration.sql.clone())
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at, end_at) VALUES
                 ('meeting', 'Réunion', '2026-10-25T09:00Z', '2026-10-25T10:00Z'),
                 ('overlap', 'En même temps', '2026-10-25T09:30Z', '2026-10-25T11:00Z'),
                 ('open', 'Sans fin', '2026-10-25T09:00Z', NULL),
                 ('backwards', 'À l''envers', '2026-10-25T09:00Z', '2026-10-25T08:00Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let text = async |sql: &str| -> Vec<String> {
            sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        let all = "SELECT (to_jsonb(e) - 'span')::text FROM events e ORDER BY id";
        let before = text(all).await;
        assert_eq!(before.len(), 4);
        let migration = MIGRATOR
            .iter()
            .find(|m| m.version == 7)
            .expect("migration 0007");
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(text(all).await, before);

        let at = async |from: &str, to: &str| {
            text(&format!(
                "SELECT uid FROM events WHERE span && tstzrange('{from}', '{to}', '[)') ORDER BY uid"
            ))
            .await
        };
        assert_eq!(
            at("2026-10-25T09:00Z", "2026-10-25T09:30Z").await,
            ["backwards", "meeting", "open"]
        );
        // The end is not part of the span.
        assert_eq!(
            at("2026-10-25T10:00Z", "2026-10-25T10:30Z").await,
            ["overlap"]
        );
        sqlx::raw_sql("UPDATE events SET end_at = '2026-10-25T10:15Z' WHERE uid = 'meeting'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            at("2026-10-25T10:00Z", "2026-10-25T10:30Z").await,
            ["meeting", "overlap"]
        );
    }

    /// 0008 on a database in use: cleans orphans and out-of-range values, then enforces CHECK/FKs.
    #[tokio::test]
    async fn checks_and_fks_migration_cleans_and_enforces() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        for migration in MIGRATOR.iter().filter(|m| m.version < 8) {
            sqlx::raw_sql(migration.sql.clone())
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO items (id, external_id, title, status, priority)
                 VALUES (1, 'e1', 'Old', 'done', 9);
             INSERT INTO tasks (id, title, status, origin, priority)
                 VALUES (10, 'T', 'opne', 'import', -1), (11, 'U', 'done', 'manual', 1);
             INSERT INTO sources (id, kind, name, config, last_status)
                 VALUES (900, 'ics', 'Bad', '{}', 'failed'), (901, 'rss', 'Good', '{}', 'error');
             INSERT INTO sync_runs (source_id, status) VALUES (900, 'success'), (901, 'ok');
             INSERT INTO events (id, uid, title, start_at)
                 VALUES (20, 'u20', 'E', '2026-10-25T09:00Z');
             INSERT INTO notifications (task_id, event_id, title, status, priority) VALUES
                 (999, 888, 'Orphan', 'weird', 10),
                 (10, 20, 'Linked', 'sent', 3);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let migration = MIGRATOR
            .iter()
            .find(|m| m.version == 8)
            .expect("migration 0008");
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();

        let item: (String, i64) = sqlx::query_as("SELECT status, priority FROM items WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(item, ("archived".into(), 3));
        crate::testdb::assert_0008_cleaned(&pool).await;

        // Deleting parent nulls notification FK without losing the sent log.
        sqlx::query("DELETE FROM tasks WHERE id = 10")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM events WHERE id = 20")
            .execute(&pool)
            .await
            .unwrap();
        let links: Vec<(Option<i64>, Option<i64>)> =
            sqlx::query_as("SELECT task_id, event_id FROM notifications ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(links, vec![(None, None), (None, None)]);

        // Invalid status is now refused by CHECK.
        let err = sqlx::query("INSERT INTO tasks (title, status) VALUES ('x', 'opne')")
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(err.as_database_error().unwrap().is_check_violation());
    }

    /// 0009 on a database in use: each source stays on or off, and a new one is on.
    #[tokio::test]
    async fn sources_boolean_migration_keeps_each_state() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        let before = Migrator {
            migrations: MIGRATOR.iter().filter(|m| m.version < 9).cloned().collect(),
            ..Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sources (kind, name, config, enabled) VALUES
                 ('ics', 'off', '[1]', 0), ('ics', 'on', '[2]', 1);",
        )
        .execute(&pool)
        .await
        .unwrap();
        MIGRATOR.run(&pool).await.unwrap();
        sqlx::query("INSERT INTO sources (kind, name, config) VALUES ('ics', 'new', '[3]')")
            .execute(&pool)
            .await
            .unwrap();
        let states: Vec<(String, bool)> =
            sqlx::query_as("SELECT name, enabled FROM sources ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            states,
            [
                ("off".into(), false),
                ("on".into(), true),
                ("new".into(), true)
            ]
        );
    }

    /// 0013 on a database in use: the events stay, and only the calendars are read again in full.
    #[tokio::test]
    async fn event_timezone_migration_reads_the_calendars_again() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        let before = Migrator {
            migrations: MIGRATOR
                .iter()
                .filter(|m| m.version < 13)
                .cloned()
                .collect(),
            ..Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sources (kind, name, config, http_etag, http_last_modified) VALUES
                 ('ics', 'agenda', '{}', 'v', 'lm'), ('rss', 'blog', '{}', 'v', 'lm');
             INSERT INTO events (uid, title, start_at, rrule)
                 VALUES ('s', 'Cours', '2027-01-05T01:00:00Z', 'FREQ=WEEKLY');",
        )
        .execute(&pool)
        .await
        .unwrap();
        MIGRATOR.run(&pool).await.unwrap();
        let cached: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT name, http_etag IS NOT NULL, http_last_modified IS NOT NULL FROM sources ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            cached,
            [("agenda".into(), false, false), ("blog".into(), true, true)]
        );
        let event: (String, Option<String>) =
            sqlx::query_as("SELECT rrule, to_jsonb(e)->>'rrule_tz' FROM events e")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(event, ("FREQ=WEEKLY".into(), None));
    }

    /// 0014 and 0016, each on a database that already synced: `RDATE` is only known once the calendars are read again.
    #[tokio::test]
    async fn rdate_migrations_read_the_calendars_again() {
        for first in [14, 16] {
            let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
            let before = Migrator {
                migrations: MIGRATOR
                    .iter()
                    .filter(|m| m.version < first)
                    .cloned()
                    .collect(),
                ..Migrator::DEFAULT
            };
            before.run(&pool).await.unwrap();
            sqlx::raw_sql(
            "INSERT INTO sources (kind, name, config, http_etag, http_last_modified) VALUES
                 ('ics', 'agenda', '{}', 'v', 'lm'), ('rss', 'blog', '{}', 'v', 'lm');
             INSERT INTO events (uid, title, start_at) VALUES ('s', 'Cours', '2027-01-05T01:00:00Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
            MIGRATOR.run(&pool).await.unwrap();
            let cached: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT name, http_etag IS NOT NULL, http_last_modified IS NOT NULL FROM sources ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
            assert_eq!(
                cached,
                [("agenda".into(), false, false), ("blog".into(), true, true)],
                "{first}"
            );
            let event: (String, Option<String>) =
                sqlx::query_as("SELECT title, to_jsonb(e)->>'has_rdate' FROM events e")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(event, ("Cours".into(), Some("false".into())));
        }
    }

    /// 0010 on a database in use, with or without `pg_trgm`: same rows, and the vectors have the new fields.
    #[tokio::test]
    async fn search_upgrade_migration_keeps_old_data() {
        for trigrams in [true, false] {
            let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
            let sql_of = |sql: &str| match trigrams {
                true => sql.to_string(),
                false => sql.replace("EXISTS pg_trgm", "EXISTS pg_trgm_absent"),
            };
            for migration in MIGRATOR.iter().filter(|m| m.version < 10) {
                let sql = sql_of(migration.sql.as_str());
                sqlx::raw_sql(AssertSqlSafe(sql))
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            // The longest vector: every word once.
            sqlx::raw_sql(
                r#"INSERT INTO events (uid, title, start_at, location, description) VALUES
                       ('a', 'Réunion', '2026-10-25T09:00Z', 'Bâtiment Curie', 'Budget annuel'),
                       ('b', 'Vide', '2026-10-25T09:00Z', NULL, NULL);
                   INSERT INTO tasks (title, labels, description) VALUES
                       ('Rapport', '["chimie"]', 'à relire'), ('Abîmée', 'pas du json', NULL);
                   INSERT INTO items (external_id, title, summary, body_md) VALUES
                       ('a', 'Cours', 'Résumé', 'Les réseaux'), ('b', 'Vide', NULL, NULL),
                       ('c', 'Long', NULL, (SELECT string_agg(to_hex(i), ' ') FROM generate_series(65536, 100000) i));
                   INSERT INTO notes (title) VALUES ('Note');"#,
            )
            .execute(&pool)
            .await
            .unwrap();
            let text = async |sql: &str| -> Vec<String> {
                sqlx::query_scalar(AssertSqlSafe(sql))
                    .fetch_all(&pool)
                    .await
                    .unwrap()
            };
            let all = "SELECT (to_jsonb(e) - 'search')::text FROM events e
                       UNION ALL SELECT (to_jsonb(t) - 'search')::text FROM tasks t
                       UNION ALL SELECT (to_jsonb(i) - 'search')::text FROM items i
                       UNION ALL SELECT (to_jsonb(n) - 'search')::text FROM notes n ORDER BY 1";
            let before = text(all).await;
            assert_eq!(before.len(), 8);
            let migration = MIGRATOR
                .iter()
                .find(|m| m.version == 10)
                .expect("migration 0010");
            sqlx::raw_sql(migration.sql.clone())
                .execute(&pool)
                .await
                .unwrap();
            assert_eq!(text(all).await, before);

            for (table, word, title) in [
                ("events", "reunion", "Réunion"),
                ("events", "curie", "Réunion"),
                ("events", "budget", "Réunion"),
                ("tasks", "chimie", "Rapport"),
                ("tasks", "relire", "Rapport"),
                ("items", "resume", "Cours"),
                ("items", "reseau", "Cours"),
            ] {
                let found =
                    format!("SELECT title FROM {table} WHERE search @@ search_query('{word}')");
                assert_eq!(text(&found).await, [title], "{table} {word}");
            }
            // The vector follows a change.
            sqlx::raw_sql("UPDATE tasks SET labels = '[]' WHERE title = 'Rapport'")
                .execute(&pool)
                .await
                .unwrap();
            let label = "SELECT title FROM tasks WHERE search @@ search_query('chimie')";
            assert!(text(label).await.is_empty());

            let indexes = "SELECT indexname::text FROM pg_indexes
                           WHERE indexname IN ('events_search', 'tasks_search', 'items_search') ORDER BY 1";
            assert_eq!(
                text(indexes).await,
                ["events_search", "items_search", "tasks_search"]
            );
            let index = "SELECT indexname::text FROM pg_indexes
                         WHERE indexname IN ('events_title_trgm', 'notes_title_trgm')";
            assert_eq!(text(index).await.len(), if trigrams { 2 } else { 0 });
        }
    }

    /// 0018 on a database in use, with an empty search_path as in a restore: every mix of flags keeps its meaning.
    #[tokio::test]
    async fn task_and_event_booleans_migration_keeps_each_row() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        let before = Migrator {
            migrations: MIGRATOR
                .iter()
                .filter(|m| m.version < 18)
                .cloned()
                .collect(),
            ..Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at, end_at, all_day, hidden, manual, archived, purged)
                 SELECT 'e' || n, 'Congé ' || n, '2026-12-24T23:00Z', '2026-12-25T23:00Z',
                        n & 1, n >> 1 & 1, n >> 2 & 1, n >> 3 & 1, n >> 4 & 1 FROM generate_series(0, 31) n;
             INSERT INTO tasks (title, due_at, managed_by_source, due_all_day, purged)
                 SELECT 'Tâche ' || n, '2026-12-24T22:59Z', n & 1, n >> 1 & 1, n >> 2 & 1
                 FROM generate_series(0, 7) n;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let text = async |sql: &str| -> Vec<String> {
            sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        let rows = |event_flags: &str, task_flags: &str| {
            format!(
                "SELECT (to_jsonb(e) || {event_flags})::text FROM events e
                 UNION ALL SELECT (to_jsonb(t) || {task_flags})::text FROM tasks t ORDER BY 1"
            )
        };
        let expected = text(&rows(
            "jsonb_build_object('all_day', all_day <> 0, 'hidden', hidden <> 0, 'manual', manual <> 0,
                                'archived', archived <> 0, 'purged', purged <> 0)",
            "jsonb_build_object('managed_by_source', managed_by_source <> 0, 'due_all_day', due_all_day <> 0,
                                'purged', purged <> 0)",
        ))
        .await;
        assert_eq!(expected.len(), 40);
        let schema = "SELECT indexdef FROM pg_indexes WHERE tablename IN ('events', 'tasks')
                      UNION ALL SELECT pg_get_triggerdef(oid) FROM pg_trigger WHERE NOT tgisinternal
                      UNION ALL SELECT conname || pg_get_constraintdef(oid) FROM pg_constraint
                                WHERE conrelid IN ('events'::regclass, 'tasks'::regclass) AND contype <> 'n'
                      ORDER BY 1";
        let schema_before = text(schema).await;
        // Accepted by the old columns, never written by Helvyx: any other number is a yes.
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at, end_at, all_day, hidden, manual, archived, purged)
                 VALUES ('odd', 'x', '2026-12-24T23:00Z', '2026-12-25T23:00Z', 2, -1, 3, 4, 5);
             INSERT INTO tasks (title, due_at, managed_by_source, due_all_day, purged)
                 VALUES ('odd', '2026-12-24T22:59Z', 2, -1, 3);",
        )
        .execute(&pool)
        .await
        .unwrap();

        let migration = MIGRATOR.iter().find(|m| m.version == 18).unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "BEGIN; SET LOCAL search_path = ''; {} COMMIT;",
            migration.sql.as_str()
        )))
        .execute(&pool)
        .await
        .unwrap();

        let odd =
            "SELECT concat_ws(' ', all_day, hidden, manual, archived, purged, start_date, end_date)
                       FROM events WHERE uid = 'odd'
                   UNION ALL SELECT concat_ws(' ', managed_by_source, due_all_day, purged, due_date)
                       FROM tasks WHERE title = 'odd'";
        assert_eq!(
            text(odd).await,
            ["t t t t t 2026-12-25 2026-12-26", "t t t 2026-12-24"]
        );
        sqlx::raw_sql(
            "DELETE FROM events WHERE uid = 'odd'; DELETE FROM tasks WHERE title = 'odd'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(text(&rows("'{}'", "'{}'")).await, expected);
        assert_eq!(text(schema).await, schema_before);

        // The defaults, and the triggers that follow a flag.
        sqlx::raw_sql(
            "INSERT INTO events (uid, title, start_at) VALUES ('new', 'x', '2026-12-24T23:00Z');
             INSERT INTO tasks (title, due_at) VALUES ('new', '2026-12-24T22:59Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let new = "SELECT concat_ws(' ', all_day, hidden, manual, archived, purged, start_date)
                       FROM events WHERE uid = 'new'
                   UNION ALL SELECT concat_ws(' ', managed_by_source, due_all_day, purged, due_date)
                       FROM tasks WHERE title = 'new'";
        assert_eq!(text(new).await, ["f f f f f", "t f f"]);
        sqlx::raw_sql("UPDATE events SET all_day = true; UPDATE tasks SET due_all_day = true")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            text(new).await,
            ["t f f f f 2026-12-25", "t t f 2026-12-24"]
        );
    }

    /// 0019 on a database in use, with an empty search_path as in a restore: a task whose line is gone keeps its
    /// state and loses the old label, in the search too. The same word written by hand stays.
    #[tokio::test]
    async fn missing_label_migration_keeps_the_state_and_the_labels_of_the_user() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        let before = Migrator {
            migrations: MIGRATOR
                .iter()
                .filter(|m| m.version < 19)
                .cloned()
                .collect(),
            ..Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO tasks (title, origin, source_missing_since, labels) VALUES
                 ('gone', 'source', '2026-12-01T08:00Z', '["obsidian", "due", "absente de la note"]'),
                 ('only', 'source', '2026-12-01T08:00Z', '["absente de la note"]'),
                 ('taken out by the user', 'source', '2026-12-01T08:00Z', '["mine"]'),
                 ('there', 'source', NULL, '["obsidian"]'),
                 ('by hand', 'manual', NULL, '["absente de la note", "mine"]'),
                 -- The CHECK of 0012 accepts these two, jsonb does not: they must not stop the server.
                 ('unreadable', 'source', '2026-12-01T08:00Z', '["absente de la note", "\ud800"]'),
                 ('unreadable', 'source', '2026-12-01T08:00Z', '["absente de la note", "\u0000"]');"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let migration = MIGRATOR.iter().find(|m| m.version == 19).expect("0019");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "BEGIN; SET LOCAL search_path = ''; {} COMMIT;",
            migration.sql.as_str()
        )))
        .execute(&pool)
        .await
        .unwrap();
        let rows: Vec<(String, bool, String, bool)> = sqlx::query_as(
            "SELECT title, coalesce(source_missing_since = '2026-12-01T08:00Z', false),
                    (SELECT coalesce(string_agg(value, ',' ORDER BY value), '') FROM json_list(labels) AS value),
                    search @@ search_query('absente')
             FROM tasks WHERE title <> 'unreadable' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let unreadable: Vec<(String, bool)> = sqlx::query_as(
            "SELECT labels, source_missing_since IS NOT NULL FROM tasks WHERE title = 'unreadable' ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            unreadable,
            [
                (r#"["absente de la note", "\ud800"]"#.to_string(), true),
                (r#"["absente de la note", "\u0000"]"#.to_string(), true),
            ]
        );
        let row = |title: &str, gone, labels: &str, found| {
            (title.to_string(), gone, labels.to_string(), found)
        };
        assert_eq!(
            rows,
            [
                row("gone", true, "due,obsidian", false),
                row("only", true, "", false),
                row("taken out by the user", true, "mine", false),
                row("there", false, "obsidian", false),
                row("by hand", false, "absente de la note,mine", true),
            ]
        );
    }

    /// 0020 on a database in use, with an empty search_path as in a restore: `json_list` gives the same lists as
    /// before, and the four columns refuse what is not a list.
    #[tokio::test]
    async fn json_list_migration_keeps_every_list_and_checks_the_four_columns() {
        let pool = PgPool::connect(&crate::testdb::url().await).await.unwrap();
        let before = Migrator {
            migrations: MIGRATOR
                .iter()
                .filter(|m| m.version < 20)
                .cloned()
                .collect(),
            ..Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        // The last two are lists for IS JSON, not for jsonb: they read as empty and stay as they are.
        let lists = [
            "[]",
            r#"["b", "a","a"]"#,
            r#"["École", "a\"b", "\u00c9", null, 1, {"x": [2]}, ["y"]]"#,
            r#"["a", "\ud800"]"#,
            r#"["a", "\u0000"]"#,
        ];
        let damaged = [r#"{"a":1}"#, "oops", "", r#"["a""#, "123", r#""a""#, "null"];
        let raws: Vec<&str> = lists.into_iter().chain(damaged).collect();
        sqlx::raw_sql("CREATE TABLE raws (id bigint GENERATED ALWAYS AS IDENTITY, raw text)")
            .execute(&pool)
            .await
            .unwrap();
        for sql in [
            "INSERT INTO raws (raw) SELECT unnest($1::text[] || NULL::text)",
            "INSERT INTO events (uid, title, start_at, labels)
             SELECT 'u' || n, 'Réunion', now(), raw FROM unnest($1::text[]) WITH ORDINALITY AS t(raw, n)",
            "INSERT INTO items (external_id, title, labels)
             SELECT 'x' || n, 'Réunion', raw FROM unnest($1::text[]) WITH ORDINALITY AS t(raw, n)",
        ] {
            sqlx::query(sql).bind(&raws).execute(&pool).await.unwrap();
        }
        let read = async || -> Vec<(i64, Option<Vec<Option<String>>>)> {
            sqlx::query_as(
                "SELECT id, (SELECT array_agg(v ORDER BY n) FROM json_list(raw) WITH ORDINALITY AS t(v, n))
                 FROM raws ORDER BY id",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        let old = read().await;
        assert_eq!(old.len(), raws.len() + 1);
        assert_eq!(old.iter().filter(|(_, list)| list.is_some()).count(), 2);

        let migration = MIGRATOR.iter().find(|m| m.version == 20).expect("0020");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "BEGIN; SET LOCAL search_path = ''; {}
             CREATE TEMP TABLE no_path AS SELECT value FROM public.json_list('[\"a\"]') AS value; COMMIT;",
            migration.sql.as_str()
        )))
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(read().await, old);

        let expected: Vec<&str> = lists.into_iter().chain(damaged.map(|_| "[]")).collect();
        for table in ["events", "items"] {
            let labels: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT labels FROM {table} WHERE search @@ search_query('reunion') ORDER BY id"
            )))
            .fetch_all(&pool)
            .await
            .unwrap();
            assert_eq!(labels, expected, "{table}");
        }
        sqlx::raw_sql(
            "INSERT INTO tasks (title) VALUES ('t'); INSERT INTO notes (title) VALUES ('n')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (table, column) in [
            ("events", "labels"),
            ("items", "labels"),
            ("tasks", "labels"),
            ("notes", "tags"),
        ] {
            for bad in damaged {
                let error = sqlx::query(AssertSqlSafe(format!("UPDATE {table} SET {column} = $1")))
                    .bind(bad)
                    .execute(&pool)
                    .await
                    .expect_err(bad)
                    .into_database_error()
                    .unwrap();
                assert_eq!(
                    error.constraint(),
                    Some(&*format!("{table}_{column}_json_array")),
                    "{bad}"
                );
            }
        }
    }
}
