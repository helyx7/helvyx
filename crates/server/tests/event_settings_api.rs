//! What an event keeps: its reminders, dates, link, notes and documents, and the buttons of its push.

use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use chrono::{DateTime, Duration, TimeZone, Utc};
use helvyx_core::{auth, config::Config};
use helvyx_ingest::reminders::enqueue_event_reminders_at;
use helvyx_server::{AppState, build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("helvyx-event-settings-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn call(
    app: &axum::Router,
    cookie: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, cookie)
        .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
        .unwrap();
    let r: Response<Body> = app.clone().oneshot(req).await.unwrap();
    let status = r.status();
    let bytes = to_bytes(r.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn setup(temp: &TestDir) -> (AppState, axum::Router, String) {
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    let state: AppState = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let app = router(state.clone());
    let login = Request::builder()
        .method("POST")
        .uri("/api/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"username":"u","password":"test-password-123"}).to_string(),
        ))
        .unwrap();
    let r = app.clone().oneshot(login).await.unwrap();
    let cookie = r.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    (state, app, cookie)
}

/// Pushes the worker would queue at `now`.
async fn queued(state: &AppState, now: DateTime<Utc>) -> usize {
    enqueue_event_reminders_at(&state.pool, &state.notifier, "https://hub.test", now)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_event_without_reminder_sends_nothing() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let start = Utc.with_ymd_and_hms(2030, 3, 12, 9, 0, 0).unwrap();
    let ten_before = start - Duration::minutes(10);
    let (status, made) = call(
        &app,
        &cookie,
        "POST",
        "/api/events",
        Some(json!({"title":"Muet","start_at":start.to_rfc3339(),"reminders":[]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["reminders"], json!([]));
    assert_eq!(queued(&state, ten_before).await, 0);

    // null: back to the setting shared by every event, 30 minutes before.
    let uri = format!("/api/events/{}", made["id"]);
    let (status, back) = call(
        &app,
        &cookie,
        "PATCH",
        &uri,
        Some(json!({"reminders":null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{back}");
    assert_eq!(back["reminders"], Value::Null);
    assert_eq!(queued(&state, ten_before).await, 1);
}

#[tokio::test]
async fn links_are_http_only() {
    let temp = TestDir::new();
    let (_state, app, cookie) = setup(&temp).await;
    let create = async |url: &str| {
        let body = json!({"title":"Lien","start_at":"2030-03-12T09:00:00Z","url":url});
        call(&app, &cookie, "POST", "/api/events", Some(body)).await
    };
    for bad in [
        "javascript:alert(1)",
        "JavaScript://x.test/%0aalert(1)",
        "data:text/html,x",
        "ftp://x.test",
        "https://",
        "x.test",
        "https://x.test/a b",
    ] {
        assert_eq!(create(bad).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (status, made) = create("https://meet.example.test/salle?x=1").await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["url"], "https://meet.example.test/salle?x=1");
    let uri = format!("/api/events/{}", made["id"]);
    let patch = json!({"url":"javascript:alert(1)"});
    let (status, _) = call(&app, &cookie, "PATCH", &uri, Some(patch)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn one_save_keeps_every_field_and_all_the_links_or_nothing() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let (note,): (i64,) =
        sqlx::query_as("INSERT INTO notes (title, body_md) VALUES ('Plan', 'x') RETURNING id")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    // Three days, ending at an earlier hour than it starts.
    let body = |notes: Value| {
        json!({"title":"Voyage","start_at":"2030-03-12T17:00:00Z","end_at":"2030-03-14T08:00:00Z",
            "location":"Gare","category":"Perso","color":"#d6589c","rrule":"FREQ=YEARLY",
            "description":"Billets","note":"Passeport","reminders":[30,1440,30],"note_ids":notes})
    };
    let missing = Some(body(json!([note, note + 999])));
    let (status, _) = call(&app, &cookie, "POST", "/api/events", missing).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (events,): (i64,) = sqlx::query_as("SELECT count(*) FROM events")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(events, 0, "a refused save leaves nothing");

    let (status, made) = call(
        &app,
        &cookie,
        "POST",
        "/api/events",
        Some(body(json!([note]))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["reminders"], json!([1440, 30]));
    assert_eq!(made["note"], "Passeport");
    assert_eq!(made["rrule"], "FREQ=YEARLY");
    let end: DateTime<Utc> = made["end_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(end, Utc.with_ymd_and_hms(2030, 3, 14, 8, 0, 0).unwrap());
    let (linked,): (Option<i64>,) = sqlx::query_as("SELECT event_id FROM notes WHERE id = $1")
        .bind(note)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(linked, made["id"].as_i64());
}

#[tokio::test]
async fn task_and_event_settings_are_saved_apart() {
    let temp = TestDir::new();
    let (_state, app, cookie) = setup(&temp).await;
    let put = async |body: Value| {
        call(
            &app,
            &cookie,
            "PUT",
            "/api/notifications/settings",
            Some(body),
        )
        .await
    };
    let (status, saved) =
        put(json!({"events_enabled":false,"event_lead_minutes":[10,60,10]})).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let settings = &saved["settings"];
    assert_eq!(settings["event_lead_minutes"], json!([60, 10]));
    assert_eq!(settings["events_enabled"], false);
    assert_eq!(settings["tasks_enabled"], true);
    assert_eq!(settings["tasks_pierce_quiet"], false);
    assert_eq!(settings["task_lead_minutes"], json!([30]));
    for bad in [
        json!({"task_lead_minutes":[0]}),
        json!({"event_lead_minutes":[10081]}),
        json!({"event_all_day_lead_days":[8]}),
        json!({"event_lead_minutes":[1,2,3,4,5,6]}),
    ] {
        assert_eq!(put(bad.clone()).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
}

#[tokio::test]
async fn the_buttons_of_an_event_push_work_once_without_login() {
    use helvyx_core::notifications::{
        ACTION_IGNORE, ACTION_REMIND_AGAIN, ActionTarget, create_token,
    };
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let start = Utc.with_ymd_and_hms(2030, 3, 12, 9, 0, 0).unwrap();
    let body = json!({"title":"Point","start_at":start.to_rfc3339()});
    let (_, made) = call(&app, &cookie, "POST", "/api/events", Some(body)).await;
    let id = made["id"].as_i64().unwrap();
    assert_eq!(queued(&state, start - Duration::minutes(10)).await, 1);
    let target = ActionTarget::Event(id, start);
    let again = create_token(&state.pool, &target, ACTION_REMIND_AGAIN)
        .await
        .unwrap();
    let press = async |token: &str| {
        let body = Some(json!({"token":token}));
        call(&app, "", "POST", "/api/notifications/action", body).await
    };
    let (status, answer) = press(&again).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["event_id"], id);
    assert_eq!(press(&again).await.0, StatusCode::FORBIDDEN);
    let ignore = create_token(&state.pool, &target, ACTION_IGNORE)
        .await
        .unwrap();
    assert_eq!(press(&ignore).await.0, StatusCode::OK);
    let (left,): (i64,) = sqlx::query_as("SELECT count(*) FROM notifications WHERE event_id = $1")
        .bind(id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// A page that read an old version changes nothing; of two saves at once from the same version, one is refused.
#[tokio::test]
async fn an_old_version_is_refused() {
    let temp = TestDir::new();
    let (_state, app, cookie) = setup(&temp).await;
    let event = json!({"title": "Réunion", "start_at": "2031-03-10T10:00:00Z"});
    let (_, made) = call(&app, &cookie, "POST", "/api/events", Some(event)).await;
    let uri = format!("/api/events/{}", made["id"]);
    let version = async || {
        let (_, event) = call(&app, &cookie, "GET", &uri, None).await;
        event["version"].as_str().unwrap().to_string()
    };
    let patch = async |body: Value| call(&app, &cookie, "PATCH", &uri, Some(body)).await.0;

    let first = version().await;
    assert_eq!(first, version().await, "reading changes nothing");
    assert_eq!(
        patch(json!({"title": "A", "base_version": first})).await,
        StatusCode::OK
    );
    let old = json!({"title": "B", "base_version": first});
    assert_eq!(patch(old).await, StatusCode::CONFLICT);
    let (_, event) = call(&app, &cookie, "GET", &uri, None).await;
    assert_eq!(event["title"], "A");
    // Without a version (the other clients of the API), as before.
    assert_eq!(patch(json!({"title": "C"})).await, StatusCode::OK);

    for _ in 0..10 {
        let base = version().await;
        let save = |place: &str| patch(json!({"location": place, "base_version": base}));
        let (one, two) = tokio::join!(save("1"), save("2"));
        let mut both = [one, two];
        both.sort();
        assert_eq!(both, [StatusCode::OK, StatusCode::CONFLICT]);
    }
}
