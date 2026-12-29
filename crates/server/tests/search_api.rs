//! `GET /api/search`, and the search of `/api/events`, `/api/notes`, `/api/documents`, `/api/items` and `/api/tasks`.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use helvyx_core::{auth, config::Config};
use helvyx_server::{build_state, router};
use serde_json::Value;
use sqlx::AssertSqlSafe;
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
        let dir = std::env::temp_dir().join(format!("helvyx-search-{}-{n}", std::process::id()));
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
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
        Self {
            dir,
            router: router(state),
            pool,
            token,
        }
    }

    async fn get(&self, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
        let mut request = Request::builder().uri(uri);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn ok(&self, uri: &str) -> Value {
        let (status, body) = self.get(uri, Some(&self.token)).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn search(&self, query: &str) -> Vec<Value> {
        let body = self.ok(&format!("/api/search?{query}")).await;
        body["results"].as_array().unwrap().clone()
    }

    /// `kind title` of each result, sorted.
    async fn found(&self, query: &str) -> Vec<String> {
        let mut found: Vec<String> = self
            .search(query)
            .await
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

/// One row of each kind has « réseau » in its title, and one has it further away.
const ROWS: &str = r#"
    INSERT INTO tasks (id, title, description, labels, category, due_at) VALUES
        (1, 'Réseau à câbler', NULL, '[]', 'École', '2026-12-24T09:00Z'),
        (2, 'Rapport', 'le réseau du labo', '["chimie", "tp-12"]', NULL, NULL);
    INSERT INTO notes (id, title, body_md, tags) VALUES
        (1, 'Réseaux', 'Cours sur TCP', '["cours"]'),
        (2, 'Langages', 'Un peu de C++ et 100% de tests, voir doc-12.', '["td-7"]');
    INSERT INTO items (id, external_id, kind, title, summary, body_md, category, status) VALUES
        (1, 'a', 'document', 'fiche.md', NULL, 'Exercices de C++ : le réseau, doc-12, à 100% juste.', 'École', 'new'),
        (2, 'b', 'mail', 'Panne du réseau', 'Ce soir', NULL, NULL, 'new'),
        (3, 'c', 'mail', 'Réseau archivé', NULL, NULL, NULL, 'archived'),
        (4, 'd', 'mail', 'Réseau jeté', NULL, NULL, NULL, 'trashed'),
        (5, 'e', 'note', 'Réseau note importée', NULL, NULL, NULL, 'new'),
        (6, 'f', 'document', 'Réseau document jeté', NULL, NULL, NULL, 'trashed');
    INSERT INTO documents (id, item_id, title, path, sha256) VALUES
        (1, 1, 'fiche.md', 'p', 'a'), (2, NULL, 'Réseau.pdf', 'p', 'b'), (3, 6, 'Réseau document jeté', 'p', 'c');
    INSERT INTO events (id, uid, title, start_at, end_at, location, description) VALUES
        (1, 'a', 'Atelier réseau', '2026-12-24T09:00Z', '2026-12-24T10:00Z', 'Salle Curie', 'Apporter le câble doc-12'),
        (2, 'b', 'Dîner', '2026-12-24T09:30Z', '2026-12-24T11:00Z', NULL, NULL);
    INSERT INTO tasks (id, title, trashed_at, purged) VALUES (3, 'Réseau jeté', now(), false), (4, 'Réseau purgé', NULL, true);
    INSERT INTO events (id, uid, title, start_at, trashed_at, purged, archived) VALUES
        (3, 'c', 'Réseau jeté', '2026-12-24T09:00Z', now(), false, false),
        (4, 'd', 'Réseau purgé', '2026-12-24T09:00Z', NULL, true, false),
        (5, 'e', 'Réseau archivé', '2026-12-24T09:00Z', NULL, false, true);
"#;

#[tokio::test]
async fn the_search_needs_a_login() {
    let app = App::with(ROWS).await;
    for token in [None, Some("not-the-token")] {
        let (status, body) = app.get("/api/search?q=reseau", token).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.get("results").is_none());
    }
}

#[tokio::test]
async fn every_kind_is_in_one_ranked_list() {
    let app = App::with(ROWS).await;
    let all = [
        "document Réseau.pdf",
        "document fiche.md",
        "event Atelier réseau",
        "inbox Panne du réseau",
        "note Réseaux",
        "task Rapport",
        "task Réseau à câbler",
    ];
    // Without accents, plural, and with them; the trash, the archives and the purged rows stay out.
    for q in ["reseau", "R%C3%A9seaux", "%20reseau%20", "reseau&kind=all"] {
        assert_eq!(app.found(&format!("q={q}")).await, all, "{q}");
    }
    let results = app.search("q=reseau").await;
    let ranks: Vec<(f64, i64)> = results
        .iter()
        .map(|r| (r["rank"].as_f64().unwrap(), r["id"].as_i64().unwrap()))
        .collect();
    assert!(ranks.is_sorted_by(|a, b| a >= b), "{ranks:?}");
    // The two rows with the word in their text only come last.
    let last: Vec<&str> = results[5..].iter().map(|r| text(r, "title")).collect();
    assert!(
        last.contains(&"Rapport") && last.contains(&"fiche.md"),
        "{last:?}"
    );

    let row = |title: &str| results.iter().find(|r| r["title"] == title).unwrap();
    let task = row("Réseau à câbler");
    assert_eq!(task["category"], "École");
    assert_eq!(task["due_at"], "2026-12-24T09:00:00Z");
    assert_eq!(task["start_at"], Value::Null);
    assert_eq!(row("Atelier réseau")["start_at"], "2026-12-24T09:00:00Z");
    assert_eq!(row("fiche.md")["in_text"], true);
    assert_eq!(row("Réseau.pdf")["in_text"], false);
    assert!(text(row("Rapport"), "snippet").contains("réseau"));
}

#[tokio::test]
async fn labels_places_and_descriptions_are_searched() {
    let app = App::with(ROWS).await;
    for (q, found) in [
        ("chimie", "task Rapport"),
        ("tp-12", "task Rapport"),
        ("td-7", "note Langages"),
        ("curie", "event Atelier réseau"),
        ("apporter%20cable", "event Atelier réseau"),
        // A part of a word of the title.
        ("telier", "event Atelier réseau"),
        ("exercice", "document fiche.md"),
    ] {
        assert_eq!(app.found(&format!("q={q}")).await, [found], "{q}");
    }
    for q in ["chimie", "tp-12"] {
        let uri = format!("/api/tasks?q={q}");
        assert_eq!(app.titles(&uri).await, ["Rapport"], "{q}");
    }
}

#[tokio::test]
async fn a_text_with_a_sign_is_found_as_written_first() {
    let app = App::with(ROWS).await;
    let (fiche, atelier, langages) = ("document fiche.md", "event Atelier réseau", "note Langages");
    for (q, written) in [
        ("C%2B%2B", &[fiche, langages][..]),
        ("100%25", &[fiche, langages]),
        ("doc-12", &[fiche, atelier, langages]),
        ("%25", &[fiche, langages]),
    ] {
        let results = app.search(&format!("q={q}")).await;
        let mut first: Vec<String> = results
            .iter()
            .take(written.len())
            .map(|r| format!("{} {}", text(r, "kind"), text(r, "title")))
            .collect();
        first.sort();
        assert_eq!(first, written, "{q}");
        // « C » alone starts many words: they come after.
        assert_eq!(results.len() > written.len(), q == "C%2B%2B", "{q}");
        assert_eq!(
            app.titles(&format!("/api/notes?q={q}")).await[0],
            "Langages",
            "{q}"
        );
        assert_eq!(
            app.titles(&format!("/api/documents?q={q}")).await,
            ["fiche.md"],
            "{q}"
        );
        assert_eq!(
            app.titles(&format!("/api/items?q={q}")).await[0],
            "fiche.md",
            "{q}"
        );
    }
    for hit in &app.search("q=c%2B%2B").await[..2] {
        assert!(text(hit, "snippet").contains("C++"), "{hit}");
    }
    assert_eq!(
        app.titles("/api/notes?q=%20c%2B%2B%20").await[0],
        "Langages"
    );
}

/// An apostrophe or a comma does not hide the words around it.
#[tokio::test]
async fn words_are_found_through_french_punctuation() {
    let app = App::with(
        "INSERT INTO notes (title, body_md) VALUES
             ('Examen de chimie', 'Lundi matin'), ('Révisions', 'Les dates de l’examen'), ('Courses', 'pain');
         INSERT INTO items (external_id, kind, title, body_md) VALUES ('a', 'mail', 'Chimie', 'Un examen');
         INSERT INTO events (uid, title, start_at) VALUES ('a', 'Examen (chimie)', '2026-12-24T09:00Z');",
    )
    .await;
    for (q, notes, all) in [
        // The small word « l » does not count: only « examen » must be there.
        (
            "l'examen",
            &["Examen de chimie", "Révisions"][..],
            &[
                "event Examen (chimie)",
                "inbox Chimie",
                "note Examen de chimie",
                "note Révisions",
            ][..],
        ),
        (
            "chimie,%20examen",
            &["Examen de chimie"],
            &[
                "event Examen (chimie)",
                "inbox Chimie",
                "note Examen de chimie",
            ],
        ),
    ] {
        let mut titles = app.titles(&format!("/api/notes?q={q}")).await;
        titles.sort();
        assert_eq!(titles, notes, "{q}");
        assert_eq!(app.found(&format!("q={q}")).await, all, "{q}");
    }
    assert_eq!(
        app.titles("/api/items?q=chimie,%20examen").await,
        ["Chimie"]
    );
    let events = "/api/events?from=2026-12-20&to=2026-12-30&q=chimie,%20examen";
    assert_eq!(app.titles(events).await, ["Examen (chimie)"]);
}

#[tokio::test]
async fn kind_limit_and_an_empty_text() {
    let app = App::with(ROWS).await;
    for (kind, count) in [
        ("tasks", 2),
        ("notes", 1),
        ("documents", 2),
        ("events", 1),
        ("inbox", 1),
    ] {
        let results = app.search(&format!("q=reseau&kind={kind}")).await;
        assert_eq!(results.len(), count, "{kind}");
        assert!(results.iter().all(|r| kind.starts_with(text(r, "kind"))));
    }
    for query in ["q=reseau&kind=users", "kind=task", "q=reseau&kind="] {
        let uri = format!("/api/search?{query}");
        let (status, _) = app.get(&uri, Some(&app.token)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
    for query in ["", "?q=", "?q=%20%20"] {
        let body = app.ok(&format!("/api/search{query}")).await;
        assert_eq!(
            body,
            serde_json::json!({ "query": "", "approximate": false, "results": [] })
        );
    }
    assert_eq!(app.ok("/api/search?q=%20Curie%20").await["query"], "Curie");

    sqlx::raw_sql(
        "INSERT INTO notes (id, title) SELECT 100 + i, 'Tas ' || i FROM generate_series(1, 120) i",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    for (limit, count) in [
        ("", 20),
        ("&limit=0", 1),
        ("&limit=-5", 1),
        ("&limit=7", 7),
        ("&limit=5000", 100),
    ] {
        let results = app.search(&format!("q=tas{limit}")).await;
        assert_eq!(results.len(), count, "{limit}");
    }
}

#[tokio::test]
async fn a_snippet_never_has_html() {
    let app = App::with(
        r#"INSERT INTO notes (title, body_md) VALUES
               ('A', 'avant <script>alert(1)</script> cible <img src=x onerror="alert(2)"> a+b <b>gras</b>'),
               ('B', 'cible <img src=x onerror=alert(3) a+b'),
               ('C', '<<b>script>cible a+b<</b>/script>');
           INSERT INTO notes (title, body_md) SELECT 'D', repeat('mot <i>x</i> ', 5000) || 'cible a+b <u>fin</u>';"#,
    )
    .await;
    // With words, then as written.
    for q in ["cible", "a%2Bb"] {
        let results = app.search(&format!("q={q}")).await;
        assert_eq!(results.len(), 4, "{q}");
        for hit in results {
            let snippet = text(&hit, "snippet");
            assert!(!snippet.contains(['<', '>']), "{snippet}");
            assert!(
                snippet.contains(if q == "cible" { "cible" } else { "a+b" }),
                "{snippet}"
            );
            assert!(snippet.chars().count() <= 300);
        }
    }
}

#[tokio::test]
async fn events_are_filtered_by_text_inside_their_period() {
    let app = App::with(ROWS).await;
    let period = "/api/events?from=2026-12-20&to=2026-12-30";
    assert_eq!(app.titles(period).await, ["Atelier réseau", "Dîner"]);
    for (q, found) in [
        ("reseaux", &["Atelier réseau"][..]),
        ("curie", &["Atelier réseau"]),
        ("doc-12", &["Atelier réseau"]),
        ("diner", &["Dîner"]),
        ("100%25", &[]),
        ("%20", &["Atelier réseau", "Dîner"]),
    ] {
        assert_eq!(app.titles(&format!("{period}&q={q}")).await, found, "{q}");
    }
    // The dinner is not listed, and still overlaps.
    assert_eq!(
        app.ok(&format!("{period}&q=curie")).await[0]["conflict"],
        true
    );
    let later = "/api/events?from=2027-01-01&to=2027-01-30&q=reseau";
    assert!(app.titles(later).await.is_empty());
}

#[tokio::test]
async fn the_stored_vectors_of_events_and_items_use_their_index() {
    let app = App::with(
        "INSERT INTO events (uid, title, start_at, description)
             SELECT 'e' || i, 'E', now(), repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
         INSERT INTO items (external_id, title, body_md)
             SELECT 'i' || i, 'I', repeat(md5(i::text) || ' ', 20) FROM generate_series(1, 3000) i;
         ANALYZE events; ANALYZE items;",
    )
    .await;
    for table in ["events", "items"] {
        let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
            "EXPLAIN SELECT id FROM {table} WHERE search @@ (SELECT search_query($1))"
        )))
        .bind("reseau")
        .fetch_all(&app.pool)
        .await
        .unwrap();
        let plan = plan.join("\n");
        let index = format!("Bitmap Index Scan on {table}_search");
        assert!(plan.contains(&index), "{plan}");
        assert!(!plan.contains("Seq Scan"), "{plan}");
    }
}

#[tokio::test]
async fn a_text_without_any_word_is_no_error() {
    let app = App::with(
        "INSERT INTO notes (title) VALUES ('Dose ½'), ('Autre');
         INSERT INTO tasks (title) VALUES ('Verser ½ litre'), ('Autre');",
    )
    .await;
    assert_eq!(
        app.found("q=%C2%BD").await,
        ["note Dose ½", "task Verser ½ litre"]
    );
    // An accent alone.
    for kind in ["all", "tasks", "notes", "documents", "events", "inbox"] {
        app.search(&format!("q=%CC%81&kind={kind}")).await;
    }
}

#[tokio::test]
async fn a_blank_text_does_not_filter_the_items() {
    let app = App::with(ROWS).await;
    let all = app.titles("/api/items").await;
    assert_eq!(all.len(), 4);
    for q in ["", "%20%20"] {
        assert_eq!(app.titles(&format!("/api/items?q={q}")).await, all, "{q}");
    }
}

/// Labels and tags are stored as JSON: its brackets, quotes and commas are not their text.
#[tokio::test]
async fn the_json_of_the_labels_is_not_searched() {
    let app = App::with(
        r#"INSERT INTO tasks (title, labels) VALUES ('Sans', '[]'), ('Avec', '["a+b", "c\"d"]');
           INSERT INTO notes (title, tags) VALUES ('Sans', '[]'), ('Avec', '["a+b", "c\"d"]');"#,
    )
    .await;
    for (q, found) in [
        ("%5B", &[][..]),
        ("%5D", &[]),
        ("%22,", &[]),
        ("%22", &["Avec"]),
        ("a%2Bb", &["Avec"]),
    ] {
        assert_eq!(
            app.titles(&format!("/api/tasks?q={q}")).await,
            found,
            "tasks {q}"
        );
        assert_eq!(
            app.titles(&format!("/api/notes?q={q}")).await,
            found,
            "notes {q}"
        );
        let both: Vec<String> = ["note", "task"]
            .iter()
            .flat_map(|kind| found.iter().map(move |title| format!("{kind} {title}")))
            .collect();
        assert_eq!(app.found(&format!("q={q}")).await, both, "{q}");
    }
}

#[tokio::test]
async fn documents_are_found_by_their_text_through_punctuation() {
    let app = App::with(
        "INSERT INTO items (id, external_id, kind, title, summary, body_md) VALUES
             (1, 'a', 'document', 'a.md', NULL, 'Un examen de chimie'),
             (2, 'b', 'document', 'Cours C.pdf', NULL, 'Du C++ moderne'),
             (3, 'c', 'document', 'c.md', 'Résumé en F#', NULL);
         INSERT INTO documents (item_id, title, path, sha256) SELECT id, title, 'p', external_id FROM items;",
    )
    .await;
    for path in [
        "/api/documents?q=chimie,%20examen",
        "/api/documents?q=l'examen%20chimie",
    ] {
        assert_eq!(app.titles(path).await, ["a.md"], "{path}");
    }
    assert_eq!(app.found("q=chimie,%20examen").await, ["document a.md"]);
    // The title has the word « C », only the text has « C++ ».
    let cpp = &app.search("q=c%2B%2B&kind=documents").await[0];
    assert_eq!(
        (text(cpp, "title"), &cpp["in_text"]),
        ("Cours C.pdf", &Value::Bool(true))
    );
    let sharp = &app.search("q=F%23&kind=documents").await[0];
    assert_eq!(
        (text(sharp, "title"), text(sharp, "snippet")),
        ("c.md", "Résumé en F#")
    );
    assert!(sharp["rank"].as_f64().unwrap() > 1.0, "{sharp}");
}

/// `GET /api/documents` and the documents of `GET /api/search` say the same about the title and the text.
#[tokio::test]
async fn a_document_is_in_text_only_when_its_text_matches() {
    let app = App::with(
        "INSERT INTO items (id, external_id, kind, title, body_md) VALUES
             (1, 'a', 'document', 'notes.md', 'Le cours de langage C'),
             (2, 'b', 'document', 'Langage C.md', 'Du C++ moderne'),
             (3, 'c', 'document', 'labo.md', 'Un examen de chimie');
         INSERT INTO documents (id, item_id, title, path, sha256) VALUES
             (1, NULL, 'Cours C.pdf', 'p', 'a'), (2, NULL, 'Examen de chimie.pdf', 'p', 'b'),
             (3, 1, 'notes.md', 'p', 'c'), (4, 2, 'Langage C.md', 'p', 'd'), (5, 2, 'Langage C.md', 'p', 'e'),
             (6, 3, 'labo.md', 'p', 'f');",
    )
    .await;
    let rows = |body: &Value| -> Vec<(i64, bool)> {
        let mut rows: Vec<(i64, bool)> = body
            .as_array()
            .unwrap()
            .iter()
            .map(|d| (d["id"].as_i64().unwrap(), d["in_text"] == true))
            .collect();
        rows.sort();
        rows
    };
    // Only the last document of an item has its text. The word « C » is not « C++ ».
    assert_eq!(rows(&app.ok("/api/documents?q=c%2B%2B").await), [(5, true)]);
    let search = app.ok("/api/search?q=c%2B%2B&kind=documents").await;
    assert_eq!(search["results"][0]["id"], 5);
    let search = rows(&search["results"]);
    assert!(
        search.contains(&(5, true)) && search.contains(&(4, false)),
        "{search:?}"
    );
    assert!(search.contains(&(1, false)), "{search:?}");
    for q in ["chimie,%20examen", "chimie%20examen", "examen%20(chimie)"] {
        let found = [(2, false), (6, true)];
        assert_eq!(
            rows(&app.ok(&format!("/api/documents?q={q}")).await),
            found,
            "{q}"
        );
        let search = app.ok(&format!("/api/search?q={q}&kind=documents")).await;
        assert_eq!(rows(&search["results"]), found, "{q}");
    }
}

#[tokio::test]
async fn hidden_events_stay_out_and_archived_ones_follow_the_list() {
    let app = App::with(
        "INSERT INTO events (uid, title, start_at, hidden, archived, trashed_at, purged) VALUES
             ('a', 'Labo', '2026-12-24T09:00Z', false, false, NULL, false), ('b', 'Labo caché', '2026-12-24T10:00Z', true, false, NULL, false),
             ('c', 'Labo archivé', '2026-12-24T11:00Z', false, true, NULL, false), ('d', 'Labo jeté', '2026-12-24T12:00Z', false, false, now(), false),
             ('e', 'Labo purgé', '2026-12-24T13:00Z', false, false, NULL, true);",
    )
    .await;
    assert_eq!(app.found("q=labo").await, ["event Labo"]);
    let period = "/api/events?from=2026-12-20&to=2026-12-30&q=labo";
    assert_eq!(app.titles(period).await, ["Labo"]);
    let all = format!("{period}&include_hidden=true");
    assert_eq!(
        app.titles(&all).await,
        ["Labo", "Labo caché", "Labo archivé"]
    );
}
