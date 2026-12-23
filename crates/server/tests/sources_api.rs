use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);
const SECRET_URL: &str =
    "https://moodle.example.ch/calendar/export_execute.php?userid=7&authtoken=TOPSECRET123";

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("helvyx-sources-api-{}-{n}", std::process::id()));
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

async fn text_of(r: Response<Body>) -> String {
    String::from_utf8(to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap()
}

async fn json_of(r: Response<Body>) -> Value {
    serde_json::from_str(&text_of(r).await).unwrap()
}

/// App with one allowed root `<tmp>/vault` containing `cours/note.md`.
async fn setup(temp: &TestDir) -> (axum::Router, String, PathBuf) {
    let root = temp.0.join("vault");
    std::fs::create_dir_all(root.join("cours")).unwrap();
    std::fs::write(root.join("cours/note.md"), "# Révision\nChapitre 3").unwrap();
    std::fs::create_dir_all(temp.0.join("ailleurs")).unwrap();

    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token = "test-calendar-token".into();
    cfg.sources.local_roots = vec![root.clone()];
    let state = build_state(cfg).await.unwrap();
    auth::create_user(&state.pool, "u", "test-password-123")
        .await
        .unwrap();
    let app = router(state);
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
    (app, cookie, root)
}

#[tokio::test]
async fn source_routes_require_login() {
    let temp = TestDir::new();
    let (app, _cookie, _root) = setup(&temp).await;
    for (m, uri) in [
        ("GET", "/api/sources"),
        ("POST", "/api/sources"),
        ("GET", "/api/sources/folders"),
        ("POST", "/api/sources/test"),
        ("PATCH", "/api/sources/1"),
        ("DELETE", "/api/sources/1"),
        ("POST", "/api/sources/1/sync"),
        ("POST", "/api/sources/1/replace"),
        ("POST", "/api/sources/discover"),
        ("POST", "/api/sync"),
    ] {
        let r = send(&app, m, uri, None, Some(json!({}))).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{m} {uri}");
    }
}

#[tokio::test]
async fn ics_url_is_validated_and_never_returned() {
    let temp = TestDir::new();
    let (app, cookie, _root) = setup(&temp).await;

    let http = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(json!({"kind":"ics","name":"Moodle","url":"http://moodle.example.ch/x.ics"})),
    )
    .await;
    assert_eq!(http.status(), StatusCode::BAD_REQUEST);
    assert!(
        json_of(http).await["error"]
            .as_str()
            .unwrap()
            .contains("https://")
    );

    let created = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(
            json!({"kind":"ics","name":"Moodle","url":SECRET_URL,"category":"École","sync":false}),
        ),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let text = text_of(created).await;
    assert!(!text.contains("TOPSECRET123"), "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["source"]["location"], "moodle.example.ch/…");
    assert_eq!(v["source"]["kind_label"], "Calendrier ICS");
    assert_eq!(v["source"]["category"], "École");

    let dup = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(json!({"kind":"ics","name":"Encore","url":SECRET_URL,"sync":false})),
    )
    .await;
    assert_eq!(dup.status(), StatusCode::CONFLICT);

    for uri in [
        "/api/sources",
        "/api/dashboard",
        "/api/readiness",
        "/api/items",
    ] {
        let body = text_of(send(&app, "GET", uri, Some(&cookie), None).await).await;
        assert!(!body.contains("TOPSECRET123"), "{uri} leaked the feed URL");
    }

    let unknown = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(json!({"kind":"graph","name":"X"})),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn local_folder_must_be_inside_allowed_roots_and_syncs() {
    let temp = TestDir::new();
    let (app, cookie, root) = setup(&temp).await;

    let folders =
        json_of(send(&app, "GET", "/api/sources/folders", Some(&cookie), None).await).await;
    assert_eq!(folders["configured"], true);
    assert!(
        folders["folders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"].as_str().unwrap().ends_with("/vault/cours"))
    );

    let outside = temp.0.join("ailleurs");
    for path in [
        outside.display().to_string(),
        format!("{}/../ailleurs", root.display()),
        "/etc".into(),
    ] {
        let r = send(
            &app,
            "POST",
            "/api/sources",
            Some(&cookie),
            Some(json!({"kind":"local","name":"X","path":path})),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{path}");
    }

    let r = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(
            json!({"kind":"local","name":"Cours","path":root.join("cours").display().to_string()}),
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::CREATED);
    let v = json_of(r).await;
    assert_eq!(v["sync"]["status"], "ok", "{v}");
    assert_eq!(v["sync"]["new"], 1, "{v}");
    assert_eq!(v["source"]["items"], 1);
    let id = v["source"]["id"].as_i64().unwrap();

    // Second sync is idempotent (invariant 4).
    let again = json_of(
        send(
            &app,
            "POST",
            &format!("/api/sources/{id}/sync"),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(again["sync"]["new"], 0);
    assert_eq!(again["sync"]["skipped"], 1);

    let r = send(&app, "POST", "/api/sync", Some(&cookie), None).await;
    let st = r.status();
    let all = json_of(r).await;
    assert_eq!(all["status"], "done", "HTTP {st}: {all}");
    assert_eq!(all["totals"]["skipped"], 1, "HTTP {st}: {all}");

    let off = send(
        &app,
        "PATCH",
        &format!("/api/sources/{id}"),
        Some(&cookie),
        Some(json!({"enabled":false,"category":"École"})),
    )
    .await;
    assert_eq!(off.status(), StatusCode::OK);
    let off = json_of(off).await;
    assert_eq!(
        (off["enabled"].clone(), off["category"].clone()),
        (json!(false), json!("École"))
    );
    let r = send(&app, "POST", "/api/sync", Some(&cookie), None).await;
    let st = r.status();
    let all = json_of(r).await;
    assert_eq!(all["sources"], 0, "HTTP {st}: {all}");
}

#[tokio::test]
async fn delete_removes_source_and_its_items() {
    let temp = TestDir::new();
    let (app, cookie, root) = setup(&temp).await;
    let v = json_of(
        send(
            &app,
            "POST",
            "/api/sources",
            Some(&cookie),
            Some(json!({"kind":"local","name":"Cours","path":root.display().to_string()})),
        )
        .await,
    )
    .await;
    let id = v["source"]["id"].as_i64().unwrap();

    let del = send(
        &app,
        "DELETE",
        &format!("/api/sources/{id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(del.status(), StatusCode::OK);
    let del = json_of(del).await;
    assert_eq!(del["items_removed"], 1);

    let items = json_of(send(&app, "GET", "/api/items", Some(&cookie), None).await).await;
    let count = items
        .as_array()
        .map(|a| a.len())
        .or_else(|| items["items"].as_array().map(|a| a.len()));
    assert_eq!(count, Some(0));
    let again = send(
        &app,
        "DELETE",
        &format!("/api/sources/{id}"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    let list = json_of(send(&app, "GET", "/api/sources", Some(&cookie), None).await).await;
    assert_eq!(list, json!([]));
}

/// Fake feed server answering every connection with `reply` (raw HTTP).
fn fake_feed(reply: String) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            // Only the request head is read (the body is not drained; all
            // callers send GETs). Answering after one read can reset the
            // connection while the client is still sending.
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .ok();
            let mut head = Vec::new();
            let mut buf = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
            }
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    format!("127.0.0.1:{}", addr.port())
}

#[tokio::test]
async fn failing_feeds_never_leak_the_token() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.notifications.desktop = false;
    cfg.notifications.ntfy_topic.clear();
    cfg.calendar.token = "test-calendar-token".into();
    // Local fake servers need private targets; https is enforced at add time,
    // so rows are inserted directly like an older build would have.
    cfg.sources.allow_private_ics = true;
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

    let err500 = fake_feed(
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .into(),
    );
    let target =
        fake_feed("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into());
    let target_port = target.split(':').nth(1).unwrap().to_string();
    // Redirect to another host name (localhost ≠ 127.0.0.1), token in the Location.
    let redirect = fake_feed(format!(
        "HTTP/1.1 302 Found\r\nLocation: http://localhost:{target_port}/cal.ics?authtoken=TOPSECRET123\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    ));
    let feeds = [
        (
            "Erreur 500",
            format!("http://{err500}/cal.ics?authtoken=TOPSECRET123"),
            "500",
        ),
        (
            "Injoignable",
            "http://127.0.0.1:1/cal.ics?authtoken=TOPSECRET123".to_string(),
            "injoignable",
        ),
        (
            "Redirigé",
            format!("http://{redirect}/cal.ics?authtoken=TOPSECRET123"),
            "autre site",
        ),
    ];
    for (name, url, expect) in feeds {
        let (id,): (i64,) = sqlx::query_as(
            "INSERT INTO sources (kind, name, config) VALUES ('ics', $1, $2) RETURNING id",
        )
        .bind(name)
        .bind(json!({ "url": url }).to_string())
        .fetch_one(&state.pool)
        .await
        .unwrap();
        let r = send(
            &app,
            "POST",
            &format!("/api/sources/{id}/sync"),
            Some(&cookie),
            None,
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let text = text_of(r).await;
        assert!(
            !text.contains("TOPSECRET123"),
            "sync response leaked: {text}"
        );
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["sync"]["status"], "error", "{name}: {text}");
        assert!(
            v["sync"]["error"].as_str().unwrap().contains(expect),
            "{name}: {text}"
        );
        assert_eq!(v["source"]["last_status"], "error");
    }

    let all = text_of(send(&app, "POST", "/api/sync", Some(&cookie), None).await).await;
    assert!(!all.contains("TOPSECRET123"), "{all}");
    for uri in ["/api/sources", "/api/dashboard"] {
        let body = text_of(send(&app, "GET", uri, Some(&cookie), None).await).await;
        assert!(!body.contains("TOPSECRET123"), "{uri} leaked: {body}");
    }
    // Also never stored in clear in the run history.
    let (leaks,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM sync_runs WHERE error LIKE '%TOPSECRET123%'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(leaks, 0);
}

#[tokio::test]
async fn private_feed_addresses_are_refused_by_default() {
    let temp = TestDir::new();
    let (app, cookie, _root) = setup(&temp).await;
    for url in [
        "https://127.0.0.1/cal.ics",
        "https://10.0.0.51/cal.ics",
        "https://nas.local/cal.ics",
        "webcal://localhost/cal.ics",
    ] {
        let r = send(
            &app,
            "POST",
            "/api/sources",
            Some(&cookie),
            Some(json!({"kind":"ics","name":"X","url":url,"sync":false})),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{url}");
        assert!(
            json_of(r).await["error"]
                .as_str()
                .unwrap()
                .contains("allow_private_ics")
        );
    }
}

#[tokio::test]
async fn calendar_colour_takes_only_a_palette_hue_or_null() {
    let temp = TestDir::new();
    let (app, cookie, root) = setup(&temp).await;
    let created = json_of(
        send(&app, "POST", "/api/sources", Some(&cookie),
            Some(json!({"kind":"local","name":"Cours","path":root.join("cours").display().to_string()}))).await,
    )
    .await;
    let id = created["source"]["id"].as_i64().unwrap();
    assert!(created["source"]["color"].is_null());

    for bad in [json!(100), json!(0), json!("red"), json!("205")] {
        let r = send(
            &app,
            "PATCH",
            &format!("/api/sources/{id}"),
            Some(&cookie),
            Some(json!({"color": bad})),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad}");
    }

    let set = send(
        &app,
        "PATCH",
        &format!("/api/sources/{id}"),
        Some(&cookie),
        Some(json!({"color": 205})),
    )
    .await;
    assert_eq!(set.status(), StatusCode::OK);
    assert_eq!(json_of(set).await["color"], 205);
    let list = json_of(send(&app, "GET", "/api/sources", Some(&cookie), None).await).await;
    assert_eq!(list[0]["color"], 205);

    let auto = send(
        &app,
        "PATCH",
        &format!("/api/sources/{id}"),
        Some(&cookie),
        Some(json!({"color": null})),
    )
    .await;
    assert_eq!(auto.status(), StatusCode::OK);
    assert!(json_of(auto).await["color"].is_null());
}

#[tokio::test]
async fn unreadable_events_are_a_readiness_warning_not_an_error() {
    let temp = TestDir::new();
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
    let pool = state.pool.clone();
    let app = router(state);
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
    sqlx::query("INSERT INTO sources (id, kind, name, config, last_status, last_error) VALUES (1, 'ics', 'Moodle', '{}', 'ok', NULL)")
        .execute(&pool)
        .await
        .unwrap();

    let warning = |report: &Value| {
        report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "sources_unreadable")
            .cloned()
    };
    let before = json_of(send(&app, "GET", "/api/readiness", Some(&cookie), None).await).await;
    assert!(warning(&before).is_none());

    // What the sync writes for a feed with unreadable events: status ok, the count in unreadable_note.
    sqlx::query("UPDATE sources SET unreadable_note = '2 événement(s) illisible(s) dans le flux' WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    let after = json_of(send(&app, "GET", "/api/readiness", Some(&cookie), None).await).await;
    let check = warning(&after).expect("unreadable check");
    assert_eq!(check["status"], "warn");
    assert_eq!(
        check["detail"],
        "Moodle : 2 événement(s) illisible(s) dans le flux"
    );
}

#[tokio::test]
async fn source_test_validates_and_stores_nothing() {
    let temp = TestDir::new();
    let (app, cookie, root) = setup(&temp).await;
    let test = |body: Value| send(&app, "POST", "/api/sources/test", Some(&cookie), Some(body));

    for bad in [
        json!({"kind":"graph","config":{}}),
        json!({"kind":"ics"}),
        json!({"kind":"ics","config":{"url":"http://a.example.ch/x.ics"}}),
        json!({"kind":"rss","config":{"url":"https://10.0.0.51/feed"}}),
        json!({"kind":"caldav","config":{"url":"https://a.example.ch/cal/"}}),
        json!({"kind":"webdav","config":{"url":"https://u:TOPSECRET123@a.example.ch/","username":"u","password":"TOPSECRET123"}}),
        json!({"kind":"webdav","config":{"url":"https://a.example.ch/","username":"u","password":["TOPSECRET123"]}}),
        json!({"kind":"local","config":{"path":"/etc"}}),
    ] {
        let r = test(bad.clone()).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad}");
        let text = text_of(r).await;
        assert!(!text.contains("TOPSECRET123"), "{text}");
    }

    let good = json_of(
        test(json!({"kind":"local","config":{"path":root.join("cours").display().to_string()}}))
            .await,
    )
    .await;
    assert_eq!(good["ok"], true, "{good}");
    assert_eq!(good["count"], 1);
    assert_eq!(good["sample_titles"], json!(["note.md"]));
    assert!(good["latency_ms"].is_u64());
    let list = json_of(send(&app, "GET", "/api/sources", Some(&cookie), None).await).await;
    assert_eq!(list, json!([]));
    let docs = json_of(send(&app, "GET", "/api/documents", Some(&cookie), None).await).await;
    assert_eq!(docs, json!([]));
}

#[tokio::test]
async fn source_test_reports_a_failure_in_french_without_secrets() {
    let temp = TestDir::new();
    let mut cfg = Config::default();
    cfg.paths.data_dir = temp.0.join("data");
    cfg.database.url = helvyx_core::testdb::url().await;
    cfg.sources.allow_private_ics = true;
    // https to a closed local port: a real connection failure, without Internet.
    for kind in ["ics", "rss", "caldav", "webdav"] {
        let input = serde_json::from_value(json!({
            "url": "https://127.0.0.1:1/TOPSECRET123/", "username": "alice", "password": "PASS456",
        }))
        .unwrap();
        let report = helvyx_ingest::manage::test_source(&cfg, kind, &input)
            .await
            .unwrap();
        assert!(!report.ok);
        assert!(
            report.message.starts_with("Impossible de joindre"),
            "{report:?}"
        );
        let text = serde_json::to_string(&report).unwrap();
        for secret in ["TOPSECRET123", "alice", "PASS456"] {
            assert!(!text.contains(secret), "{kind}: {text}");
        }
    }
}

#[tokio::test]
async fn dav_source_is_added_without_returning_its_login() {
    let temp = TestDir::new();
    let (app, cookie, _root) = setup(&temp).await;
    let r = send(
        &app,
        "POST",
        "/api/sources",
        Some(&cookie),
        Some(
            json!({"kind":"webdav","name":"Cloud","url":"https://cloud.example.ch/dav/notes",
            "username":"alice","password":"PASS456","sync":false}),
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::CREATED);
    let created = text_of(r).await;
    let list = text_of(send(&app, "GET", "/api/sources", Some(&cookie), None).await).await;
    for text in [created, list] {
        assert!(text.contains("cloud.example.ch/…"), "{text}");
        assert!(
            !text.contains("PASS456") && !text.contains("alice"),
            "{text}"
        );
    }
}

#[tokio::test]
async fn replace_refuses_private_addresses_and_never_echoes_the_secret() {
    let temp = TestDir::new();
    let (app, cookie, _root) = setup(&temp).await;
    let body = json!({"kind":"ics","name":"Moodle","url":SECRET_URL,"sync":false});
    let v = json_of(send(&app, "POST", "/api/sources", Some(&cookie), Some(body)).await).await;
    let id = v["source"]["id"].as_i64().unwrap();
    let uri = format!("/api/sources/{id}/replace");
    for (uri, body, status) in [
        (
            uri.as_str(),
            json!({"url":"https://10.0.0.5/x.ics?t=TOPSECRET456"}),
            400,
        ),
        (
            &uri,
            json!({"url":"http://moodle.example.ch/x.ics?t=TOPSECRET456"}),
            400,
        ),
        (&uri, json!({}), 400),
        (
            &uri,
            json!({"url":"https://a.ch/x.ics","secret":"TOPSECRET456"}), // verify-pr: ignore
            400,
        ),
        ("/api/sources/9999/replace", json!({"url":SECRET_URL}), 404),
    ] {
        let r = send(&app, "POST", uri, Some(&cookie), Some(body)).await;
        assert_eq!(r.status().as_u16(), status);
        let text = text_of(r).await;
        assert!(!text.contains("TOPSECRET"), "{text}");
    }
    let list = json_of(send(&app, "GET", "/api/sources", Some(&cookie), None).await).await;
    assert_eq!(list[0]["location"], "moodle.example.ch/…");
}

#[tokio::test]
async fn discovery_checks_the_address_and_never_echoes_the_password() {
    let temp = TestDir::new();
    let (app, cookie, _root) = setup(&temp).await;
    for url in [
        "http://127.0.0.1:9/",
        "https://10.0.0.51/",
        "https://nas.local/dav/",
        "",
    ] {
        let body = json!({"url":url,"username":"u","password":"TOPSECRET"}); // verify-pr: ignore
        let r = send(
            &app,
            "POST",
            "/api/sources/discover",
            Some(&cookie),
            Some(body),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{url}");
        assert!(!text_of(r).await.contains("TOPSECRET"));
    }
}
