use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use chrono::{Duration, TimeZone, Utc};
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
            std::env::temp_dir().join(format!("helvyx-manage-api-{}-{n}", std::process::id()));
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

#[tokio::test]
async fn new_routes_require_login() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    for (m, uri) in [
        ("GET", "/api/tasks"),
        ("POST", "/api/tasks"),
        ("GET", "/api/tasks/tags"),
        ("PATCH", "/api/tasks/1"),
        ("DELETE", "/api/tasks/1"),
        ("POST", "/api/tasks/1/checklist"),
        ("PATCH", "/api/tasks/1/checklist/1"),
        ("DELETE", "/api/tasks/1/checklist/1"),
        ("PUT", "/api/tasks/1/checklist/order"),
        ("GET", "/api/events"),
        ("POST", "/api/events"),
        ("GET", "/api/events/1"),
        ("PATCH", "/api/events/1"),
        ("DELETE", "/api/events/1"),
        ("GET", "/api/events/1/tasks"),
        ("GET", "/api/sync/settings"),
        ("PUT", "/api/sync/settings"),
        ("POST", "/api/notes"),
        ("DELETE", "/api/notes/1"),
    ] {
        let r = app.raw(m, uri, Some(json!({})), false).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{m} {uri}");
    }
}

#[tokio::test]
async fn task_crud_with_rich_fields() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;

    let t = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({
                "title": "  Réviser le chapitre 3 ",
                "description": "## Plan\n- lire\n- résumer",
                "due_date": "2026-12-10",
                "priority": 3,
                "category": "École",
                "tags": ["maths", "#Examen", "maths", " "],
                "estimate_minutes": 90,
                "checklist": [{"text": "Lire"}, {"text": "Fiches", "done": true}]
            })),
        )
        .await;
    let id = t["id"].as_i64().unwrap();
    assert_eq!(t["title"], "Réviser le chapitre 3");
    assert_eq!(t["due_all_day"], true);
    assert_eq!(t["due_at"], "2026-12-10T22:59:00Z"); // 23:59 Zurich
    assert_eq!(t["tags"], json!(["maths", "Examen"]));
    assert_eq!(t["origin"], "manual");
    assert_eq!(t["deletable"], true);
    assert_eq!(
        (t["checklist_done"].as_i64(), t["checklist_total"].as_i64()),
        (Some(1), Some(2))
    );

    // Validation.
    assert!(
        app.bad("POST", "/api/tasks", json!({"title":"x","priority":4}))
            .await
            .contains("priority")
    );
    app.bad("POST", "/api/tasks", json!({"title":""})).await;
    app.bad(
        "POST",
        "/api/tasks",
        json!({"title":"x","due_at":"2026-12-10T10:00:00Z","due_date":"2026-12-10"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/tasks",
        json!({"title":"x","recurrence":{"freq":"daily","interval":0}}),
    )
    .await;
    app.bad("POST", "/api/tasks", json!({"title":"x","unknown":1}))
        .await;
    app.bad("POST", "/api/tasks", json!({"title":"x","event_id":999}))
        .await;

    // PATCH: set and clear.
    let p = app
        .ok(
            "PATCH",
            &format!("/api/tasks/{id}"),
            Some(json!({"due_at":"2026-12-11T08:00:00+01:00","description":null,"tags":["bac"],"priority":1})),
        )
        .await;
    assert_eq!(p["due_at"], "2026-12-11T07:00:00Z");
    assert_eq!(p["due_all_day"], false);
    assert_eq!(p["description"], Value::Null);
    assert_eq!(p["tags"], json!(["bac"]));
    let cleared = app
        .ok(
            "PATCH",
            &format!("/api/tasks/{id}"),
            Some(json!({"due_at":null,"category":null})),
        )
        .await;
    assert_eq!(
        (cleared["due_at"].clone(), cleared["category"].clone()),
        (Value::Null, Value::Null)
    );
    app.bad("PATCH", &format!("/api/tasks/{id}"), json!({"priority":9}))
        .await;

    // DELETE moves to the trash.
    sqlx::query("INSERT INTO tasks (id, title, origin) VALUES (500, 'Synchro', 'source')")
        .execute(&app.state.pool)
        .await
        .unwrap();
    // Any task can be trashed (restorable); only "delete for good" differs by origin.
    assert_eq!(
        app.ok("DELETE", "/api/tasks/500", None).await["trashed"],
        true
    );
    app.ok("DELETE", &format!("/api/tasks/{id}"), None).await;
    app.ok("DELETE", &format!("/api/trash/task/{id}"), None)
        .await;
    assert_eq!(
        app.call(
            "PATCH",
            &format!("/api/tasks/{id}"),
            Some(json!({"title":"x"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn task_filters_search_and_sorting() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let mk = |title: &str, extra: Value| {
        let mut body = json!({ "title": title });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body
    };
    let a = app.ok("POST", "/api/tasks", Some(mk("Alpha 50%", json!({"priority":3,"tags":["urgent"],"category":"Travail","due_at":"2026-12-01T10:00:00Z"})))).await["id"].as_i64().unwrap();
    let b = app.ok("POST", "/api/tasks", Some(mk("Bravo", json!({"priority":1,"description":"contient le mot clé","due_at":"2026-12-20T10:00:00Z"})))).await["id"].as_i64().unwrap();
    let c = app
        .ok(
            "POST",
            "/api/tasks",
            Some(mk(
                "Charlie",
                json!({"priority":2,"tags":["Urgent","perso"]}),
            )),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    app.ok(
        "POST",
        &format!("/api/tasks/{b}/action"),
        Some(json!({"action":"complete"})),
    )
    .await;

    assert_eq!(ids(&app.ok("GET", "/api/tasks", None).await), vec![a, c]);
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?status=done", None).await),
        vec![b]
    );
    assert_eq!(
        ids(&app
            .ok("GET", "/api/tasks?status=all&sort=title&order=desc", None)
            .await),
        vec![c, b, a]
    );
    assert_eq!(
        ids(&app
            .ok(
                "GET",
                "/api/tasks?status=all&priority_min=2&sort=priority",
                None
            )
            .await),
        vec![a, c]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?tag=urgent", None).await),
        vec![a, c]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?category=Travail", None).await),
        vec![a]
    );
    assert_eq!(
        ids(&app
            .ok("GET", "/api/tasks?status=all&q=mot%20cl%C3%A9", None)
            .await),
        vec![b]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?q=50%25", None).await),
        vec![a]
    );
    // Accents and case are ignored on both sides, in the title and the description, inside a word.
    for (q, found) in [("MOT%20CLE", b), ("%C3%A0lph%C3%A2", a), ("harli", c)] {
        let path = format!("/api/tasks?status=all&q={q}");
        assert_eq!(ids(&app.ok("GET", &path, None).await), vec![found], "{q}");
    }
    let none = app.ok("GET", "/api/tasks?status=all&q=a_p", None).await;
    assert!(ids(&none).is_empty(), "_ is not a wildcard");
    let none = app.ok("GET", "/api/tasks?status=all&q=%5C", None).await;
    assert!(ids(&none).is_empty(), "a backslash is a plain character");
    assert_eq!(
        ids(&app
            .ok(
                "GET",
                "/api/tasks?status=all&due_from=2026-12-10&due_to=2026-12-31",
                None
            )
            .await),
        vec![b]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?has_due=false", None).await),
        vec![c]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?view=history", None).await),
        vec![b]
    );
    app.bad("GET", "/api/tasks?status=nope", json!({})).await;
    app.bad("GET", "/api/tasks?sort=nope", json!({})).await;

    let tags = app.ok("GET", "/api/tasks/tags", None).await;
    assert_eq!(tags[0]["count"], 2);
    assert_eq!(tags[0]["tag"].as_str().unwrap().to_lowercase(), "urgent");
    assert_eq!(tags.as_array().unwrap().len(), 2);

    // Manual ordering.
    app.ok(
        "PATCH",
        &format!("/api/tasks/{c}"),
        Some(json!({"position": -1})),
    )
    .await;
    assert_eq!(
        ids(&app.ok("GET", "/api/tasks?sort=manual", None).await),
        vec![c, a]
    );
}

#[tokio::test]
async fn checklist_add_toggle_reorder_delete() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Valise"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let base = format!("/api/tasks/{id}/checklist");
    app.ok("POST", &base, Some(json!({"text":"Passeport"})))
        .await;
    app.ok("POST", &base, Some(json!({"text":"Chargeur"})))
        .await;
    let t = app.ok("POST", &base, Some(json!({"text":"Billets"}))).await;
    let items: Vec<i64> = t["checklist"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_i64().unwrap())
        .collect();
    assert_eq!(items.len(), 3);
    app.bad("POST", &base, json!({"text":"  "})).await;

    let t = app
        .ok(
            "PATCH",
            &format!("{base}/{}", items[1]),
            Some(json!({"done":true})),
        )
        .await;
    assert_eq!(t["checklist_done"], 1);
    let order = vec![items[2], items[0], items[1]];
    let t = app
        .ok("PUT", &format!("{base}/order"), Some(json!({"ids": order})))
        .await;
    let texts: Vec<&str> = t["checklist"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["Billets", "Passeport", "Chargeur"]);
    app.bad("PUT", &format!("{base}/order"), json!({"ids":[items[0]]}))
        .await;

    let t = app
        .ok("DELETE", &format!("{base}/{}", items[0]), None)
        .await;
    assert_eq!(t["checklist_total"], 2);
    assert_eq!(
        app.call("DELETE", &format!("{base}/{}", items[0]), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn completing_a_recurring_task_creates_the_next_occurrence() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let due = (Utc::now() - Duration::days(2)).to_rfc3339();
    let t = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({
                "title": "Arroser les plantes",
                "due_at": due,
                "recurrence": {"freq":"weekly","interval":1},
                "checklist": [{"text":"Salon","done":true}],
                "tags": ["maison"]
            })),
        )
        .await;
    let id = t["id"].as_i64().unwrap();
    let done = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    assert_eq!(done["status"], "done");
    let next_id = done["next_task_id"].as_i64().expect("next occurrence");

    let next = app.ok("GET", "/api/tasks?status=open", None).await;
    let next = next
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == next_id)
        .unwrap()
        .clone();
    let next_due = chrono::DateTime::parse_from_rfc3339(next["due_at"].as_str().unwrap()).unwrap();
    assert!(next_due > Utc::now());
    assert!(next_due < Utc::now() + Duration::days(7));
    assert_eq!(next["checklist_done"], 0);
    assert_eq!(next["checklist_total"], 1);
    assert_eq!(next["tags"], json!(["maison"]));
    assert_eq!(next["recurrence"]["freq"], "weekly");

    // Completing twice does not spawn twice; a plain task has no next.
    let again = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    assert_eq!(again["next_task_id"], Value::Null);
    let plain = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Une fois"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let d = app
        .ok(
            "POST",
            &format!("/api/tasks/{plain}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    assert_eq!(d["next_task_id"], Value::Null);
}

#[tokio::test]
async fn manual_events_crud_and_recurring_expansion() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let e = app
        .ok(
            "POST",
            "/api/events",
            Some(json!({
                "title": "Cours de piano",
                "start_at": "2026-12-01T17:00:00+01:00",
                "end_at": "2026-12-01T18:00:00+01:00",
                "location": "Conservatoire",
                "color": "#FF5268",
                "rrule": "freq=weekly;byday=TU,TH;count=4",
                "reminder_minutes": 30
            })),
        )
        .await;
    let id = e["id"].as_i64().unwrap();
    assert_eq!(e["manual"], true);
    assert_eq!(e["rrule"], "FREQ=WEEKLY;BYDAY=TU,TH;COUNT=4");
    assert_eq!(e["color"], "#ff5268");

    let list = app
        .ok("GET", "/api/events?from=2026-11-30&to=2026-12-31", None)
        .await;
    let starts: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["occurrence_start"].as_str().unwrap())
        .collect();
    assert_eq!(
        starts,
        [
            "2026-12-01T16:00:00Z",
            "2026-12-03T16:00:00Z",
            "2026-12-08T16:00:00Z",
            "2026-12-10T16:00:00Z"
        ]
    );
    assert_eq!(list[1]["occurrence_end"], "2026-12-03T17:00:00Z");

    // All-day.
    let day = app
        .ok(
            "POST",
            "/api/events",
            Some(json!({"title":"Vacances","start_at":"2026-12-24","end_at":"2026-12-26"})),
        )
        .await;
    assert_eq!(day["all_day"], true);
    assert_eq!(day["end_at"], "2026-12-26T23:00:00Z");

    app.bad(
        "POST",
        "/api/events",
        json!({"title":"x","start_at":"demain"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/events",
        json!({"title":"x","start_at":"2026-12-01T10:00:00Z","rrule":"FREQ=HOURLY"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/events",
        json!({"title":"x","start_at":"2026-12-01T10:00:00Z","color":"rouge"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/events",
        json!({"title":"x","start_at":"2026-12-01T10:00:00Z","end_at":"2026-12-01T09:00:00Z"}),
    )
    .await;

    let p = app
        .ok(
            "PATCH",
            &format!("/api/events/{id}"),
            Some(json!({"title":"Piano","rrule":null,"location":null})),
        )
        .await;
    assert_eq!(
        (
            p["title"].as_str(),
            p["rrule"].clone(),
            p["location"].clone()
        ),
        (Some("Piano"), Value::Null, Value::Null)
    );

    assert_eq!(
        app.ok("DELETE", &format!("/api/events/{id}"), None).await["trashed"],
        true
    );
    assert!(app.ok("GET", &format!("/api/events/{id}"), None).await["trashed_at"].is_string());
    app.ok("DELETE", &format!("/api/trash/event/{id}"), None)
        .await;
    assert_eq!(
        app.call("GET", &format!("/api/events/{id}"), None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn synced_events_are_read_only_but_can_be_hidden_annotated_and_exported() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::query("INSERT INTO events (id, uid, title, start_at, end_at) VALUES (7, 'moodle-1', 'Examen', '2026-12-15T08:00:00Z', '2026-12-15T10:00:00Z')")
        .execute(&app.state.pool)
        .await
        .unwrap();
    let msg = app
        .bad("PATCH", "/api/events/7", json!({"title":"Autre"}))
        .await;
    assert!(msg.contains("synced"));
    // A synced event can be trashed too (restorable).
    assert_eq!(
        app.ok("DELETE", "/api/events/7", None).await["trashed"],
        true
    );
    app.ok("POST", "/api/trash/event/7/restore", None).await;
    let p = app
        .ok(
            "PATCH",
            "/api/events/7",
            Some(json!({"note":"Prendre la calculatrice","reminder_minutes":60,"color":"#00aa00"})),
        )
        .await;
    assert_eq!(
        (
            p["note"].as_str(),
            p["reminder_minutes"].as_i64(),
            p["editable"].as_bool()
        ),
        (Some("Prendre la calculatrice"), Some(60), Some(false))
    );

    let manual = app.ok("POST", "/api/events", Some(json!({"title":"Réunion projet","start_at":"2026-12-16T09:00:00Z","description":"Ordre du jour"}))).await;
    let feed = app
        .raw("GET", "/cal/test-calendar-token/helvyx.ics", None, false)
        .await;
    let ics = String::from_utf8(
        to_bytes(feed.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(ics.contains("SUMMARY:Réunion projet"), "{ics}");
    assert!(ics.contains(manual["uid"].as_str().unwrap()));
    assert!(ics.contains("SUMMARY:Examen"));

    app.ok("PATCH", "/api/events/7", Some(json!({"hidden":true})))
        .await;
    let list = app
        .ok("GET", "/api/events?from=2026-12-01&to=2026-12-31", None)
        .await;
    assert!(list.as_array().unwrap().iter().all(|e| e["id"] != 7));
    let all = app
        .ok(
            "GET",
            "/api/events?from=2026-12-01&to=2026-12-31&include_hidden=true",
            None,
        )
        .await;
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == 7 && e["hidden"] == true)
    );
    let feed = app
        .raw("GET", "/cal/test-calendar-token/helvyx.ics", None, false)
        .await;
    let ics = String::from_utf8(
        to_bytes(feed.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!ics.contains("SUMMARY:Examen"));
}

#[tokio::test]
async fn event_reminders_are_queued_once_and_cancelled_on_edit() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let now = Utc.with_ymd_and_hms(2026, 3, 10, 11, 0, 0).unwrap();
    let start = now + Duration::minutes(40);
    let id = app
        .ok("POST", "/api/events", Some(json!({"title":"Dentiste","start_at":start.to_rfc3339(),"location":"Rue 3","reminder_minutes":30})))
        .await["id"]
        .as_i64()
        .unwrap();
    let pool = &app.state.pool;
    let notifier = &app.state.notifier;
    let enqueue = |at| {
        helvyx_ingest::reminders::enqueue_event_reminders(pool, notifier, "https://h.test", at)
    };
    // 31 minutes before the start: window (start - 30 min) not open yet.
    assert_eq!(enqueue(start - Duration::minutes(31)).await.unwrap(), 0);
    let at = start - Duration::minutes(29);
    assert_eq!(enqueue(at).await.unwrap(), 1);
    assert_eq!(enqueue(at).await.unwrap(), 0);
    let (kind, title, body, click, key, expires, event_id): (
        String,
        String,
        String,
        String,
        String,
        chrono::DateTime<Utc>,
        i64,
    ) = sqlx::query_as(
        "SELECT kind, title, body, click, dedupe_key, expires_at, event_id FROM notifications",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let local = start
        .with_timezone(&app.state.notifier.timezone())
        .format("%H:%M")
        .to_string();
    assert_eq!(
        (kind.as_str(), title, event_id),
        ("event", format!("{local} · Dentiste"), id)
    );
    assert_eq!(body, "Rue 3");
    assert_eq!(click, format!("https://h.test/?event={id}"));
    assert_eq!(key, format!("event:{id}:{}:30", start.to_rfc3339()));
    assert_eq!(expires, start);

    // Editing drops the pending push; the (still open) window queues a fresh one.
    app.ok(
        "PATCH",
        &format!("/api/events/{id}"),
        Some(json!({"location":"Rue 4"})),
    )
    .await;
    let (pending,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(pending, 0);
    assert_eq!(enqueue(at).await.unwrap(), 1);
    // Hiding cancels it and nothing new is queued.
    app.ok(
        "PATCH",
        &format!("/api/events/{id}"),
        Some(json!({"hidden":true})),
    )
    .await;
    let (pending,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(pending, 0);
    assert_eq!(enqueue(at).await.unwrap(), 0);
}

#[tokio::test]
async fn tasks_link_to_events() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let ev = app
        .ok(
            "POST",
            "/api/events",
            Some(json!({"title":"Présentation","start_at":"2026-12-20T14:00:00Z"})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let task = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Préparer les slides","event_id":ev})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let linked = app
        .ok("GET", &format!("/api/events/{ev}/tasks"), None)
        .await;
    assert_eq!(ids(&linked), vec![task]);
    assert_eq!(
        ids(&app
            .ok("GET", &format!("/api/tasks?event_id={ev}"), None)
            .await),
        vec![task]
    );
    app.ok("DELETE", &format!("/api/events/{ev}"), None).await;
    app.ok("DELETE", &format!("/api/trash/event/{ev}"), None)
        .await;
    let t = app.ok("GET", "/api/tasks", None).await;
    assert_eq!(t[0]["event_id"], Value::Null);
}

#[tokio::test]
async fn sync_schedule_settings_and_status() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let s = app.ok("GET", "/api/sync/settings", None).await;
    let default_minutes = app.state.cfg.sync.interval_minutes;
    assert_eq!(
        s["settings"],
        json!({"mode":"interval","interval_minutes":default_minutes,"daily_time":"06:00"})
    );
    assert_eq!(s["status"]["last_full_sync_at"], Value::Null);
    assert_eq!(s["status"]["running"], false);

    app.bad("PUT", "/api/sync/settings", json!({"interval_minutes": 5}))
        .await;
    app.bad("PUT", "/api/sync/settings", json!({"daily_time": "6h"}))
        .await;
    app.bad("PUT", "/api/sync/settings", json!({"mode": "weekly"}))
        .await;

    helvyx_core::schedule::mark_full_sync(&app.state.pool, Utc::now() - Duration::minutes(10))
        .await
        .unwrap();
    let s = app
        .ok(
            "PUT",
            "/api/sync/settings",
            Some(json!({"interval_minutes": 120})),
        )
        .await;
    assert_eq!(s["settings"]["interval_minutes"], 120);
    let next = chrono::DateTime::parse_from_rfc3339(s["status"]["next_sync_at"].as_str().unwrap())
        .unwrap();
    let in_min = (next.with_timezone(&Utc) - Utc::now()).num_minutes();
    assert!((108..=110).contains(&in_min), "{in_min}");

    let d = app
        .ok(
            "PUT",
            "/api/sync/settings",
            Some(json!({"mode":"daily","daily_time":"05:30"})),
        )
        .await;
    assert_eq!(d["settings"]["mode"], "daily");

    let dash = app.ok("GET", "/api/dashboard", None).await;
    assert_eq!(dash["sync"]["mode"], "daily");
    assert!(dash["sync"]["next_sync_at"].is_string());

    sqlx::query("INSERT INTO sources (kind, name, config, enabled) VALUES ('ics','A','{\"url\":\"https://a.example/x\"}',true), ('ics','B','{\"url\":\"https://b.example/x\"}',false)")
        .execute(&app.state.pool)
        .await
        .unwrap();
    let sources = app.ok("GET", "/api/sources", None).await;
    assert!(sources[0]["next_sync_at"].is_string());
    assert_eq!(sources[1]["next_sync_at"], Value::Null);
}

#[tokio::test]
async fn notes_create_and_delete() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let n = app
        .ok(
            "POST",
            "/api/notes",
            Some(json!({"title":"Idée","body_md":"**Test**"})),
        )
        .await;
    let id = n["id"].as_i64().unwrap();
    app.ok("DELETE", &format!("/api/notes/{id}"), None).await;
    let list = app.ok("GET", "/api/notes", None).await;
    assert!(list["notes"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn notes_are_tagged_pinned_sorted_and_searchable() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let mut made = Vec::new();
    for (title, body, tags) in [
        ("Beta", "réseaux et **TCP**", json!(["Cours", "#réseau"])),
        ("alpha", "recette de crêpes", json!(["cuisine"])),
        ("Gamma", "notes de cours TCP", json!(["cours"])),
    ] {
        let n = app
            .ok(
                "POST",
                "/api/notes",
                Some(json!({"title": title, "body_md": body, "tags": tags})),
            )
            .await;
        made.push(n["id"].as_i64().unwrap());
    }
    // Tags are normalised: lowercase, no #, unique.
    let list = app.ok("GET", "/api/notes?sort=title", None).await;
    let titles: Vec<&str> = list["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        vec!["alpha", "Beta", "Gamma"],
        "title sort ignores case"
    );
    let tags: Vec<(String, i64)> = list["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["tag"].as_str().unwrap().to_string(),
                t["count"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(tags[0], ("cours".to_string(), 2));
    assert!(tags.contains(&("réseau".to_string(), 1)));
    // Tag filter and full-text search (title, body and tags; prefix match).
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?tag=cours&sort=title", None).await["notes"]),
        vec![made[0], made[2]]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?q=tcp&sort=title", None).await["notes"]),
        vec![made[0], made[2]]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?q=cr%C3%AApes", None).await["notes"]),
        vec![made[1]]
    );
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?q=cuis", None).await["notes"]),
        vec![made[1]]
    );
    // Search follows edits and deletions; odd input never breaks the query.
    app.ok(
        "PATCH",
        &format!("/api/notes/{}", made[1]),
        Some(json!({"body_md": "pizza"})),
    )
    .await;
    assert!(ids(&app.ok("GET", "/api/notes?q=cr%C3%AApes", None).await["notes"]).is_empty());
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?q=pizza", None).await["notes"]),
        vec![made[1]]
    );
    app.ok("GET", "/api/notes?q=%22%20OR%20*%20(", None).await;
    // Pinned notes come first, whatever the sort.
    app.ok(
        "PATCH",
        &format!("/api/notes/{}", made[2]),
        Some(json!({"pinned": true})),
    )
    .await;
    assert_eq!(
        ids(&app.ok("GET", "/api/notes?sort=title", None).await["notes"])[0],
        made[2]
    );
    app.ok("DELETE", &format!("/api/notes/{}", made[2]), None)
        .await;
    assert!(ids(&app.ok("GET", "/api/notes?q=tcp", None).await["notes"]) == vec![made[0]]);
    app.bad("PATCH", &format!("/api/notes/{}", made[0]), json!({"tags": vec!["x"; 21].iter().enumerate().map(|(i, _)| format!("t{i}")).collect::<Vec<_>>()})).await;
    let (s, _) = app.call("GET", "/api/notes?sort=zzz", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app
        .call("PATCH", "/api/notes/9999", Some(json!({"title": "x"})))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn note_preview_is_sanitized_and_settings_are_validated() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let r = app
        .ok("POST", "/api/notes/render", Some(json!({"body_md": "# Titre\n\nVoir [[Autre note]] <script>alert(1)</script> [x](javascript:alert(1))"})))
        .await;
    let html = r["html"].as_str().unwrap();
    assert!(html.contains("<h1>Titre</h1>"), "{html}");
    assert!(html.contains("data-wikilink=\"Autre note\""), "{html}");
    assert!(
        !html.contains("<script") && !html.contains("javascript:"),
        "{html}"
    );
    // Section settings: default sort and template.
    assert_eq!(
        app.ok("GET", "/api/notes/settings", None).await,
        json!({"sort": "updated", "template": ""})
    );
    let r = app
        .ok(
            "PUT",
            "/api/notes/settings",
            Some(json!({"sort": "title", "template": "## Idée\n"})),
        )
        .await;
    assert_eq!(r["sort"], "title");
    assert_eq!(
        app.ok("GET", "/api/notes/settings", None).await["template"],
        "## Idée\n"
    );
    app.bad("PUT", "/api/notes/settings", json!({"sort": "random"}))
        .await;
    let (status, _) = app
        .call("PUT", "/api/notes/settings", Some(json!({"colour": "red"})))
        .await;
    assert!(status.is_client_error());
    // The saved default sort applies when none is asked for.
    app.ok("POST", "/api/notes", Some(json!({"title": "b"})))
        .await;
    app.ok("POST", "/api/notes", Some(json!({"title": "a"})))
        .await;
    assert_eq!(app.ok("GET", "/api/notes", None).await["sort"], "title");
}

#[tokio::test]
async fn get_one_task_and_reopen() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Rapport","checklist":[{"text":"Plan"}]})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let one = app.ok("GET", &format!("/api/tasks/{id}"), None).await;
    assert_eq!(
        (one["title"].as_str(), one["checklist_total"].as_i64()),
        (Some("Rapport"), Some(1))
    );
    assert_eq!(
        app.call("GET", "/api/tasks/9999", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.raw("GET", &format!("/api/tasks/{id}"), None, false)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    for action in ["complete", "dismiss"] {
        let closed = app
            .ok(
                "POST",
                &format!("/api/tasks/{id}/action"),
                Some(json!({"action": action})),
            )
            .await;
        assert_ne!(closed["status"], "open");
        let open = app
            .ok(
                "POST",
                &format!("/api/tasks/{id}/action"),
                Some(json!({"action":"reopen"})),
            )
            .await;
        assert_eq!(
            (open["status"].as_str(), open["done_at"].clone()),
            (Some("open"), Value::Null)
        );
    }
    // Reopening an open task is a no-op, and the task is editable again.
    let again = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"reopen"})),
        )
        .await;
    assert_eq!(again["status"], "open");
    app.ok(
        "PATCH",
        &format!("/api/tasks/{id}"),
        Some(json!({"title":"Rapport final"})),
    )
    .await;
}

#[tokio::test]
async fn monthly_task_keeps_the_31st_and_unsupported_rrule_is_flagged() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let t = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Loyer","due_at":"2027-01-31T09:00:00+01:00","recurrence":{"freq":"monthly"}})))
        .await;
    assert_eq!(t["recurrence"]["month_day"], 31);
    let mut id = t["id"].as_i64().unwrap();
    let mut dues = Vec::new();
    for _ in 0..3 {
        let done = app
            .ok(
                "POST",
                &format!("/api/tasks/{id}/action"),
                Some(json!({"action":"complete"})),
            )
            .await;
        id = done["next_task_id"].as_i64().unwrap();
        dues.push(
            app.ok("GET", &format!("/api/tasks/{id}"), None).await["due_at"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    assert_eq!(
        dues,
        [
            "2027-02-28T08:00:00Z",
            "2027-03-31T07:00:00Z",
            "2027-04-30T07:00:00Z"
        ]
    );

    sqlx::query(
        "INSERT INTO events (id, uid, title, start_at, rrule, reminder_minutes)
         VALUES (9, 'sync-9', 'Atelier', $1, 'FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=1', 10)",
    )
    .bind(Utc::now() + Duration::minutes(5))
    .execute(&app.state.pool)
    .await
    .unwrap();
    let list = app.ok("GET", "/api/events", None).await;
    let ev = list
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == 9)
        .unwrap()
        .clone();
    assert_eq!(
        (ev["rrule_supported"].as_bool(), ev["recurring"].as_bool()),
        (Some(false), Some(true))
    );
    let n = helvyx_ingest::reminders::enqueue_event_reminders(
        &app.state.pool,
        &app.state.notifier,
        "https://h.test",
        Utc::now(),
    )
    .await
    .unwrap();
    assert_eq!(n, 1, "the first date is certain, whatever the rule");
}

#[tokio::test]
async fn reopen_restores_source_management_only_when_the_item_exists() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'local', 'S', '{\"path\":\"/x\"}')").execute(pool).await.unwrap();
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, content_hash) VALUES (10, 1, 'e1', 'note', 'Item', 'h')")
        .execute(pool)
        .await
        .unwrap();
    // Source task, item present; source task without item; manual task.
    sqlx::query(
        "INSERT INTO tasks (id, item_id, title, status, origin, managed_by_source) VALUES
         (1, 10, 'Avec item', 'done', 'source', false),
         (2, NULL, 'Item supprimé', 'dismissed', 'source', false),
         (3, NULL, 'Manuelle', 'done', 'manual', false)",
    )
    .execute(pool)
    .await
    .unwrap();
    for id in [1, 2, 3] {
        let t = app
            .ok(
                "POST",
                &format!("/api/tasks/{id}/action"),
                Some(json!({"action":"reopen"})),
            )
            .await;
        assert_eq!(t["status"], "open");
    }
    let managed: Vec<(i64, bool)> =
        sqlx::query_as("SELECT id, managed_by_source FROM tasks ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(managed, vec![(1, true), (2, false), (3, false)]);
}

#[tokio::test]
async fn snooze_presets_via_api_and_ntfy_buttons() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let tz = app.state.notifier.timezone();
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Appeler","due_date":"2099-11-01"})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let original_due = app.ok("GET", &format!("/api/tasks/{id}"), None).await["due_at"].clone();
    let remind_of = |t: &Value| {
        chrono::DateTime::parse_from_rfc3339(t["remind_at"].as_str().unwrap())
            .unwrap()
            .with_timezone(&Utc)
    };

    // A snooze sets remind_at and never touches the due date.
    let before = Utc::now();
    let t = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"snooze","preset":"1h"})),
        )
        .await;
    assert!(
        (remind_of(&t) - before - Duration::hours(1))
            .num_seconds()
            .abs()
            <= 61,
        "{t}"
    );
    assert_eq!(
        (
            t["status"].as_str(),
            &t["due_at"],
            t["due_all_day"].as_bool()
        ),
        (Some("open"), &original_due, Some(true))
    );

    let t = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"snooze","preset":"monday"})),
        )
        .await;
    let remind = remind_of(&t).with_timezone(&tz);
    assert_eq!(
        (remind.format("%a %H:%M").to_string(), remind > Utc::now()),
        ("Mon 08:00".to_string(), true)
    );
    assert_eq!(t["due_at"], original_due);
    app.bad(
        "POST",
        &format!("/api/tasks/{id}/action"),
        json!({"action":"snooze","preset":"later"}),
    )
    .await;
    app.bad(
        "POST",
        &format!("/api/tasks/{id}/action"),
        json!({"action":"snooze"}),
    )
    .await;

    // ntfy "Demain 8h" button: same semantics.
    let token = helvyx_core::notifications::create_action_token(
        pool,
        id,
        helvyx_core::notifications::ACTION_SNOOZE_TOMORROW,
    )
    .await
    .unwrap();
    let r = app
        .raw(
            "POST",
            "/api/notifications/action",
            Some(json!({"token": token})),
            false,
        )
        .await;
    assert_eq!(r.status(), StatusCode::OK);
    let t = app.ok("GET", &format!("/api/tasks/{id}"), None).await;
    let remind = remind_of(&t).with_timezone(&tz);
    let tomorrow = (Utc::now().with_timezone(&tz) + Duration::days(1)).date_naive();
    assert_eq!(
        (remind.date_naive(), remind.format("%H:%M").to_string()),
        (tomorrow, "08:00".to_string())
    );
    assert_eq!(t["due_at"], original_due);
}

#[tokio::test]
async fn overdue_push_fires_again_after_a_same_day_due_date_change() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let notifier = &app.state.notifier;
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(
                json!({"title":"Rendre","due_at":(Utc::now() - Duration::minutes(5)).to_rfc3339()}),
            ),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        1
    );
    sqlx::query("UPDATE notifications SET status = 'sent'")
        .execute(pool)
        .await
        .unwrap();
    // The due time itself moves (a snooze never does that) and is past again.
    app.ok(
        "PATCH",
        &format!("/api/tasks/{id}"),
        Some(json!({"due_at":(Utc::now() - Duration::minutes(1)).to_rfc3339()})),
    )
    .await;
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn overdue_push_is_not_repeated_after_a_real_snooze() {
    // #78: a snooze keeps the due date, so no second "En retard" push; only the reminder.
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let notifier = &app.state.notifier;
    let due = (Utc::now() - Duration::minutes(5)).to_rfc3339();
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Rendre","due_at":due})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let before = app.ok("GET", &format!("/api/tasks/{id}"), None).await["due_at"].clone();
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        1
    );
    sqlx::query("UPDATE notifications SET status = 'sent'")
        .execute(pool)
        .await
        .unwrap();
    app.ok(
        "POST",
        &format!("/api/tasks/{id}/action"),
        Some(json!({"action":"snooze","preset":"1h"})),
    )
    .await;
    let t = app.ok("GET", &format!("/api/tasks/{id}"), None).await;
    assert_eq!(t["due_at"], before);
    assert_eq!(t["status"], "late");
    assert_eq!(
        helvyx_ingest::enqueue_due_reminders(pool, notifier, "https://h.test")
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn recurrence_from_completion_counts_from_the_completion_day() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let tz = app.state.notifier.timezone();
    let due = Utc::now() - Duration::days(10);
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Filtre","due_at":due.to_rfc3339(),"recurrence":{"freq":"daily","interval":3,"from":"completion"},"checklist":[{"text":"a","done":true}]})))
        .await["id"]
        .as_i64()
        .unwrap();
    let done = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    let next = app
        .ok(
            "GET",
            &format!("/api/tasks/{}", done["next_task_id"].as_i64().unwrap()),
            None,
        )
        .await;
    let next_due = chrono::DateTime::parse_from_rfc3339(next["due_at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&tz);
    let expected_day = (Utc::now().with_timezone(&tz) + Duration::days(3)).date_naive();
    assert_eq!(next_due.date_naive(), expected_day);
    assert_eq!(
        next_due.format("%H:%M").to_string(),
        due.with_timezone(&tz).format("%H:%M").to_string()
    );
    assert_eq!(
        (
            next["checklist_done"].as_i64(),
            next["recurrence"]["from"].as_str()
        ),
        (Some(0), Some("completion"))
    );
}

#[tokio::test]
async fn monthly_anchor_follows_due_changes_and_old_rows_are_backfilled() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Facture","due_at":"2027-01-31T09:00:00+01:00","recurrence":{"freq":"monthly"}})))
        .await["id"]
        .as_i64()
        .unwrap();
    // New due date without resending the rule: anchor moves to the 15th.
    let t = app
        .ok(
            "PATCH",
            &format!("/api/tasks/{id}"),
            Some(json!({"due_at":"2027-02-15T09:00:00+01:00"})),
        )
        .await;
    assert_eq!(t["recurrence"]["month_day"], 15);
    let done = app
        .ok(
            "POST",
            &format!("/api/tasks/{id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    let next = app
        .ok(
            "GET",
            &format!("/api/tasks/{}", done["next_task_id"].as_i64().unwrap()),
            None,
        )
        .await;
    assert_eq!(next["due_at"], "2027-03-15T08:00:00Z");

    // Row saved before month_day existed: backfilled from due_at on read.
    sqlx::query(
        "INSERT INTO tasks (id, title, due_at, recurrence, origin) VALUES
         (77, 'Ancienne', '2027-01-31T08:00:00Z', '{\"freq\":\"monthly\",\"interval\":1}', 'manual')",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    assert_eq!(
        app.ok("GET", "/api/tasks/77", None).await["recurrence"]["month_day"],
        31
    );
    let done = app
        .ok(
            "POST",
            "/api/tasks/77/action",
            Some(json!({"action":"complete"})),
        )
        .await;
    let feb_id = done["next_task_id"].as_i64().unwrap();
    let feb = app.ok("GET", &format!("/api/tasks/{feb_id}"), None).await;
    assert_eq!(feb["due_at"], "2027-02-28T08:00:00Z");
    let done = app
        .ok(
            "POST",
            &format!("/api/tasks/{feb_id}/action"),
            Some(json!({"action":"complete"})),
        )
        .await;
    let mar = app
        .ok(
            "GET",
            &format!("/api/tasks/{}", done["next_task_id"].as_i64().unwrap()),
            None,
        )
        .await;
    assert_eq!(
        mar["due_at"], "2027-03-31T07:00:00Z",
        "the 31st comes back after February"
    );
}

#[tokio::test]
async fn delete_for_good_only_accepts_items_in_the_trash_archive_or_done() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    sqlx::query(
        "INSERT INTO tasks (id, title, origin, status) VALUES
         (800, 'Active', 'manual', 'open'), (801, 'Trashed', 'manual', 'open'), (802, 'Done', 'manual', 'done')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE tasks SET trashed_at = '2026-12-01T00:00:00Z' WHERE id = 801")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO events (id, uid, title, start_at, end_at, manual) VALUES
         (810, 'manual-810', 'Active', '2026-12-01T08:00:00Z', '2026-12-01T09:00:00Z', true),
         (811, 'manual-811', 'Archived', '2026-12-01T08:00:00Z', '2026-12-01T09:00:00Z', true),
         (812, 'manual-812', 'Trashed', '2026-12-01T08:00:00Z', '2026-12-01T09:00:00Z', true)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE events SET archived = true WHERE id = 811")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE events SET trashed_at = '2026-12-01T00:00:00Z' WHERE id = 812")
        .execute(pool)
        .await
        .unwrap();

    // Items that are neither in the trash, archived nor done are refused and kept.
    assert_eq!(
        app.call("DELETE", "/api/trash/task/800", None).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        app.call("DELETE", "/api/trash/event/810", None).await.0,
        StatusCode::BAD_REQUEST
    );
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE id = 800")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM events WHERE id = 810")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);

    // Trashed, archived and done items can still go for good.
    app.ok("DELETE", "/api/trash/task/801", None).await;
    app.ok("DELETE", "/api/trash/task/802", None).await;
    app.ok("DELETE", "/api/trash/event/811", None).await;
    app.ok("DELETE", "/api/trash/event/812", None).await;
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM tasks WHERE id IN (801, 802)")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(gone, 0);

    // An active item works once it is trashed first.
    app.ok("DELETE", "/api/tasks/800", None).await;
    app.ok("DELETE", "/api/trash/task/800", None).await;
    assert_eq!(
        app.call("DELETE", "/api/trash/task/999", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn task_list_view_all_honours_recent_done() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO tasks (id, title, origin, status, done_at) VALUES
         (900, 'Ouverte', 'manual', 'open', NULL),
         (901, 'Finie il y a deux jours', 'manual', 'done', $1),
         (902, 'Finie à l’instant', 'manual', 'done', $2)",
    )
    .bind(now - Duration::days(2))
    .bind(now)
    .execute(&app.state.pool)
    .await
    .unwrap();

    let mut recent = ids(&app
        .ok("GET", "/api/tasks?view=all&recent_done=true", None)
        .await);
    recent.sort();
    assert_eq!(
        recent,
        vec![900, 902],
        "old done tasks stay in the Corbeille"
    );

    let mut everything = ids(&app.ok("GET", "/api/tasks?view=all", None).await);
    everything.sort();
    assert_eq!(
        everything,
        vec![900, 901, 902],
        "without recent_done nothing changes"
    );
}

#[tokio::test]
async fn health_lists_a_failing_source_first_and_needs_login() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    sqlx::query(
        "INSERT INTO sources (kind, name, config, last_status, last_error, last_sync_at)
         VALUES ('ics', 'Moodle', '{}', 'error', 'le flux ICS a répondu 404 Not Found', now())",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    let h = app.ok("GET", "/api/health", None).await;
    assert_eq!(h["status"], "problems");
    assert_eq!(h["problems"][0]["id"], "source:Moodle");
    assert_eq!(h["problems"][0]["level"], "error");
    assert_eq!(h["problems"][0]["title"], "Moodle");
    assert_eq!(
        h["problems"][0]["detail"],
        "The calendar was not found (HTTP 404)."
    );
    assert_eq!(
        h["problems"][0]["technical"],
        "le flux ICS a répondu 404 Not Found"
    );
    assert_eq!(h["facts"]["failed_sends"], 0);
    let r = app.raw("GET", "/api/health", None, false).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cleanup_delays_and_morning_hour_are_editable_with_bounds() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let d = app.ok("GET", "/api/defaults", None).await;
    assert_eq!(
        (
            d["trash_days"].clone(),
            d["done_task_days"].clone(),
            d["retired_task_days"].clone(),
            d["past_event_days"].clone()
        ),
        (json!(30), json!(1), json!(3), json!(2))
    );
    app.ok(
        "PUT",
        "/api/defaults",
        Some(json!({"trash_days": 45, "done_task_days": 7})),
    )
    .await;
    let d = app.ok("GET", "/api/defaults", None).await;
    assert_eq!(
        (d["trash_days"].clone(), d["done_task_days"].clone()),
        (json!(45), json!(7))
    );
    assert_eq!(
        d["defaults"]["trash_days"], 30,
        "config.toml default is still reported"
    );

    app.bad("PUT", "/api/defaults", json!({"past_event_days": 0}))
        .await;
    app.bad("PUT", "/api/defaults", json!({"trash_days": 366}))
        .await;
    app.bad("PUT", "/api/defaults", json!({"trash_days": "x"}))
        .await;
    app.bad("PUT", "/api/defaults", json!({"nope": 1})).await;
    // A refused request writes nothing.
    assert_eq!(app.ok("GET", "/api/defaults", None).await["trash_days"], 45);

    // null gives the value back to config.toml.
    app.ok("PUT", "/api/defaults", Some(json!({"trash_days": null})))
        .await;
    assert_eq!(app.ok("GET", "/api/defaults", None).await["trash_days"], 30);

    // The 07:00 reminder hour is one of the notification settings.
    app.ok(
        "PUT",
        "/api/notifications/settings",
        Some(json!({"morning_hour": 8})),
    )
    .await;
    assert_eq!(
        app.ok("GET", "/api/notifications/settings", None).await["settings"]["morning_hour"],
        8
    );
    app.bad(
        "PUT",
        "/api/notifications/settings",
        json!({"morning_hour": 24}),
    )
    .await;
}

#[tokio::test]
async fn retired_tasks_leave_the_lists_after_their_window_and_can_be_deleted_for_good() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    let days_ago = |d: i64| Utc::now() - Duration::days(d);
    sqlx::query(
        "INSERT INTO tasks (id, title, origin, status, dismissed_at) VALUES
         (950, 'Retirée hier', 'manual', 'dismissed', $1),
         (951, 'Retirée il y a 5 jours', 'manual', 'dismissed', $2),
         (952, 'Ouverte', 'manual', 'open', NULL),
         (953, 'Source retirée', 'source', 'dismissed', $3)",
    )
    .bind(days_ago(0))
    .bind(days_ago(5))
    .bind(days_ago(5))
    .execute(&pool)
    .await
    .unwrap();

    // Lists: retired one day or less stays; older ones only in the Corbeille.
    let mut listed = ids(&app
        .ok("GET", "/api/tasks?view=all&recent_done=true", None)
        .await);
    listed.sort();
    assert_eq!(listed, vec![950, 952]);
    let trash = app.ok("GET", "/api/trash", None).await;
    let retired: Vec<i64> = ids(&trash["dismissed"]);
    assert!(retired.contains(&951) && retired.contains(&953) && !retired.contains(&950));

    // The window is a setting (#54): 7 days keeps them visible.
    app.ok(
        "PUT",
        "/api/defaults",
        Some(json!({"retired_task_days": 7})),
    )
    .await;
    let mut listed = ids(&app
        .ok("GET", "/api/tasks?view=all&recent_done=true", None)
        .await);
    listed.sort();
    assert_eq!(listed, vec![950, 951, 952, 953]);
    app.ok(
        "PUT",
        "/api/defaults",
        Some(json!({"retired_task_days": null})),
    )
    .await;

    // Restore brings a retired task back as open.
    app.ok("POST", "/api/trash/task/951/restore", None).await;
    let status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = 951")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "open");
    sqlx::query("UPDATE tasks SET status = 'dismissed', dismissed_at = $1 WHERE id = 951")
        .bind(days_ago(5))
        .execute(&pool)
        .await
        .unwrap();

    // Delete for good: a manual row goes, a source row keeps a tombstone.
    app.ok("DELETE", "/api/trash/task/951", None).await;
    app.ok("DELETE", "/api/trash/task/953", None).await;
    let (manual,): (i64,) = sqlx::query_as("SELECT count(*) FROM tasks WHERE id = 951")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (tomb,): (bool,) = sqlx::query_as("SELECT purged FROM tasks WHERE id = 953")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((manual, tomb), (0, true));

    // An active task is not deletable for good (guard from #18).
    assert_eq!(
        app.call("DELETE", "/api/trash/task/952", None).await.0,
        StatusCode::BAD_REQUEST
    );

    // "Retirer" sets the retirement date.
    app.ok(
        "POST",
        "/api/tasks/952/action",
        Some(json!({"action": "dismiss"})),
    )
    .await;
    let (at,): (Option<Stamp>,) = sqlx::query_as("SELECT dismissed_at FROM tasks WHERE id = 952")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(at.is_some());
}

#[tokio::test]
async fn inbox_holds_only_unsorted_items_and_sorting_takes_them_out() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Cours', '{}'), (2, 'local', 'Dossier', '{}')")
        .execute(&pool)
        .await
        .unwrap();
    for (id, src, kind, status, title) in [
        (1, 1, "event", "new", "Cours de maths"),
        (2, 2, "document", "new", "Fiche.pdf"),
        (3, 1, "note", "new", "Note"),
        (4, 1, "task", "read", "Rendu TP"),
        (5, 1, "event", "archived", "Vieux cours"),
        (6, 2, "event", "new", "Salle B"),
    ] {
        sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, status) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(id)
            .bind(src)
            .bind(format!("e{id}"))
            .bind(kind)
            .bind(title)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
    }

    // Only new or read items of sortable kinds: documents and notes have their own views.
    let inbox = app.ok("GET", "/api/inbox", None).await;
    let mut listed = ids(&inbox["items"]);
    listed.sort();
    assert_eq!(listed, vec![1, 4, 6]);
    assert_eq!(inbox["counts"], json!({"new": 2, "total": 3}));
    assert_eq!(inbox["read_item_days"], 7);
    let sources = inbox["sources"].as_array().unwrap();
    let cours = sources.iter().find(|s| s["name"] == "Cours").unwrap();
    assert_eq!(
        (cours["count"].clone(), cours["new"].clone()),
        (json!(2), json!(1))
    );
    let only_dossier = app.ok("GET", "/api/inbox?source=2", None).await;
    assert_eq!(ids(&only_dossier["items"]), vec![6]);
    assert_eq!(app.ok("GET", "/api/dashboard", None).await["inbox"], 2);

    // Lu: still in the inbox, no longer counted as new.
    let r = app
        .ok(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [1], "action": "read"})),
        )
        .await;
    assert_eq!(r["count"], 1);
    assert_eq!(
        app.ok("GET", "/api/inbox", None).await["counts"],
        json!({"new": 1, "total": 3})
    );
    let (read_at,): (Option<Stamp>,) = sqlx::query_as("SELECT read_at FROM items WHERE id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(read_at.is_some());

    // Créer une tâche: a manual task linked to the item; the item is sorted.
    let r = app
        .ok(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [4], "action": "task"})),
        )
        .await;
    assert_eq!(r["count"], 1);
    let (item_id, origin, due): (i64, String, Option<Stamp>) =
        sqlx::query_as("SELECT item_id, origin, due_at FROM tasks WHERE item_id = 4")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((item_id, origin.as_str(), due), (4, "manual", None));

    // Planifier: same, with a due day.
    app.ok(
        "POST",
        "/api/inbox/action",
        Some(json!({"ids": [6], "action": "plan", "due_date": "2026-12-20"})),
    )
    .await;
    let (due_all_day,): (bool,) = sqlx::query_as("SELECT due_all_day FROM tasks WHERE item_id = 6")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(due_all_day);
    let (status,): (String,) = sqlx::query_as("SELECT status FROM items WHERE id = 6")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "sorted");

    // Archiver and Corbeille; the trashed item is listed in the Corbeille and restorable.
    app.ok(
        "POST",
        "/api/inbox/action",
        Some(json!({"ids": [1], "action": "archive"})),
    )
    .await;
    assert_eq!(app.ok("GET", "/api/inbox", None).await["items"], json!([]));
    app.ok(
        "POST",
        "/api/inbox/action",
        Some(json!({"ids": [5], "action": "restore"})),
    )
    .await;
    app.ok(
        "POST",
        "/api/inbox/action",
        Some(json!({"ids": [5], "action": "trash"})),
    )
    .await;
    let trash = app.ok("GET", "/api/trash", None).await;
    assert_eq!(ids(&trash["items"]), vec![5]);
    assert_eq!(app.ok("GET", "/api/dashboard", None).await["trash"], 1);
    app.ok("POST", "/api/trash/item/5/restore", None).await;
    assert_eq!(
        ids(&app.ok("GET", "/api/inbox", None).await["items"]),
        vec![5]
    );

    // Trash, then delete for good: tombstone, never listed again.
    app.ok(
        "POST",
        "/api/inbox/action",
        Some(json!({"ids": [5], "action": "trash"})),
    )
    .await;
    app.ok("DELETE", "/api/trash/item/5", None).await;
    let (status,): (String,) = sqlx::query_as("SELECT status FROM items WHERE id = 5")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "purged");
    assert_eq!(app.ok("GET", "/api/trash", None).await["items"], json!([]));

    // Documents and notes never enter the inbox, even when asked to sort them.
    let r = app
        .ok(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [2, 3], "action": "archive"})),
        )
        .await;
    assert_eq!(r["count"], 0);
    let r = app
        .ok(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [2, 3], "action": "trash"})),
        )
        .await;
    assert_eq!(r["count"], 0);
}

#[tokio::test]
async fn inbox_actions_are_validated() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": [], "action": "read"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": [1], "action": "supprimer"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": (1..=501).collect::<Vec<i64>>(), "action": "read"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": [1], "action": "plan"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": [1], "action": "plan", "due_date": "demain"}),
    )
    .await;
    app.bad(
        "POST",
        "/api/inbox/action",
        json!({"ids": [1], "action": "read", "due_date": "2026-12-20"}),
    )
    .await;
    // The read-after delay is a cleanup default (#54), 7 days, editable within 1-365.
    assert_eq!(
        app.ok("GET", "/api/defaults", None).await["read_item_days"],
        7
    );
    let r = app
        .ok("PUT", "/api/defaults", Some(json!({"read_item_days": 14})))
        .await;
    assert_eq!(r["read_item_days"], 14);
    app.bad("PUT", "/api/defaults", json!({"read_item_days": 0}))
        .await;
}

#[tokio::test]
async fn trashed_and_purged_items_leave_every_item_list_and_count() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Cours', '{}')")
        .execute(&pool)
        .await
        .unwrap();
    let soon = Utc::now() + Duration::days(1);
    let past = Utc::now() - Duration::days(1);
    for (id, status, due) in [(1, "new", soon), (2, "trashed", soon), (3, "purged", past)] {
        sqlx::query(
            "INSERT INTO items (id, source_id, external_id, kind, title, status, due_at)
             VALUES ($1, 1, $2, 'task', 'Devoir', $3, $4)",
        )
        .bind(id)
        .bind(format!("e{id}"))
        .bind(status)
        .bind(due)
        .execute(&pool)
        .await
        .unwrap();
    }

    let list = app.ok("GET", "/api/items", None).await;
    assert_eq!(ids(&list), vec![1]);

    let dash = app.ok("GET", "/api/dashboard", None).await;
    assert_eq!(ids(&dash["upcoming"]), vec![1]);
    assert_eq!(ids(&dash["recent"]), vec![1]);
    assert!(ids(&dash["overdue"]).is_empty());
    assert_eq!(dash["totals"]["items"], 1);
}

#[tokio::test]
async fn inbox_task_action_keeps_the_existing_task_and_restore_clears_the_decision() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Cours', '{}')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, status) VALUES (1, 1, 'e1', 'task', 'Rendu', 'new')")
        .execute(&pool)
        .await
        .unwrap();
    let (existing,): (i64,) = sqlx::query_as(
        "INSERT INTO tasks (item_id, title, managed_by_source, origin, position)
         VALUES (1, 'Déjà là', false, 'manual', 1) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // Turning the item into a task links the task that already exists: no second one.
    let done = app
        .ok(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [1], "action": "task"})),
        )
        .await;
    assert_eq!(done["tasks"], json!([existing]));
    let (tasks,): (i64,) = sqlx::query_as("SELECT count(*) FROM tasks WHERE item_id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tasks, 1);

    // An item decided, then trashed, comes back unsorted with no decision date.
    sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, status, decided_at, trashed_at) VALUES (2, 1, 'e2', 'event', 'Cours', 'trashed', '2026-12-01T08:00:00Z', '2026-12-02T08:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    app.ok("POST", "/api/trash/item/2/restore", None).await;
    let (status, decided): (String, Option<Stamp>) =
        sqlx::query_as("SELECT status, decided_at FROM items WHERE id = 2")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "new");
    assert_eq!(decided, None);
}

#[tokio::test]
async fn inbox_routes_need_a_session() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    assert_eq!(
        app.raw("GET", "/api/inbox", None, false).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.raw(
            "POST",
            "/api/inbox/action",
            Some(json!({"ids": [1], "action": "read"})),
            false
        )
        .await
        .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn source_item_count_leaves_out_trashed_and_purged_items() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    sqlx::query("INSERT INTO sources (id, kind, name, config) VALUES (1, 'ics', 'Cours', '{}')")
        .execute(&pool)
        .await
        .unwrap();
    for (id, status) in [(1, "new"), (2, "trashed"), (3, "purged"), (4, "archived")] {
        sqlx::query("INSERT INTO items (id, source_id, external_id, kind, title, status) VALUES ($1, 1, $2, 'task', 'x', $3)")
            .bind(id)
            .bind(format!("e{id}"))
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
    }
    let sources = app.ok("GET", "/api/sources", None).await;
    let cours = sources
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "Cours")
        .unwrap();
    // New and archived still belong to the source; trashed and purged do not count.
    assert_eq!(cours["items"], 2);
}

#[tokio::test]
async fn note_title_sort_ignores_accents_and_case() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    for title in ["Zèbre", "Étude", "alpha", "École"] {
        app.ok(
            "POST",
            "/api/notes",
            Some(json!({"title": title, "body_md": "x"})),
        )
        .await;
    }
    let list = app.ok("GET", "/api/notes?sort=title", None).await;
    let titles: Vec<&str> = list["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["alpha", "École", "Étude", "Zèbre"]);
}

#[tokio::test]
async fn note_body_limit_counts_characters() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // 200 000 accented letters: 400 000 bytes, but within the 200 000-character limit.
    let at_limit = "é".repeat(200_000);
    app.ok(
        "POST",
        "/api/notes",
        Some(json!({"title": "Limite", "body_md": at_limit})),
    )
    .await;
    app.bad(
        "POST",
        "/api/notes",
        json!({"title": "Trop", "body_md": "é".repeat(200_001)}),
    )
    .await;
}

#[tokio::test]
async fn settings_expose_every_cleanup_delay_the_version_and_the_morning_hour() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // « Agenda et tâches » edits each of these through /api/defaults, auto-saved.
    let defaults = app.ok("GET", "/api/defaults", None).await;
    for key in helvyx_core::cleanup::KEYS {
        assert!(defaults[key].is_i64(), "{key} missing from /api/defaults");
    }
    let saved = app
        .ok(
            "PUT",
            "/api/defaults",
            Some(json!({"past_event_days": 5, "trash_days": 60})),
        )
        .await;
    assert_eq!(
        (
            saved["past_event_days"].clone(),
            saved["trash_days"].clone()
        ),
        (json!(5), json!(60))
    );
    app.bad("PUT", "/api/defaults", json!({"done_task_days": 31}))
        .await;
    // The 07:00 reminder hour lives with the reminder settings.
    let r = app
        .ok(
            "PUT",
            "/api/notifications/settings",
            Some(json!({"morning_hour": 8})),
        )
        .await;
    assert_eq!(r["settings"]["morning_hour"], 8);
    // « À propos »: version of the binary; no update status file yet.
    let config = app.ok("GET", "/api/config", None).await;
    assert_eq!(config["version"], helvyx_core::app_version());
    assert!(config["update"].is_null());
}

#[tokio::test]
async fn calendar_feed_stays_closed_without_a_configured_token() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token.clear();
    let state = build_state(cfg).await.unwrap();
    let app = App {
        state: state.clone(),
        router: router(state),
        cookie: String::new(),
    };
    // Even an empty path segment cannot match an empty configured token.
    for uri in ["/cal//helvyx.ics", "/cal/x/helvyx.ics"] {
        let res = app.raw("GET", uri, None, false).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn sync_errors_come_back_in_plain_french_with_the_raw_text_as_detail() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = app.state.pool.clone();
    sqlx::query(
        r#"INSERT INTO sources (id, kind, name, config, last_status, last_error)
         VALUES (1, 'ics', 'Moodle', '{"url":"a"}', 'error', 'le flux ICS a répondu 404 Not Found'),
                (2, 'local', 'Cours', '{"path":"b"}', 'error', 'parsing local source config'),
                (3, 'ics', 'Ok', '{"url":"c"}', 'ok', NULL)"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let sources = app.ok("GET", "/api/sources", None).await;
    let by_name = |n: &str| {
        sources
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == n)
            .unwrap()
            .clone()
    };
    let moodle = by_name("Moodle");
    assert_eq!(moodle["last_error_info"]["code"], "http_not_found");
    assert_eq!(
        moodle["last_error_info"]["message"],
        "The calendar was not found (HTTP 404)."
    );
    assert_eq!(
        moodle["last_error_info"]["detail"],
        "le flux ICS a répondu 404 Not Found"
    );
    assert_eq!(
        moodle["last_error"], "le flux ICS a répondu 404 Not Found",
        "raw text kept for older clients"
    );
    assert_eq!(by_name("Cours")["last_error_info"]["code"], "config");
    assert!(by_name("Ok")["last_error_info"].is_null());

    // A feed URL with its token never reaches the detail.
    sqlx::query("UPDATE sources SET last_error = 'error sending request for url (https://m.ex.ch/x$1authtoken=SECRET): délai dépassé' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let sources = app.ok("GET", "/api/sources", None).await;
    let text = sources.to_string();
    assert!(!text.contains("SECRET"), "{text}");
    assert_eq!(
        by_name_of(&sources, "Moodle")["last_error_info"]["code"],
        "timeout"
    );

    // Statistics count the same sources, and never repeat the text of an error.
    let failing = sources.as_array().unwrap().iter();
    let failing = failing.filter(|s| s["last_status"] == "error").count();
    let stats = app.ok("GET", "/api/stats", None).await;
    assert_eq!(stats["sources"]["in_error"]["value"], failing);
    assert!(failing > 0 && !stats.to_string().contains("HTTP"));
}

fn by_name_of(list: &Value, name: &str) -> Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn health_report_accepts_refresh_flag() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let plain = app.ok("GET", "/api/health", None).await;
    let refreshed = app.ok("GET", "/api/health?refresh=1", None).await;
    assert!(plain["status"].is_string());
    assert_eq!(refreshed["status"], plain["status"]);
}

#[tokio::test]
async fn note_links_resolve_backlinks_and_mark_missing_names() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let cours = app
        .ok(
            "POST",
            "/api/notes",
            Some(json!({"title":"Cours Physique","body_md":"Ondes"})),
        )
        .await;
    let liste = app
        .ok(
            "POST",
            "/api/notes",
            Some(
                json!({"title":"Liste","body_md":"Voir [[cours physique|le cours]] et [[Absent]]"}),
            ),
        )
        .await;
    let cours_id = cours["id"].as_i64().unwrap();
    // Backlinks: the note that links to the course, found by its name (any case, alias or heading).
    let back = app
        .ok("GET", &format!("/api/notes/{cours_id}/backlinks"), None)
        .await;
    let titles: Vec<&str> = back["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, vec!["Liste"]);
    let none = app
        .ok(
            "GET",
            &format!("/api/notes/{}/backlinks", liste["id"]),
            None,
        )
        .await;
    assert!(none["notes"].as_array().unwrap().is_empty());
    // Resolution is case-insensitive; an unknown name resolves to nothing.
    let hit = app
        .ok("GET", "/api/links/resolve?name=COURS%20PHYSIQUE", None)
        .await;
    assert_eq!(hit["match"]["kind"], "note");
    assert_eq!(hit["match"]["id"], cours_id);
    let miss = app.ok("GET", "/api/links/resolve?name=Absent", None).await;
    assert!(miss["match"].is_null());
    // The preview marks only the link that does not resolve.
    let preview = app
        .ok(
            "POST",
            "/api/notes/render",
            Some(json!({"body_md":"[[Cours Physique]] [[Absent]]"})),
        )
        .await;
    let html = preview["html"].as_str().unwrap();
    assert_eq!(html.matches("is-missing").count(), 1, "{html}");
    assert!(
        html.contains("is-missing\" data-wikilink=\"Absent\""),
        "{html}"
    );
}

#[tokio::test]
async fn closing_or_moving_a_task_drops_its_snooze() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Rendre","due_date":"2099-11-01"})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let task = format!("/api/tasks/{id}");
    let action = format!("{task}/action");
    let snooze = json!({"action":"snooze","preset":"monday"});

    app.ok("POST", &action, Some(snooze.clone())).await;
    let t = app
        .ok("POST", &action, Some(json!({"action":"complete"})))
        .await;
    assert!(t["remind_at"].is_null(), "complete: {t}");

    // A row closed before this rule may still carry an old reminder.
    sqlx::query("UPDATE tasks SET remind_at = '2099-01-01T08:00:00Z' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    let t = app
        .ok("POST", &action, Some(json!({"action":"reopen"})))
        .await;
    assert!(t["remind_at"].is_null(), "reopen: {t}");

    // Only a new due date drops the snooze, not any other edit.
    app.ok("POST", &action, Some(snooze.clone())).await;
    let t = app.ok("PATCH", &task, Some(json!({"priority":2}))).await;
    assert!(t["remind_at"].is_string(), "priority: {t}");
    let t = app
        .ok("PATCH", &task, Some(json!({"due_date":"2099-11-02"})))
        .await;
    assert!(t["remind_at"].is_null(), "due date: {t}");

    app.ok("POST", &action, Some(snooze)).await;
    // Old ntfy "Reporter d'un jour" button.
    let token = helvyx_core::notifications::create_action_token(
        pool,
        id,
        helvyx_core::notifications::ACTION_POSTPONE,
    )
    .await
    .unwrap();
    app.ok(
        "POST",
        "/api/notifications/action",
        Some(json!({"token": token})),
    )
    .await;
    let t = app.ok("GET", &task, None).await;
    assert!(t["remind_at"].is_null(), "reschedule_to: {t}");
}

#[tokio::test]
async fn reschedule_to_an_exact_time_is_no_longer_all_day() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let t = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Rendre","due_date":"2099-11-01"})),
        )
        .await;
    assert_eq!(t["due_all_day"], true);
    let t = app
        .ok(
            "POST",
            &format!("/api/tasks/{}/action", t["id"]),
            Some(json!({"action":"reschedule","due_at":"2099-11-02T09:00:00Z"})),
        )
        .await;
    assert_eq!(t["due_all_day"], false);
}

/// Every action on every status, in and out of the trash, for a task overdue since 2020.
/// The rules live in `helvyx_core::task`; this checks that the API follows them.
#[tokio::test]
async fn task_actions_follow_the_state_diagram() {
    const INACTIVE: &str = "this task is no longer active";
    const TRASHED: &str = "this task is in the trash: restore it first";
    const NOT_EDITABLE: &str = "only active tasks can be edited";
    const NOT_TRASHED: &str = "only an item in the trash can be deleted permanently";
    const STATUSES: [&str; 4] = ["open", "late", "done", "dismissed"];

    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let future = (Utc::now() + Duration::days(2)).to_rfc3339();
    let action = |body: Value| ("POST", "/api/tasks/1/action", Some(body));
    // (request, outcome per status, outcome per status in the trash)
    let cases = [
        (
            action(json!({"action":"complete"})),
            ["done", "done", "done", INACTIVE],
            [TRASHED, TRASHED, "done", TRASHED],
        ),
        (
            action(json!({"action":"keep_overdue"})),
            ["late", "late", INACTIVE, INACTIVE],
            [TRASHED, "late", TRASHED, TRASHED],
        ),
        (
            action(json!({"action":"reschedule","due_at":future})),
            ["open", "open", INACTIVE, INACTIVE],
            [TRASHED; 4],
        ),
        (
            // The state is checked before the request body.
            action(json!({"action":"reschedule"})),
            [
                "choose a new due date",
                "choose a new due date",
                INACTIVE,
                INACTIVE,
            ],
            [TRASHED; 4],
        ),
        (
            action(json!({"action":"dismiss"})),
            ["dismissed", "dismissed", INACTIVE, "dismissed"],
            [TRASHED, TRASHED, TRASHED, "dismissed"],
        ),
        (
            action(json!({"action":"snooze","preset":"1h"})),
            ["late", "late", INACTIVE, INACTIVE],
            [TRASHED; 4],
        ),
        (
            action(json!({"action":"snooze"})),
            [
                "choose when to be reminded",
                "choose when to be reminded",
                INACTIVE,
                INACTIVE,
            ],
            [TRASHED; 4],
        ),
        (
            action(json!({"action":"cancel_reminder"})),
            ["open", "late", INACTIVE, INACTIVE],
            [TRASHED; 4],
        ),
        (
            action(json!({"action":"reopen"})),
            ["open", "late", "open", "open"],
            [TRASHED; 4],
        ),
        (
            ("PATCH", "/api/tasks/1", Some(json!({"due_at":future}))),
            ["open", "open", NOT_EDITABLE, NOT_EDITABLE],
            [TRASHED; 4],
        ),
        (
            ("PATCH", "/api/tasks/1", Some(json!({"title":"Autre"}))),
            ["open", "late", NOT_EDITABLE, NOT_EDITABLE],
            [TRASHED; 4],
        ),
        (("DELETE", "/api/tasks/1", None), STATUSES, STATUSES),
        (
            ("POST", "/api/trash/task/1/restore", None),
            ["open", "late", "done", "open"],
            ["open", "late", "done", "open"],
        ),
        (
            ("DELETE", "/api/trash/task/1", None),
            [NOT_TRASHED, NOT_TRASHED, "done", "dismissed"],
            ["dismissed", "dismissed", "done", "dismissed"],
        ),
    ];
    for ((method, uri, body), listed, trashed) in cases {
        for (in_trash, expected) in [(false, listed), (true, trashed)] {
            for (from, expected) in STATUSES.into_iter().zip(expected) {
                sqlx::query("DELETE FROM tasks")
                    .execute(pool)
                    .await
                    .unwrap();
                sqlx::query(
                    "INSERT INTO tasks (id, title, status, due_at, remind_at, done_at, dismissed_at, trashed_at, origin)
                     VALUES (1, 'T', $1, '2020-01-01T10:00:00Z', '2099-01-01T08:00:00Z',
                             CASE WHEN $1 = 'done' THEN '2020-01-02T10:00:00Z'::timestamptz END,
                             CASE WHEN $1 = 'dismissed' THEN '2020-01-02T10:00:00Z'::timestamptz END,
                             CASE WHEN $2 THEN '2020-01-03T10:00:00Z'::timestamptz END, 'source')",
                )
                .bind(from)
                .bind(in_trash)
                .execute(pool)
                .await
                .unwrap();
                let (code, answer) = app.call(method, uri, body.clone()).await;
                let (status,): (String,) = sqlx::query_as("SELECT status FROM tasks WHERE id = 1")
                    .fetch_one(pool)
                    .await
                    .unwrap();
                let context = format!("{method} {uri} {body:?} from {from}, trash: {in_trash}");
                if STATUSES.contains(&expected) {
                    assert!(code.is_success(), "{context}: {answer}");
                    assert_eq!(status, expected, "{context}");
                } else {
                    assert_eq!(code, StatusCode::BAD_REQUEST, "{context}");
                    assert_eq!(answer["error"], expected, "{context}");
                    assert_eq!(status, from, "a refused action changes nothing: {context}");
                }
            }
        }
    }
}

/// The texts of the refusals of `POST /api/tasks/{id}/action`, and which one comes first.
#[tokio::test]
async fn a_task_action_says_why_it_is_refused() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Rendre"})))
        .await["id"]
        .as_i64()
        .unwrap();
    let uri = format!("/api/tasks/{id}/action");
    const BAD_DATE: &str = "invalid date: use an ISO date with timezone";
    const BAD_PRESET: &str = "invalid reminder time (1h, evening, tomorrow, monday)";
    for (body, refusal) in [
        (json!({"action":"supprimer"}), "invalid task action"),
        (
            json!({"action":"reschedule","due_at":"2099-01-01"}),
            BAD_DATE,
        ),
        (
            json!({"action":"reschedule","due_at":"2020-01-01T08:00:00Z"}),
            "the new due date must be in the future",
        ),
        (json!({"action":"snooze","remind_at":"demain"}), BAD_DATE),
        (
            json!({"action":"snooze","remind_at":"2020-01-01T08:00:00Z"}),
            "the reminder must be in the future",
        ),
        // The preset wins over the time.
        (
            json!({"action":"snooze","preset":"2h","remind_at":"2099-01-01T08:00:00Z"}),
            BAD_PRESET,
        ),
        (
            json!({"action":"keep_overdue"}),
            "this task is not overdue yet",
        ),
    ] {
        assert_eq!(app.bad("POST", &uri, body.clone()).await, refusal, "{body}");
    }
    let (code, text) = app.call("POST", &uri, Some(json!("complete"))).await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        text,
        "Failed to deserialize the JSON body into the target type: invalid type: string \"complete\", expected struct TaskActionRequest at line 1 column 10"
    );
    // An unknown task comes before an unknown action.
    let (code, _) = app
        .call(
            "POST",
            "/api/tasks/999/action",
            Some(json!({"action":"supprimer"})),
        )
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    // Fractions of a second are dropped.
    let t = app
        .ok(
            "POST",
            &uri,
            Some(json!({"action":"reschedule","due_at":"2099-01-01T08:00:00.9+01:00"})),
        )
        .await;
    assert_eq!(t["due_at"], "2099-01-01T07:00:00Z");
}

/// The columns each action writes, and no other.
#[tokio::test]
async fn a_task_action_writes_only_its_columns() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    sqlx::raw_sql(
        "INSERT INTO sources (id, name, kind) VALUES (1, 'S', 'local');
         INSERT INTO items (id, source_id, external_id, title, content_hash) VALUES (1, 1, 'x', 'I', 'h')",
    )
    .execute(pool)
    .await
    .unwrap();
    let row = async || -> serde_json::Map<String, Value> {
        let (text,): (String,) =
            sqlx::query_as("SELECT to_jsonb(tasks)::text FROM tasks WHERE id = 1")
                .fetch_one(pool)
                .await
                .unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let due = json!({"action":"reschedule","due_at":"2099-01-01T08:00:00Z"});
    for (from, body, written) in [
        (
            "open",
            json!({"action":"complete"}),
            "done_at remind_at status updated_at",
        ),
        ("done", json!({"action":"complete"}), ""),
        ("open", json!({"action":"keep_overdue"}), "remind_at status"),
        ("late", json!({"action":"keep_overdue"}), ""),
        (
            "late",
            due,
            "due_all_day due_at due_date managed_by_source remind_at status",
        ),
        (
            "open",
            json!({"action":"dismiss"}),
            "dismissed_at remind_at status",
        ),
        ("dismissed", json!({"action":"dismiss"}), ""),
        (
            "open",
            json!({"action":"snooze","preset":"1h"}),
            "remind_at status",
        ),
        ("late", json!({"action":"cancel_reminder"}), "remind_at"),
        ("late", json!({"action":"reopen"}), ""),
    ] {
        sqlx::query("DELETE FROM tasks")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO tasks (id, item_id, title, status, due_at, due_all_day, remind_at, managed_by_source, origin, updated_at)
             VALUES (1, 1, 'T', $1, '2020-01-01', true, '2099-02-01', true, 'source', '2020-01-01')",
        )
        .bind(from)
        .execute(pool)
        .await
        .unwrap();
        let before = row().await;
        app.ok("POST", "/api/tasks/1/action", Some(body.clone()))
            .await;
        let after = row().await;
        let mut changed: Vec<&str> = after
            .iter()
            .filter(|(column, value)| before[*column] != **value)
            .map(|(column, _)| column.as_str())
            .collect();
        changed.sort_unstable();
        assert_eq!(changed.join(" "), written, "{body} from {from}");
    }
}

/// #104: an event may end the next day.
#[tokio::test]
async fn event_past_midnight_is_kept_listed_on_both_days_and_exported() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let starts = |list: Value| -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|e| e["occurrence_start"].as_str().unwrap()[..16].to_string())
            .collect()
    };
    let day = |d: u32| {
        format!(
            "/api/events?from=2026-12-{d:02}T00:00:00%2B01:00&to=2026-12-{:02}T00:00:00%2B01:00",
            d + 1
        )
    };
    let night = app.ok("POST", "/api/events", Some(json!({"title":"Nuit","start_at":"2026-12-15T23:30:00+01:00","end_at":"2026-12-16T00:30:00+01:00"}))).await;
    assert_eq!(night["end_at"], "2026-12-15T23:30:00Z");
    for d in [15, 16] {
        assert_eq!(
            starts(app.ok("GET", &day(d), None).await),
            ["2026-12-15T22:30"],
            "day {d}"
        );
    }
    assert!(starts(app.ok("GET", &day(17), None).await).is_empty());

    // Refused on create and on edit, also when only the start moves past the end.
    let path = format!("/api/events/{}", night["id"]);
    let early = json!({"title":"x","start_at":"2026-12-15T23:30:00+01:00","end_at":"2026-12-15T00:30:00+01:00"});
    app.bad("POST", "/api/events", early).await;
    app.bad(
        "PATCH",
        &path,
        json!({"end_at":"2026-12-15T00:30:00+01:00"}),
    )
    .await;
    app.bad(
        "PATCH",
        &path,
        json!({"start_at":"2026-12-16T01:00:00+01:00"}),
    )
    .await;
    let edited = app
        .ok(
            "PATCH",
            &path,
            Some(json!({"end_at":"2026-12-16T01:15:00+01:00"})),
        )
        .await;
    assert_eq!(edited["end_at"], "2026-12-16T00:15:00Z");

    // Repeating: the tail of the day before and the day's own occurrence.
    let series = app.ok("POST", "/api/events", Some(json!({"title":"Garde","start_at":"2026-12-20T23:30:00+01:00","end_at":"2026-12-21T00:30:00+01:00","rrule":"FREQ=DAILY;COUNT=3"}))).await;
    let both = app.ok("GET", &day(22), None).await;
    assert_eq!(both[0]["occurrence_end"], "2026-12-21T23:30:00Z", "{both}");
    assert_eq!(starts(both), ["2026-12-21T22:30", "2026-12-22T22:30"]);
    assert_eq!(
        starts(app.ok("GET", &day(23), None).await),
        ["2026-12-22T22:30"]
    );
    let path = format!("/api/events/{}", series["id"]);
    app.bad(
        "PATCH",
        &path,
        json!({"end_at":"2026-12-20T00:30:00+01:00"}),
    )
    .await;
    app.ok(
        "PATCH",
        &path,
        Some(json!({"end_at":"2026-12-21T02:00:00+01:00"})),
    )
    .await;
    let edited = app.ok("GET", &day(23), None).await;
    assert_eq!(
        edited[0]["occurrence_end"], "2026-12-23T01:00:00Z",
        "{edited}"
    );

    let feed = app
        .raw("GET", "/cal/test-calendar-token/helvyx.ics", None, false)
        .await;
    let ics = to_bytes(feed.into_body(), usize::MAX).await.unwrap();
    let ics = String::from_utf8(ics.to_vec())
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        ics.contains("DTSTART:20261215T223000Z\nDTEND:20261216T001500Z"),
        "{ics}"
    );
    assert!(
        ics.contains(
            "DTSTART;TZID=Europe/Zurich:20261220T233000\nDTEND;TZID=Europe/Zurich:20261221T020000"
        ),
        "{ics}"
    );
}

#[tokio::test]
async fn like_wildcards_are_plain_text_in_the_task_search() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    for title in [
        "100% prêt",
        "50％ fait",
        "a_b",
        "c＿d",
        "e\\f",
        "g＼h",
        "rien",
    ] {
        app.ok("POST", "/api/tasks", Some(json!({ "title": title })))
            .await;
    }
    // Folding makes the full-width character and the ordinary one the same text.
    for (typed, found) in [
        ("%", ["100% prêt", "50％ fait"]),
        ("％", ["100% prêt", "50％ fait"]),
        ("_", ["a_b", "c＿d"]),
        ("＿", ["a_b", "c＿d"]),
        ("\\", ["e\\f", "g＼h"]),
        ("＼", ["e\\f", "g＼h"]),
    ] {
        let q: String = typed.bytes().map(|b| format!("%{b:02X}")).collect();
        let list = app
            .ok("GET", &format!("/api/tasks?status=all&q={q}"), None)
            .await;
        let mut titles: Vec<&str> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["title"].as_str().unwrap())
            .collect();
        titles.sort_unstable();
        assert_eq!(titles, found, "{typed}");
    }
}

#[tokio::test]
async fn search_puts_the_best_match_first() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let titles = async |path: &str| -> Vec<String> {
        let body = app.ok("GET", path, None).await;
        let rows = body["notes"].as_array().or(body.as_array()).unwrap();
        rows.iter()
            .map(|row| row["title"].as_str().unwrap().to_string())
            .collect()
    };

    // The newest note only repeats the word in its text.
    sqlx::raw_sql(
        r#"INSERT INTO notes (title, tags, body_md, updated_at) VALUES
               ('Réseaux', '[]', 'cours', '2026-12-01T00:00Z'),
               ('Étiquette', '["réseau"]', '', '2026-12-02T00:00Z'),
               ('Texte', '[]', repeat('le réseau et la suite ', 60), '2026-12-03T00:00Z'),
               ('Autre', '[]', 'rien', '2026-12-04T00:00Z');"#,
    )
    .execute(pool)
    .await
    .unwrap();
    let ranked = ["Réseaux", "Étiquette", "Texte"];
    assert_eq!(titles("/api/notes?q=reseau").await, ranked);
    // A sort asked for wins over the rank.
    assert_eq!(
        titles("/api/notes?q=reseau&sort=updated").await,
        ["Texte", "Étiquette", "Réseaux"]
    );
    assert_eq!(
        titles("/api/notes?q=reseau&sort=title").await,
        ["Étiquette", "Réseaux", "Texte"]
    );
    // The default sort of the settings is for the list, not for a search.
    app.ok(
        "PUT",
        "/api/notes/settings",
        Some(json!({"sort": "title", "template": ""})),
    )
    .await;
    assert_eq!(titles("/api/notes?q=reseau").await, ranked);
    sqlx::query("UPDATE notes SET pinned = true WHERE title = 'Texte'")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(titles("/api/notes?q=reseau").await[0], "Texte");

    // Tasks: title, then text, then a part of a word. Words in any order.
    sqlx::raw_sql(
        "INSERT INTO tasks (title, description, due_at) VALUES
             ('Rééchéancier', NULL, '2026-12-01T00:00Z'),
             ('Dossier', 'avant l''échéance', '2026-12-02T00:00Z'),
             ('Échéance du projet', NULL, '2026-12-03T00:00Z'),
             ('Courses', 'pain', '2026-12-04T00:00Z');",
    )
    .execute(pool)
    .await
    .unwrap();
    for q in ["echeanc", "ech"] {
        assert_eq!(
            titles(&format!("/api/tasks?q={q}")).await,
            ["Échéance du projet", "Dossier", "Rééchéancier"],
            "{q}"
        );
    }
    assert_eq!(
        titles("/api/tasks?q=projets%20echeance").await,
        ["Échéance du projet"]
    );
    assert_eq!(
        titles("/api/tasks?q=ech&sort=due").await,
        ["Rééchéancier", "Dossier", "Échéance du projet"]
    );

    // Documents: a whole word before a part of one, then the newest.
    sqlx::raw_sql(
        "INSERT INTO documents (title, path, sha256, created_at) VALUES
             ('Échéances_2025.pdf', 'p', 'a', '2026-12-01T00:00Z'),
             ('Échéances_2026.pdf', 'p', 'b', '2026-12-02T00:00Z'),
             ('Rééchéancier.pdf', 'p', 'c', '2026-12-03T00:00Z');",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        titles("/api/documents?q=ech").await,
        [
            "Échéances_2026.pdf",
            "Échéances_2025.pdf",
            "Rééchéancier.pdf"
        ]
    );
    assert_eq!(
        titles("/api/documents?q=2025%20echeance").await,
        ["Échéances_2025.pdf"]
    );
    // With a sign, the text is searched as written.
    assert_eq!(
        titles("/api/documents?q=ech%C3%A9ances_2025").await,
        ["Échéances_2025.pdf"]
    );
    assert!(titles("/api/documents?q=2025_ech").await.is_empty());
    // Such a search has no rank: the usual order stays, even when a row also has the whole words.
    sqlx::raw_sql(
        "INSERT INTO documents (title, path, sha256, created_at) VALUES
             ('Bilan2026.pdf', 'p', 'd', '2026-12-04T00:00Z');
         INSERT INTO tasks (title, due_at) VALUES
             ('Remise2100%', '2026-12-05T00:00Z'), ('100% fini', '2026-12-06T00:00Z');",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        titles("/api/documents?q=2026.pdf").await,
        ["Bilan2026.pdf", "Échéances_2026.pdf"]
    );
    assert_eq!(
        titles("/api/tasks?q=100%25").await,
        ["Remise2100%", "100% fini"]
    );
    // The stored vector stays in the database.
    for path in ["/api/documents", "/api/tasks"] {
        assert!(app.ok("GET", path, None).await[0].get("search").is_none());
    }
}

/// `é` is one character, or `e` and U+0301 (file names and text from macOS).
#[tokio::test]
async fn both_forms_of_an_accent_give_the_same_search() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // Each kind of row in both forms. The usual order of tasks and documents is not the one of the ranks.
    sqlx::raw_sql(
        r"INSERT INTO tasks (title, description, due_at) VALUES
              ('Rééchéancier', NULL, '2026-12-01T00:00Z'),
              ('Dossier', E'avant l''e\u0301che\u0301ance', '2026-12-02T00:00Z'),
              (E'E\u0301che\u0301ance du projet', NULL, '2026-12-03T00:00Z'),
              ('Courses', 'pain', '2026-12-04T00:00Z');
          INSERT INTO documents (title, path, sha256, created_at) VALUES
              (E'E\u0301che\u0301ances.pdf', 'p', 'a', '2026-12-01T00:00Z'),
              ('Échéances 2.pdf', 'p', 'b', '2026-12-02T00:00Z'),
              ('Rééchéancier.pdf', 'p', 'c', '2026-12-03T00:00Z');
          INSERT INTO notes (title, updated_at) VALUES
              (E'E\u0301che\u0301ance', '2026-12-01T00:00Z'), ('Échéance 2', '2026-12-02T00:00Z'),
              ('Courses', '2026-12-03T00:00Z');
          INSERT INTO items (external_id, title, fetched_at) VALUES
              ('a', E'E\u0301che\u0301ance', '2026-12-01T00:00Z'), ('b', 'Échéance 2', '2026-12-02T00:00Z'),
              ('c', 'Courses', '2026-12-03T00:00Z');",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    for (path, found) in [
        (
            "/api/tasks",
            &[
                "E\u{301}che\u{301}ance du projet",
                "Dossier",
                "Rééchéancier",
            ][..],
        ),
        (
            "/api/documents",
            &[
                "Échéances 2.pdf",
                "E\u{301}che\u{301}ances.pdf",
                "Rééchéancier.pdf",
            ],
        ),
        ("/api/notes", &["Échéance 2", "E\u{301}che\u{301}ance"]),
        ("/api/items", &["Échéance 2", "E\u{301}che\u{301}ance"]),
    ] {
        for typed in ["%C3%A9ch%C3%A9anc", "e%CC%81che%CC%81anc"] {
            let body = app.ok("GET", &format!("{path}?q={typed}"), None).await;
            let rows = body["notes"].as_array().or(body.as_array()).unwrap();
            let titles: Vec<&str> = rows.iter().map(|r| r["title"].as_str().unwrap()).collect();
            assert_eq!(titles, found, "{path} {typed}");
        }
    }
}

#[tokio::test]
async fn documents_are_found_by_their_text_after_the_titles() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    // The item has the text of its file. `week-3.md` changed once: two rows, the second is the file as it is now.
    sqlx::raw_sql(
        "INSERT INTO items (id, external_id, kind, title, body_md) VALUES
             (1, 'week-3.md', 'document', 'week-3.md', 'La photosynthèse des plantes.'),
             (2, 'photosynthese.md', 'document', 'photosynthese.md', 'La photosynthèse.');
         INSERT INTO documents (id, item_id, title, path, sha256, created_at) VALUES
             (1, 1, 'week-3.md', 'p', 'a', '2026-12-04T00:00Z'),
             (2, 1, 'week-3.md', 'p', 'b', '2026-12-05T00:00Z'),
             (3, 2, 'photosynthese.md', 'p', 'c', '2026-12-01T00:00Z'),
             (4, NULL, 'Biophotosynthese.pdf', 'p', 'd', '2026-12-02T00:00Z'),
             (5, NULL, 'Autre.pdf', 'p', 'e', '2026-12-03T00:00Z');",
    )
    .execute(&app.state.pool)
    .await
    .unwrap();
    for (query, found) in [
        // The title, a part of the title, then the text, although it is the newest.
        ("q=photosynthese", vec![(3, false), (4, false), (2, true)]),
        (
            "q=photosynthe%CC%80se",
            vec![(3, false), (4, false), (2, true)],
        ),
        ("q=photosynthese&limit=1&offset=2", vec![(2, true)]),
        ("q=plantes", vec![(2, true)]),
        // A word of the title and a word of the text.
        ("q=week%20plantes", vec![(2, true)]),
        // With a sign, the text as written, in the title and in the file.
        ("q=plantes.", vec![(2, true)]),
        ("q=week", vec![(2, false), (1, false)]),
        (
            "",
            vec![(2, false), (1, false), (5, false), (4, false), (3, false)],
        ),
    ] {
        let list = app
            .ok("GET", &format!("/api/documents?{query}"), None)
            .await;
        let rows: Vec<(i64, bool)> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|d| (d["id"].as_i64().unwrap(), d["in_text"] == true))
            .collect();
        assert_eq!(rows, found, "{query}");
    }
}

/// A snooze or a new due date, and the removal of the waiting pushes, are saved together: nothing reads
/// one without the other.
#[tokio::test]
async fn a_new_reminder_or_due_date_is_saved_with_the_removal_of_the_waiting_push() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let id = app
        .ok("POST", "/api/tasks", Some(json!({"title":"Devoir"})))
        .await["id"]
        .as_i64()
        .unwrap();
    for (method, path, body) in [
        ("POST", "action", json!({"action":"snooze","preset":"1h"})),
        (
            "POST",
            "action",
            json!({"action":"reschedule","due_at":"2099-01-01T08:00:00Z"}),
        ),
        ("PATCH", "", json!({"due_at":"2099-02-01T08:00:00Z"})),
        ("POST", "action", json!({"action":"cancel_reminder"})),
        ("POST", "action", json!({"action":"keep_overdue"})),
    ] {
        sqlx::query(
            "INSERT INTO notifications (task_id, title, dedupe_key) VALUES ($1, 'Ancien', 'task:' || $1 || ':remind:x')",
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
        // Late, with a reminder at a date no request asks for.
        sqlx::query(
            "UPDATE tasks SET status = 'open', due_at = '2020-01-01', remind_at = '2020-01-02'",
        )
        .execute(pool)
        .await
        .unwrap();
        let uri = format!("/api/tasks/{id}/{path}");
        // The request waits for the push held here: its change of the task must not be saved yet.
        helvyx_core::testdb::save_twice_during(
            pool,
            "SELECT 1 FROM notifications FOR UPDATE",
            "DO $$ BEGIN
                 IF EXISTS (SELECT 1 FROM tasks WHERE due_at <> '2020-01-01' OR remind_at IS DISTINCT FROM '2020-01-02') THEN
                     RAISE EXCEPTION 'the task is saved before its waiting push is removed';
                 END IF;
             END $$",
            app.ok(method, uri.trim_end_matches('/'), Some(body)),
        )
        .await;
        let left: i64 =
            sqlx::query_scalar("SELECT count(*) FROM notifications WHERE status = 'pending'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(left, 0);
    }
}

/// The title or the description edited in the page while a push waits: only the new words are queued.
#[tokio::test]
async fn an_edit_of_a_task_reaches_its_waiting_push() {
    let temp = TestDir::new();
    let app = App::new(&temp).await;
    let pool = &app.state.pool;
    let due = (Utc::now() + Duration::minutes(20)).to_rfc3339();
    let id = app
        .ok(
            "POST",
            "/api/tasks",
            Some(json!({"title":"Ancien","description":"Avant","due_at":due})),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let mut settings = app.state.notifier.settings();
    let now = app.state.notifier.local_now().time();
    settings.quiet_start = (now - Duration::minutes(5)).format("%H:%M").to_string();
    settings.quiet_end = (now + Duration::minutes(10)).format("%H:%M").to_string();
    settings.digest_enabled = false; // one more push when the tests run in its hours, in the morning
    app.state.notifier.apply_settings(&settings);
    let queued = async || -> Vec<String> {
        helvyx_ingest::run_cycle(pool, &app.state.notifier, "https://h.test")
            .await
            .unwrap();
        sqlx::query_scalar(
            "SELECT title || ' ' || body FROM notifications WHERE status = 'pending'",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let count = queued().await.len();
    assert!(count > 0);
    for (patch, new) in [
        (json!({"title":"Nouveau"}), "Nouveau"),
        (json!({"description":"Maintenant"}), "Maintenant"),
    ] {
        app.ok("PATCH", &format!("/api/tasks/{id}"), Some(patch))
            .await;
        let texts = queued().await;
        assert_eq!(texts.len(), count);
        assert!(texts.iter().all(|t| t.contains(new)), "{texts:?}");
    }
}
