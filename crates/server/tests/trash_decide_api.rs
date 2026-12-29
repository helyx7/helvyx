use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use chrono::{Duration, Utc};
use helvyx_core::stamp::Stamp;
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
            std::env::temp_dir().join(format!("helvyx-trash-api-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct App {
    state: AppState,
    router: axum::Router,
    cookie: String,
}

impl App {
    async fn new(temp: &TestDir) -> Self {
        let mut cfg = Config::default();
        cfg.paths.data_dir = temp.0.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        let state = build_state(cfg).await.unwrap();
        auth::create_user(&state.pool, "u", "test-password-123")
            .await
            .unwrap();
        let router = router(state.clone());
        let mut app = App {
            state,
            router,
            cookie: String::new(),
        };
        let login = app
            .raw(
                "POST",
                "/api/login",
                Some(json!({"username":"u","password":"test-password-123"})),
                false,
            )
            .await;
        app.cookie = login.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        app
    }

    async fn raw(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        auth: bool,
    ) -> Response<Body> {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json");
        if auth {
            req = req.header(header::COOKIE, &self.cookie);
        }
        let bytes = body.map(|v| v.to_string()).unwrap_or_default();
        self.router
            .clone()
            .oneshot(req.body(Body::from(bytes)).unwrap())
            .await
            .unwrap()
    }

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let r = self.raw(method, uri, body, true).await;
        let status = r.status();
        let bytes = to_bytes(r.into_body(), usize::MAX).await.unwrap();
        let v = serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()));
        (status, v)
    }

    async fn ok(&self, method: &str, uri: &str, body: Option<Value>) -> Value {
        let (s, v) = self.call(method, uri, body).await;
        assert!(s.is_success(), "{method} {uri} → {s}: {v}");
        v
    }

    async fn bad(&self, method: &str, uri: &str, body: Value) -> String {
        let (s, v) = self.call(method, uri, Some(body)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{method} {uri}: {v}");
        v["error"].as_str().unwrap_or_default().to_string()
    }
}

fn ids(v: &Value) -> Vec<i64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect()
}

fn ago(d: Duration) -> chrono::DateTime<Utc> {
    Utc::now() - d
}

async fn insert_event(app: &App, id: i64, title: &str, start: Duration) {
    // `start` is how long ago the one-hour event began.
    sqlx::query(
        "INSERT INTO events (id, uid, title, start_at, end_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(format!("uid-{id}"))
    .bind(title)
    .bind(ago(start))
    .bind(ago(start - Duration::hours(1)))
    .execute(&app.state.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn new_routes_require_login() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    for (m, uri) in [
        ("GET", "/api/trash"),
        ("DELETE", "/api/trash"),
        ("POST", "/api/trash/task/1/restore"),
        ("DELETE", "/api/trash/event/1"),
        ("GET", "/api/events/past"),
        ("POST", "/api/events/1/decide"),
        ("POST", "/api/events/past/decide-all"),
    ] {
        assert_eq!(
            app.raw(m, uri, Some(json!({})), false).await.status(),
            StatusCode::UNAUTHORIZED,
            "{m} {uri}"
        );
    }
}

#[tokio::test]
async fn task_goes_to_trash_and_comes_back() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Ranger"})))
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok("POST", "/api/tasks", Some(json!({"title":"Garder"})))
        .await;

    let r = app.ok("DELETE", &format!("/api/tasks/{id}"), None).await;
    assert_eq!(
        (r["ok"].as_bool(), r["trashed"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(
        app.call("DELETE", "/api/tasks/9999", None).await.0,
        StatusCode::NOT_FOUND
    );

    for view in ["active", "all", "review"] {
        let list = app
            .ok("GET", &format!("/api/tasks?view={view}"), None)
            .await;
        assert!(!ids(&list).contains(&id), "{view}");
    }
    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(ids(&trash["tasks"]), vec![id]);
    assert!(trash["tasks"][0]["trashed_at"].is_string());
    assert_eq!(trash["purge_days"], 30);
    assert_eq!(
        app.ok("GET", "/api/dashboard", None).await["totals"]["trash"],
        1
    );
    assert_eq!(app.ok("GET", "/api/dashboard", None).await["trash"], 1);

    app.ok("POST", &format!("/api/trash/task/{id}/restore"), None)
        .await;
    assert!(ids(&app.ok("GET", "/api/tasks", None).await).contains(&id));
    assert_eq!(app.ok("GET", "/api/trash", None).await["tasks"], json!([]));
    assert_eq!(
        app.call("POST", "/api/trash/task/9999/restore", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.call("POST", &format!("/api/trash/note/{id}/restore"), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn delete_for_good_removes_manual_rows_and_keeps_tombstones_for_synced_ones() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let manual = app
        .ok("POST", "/api/tasks", Some(json!({"title":"À moi"})))
        .await["id"]
        .as_i64()
        .unwrap();
    sqlx::query("INSERT INTO tasks (id, title, origin) VALUES (600, 'Source', 'source')")
        .execute(pool)
        .await
        .unwrap();
    let manual_event = app
        .ok(
            "POST",
            "/api/events",
            Some(json!({"title":"Perso","start_at":"2099-01-01T10:00:00Z"})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at) VALUES (601, 'sync-601', 'Synchro', '2099-01-02T10:00:00Z')").execute(pool).await.unwrap();

    for (kind, id) in [
        ("tasks", manual),
        ("tasks", 600),
        ("events", manual_event),
        ("events", 601),
    ] {
        app.ok("DELETE", &format!("/api/{kind}/{id}"), None).await;
    }
    for (kind, id) in [
        ("task", manual),
        ("task", 600),
        ("event", manual_event),
        ("event", 601),
    ] {
        app.ok("DELETE", &format!("/api/trash/{kind}/{id}"), None)
            .await;
    }
    // Manual rows are gone; synced rows stay as tombstones (the sync would recreate them).
    let gone: Vec<(i64,)> = sqlx::query_as(
        "SELECT id FROM tasks WHERE id = $1 UNION ALL SELECT id FROM events WHERE id = $2",
    )
    .bind(manual)
    .bind(manual_event)
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(gone.is_empty());
    let (task_status, task_purged, task_trashed): (String, bool, Option<Stamp>) =
        sqlx::query_as("SELECT status, purged, trashed_at FROM tasks WHERE id = 600")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(
        (task_status.as_str(), task_purged, task_trashed),
        ("dismissed", true, None)
    );
    let (hidden, purged, trashed): (bool, bool, Option<Stamp>) =
        sqlx::query_as("SELECT hidden, purged, trashed_at FROM events WHERE id = 601")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!((hidden, purged, trashed), (true, true, None));

    // Never listed again, whatever the filter.
    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(
        (
            trash["tasks"].clone(),
            trash["events"].clone(),
            trash["archived"].clone()
        ),
        (json!([]), json!([]), json!([]))
    );
    assert!(ids(&app.ok("GET", "/api/tasks?view=dismissed", None).await).is_empty());
    assert!(ids(&app.ok("GET", "/api/tasks?status=all", None).await).is_empty());
    let events = app
        .ok(
            "GET",
            "/api/events?from=2098-12-01&to=2099-02-01&include_hidden=true",
            None,
        )
        .await;
    assert!(ids(&events).is_empty());
    assert_eq!(
        app.call("POST", "/api/trash/event/601/restore", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

/// The calendar gives these events more dates (`RDATE`), read or not (#143): they may not be over.
#[tokio::test]
async fn an_event_with_extra_dates_is_never_past() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    insert_event(&app, 1, "Une fois", Duration::days(3)).await;
    insert_event(&app, 2, "Avec d'autres dates", Duration::days(3)).await;
    insert_event(&app, 3, "Avec une date lue", Duration::days(3)).await;
    sqlx::query("UPDATE events SET has_rdate = true WHERE id = 2")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE events SET rdates = '[\"2099-01-05T08:00:00Z\"]' WHERE id = 3")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(ids(&app.ok("GET", "/api/events/past", None).await), [1]);
    helvyx_core::trash::archive_past_events(pool, chrono::Utc::now(), 2)
        .await
        .unwrap();
    let archived: Vec<i64> = sqlx::query_scalar("SELECT id FROM events WHERE archived")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(archived, [1]);
}

#[tokio::test]
async fn past_events_inbox_excludes_linked_decided_recurring_and_old_ones() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let day = Duration::days(1);
    insert_event(&app, 1, "À décider", day * 2).await;
    insert_event(&app, 2, "Récurrent", day * 2).await;
    sqlx::query("UPDATE events SET rrule = 'FREQ=WEEKLY' WHERE id = 2")
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 3, "Avec tâche", day * 2).await;
    sqlx::query("INSERT INTO tasks (title, event_id, origin) VALUES ('Suite', 3, 'manual')")
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 4, "Décidé", day * 2).await;
    sqlx::query("UPDATE events SET decided_at = $1 WHERE id = 4")
        .bind(ago(day))
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 5, "Caché", day * 2).await;
    sqlx::query("UPDATE events SET hidden = true WHERE id = 5")
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 6, "Archivé", day * 2).await;
    sqlx::query("UPDATE events SET archived = true WHERE id = 6")
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 7, "Vieux", day * 20).await;
    insert_event(&app, 8, "À venir", -day * 2).await;
    insert_event(&app, 9, "Corbeille", day * 2).await;
    sqlx::query("UPDATE events SET trashed_at = $1 WHERE id = 9")
        .bind(ago(day))
        .execute(pool)
        .await
        .unwrap();
    // Linked through the item (same item as a task).
    sqlx::query("INSERT INTO items (id, external_id, title) VALUES (50, 'x', 'Cours')")
        .execute(pool)
        .await
        .unwrap();
    insert_event(&app, 10, "Même item", day * 2).await;
    sqlx::query("UPDATE events SET item_id = 50 WHERE id = 10")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO tasks (title, item_id) VALUES ('Devoir', 50)")
        .execute(pool)
        .await
        .unwrap();
    // Newest first; the default window is 14 days.
    insert_event(&app, 11, "Hier", day).await;

    let inbox = app.ok("GET", "/api/events/past", None).await;
    assert_eq!(ids(&inbox), vec![11, 1]);
    assert!(inbox[0]["occurrence_start"].as_str().is_some());
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past?days=30", None).await),
        vec![11, 1, 7]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past?days=1000", None).await),
        vec![11, 1, 7]
    );
    assert_eq!(
        app.ok("GET", "/api/dashboard", None).await["past_events"],
        2
    );
}

/// Events that ended about 3, 10, 20, 50 and 70 days ago; the id is that number.
async fn insert_past_events(app: &App) {
    for days in [3, 10, 20, 50, 70] {
        insert_event(app, days, "Passé", Duration::days(days)).await;
    }
}

async fn keep_past_events_30_days(app: &App) {
    app.ok("PUT", "/api/defaults", Some(json!({"past_event_days": 30})))
        .await;
}

async fn archive_all(app: &App, body: Value) -> Value {
    app.ok("POST", "/api/events/past/decide-all", Some(body))
        .await["count"]
        .clone()
}

/// Every event left to decide, whatever its age: the API never shows those older than 60 days.
async fn undecided(app: &App) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT id FROM events WHERE NOT archived AND decided_at IS NULL ORDER BY id",
    )
    .fetch_all(&app.state.pool)
    .await
    .unwrap()
}

async fn assert_dashboard_past_events(app: &App, expected: i64) {
    let dash = app.ok("GET", "/api/dashboard", None).await;
    assert_eq!(dash["past_events"], expected);
    assert_eq!(dash["totals"]["past_events"], expected);
}

#[tokio::test]
async fn the_past_window_follows_a_longer_past_event_delay() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    insert_past_events(&app).await;
    keep_past_events_30_days(&app).await;

    let inbox = app.ok("GET", "/api/events/past", None).await;
    assert_eq!(ids(&inbox), vec![3, 10, 20]);
    assert_dashboard_past_events(&app, 3).await;
    assert_eq!(archive_all(&app, json!({"action":"archive"})).await, 3);
    assert_eq!(undecided(&app).await, vec![50, 70]);
    assert_dashboard_past_events(&app, 0).await;
}

#[tokio::test]
async fn the_past_window_is_never_shorter_than_14_days_by_default() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    insert_past_events(&app).await;

    // past_event_days is 2 by default.
    let inbox = app.ok("GET", "/api/events/past", None).await;
    assert_eq!(ids(&inbox), vec![3, 10]);
    assert_dashboard_past_events(&app, 2).await;
    assert_eq!(archive_all(&app, json!({"action":"archive"})).await, 2);
    assert_eq!(undecided(&app).await, vec![20, 50, 70]);
    assert_dashboard_past_events(&app, 0).await;
}

#[tokio::test]
async fn explicit_past_days_win_over_the_past_event_delay() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    insert_past_events(&app).await;
    keep_past_events_30_days(&app).await;

    let short = app.ok("GET", "/api/events/past?days=5", None).await;
    assert_eq!(ids(&short), vec![3]);
    // Clamped to 60 days.
    let long = app.ok("GET", "/api/events/past?days=1000", None).await;
    assert_eq!(ids(&long), vec![3, 10, 20, 50]);

    let short = json!({"action":"archive", "days": 5});
    assert_eq!(archive_all(&app, short).await, 1);
    assert_eq!(undecided(&app).await, vec![10, 20, 50, 70]);
    let long = json!({"action":"archive", "days": 1000});
    assert_eq!(archive_all(&app, long).await, 3);
    assert_eq!(undecided(&app).await, vec![70]);
}

#[tokio::test]
async fn decide_creates_a_linked_task_archives_or_trashes() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let day = Duration::days(1);
    for id in 1..=4 {
        insert_event(&app, id, &format!("Réunion {id}"), day * 2).await;
    }

    let r = app
        .ok(
            "POST",
            "/api/events/1/decide",
            Some(json!({"action":"task"})),
        )
        .await;
    assert_eq!(r["ok"], true);
    let task = &r["task"];
    assert_eq!(
        (
            task["title"].as_str(),
            task["event_id"].as_i64(),
            task["origin"].as_str(),
            task["status"].as_str()
        ),
        (Some("Réunion 1"), Some(1), Some("manual"), Some("open"))
    );
    assert!(task["due_at"].is_null());
    let due = (Utc::now() + Duration::days(3)).to_rfc3339();
    let r = app
        .ok(
            "POST",
            "/api/events/2/decide",
            Some(json!({"action":"task","title":"Envoyer le compte rendu","due_at":due})),
        )
        .await;
    assert_eq!(r["task"]["title"], "Envoyer le compte rendu");
    assert!(r["task"]["due_at"].is_string());
    assert_eq!(
        ids(&app.ok("GET", "/api/events/1/tasks", None).await),
        vec![r_task_id(&app, 1).await]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past", None).await),
        vec![4, 3]
    );

    app.ok(
        "POST",
        "/api/events/3/decide",
        Some(json!({"action":"archive"})),
    )
    .await;
    app.ok(
        "POST",
        "/api/events/4/decide",
        Some(json!({"action":"trash"})),
    )
    .await;
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past", None).await),
        Vec::<i64>::new()
    );
    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(
        (ids(&trash["archived"]), ids(&trash["events"])),
        (vec![3], vec![4])
    );
    // Archived and trashed events leave the agenda; restore brings them back to the inbox.
    let (from, to) = (
        (Utc::now() - Duration::days(30)).format("%Y-%m-%d"),
        (Utc::now() + Duration::days(30)).format("%Y-%m-%d"),
    );
    let agenda = app
        .ok("GET", &format!("/api/events?from={from}&to={to}"), None)
        .await;
    assert_eq!(ids(&agenda), vec![1, 2]);
    app.ok("POST", "/api/trash/event/3/restore", None).await;
    app.ok("POST", "/api/trash/event/4/restore", None).await;
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past", None).await),
        vec![4, 3]
    );

    app.bad("POST", "/api/events/3/decide", json!({"action":"boom"}))
        .await;
    assert_eq!(
        app.call(
            "POST",
            "/api/events/999/decide",
            Some(json!({"action":"archive"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    let r = app
        .ok(
            "POST",
            "/api/events/past/decide-all",
            Some(json!({"action":"archive"})),
        )
        .await;
    assert_eq!(r["count"], 2);
    assert_eq!(
        app.ok(
            "POST",
            "/api/events/past/decide-all",
            Some(json!({"action":"archive"}))
        )
        .await["count"],
        0
    );
    app.bad(
        "POST",
        "/api/events/past/decide-all",
        json!({"action":"trash"}),
    )
    .await;
    assert_eq!(
        ids(&app.ok("GET", "/api/trash", None).await["archived"]).len(),
        2
    );
}

async fn r_task_id(app: &App, event: i64) -> i64 {
    let (id,): (i64,) = sqlx::query_as("SELECT id FROM tasks WHERE event_id = $1")
        .bind(event)
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn done_tasks_stay_visible_for_a_day_then_live_in_the_trash_view() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let fresh = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Fraîche"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let old = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Ancienne"})))
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok("POST", "/api/tasks", Some(json!({"title":"Ouverte"})))
        .await;
    for id in [fresh, old] {
        app.ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    }
    sqlx::query("UPDATE tasks SET done_at = $1 WHERE id = $2")
        .bind(ago(Duration::hours(25)))
        .bind(old)
        .execute(pool)
        .await
        .unwrap();

    let titles = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|t| t["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        titles(&app.ok("GET", "/api/tasks", None).await),
        vec!["Ouverte"]
    );
    let mut with_done = titles(&app.ok("GET", "/api/tasks?recent_done=true", None).await);
    with_done.sort();
    assert_eq!(with_done, vec!["Fraîche", "Ouverte"]);
    // Filters still apply to the recently done ones.
    assert_eq!(
        titles(
            &app.ok("GET", "/api/tasks?recent_done=true&q=Ouv", None)
                .await
        ),
        vec!["Ouverte"]
    );

    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(ids(&trash["done"]), vec![old]);
    // Uncheck = reopen, from the active list or from the trash view.
    let t = app
        .ok(
            "POST",
            &format!("/api/tasks/{old}/action"),
            Some(json!({"action":"reopen"})),
        )
        .await;
    assert_eq!(t["status"], "open");
    assert_eq!(app.ok("GET", "/api/trash", None).await["done"], json!([]));
    let t = app
        .ok(
            "POST",
            &format!("/api/tasks/{fresh}/action"),
            Some(json!({"action":"reopen"})),
        )
        .await;
    assert_eq!(t["status"], "open");
}

#[tokio::test]
async fn empty_trash_and_the_30_day_purge() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let old_task = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Vieille"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let new_task = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Récente"})))
        .await["id"]
        .as_i64()
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at) VALUES (700, 'sync-700', 'Vieux synchro', '2026-01-01T10:00:00Z')").execute(pool).await.unwrap();
    for (kind, id) in [("tasks", old_task), ("tasks", new_task), ("events", 700)] {
        app.ok("DELETE", &format!("/api/{kind}/{id}"), None).await;
    }
    sqlx::query("UPDATE tasks SET trashed_at = $1 WHERE id = $2")
        .bind(ago(Duration::days(31)))
        .bind(old_task)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tasks SET trashed_at = $1 WHERE id = $2")
        .bind(ago(Duration::days(29)))
        .bind(new_task)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE events SET trashed_at = $1 WHERE id = 700")
        .bind(ago(Duration::days(40)))
        .execute(pool)
        .await
        .unwrap();

    assert_eq!(helvyx_core::trash::purge_expired(pool).await.unwrap(), 2);
    let (left,): (i64,) = sqlx::query_as("SELECT count(*) FROM tasks WHERE id = $1")
        .bind(old_task)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let (purged,): (bool,) = sqlx::query_as("SELECT purged FROM events WHERE id = 700")
        .fetch_one(pool)
        .await
        .unwrap();
    assert!(purged, "synced events keep a tombstone");
    assert_eq!(
        ids(&app.ok("GET", "/api/trash", None).await["tasks"]),
        vec![new_task]
    );
    // The scheduler's cleanup pass runs this with the trash_days setting (default 30).
    sqlx::query("UPDATE tasks SET trashed_at = $1 WHERE id = $2")
        .bind(ago(Duration::days(31)))
        .bind(new_task)
        .execute(pool)
        .await
        .unwrap();
    helvyx_core::trash::purge_expired_after(pool, 30)
        .await
        .unwrap();
    assert_eq!(app.ok("GET", "/api/trash", None).await["tasks"], json!([]));

    // Emptying only touches trashed rows (not archived events or old done tasks).
    let kept = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Reste"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let doomed = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Part"})))
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok("DELETE", &format!("/api/tasks/{doomed}"), None)
        .await;
    insert_event(&app, 701, "Archivé", Duration::days(3)).await;
    app.ok(
        "POST",
        "/api/events/701/decide",
        Some(json!({"action":"archive"})),
    )
    .await;
    assert_eq!(app.ok("DELETE", "/api/trash", None).await["count"], 1);
    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(
        (ids(&trash["archived"]), trash["tasks"].clone()),
        (vec![701], json!([]))
    );
    assert!(ids(&app.ok("GET", "/api/tasks", None).await).contains(&kept));
}

#[tokio::test]
async fn trashed_tasks_and_events_get_no_notifications() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let notifier = &app.state.notifier;
    let due = Utc::now() + Duration::minutes(20);
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Rendez-vous","due_at":due.to_rfc3339()})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok("DELETE", &format!("/api/tasks/{id}"), None).await;
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        0
    );
    app.ok("POST", &format!("/api/trash/task/{id}/restore"), None)
        .await;
    // Restored: the timed task gets its "soon" push (once) plus the day reminder.
    let n = helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
        .await
        .unwrap();
    assert!(n >= 1);
    let (soon,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE dedupe_key LIKE '%:soon'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(soon, 1);
}

/// A sync writes many items at the same instant: pages must not repeat or skip one.
#[tokio::test]
async fn item_pages_are_complete_when_dates_are_equal() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::query(
        "INSERT INTO items (external_id, title, fetched_at)
         SELECT 'e' || n, 'item', '2026-01-01T00:00:00Z' FROM generate_series(1, 60) AS n",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    let mut seen = Vec::new();
    for offset in (0..60).step_by(7) {
        let page = app
            .ok("GET", &format!("/api/items?limit=7&offset={offset}"), None)
            .await;
        seen.extend(page.as_array().unwrap().iter().map(|i| i["id"].as_i64()));
    }
    let newest_first: Vec<_> = (1..=60).rev().map(Some).collect();
    assert_eq!(seen, newest_first);
}

#[tokio::test]
async fn documents_support_limit_offset_search_and_source_filter() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'local', 'A', '{\"path\":\"/a\"}'), (2, 'local', 'B', '{\"path\":\"/b\"}')").execute(pool).await.unwrap();
    for (i, source) in [(1, 1), (2, 1), (3, 2)] {
        sqlx::query(
            "INSERT INTO items (id, source_id, external_id, title) VALUES ($1, $2, $3, $4)",
        )
        .bind(i)
        .bind(source)
        .bind(format!("e{i}"))
        .bind(format!("item {i}"))
        .execute(pool)
        .await
        .unwrap();
    }
    // 350 documents: no silent cap at 300.
    for n in 0..350 {
        let item = [1, 2, 3][n % 3];
        sqlx::query("INSERT INTO documents (item_id, title, path, sha256, created_at) VALUES ($1, $2, 'p', $3, $4::timestamptz)")
            .bind(item)
            .bind(if n == 7 { "Cours_100%.pdf".to_string() } else { format!("doc-{n}.pdf") })
            .bind(format!("h{n}"))
            .bind(format!("2026-01-01T00:{:02}:{:02}Z", n / 60, n % 60))
            .execute(pool)
            .await
            .unwrap();
    }
    assert_eq!(
        app.ok("GET", "/api/documents", None)
            .await
            .as_array()
            .unwrap()
            .len(),
        350
    );
    let page = app
        .ok("GET", "/api/documents?limit=10&offset=5", None)
        .await;
    assert_eq!(page.as_array().unwrap().len(), 10);
    assert_eq!(page[0]["title"], "doc-344.pdf");
    assert_eq!(
        app.ok("GET", "/api/documents?q=100%25", None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        app.ok("GET", "/api/documents?q=DOC-12", None)
            .await
            .as_array()
            .unwrap()
            .len(),
        11
    );
    // Accents are ignored on both sides, inside a word too, also when stored decomposed (macOS).
    sqlx::query("UPDATE documents SET title = CASE sha256 WHEN 'h8' THEN 'Rééchéancier.pdf' ELSE U&'E\\0301che\\0301ance.pdf' END WHERE sha256 IN ('h8', 'h9')")
        .execute(pool)
        .await
        .unwrap();
    for (q, found) in [
        ("echeanc", 2),
        ("%C3%A9ch%C3%A9ance", 1),
        ("D%C3%B3c-12", 11),
        ("s_1", 1),
        ("c_u", 0),
    ] {
        let path = format!("/api/documents?q={q}");
        let rows = app.ok("GET", &path, None).await;
        assert_eq!(rows.as_array().unwrap().len(), found, "{q}");
    }
    let src2 = app.ok("GET", "/api/documents?source=2", None).await;
    assert_eq!(src2.as_array().unwrap().len(), 116);
    assert!(src2.as_array().unwrap().iter().all(|d| d["item_id"] == 3));
}

#[tokio::test]
async fn all_day_event_without_end_is_not_past_until_its_day_is_over() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    // ICS all-day events may carry no DTEND: one day long. Started 2 h ago
    // (today) = still running; started 30 h ago = over.
    for (id, started) in [(21, Duration::hours(2)), (22, Duration::hours(30))] {
        sqlx::query(
            "INSERT INTO events (id, uid, title, start_at, all_day) VALUES ($1, $2, 'Jour', $3, true)",
        )
        .bind(id)
        .bind(format!("uid-{id}"))
        .bind(ago(started))
        .execute(pool)
        .await
        .unwrap();
    }
    assert_eq!(
        ids(&app.ok("GET", "/api/events/past", None).await),
        vec![22]
    );
    assert_eq!(
        app.ok("GET", "/api/dashboard", None).await["past_events"],
        1
    );
}

#[tokio::test]
async fn trashed_or_purged_tasks_cannot_be_completed_or_reopened() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"À jeter"})))
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok("DELETE", &format!("/api/tasks/{id}"), None).await;
    for action in ["complete", "keep_overdue", "snooze", "cancel_reminder"] {
        let (status, _) = app
            .call(
                "POST",
                &format!("/api/tasks/{id}/action"),
                Some(json!({"action": action, "preset": "1h"})),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{action} on a trashed task"
        );
    }
    let (status,): (String,) = sqlx::query_as("SELECT status FROM tasks WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(status, "open");
    let (code, _) = app
        .call(
            "PATCH",
            &format!("/api/tasks/{id}"),
            Some(json!({"title": "Modifiée"})),
        )
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "PATCH on a trashed task");

    // A done task in the trash is restored, not reopened.
    let done = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Finie"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let action = format!("/api/tasks/{done}/action");
    app.ok("POST", &action, Some(json!({"action":"complete"})))
        .await;
    app.ok("DELETE", &format!("/api/tasks/{done}"), None).await;
    let (code, _) = app
        .call("POST", &action, Some(json!({"action":"reopen"})))
        .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "reopen on a trashed task");

    // A tombstone (deleted for good, source row) stays closed even if reopened by a stale client.
    sqlx::query("INSERT INTO tasks (id, title, origin) VALUES (700, 'Source', 'source')")
        .execute(pool)
        .await
        .unwrap();
    app.ok("DELETE", "/api/tasks/700", None).await;
    app.ok("DELETE", "/api/trash/task/700", None).await;
    app.call(
        "POST",
        "/api/tasks/700/action",
        Some(json!({"action":"reopen"})),
    )
    .await;
    let (status,): (String,) = sqlx::query_as("SELECT status FROM tasks WHERE id = 700")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(status, "dismissed");
}

#[tokio::test]
async fn restoring_a_synced_event_clears_the_source_validators() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    sqlx::query("INSERT INTO sources (id, kind, name, config, http_etag, http_last_modified) VALUES (7, 'ics', 'S', '{}', 'etag-1', 'lm-1')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title) VALUES (700, 7, 'ev-700', 'event', 'Synchro')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO events (id, uid, title, start_at, item_id, trashed_at) VALUES (700, 'sync-700', 'Synchro', '2099-01-02T10:00:00Z', 700, '2026-12-01T00:00:00Z')")
        .execute(pool)
        .await
        .unwrap();

    app.ok("POST", "/api/trash/event/700/restore", None).await;
    let (etag, lm): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT http_etag, http_last_modified FROM sources WHERE id = 7")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!((etag, lm), (None, None));
}

#[tokio::test]
async fn trashing_a_series_hides_its_moved_occurrences() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let start = ago(Duration::days(-3));
    let end = ago(Duration::days(-3) - Duration::hours(-1));
    for (id, uid, title) in [
        (1, "s", "Cours"),
        (2, "s#20990508T080000Z", "Déplacé"),
        (3, "autre", "Autre"),
    ] {
        sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at, rrule) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(id)
            .bind(uid)
            .bind(title)
            .bind(start)
            .bind(end)
            .bind(if id == 1 { Some("FREQ=WEEKLY") } else { None })
            .execute(&app.state.pool)
            .await
            .unwrap();
    }
    app.ok("DELETE", "/api/events/1", None).await;
    let trashed = |id: i64| {
        let pool = app.state.pool.clone();
        async move {
            let (t,): (Option<Stamp>,) =
                sqlx::query_as("SELECT trashed_at FROM events WHERE id = $1")
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            t.is_some()
        }
    };
    assert!(
        trashed(1).await && trashed(2).await,
        "the series and its moved row"
    );
    assert!(!trashed(3).await, "another event is untouched");
    // Restoring the series brings its moved row back too.
    app.ok("POST", "/api/trash/event/1/restore", None).await;
    assert!(!trashed(2).await);
}

#[tokio::test]
async fn archiving_the_whole_inbox_never_blocks_the_automatic_archive() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // The inbox lists the newest first: the second event, then the first.
    sqlx::raw_sql(
        "INSERT INTO events (uid, title, start_at) VALUES
         ('a', 'A', now() - interval '3 hours'), ('b', 'B', now() - interval '2 hours')",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    // The automatic archive takes them in the order of their id.
    let answer = helvyx_core::testdb::save_twice_during(
        &app.state.pool,
        "SELECT 1 FROM events WHERE uid = 'a' FOR UPDATE",
        "SELECT 1 FROM events WHERE uid = 'b' FOR UPDATE",
        app.ok(
            "POST",
            "/api/events/past/decide-all",
            Some(json!({"action": "archive"})),
        ),
    )
    .await;
    assert_eq!(answer["count"], 2);
}

/// Titles listed between two instants, in order.
async fn agenda(app: &App, from: &str, to: &str) -> Vec<String> {
    let path = format!("/api/events?from={from}&to={to}");
    let list = app.ok("GET", &path, None).await;
    let titles = list.as_array().unwrap().iter();
    titles
        .map(|e| e["title"].as_str().unwrap().into())
        .collect()
}

#[tokio::test]
async fn a_whole_day_without_an_end_stays_listed_until_local_midnight() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // In Zurich: a plain day, then the days of 23 and 25 hours.
    for (start, evening, last, midnight) in [
        (
            "2027-05-01T22:00:00Z",
            "2027-05-02T16:00:00Z",
            "2027-05-02T21:59:59Z",
            "2027-05-02T22:00:00Z",
        ),
        (
            "2027-03-27T23:00:00Z",
            "2027-03-28T16:00:00Z",
            "2027-03-28T21:59:59Z",
            "2027-03-28T22:00:00Z",
        ),
        (
            "2027-10-30T22:00:00Z",
            "2027-10-31T17:00:00Z",
            "2027-10-31T22:59:59Z",
            "2027-10-31T23:00:00Z",
        ),
    ] {
        sqlx::query("INSERT INTO events (uid, title, start_at, all_day) VALUES ($1, $1, $1::timestamptz, true)")
            .bind(start)
            .execute(&app.state.pool)
            .await
            .unwrap();
        let listed = async |from| {
            let titles = agenda(&app, from, "2027-12-31T00:00:00Z").await;
            titles.iter().any(|title| title == start)
        };
        for from in [start, evening, last] {
            assert!(listed(from).await, "{start} from {from}");
        }
        assert!(!listed(midnight).await, "{start}: over at midnight");
    }
}

#[tokio::test]
async fn the_agenda_lists_what_shares_time_with_the_range() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::raw_sql(
        "INSERT INTO events (uid, title, start_at, end_at, all_day, rrule) VALUES
             ('1', 'dure encore', '2026-10-20T08:00Z', '2026-10-25T10:00Z', false, NULL),
             ('2', 'finit au début', '2026-10-25T08:00Z', '2026-10-25T09:00Z', false, NULL),
             ('3', 'commence à la fin', '2026-10-25T18:00Z', '2026-10-25T19:00Z', false, NULL),
             ('4', 'à l''envers', '2026-10-25T12:00Z', '2026-10-25T11:00Z', false, NULL),
             ('5', 'instant', '2026-10-25T09:00Z', NULL, false, NULL),
             ('6', 'fini hier', '2026-10-24T08:00Z', NULL, false, NULL),
             ('7', 'jour entier', '2026-10-24T22:00Z', '2026-10-25T23:00Z', true, NULL),
             ('8', 'série', '2024-10-27T13:00Z', '2024-10-27T14:00Z', false, 'FREQ=WEEKLY'),
             ('9', 'série future', '2026-10-26T13:00Z', NULL, false, 'FREQ=WEEKLY'),
             ('10', 'hier entier', '2026-10-23T22:00Z', NULL, true, NULL)",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    assert_eq!(
        agenda(&app, "2026-10-25T09:00:00Z", "2026-10-25T18:00:00Z").await,
        [
            "dure encore",
            "jour entier",
            "instant",
            "à l'envers",
            "série"
        ]
    );
}

#[tokio::test]
async fn events_that_share_time_are_marked() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::raw_sql(
        "INSERT INTO events (uid, title, start_at, end_at, all_day, rrule, hidden) VALUES
             ('1', 'cours', '2026-10-05T08:00Z', '2026-10-05T10:00Z', false, NULL, false),
             ('2', 'dentiste', '2026-10-05T09:00Z', '2026-10-05T09:30Z', false, NULL, false),
             ('3', 'juste après', '2026-10-05T10:00Z', '2026-10-05T11:00Z', false, NULL, false),
             ('4', 'jour entier', '2026-10-04T22:00Z', '2026-10-05T22:00Z', true, NULL, false),
             ('5', 'instant', '2026-10-05T10:30Z', NULL, false, NULL, false),
             ('6', 'caché', '2026-10-05T10:15Z', '2026-10-05T10:45Z', false, NULL, true),
             ('7', 'série', '2026-09-22T12:00Z', '2026-09-22T13:00Z', false, 'FREQ=WEEKLY', false),
             ('8', 'visite', '2026-10-06T12:59Z', '2026-10-06T15:00Z', false, NULL, false),
             ('9', 'archivé', '2026-10-13T12:30Z', '2026-10-13T13:30Z', false, NULL, false);
         UPDATE events SET archived = true WHERE uid = '9'",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    let path = "/api/events?from=2026-10-05T00:00:00Z&to=2026-10-14T00:00:00Z&include_hidden=true";
    let list = app.ok("GET", path, None).await;
    let marked: Vec<(&str, bool)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["title"].as_str().unwrap(), e["conflict"] == true))
        .collect();
    assert_eq!(
        marked,
        [
            ("jour entier", false),
            ("cours", true),
            ("dentiste", true),
            ("juste après", false),
            ("caché", false),
            ("instant", false),
            ("série", true),
            ("visite", true),
            ("série", false),
            ("archivé", false),
        ]
    );
}

#[tokio::test]
async fn an_overlap_outside_the_period_is_marked() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // Zurich, UTC+2 until 25 October.
    sqlx::raw_sql(
        "INSERT INTO events (uid, title, start_at, end_at, all_day, rrule) VALUES
             ('1', 'vendredi soir', '2026-10-09T20:00Z', '2026-10-10T00:00Z', false, NULL),
             ('2', 'samedi 1 h', '2026-10-09T23:00Z', '2026-10-10T01:00Z', false, NULL),
             ('3', 'dimanche soir', '2026-10-11T20:00Z', '2026-10-12T00:00Z', false, NULL),
             ('4', 'lundi 1 h', '2026-09-27T23:00Z', '2026-09-28T01:00Z', false, 'FREQ=WEEKLY'),
             ('5', 'mercredi soir', '2026-10-14T20:00Z', '2026-10-14T23:00Z', false, NULL),
             ('6', 'juste après', '2026-10-14T23:00Z', '2026-10-15T00:00Z', false, NULL),
             ('7', 'mardi soir', '2026-10-20T18:00Z', '2026-10-21T00:00Z', false, NULL),
             ('8', 'fini mardi', '2026-10-20T19:00Z', '2026-10-20T20:00Z', false, NULL),
             ('9', 'veillée', '2026-10-27T20:00Z', '2026-10-28T01:00Z', false, 'FREQ=WEEKLY')",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    for (from, to, expected) in [
        // Friday alone: the event of Saturday is not in the answer.
        ("2026-10-09", "2026-10-10", vec![("vendredi soir", true)]),
        // The week until Sunday: the repeated event of the next Monday is not in the answer.
        (
            "2026-10-05",
            "2026-10-12",
            vec![
                ("lundi 1 h", false),
                ("vendredi soir", true),
                ("samedi 1 h", true),
                ("dimanche soir", true),
            ],
        ),
        // One ends when the other starts.
        ("2026-10-14", "2026-10-15", vec![("mercredi soir", false)]),
        // The other event ended before the period.
        ("2026-10-21", "2026-10-22", vec![("mardi soir", true)]),
        // Alone, on both sides of midnight: it does not overlap itself.
        ("2026-10-27", "2026-10-28", vec![("veillée", false)]),
    ] {
        let path = format!("/api/events?from={from}&to={to}");
        let list = app.ok("GET", &path, None).await;
        let marked: Vec<(&str, bool)> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["title"].as_str().unwrap(), e["conflict"] == true))
            .collect();
        assert_eq!(marked, expected, "{from}");
    }
}

/// Every flag of an answer, as the API sends it: `true` and `1` are not the same for a client.
fn flags(v: &Value, found: &mut Vec<String>) {
    match v {
        Value::Array(rows) => rows.iter().for_each(|row| flags(row, found)),
        Value::Object(row) => {
            let sent: Vec<String> = row
                .iter()
                .filter(|(key, _)| {
                    [
                        "all_day",
                        "archived",
                        "due_all_day",
                        "hidden",
                        "managed_by_source",
                        "manual",
                        "purged",
                    ]
                    .contains(&key.as_str())
                })
                .filter(|(_, value)| !value.is_array())
                .map(|(key, value)| format!("{key}={value}"))
                .collect();
            if !sent.is_empty() {
                found.push(format!("{}: {}", row["id"], sent.join(" ")));
            }
            row.values().for_each(|value| flags(value, found));
        }
        _ => {}
    }
}

/// #135: the columns are booleans since 0018, and no answer changed. Passed on the 0/1 columns too:
/// the quoted values fit both types.
#[tokio::test]
async fn the_flags_of_the_answers_keep_their_type() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::raw_sql(
        "INSERT INTO items (id, external_id, title, status) VALUES (1, 'x', 'Élément', 'sorted');
         INSERT INTO events (id, item_id, uid, title, start_at, all_day, hidden, manual, archived, purged) VALUES
             (1, 1, 'on', 'On', '2027-03-01T23:00:00Z', '1', '1', '1', '1', '0'),
             (2, 1, 'off', 'Off', '2027-03-02T09:00:00Z', '0', '0', '0', '0', '0'),
             (3, NULL, 'gone', 'Gone', '2027-03-02T09:00:00Z', '0', '0', '1', '0', '1'),
             (4, NULL, 'past', 'Past', now() - interval '2 days', '0', '0', '1', '0', '0'),
             (5, NULL, 'bin', 'Bin', '2027-03-02T09:00:00Z', '1', '0', '0', '0', '0');
         INSERT INTO tasks (id, item_id, event_id, title, due_at, managed_by_source, due_all_day, purged) VALUES
             (1, 1, 2, 'On', '2027-03-01T22:59:00Z', '1', '1', '0'),
             (2, 1, NULL, 'Off', '2027-03-02T09:00:00Z', '0', '0', '0'),
             (3, NULL, NULL, 'Gone', '2027-03-02T09:00:00Z', '1', '1', '1'),
             (4, NULL, NULL, 'Bin', '2027-03-02T09:00:00Z', '1', '0', '0');
         UPDATE events SET trashed_at = now() WHERE id = 5;
         UPDATE tasks SET trashed_at = now() WHERE id = 4;",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    let event_on = "1: all_day=true archived=true hidden=true manual=true";
    let event_off = "2: all_day=false archived=false hidden=false manual=false";
    let task_on = "1: due_all_day=true managed_by_source=1";
    let task_off = "2: due_all_day=false managed_by_source=0";
    let march = "/api/events?from=2027-03-01&to=2027-03-10";
    for (uri, expected) in [
        // The rows as they are stored: numbers.
        (
            "/api/items/1",
            vec![
                "1: all_day=1 archived=1 hidden=1 manual=1",
                "2: all_day=0 archived=0 hidden=0 manual=0",
                "1: due_all_day=1 managed_by_source=1",
                "2: due_all_day=0 managed_by_source=0",
            ],
        ),
        (march, vec![event_off]),
        (
            &format!("{march}&include_hidden=true"),
            vec![event_on, event_off],
        ),
        ("/api/events/1", vec![event_on]),
        ("/api/events/2", vec![event_off]),
        (
            "/api/events/past",
            vec!["4: all_day=false archived=false hidden=false manual=true"],
        ),
        ("/api/events/2/tasks", vec![task_on]),
        ("/api/tasks", vec![task_on, task_off]),
        ("/api/tasks/1", vec![task_on]),
        (
            "/api/trash",
            vec![
                event_on,
                "5: all_day=true archived=false hidden=false manual=false",
                "4: due_all_day=false managed_by_source=1",
            ],
        ),
    ] {
        let mut found = Vec::new();
        flags(&app.ok("GET", uri, None).await, &mut found);
        assert_eq!(found, expected, "{uri}");
    }
    let done = json!({"action": "complete"});
    let mut found = Vec::new();
    flags(
        &app.ok("POST", "/api/tasks/2/action", Some(done)).await,
        &mut found,
    );
    assert_eq!(found, [task_off]);
}
