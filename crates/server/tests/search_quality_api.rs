//! The quality of `GET /api/search`: small words, apostrophes, typing mistakes, ranks and snippets.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct App {
    dir: PathBuf,
    router: axum::Router,
    pool: sqlx::PgPool,
    token: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    /// A hub with the rows of `sql`, read with an agent token (read-only).
    async fn with(sql: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("helvyx-search-quality-{}-{n}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        let state = build_state(cfg).await.unwrap();
        let pool = state.pool.clone();
        auth::create_user(&pool, "u", "test-password-123")
            .await
            .unwrap();
        let token = auth::create_agent_token(&pool).await.unwrap();
        sqlx::raw_sql(sql).execute(&pool).await.unwrap();
        Self {
            dir,
            router: router(state),
            pool,
            token,
        }
    }

    async fn ok(&self, uri: &str) -> Value {
        let request = Request::builder()
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token));
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    /// `kind title` of each result, sorted.
    async fn found(&self, query: &str) -> Vec<String> {
        let body = self.ok(&format!("/api/search?{query}")).await;
        let mut found: Vec<String> = body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| format!("{} {}", text(r, "kind"), text(r, "title")))
            .collect();
        found.sort();
        found
    }

    async fn titles(&self, uri: &str) -> Vec<String> {
        let body = self.ok(uri).await;
        let rows = body["notes"].as_array().or(body.as_array()).unwrap();
        rows.iter().map(|r| text(r, "title").to_owned()).collect()
    }
}

fn text<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap()
}

/// No word starts with « l » here: « l'examen » is found by « examen » alone.
const EXAMS: &str = r#"
    INSERT INTO tasks (id, title, description) VALUES (1, 'Examen de chimie', 'Mardi matin'), (2, 'Courses', 'pain');
    INSERT INTO notes (id, title, body_md) VALUES (1, 'Examen de chimie', 'Mardi matin'), (2, 'Courses', 'pain');
    INSERT INTO items (id, external_id, kind, title, body_md) VALUES
        (1, 'a', 'document', 'a.md', 'Un examen de chimie'), (2, 'b', 'document', 'b.md', 'pain');
    INSERT INTO documents (item_id, title, path, sha256) SELECT id, title, 'p', external_id FROM items;
"#;

#[tokio::test]
async fn small_words_and_apostrophes_do_not_hide_a_result() {
    let app = App::with(EXAMS).await;
    for q in [
        "les%20examens",
        "examen%20de%20la%20chimie",
        "LES%20examens%20%C3%80%20chimie",
        "l'examen",
        "l%E2%80%99examen",
        "chimie,%20examen",
    ] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        assert_eq!(body["approximate"], false, "{q}");
        assert_eq!(
            app.found(&format!("q={q}")).await,
            [
                "document a.md",
                "note Examen de chimie",
                "task Examen de chimie"
            ],
            "{q}"
        );
        for (list, title) in [
            ("tasks", "Examen de chimie"),
            ("notes", "Examen de chimie"),
            ("documents", "a.md"),
        ] {
            let uri = format!("/api/{list}?q={q}");
            assert_eq!(app.titles(&uri).await, [title], "{uri}");
        }
    }
}

#[tokio::test]
async fn small_words_alone_are_searched() {
    let app = App::with(
        "INSERT INTO notes (title) VALUES ('Les oiseaux'), ('Bord de la mer'), ('Courses');",
    )
    .await;
    for (q, title) in [("les", "Les oiseaux"), ("de%20la", "Bord de la mer")] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        assert_eq!(body["approximate"], false, "{q}");
        assert_eq!(
            app.found(&format!("q={q}")).await,
            [format!("note {title}")]
        );
        assert_eq!(app.titles(&format!("/api/notes?q={q}")).await, [title]);
    }
    let null: bool = sqlx::query_scalar("SELECT search_query('les ½') IS NULL")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(!null, "a sign without any word does not count as one");
}

#[tokio::test]
async fn a_name_with_a_sign_stays_whole_in_the_lists() {
    let app = App::with(
        "INSERT INTO tasks (title) VALUES ('Du C++ à 100% dans doc-12'), ('Autre');
         INSERT INTO notes (title, body_md) VALUES ('Signes', 'Du C++ à 100% dans doc-12'), ('Autre', '');
         INSERT INTO items (external_id, kind, title, body_md) VALUES ('a', 'document', 'a.md', 'Du C++ à 100% dans doc-12');
         INSERT INTO documents (item_id, title, path, sha256) SELECT id, title, 'p', 'h' FROM items;",
    )
    .await;
    for q in ["C%2B%2B", "100%25", "doc-12"] {
        for (list, title) in [
            ("tasks", "Du C++ à 100% dans doc-12"),
            ("notes", "Signes"),
            ("documents", "a.md"),
        ] {
            let uri = format!("/api/{list}?q={q}");
            assert_eq!(app.titles(&uri).await, [title], "{uri}");
        }
    }
}

const TYPOS: &str = "
    INSERT INTO notes (title) VALUES ('Photosynthèse'), ('Photos de vacances'), ('Cours de mathématiques'), ('Courses');
    INSERT INTO events (uid, title, start_at, archived, hidden, trashed_at) VALUES
        ('a', 'Réunion du labo', now(), 0, 0, NULL), ('b', 'Réunion archivée', now(), 1, 0, NULL),
        ('c', 'Réunion cachée', now(), 0, 1, NULL), ('d', 'Réunion jetée', now(), 0, 0, now());
    INSERT INTO tasks (title, trashed_at, purged) VALUES ('Réunion jetée', now(), 0), ('Réunion purgée', NULL, 1);
    INSERT INTO items (id, external_id, kind, title, status) VALUES
        (1, 'a', 'document', 'Réunion', 'trashed'), (2, 'b', 'mail', 'Réunion', 'new');
    INSERT INTO documents (item_id, title, path, sha256) VALUES (1, 'Réunion.pdf', 'p', 'h');
";

#[tokio::test]
async fn a_typing_mistake_finds_the_closest_titles() {
    let app = App::with(TYPOS).await;
    for (q, first) in [
        ("photosyntese", "Photosynthèse"),
        ("matematiques", "Cours de mathématiques"),
        ("reunoin", "Réunion du labo"),
    ] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        assert_eq!(body["approximate"], true, "{q}");
        assert_eq!(body["results"][0]["title"], first, "{q}");
        assert_eq!(body["results"][0]["in_text"], false, "{q}");
    }
    // The trash, the archives, the hidden, the purged and the inbox stay out.
    assert_eq!(app.found("q=reunoin").await, ["event Réunion du labo"]);
    for q in ["photosynthese", "reunoin&kind=inbox", "xq", "zzzzzz"] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        assert_eq!(body["approximate"], false, "{q}");
        let exact = usize::from(q == "photosynthese");
        assert_eq!(body["results"].as_array().unwrap().len(), exact, "{q}");
    }
}

#[tokio::test]
async fn at_most_five_close_titles_the_closest_first() {
    let app = App::with(
        "INSERT INTO notes (title) SELECT 'Photosynthèse ' || i FROM generate_series(1, 8) i;
         INSERT INTO tasks (title) VALUES ('Photosyntaxe'), ('Photosyntèses');
         INSERT INTO documents (title, path, sha256) VALUES ('Photosynthèse.pdf', 'p', 'h');",
    )
    .await;
    let body = app.ok("/api/search?q=photosyntese&limit=50").await;
    // The start of a word is an exact result.
    assert_eq!(body["approximate"], false);
    let body = app.ok("/api/search?q=photosintese&limit=50").await;
    assert_eq!(body["approximate"], true);
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 5);
    assert_eq!(results[0]["title"], "Photosyntèses");
    let ranks: Vec<f64> = results
        .iter()
        .map(|r| r["rank"].as_f64().unwrap())
        .collect();
    assert!(ranks.is_sorted_by(|a, b| a >= b), "{ranks:?}");
    let body = app.ok("/api/search?q=photosintese&limit=2").await;
    assert_eq!(body["results"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_threshold_of_the_connection_comes_back() {
    let app = App::with(TYPOS).await;
    for _ in 0..3 {
        assert_eq!(app.ok("/api/search?q=reunoin").await["approximate"], true);
    }
    // Every open connection of the pool, held together so that none is read twice.
    let mut held = Vec::new();
    for _ in 0..app.pool.size() {
        let mut connection = app.pool.acquire().await.unwrap();
        // The setting exists once the extension is loaded.
        sqlx::query("SELECT word_similarity('a', 'a')")
            .execute(&mut *connection)
            .await
            .unwrap();
        let threshold: String = sqlx::query_scalar("SHOW pg_trgm.word_similarity_threshold")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(threshold, "0.6");
        held.push(connection);
    }
}

#[tokio::test]
async fn without_pg_trgm_a_typing_mistake_finds_nothing() {
    let app = App::with(TYPOS).await;
    sqlx::raw_sql("DROP EXTENSION pg_trgm CASCADE")
        .execute(&app.pool)
        .await
        .unwrap();
    let body = app.ok("/api/search?q=reunoin").await;
    assert_eq!(
        body,
        serde_json::json!({ "query": "reunoin", "approximate": false, "results": [] })
    );
    assert_eq!(
        app.found("q=reunion&kind=events").await,
        ["event Réunion du labo"]
    );
}

#[tokio::test]
async fn a_synced_task_shows_the_text_of_its_item() {
    let app = App::with(
        "INSERT INTO items (id, external_id, kind, title, body_md) VALUES
             (1, 'a', 'task', 'Dossier', 'Texte de la source'), (2, 'b', 'task', 'Dossier', 'Texte de la source');
         INSERT INTO tasks (id, item_id, title, description) VALUES (1, 1, 'Dossier', NULL), (2, 2, 'Dossier', '');",
    )
    .await;
    // Exact, then with a typing mistake.
    for q in ["dossier", "dosseir"] {
        let body = app.ok(&format!("/api/search?q={q}&kind=tasks")).await;
        let results = body["results"].as_array().unwrap();
        assert_eq!(results.len(), 2, "{q}");
        for hit in results {
            // An empty description was cleared by the user.
            let shown = if hit["id"] == 1 {
                "Texte de la source"
            } else {
                ""
            };
            assert_eq!(text(hit, "snippet"), shown, "{q}");
        }
    }
}

/// The title of the item is not the title shown: it never gives the rank of a title.
#[tokio::test]
async fn a_document_found_by_the_title_of_its_item_ranks_as_text() {
    let app = App::with(
        "INSERT INTO items (id, external_id, kind, title, body_md) VALUES
             (1, 'a', 'document', 'Chimie C++', 'Rien'), (2, 'b', 'document', 'b.md', 'Un peu de chimie en C++');
         INSERT INTO documents (id, item_id, title, path, sha256) VALUES
             (1, 1, 'Renommé.pdf', 'p', 'a'), (2, 2, 'b.md', 'p', 'b'), (3, NULL, 'Chimie C++.pdf', 'p', 'c');",
    )
    .await;
    for (q, title_rank) in [("chimie", 0.5), ("c%2B%2B", 2.0)] {
        let body = app.ok(&format!("/api/search?q={q}&kind=documents")).await;
        let results = body["results"].as_array().unwrap();
        assert_eq!(results[0]["id"], 3, "{q}: {body}");
        for hit in results {
            let as_title = hit["rank"].as_f64().unwrap() >= title_rank;
            assert_eq!(as_title, hit["in_text"] == false, "{q}: {hit}");
        }
    }
}

#[tokio::test]
async fn a_snippet_is_not_moved_by_letters_that_fold_to_two() {
    let app = App::with(
        "INSERT INTO notes (title, body_md) VALUES
             ('A', repeat('œuf « ß » … ', 2000) || 'cible a+b fin'),
             ('B', repeat(E'e\\u0301te\\u0301\n', 2000) || 'cible a+b fin'),
             ('C', 'cible a+b fin');",
    )
    .await;
    let body = app.ok("/api/search?q=a%2Bb").await;
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    for hit in results {
        assert!(text(hit, "snippet").contains("cible a+b fin"), "{hit}");
    }
}
