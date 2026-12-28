//! No silent truncation of the lists (#146): `limit`, `offset` and the exact `X-Total-Count`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::Value;
use sqlx::AssertSqlSafe;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct App {
    dir: PathBuf,
    pool: sqlx::PgPool,
    router: axum::Router,
    token: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    async fn new(seed: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("helvyx-limits-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        let state = build_state(cfg).await.unwrap();
        auth::create_user(&state.pool, "u", "test-password-123")
            .await
            .unwrap();
        let token = auth::create_agent_token(&state.pool).await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(seed))
            .execute(&state.pool)
            .await
            .unwrap();
        App {
            dir,
            pool: state.pool.clone(),
            router: router(state),
            token,
        }
    }

    /// `X-Total-Count` and the raw body.
    async fn raw(&self, uri: &str) -> (Option<i64>, Vec<u8>) {
        let request = Request::builder()
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .body(Body::empty())
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let total = response
            .headers()
            .get("X-Total-Count")
            .map(|v| v.to_str().unwrap().parse().unwrap());
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (total, body.to_vec())
    }

    async fn get(&self, uri: &str) -> (i64, Value) {
        let (total, body) = self.raw(uri).await;
        let total = total.unwrap_or_else(|| panic!("{uri}: no X-Total-Count"));
        (total, serde_json::from_slice(&body).unwrap())
    }
}

fn ids(list: &Value) -> Vec<i64> {
    list.as_array()
        .expect("a JSON array")
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn tasks_past_the_limit_are_counted_and_reachable() {
    let app = App::new(
        "INSERT INTO tasks (title, due_at, origin)
         SELECT 'Dated ' || i, now() + i * interval '1 hour', 'manual' FROM generate_series(1, 300) i;
         INSERT INTO tasks (title, origin) VALUES ('No date', 'manual');",
    )
    .await;

    let (total, first) = app.get("/api/tasks").await;
    assert_eq!((total, ids(&first).len()), (301, 300));

    let (total, rest) = app.get("/api/tasks?offset=300").await;
    assert_eq!((total, ids(&rest).len()), (301, 1));
    assert_eq!(rest[0]["title"], "No date");

    for limit in ["5000", "999999"] {
        let (total, all) = app.get(&format!("/api/tasks?limit={limit}")).await;
        assert_eq!((total, ids(&all).len()), (301, 301));
    }

    let (total, found) = app.get("/api/tasks?q=No%20date").await;
    assert_eq!((total, ids(&found).len()), (1, 1));
    assert_eq!(found[0]["title"], "No date");

    // Out of range: clamped. Past the end: an empty page that still says the total.
    let (_, one) = app.get("/api/tasks?limit=0&offset=-5").await;
    assert_eq!(ids(&one), ids(&first)[..1]);
    let (total, none) = app.get("/api/tasks?offset=9000").await;
    assert_eq!((total, ids(&none).len()), (301, 0));
}

#[tokio::test]
async fn notes_pages_have_no_gap_and_no_duplicate() {
    // Same titles, same dates, accents and pins: only a full order keeps the pages apart.
    let app = App::new(
        "INSERT INTO notes (title, body_md, tags, pinned, updated_at)
         SELECT (ARRAY['Étude', 'etude', 'Zoo', 'abri', 'Œuvre'])[i % 5 + 1] || ' ' || i % 50,
                'texte', CASE WHEN i <= 3 THEN '[\"rare\"]' ELSE '[]' END, i % 100 = 0,
                timestamptz '2026-12-01' + (i % 7) * interval '1 day'
         FROM generate_series(1, 501) i;",
    )
    .await;

    for sort in ["updated", "title"] {
        let (total, first) = app.get(&format!("/api/notes?sort={sort}")).await;
        assert_eq!((total, first["total"].as_i64()), (501, Some(501)));
        let mut seen = ids(&first["notes"]);
        assert_eq!(seen.len(), 500);

        let (total, last) = app.get(&format!("/api/notes?sort={sort}&offset=500")).await;
        assert_eq!((total, last["total"].as_i64()), (501, Some(501)));
        assert_eq!(ids(&last["notes"]).len(), 1);
        seen.extend(ids(&last["notes"]));
        assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 501, "{sort}");

        // Small pages give the same order as one big page.
        let (_, all) = app.get(&format!("/api/notes?sort={sort}&limit=5000")).await;
        assert_eq!(ids(&all["notes"]), seen, "{sort}");
        let mut paged = Vec::new();
        for offset in (0..501).step_by(100) {
            let uri = format!("/api/notes?sort={sort}&limit=100&offset={offset}");
            paged.extend(ids(&app.get(&uri).await.1["notes"]));
        }
        assert_eq!(paged, seen, "{sort}");

        if sort == "title" {
            let titles: Vec<&str> = all["notes"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|n| n["pinned"] == false)
                .map(|n| n["title"].as_str().unwrap())
                .collect();
            let at = |start: &str| titles.iter().position(|t| t.starts_with(start)).unwrap();
            assert!(at("abri") < at("Étude") && at("Étude") < at("Œuvre"));
            assert!(at("Œuvre") < at("Zoo"));
        }
    }

    let (total, rare) = app.get("/api/notes?tag=rare&limit=2").await;
    assert_eq!((total, rare["total"].as_i64()), (3, Some(3)));
    assert_eq!(ids(&rare["notes"]).len(), 2);
    let (total, found) = app.get("/api/notes?q=zoo&limit=1&offset=1").await;
    assert_eq!((total, ids(&found["notes"]).len()), (100, 1));
}

#[tokio::test]
async fn inbox_total_follows_the_source_filter() {
    let app = App::new(
        "INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'A', '{\"n\":1}'), (2, 'ics', 'B', '{\"n\":2}');
         INSERT INTO items (source_id, external_id, kind, title)
         SELECT CASE WHEN i <= 200 THEN 1 ELSE 2 END, 'e' || i, 'event', 'Item ' || i FROM generate_series(1, 501) i;
         INSERT INTO items (source_id, external_id, kind, title) VALUES (1, 'doc', 'document', 'Not in the inbox');",
    )
    .await;

    let (total, first) = app.get("/api/inbox").await;
    let mut seen = ids(&first["items"]);
    assert_eq!((total, seen.len()), (501, 500));
    let (total, last) = app.get("/api/inbox?offset=500").await;
    assert_eq!((total, ids(&last["items"]).len()), (501, 1));
    seen.extend(ids(&last["items"]));
    assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 501);

    for (source, count) in [(1, 200), (2, 301), (99, 0)] {
        let (total, page) = app
            .get(&format!("/api/inbox?source={source}&limit=10"))
            .await;
        assert_eq!(total, count, "source {source}");
        assert_eq!(ids(&page["items"]).len() as i64, count.min(10));
        // The body keeps the counts of the whole inbox.
        assert_eq!(page["counts"]["total"], 501);
    }
}

/// Latency and size of long task lists (#146):
/// `cargo test --release -p helvyx-server --test list_limits_api -- --ignored --nocapture`
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn measure_long_task_lists() {
    // Every task has a 200-character description, 1 in 2 comes from a source, 1 in 5 has 3 checklist lines.
    let app = App::new("INSERT INTO sources (id, kind, name) VALUES (1, 'vault', 'Vault');").await;
    for (from, to) in [(1, 1000), (1001, 5000)] {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO items (id, source_id, external_id, kind, title)
             SELECT i, 1, 'e' || i, 'task', 'Task ' || i FROM generate_series({from}, {to}) i WHERE i % 2 = 0;
             INSERT INTO tasks (id, item_id, title, description, due_at, labels)
             SELECT i, CASE WHEN i % 2 = 0 THEN i END, 'Task ' || i, repeat('0123456789', 20),
                    now() + i * interval '1 hour', '[\"work\"]' FROM generate_series({from}, {to}) i;
             INSERT INTO task_checklist (task_id, text, position)
             SELECT i, 'Step ' || p, p FROM generate_series({from}, {to}) i, generate_series(1, 3) p WHERE i % 5 = 0;
             ANALYZE;"
        )))
        .execute(&app.pool)
        .await
        .unwrap();
        for limit in [300, 1000, 5000] {
            let uri = format!("/api/tasks?limit={limit}");
            app.raw(&uri).await; // warm-up
            let mut ms = Vec::new();
            let (mut bytes, mut rows) = (0, 0);
            for _ in 0..15 {
                let start = Instant::now();
                let (_, body) = app.raw(&uri).await;
                ms.push(start.elapsed().as_secs_f64() * 1000.0);
                bytes = body.len();
                rows = ids(&serde_json::from_slice(&body).unwrap()).len();
            }
            ms.sort_by(f64::total_cmp);
            println!(
                "{to} tasks, limit={limit}: {rows} rows, {bytes} bytes, median {:.1} ms, max {:.1} ms",
                ms[7], ms[14]
            );
        }
    }
}
