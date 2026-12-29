//! The hub's PostgreSQL connections, the database part of its health report, and a file put back to an earlier content.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::health::{self, Level};
use helvyx_core::models::Source;
use helvyx_core::{auth, config::Config, db};
use helvyx_server::{AppState, build_state, listen_for_refresh, router};
use serde_json::Value;
use sqlx::AssertSqlSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

/// Removed at the end of the test, also when it panics.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn hub() -> (TempDir, AppState) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir =
        TempDir(std::env::temp_dir().join(format!("helvyx-pg-ops-{}-{n}", std::process::id())));
    let mut cfg = Config::default();
    cfg.paths.data_dir = dir.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    (dir, state)
}

async fn show(pool: &sqlx::PgPool, name: &str) -> String {
    sqlx::query_scalar("SELECT current_setting($1)")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn requests_have_a_time_limit_and_setup_has_none() {
    let (_dir, state) = hub().await;
    assert_eq!(show(&state.pool, "application_name").await, "helvyx");
    assert_eq!(show(&state.pool, "statement_timeout").await, "8s");

    // What the migrations run on.
    let setup = db::open(&state.cfg).await.unwrap();
    assert_eq!(show(&setup, "application_name").await, "helvyx");
    assert_eq!(show(&setup, "statement_timeout").await, "0");
}

#[tokio::test]
async fn a_waiting_listener_outlives_the_idle_limit_of_the_server() {
    let (_dir, state) = hub().await;
    let name: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER DATABASE {name} SET idle_session_timeout = '500ms'"
    )))
    .execute(&state.pool)
    .await
    .unwrap();
    // The limit is real for a connection that does not ask for another one.
    let other = sqlx::PgPool::connect(&state.cfg.database.url)
        .await
        .unwrap();
    assert_eq!(show(&other, "idle_session_timeout").await, "500ms");
    other.close().await;

    let task = tokio::spawn(listen_for_refresh(state.clone()));
    let listener = async || -> Vec<i32> {
        sqlx::query_scalar(
            "SELECT pid FROM pg_stat_activity WHERE datname = current_database()
             AND application_name = 'helvyx' AND query LIKE 'LISTEN %'",
        )
        .fetch_all(&state.pool)
        .await
        .unwrap()
    };
    let first = timeout(Duration::from_secs(10), async {
        loop {
            let pids = listener().await;
            if !pids.is_empty() {
                return pids;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("no listener");
    sleep(Duration::from_millis(1500)).await;
    assert_eq!(listener().await, first, "the listener was closed");

    state.begin_shutdown();
    timeout(Duration::from_secs(2), task)
        .await
        .expect("the listener did not stop")
        .unwrap();
}

#[tokio::test]
async fn the_health_report_says_what_the_database_checks() {
    let (_dir, state) = hub().await;
    let report = || health::report(&state.cfg, &state.pool, chrono::Utc::now());
    let checksums = show(&state.pool, "data_checksums").await == "on";

    let healthy = report().await;
    assert_eq!(healthy.facts.data_checksums, Some(checksums));
    assert_eq!(healthy.facts.integrity_ok, checksums.then_some(true));
    let warned = healthy
        .problems
        .iter()
        .find(|p| p.id == "database:checksums");
    let passed = healthy
        .passing
        .iter()
        .any(|c| c.label == "Database integrity");
    assert_eq!(warned.is_some(), !checksums);
    assert_eq!(passed, checksums);
    if let Some(problem) = warned {
        assert_eq!(problem.level, Level::Warning);
        assert!(problem.action.contains("pg_checksums --enable"));
    }
    let others: Vec<_> = healthy
        .problems
        .iter()
        .filter(|p| p.area == "base" && p.id != "database:checksums")
        .collect();
    assert!(others.is_empty(), "{others:?}");
    let trigrams = |h: &health::Health| {
        let check = h.passing.iter().find(|c| c.label == "pg_trgm extension");
        check.unwrap().unset
    };
    assert!(healthy.facts.pg_trgm && !trigrams(&healthy));

    // An index left invalid, as an interrupted CREATE INDEX CONCURRENTLY does.
    sqlx::raw_sql(
        "DROP EXTENSION pg_trgm CASCADE;
         UPDATE pg_index SET indisvalid = false WHERE indexrelid = 'documents_item'::regclass;",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let damaged = report().await;
    assert!(!damaged.facts.pg_trgm && trigrams(&damaged));
    assert!(!damaged.problems.iter().any(|p| p.title.contains("pg_trgm")));
    assert_eq!(damaged.facts.invalid_indexes, 1);
    assert!(damaged.problems.iter().any(|p| p.id == "database:indexes"));
}

#[tokio::test]
async fn a_file_put_back_to_an_earlier_content_is_current_again() {
    let (dir, state) = hub().await;
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let token = auth::create_agent_token(&state.pool).await.unwrap();
    let files = dir.0.join("files");
    std::fs::create_dir_all(&files).unwrap();
    let source: Source = sqlx::query_as(
        "INSERT INTO sources (kind, name, config) VALUES ('local', 'Dossier', $1) RETURNING *",
    )
    .bind(serde_json::json!({ "path": files }).to_string())
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let app = router(state.clone());
    let found = async |query: &str| -> Vec<Value> {
        let request = Request::get(format!("/api/documents?q={query}"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    let count = async || -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM documents")
            .fetch_one(&state.pool)
            .await
            .unwrap()
    };
    // (new, updated, failed) of a sync, then the number of documents.
    let sync = async || {
        let done = state.engine.sync_source(&source).await;
        assert_eq!(done.error, None);
        ((done.new, done.updated, done.failed), count().await)
    };

    let (a, b) = ("contenu alpha", "contenu bravo");
    std::fs::write(files.join("fiche.txt"), a).unwrap();
    assert_eq!(sync().await, ((1, 0, 0), 1));
    let sha_a = found("alpha").await[0]["sha256"].clone();
    std::fs::write(files.join("fiche.txt"), b).unwrap();
    assert_eq!(sync().await, ((0, 1, 0), 2));
    let sha_b = found("bravo").await[0]["sha256"].clone();
    assert_ne!(sha_a, sha_b);

    std::fs::write(files.join("fiche.txt"), a).unwrap();
    assert_eq!(sync().await, ((0, 1, 0), 3));
    for _ in 0..2 {
        let alpha = found("alpha").await;
        assert_eq!(alpha.len(), 1);
        assert_eq!(alpha[0]["sha256"], sha_a, "the row of B answers for A");
        assert!(found("bravo").await.is_empty());
        // Nothing changed: nothing written.
        assert_eq!(sync().await, ((0, 0, 0), 3));
    }

    // A file put back before this fix: its last row is still B. The next sync repairs it, once.
    sqlx::raw_sql("DELETE FROM documents WHERE id = (SELECT max(id) FROM documents)")
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(found("alpha").await[0]["sha256"], sha_b);
    assert_eq!(sync().await, ((0, 0, 0), 3));
    assert_eq!(found("alpha").await[0]["sha256"], sha_a);
    assert_eq!(sync().await, ((0, 0, 0), 3));
}
