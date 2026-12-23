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
            std::env::temp_dir().join(format!("helvyx-docview-api-{}-{n}", std::process::id()));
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

/// Logged-in app with one document per (title, mime, bytes) given; returns their ids.
async fn setup(
    temp: &TestDir,
    files: &[(&str, &str, &[u8])],
) -> (AppState, axum::Router, String, Vec<i64>) {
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
    let mut ids = Vec::new();
    let docs_dir = state.cfg.paths.data_dir.join("documents");
    std::fs::create_dir_all(&docs_dir).unwrap();
    for (title, mime, bytes) in files {
        let rel = format!("documents/{title}");
        std::fs::write(state.cfg.paths.data_dir.join(&rel), bytes).unwrap();
        let id = sqlx::query_scalar::<_, i64>("INSERT INTO documents (item_id, title, path, mime, sha256, size) VALUES (NULL, $1, $2, $3, 'x', $4) RETURNING id")
            .bind(*title)
            .bind(&rel)
            .bind(*mime)
            .bind(bytes.len() as i64)
            .fetch_one(&state.pool)
            .await
            .unwrap();
        ids.push(id);
    }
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
    (state, app, cookie, ids)
}

#[tokio::test]
async fn document_routes_require_login() {
    let temp = TestDir::new();
    let (_state, app, _cookie, ids) = setup(&temp, &[("a.md", "text/markdown", b"# a")]).await;
    for uri in [
        format!("/api/documents/{}/view", ids[0]),
        format!("/api/documents/{}/file", ids[0]),
    ] {
        assert_eq!(
            send(&app, "GET", &uri, None, None).await.status(),
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn markdown_view_is_sanitized_end_to_end() {
    let temp = TestDir::new();
    let evil = b"# Titre\n\n<script>alert(1)</script>\n\n<img src=x onerror=alert(2)>\n\n[x](javascript:alert(3))\n\nVoir [[Cours Physique|physique]].\n";
    let (_state, app, cookie, ids) = setup(&temp, &[("evil.md", "text/markdown", evil)]).await;
    let view = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[0]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(view["kind"], "markdown");
    let html = view["html"].as_str().unwrap().to_lowercase();
    assert!(html.contains("<h1>titre</h1>"), "{html}");
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("onerror"), "{html}");
    assert!(!html.contains("javascript:"), "{html}");
    assert!(html.contains("data-wikilink=\"cours physique\""), "{html}");
}

#[tokio::test]
async fn csv_and_text_views_return_plain_values() {
    let temp = TestDir::new();
    let (_state, app, cookie, ids) = setup(
        &temp,
        &[
            (
                "notes.csv",
                "text/csv",
                b"nom,note\nAda,=HYPERLINK(\"http://x\")\n",
            ),
            ("code.rs", "text/plain", b"fn main() {}\n"),
        ],
    )
    .await;
    let csv = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[0]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(csv["kind"], "csv");
    assert_eq!(csv["sheets"][0]["rows"][1][0], "Ada");
    assert_eq!(csv["sheets"][0]["rows"][1][1], "=HYPERLINK(\"http://x\")");
    let text = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[1]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(text["kind"], "text");
    assert_eq!(text["text"], "fn main() {}\n");
}

#[tokio::test]
async fn pdf_and_image_views_defer_to_the_file_route() {
    let temp = TestDir::new();
    let (_state, app, cookie, ids) = setup(
        &temp,
        &[
            ("cours.pdf", "application/pdf", b"%PDF-1.4"),
            ("plan.png", "image/png", b"\x89PNG"),
        ],
    )
    .await;
    let pdf = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[0]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(pdf, json!({"kind": "pdf"}));
    let image = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[1]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(image, json!({"kind": "image"}));
}

#[tokio::test]
async fn broken_office_file_gives_a_note_not_a_crash() {
    let temp = TestDir::new();
    let (_state, app, cookie, ids) = setup(
        &temp,
        &[(
            "rapport.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            b"pas un zip",
        )],
    )
    .await;
    let view = json_of(
        send(
            &app,
            "GET",
            &format!("/api/documents/{}/view", ids[0]),
            Some(&cookie),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(view["kind"], "docx");
    assert!(
        view["note"].as_str().unwrap().contains("illisible"),
        "{view}"
    );
}

#[tokio::test]
async fn file_route_forces_download_for_active_content_and_sets_headers() {
    let temp = TestDir::new();
    let (_state, app, cookie, ids) = setup(
        &temp,
        &[
            ("page.html", "text/html", b"<script>alert(1)</script>"),
            ("note.md", "text/markdown", b"# n"),
        ],
    )
    .await;
    let html = send(
        &app,
        "GET",
        &format!("/api/documents/{}/file", ids[0]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(html.status(), StatusCode::OK);
    assert!(
        html.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    assert_eq!(html.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(
        html.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    let md = send(
        &app,
        "GET",
        &format!("/api/documents/{}/file", ids[1]),
        Some(&cookie),
        None,
    )
    .await;
    assert!(
        md.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("inline")
    );
    let forced = send(
        &app,
        "GET",
        &format!("/api/documents/{}/file?download=1", ids[1]),
        Some(&cookie),
        None,
    )
    .await;
    assert!(
        forced.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
}

#[tokio::test]
async fn unknown_document_is_not_found() {
    let temp = TestDir::new();
    let (_state, app, cookie, _ids) = setup(&temp, &[]).await;
    assert_eq!(
        send(&app, "GET", "/api/documents/999/view", Some(&cookie), None)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn missing_blob_is_a_note_for_the_viewer_and_404_for_the_file() {
    let temp = TestDir::new();
    let (state, app, cookie, ids) = setup(&temp, &[("gone.md", "text/markdown", b"# bye")]).await;
    std::fs::remove_file(state.cfg.paths.data_dir.join("documents/gone.md")).unwrap();
    let view = send(
        &app,
        "GET",
        &format!("/api/documents/{}/view", ids[0]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(view.status(), StatusCode::OK);
    let body = json_of(view).await;
    assert!(
        body["note"].as_str().unwrap().contains("introuvable"),
        "{body}"
    );
    let file = send(
        &app,
        "GET",
        &format!("/api/documents/{}/file", ids[0]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(file.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn file_route_streams_with_length_and_rfc5987_name() {
    let temp = TestDir::new();
    let bytes = b"# Rapport\n\nTexte.\n";
    let (_state, app, cookie, ids) =
        setup(&temp, &[("Rapport é.md", "text/markdown", bytes)]).await;
    let res = send(
        &app,
        "GET",
        &format!("/api/documents/{}/file", ids[0]),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_LENGTH],
        bytes.len().to_string()
    );
    let disposition = res.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(
        disposition,
        "inline; filename=\"Rapport _.md\"; filename*=UTF-8''Rapport%20%C3%A9.md"
    );
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&body[..], &bytes[..]);
}

#[tokio::test]
async fn the_list_gives_the_folder_of_a_file() {
    let temp = TestDir::new();
    let files: &[(&str, &str, &[u8])] = &[
        ("a.md", "text/markdown", b"# a"),
        ("b.md", "text/markdown", b"# b"),
        ("c.md", "text/markdown", b"# c"),
        ("d.md", "text/markdown", b"# d"),
    ];
    let (state, app, cookie, ids) = setup(&temp, files).await;
    // In a folder, at the root, from a source whose ids are not paths; the last document has no item.
    for (doc, kind, external_id) in [
        (ids[0], "local", "Cours/Module 123/a.md"),
        (ids[1], "webdav", "b.md"),
        (ids[2], "rss", "https://example.org/c.md"),
    ] {
        sqlx::query(
            "WITH s AS (INSERT INTO sources (kind, name, config) VALUES ($1, $1, '{}') RETURNING id),
             i AS (INSERT INTO items (source_id, external_id, kind, title) SELECT id, $2, 'document', 'x' FROM s RETURNING id)
             UPDATE documents SET item_id = (SELECT id FROM i) WHERE id = $3",
        )
        .bind(kind)
        .bind(external_id)
        .bind(doc)
        .execute(&state.pool)
        .await
        .unwrap();
    }
    let docs = json_of(send(&app, "GET", "/api/documents", Some(&cookie), None).await).await;
    let folder = |id: i64| {
        let docs = docs.as_array().unwrap();
        docs.iter().find(|d| d["id"] == id).unwrap()["folder"].clone()
    };
    assert_eq!(folder(ids[0]), "Cours/Module 123");
    for id in &ids[1..] {
        assert_eq!(folder(*id), Value::Null);
    }
}
