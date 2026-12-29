use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, header};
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
        let path =
            std::env::temp_dir().join(format!("helvyx-notes-links-{}-{n}", std::process::id()));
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

/// Logged-in app with no notes; returns the router and the session cookie.
async fn setup(temp: &TestDir) -> (axum::Router, String) {
    let (app, cookie, _) = setup_with_pool(temp).await;
    (app, cookie)
}

async fn setup_with_pool(temp: &TestDir) -> (axum::Router, String, sqlx::PgPool) {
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
    (app, cookie, pool)
}

async fn note(app: &axum::Router, cookie: &str, title: &str, body: &str) -> i64 {
    let r = send(
        app,
        "POST",
        "/api/notes",
        Some(cookie),
        Some(json!({"title": title, "body_md": body})),
    )
    .await;
    json_of(r).await["id"].as_i64().unwrap()
}

async fn backlink_titles(app: &axum::Router, cookie: &str, id: i64) -> Vec<String> {
    let r = send(
        app,
        "GET",
        &format!("/api/notes/{id}/backlinks"),
        Some(cookie),
        None,
    )
    .await;
    let mut titles: Vec<String> = json_of(r).await["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_string())
        .collect();
    titles.sort();
    titles
}

#[tokio::test]
async fn backlinks_return_only_real_links_to_the_note() {
    let temp = TestDir::new();
    let (app, cookie) = setup(&temp).await;
    let target = note(&app, &cookie, "Cours Physique", "Le cours.").await;
    note(&app, &cookie, "Lien direct", "Voir [[Cours Physique]].").await;
    note(&app, &cookie, "Alias", "Voir [[cours physique|le cours]].").await;
    note(
        &app,
        &cookie,
        "Titre",
        "Chapitre : [[Cours Physique#Chapitre 2]].",
    )
    .await;
    // Shares the words but is another note: must not be returned.
    note(
        &app,
        &cookie,
        "Autre cours",
        "[[Cours Physique avancé]] et [[Cours Chimie]].",
    )
    .await;
    // Mentions the name without a link: must not be returned.
    note(&app, &cookie, "Sans lien", "cours physique, sans crochets.").await;

    assert_eq!(
        backlink_titles(&app, &cookie, target).await,
        vec!["Alias", "Lien direct", "Titre"]
    );
}

#[tokio::test]
async fn wildcards_in_the_title_match_literally() {
    let temp = TestDir::new();
    let (app, cookie) = setup(&temp).await;
    let target = note(&app, &cookie, "a_b", "").await;
    note(&app, &cookie, "Vrai lien", "[[a_b]]").await;
    // With an unescaped "_" the pattern would also match "axb": it must not.
    note(&app, &cookie, "Faux lien", "[[axb]]").await;

    assert_eq!(
        backlink_titles(&app, &cookie, target).await,
        vec!["Vrai lien"]
    );
}

#[tokio::test]
async fn resolve_finds_notes_by_name_and_caps_long_names() {
    let temp = TestDir::new();
    let (app, cookie) = setup(&temp).await;
    let id = note(&app, &cookie, "Cours Physique", "").await;

    let r = send(
        &app,
        "GET",
        "/api/links/resolve?name=COURS%20PHYSIQUE",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(json_of(r).await["match"]["id"], id);

    let r = send(
        &app,
        "GET",
        "/api/links/resolve?name=inconnu",
        Some(&cookie),
        None,
    )
    .await;
    assert!(json_of(r).await["match"].is_null());

    let long = "x".repeat(300);
    let r = send(
        &app,
        "GET",
        &format!("/api/links/resolve?name={long}"),
        Some(&cookie),
        None,
    )
    .await;
    assert!(json_of(r).await["match"].is_null());
}

#[tokio::test]
async fn events_documents_and_notes_are_linked() {
    let temp = TestDir::new();
    let (app, cookie, pool) = setup_with_pool(&temp).await;
    let call = |method: &'static str, uri: String, body: Option<Value>| {
        let (app, cookie) = (app.clone(), cookie.clone());
        async move { send(&app, method, &uri, Some(&cookie), body).await }
    };
    let event = json_of(
        call(
            "POST",
            "/api/events".into(),
            Some(json!({"title":"Dentiste","start_at":"2099-05-01T08:00:00Z"})),
        )
        .await,
    )
    .await["id"]
        .as_i64()
        .unwrap();
    sqlx::query("INSERT INTO documents (id, title, path, mime, sha256, size) VALUES (7, 'ordonnance.pdf', 'blobs/x', 'application/pdf', 'x', 12)")
        .execute(&pool).await.unwrap();

    // Note with links, filters, then links removed by null.
    let created = json_of(
        call(
            "POST",
            "/api/notes".into(),
            Some(
                json!({"title":"Questions","event_id":event,"document_id":7,"category":" Santé "}),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(created["event_title"], "Dentiste", "{created}");
    assert_eq!(created["document_title"], "ordonnance.pdf");
    assert_eq!(created["category"], "Santé");
    let note_id = created["id"].as_i64().unwrap();
    note(&app, &cookie, "Autre", "").await;
    for (query, count) in [
        (format!("event_id={event}"), 1),
        ("category=Sant%C3%A9".into(), 1),
        ("category=X".into(), 0),
        ("category=".into(), 2),
    ] {
        let list = json_of(call("GET", format!("/api/notes?{query}"), None).await).await;
        assert_eq!(list["notes"].as_array().unwrap().len(), count, "{query}");
    }
    for bad in [json!({"event_id": 999}), json!({"document_id": 999})] {
        let r = call("PATCH", format!("/api/notes/{note_id}"), Some(bad)).await;
        assert_eq!(r.status(), 400);
    }

    // Document link: idempotent, shown on both sides, removable.
    let links = format!("/api/events/{event}/documents");
    for _ in 0..2 {
        let r = call("POST", links.clone(), Some(json!({"document_id": 7}))).await;
        assert_eq!(json_of(r).await, json!({"ok": true}));
    }
    let r = call("POST", links.clone(), Some(json!({"document_id": 999}))).await;
    assert_eq!(r.status(), 404);
    let detail = json_of(call("GET", format!("/api/events/{event}"), None).await).await;
    assert_eq!(detail["title"], "Dentiste");
    assert_eq!(detail["linked_notes"][0]["id"], note_id);
    assert_eq!(detail["linked_notes"][0]["category"], "Santé");
    assert_eq!(
        detail["linked_documents"],
        json!([{"id":7,"filename":"ordonnance.pdf","mime":"application/pdf","size_bytes":12,"category":null}])
    );
    let docs = json_of(call("GET", "/api/documents".into(), None).await).await;
    assert_eq!(docs[0]["event_ids"], json!([event]));
    let r = call("DELETE", format!("{links}/7"), None).await;
    assert_eq!(r.status(), 204);
    let docs = json_of(call("GET", "/api/documents".into(), None).await).await;
    assert_eq!(docs[0]["event_ids"], json!([]));

    // Absent fields stay, null unlinks, and a deleted event leaves its note alive.
    let uri = format!("/api/notes/{note_id}");
    let kept = json_of(call("PATCH", uri.clone(), Some(json!({"title":"Q"}))).await).await;
    assert_eq!(
        (&kept["event_id"], &kept["category"]),
        (&json!(event), &json!("Santé"))
    );
    let cleared = json_of(
        call(
            "PATCH",
            uri.clone(),
            Some(json!({"document_id":null,"category":null})),
        )
        .await,
    )
    .await;
    assert!(cleared["document_id"].is_null() && cleared["document_title"].is_null());
    assert_eq!(cleared["category"], "");
    call("POST", links, Some(json!({"document_id": 7}))).await;
    sqlx::query("DELETE FROM events WHERE id = $1")
        .bind(event)
        .execute(&pool)
        .await
        .unwrap();
    let list = json_of(call("GET", "/api/notes?q=Q".into(), None).await).await;
    assert!(list["notes"][0]["event_id"].is_null(), "{list}");
    let (left,): (i64,) = sqlx::query_as("SELECT count(*) FROM event_documents")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// One request on `/api/notes/{id}`: status and body.
async fn patch(app: &axum::Router, cookie: &str, id: i64, body: Value) -> (u16, Value) {
    let uri = format!("/api/notes/{id}");
    let r = send(app, "PATCH", &uri, Some(cookie), Some(body)).await;
    (r.status().as_u16(), json_of(r).await)
}

#[tokio::test]
async fn every_write_of_a_note_changes_its_version() {
    let temp = TestDir::new();
    let (app, cookie, pool) = setup_with_pool(&temp).await;
    sqlx::query("INSERT INTO items (id, external_id, title) VALUES (1, 'i', 'I')")
        .execute(&pool)
        .await
        .unwrap();
    let made = send(
        &app,
        "POST",
        "/api/notes",
        Some(&cookie),
        Some(json!({"title": "N", "body_md": "un", "item_id": 1})),
    )
    .await;
    let made = json_of(made).await;
    let id = made["id"].as_i64().unwrap();
    // Well within one second.
    let mut versions = vec![made["version"].clone()];
    for body in [
        json!({"body_md": "deux"}),
        json!({"pinned": true}),
        json!({"tags": ["t"]}),
    ] {
        versions.push(patch(&app, &cookie, id, body).await.1["version"].clone());
    }
    for (i, version) in versions.iter().enumerate() {
        assert!(version.is_string(), "{versions:?}");
        assert!(!versions[..i].contains(version), "{versions:?}");
    }
    // The other replies that hold the note give the same one.
    let last = versions.last().unwrap();
    let list = json_of(send(&app, "GET", "/api/notes", Some(&cookie), None).await).await;
    assert_eq!(&list["notes"][0]["version"], last);
    let item = json_of(send(&app, "GET", "/api/items/1", Some(&cookie), None).await).await;
    assert_eq!(&item["notes"][0]["version"], last);
}

#[tokio::test]
async fn a_note_changed_elsewhere_is_not_overwritten() {
    let temp = TestDir::new();
    let (app, cookie, pool) = setup_with_pool(&temp).await;
    let id = note(&app, &cookie, "N", "départ").await;
    // Any write gives the version; this one is what both pages have on screen.
    let base = patch(&app, &cookie, id, json!({"pinned": false})).await.1["version"].clone();

    // Page A saves its text; page B still has the old version.
    let (status, a) = patch(
        &app,
        &cookie,
        id,
        json!({"body_md": "texte A", "base_version": base}),
    )
    .await;
    assert_eq!((status, &a["body_md"]), (200, &json!("texte A")));
    for change in [
        json!({"body_md": "texte B"}),
        json!({"title": "B"}),
        json!({"tags": ["b"]}),
        json!({"pinned": true}),
    ] {
        let mut body = change.clone();
        body["base_version"] = base.clone();
        let (status, answer) = patch(&app, &cookie, id, body).await;
        assert_eq!(status, 409, "{change}");
        assert!(answer["error"].as_str().is_some_and(|e| !e.is_empty()));
        assert_eq!(answer["note"], a, "the current note, unchanged by {change}");
    }

    // With the version from the 409, the same change goes through.
    let retry = json!({"pinned": true, "base_version": a["version"]});
    let (status, b) = patch(&app, &cookie, id, retry).await;
    assert_eq!(
        (status, &b["body_md"], &b["pinned"]),
        (200, &json!("texte A"), &json!(true))
    );

    // An old page, or a script: no base_version, or null, writes as before.
    for body in [
        json!({"body_md": "x"}),
        json!({"body_md": "y", "base_version": null}),
    ] {
        assert_eq!(patch(&app, &cookie, id, body).await.0, 200);
    }

    // A linked event deleted for good rewrites the note too.
    sqlx::raw_sql(
        "INSERT INTO events (id, uid, title, start_at) VALUES (1, 'e', 'E', '2026-12-22T09:00:00Z');
         UPDATE notes SET event_id = 1",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = patch(&app, &cookie, id, json!({})).await.1["version"].clone();
    sqlx::query("DELETE FROM events")
        .execute(&pool)
        .await
        .unwrap();
    let late = json!({"body_md": "z", "base_version": before});
    assert_eq!(patch(&app, &cookie, id, late.clone()).await.0, 409);

    // A deleted note can no longer be edited, with or without a version; its history can bring it back.
    let uri = format!("/api/notes/{id}");
    send(&app, "DELETE", &uri, Some(&cookie), None).await;
    assert_eq!(patch(&app, &cookie, id, late).await.0, 404);
}

#[tokio::test]
async fn two_writes_at_once_give_one_winner() {
    let temp = TestDir::new();
    let (app, cookie, pool) = setup_with_pool(&temp).await;
    let id = note(&app, &cookie, "N", "départ").await;
    let mut version = patch(&app, &cookie, id, json!({})).await.1["version"].clone();
    for round in 0..20 {
        let save = |who: &str| json!({"body_md": format!("{who}{round}"), "base_version": version});
        let (a, b) = tokio::join!(
            patch(&app, &cookie, id, save("A")),
            patch(&app, &cookie, id, save("B")),
        );
        let (won, lost) = if a.0 == 200 { (a, b) } else { (b, a) };
        assert_eq!((won.0, lost.0), (200, 409), "round {round}");
        assert_eq!(lost.1["note"], won.1, "the loser gets what was kept");
        version = won.1["version"].clone();
    }

    // The request really waits for the other write, then sees it.
    let mut other = pool.begin().await.unwrap();
    sqlx::query("UPDATE notes SET body_md = 'autre appareil'")
        .execute(&mut *other)
        .await
        .unwrap();
    let mine = json!({"body_md": "le mien", "base_version": version});
    let ((status, answer), ()) = tokio::join!(patch(&app, &cookie, id, mine), async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        other.commit().await.unwrap();
    });
    assert_eq!(
        (status, &answer["note"]["body_md"]),
        (409, &json!("autre appareil"))
    );
}

#[tokio::test]
async fn patch_item_rejects_invalid_status_and_priority() {
    let temp = TestDir::new();
    let (app, cookie, pool) = setup_with_pool(&temp).await;
    sqlx::query("INSERT INTO items (id, external_id, title) VALUES (1, 'e1', 'Item')")
        .execute(&pool)
        .await
        .unwrap();

    for bad in [
        json!({"status": "done"}),
        json!({"status": "bogus"}),
        json!({"priority": -1}),
        json!({"priority": 4}),
    ] {
        let res = send(
            &app,
            "PATCH",
            "/api/items/1",
            Some(&cookie),
            Some(bad.clone()),
        )
        .await;
        assert_eq!(res.status(), 400, "should reject {bad}");
    }

    let ok = send(
        &app,
        "PATCH",
        "/api/items/1",
        Some(&cookie),
        Some(json!({"status": "read", "priority": 2})),
    )
    .await;
    assert_eq!(ok.status(), 200);
}
