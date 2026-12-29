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
            std::env::temp_dir().join(format!("helvyx-task-lifecycle-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create isolated test directory");
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Response<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    let bytes = body.map(|value| value.to_string()).unwrap_or_default();
    app.clone()
        .oneshot(request.body(Body::from(bytes)).expect("valid request"))
        .await
        .expect("router response")
}

async fn body_json(response: Response<Body>) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read response body");
    serde_json::from_slice(&bytes).expect("valid JSON response")
}

#[tokio::test]
async fn overdue_tasks_stay_in_the_review_queue_until_decided() {
    let temp = TestDir::new();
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
    let app = router(state);

    let login = send(
        &app,
        "POST",
        "/api/login",
        None,
        Some(json!({
            "username": "test-user",
            "password": "test-password-123"
        })),
    )
    .await;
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

    let create = send(
        &app,
        "POST",
        "/api/tasks",
        Some(&cookie),
        Some(json!({
            "title": "Rendre le dossier",
            "due_at": "2020-01-10T16:00:00Z",
            "category": "École",
            "priority": 2
        })),
    )
    .await;
    assert_eq!(create.status(), StatusCode::CREATED);
    let created = body_json(create).await;
    let task_id = created["id"].as_i64().expect("created task id");
    assert_eq!(created["status"], "open");

    // Overdue open tasks are not moved automatically: they wait in the inbox.
    let review =
        body_json(send(&app, "GET", "/api/tasks?view=review", Some(&cookie), None).await).await;
    let queued = review.as_array().expect("review queue");
    assert_eq!(queued.len(), 1);
    assert_eq!(
        (queued[0]["id"].as_i64(), queued[0]["status"].as_str()),
        (Some(task_id), Some("open"))
    );
    let late =
        body_json(send(&app, "GET", "/api/tasks?view=late", Some(&cookie), None).await).await;
    assert!(late.as_array().expect("late list").is_empty());

    let kept = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/action"),
        Some(&cookie),
        Some(json!({ "action": "keep_overdue" })),
    )
    .await;
    assert_eq!(kept.status(), StatusCode::OK);
    assert_eq!(body_json(kept).await["status"], "late");

    let review =
        body_json(send(&app, "GET", "/api/tasks?view=review", Some(&cookie), None).await).await;
    assert!(review.as_array().expect("review queue").is_empty());

    let active =
        body_json(send(&app, "GET", "/api/tasks?view=active", Some(&cookie), None).await).await;
    assert_eq!(active.as_array().expect("active tasks").len(), 1);
    assert_eq!(active[0]["status"], "late");

    let reminded = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/action"),
        Some(&cookie),
        Some(json!({
            "action": "snooze",
            "remind_at": "2099-03-11T09:00:00Z"
        })),
    )
    .await;
    assert_eq!(reminded.status(), StatusCode::OK);
    let reminded = body_json(reminded).await;
    assert_eq!(reminded["status"], "late");
    assert_eq!(reminded["remind_at"], "2099-03-11T09:00:00Z");
    assert_eq!(reminded["due_at"], "2020-01-10T16:00:00Z");

    let review =
        body_json(send(&app, "GET", "/api/tasks?view=review", Some(&cookie), None).await).await;
    assert!(review.as_array().expect("review queue").is_empty());
    let reminders = body_json(
        send(
            &app,
            "GET",
            "/api/tasks?view=reminders",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(reminders.as_array().expect("scheduled reminders").len(), 1);
    let active =
        body_json(send(&app, "GET", "/api/tasks?view=active", Some(&cookie), None).await).await;
    assert!(active.as_array().expect("active tasks").is_empty());

    let rescheduled = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/action"),
        Some(&cookie),
        Some(json!({
            "action": "reschedule",
            "due_at": "2099-03-12T15:30:00Z"
        })),
    )
    .await;
    assert_eq!(rescheduled.status(), StatusCode::OK);
    let rescheduled = body_json(rescheduled).await;
    assert_eq!(rescheduled["status"], "open");
    assert_eq!(rescheduled["due_at"], "2099-03-12T15:30:00Z");
    assert!(rescheduled["remind_at"].is_null());

    let completed = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/action"),
        Some(&cookie),
        Some(json!({ "action": "complete" })),
    )
    .await;
    assert_eq!(completed.status(), StatusCode::OK);
    assert_eq!(body_json(completed).await["status"], "done");

    let another = body_json(
        send(
            &app,
            "POST",
            "/api/tasks",
            Some(&cookie),
            Some(json!({ "title": "Appeler l'école" })),
        )
        .await,
    )
    .await;
    let another_id = another["id"].as_i64().expect("second task id");
    let invalid_keep = send(
        &app,
        "POST",
        &format!("/api/tasks/{another_id}/action"),
        Some(&cookie),
        Some(json!({ "action": "keep_overdue" })),
    )
    .await;
    assert_eq!(invalid_keep.status(), StatusCode::BAD_REQUEST);

    let dismissed = send(
        &app,
        "POST",
        &format!("/api/tasks/{another_id}/action"),
        Some(&cookie),
        Some(json!({ "action": "dismiss" })),
    )
    .await;
    assert_eq!(dismissed.status(), StatusCode::OK);
    assert_eq!(body_json(dismissed).await["status"], "dismissed");

    let active =
        body_json(send(&app, "GET", "/api/tasks?view=active", Some(&cookie), None).await).await;
    assert!(active.as_array().expect("active tasks").is_empty());

    let removed = body_json(
        send(
            &app,
            "GET",
            "/api/tasks?view=dismissed",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(removed.as_array().expect("dismissed tasks").len(), 1);
    assert_eq!(removed[0]["id"], another_id);
}

async fn app_with_login(temp: &TestDir) -> (axum::Router, sqlx::PgPool, String) {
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
    let login = send(
        &app,
        "POST",
        "/api/login",
        None,
        Some(json!({ "username": "test-user", "password": "test-password-123" })),
    )
    .await;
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
    (app, pool, cookie)
}

#[tokio::test]
async fn task_description_falls_back_to_item_body_and_edits_keep_source_link() {
    let temp = TestDir::new();
    let (app, pool, cookie) = app_with_login(&temp).await;
    let item_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO items (external_id, title, body_md) VALUES ('t-1', 'Devoir', 'Corps de l''élément') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert item");
    let task_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO tasks (item_id, title, status, managed_by_source) VALUES ($1, 'Devoir', 'open', true) RETURNING id",
    )
    .bind(item_id)
    .fetch_one(&pool)
    .await
    .expect("insert linked task");

    let list = |view: &'static str| {
        let app = app.clone();
        let cookie = cookie.clone();
        async move {
            body_json(
                send(
                    &app,
                    "GET",
                    &format!("/api/tasks?view={view}"),
                    Some(&cookie),
                    None,
                )
                .await,
            )
            .await
        }
    };
    let row = list("active").await[0].clone();
    assert_eq!(row["description"], "Corps de l'élément");

    // Own description wins; a description-only PATCH keeps the source link.
    let patched = send(
        &app,
        "PATCH",
        &format!("/api/tasks/{task_id}"),
        Some(&cookie),
        Some(json!({ "description": "  Ma note  " })),
    )
    .await;
    assert_eq!(patched.status(), StatusCode::OK);
    let row = body_json(patched).await;
    assert_eq!(row["description"], "Ma note");
    assert_eq!(row["managed_by_source"], 1);

    // Title edit still detaches the task from its source, as before.
    let patched = send(
        &app,
        "PATCH",
        &format!("/api/tasks/{task_id}"),
        Some(&cookie),
        Some(json!({ "title": "Devoir modifié" })),
    )
    .await;
    assert_eq!(body_json(patched).await["managed_by_source"], 0);

    // An explicit clear persists: null, and blank too, return null, not the item body.
    for clear in [json!(null), json!("   ")] {
        let cleared = send(
            &app,
            "PATCH",
            &format!("/api/tasks/{task_id}"),
            Some(&cookie),
            Some(json!({ "description": clear })),
        )
        .await;
        assert_eq!(body_json(cleared).await["description"], Value::Null);
        let listed = list("active").await;
        assert_eq!(listed[0]["description"], Value::Null);
    }
    // A task never edited still falls back to its item body.
    let other_item = sqlx::query_scalar::<_, i64>(
        "INSERT INTO items (external_id, title, body_md) VALUES ('t-2', 'Autre', 'Autre corps') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert item");
    sqlx::query("INSERT INTO tasks (item_id, title, status, managed_by_source) VALUES ($1, 'Autre', 'open', true)")
        .bind(other_item).execute(&pool).await.expect("insert task");
    let listed = list("active").await;
    let untouched = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Autre")
        .unwrap();
    assert_eq!(untouched["description"], "Autre corps");

    // Length is bounded on create and patch.
    let long = "x".repeat(20_001);
    let too_long = send(
        &app,
        "POST",
        "/api/tasks",
        Some(&cookie),
        Some(json!({ "title": "Long", "description": long })),
    )
    .await;
    assert_eq!(too_long.status(), StatusCode::BAD_REQUEST);
    let too_long = send(
        &app,
        "PATCH",
        &format!("/api/tasks/{task_id}"),
        Some(&cookie),
        Some(json!({ "description": long })),
    )
    .await;
    assert_eq!(too_long.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn sync_interval_setting_is_validated_and_reported() {
    let temp = TestDir::new();
    let (app, _pool, cookie) = app_with_login(&temp).await;

    // One bad key rejects the whole request: nothing is written.
    let bad = send(
        &app,
        "PUT",
        "/api/settings",
        Some(&cookie),
        Some(json!({ "sync_interval_minutes": 20.5, "other_key": 1 })),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let settings = body_json(send(&app, "GET", "/api/settings", Some(&cookie), None).await).await;
    assert!(settings.get("other_key").is_none());
    assert!(settings.get("sync_interval_minutes").is_none());

    let ok = send(
        &app,
        "PUT",
        "/api/settings",
        Some(&cookie),
        Some(json!({ "sync_interval_minutes": 99 })),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let config = body_json(send(&app, "GET", "/api/config", Some(&cookie), None).await).await;
    assert_eq!(config["sync_interval_minutes"], 99);
    assert!(config.get("sync_interval_hours").is_none());
}

#[tokio::test]
async fn event_description_falls_back_to_linked_item_body() {
    let temp = TestDir::new();
    let (app, pool, cookie) = app_with_login(&temp).await;
    let item_id = sqlx::query_scalar::<_, i64>(
        "INSERT INTO items (external_id, title, body_md) VALUES ('e-1', 'Cours', 'Salle B12') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("insert item");
    sqlx::query(
        "INSERT INTO events (item_id, uid, title, start_at) VALUES ($1, 'uid-1', 'Cours', '2026-01-15T10:00:00Z')",
    )
    .bind(item_id)
    .execute(&pool)
    .await
    .expect("insert event");
    let events = body_json(
        send(
            &app,
            "GET",
            "/api/events?from=2026-01-01T00:00:00Z&to=2026-12-31T00:00:00Z",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(events[0]["description"], "Salle B12");
}

#[tokio::test]
async fn a_task_shows_the_days_written_in_its_note() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let (planned, plain): (i64, i64) = sqlx::query_as(
        "WITH a AS (INSERT INTO tasks (title, scheduled_date, start_date) VALUES ('Prévue', '2030-03-11', '2030-03-09') RETURNING id),
              b AS (INSERT INTO tasks (title) VALUES ('Sans jour') RETURNING id)
         SELECT a.id, b.id FROM a, b",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let app = router(state);
    let account = json!({"username":"u","password":"test-password-123"});
    let login = send(&app, "POST", "/api/login", None, Some(account)).await;
    let cookie = login.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let list = body_json(send(&app, "GET", "/api/tasks?view=all", Some(&cookie), None).await).await;
    let find = |id: i64| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap()
    };
    assert_eq!(find(planned)["scheduled_date"], "2030-03-11");
    assert_eq!(find(planned)["start_date"], "2030-03-09");
    assert_eq!(find(plain)["scheduled_date"], Value::Null);
}

/// #196: the page writes the name of the state in its own language, so it needs the state, not a label.
#[tokio::test]
async fn a_task_says_that_its_line_is_gone_from_its_note() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO sources (id, kind, name, config) VALUES (1, 'local', 'Notes', '{}');
         INSERT INTO items (id, source_id, external_id, kind, title)
             VALUES (1, 1, 'a', 'task', 'A'), (2, 1, 'b', 'task', 'B');
         INSERT INTO tasks (id, item_id, title, source_missing_since) VALUES (1, 1, 'A', now()), (2, 2, 'B', NULL);
         INSERT INTO tasks (id, title) VALUES (3, 'C');",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let app = router(state);
    let account = json!({"username":"u","password":"test-password-123"});
    let login = send(&app, "POST", "/api/login", None, Some(account)).await;
    let cookie = login.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let list = body_json(send(&app, "GET", "/api/tasks?view=all", Some(&cookie), None).await).await;
    let mut found: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["id"].as_i64().unwrap(), t["source_missing"].clone()))
        .collect();
    found.sort_by_key(|(id, _)| *id);
    assert_eq!(
        found,
        [(1, json!(true)), (2, json!(false)), (3, json!(false))]
    );
}
