//! First launch (`/setup`): account creation while no user exists, closed after.

use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("helvyx-setup-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn app(temp: &TestDir) -> (axum::Router, sqlx::PgPool) {
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    let pool = state.pool.clone();
    (router(state), pool)
}

async fn send(app: &axum::Router, method: &str, uri: &str, body: Option<Value>) -> Response<Body> {
    let mut req = Request::builder().method(method).uri(uri);
    if body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    let bytes = body.map(|v| v.to_string()).unwrap_or_default();
    app.clone()
        .oneshot(req.body(Body::from(bytes)).unwrap())
        .await
        .unwrap()
}

async fn json_of(r: Response<Body>) -> Value {
    serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap()
}

fn location(r: &Response<Body>) -> &str {
    r.headers()[header::LOCATION].to_str().unwrap()
}

fn create_body(user: &str) -> Value {
    json!({ "username": user, "password": "first-run-pass" })
}

#[tokio::test]
async fn fresh_install_needs_setup_and_root_redirects_to_it() {
    let temp = TestDir::new();
    let (app, _) = app(&temp).await;

    let r = send(&app, "GET", "/api/setup/status", None).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json_of(r).await, json!({ "needed": true }));

    let r = send(&app, "GET", "/", None).await;
    assert!(r.status().is_redirection(), "{}", r.status());
    assert_eq!(location(&r), "/setup");

    let r = send(&app, "GET", "/setup", None).await;
    assert_eq!(r.status(), StatusCode::OK);
    let csp = r.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(csp.contains("default-src 'none'"), "{csp}");
    let html =
        String::from_utf8(to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
    assert!(html.contains("Créer un compte"));
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "external resource"
    );
}

/// The shell of the app loads before the login: these files are public and typed.
#[tokio::test]
async fn shell_assets_are_public() {
    let temp = TestDir::new();
    let (app, _) = app(&temp).await;
    for (path, kind) in [
        ("/fonts/gugi.woff2", "font/woff2"),
        ("/art/retro-hero-noir.svg", "image/svg+xml"),
        ("/art/chrome-star.webp", "image/webp"),
    ] {
        let r = send(&app, "GET", path, None).await;
        assert_eq!(r.status(), StatusCode::OK, "{path}");
        let found = r.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(found.starts_with(kind), "{path}: {found}");
    }
    let r = send(&app, "GET", "/art/unknown.webp", None).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn create_logs_in_then_setup_is_closed() {
    let temp = TestDir::new();
    let (app, _) = app(&temp).await;

    let r = send(&app, "POST", "/api/setup", Some(create_body("admin"))).await;
    assert_eq!(r.status(), StatusCode::CREATED);
    let cookie = r.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(
        cookie.starts_with("helvyx_session=") && cookie.contains("HttpOnly"),
        "{cookie}"
    );
    let session = cookie.split(';').next().unwrap().to_owned();

    // The session works like one from /api/login.
    let me = Request::get("/api/me")
        .header(header::COOKIE, &session)
        .body(Body::empty())
        .unwrap();
    let r = app.clone().oneshot(me).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json_of(r).await["username"], "admin");

    let r = send(&app, "GET", "/api/setup/status", None).await;
    assert_eq!(json_of(r).await, json!({ "needed": false }));

    let r = send(&app, "POST", "/api/setup", Some(create_body("intruder"))).await;
    assert_eq!(r.status(), StatusCode::CONFLICT);

    let r = send(&app, "GET", "/setup", None).await;
    assert!(r.status().is_redirection());
    assert_eq!(location(&r), "/");

    let r = send(&app, "GET", "/", None).await;
    assert_eq!(
        r.status(),
        StatusCode::OK,
        "dashboard served once an account exists"
    );

    // The normal login keeps working.
    let r = send(
        &app,
        "POST",
        "/api/login",
        Some(json!({ "username": "admin", "password": "first-run-pass" })),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn existing_cli_user_closes_setup() {
    let temp = TestDir::new();
    let (app, pool) = app(&temp).await;
    auth::create_user(&pool, "cli", "cli-password")
        .await
        .unwrap();

    let r = send(&app, "GET", "/api/setup/status", None).await;
    assert_eq!(json_of(r).await, json!({ "needed": false }));
    let r = send(&app, "POST", "/api/setup", Some(create_body("admin"))).await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn short_password_and_bad_username_are_refused() {
    let temp = TestDir::new();
    let (app, pool) = app(&temp).await;

    let r = send(
        &app,
        "POST",
        "/api/setup",
        Some(json!({ "username": "admin", "password": "123456789" })),
    )
    .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    assert!(
        json_of(r).await["error"]
            .as_str()
            .unwrap()
            .contains("10 characters")
    );

    let r = send(
        &app,
        "POST",
        "/api/setup",
        Some(json!({ "username": "a b", "password": "first-run-pass" })),
    )
    .await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    assert_eq!(auth::user_count(&pool).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_creates_make_only_one_account() {
    let temp = TestDir::new();
    let (app, pool) = app(&temp).await;

    let tries = (0..8).map(|i| {
        let app = app.clone();
        tokio::spawn(async move {
            send(
                &app,
                "POST",
                "/api/setup",
                Some(create_body(&format!("user{i}"))),
            )
            .await
            .status()
        })
    });
    let statuses: Vec<StatusCode> = futures::future::join_all(tries)
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();

    let created = statuses
        .iter()
        .filter(|s| **s == StatusCode::CREATED)
        .count();
    let refused = statuses
        .iter()
        .filter(|s| **s == StatusCode::CONFLICT)
        .count();
    assert_eq!((created, refused), (1, 7), "{statuses:?}");
    assert_eq!(auth::user_count(&pool).await.unwrap(), 1);
}

#[tokio::test]
async fn login_refuses_after_ten_failures_and_never_counts_a_success() {
    let temp = TestDir::new();
    let (app, _) = app(&temp).await;
    send(&app, "POST", "/api/setup", Some(create_body("admin"))).await;
    let login = async |user: &str, password: &str| {
        let body = json!({ "username": user, "password": password });
        let r = send(&app, "POST", "/api/login", Some(body)).await;
        (r.status().as_u16(), json_of(r).await["error"].clone())
    };
    for _ in 0..12 {
        assert_eq!(login("admin", "first-run-pass").await.0, 200);
    }
    // The same answer for a wrong password and an unknown name.
    let refused = (400, json!("invalid credentials"));
    for _ in 0..5 {
        assert_eq!(login("admin", "wrong").await, refused);
        assert_eq!(login("nobody", "wrong").await, refused);
    }
    // The right password too: a guess must not be told from a miss.
    assert_eq!(login("admin", "first-run-pass").await.0, 429);
}
