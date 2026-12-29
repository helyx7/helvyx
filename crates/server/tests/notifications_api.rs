use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use helvyx_core::stamp::Stamp;
use helvyx_core::{auth, config::Config, notifications};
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
            std::env::temp_dir().join(format!("helvyx-notif-api-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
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
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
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

async fn setup(temp: &TestDir) -> (AppState, axum::Router, String) {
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
    let app = router(state.clone());
    let login = send(
        &app,
        "POST",
        "/api/login",
        None,
        Some(json!({"username":"u","password":"test-password-123"})),
    )
    .await;
    let cookie = login.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    (state, app, cookie)
}

#[tokio::test]
async fn notification_routes_require_login() {
    let temp = TestDir::new();
    let (_state, app, _cookie) = setup(&temp).await;
    for (m, uri) in [
        ("GET", "/api/notifications"),
        ("POST", "/api/notifications/test"),
        ("GET", "/api/notifications/settings"),
        ("PUT", "/api/notifications/settings"),
    ] {
        assert_eq!(
            send(&app, m, uri, None, Some(json!({}))).await.status(),
            StatusCode::UNAUTHORIZED,
            "{m} {uri}"
        );
    }
}

#[tokio::test]
async fn settings_are_validated_saved_and_survive_a_restart() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;

    let got = json_of(
        send(
            &app,
            "GET",
            "/api/notifications/settings",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(got["settings"]["lead_days"], json!([7, 3, 1]));
    assert_eq!(got["status"]["ntfy_configured"], false);
    assert_eq!(got["status"]["timezone"], "Europe/Zurich");

    let bad = send(
        &app,
        "PUT",
        "/api/notifications/settings",
        Some(&cookie),
        Some(json!({"digest_time":"9h"})),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let unknown = send(
        &app,
        "PUT",
        "/api/notifications/settings",
        Some(&cookie),
        Some(json!({"ntfy_token":"x"})),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

    let ok = send(
        &app,
        "PUT",
        "/api/notifications/settings",
        Some(&cookie),
        Some(json!({"digest_time":"06:45","lead_days":[2,1],"quiet_start":"23:00"})),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let saved = json_of(ok).await;
    assert_eq!(saved["settings"]["digest_time"], "06:45");
    assert_eq!(saved["settings"]["lead_days"], json!([2, 1]));

    // New process on the same data dir and database: settings come back.
    let (state2, _app2, _c) = {
        let mut cfg = Config::default();
        cfg.paths.data_dir = temp.0.join("data");
        cfg.database.url = state.cfg.database.url.clone();
        let s = build_state(cfg).await.unwrap();
        let a = router(s.clone());
        (s, a, ())
    };
    assert_eq!(state2.notifier.settings().digest_time, "06:45");
    assert_eq!(state2.notifier.settings().quiet_start, "23:00");
}

#[tokio::test]
async fn test_send_without_channel_fails_and_is_in_history() {
    let temp = TestDir::new();
    let (_state, app, cookie) = setup(&temp).await;
    let r = send(&app, "POST", "/api/notifications/test", Some(&cookie), None).await;
    assert_eq!(r.status(), StatusCode::BAD_GATEWAY);
    assert!(
        json_of(r).await["error"]
            .as_str()
            .unwrap()
            .starts_with("send failed")
    );

    let history = json_of(
        send(
            &app,
            "GET",
            "/api/notifications?status=failed",
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(history[0]["kind"], "test");
    assert_eq!(history[0]["status"], "failed");
    assert!(history[0]["tags"].is_array());
    let bad = send(
        &app,
        "GET",
        "/api/notifications?status=nope",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn action_token_completes_or_postpones_once_without_login() {
    let temp = TestDir::new();
    let (state, app, _cookie) = setup(&temp).await;
    let (a,): (i64,) = sqlx::query_as(
        "INSERT INTO tasks (title, due_at, status) VALUES ('A', '2020-01-01T10:00:00Z', 'open') RETURNING id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let (b,): (i64,) = sqlx::query_as(
        "INSERT INTO tasks (title, due_at, status) VALUES ('B', '2020-01-01T10:00:00Z', 'open') RETURNING id",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO notifications (task_id, title, status, dedupe_key) VALUES ($1, 'r', 'pending', $2)")
        .bind(a)
        .bind(format!("task:{a}:x:1"))
        .execute(&state.pool)
        .await
        .unwrap();

    let done = notifications::create_action_token(&state.pool, a, notifications::ACTION_COMPLETE)
        .await
        .unwrap();
    let r = send(
        &app,
        "POST",
        "/api/notifications/action",
        None,
        Some(json!({"token": done})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(json_of(r).await["message"], "Done: A");
    let (status,): (String,) = sqlx::query_as("SELECT status FROM tasks WHERE id = $1")
        .bind(a)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(status, "done");
    let (pending,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM notifications WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(pending, 0);

    let replay = send(
        &app,
        "POST",
        "/api/notifications/action",
        None,
        Some(json!({"token": done})),
    )
    .await;
    assert_eq!(replay.status(), StatusCode::FORBIDDEN);
    let garbage = send(
        &app,
        "POST",
        "/api/notifications/action",
        None,
        Some(json!({"token": "x"})),
    )
    .await;
    assert_eq!(garbage.status(), StatusCode::FORBIDDEN);

    let later = notifications::create_action_token(&state.pool, b, notifications::ACTION_POSTPONE)
        .await
        .unwrap();
    let r = send(
        &app,
        "POST",
        "/api/notifications/action",
        None,
        Some(json!({"token": later})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let (due, managed): (Stamp, bool) =
        sqlx::query_as("SELECT due_at, managed_by_source FROM tasks WHERE id = $1")
            .bind(b)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    // Same local wall time (11:00 in Zurich) whatever the DST offset today.
    let local = chrono::DateTime::parse_from_rfc3339(&due)
        .unwrap()
        .with_timezone(&chrono_tz::Europe::Zurich);
    assert_eq!(local.format("%H:%M").to_string(), "11:00");
    assert!(chrono::DateTime::parse_from_rfc3339(&due).unwrap() > chrono::Utc::now());
    assert!(!managed);

    // No immediate "Demain : B" push right after the user postponed it.
    let created =
        helvyx_ingest::enqueue_due_reminders(&state.pool, &state.notifier, "https://h.test")
            .await
            .unwrap();
    assert_eq!(created, 0);
}

#[tokio::test]
async fn public_action_route_is_rate_limited() {
    let temp = TestDir::new();
    let (_state, app, _cookie) = setup(&temp).await;
    for i in 0..30 {
        let r = send(
            &app,
            "POST",
            "/api/notifications/action",
            None,
            Some(json!({"token": "x"})),
        )
        .await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "request {i}");
    }
    let r = send(
        &app,
        "POST",
        "/api/notifications/action",
        None,
        Some(json!({"token": "x"})),
    )
    .await;
    assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn startup_marks_interrupted_sends_failed() {
    let temp = TestDir::new();
    let (state, _app, _cookie) = setup(&temp).await;
    sqlx::query(
        "INSERT INTO notifications (title, status, attempts) VALUES ('coupé', 'sending', 1)",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let url = state.cfg.database.url.clone();
    drop(state);

    // Restart on the same data dir.
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = url;
    let restarted = build_state(cfg).await.unwrap();
    let (status, error): (String, Option<String>) =
        sqlx::query_as("SELECT status, error FROM notifications WHERE title = 'coupé'")
            .fetch_one(&restarted.pool)
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(error.as_deref(), Some("interrompu avant envoi"));
}

/// How many pushes a fake ntfy gets in some cycles, when the user does `act` while it holds the first one.
/// It answers `status` to all; a failed push is due again at once.
async fn pushes_when(state: &AppState, cycles: usize, status: u16, act: impl AsyncFn()) -> usize {
    let (arrived, mut arrivals) = tokio::sync::mpsc::unbounded_channel();
    let ntfy = axum::Router::new().fallback(move || {
        let arrived = arrived.clone();
        async move {
            let (answer, held) = tokio::sync::oneshot::channel::<()>();
            arrived.send(answer).unwrap();
            held.await.unwrap();
            StatusCode::from_u16(status).unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let notifier = helvyx_notify::Notifier::with_timezone(
        helvyx_core::config::NotificationsConfig {
            desktop: false,
            ntfy_url: format!("http://{}", listener.local_addr().unwrap()),
            ntfy_topic: "helvyx-test".into(),
            quiet_start: String::new(),
            quiet_end: String::new(),
            digest_time: String::new(),
            ..Default::default()
        },
        "Europe/Zurich",
    );
    let server = tokio::spawn(async move { axum::serve(listener, ntfy).await });
    let mut pushes = 0;
    let worker = async {
        for _ in 0..cycles {
            helvyx_ingest::run_cycle(&state.pool, &notifier, "https://h.test")
                .await
                .unwrap();
            sqlx::query("UPDATE notifications SET scheduled_at = NULL")
                .execute(&state.pool)
                .await
                .unwrap();
        }
    };
    let user = async {
        while let Some(answer) = arrivals.recv().await {
            pushes += 1;
            if pushes == 1 {
                act().await;
            }
            answer.send(()).unwrap();
        }
    };
    tokio::select! { () = worker => {}, () = user => {} }
    server.abort();
    pushes
}

/// What the user does while a push of the task is being sent also stops that push: if the send
/// fails, it is not tried again (#198).
#[tokio::test]
async fn a_push_that_fails_while_the_user_acts_is_not_sent_again() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let action = |body: Value| ("POST", "/action", Some(body));
    for (ntfy_status, saved, (method, path, body)) in [
        (
            500,
            Some("skipped"),
            action(json!({"action":"snooze","preset":"1h"})),
        ),
        (
            500,
            Some("skipped"),
            action(json!({"action":"cancel_reminder"})),
        ),
        (
            500,
            None,
            action(json!({"action":"reschedule","due_at":"2099-01-01T08:00:00Z"})),
        ),
        (500, None, action(json!({"action":"complete"}))),
        (500, None, action(json!({"action":"dismiss"}))),
        (
            500,
            None,
            ("PATCH", "", Some(json!({"due_at":"2099-02-01T08:00:00Z"}))),
        ),
        (500, None, ("DELETE", "", None)),
        // The phone got it: the history says so.
        (
            200,
            Some("sent"),
            action(json!({"action":"snooze","preset":"1h"})),
        ),
    ] {
        let case = format!("{method} {body:?}, ntfy {ntfy_status}");
        // Late, so the only push is the reminder asked for.
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO tasks (title, due_at, status, remind_at)
             VALUES ('Devoir', '2020-01-01', 'late', '2020-01-02') RETURNING id",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();

        let uri = format!("/api/tasks/{id}{path}");
        let pushes = pushes_when(&state, 2, ntfy_status, async || {
            let done = send(&app, method, &uri, Some(&cookie), body.clone()).await;
            assert_eq!(done.status(), StatusCode::OK);
        })
        .await;
        assert_eq!(pushes, 1, "{case}");
        let left: Option<(String,)> =
            sqlx::query_as("SELECT status FROM notifications WHERE task_id = $1")
                .bind(id)
                .fetch_optional(&state.pool)
                .await
                .unwrap();
        assert_eq!(left.as_ref().map(|l| l.0.as_str()), saved, "{case}");
    }
}

/// The dispatcher takes or gives back a push at the very moment of a snooze: the snooze waits for it,
/// then stops the push whichever way it went.
#[tokio::test]
async fn a_snooze_stops_a_push_that_changes_hands_at_the_same_moment() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let (id,): (i64,) = sqlx::query_as("INSERT INTO tasks (title) VALUES ('Devoir') RETURNING id")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    for (before, after, left) in [
        ("pending", "sending", Some("skipped")),
        // Given back after a failed send: it was tried, so it is over too.
        ("sending", "pending", Some("skipped")),
    ] {
        sqlx::query("DELETE FROM notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO notifications (task_id, title, status, dedupe_key, attempts)
             VALUES ($1, 'r', $2, 'task:' || $1 || ':remind:x', 1)",
        )
        .bind(id)
        .bind(before)
        .execute(&state.pool)
        .await
        .unwrap();
        let uri = format!("/api/tasks/{id}/action");
        let done = helvyx_core::testdb::save_during(
            &state.pool,
            &format!("UPDATE notifications SET status = '{after}'"),
            send(
                &app,
                "POST",
                &uri,
                Some(&cookie),
                Some(json!({"action":"snooze","preset":"1h"})),
            ),
        )
        .await;
        assert_eq!(done.status(), StatusCode::OK);
        let status: Option<(String,)> = sqlx::query_as("SELECT status FROM notifications")
            .fetch_optional(&state.pool)
            .await
            .unwrap();
        assert_eq!(
            status.as_ref().map(|s| s.0.as_str()),
            left,
            "{before} to {after}"
        );
    }
}

/// The same for an event. Its push may still be wanted after an edit: the next cycle then writes a new one.
#[tokio::test]
async fn an_event_push_that_fails_while_the_user_acts_follows_the_event() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let patch = |body: Value| Some(("PATCH", Some(body)));
    for (ntfy_status, request, pushes, saved) in [
        (500, patch(json!({"reminders":[]})), 1, None),
        (500, Some(("DELETE", None)), 1, None),
        // « Ignorer » on another push of this occurrence.
        (500, None, 1, None),
        (500, patch(json!({"note":"Salle 2"})), 2, Some("pending")),
        // The phone got it: once is enough.
        (200, patch(json!({"note":"Salle 2"})), 1, Some("sent")),
    ] {
        let case = format!("{request:?}, ntfy {ntfy_status}");
        sqlx::raw_sql("DELETE FROM events; DELETE FROM notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        let (id, start): (i64, chrono::DateTime<chrono::Utc>) = sqlx::query_as(
            "INSERT INTO events (uid, title, start_at) VALUES ('e', 'Cours', now() + interval '20 minutes')
             RETURNING id, start_at",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        let got = pushes_when(&state, 2, ntfy_status, async || match &request {
            Some((method, body)) => {
                let uri = format!("/api/events/{id}");
                let done = send(&app, method, &uri, Some(&cookie), body.clone()).await;
                assert_eq!(done.status(), StatusCode::OK);
            }
            None => helvyx_ingest::reminders::ignore_event_occurrence(&state.pool, id, start)
                .await
                .unwrap(),
        })
        .await;
        assert_eq!(got, pushes, "{case}");
        let left: Option<(String,)> = sqlx::query_as("SELECT status FROM notifications")
            .fetch_optional(&state.pool)
            .await
            .unwrap();
        assert_eq!(left.as_ref().map(|l| l.0.as_str()), saved, "{case}");
    }
}

/// An open task due at 12:00 UTC in some days, so with an automatic push now, and that day.
async fn open_task_due_in(state: &AppState, days: i64) -> (i64, String) {
    let day = (chrono::Utc::now().with_timezone(&chrono_tz::Europe::Zurich)
        + chrono::Duration::days(days))
    .date_naive()
    .to_string();
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO tasks (title, due_at) VALUES ('Devoir', $1::text::timestamptz) RETURNING id",
    )
    .bind(format!("{day}T12:00:00Z"))
    .fetch_one(&state.pool)
    .await
    .unwrap();
    (id, day)
}

/// The user moves the date, takes it back, and then snoozes, all while one push is being sent and fails. The snooze is the
/// last word: that push is over. Found by a model checker, not by reading (#198).
#[tokio::test]
async fn a_snooze_after_a_change_taken_back_still_stops_the_push() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    for last in [
        json!({"action":"snooze","preset":"1h"}),
        json!({"action":"cancel_reminder"}),
    ] {
        sqlx::raw_sql("DELETE FROM tasks; DELETE FROM notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        let (id, day) = open_task_due_in(&state, 1).await;
        let task = format!("/api/tasks/{id}");
        let pushes = pushes_when(&state, 3, 500, async || {
            for due in ["2099-02-01T08:00:00Z", &format!("{day}T12:00:00Z")] {
                let body = Some(json!({"due_at": due}));
                let done = send(&app, "PATCH", &task, Some(&cookie), body).await;
                assert_eq!(done.status(), StatusCode::OK);
            }
            let uri = format!("{task}/action");
            let done = send(&app, "POST", &uri, Some(&cookie), Some(last.clone())).await;
            assert_eq!(done.status(), StatusCode::OK);
        })
        .await;
        assert_eq!(pushes, 1, "{last}");
        let left: Vec<(String,)> = sqlx::query_as("SELECT status FROM notifications")
            .fetch_all(&state.pool)
            .await
            .unwrap();
        assert_eq!(left, [("skipped".to_string(),)], "{last}");
    }
}

/// The key of a push says the day, not the hour, and an « Annuler » gives the same task back: whatever
/// the user changes while the push fails, the task is announced as long as it is still wanted.
#[tokio::test]
async fn a_push_still_wanted_after_a_change_is_sent_again() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let moved = |day: &str, hour: &str| {
        let due = format!("{day}T{hour}:00:00Z");
        ("PATCH", "", json!({"due_at": due}))
    };
    let action = |body: Value| ("POST", "/action", body);
    let (_, day) = open_task_due_in(&state, 3).await;
    let snooze = || action(json!({"action":"snooze","preset":"1h"}));
    for requests in [
        vec![moved(&day, "13")],
        vec![moved(&day, "13"), moved(&day, "12")],
        vec![moved(&day, "12")],
        vec![
            action(json!({"action":"complete"})),
            action(json!({"action":"reopen"})),
        ],
        // The last word wins over a snooze.
        vec![snooze(), moved(&day, "13")],
    ] {
        sqlx::raw_sql("DELETE FROM tasks; DELETE FROM notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        let (id, _) = open_task_due_in(&state, 3).await;
        let pushes = pushes_when(&state, 2, 500, async || {
            for (method, path, body) in &requests {
                let uri = format!("/api/tasks/{id}{path}");
                let done = send(&app, method, &uri, Some(&cookie), Some(body.clone())).await;
                assert_eq!(done.status(), StatusCode::OK);
            }
        })
        .await;
        assert_eq!(pushes, 2, "{requests:?}");
    }
}

/// A push that has failed once waits for its next try. A snooze or a cancel ends it, on an open task too:
/// the next cycle must not write the same one again. A new date does.
#[tokio::test]
async fn a_snooze_or_a_cancel_ends_a_failed_push_of_an_open_task() {
    let temp = TestDir::new();
    let (state, app, cookie) = setup(&temp).await;
    let snooze = json!({"action":"snooze","preset":"1h"});
    let cancel = json!({"action":"cancel_reminder"});
    for steps in [
        vec![Some(&snooze), Some(&cancel)],
        vec![Some(&cancel)],
        // The button of an older push.
        vec![None],
    ] {
        sqlx::raw_sql("DELETE FROM tasks; DELETE FROM notifications")
            .execute(&state.pool)
            .await
            .unwrap();
        let (id, day) = open_task_due_in(&state, 1).await;
        assert_eq!(pushes_when(&state, 1, 500, async || {}).await, 1);
        for step in &steps {
            let (uri, body) = match step {
                Some(body) => (format!("/api/tasks/{id}/action"), (*body).clone()),
                None => {
                    let button = notifications::ACTION_SNOOZE_HOUR;
                    let token = notifications::create_action_token(&state.pool, id, button)
                        .await
                        .unwrap();
                    ("/api/notifications/action".into(), json!({"token": token}))
                }
            };
            let done = send(&app, "POST", &uri, Some(&cookie), Some(body)).await;
            assert_eq!(done.status(), StatusCode::OK);
            assert_eq!(
                pushes_when(&state, 2, 200, async || {}).await,
                0,
                "{step:?}"
            );
        }
        let uri = format!("/api/tasks/{id}");
        let moved = json!({"due_at": format!("{day}T13:00:00Z")});
        let done = send(&app, "PATCH", &uri, Some(&cookie), Some(moved)).await;
        assert_eq!(done.status(), StatusCode::OK);
        assert_eq!(
            pushes_when(&state, 2, 200, async || {}).await,
            1,
            "{steps:?}"
        );
    }
}
