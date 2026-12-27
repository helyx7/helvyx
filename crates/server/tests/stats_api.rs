use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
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
async fn the_period_is_30_days_unless_asked_and_every_figure_says_it() {
    let temp = TestDir::new();
    let (_pool, app, cookie) = logged_in_app(&temp).await;
    for (query, period, days) in [
        ("", "30d", 30),
        ("?period=7d", "7d", 7),
        ("?period=30d", "30d", 30),
        ("?period=12w", "12w", 84),
    ] {
        let response = send(&app, &format!("/api/stats{query}"), Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let stats = body_json(response).await;
        assert_eq!(stats["period"], period);
        let day = |value: &Value| -> chrono::NaiveDate { value.as_str().unwrap().parse().unwrap() };
        assert_eq!(
            (day(&stats["to"]) - day(&stats["from"])).num_days() + 1,
            days
        );
        // Over the period, both days included; as of now, the instant; to come, seven days from today.
        for section in ["punctuality", "time"] {
            for (name, figure) in stats[section].as_object().unwrap() {
                assert_eq!(figure["from"], stats["from"], "{name}");
                assert_eq!(figure["to"], stats["to"], "{name}");
            }
        }
        for figure in [&stats["coming"]["open"], &stats["coming"]["overdue"]] {
            assert_eq!(figure["value"], 0);
            assert!(figure["at"].is_string() && figure["from"].is_null());
        }
        for name in ["due", "hours", "days"] {
            let figure = &stats["coming"][name];
            assert_eq!(figure["from"], stats["to"], "{name}");
            assert_eq!((day(&figure["to"]) - day(&figure["from"])).num_days(), 6);
        }
    }
}

#[tokio::test]
async fn another_period_is_refused_with_a_message() {
    let temp = TestDir::new();
    let (_pool, app, cookie) = logged_in_app(&temp).await;
    for query in ["14d", "", "7D", "7d%20", "-1"] {
        let response = send(&app, &format!("/api/stats?period={query}"), Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query:?}");
        let error = body_json(response).await["error"].to_string();
        assert!(error.contains("7d, 30d or 12w"), "{error}");
    }
}

#[tokio::test]
async fn the_payload_has_the_documented_shape() {
    let temp = TestDir::new();
    let (pool, app, cookie) = logged_in_app(&temp).await;
    // Finished and counted at once: the figures of the days are checked in crates/core/src/stats.rs.
    sqlx::query(
        "INSERT INTO tasks (title, status, done_at, category, origin) VALUES ('t', 'done', now(), 'Maths', 'manual')",
    )
    .execute(&pool)
    .await
    .expect("insert task");
    let stats = body_json(send(&app, "/api/stats?period=7d", Some(&cookie)).await).await;
    let to = &stats["to"];
    assert_eq!(
        stats["punctuality"]["finished"],
        json!({ "value": 1, "from": stats["from"], "to": to })
    );
    assert_eq!(
        stats["punctuality"]["days"]["value"][6],
        json!({ "day": to, "on_time": 0, "late": 0, "no_due": 1 })
    );
    assert!(stats["punctuality"]["on_time_rate"]["value"].is_null());
    assert_eq!(stats["min_sample"], 5);
    assert_eq!(
        stats["time"]["categories"]["value"],
        json!([{ "name": "Maths", "finished": 1 }])
    );
    assert_eq!(
        stats["coming"]["days"]["value"][0],
        json!({ "day": to, "due": 0, "hours": 0.0 })
    );
    assert_eq!(stats["sources"]["in_error"]["value"], 0);
}
