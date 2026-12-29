//! Migration 0012 (partial indexes, JSON lists checked by PostgreSQL) and `GET /api/dashboard`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config, db::MIGRATOR};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use tower::ServiceExt;

#[tokio::test]
async fn damaged_lists_are_emptied_then_refused() {
    let pool = PgPool::connect(&helvyx_core::testdb::url().await)
        .await
        .unwrap();
    for migration in MIGRATOR.iter().filter(|m| m.version < 12) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::raw_sql(
        r#"INSERT INTO notes (title, tags) VALUES ('a', 'oops'), ('b', '{}'), ('c', '["cours"]'), ('d', '[]');
           INSERT INTO tasks (title, labels) VALUES ('a', 'oops'), ('b', '123'), ('c', '["cours"]'), ('d', '');
           INSERT INTO sources (kind, name, config) VALUES ('ics', 's', 'oops');"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let migration = MIGRATOR.iter().find(|m| m.version == 12).unwrap();
    sqlx::raw_sql(migration.sql.clone())
        .execute(&pool)
        .await
        .unwrap();

    let column = async |sql: &str| -> Vec<String> {
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let cleaned = ["[]", "[]", r#"["cours"]"#, "[]"];
    assert_eq!(column("SELECT tags FROM notes ORDER BY id").await, cleaned);
    assert_eq!(
        column("SELECT labels FROM tasks ORDER BY id").await,
        cleaned
    );
    assert_eq!(column("SELECT config FROM sources").await, ["oops"]);

    for (table, list) in [("notes", "tags"), ("tasks", "labels")] {
        let sql = format!("INSERT INTO {table} (title, {list}) VALUES ('x', $1)");
        for bad in ["oops", "", "{}", "123", "null", r#"["a""#] {
            let error = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(bad)
                .execute(&pool)
                .await;
            let error = error.expect_err(bad).into_database_error().unwrap();
            assert!(error.is_check_violation(), "{table} {bad}: {error}");
            assert_eq!(
                error.constraint(),
                Some(&*format!("{table}_{list}_json_array"))
            );
        }
        for good in ["[]", r#"["a"]"#] {
            sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(good)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn the_partial_indexes_are_used() {
    let pool = helvyx_core::testdb::pool().await;
    sqlx::raw_sql(
        "INSERT INTO items (external_id, title, status, fetched_at)
             SELECT i::text, 'x', CASE WHEN i % 10 = 0 THEN 'trashed' ELSE 'new' END, now() - i * interval '1 minute'
             FROM generate_series(1, 2000) i;
         INSERT INTO documents (title, path, sha256) SELECT 'd', 'p', i::text FROM generate_series(1, 200) i;
         INSERT INTO notes (title, document_id)
             SELECT 'n', CASE WHEN i <= 200 THEN i END FROM generate_series(1, 1000) i;
         ANALYZE items, notes;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL enable_seqscan = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    for (index, sql) in [
        (
            "items_active_fetched",
            "SELECT id, title FROM items WHERE status NOT IN ('trashed', 'purged')
             ORDER BY fetched_at DESC, id DESC LIMIT 10",
        ),
        (
            "notes_document_id",
            "SELECT id FROM notes WHERE document_id = 7",
        ),
    ] {
        let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!("EXPLAIN {sql}")))
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        let plan = plan.join("\n");
        assert!(plan.contains(index), "{index}:\n{plan}");
        // The index gives the order: no sort of the whole table.
        assert!(!plan.contains("Sort"), "{plan}");
    }
}

struct App {
    dir: std::path::PathBuf,
    router: axum::Router,
    token: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    async fn with(name: &str, sql: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("helvyx-{name}-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        let state = build_state(cfg).await.unwrap();
        let pool = state.pool.clone();
        auth::create_user(&pool, "u", "test-password-123")
            .await
            .unwrap();
        let token = auth::create_agent_token(&pool).await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
        Self {
            dir,
            router: router(state),
            token,
        }
    }

    async fn get(&self, uri: &str) -> Value {
        let request = Request::builder()
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .body(Body::empty())
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

#[tokio::test]
async fn the_dashboard_keeps_its_shape_and_counts() {
    let app = App::with(
        "dashboard",
        "INSERT INTO sources (id, kind, name) VALUES (1, 'ics', 'École');
         INSERT INTO items (id, source_id, external_id, kind, title, category, status, due_at, fetched_at) VALUES
             (1, 1, 'a', 'task', 'En retard', 'Cours', 'new', now() - interval '1 day', now() - interval '3 hours'),
             (2, 1, 'b', 'task', 'À venir', 'Cours', 'read', now() + interval '1 day', now() - interval '2 hours'),
             (3, 1, 'c', 'document', 'Fiche', NULL, 'new', NULL, now() - interval '1 hour'),
             (4, 1, 'd', 'task', 'Jeté', 'Cours', 'trashed', now() + interval '1 day', now()),
             (5, 1, 'e', 'task', 'Purgé', 'Cours', 'purged', now() - interval '1 day', now());
         INSERT INTO documents (title, path, sha256) VALUES ('Fiche', 'p', 'h');
         INSERT INTO notes (title) VALUES ('Une'), ('Deux');
         INSERT INTO tasks (title, status, due_at, remind_at, trashed_at) VALUES
             ('En retard', 'late', now() - interval '1 day', NULL, NULL),
             ('Reportée', 'open', now() - interval '1 day', now() + interval '1 day', NULL),
             ('Sans date', 'open', NULL, NULL, NULL),
             ('Faite', 'done', now() - interval '1 day', NULL, NULL),
             ('Jetée', 'open', now() - interval '1 day', NULL, now());
         INSERT INTO events (uid, title, start_at, end_at, hidden, trashed_at) VALUES
             ('next', 'Demain', now() + interval '1 day', NULL, false, NULL),
             ('hidden', 'Masqué', now() + interval '1 day', NULL, true, NULL),
             ('trashed', 'Jeté', now() + interval '1 day', NULL, false, now()),
             ('past', 'Il y a cinq jours', now() - interval '5 days', NULL, false, NULL),
             ('old', 'Il y a vingt jours', now() - interval '20 days', NULL, false, NULL);
         INSERT INTO sync_runs (source_id, status, items_new) VALUES (1, 'ok', 5);",
    )
    .await;
    let body = app.get("/api/dashboard").await;

    assert_eq!(
        keys(&body),
        [
            "by_kind",
            "inbox",
            "last_runs",
            "overdue",
            "past_events",
            "per_day",
            "recent",
            "sync",
            "totals",
            "trash",
            "upcoming"
        ]
    );
    assert_eq!(
        body["totals"],
        json!({
            "items": 3, "unread": 2, "documents": 1, "notes": 2, "events_upcoming": 1,
            "tasks_open": 3, "tasks_overdue": 1, "past_events": 1, "trash": 3,
        })
    );
    // The badge and the list agree: 14 days at least.
    assert_eq!(body["past_events"], 1);
    let past = app.get("/api/events/past").await;
    assert_eq!(past.as_array().unwrap().len(), 1);
    assert_eq!(body["trash"], 3);
    assert_eq!(body["inbox"], 1);
    assert_eq!(
        body["by_kind"],
        json!([{"key": "task", "count": 2}, {"key": "document", "count": 1}])
    );
    assert_eq!(keys(&body["per_day"][0]), ["count", "day"]);
    assert_eq!(body["per_day"][0]["count"], 3);
    let titles = |list: &str| -> Vec<&str> {
        let rows = body[list].as_array().unwrap();
        rows.iter().map(|r| r["title"].as_str().unwrap()).collect()
    };
    assert_eq!(titles("upcoming"), ["À venir"]);
    assert_eq!(titles("overdue"), ["En retard"]);
    assert_eq!(titles("recent"), ["Fiche", "À venir", "En retard"]);
    assert_eq!(body["last_runs"][0]["items_new"], 5);
    assert_eq!(
        keys(&body["sync"]),
        ["interval_minutes", "last_sync_at", "mode", "next_sync_at"]
    );
}

#[tokio::test]
async fn an_empty_dashboard_counts_zero_items() {
    let app = App::with("dashboard-empty", "SELECT 1").await;
    let body = app.get("/api/dashboard").await;
    assert_eq!(body["totals"]["items"], 0);
    assert_eq!(body["by_kind"], json!([]));
}

/// As in `GET /api/search`: a text with a sign is also looked for in the summary.
#[tokio::test]
async fn a_document_is_found_by_its_summary_as_written() {
    let app = App::with(
        "documents-summary",
        "INSERT INTO items (id, external_id, kind, title, summary, body_md) VALUES
             (1, 'a', 'document', 'a.md', 'Résumé en F#', NULL),
             (2, 'b', 'document', 'b.md', NULL, 'Texte en F#'),
             (3, 'c', 'document', 'c.md', 'Résumé en F', 'Texte');
         INSERT INTO documents (id, item_id, title, path, sha256) SELECT id, id, title, 'p', external_id FROM items;",
    )
    .await;
    let found = app.get("/api/documents?q=F%23").await;
    let mut ids: Vec<i64> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_i64().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2]);
}
