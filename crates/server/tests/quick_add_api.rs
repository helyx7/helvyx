use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use chrono::Utc;
use helvyx_core::{auth, config::Config};
use helvyx_server::{AppState, build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use tower::ServiceExt;

struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("helvyx-quick-add-{name}-{}", std::process::id()));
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
    post(app, "/api/quick-add", cookie, body).await
}

async fn preview(app: &axum::Router, cookie: Option<&str>, text: &str) -> Response<Body> {
    post(app, "/api/quick-add/preview", cookie, json!({"text": text})).await
}

async fn post(app: &axum::Router, path: &str, cookie: Option<&str>, body: Value) -> Response<Body> {
    let mut req = Request::builder()
        .method("POST")
        .uri(path)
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

/// A server with one user, in this time zone, and the cookie of that user.
async fn hub(name: &str, timezone: &str) -> (TestDir, AppState, axum::Router, String) {
    let temp = TestDir::new(name);
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.calendar.timezone = timezone.into();
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let app = router(state.clone());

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
    (temp, state, app, cookie)
}

#[tokio::test]
async fn quick_add_requires_login_and_creates_task_or_event() {
    let (_temp, _state, app, cookie) = hub("create", "Europe/Zurich").await;

    let anon = send(&app, None, json!({"text": "Acheter du pain"})).await;
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);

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

    // Words that no field keeps stay in the title.
    for (text, kind, title) in [
        ("TP #3 14h-16h", "event", "TP #3"),
        ("Revue 14h-13h", "task", "Revue (until 13:00)"),
    ] {
        let saved = json_of(send(&app, Some(&cookie), json!({ "text": text })).await).await;
        assert_eq!(saved[kind]["title"], title);
    }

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
    assert_eq!(body["warning"], "“31 février” does not exist");

    let empty = send(&app, Some(&cookie), json!({"text": "   demain"})).await;
    assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn preview_reads_and_saves_nothing() {
    let (_temp, state, app, cookie) = hub("preview", "Europe/Zurich").await;
    let anon = preview(&app, None, "Cours 14h-16h").await;
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);

    let read = preview(&app, Some(&cookie), "Cours 3 mars 2031 14h-16h").await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(
        json_of(read).await,
        json!({"kind": "event", "title": "Cours", "event_title": "Cours",
            "words": [["Cours", []], ["3", ["day"]], ["mars", ["day"]], ["2031", ["day"]], ["14h-16h", ["time", "end"]]], "date": "2031-03-03", "day_named": true,
            "time": "14:00", "end_time": "16:00", "rejected_end": null, "recurrence": null, "priority": null, "tags": [],
            "impossible": null})
    );
    let read = json_of(preview(&app, Some(&cookie), "Sport tous les lundis !2 #club").await).await;
    assert_eq!(read["kind"], "task");
    assert_eq!(read["recurrence"]["weekdays"], json!([1]));
    assert_eq!(
        (&read["priority"], &read["tags"]),
        (&json!(2), &json!(["club"]))
    );
    let read = json_of(preview(&app, Some(&cookie), "Dossier 31 février 14h").await).await;
    assert_eq!(read["impossible"], "31 février");
    assert_eq!(read["title"], "Dossier 31 février 14h");
    assert_eq!((&read["date"], &read["time"]), (&Value::Null, &Value::Null));

    // Each type keeps the words that it has no field for, whichever is picked by hand.
    for (text, title, event_title) in [
        ("Visit #lab !2 urgent", "Visit !2", "Visit #lab !2 urgent"),
        ("TP #3 14h-16h", "TP #3", "TP #3"),
    ] {
        let read = json_of(preview(&app, Some(&cookie), text).await).await;
        assert_eq!(
            (&read["title"], &read["event_title"]),
            (&json!(title), &json!(event_title))
        );
    }

    let read = json_of(preview(&app, Some(&cookie), "Film ce soir #tv !2 !3").await).await;
    assert_eq!(
        read["words"],
        json!([
            ["Film", []],
            ["ce", ["day", "time"]],
            ["soir", ["day", "time"]],
            ["#tv", ["tag"]],
            ["!2", ["level"]],
            ["!3", []]
        ])
    );

    // Not an event by itself, but the panel may be on "Event": the end is there, apart.
    let read = json_of(preview(&app, Some(&cookie), "Garde demain 17h-1h").await).await;
    assert_eq!(
        (&read["kind"], &read["title"]),
        (&json!("task"), &json!("Garde"))
    );
    assert_eq!(
        (&read["end_time"], &read["rejected_end"]),
        (&Value::Null, &json!("01:00"))
    );

    // The same limit as saving, in characters.
    let longest = preview(&app, Some(&cookie), &"é".repeat(400)).await;
    assert_eq!(longest.status(), StatusCode::OK);
    let over = preview(&app, Some(&cookie), &"é".repeat(401)).await;
    assert_eq!(over.status(), StatusCode::BAD_REQUEST);

    let saved: i64 =
        sqlx::query_scalar("SELECT (SELECT count(*) FROM tasks) + (SELECT count(*) FROM events)")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(saved, 0);
}

/// 25 hours apart: at any moment the two are on different days, and one of them is not on the day of UTC.
#[tokio::test]
async fn preview_counts_days_in_the_configured_time_zone() {
    let mut days = Vec::new();
    for zone in [
        chrono_tz::Pacific::Kiritimati,
        chrono_tz::Pacific::Pago_Pago,
    ] {
        let (_temp, _state, app, cookie) = hub(&zone.name().replace('/', "-"), zone.name()).await;
        let today = || Utc::now().with_timezone(&zone).date_naive().to_string();
        let before = today();
        let read = json_of(preview(&app, Some(&cookie), "Payer aujourd'hui").await).await;
        let day = read["date"].as_str().unwrap().to_string();
        assert!(day == before || day == today(), "{zone}: {day}");
        days.push(day);
    }
    assert_ne!(days[0], days[1]);
}
