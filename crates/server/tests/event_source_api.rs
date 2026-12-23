use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use helvyx_core::{auth, config::Config};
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
            std::env::temp_dir().join(format!("helvyx-event-source-{}-{n}", std::process::id()));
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

#[tokio::test]
async fn events_say_which_source_they_come_from() {
    let temp = TestDir::new();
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
    let cookie = r.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // A synced event (item of source "Moodle") and a manual one.
    sqlx::query("INSERT INTO sources (id, kind, name, config, color) VALUES (1, 'ics', 'Moodle', '{}', '205')").execute(&state.pool).await.unwrap();
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title) VALUES (1, 1, 'cours-1', 'event', 'Cours')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO events (id, item_id, uid, title, start_at, end_at) VALUES (1, 1, 'cours-1', 'Cours', '2099-01-05T08:00:00Z', '2099-01-05T10:00:00Z')")
        .execute(&state.pool)
        .await
        .unwrap();
    // A row inserted with its own id does not move the counter.
    sqlx::query("SELECT setval(pg_get_serial_sequence('events', 'id'), 1)")
        .execute(&state.pool)
        .await
        .unwrap();
    let (status, manual) = call(
        &app,
        &cookie,
        "POST",
        "/api/events",
        Some(json!({"title":"Perso","start_at":"2099-01-06T10:00:00Z"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{manual}");
    let manual_id = manual["id"].as_i64().unwrap();

    let (_, list) = call(
        &app,
        &cookie,
        "GET",
        "/api/events?from=2099-01-01&to=2099-02-01",
        None,
    )
    .await;
    let synced = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == 1)
        .unwrap();
    assert_eq!(synced["source_id"], 1);
    assert_eq!(synced["source_name"], "Moodle");
    assert_eq!(synced["source_color"], 205);

    // Every colour the page offers in Réglages is taken and comes back; a 350 stored before stays readable.
    let page = include_str!("../assets/js/agenda.js");
    let offered = page.split("const CALENDAR_HUES = [").nth(1).unwrap();
    let offered: Vec<i64> = offered[..offered.find(']').unwrap()]
        .split(',')
        .map(|hue| hue.trim().parse().unwrap())
        .collect();
    let colour_of = |list: &serde_json::Value| {
        let events = list.as_array().unwrap();
        events.iter().find(|e| e["id"] == 1).unwrap()["source_color"].clone()
    };
    let events = "/api/events?from=2099-01-01&to=2099-02-01";
    for hue in offered {
        let (status, body) = call(
            &app,
            &cookie,
            "PATCH",
            "/api/sources/1",
            Some(json!({ "color": hue })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{hue}: {body}");
        let (_, list) = call(&app, &cookie, "GET", events, None).await;
        assert_eq!(colour_of(&list), hue);
        let (_, one) = call(&app, &cookie, "GET", "/api/events/1", None).await;
        assert_eq!(one["source_color"], hue);
    }
    sqlx::query("UPDATE sources SET color = '350' WHERE id = 1")
        .execute(&state.pool)
        .await
        .unwrap();
    let (_, list) = call(&app, &cookie, "GET", events, None).await;
    assert_eq!(colour_of(&list), 350);
    let manual = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == manual_id)
        .unwrap();
    assert!(
        manual["source_id"].is_null() && manual["source_name"].is_null(),
        "{manual}"
    );
    assert!(manual["source_color"].is_null(), "{manual}");

    assert_eq!(synced["source_kind"], "ics");
    assert_eq!(synced["item_kind"], "event");
    let (_, one) = call(&app, &cookie, "GET", "/api/events/1", None).await;
    assert_eq!(one["source_name"], "Moodle");
    assert_eq!(one["source_kind"], "ics");

    // A task from a mail item says so too, and the item detail names its source.
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, author) VALUES (2, 1, 'mail-1', 'mail', 'Rendu', 'prof@example.org')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO tasks (id, item_id, title) VALUES (1, 2, 'Rendu')")
        .execute(&state.pool)
        .await
        .unwrap();
    let (_, task) = call(&app, &cookie, "GET", "/api/tasks/1", None).await;
    let task = if task["task"].is_object() {
        &task["task"]
    } else {
        &task
    };
    assert_eq!(task["item_kind"], "mail", "{task}");
    assert_eq!(task["source_name"], "Moodle", "{task}");
    assert_eq!(task["source_kind"], "ics", "{task}");
    let (_, item) = call(&app, &cookie, "GET", "/api/items/2", None).await;
    assert_eq!(item["item"]["author"], "prof@example.org", "{item}");
    let (_, one) = call(
        &app,
        &cookie,
        "GET",
        &format!("/api/events/{manual_id}"),
        None,
    )
    .await;
    assert!(one["source_id"].is_null(), "{one}");
}

#[tokio::test]
async fn feed_puts_a_moved_slot_on_the_series_time() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token = "feed-token".into();
    let state: AppState = build_state(cfg).await.unwrap();
    let pool = state.pool.clone();
    let app = router(state);
    // 08:00 Zurich weekly; 7 Dec is excluded and its occurrence moved to 10:00.
    sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at, rrule, exdates) VALUES (1, 'series', 'Cours', '2026-11-30T07:00:00Z', '2026-11-30T08:00:00Z', 'FREQ=WEEKLY', '[\"2026-12-07\"]')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at) VALUES (2, 'series#20261206T230000Z', 'Déplacé', '2026-12-07T10:00:00Z', '2026-12-07T11:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    let r = app
        .oneshot(
            Request::builder()
                .uri("/cal/feed-token/helvyx.ics")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let out =
        String::from_utf8(to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap();
    assert!(
        out.contains("RECURRENCE-ID;TZID=Europe/Zurich:20261207T080000\r\n"),
        "{out}"
    );
    assert!(
        !out.contains("20261206T230000") && !out.contains("TZID=Europe/Zurich:20261207T000000"),
        "{out}"
    );
}

#[tokio::test]
async fn feed_drops_a_moved_occurrence_when_its_series_is_gone() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token = "feed-token".into();
    let state: AppState = build_state(cfg).await.unwrap();
    let pool = state.pool.clone();
    let app = router(state);
    sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at, rrule) VALUES (1, 'series', 'Cours', '2099-01-05T08:00:00Z', '2099-01-05T09:00:00Z', 'FREQ=WEEKLY')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at) VALUES (2, 'series#20990112T080000Z', 'Déplacé', '2099-01-12T10:00:00Z', '2099-01-12T11:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    let feed = |app: axum::Router| async move {
        let r = app
            .oneshot(
                Request::builder()
                    .uri("/cal/feed-token/helvyx.ics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        String::from_utf8(to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap()
    };

    // Live series: the master and its moved occurrence are both exported.
    let live = feed(app.clone()).await;
    assert_eq!(live.matches("UID:series\r\n").count(), 2, "{live}");
    assert_eq!(live.matches("BEGIN:VEVENT").count(), 2, "{live}");

    // Trash the master: the moved occurrence must not stand alone in the feed.
    sqlx::query("UPDATE events SET trashed_at = '2099-01-01T00:00:00Z' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let gone = feed(app).await;
    assert_eq!(gone.matches("BEGIN:VEVENT").count(), 0, "{gone}");
    assert!(!gone.contains("series"), "{gone}");
}

#[tokio::test]
async fn dashboard_compares_dates_as_instants_not_text() {
    use chrono::{Duration, FixedOffset, Utc};
    let temp = TestDir::new();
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
    let cookie = r.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    // One hour ago, written at +14:00: as text it sorts after "now" (+00:00), as an instant it is past.
    let east = FixedOffset::east_opt(14 * 3600).unwrap();
    let past = (Utc::now() - Duration::hours(1)).with_timezone(&east);
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Cours', '{}')")
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, due_at) VALUES (1, 1, 'x', 'assignment', 'Rendu', $1)")
        .bind(past)
        .execute(&state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at) VALUES (1, 'e', 'Passé', $1)")
        .bind(past)
        .execute(&state.pool)
        .await
        .unwrap();
    let (status, body) = call(&app, &cookie, "GET", "/api/dashboard", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids = |key: &str| -> Vec<i64> {
        body[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_i64().unwrap())
            .collect()
    };
    assert!(ids("overdue").contains(&1), "{body}");
    assert!(!ids("upcoming").contains(&1), "{body}");
    assert_eq!(body["totals"]["events_upcoming"], 0, "{body}");
}
