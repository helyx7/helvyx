//! The filters of `GET /api/search`: period, source, category and tag.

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
    token: String,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    /// A hub in Europe/Zurich with the rows of `sql`, read with an agent token (read-only).
    async fn with(sql: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("helvyx-search-filters-{}-{n}", std::process::id()));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        cfg.calendar.timezone = "Europe/Zurich".into();
        let state = build_state(cfg).await.unwrap();
        auth::create_user(&state.pool, "u", "test-password-123")
            .await
            .unwrap();
        let token = auth::create_agent_token(&state.pool).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&state.pool)
            .await
            .unwrap();
        Self {
            dir,
            router: router(state),
            token,
        }
    }

    async fn get(&self, query: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .uri(format!("/api/search?{query}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token));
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

    async fn ok(&self, query: &str) -> Value {
        let (status, body) = self.get(query).await;
        assert_eq!(status, StatusCode::OK, "{query}: {body}");
        body
    }

    /// `kind title` of each result, sorted.
    async fn found(&self, query: &str) -> Vec<String> {
        let body = self.ok(query).await;
        let mut found: Vec<String> = body["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| format!("{} {}", text(r, "kind"), text(r, "title")))
            .collect();
        found.sort();
        found
    }

    /// The French message of a refused request.
    async fn refused(&self, query: &str) -> String {
        let (status, body) = self.get(query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
        text(&body, "error").to_owned()
    }
}

fn text<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap_or_default()
}

/// Two rows of each kind. « A »: January 2027, source 1, School, chimie. « B »: March 2027, source 2, Home, sport.
/// The other dates of a row are in the period of the other one: only the right date finds it.
const ROWS: &str = r#"
    INSERT INTO sources (id, kind, name, config) VALUES
        (1, 'rss', 'One', '{"url": "https://one.example.test"}'), (2, 'rss', 'Two', '{"url": "https://two.example.test"}');
    INSERT INTO items (id, source_id, external_id, kind, title, category, labels, fetched_at, created_at, start_at, due_at) VALUES
        (1, 1, 'a', 'mail', 'Examen A', 'School', '["Chimie"]', '2027-01-15T12:00Z', '2027-03-15T12:00Z', '2027-03-15T12:00Z', '2027-03-15T12:00Z'),
        (2, 2, 'b', 'mail', 'Examen B', 'Home', '["sport"]', '2027-03-15T12:00Z', '2027-01-15T12:00Z', '2027-01-15T12:00Z', '2027-01-15T12:00Z'),
        (3, 1, 'c', 'document', 'Fichier', 'School', '["chimie"]', '2027-03-15T12:00Z', '2027-03-15T12:00Z', NULL, NULL),
        (4, 2, 'd', 'document', 'Fichier', 'Home', '["sport"]', '2027-01-15T12:00Z', '2027-01-15T12:00Z', NULL, NULL);
    INSERT INTO documents (item_id, title, path, sha256, created_at) VALUES
        (3, 'Examen A', 'p', 'a', '2027-01-15T12:00Z'), (4, 'Examen B', 'p', 'b', '2027-03-15T12:00Z');
    INSERT INTO tasks (item_id, title, category, labels, due_at, created_at) VALUES
        (1, 'Examen A', 'School', '["chimie", "tp"]', '2027-01-15T12:00Z', '2027-03-15T12:00Z'),
        (2, 'Examen B', 'Home', '["sport"]', '2027-03-15T12:00Z', '2027-01-15T12:00Z');
    INSERT INTO notes (item_id, title, category, tags, updated_at, created_at) VALUES
        (1, 'Examen A', 'School', '["chimie"]', '2027-01-15T12:00Z', '2027-03-15T12:00Z'),
        (2, 'Examen B', 'Home', '["sport"]', '2027-03-15T12:00Z', '2027-01-15T12:00Z');
    INSERT INTO events (item_id, uid, title, category, labels, start_at, created_at) VALUES
        (1, 'a', 'Examen A', 'School', '["chimie"]', '2027-01-15T12:00Z', '2027-03-15T12:00Z'),
        (2, 'b', 'Examen B', 'Home', '["sport"]', '2027-03-15T12:00Z', '2027-01-15T12:00Z');
    -- Written by hand: no source, no category, no tag, no due date.
    INSERT INTO tasks (title) VALUES ('Examen libre');
"#;

const ALL_A: [&str; 5] = [
    "document Examen A",
    "event Examen A",
    "inbox Examen A",
    "note Examen A",
    "task Examen A",
];
const ALL_B: [&str; 5] = [
    "document Examen B",
    "event Examen B",
    "inbox Examen B",
    "note Examen B",
    "task Examen B",
];

#[tokio::test]
async fn from_leaves_out_what_is_before() {
    let app = App::with(ROWS).await;
    assert_eq!(app.found("q=examen").await.len(), 11);
    assert_eq!(app.found("q=examen&from=2027-02-01").await, ALL_B);
}

#[tokio::test]
async fn to_leaves_out_what_is_after() {
    let app = App::with(ROWS).await;
    assert_eq!(app.found("q=examen&to=2027-02-01").await, ALL_A);
}

#[tokio::test]
async fn a_source_keeps_only_what_it_brought() {
    let app = App::with(ROWS).await;
    assert_eq!(app.found("q=examen&source=1").await, ALL_A);
    assert_eq!(app.found("q=examen&source=2").await, ALL_B);
}

#[tokio::test]
async fn a_category_is_the_same_for_every_kind() {
    let app = App::with(ROWS).await;
    assert_eq!(app.found("q=examen&category=School").await, ALL_A);
    assert!(app.found("q=examen&category=Other").await.is_empty());
    // A list without a choice sends an empty value.
    assert_eq!(app.found("q=examen&category=&tag=").await.len(), 11);
    assert_eq!(app.found("q=examen&tag=%20").await.len(), 11);
}

#[tokio::test]
async fn a_tag_leaves_the_documents_out() {
    let app = App::with(ROWS).await;
    // As in the list of tasks: any case, with or without its « # ».
    for tag in ["chimie", "CHIMIE", "%23chimie"] {
        let found = app.found(&format!("q=examen&tag={tag}")).await;
        assert_eq!(found, ALL_A[1..], "{tag}");
    }
    // The whole tag, not a part of it.
    assert!(app.found("q=examen&tag=chim").await.is_empty());
    // A « # » alone is a tag nothing has, not a missing filter.
    for tag in ["%23", "%20%23%20"] {
        let found = app.found(&format!("q=examen&tag={tag}")).await;
        assert!(found.is_empty(), "{tag}: {found:?}");
    }
    let only = app.found("q=examen&tag=chimie&kind=documents").await;
    assert!(only.is_empty(), "{only:?}");
}

#[tokio::test]
async fn filters_are_combined() {
    let app = App::with(ROWS).await;
    let period = "q=examen&from=2027-01-01&to=2027-01-31";
    let all = format!("{period}&source=1&category=School&tag=chimie");
    assert_eq!(app.found(&all).await, ALL_A[1..]);
    // One filter that does not match is enough to leave a row out.
    for other in [
        "source=2&category=School&tag=chimie",
        "source=1&category=Home&tag=chimie",
        "source=1&category=School&tag=sport",
    ] {
        let found = app.found(&format!("{period}&{other}")).await;
        assert!(found.is_empty(), "{other}: {found:?}");
    }
    assert!(
        app.found("q=examen&from=2027-03-01&source=1&category=School")
            .await
            .is_empty()
    );
    // With a sign, the search reads the text as written: the filters hold too.
    assert_eq!(
        app.found("q=examen-a&source=1&category=School&to=2027-01-31")
            .await,
        ALL_A
    );
}

/// The filters apply before the limit of each kind, not to the first results.
#[tokio::test]
async fn a_match_after_the_first_hundred_is_found() {
    let app = App::with(
        r#"INSERT INTO sources (id, kind, name) VALUES (1, 'rss', 'One');
           INSERT INTO items (id, source_id, external_id, kind, title, status) VALUES (1, 1, 'a', 'note', 'x', 'archived');
           INSERT INTO notes (id, title, updated_at) SELECT 1000 + i, 'Examen ' || i, '2027-03-15T12:00Z' FROM generate_series(1, 150) i;
           INSERT INTO notes (id, item_id, title, body_md, category, tags, updated_at)
               VALUES (1, 1, 'Divers', 'un examen', 'School', '["chimie"]', '2027-01-15T12:00Z');"#,
    )
    .await;
    let first = app.found("q=examen&limit=100").await;
    assert_eq!(first.len(), 100);
    assert!(!first.contains(&"note Divers".to_owned()));
    for filter in ["to=2027-01-31", "source=1", "category=School", "tag=chimie"] {
        let found = app.found(&format!("q=examen&{filter}")).await;
        assert_eq!(found, ["note Divers"], "{filter}");
    }
}

#[tokio::test]
async fn close_titles_respect_the_filters() {
    let app = App::with(&ROWS.replace("Examen", "Photosynthèse")).await;
    let close = |list: &[&str]| -> Vec<String> {
        // The close titles never have the inbox.
        let list = list.iter().filter(|r| !r.starts_with("inbox"));
        list.map(|r| r.replace("Examen", "Photosynthèse")).collect()
    };
    for (filter, expected) in [
        ("from=2027-02-01", close(&ALL_B)),
        ("to=2027-02-01", close(&ALL_A)),
        ("source=1", close(&ALL_A)),
        ("category=School", close(&ALL_A)),
        ("tag=chimie", close(&ALL_A[1..])),
    ] {
        let query = format!("q=photosyntese&{filter}");
        assert_eq!(app.found(&query).await, expected, "{filter}");
        assert_eq!(app.ok(&query).await["approximate"], true, "{filter}");
    }
    let none = app.ok("q=photosyntese&category=Other").await;
    assert_eq!(none["results"], serde_json::json!([]));
    assert_eq!(none["approximate"], false);
}

/// In Zurich, 28 March 2027 has 23 hours and 31 October 2027 has 25.
#[tokio::test]
async fn the_first_and_last_day_are_whole_around_a_clock_change() {
    let app = App::with(
        "INSERT INTO events (uid, title, start_at) VALUES
             ('a', 'Labo mars avant', '2027-03-27T22:59:59Z'), ('b', 'Labo mars début', '2027-03-27T23:00Z'),
             ('c', 'Labo mars fin', '2027-03-28T21:59:59Z'), ('d', 'Labo mars après', '2027-03-28T22:00Z'),
             ('e', 'Labo octobre avant', '2027-10-30T21:59:59Z'), ('f', 'Labo octobre début', '2027-10-30T22:00Z'),
             ('g', 'Labo octobre fin', '2027-10-31T22:59:59Z'), ('h', 'Labo octobre après', '2027-10-31T23:00Z');",
    )
    .await;
    for (day, month) in [("2027-03-28", "mars"), ("2027-10-31", "octobre")] {
        assert_eq!(
            app.found(&format!("q=labo&from={day}&to={day}")).await,
            [
                format!("event Labo {month} début"),
                format!("event Labo {month} fin")
            ],
            "{day}"
        );
    }
}

#[tokio::test]
async fn a_repeated_event_counts_by_the_start_of_its_series() {
    let app = App::with(
        "INSERT INTO events (uid, title, start_at, rrule) VALUES ('a', 'Labo', '2027-01-04T09:00Z', 'FREQ=WEEKLY');",
    )
    .await;
    assert_eq!(app.found("q=labo&to=2027-01-04").await, ["event Labo"]);
    assert!(app.found("q=labo&from=2027-01-05").await.is_empty());
}

#[tokio::test]
async fn a_wrong_filter_is_refused_in_french() {
    let app = App::with(ROWS).await;
    for date in [
        "",
        "demain",
        "2027-02-30",
        "2027-1-5",
        "15.01.2027",
        "2027-01-15T12:00:00Z",
        "%2B262142-01-01",
        // Ten characters, as a right date.
        "%202027-1-05",
        "%2B2027-1-05",
        "%2B99999-1-1",
    ] {
        for side in ["from", "to"] {
            let message = app.refused(&format!("q=examen&{side}={date}")).await;
            assert_eq!(message, "invalid filter date (YYYY-MM-DD)", "{date}");
        }
    }
    for source in ["99", "", "abc", "99999999999999999999"] {
        let message = app.refused(&format!("q=examen&source={source}")).await;
        assert_eq!(message, "unknown source", "{source}");
    }
    let message = app.refused("q=examen&from=2027-02-01&to=2027-01-31").await;
    assert_eq!(message, "period end cannot be before its start");
    // Also without a text, as for `kind`.
    app.refused("from=demain").await;
}

#[tokio::test]
async fn a_filter_is_never_read_as_sql() {
    let app = App::with(ROWS).await;
    for value in ["x'%20OR%20'1'='1", "x')%20OR%20true%20--", "$1", "%25"] {
        for name in ["category", "tag"] {
            let found = app.found(&format!("q=examen&{name}={value}")).await;
            assert!(found.is_empty(), "{name}={value}: {found:?}");
        }
    }
}
