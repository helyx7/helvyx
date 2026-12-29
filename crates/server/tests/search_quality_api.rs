//! The quality of `GET /api/search`: small words, apostrophes, typing mistakes, ranks and snippets.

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

/// The labels are searched one by one, as written, also with a sign that JSON writes in another way.
#[tokio::test]
async fn a_label_with_a_sign_is_found_alone() {
    let app = App::with(
        r#"INSERT INTO tasks (title, labels) VALUES ('Signes', '["doc-32","a\"b","c\\d","\u00c9t\u00e9/1"]'), ('Vide', '[]');
           INSERT INTO notes (title, tags, pinned) VALUES ('Vide', '[]', false), ('Signes', '["doc-32","a\"b","c\\d","\u00c9t\u00e9/1"]', false);"#,
    )
    .await;
    for (q, found) in [
        ("doc-32", true),
        ("OC-3", true),
        ("a%22b", true),
        ("c%5Cd", true),
        ("ete/1", true),
        // Two labels, or the signs of the JSON.
        ("32a%22", false),
        ("32Aa%22", false),
        ("[%22", false),
    ] {
        let expected: &[&str] = if found { &["Signes"] } else { &[] };
        for list in ["tasks", "notes"] {
            assert_eq!(
                app.titles(&format!("/api/{list}?q={q}")).await,
                expected,
                "{list} {q}"
            );
        }
        let kinds: &[&str] = if found {
            &["note Signes", "task Signes"]
        } else {
            &[]
        };
        assert_eq!(app.found(&format!("q={q}")).await, kinds, "{q}");
    }
}

const TYPOS: &str = "
    INSERT INTO notes (title) VALUES ('Photosynthèse'), ('Photos de vacances'), ('Cours de mathématiques'), ('Courses');
    INSERT INTO events (uid, title, start_at, archived, hidden, trashed_at) VALUES
        ('a', 'Réunion du labo', now(), false, false, NULL), ('b', 'Réunion archivée', now(), true, false, NULL),
        ('c', 'Réunion cachée', now(), false, true, NULL), ('d', 'Réunion jetée', now(), false, false, now());
    INSERT INTO tasks (title, trashed_at, purged) VALUES ('Réunion jetée', now(), false), ('Réunion purgée', NULL, true);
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

const ENGLISH: &str = "
    INSERT INTO notes (title) VALUES ('Notes about companies'), ('Two policies'), ('Studies of running water'),
        ('Run the test'), ('Database indexes'), ('Courses'), ('Writing tips');
";

#[tokio::test]
async fn english_word_forms_are_found() {
    let app = App::with(ENGLISH).await;
    for (q, titles) in [
        ("company", vec!["Notes about companies"]),
        ("the%20companies", vec!["Notes about companies"]),
        ("policy", vec!["Two policies"]),
        ("study", vec!["Studies of running water"]),
        ("running", vec!["Run the test", "Studies of running water"]),
        ("run", vec!["Run the test", "Studies of running water"]),
        ("index", vec!["Database indexes"]),
        ("write", vec!["Writing tips"]),
        ("writing", vec!["Writing tips"]),
        ("you%20write", vec!["Writing tips"]),
    ] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        assert_eq!(body["approximate"], false, "{q}");
        let expected: Vec<String> = titles.iter().map(|t| format!("note {t}")).collect();
        assert_eq!(app.found(&format!("q={q}")).await, expected, "{q}");
        let mut listed = app.titles(&format!("/api/notes?q={q}")).await;
        listed.sort();
        assert_eq!(listed, titles, "{q}");
    }
}

/// Each kind has its own stored column.
#[tokio::test]
async fn english_word_forms_are_found_in_every_kind() {
    let app = App::with(
        "INSERT INTO tasks (title, labels) VALUES ('Task', '[\"companies\"]');
         INSERT INTO notes (title, body_md) VALUES ('Note', 'Two companies');
         INSERT INTO events (uid, title, start_at, description) VALUES ('e', 'Event', now(), 'Two companies');
         INSERT INTO documents (title, path, sha256) VALUES ('Companies.pdf', 'p', 'h');
         INSERT INTO items (external_id, kind, title, body_md) VALUES ('i', 'mail', 'Mail', 'Two companies');",
    )
    .await;
    assert_eq!(
        app.found("q=company").await,
        [
            "document Companies.pdf",
            "event Event",
            "inbox Mail",
            "note Note",
            "task Task"
        ]
    );
}

/// When the two languages disagree on a small word, the French meaning wins (ADR-024).
#[tokio::test]
async fn a_word_small_in_one_language_follows_the_french_meaning() {
    let app = App::with(
        "INSERT INTO notes (title) VALUES ('Anniversaire'), ('Son du piano'), ('Vert'), ('Le thé vert'),
             ('Jeu'), ('Le but du jeu'), ('Bague'), ('Bague en or'),
             ('Chimie'), ('Thèse de chimie');",
    )
    .await;
    for (q, titles) in [
        // Small in French, a noun in English: does not filter.
        ("son%20anniversaire", vec!["Anniversaire"]),
        ("ton%20anniversaire", vec!["Anniversaire"]),
        ("pour%20anniversaire", vec!["Anniversaire"]),
        ("par%20anniversaire", vec!["Anniversaire"]),
        ("the%20anniversaire", vec!["Anniversaire"]),
        // Alone, it is searched.
        ("son", vec!["Son du piano"]),
        ("the%20son", vec![]),
        // Small in English, a noun in French: filters.
        ("but%20jeu", vec!["Le but du jeu"]),
        ("bague%20or", vec!["Bague en or"]),
        // The accent makes it French.
        ("th%C3%A9%20vert", vec!["Le thé vert"]),
        ("the%20vert", vec!["Le thé vert", "Vert"]),
        // « thèse » without its accent.
        ("these%20chimie", vec!["Thèse de chimie"]),
    ] {
        let mut listed = app.titles(&format!("/api/notes?q={q}")).await;
        listed.sort();
        assert_eq!(listed, titles, "{q}");
    }
}

/// The English rules do not join two French words.
#[tokio::test]
async fn a_french_word_does_not_find_another_one() {
    let app = App::with(
        "INSERT INTO notes (title) VALUES ('moi'), ('pari'), ('foi'), ('mai'), ('repo'), ('international'), ('evening'),
             ('paying'), ('plan'), ('camp'), ('pie'), ('park'), ('smoke'), ('petting'), ('filling'), ('evenly'),
             ('muses'), ('tiring'), ('during'), ('party'),
             (E'Re\\u0301unions');",
    )
    .await;
    for q in [
        "mois",
        "Paris",
        "fois",
        "mais",
        "repos",
        "interne",
        "%C3%A9v%C3%A9nement",
        "evenement",
        "%C3%A9v%C3%A9nements",
        "pays",
        "planning",
        "camping",
        "pied",
        "pieds",
        "parking",
        "smoking",
        "petit",
        "fille",
        "mus%C3%A9e",
        "tire",
        "dure",
        "parties",
        "union",
        "unions",
    ] {
        let listed = app.titles(&format!("/api/notes?q={q}")).await;
        assert!(listed.is_empty(), "{q}: {listed:?}");
    }
    assert_eq!(app.titles("/api/notes?q=r%C3%A9union").await.len(), 1);
}

/// The other direction: a noun in -ing or -ed does not find the French word that has its English stem.
#[tokio::test]
async fn a_noun_in_ing_does_not_find_a_french_word() {
    let app = App::with(
        "INSERT INTO notes (title) VALUES ('train'), ('dresser'), ('foot'), ('pute'), ('ou'), ('lie'), ('se'),
             ('plan'), ('camp'), ('parc'), ('presser'), ('caste'), ('pie');",
    )
    .await;
    for q in [
        "training", "dressing", "footing", "putting", "oued", "lied", "seing", "planning",
        "camping", "parking", "pressing", "casting", "pied",
    ] {
        let listed = app.titles(&format!("/api/notes?q={q}")).await;
        assert!(listed.is_empty(), "{q}: {listed:?}");
    }
}

#[tokio::test]
async fn a_snippet_shows_the_other_english_form() {
    let app = App::with(
        "INSERT INTO notes (title, body_md) VALUES
             ('A', repeat('mot ', 500) || 'about two companies here'), ('B', repeat('mot ', 500) || 'les examens ici');",
    )
    .await;
    for (q, shown) in [("company", "two companies"), ("examen", "les examens")] {
        let body = app.ok(&format!("/api/search?q={q}")).await;
        let snippet = text(&body["results"][0], "snippet");
        assert!(snippet.contains(shown), "{q}: {snippet}");
    }
}

/// The longest accepted note, with different words that have three different forms each. The end of the 145 000
/// characters indexed is found, what follows is not.
#[tokio::test]
async fn the_longest_note_of_different_words_is_saved() {
    let app = App::with("").await;
    let mut body = String::new();
    // aaaaies, aaabies, …: 8 characters with the space. No other ending makes a larger vector.
    for n in 0..25_000_u32 {
        let letter = |power: u32| char::from(b'a' + (n / 26_u32.pow(power) % 26) as u8);
        body.extend([letter(3), letter(2), letter(1), letter(0)]);
        body.push_str("ies ");
    }
    assert_eq!(body.chars().count(), 200_000);
    sqlx::query("INSERT INTO notes (title, body_md) VALUES ('Long', $1)")
        .bind(&body)
        .execute(&app.pool)
        .await
        .unwrap();
    let word = |at: usize| body[at / 8 * 8..][..7].to_owned();
    assert_eq!(
        app.titles(&format!("/api/notes?q={}", word(144_900))).await,
        ["Long"]
    );
    assert!(
        app.titles(&format!("/api/notes?q={}", word(145_100)))
            .await
            .is_empty()
    );
}

/// 0017 on a database in use: same rows, and the vectors know English.
#[tokio::test]
async fn the_english_migration_keeps_every_row() {
    let pool = sqlx::PgPool::connect(&helvyx_core::testdb::url().await)
        .await
        .unwrap();
    let migrations = || helvyx_core::db::MIGRATOR.iter();
    for migration in migrations().filter(|m| m.version < 17) {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO notes (title, body_md, tags) VALUES ('Companies', 'texte', '[\"cours\"]'), ('Été', '', '[]');
         INSERT INTO tasks (title, description) VALUES ('Companies', NULL), ('Vide', '');
         INSERT INTO events (uid, title, start_at) VALUES ('e', 'Companies', now());
         INSERT INTO items (external_id, kind, title) VALUES ('i', 'mail', 'Companies');
         INSERT INTO documents (title, path, sha256) VALUES ('Companies', 'p', 'h');",
    )
    .execute(&pool)
    .await
    .unwrap();
    let text = async |sql: &str| -> Vec<String> {
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let tables = ["notes", "tasks", "events", "items", "documents"];
    let rows = tables
        .map(|t| format!("SELECT '{t}' || (to_jsonb(r) - 'search')::text FROM {t} r"))
        .join(" UNION ALL ")
        + " ORDER BY 1";
    let before = text(&rows).await;
    assert_eq!(before.len(), 7);
    let migration = migrations().find(|m| m.version == 17).unwrap();
    // As in a restore: every name of the file is qualified.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "BEGIN; SET LOCAL search_path = ''; {} COMMIT;",
        migration.sql.as_str()
    )))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(text(&rows).await, before);
    for table in tables {
        let found = format!("SELECT title FROM {table} WHERE search @@ search_query('company')");
        assert_eq!(text(&found).await, ["Companies"], "{table}");
        let index =
            format!("SELECT indexname::text FROM pg_indexes WHERE indexname = '{table}_search'");
        assert_eq!(text(&index).await.len(), 1, "{table}");
    }
}

/// The locale of the server decides what a letter is for a regular expression: the English rules do not use it.
#[tokio::test]
async fn the_english_rules_are_the_same_in_the_c_locale() {
    let url = helvyx_core::testdb::url().await;
    let (server, name) = url.rsplit_once('/').unwrap();
    let admin = sqlx::PgPool::connect(&format!("{server}/postgres"))
        .await
        .unwrap();
    for sql in [
        format!("DROP DATABASE {name}"),
        format!(
            "CREATE DATABASE {name} TEMPLATE template0 ENCODING 'UTF8' LC_COLLATE 'C' LC_CTYPE 'C'"
        ),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&admin)
            .await
            .unwrap();
    }
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    helvyx_core::db::MIGRATOR.run(&pool).await.unwrap();
    let locale: String =
        sqlx::query_scalar("SELECT datctype FROM pg_database WHERE datname = current_database()")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(locale, "C");
    for (text, q, expected) in [
        ("Les réunions", "union", false),
        ("Les re\u{301}unions", "union", false),
        ("Les réunies", "uny", false),
        ("Les réunions", "réunion", true),
        ("Two companies", "company", true),
        ("Run", "running", true),
    ] {
        let found: bool = sqlx::query_scalar("SELECT search_vector($1) @@ search_query($2)")
            .bind(text)
            .bind(q)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(found, expected, "{text}: {q}");
    }
}
