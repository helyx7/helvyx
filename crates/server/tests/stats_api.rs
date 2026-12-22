use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use chrono::{DateTime, Duration, Utc};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT_TEST_DIR: AtomicUsize = AtomicUsize::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let n = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("helvyx-stats-api-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create isolated test directory");
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn send(app: &axum::Router, uri: &str, cookie: Option<&str>) -> Response<Body> {
    let mut request = Request::builder().method("GET").uri(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).expect("valid request"))
        .await
        .expect("router response")
}

async fn body_json(response: Response<Body>) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read response body");
    serde_json::from_slice(&bytes).expect("valid JSON response")
}

/// RFC 3339 in the format the database stores.
fn ts(at: DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

async fn logged_in_app(temp: &TestDir) -> (sqlx::PgPool, axum::Router, String) {
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token = "test-calendar-token".into();

    let state = build_state(cfg).await.expect("build isolated app state");
    auth::create_user(&state.pool, "test-user", "test-password-123")
        .await
        .expect("create test account");
    let pool = state.pool.clone();
    let app = router(state);

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"username": "test-user", "password": "test-password-123"}).to_string(),
                ))
                .expect("valid login request"),
        )
        .await
        .expect("login response");
    assert_eq!(login.status(), StatusCode::OK);
    let cookie = login
        .headers()
        .get(header::SET_COOKIE)
        .expect("login cookie")
        .to_str()
        .expect("cookie header")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();
    (pool, app, cookie)
}

#[tokio::test]
async fn stats_require_a_session() {
    let temp = TestDir::new();
    let (_pool, app, _cookie) = logged_in_app(&temp).await;
    let response = send(&app, "/api/stats", None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn empty_database_returns_zeros_and_full_windows() {
    let temp = TestDir::new();
    let (_pool, app, cookie) = logged_in_app(&temp).await;

    let response = send(&app, "/api/stats", Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let stats = body_json(response).await;

    let done = stats["tasks"]["done_per_week"]
        .as_array()
        .expect("done weeks");
    assert_eq!(done.len(), 8);
    assert!(done.iter().all(|week| week["count"] == 0));
    assert_eq!(stats["tasks"]["open"], 0);
    assert_eq!(stats["tasks"]["overdue"], 0);
    assert!(stats["tasks"]["avg_done_delay_days"].is_null());
    assert_eq!(stats["tasks"]["done_delay_sample"], 0);
    assert!(
        stats["tasks"]["by_category"]
            .as_array()
            .expect("categories")
            .is_empty()
    );

    assert_eq!(
        stats["courses"]["weeks"]
            .as_array()
            .expect("course weeks")
            .len(),
        9
    );
    assert!(
        stats["courses"]["modules"]
            .as_array()
            .expect("modules")
            .is_empty()
    );

    let days = stats["imports"]["days"].as_array().expect("import days");
    assert_eq!(days.len(), 14);
    assert!(
        stats["imports"]["by_source"]
            .as_array()
            .expect("sources")
            .is_empty()
    );
    assert!(
        stats["imports"]["errors"]
            .as_array()
            .expect("errors")
            .is_empty()
    );

    assert_eq!(stats["library"]["documents"], 0);
    assert_eq!(stats["library"]["notes"], 0);
    assert!(stats["timezone"].is_string());
}

#[tokio::test]
async fn stats_payload_has_the_documented_shape() {
    let temp = TestDir::new();
    let (pool, app, cookie) = logged_in_app(&temp).await;
    let now = Utc::now();

    let source_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO sources (kind, name) VALUES ('ics', 'Moodle') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert source");
    // Two recent imports and one older than the 14-day window.
    for (external, created) in [
        ("a", now - Duration::days(1)),
        ("b", now - Duration::days(2)),
        ("c", now - Duration::days(60)),
    ] {
        sqlx::query(
            "INSERT INTO items (source_id, external_id, title, created_at) VALUES ($1, $2, 'Élément', $3)",
        )
        .bind(source_id)
        .bind(external)
        .bind(ts(created))
        .execute(&pool)
        .await
        .expect("insert item");
    }

    // Done task, due 4 days ago, finished yesterday: 3 days late.
    sqlx::query(
        "INSERT INTO tasks (title, status, due_at, done_at, category, origin)
         VALUES ('Rapport', 'done', $1, $2, 'Maths', 'manual')",
    )
    .bind(ts(now - Duration::days(4)))
    .bind(ts(now - Duration::days(1)))
    .execute(&pool)
    .await
    .expect("insert done task");
    // Trashed done task: not counted anywhere.
    sqlx::query(
        "INSERT INTO tasks (title, status, due_at, done_at, trashed_at, origin)
         VALUES ('Supprimée', 'done', $1, $2, $3, 'manual')",
    )
    .bind(ts(now - Duration::days(1)))
    .bind(ts(now - Duration::days(1)))
    .bind(ts(now))
    .execute(&pool)
    .await
    .expect("insert trashed task");
    // Open task, overdue, no category.
    sqlx::query(
        "INSERT INTO tasks (title, status, due_at, origin) VALUES ('En retard', 'open', $1, 'manual')",
    )
    .bind(ts(now - Duration::days(2)))
    .execute(&pool)
    .await
    .expect("insert overdue task");

    // A one-off course tomorrow (2 h, no category) and a weekly series (1 h, from a week ago).
    sqlx::query(
        "INSERT INTO events (uid, title, start_at, end_at) VALUES ('one', 'Cours ponctuel', $1, $2)",
    )
    .bind(ts(now + Duration::days(1)))
    .bind(ts(now + Duration::days(1) + Duration::hours(2)))
    .execute(&pool)
    .await
    .expect("insert one-off event");
    sqlx::query(
        "INSERT INTO events (uid, title, start_at, end_at, rrule, category)
         VALUES ('weekly', 'Labo', $1, $2, 'FREQ=WEEKLY', 'Réseaux')",
    )
    .bind(ts(now - Duration::days(7)))
    .bind(ts(now - Duration::days(7) + Duration::hours(1)))
    .execute(&pool)
    .await
    .expect("insert weekly event");

    // A failed sync and one document plus one note.
    sqlx::query(
        "INSERT INTO sync_runs (source_id, started_at, status, error) VALUES ($1, $2, 'error', 'Connexion refusée')",
    )
    .bind(source_id)
    .bind(ts(now - Duration::days(1)))
    .execute(&pool)
    .await
    .expect("insert sync run");
    sqlx::query("INSERT INTO documents (title, path, sha256) VALUES ('Sujet', 'sujet.pdf', 'x')")
        .execute(&pool)
        .await
        .expect("insert document");
    sqlx::query("INSERT INTO notes (title, body_md) VALUES ('Idée', 'Texte')")
        .execute(&pool)
        .await
        .expect("insert note");

    let stats = body_json(send(&app, "/api/stats", Some(&cookie)).await).await;

    // Shape and wiring only. Buckets, averages and windows depend on the clock,
    // so they are checked by the unit tests in crates/core/src/stats.rs.
    assert_eq!(
        stats["tasks"]["done_per_week"]
            .as_array()
            .expect("done weeks")
            .len(),
        8
    );
    assert!(
        stats["tasks"]["avg_done_delay_days"].is_number()
            || stats["tasks"]["avg_done_delay_days"].is_null()
    );
    assert!(stats["tasks"]["by_category"].is_array());
    assert_eq!(
        stats["courses"]["weeks"]
            .as_array()
            .expect("course weeks")
            .len(),
        9
    );
    assert!(stats["courses"]["unparsed_series"].is_i64());
    assert!(stats["courses"]["modules"].is_array());
    assert_eq!(
        stats["imports"]["days"]
            .as_array()
            .expect("import days")
            .len(),
        14
    );
    assert_eq!(stats["imports"]["by_source"][0]["source"], "Moodle");
    let errors = stats["imports"]["errors"].as_array().expect("errors");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["error"], "Connexion refusée");

    assert_eq!(stats["library"]["documents"], 1);
    assert_eq!(stats["library"]["documents_added"], 1);
    assert_eq!(stats["library"]["notes"], 1);
    assert_eq!(stats["library"]["notes_added"], 1);
}
