use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use tower::ServiceExt;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("helvyx-quick-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn send(app: &axum::Router, cookie: Option<&str>, body: Value) -> Response<Body> {
    let mut req = Request::builder()
        .method("POST")
        .uri("/api/quick-add")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    app.clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

async fn json_of(r: Response<Body>) -> Value {
    serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap()
}

#[tokio::test]
async fn quick_add_requires_login_and_creates_task_or_event() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let app = router(state);

    let anon = send(&app, None, json!({"text": "Acheter du pain"})).await;
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);

    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"username":"u","password":"test-password-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let task = send(
        &app,
        Some(&cookie),
        json!({"text": "Acheter du pain demain #courses"}),
    )
    .await;
    assert_eq!(task.status(), StatusCode::CREATED);
    let body = json_of(task).await;
    assert_eq!(body["kind"], "task");
    assert_eq!(body["task"]["title"], "Acheter du pain");
    assert_eq!(body["task"]["tags"], json!(["courses"]));

    let event = send(&app, Some(&cookie), json!({"text": "Cours demain 14h-16h"})).await;
    assert_eq!(event.status(), StatusCode::CREATED);
    let body = json_of(event).await;
    assert_eq!(body["kind"], "event");
    assert_eq!(body["event"]["title"], "Cours");

    assert!(body.get("warning").is_none());

    // An impossible date never becomes another one, and the answer says so.
    let odd = send(
        &app,
        Some(&cookie),
        json!({"text": "Dossier 31 février 14h"}),
    )
    .await;
    assert_eq!(odd.status(), StatusCode::CREATED);
    let body = json_of(odd).await;
    assert_eq!(body["task"]["title"], "Dossier 31 février 14h");
    assert_eq!(body["task"]["due_at"], Value::Null);
    assert_eq!(body["warning"], "« 31 février » n’existe pas");

    let empty = send(&app, Some(&cookie), json!({"text": "   demain"})).await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
}
