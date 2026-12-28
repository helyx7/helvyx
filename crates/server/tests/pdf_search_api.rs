//! PDF files of local folders, from `POST /api/sync` to `GET /api/search` (ADR-025). Needs `pdftotext`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct App {
    dir: PathBuf,
    router: axum::Router,
    pool: sqlx::PgPool,
    cookie: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    /// A hub with one local source for each of these folders, synced in this order.
    async fn new(folders: &[&str]) -> Self {
        assert!(
            helvyx_ingest::sources::pdf_text::installed(),
            "install poppler-utils (Debian) or poppler (Arch)"
        );
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("helvyx-pdf-api-{}-{n}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        cfg.sources.local_roots = vec![dir.clone()];
        let state = build_state(cfg).await.unwrap();
        let pool = state.pool.clone();
        auth::create_user(&pool, "u", "test-password-123")
            .await
            .unwrap();
        for folder in folders {
            let path = dir.join(folder);
            std::fs::create_dir_all(&path).unwrap();
            sqlx::query("INSERT INTO sources (name, kind, config) VALUES ($1, 'local', $2)")
                .bind(folder)
                .bind(json!({ "path": path }).to_string())
                .execute(&pool)
                .await
                .unwrap();
        }
        let mut app = Self {
            dir,
            router: router(state),
            pool,
            cookie: String::new(),
        };
        let login = json!({"username": "u", "password": "test-password-123"});
        let response = app.send("POST", "/api/login", login).await;
        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        app.cookie = cookie.split(';').next().unwrap().into();
        app
    }

    async fn send(&self, method: &str, uri: &str, body: Value) -> axum::response::Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookie)
            .body(Body::from(body.to_string()))
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn ok(&self, method: &str, uri: &str) -> Value {
        let response = self.send(method, uri, json!({})).await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(status, StatusCode::OK, "{uri}");
        serde_json::from_slice(&bytes).unwrap()
    }

    fn write(&self, file: &str, bytes: &[u8]) {
        std::fs::write(self.dir.join(file), bytes).unwrap();
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

const READ: &str = "SELECT count(*) FROM items WHERE raw LIKE '{\"pdf_text\":%'";

/// A PDF of one page. `drawing` is what the page shows, `more` the objects from number 6. It has no index:
/// pdftotext makes it again.
fn pdf_with(drawing: &str, more: &[String]) -> Vec<u8> {
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Contents 4 0 R
          /Resources<</Font<</F 5 0 R>>/XObject<</X 6 0 R>>>>>>"
            .into(),
        stream("", drawing),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    objects.extend_from_slice(more);
    let mut out = "%PDF-1.7\n".to_string();
    for (i, object) in objects.iter().enumerate() {
        out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    out += "trailer<</Root 1 0 R>>\n%%EOF";
    out.into_bytes()
}

fn stream(entries: &str, body: &str) -> String {
    let length = body.len();
    format!("<<{entries}/Length {length}>>stream\n{body}\nendstream")
}

fn pdf(text: &str) -> Vec<u8> {
    pdf_with(&format!("BT /F 12 Tf 50 700 Td ({text}) Tj ET"), &[])
}

/// Forms that each draw the next one ten times: the reader is stopped by its limits, after 10 seconds or more.
fn endless() -> Vec<u8> {
    let form = "/Type/XObject/Subtype/Form/BBox[0 0 600 800]";
    let mut forms: Vec<String> = (7..=16)
        .map(|next| {
            let entries = format!("{form}/Resources<</XObject<</X {next} 0 R>>>>");
            stream(&entries, &"/X Do ".repeat(10))
        })
        .collect();
    forms.push(stream(form, ""));
    pdf_with("/X Do", &forms)
}

#[tokio::test]
async fn a_slow_pdf_makes_no_other_source_wait() {
    let app = App::new(&["first", "second"]).await;
    app.write("first/slow.pdf", &endless());
    app.write("second/note.txt", b"photosynthese");
    let second_done = async {
        while app
            .count("SELECT count(*) FROM sync_runs WHERE source_id = 2 AND status = 'ok'")
            .await
            == 0
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        body = app.ok("POST", "/api/sync") => panic!("the slow file was not slow: {body}"),
        () = second_done => {}
    }
    assert_eq!(app.count("SELECT count(*) FROM documents").await, 2);
    assert_eq!(app.count(READ).await, 0, "the slow file came first");
}

#[tokio::test]
async fn a_sync_reads_50_pdf_files_for_all_sources_together() {
    let app = App::new(&["first", "second"]).await;
    for i in 0..30 {
        for folder in ["first", "second"] {
            app.write(&format!("{folder}/{i}.pdf"), &pdf(&format!("{folder} {i}")));
        }
    }
    app.ok("POST", "/api/sync").await;
    assert_eq!(app.count("SELECT count(*) FROM documents").await, 60);
    let read = app.count(READ).await;
    // Less on a computer so slow that the 10 seconds end first.
    assert!((1..=50).contains(&read), "{read}");
}

#[tokio::test]
async fn a_synced_pdf_is_found_by_its_text_after_the_titles() {
    let app = App::new(&["cours"]).await;
    app.write("cours/chapitre.pdf", &pdf("La photosynthese des plantes"));
    app.write("cours/photosynthese.pdf", &pdf("Un autre texte"));
    app.ok("POST", "/api/sync").await;
    let body = app.ok("GET", "/api/search?q=photosynthese").await;
    let found: Vec<(&str, bool)> = body["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["title"].as_str().unwrap(),
                r["in_text"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [("photosynthese.pdf", false), ("chapitre.pdf", true)]
    );
}
