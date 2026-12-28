//! A synced series is repeated in the time zone its calendar names (#142): agenda, reminders, digest,
//! statistics and ICS export. The user is in Zurich. Also what is said of a repeat Helvyx cannot read (#143).

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use chrono::{DateTime, TimeZone, Utc};
use helvyx_core::{auth, config::Config, config::KindSettings, models::Source};
use helvyx_ingest::reminders::{build_digest, enqueue_event_reminders_at};
use helvyx_server::{AppState, build_state, router};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);
const ZURICH: chrono_tz::Tz = chrono_tz::Europe::Zurich;

/// Mondays 20:00 in New York: Tuesdays 02:00 in Zurich.
const CALL: &str = "UID:tz-example-1\r\nSUMMARY:Call\r\n\
    DTSTART;TZID=America/New_York:20270104T200000\r\n\
    DTEND;TZID=America/New_York:20270104T210000\r\n\
    RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=4\r\n";

fn calendar(events: &[&str]) -> String {
    let events: String = events
        .iter()
        .map(|e| format!("BEGIN:VEVENT\r\n{e}END:VEVENT\r\n"))
        .collect();
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n")
}

/// A feed server on this machine that always answers `body`.
fn serve(body: String) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut head = Vec::new();
            let mut buf = [0u8; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => head.extend_from_slice(&buf[..n]),
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/calendar\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{address}/a.ics")
}

struct App {
    state: AppState,
    cookie: String,
    dir: PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    async fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "helvyx-event-timezone-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut cfg = Config::default();
        cfg.paths.data_dir = dir.join("data");
        cfg.database.url = helvyx_core::testdb::url().await;
        cfg.notifications.desktop = false;
        cfg.notifications.ntfy_topic.clear();
        cfg.calendar.token = "test-calendar-token".into();
        cfg.calendar.timezone = "Europe/Zurich".into();
        cfg.sources.allow_private_ics = true;
        let state = build_state(cfg).await.unwrap();
        auth::create_user(&state.pool, "u", "test-password-123")
            .await
            .unwrap();
        let mut app = App {
            state,
            cookie: String::new(),
            dir,
        };
        let login = json!({"username":"u","password":"test-password-123"});
        let answer = app.send("POST", "/api/login", Some(login)).await;
        app.cookie = answer.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        app
    }

    /// An app whose only source is this calendar, already synced.
    async fn with(calendar: String) -> Self {
        let app = Self::new().await;
        let source: Source = sqlx::query_as(
            "INSERT INTO sources (kind, name, config) VALUES ('ics', 'Agenda', $1) RETURNING *",
        )
        .bind(json!({ "url": serve(calendar) }).to_string())
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
        let done = app.state.engine.sync_source(&source).await;
        assert_eq!((done.error, done.failed), (None, 0));
        app
    }

    /// The same source, whose calendar is now this one, synced again.
    async fn resync(&self, calendar: String) {
        let source: Source = sqlx::query_as("UPDATE sources SET config = $1 RETURNING *")
            .bind(json!({ "url": serve(calendar) }).to_string())
            .fetch_one(&self.state.pool)
            .await
            .unwrap();
        let done = self.state.engine.sync_source(&source).await;
        assert_eq!((done.error, done.failed), (None, 0));
    }

    async fn get(&self, uri: &str) -> Value {
        let answer = self.send("GET", uri, None).await;
        assert_eq!(answer.status(), StatusCode::OK);
        let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn unsupported_repeats(&self) -> Value {
        self.get("/api/sources").await[0]["unsupported_repeats"].clone()
    }

    async fn send(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> axum::http::Response<Body> {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, &self.cookie)
            .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
            .unwrap();
        router(self.state.clone()).oneshot(request).await.unwrap()
    }

    /// (title, start, end) of the agenda of a period, on the clock of Zurich.
    async fn agenda(&self, from: &str, to: &str) -> Vec<(String, String, String)> {
        let answer = self
            .send("GET", &format!("/api/events?from={from}&to={to}"), None)
            .await;
        assert_eq!(answer.status(), StatusCode::OK);
        let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        let events: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
        let local = |at: &Value| {
            at.as_str().map_or(String::new(), |at| {
                DateTime::parse_from_rfc3339(at)
                    .unwrap()
                    .with_timezone(&ZURICH)
                    .format("%a %-d %b %H:%M")
                    .to_string()
            })
        };
        events
            .iter()
            .map(|e| {
                (
                    e["title"].as_str().unwrap().to_string(),
                    local(&e["occurrence_start"]),
                    local(&e["occurrence_end"]),
                )
            })
            .collect()
    }

    async fn starts(&self, from: &str, to: &str) -> Vec<String> {
        let agenda = self.agenda(from, to).await;
        agenda.into_iter().map(|(_, start, _)| start).collect()
    }

    async fn export(&self) -> String {
        let answer = self
            .send("GET", "/cal/test-calendar-token/helvyx.ics", None)
            .await;
        assert_eq!(answer.status(), StatusCode::OK);
        let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    async fn zones(&self) -> Vec<Option<String>> {
        sqlx::query_scalar("SELECT to_jsonb(e)->>'rrule_tz' FROM events e ORDER BY uid")
            .fetch_all(&self.state.pool)
            .await
            .unwrap()
    }
}

fn utc(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, month, day, hour, minute, 0)
        .unwrap()
}

#[tokio::test]
async fn an_evening_in_new_york_is_the_next_day_in_zurich_every_week() {
    let app = App::with(calendar(&[CALL])).await;
    assert_eq!(
        app.starts("2027-01-01", "2027-03-01").await,
        [
            "Tue 5 Jan 02:00",
            "Tue 12 Jan 02:00",
            "Tue 19 Jan 02:00",
            "Tue 26 Jan 02:00"
        ]
    );
}

#[tokio::test]
async fn a_new_york_morning_follows_the_clocks_of_new_york() {
    let app = App::with(calendar(&["UID:morning\r\nSUMMARY:Standup\r\n\
        DTSTART;TZID=America/New_York:20270301T100000\r\n\
        RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=5\r\n"]))
    .await;
    assert_eq!(
        app.starts("2027-03-01", "2027-04-10").await,
        [
            "Mon 1 Mar 16:00",
            "Mon 8 Mar 16:00",
            "Mon 15 Mar 15:00",
            "Mon 22 Mar 15:00",
            "Mon 29 Mar 16:00"
        ]
    );
}

#[tokio::test]
async fn a_utc_series_keeps_its_utc_hour() {
    let app = App::with(calendar(&["UID:utc\r\nSUMMARY:Sync\r\n\
        DTSTART:20270322T080000Z\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\n"]))
    .await;
    assert_eq!(
        app.starts("2027-03-01", "2027-05-01").await,
        ["Mon 22 Mar 09:00", "Mon 29 Mar 10:00"]
    );
}

/// The night of 13 March is one hour shorter in New York, not in Zurich.
#[tokio::test]
async fn an_occurrence_ends_on_the_clock_of_its_series() {
    let app = App::with(calendar(&["UID:night\r\nSUMMARY:Night\r\n\
        DTSTART;TZID=America/New_York:20270306T220000\r\n\
        DTEND;TZID=America/New_York:20270307T060000\r\n\
        RRULE:FREQ=WEEKLY;COUNT=2\r\n"]))
    .await;
    let ends: Vec<String> = app
        .agenda("2027-03-01", "2027-04-01")
        .await
        .into_iter()
        .map(|(_, _, end)| end)
        .collect();
    assert_eq!(ends, ["Sun 7 Mar 12:00", "Sun 14 Mar 11:00"]);
}

#[tokio::test]
async fn deleted_and_moved_occurrences_leave_their_slot() {
    for exdate in [
        "EXDATE;TZID=America/New_York:20270111T200000",
        "EXDATE;VALUE=DATE:20270111",
    ] {
        let series = format!("{CALL}{exdate}\r\n");
        let moved = "UID:tz-example-1\r\nSUMMARY:Moved\r\n\
            RECURRENCE-ID;TZID=America/New_York:20270118T200000\r\n\
            DTSTART;TZID=America/New_York:20270120T090000\r\n";
        let app = App::with(calendar(&[&series, moved])).await;
        let expected = ["Tue 5 Jan 02:00", "Wed 20 Jan 15:00", "Tue 26 Jan 02:00"];
        assert_eq!(
            app.starts("2027-01-01", "2027-03-01").await,
            expected,
            "{exdate}"
        );
        // The exported calendar, read again, gives the same dates.
        let again = App::with(app.export().await).await;
        assert_eq!(
            again.agenda("2027-01-01", "2027-03-01").await,
            app.agenda("2027-01-01", "2027-03-01").await,
            "{exdate}"
        );
    }
}

#[tokio::test]
async fn the_reminder_and_the_digest_use_the_same_instant() {
    let app = App::with(calendar(&[CALL])).await;
    let (pool, notifier) = (&app.state.pool, &app.state.notifier);
    // The sync queues reminders and the digest on the real clock: start from none.
    sqlx::query("DELETE FROM notifications")
        .execute(pool)
        .await
        .unwrap();
    // Half an hour before Monday 11 January 02:00, the wrong day.
    let remind = async |now| {
        enqueue_event_reminders_at(pool, notifier, "https://helvyx.example.test", now)
            .await
            .unwrap()
    };
    assert_eq!(remind(utc(1, 11, 0, 40)).await, 0);
    assert_eq!(remind(utc(1, 12, 0, 40)).await, 1);
    let at: DateTime<Utc> =
        sqlx::query_scalar("SELECT occurrence_start FROM notifications WHERE kind = 'event'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(at, utc(1, 12, 1, 0));

    let digest = async |now| {
        build_digest(pool, ZURICH, &KindSettings::default(), now)
            .await
            .unwrap()
            .map(|d| d.body)
    };
    assert_eq!(digest(utc(1, 11, 6, 0)).await, None);
    assert_eq!(
        digest(utc(1, 12, 6, 0)).await.as_deref(),
        Some("Calendar:\n• 02:00 Call")
    );
}

/// Sundays 20:00 in New York are Mondays in Zurich: one hour on each Monday, none on the Sundays.
#[tokio::test]
async fn statistics_count_each_occurrence_on_its_own_day() {
    let app = App::with(calendar(&["UID:sunday\r\nSUMMARY:Class\r\n\
        DTSTART;TZID=America/New_York:20270103T200000\r\n\
        DTEND;TZID=America/New_York:20270103T210000\r\n\
        RRULE:FREQ=WEEKLY;BYDAY=SU;COUNT=2\r\n"]))
    .await;
    // The page gives the hours of seven days: from Sunday 3 January, then from Sunday 10.
    let mut days = Vec::new();
    for sunday in [3, 10] {
        let now = utc(1, sunday, 12, 0);
        let period = helvyx_core::stats::Period::Days7;
        let stats = helvyx_core::stats::compute(&app.state.pool, ZURICH, now, period, &|_| None)
            .await
            .unwrap();
        days.extend(
            stats
                .coming
                .days
                .value
                .into_iter()
                .map(|d| (d.day.to_string(), d.hours)),
        );
    }
    let expected: Vec<(String, f64)> = (3..17)
        .map(|day| {
            (
                format!("2027-01-{day:02}"),
                if day == 4 || day == 11 { 1.0 } else { 0.0 },
            )
        })
        .collect();
    assert_eq!(days, expected);
}

#[tokio::test]
async fn export_then_import_gives_the_same_dates() {
    let app = App::with(calendar(&[
        CALL,
        "UID:windows\r\nSUMMARY:Outlook\r\n\
         DTSTART;TZID=Eastern Standard Time:20270301T100000\r\nRRULE:FREQ=WEEKLY;COUNT=5\r\n",
        "UID:utc\r\nSUMMARY:Sync\r\nDTSTART:20270322T080000Z\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n",
        "UID:floating\r\nSUMMARY:Local\r\nDTSTART:20270322T080000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n",
    ]))
    .await;
    let out = app.export().await;
    for line in [
        "DTSTART;TZID=America/New_York:20270104T200000\r\n",
        "DTSTART:20270322T080000Z\r\n",
        "DTSTART;TZID=Europe/Zurich:20270322T080000\r\n",
    ] {
        assert!(out.contains(line), "{line}{out}");
    }
    // One description per zone used, each written once.
    for zone in ["America/New_York", "Europe/Zurich"] {
        let block = format!("BEGIN:VTIMEZONE\r\nTZID:{zone}\r\n");
        assert_eq!(out.matches(&block).count(), 1, "{zone}\n{out}");
    }
    let before = app.agenda("2027-01-01", "2027-05-01").await;
    assert_eq!(before.len(), 15);
    let again = App::with(out).await;
    assert_eq!(again.agenda("2027-01-01", "2027-05-01").await, before);
}

#[tokio::test]
async fn the_zone_is_stored_by_its_iana_name_or_left_empty() {
    let app = App::with(calendar(&[
        "UID:a\r\nDTSTART;TZID=America/New_York:20270104T200000\r\n",
        "UID:b\r\nDTSTART;TZID=Eastern Standard Time:20270104T200000\r\n",
        "UID:c\r\nDTSTART:20270104T200000Z\r\n",
        "UID:d\r\nDTSTART:20270104T200000\r\n",
        "UID:e\r\nDTSTART;TZID=Nowhere Standard Time:20270104T200000\r\n",
        "UID:f\r\nDTSTART;VALUE=DATE:20270104\r\n",
    ]))
    .await;
    let name = |n: &str| Some(n.to_string());
    assert_eq!(
        app.zones().await,
        [
            name("America/New_York"),
            name("America/New_York"),
            name("UTC"),
            None,
            None,
            None
        ]
    );
}

/// Passes before the fix too: events made in Helvyx must not change.
#[tokio::test]
async fn an_event_made_in_helvyx_keeps_the_hour_of_the_user() {
    let app = App::new().await;
    let event = json!({
        "title": "Piano", "start_at": "2027-03-22T08:00:00Z", "end_at": "2027-03-22T09:00:00Z",
        "rrule": "FREQ=WEEKLY;COUNT=2"
    });
    let answer = app.send("POST", "/api/events", Some(event)).await;
    assert_eq!(answer.status(), StatusCode::CREATED);
    assert_eq!(
        app.starts("2027-03-01", "2027-05-01").await,
        ["Mon 22 Mar 09:00", "Mon 29 Mar 09:00"]
    );
    assert_eq!(app.zones().await, [None]);
    let out = app.export().await;
    assert!(
        out.contains("DTSTART;TZID=Europe/Zurich:20270322T090000\r\n"),
        "{out}"
    );
}

/// Twice a day: a rule Helvyx cannot read.
const TWICE: &str = "UID:twice\r\nSUMMARY:Stand-up\r\n\
    DTSTART;TZID=Europe/Zurich:20270104T090000\r\n\
    RRULE:FREQ=DAILY;BYHOUR=9,14\r\n";

#[tokio::test]
async fn an_unread_rule_shows_and_reminds_its_first_date_only() {
    let app = App::with(calendar(&[TWICE])).await;
    assert_eq!(
        app.starts("2027-01-01", "2027-02-01").await,
        ["Mon 4 Jan 09:00"]
    );
    let events = app.get("/api/events?from=2027-01-01&to=2027-02-01").await;
    assert_eq!(events[0]["rrule_supported"], false);

    let pool = &app.state.pool;
    sqlx::query("DELETE FROM notifications")
        .execute(pool)
        .await
        .unwrap();
    // 08:40 in Zurich, each day of the week.
    for day in 4..=10 {
        enqueue_event_reminders_at(
            pool,
            &app.state.notifier,
            "https://helvyx.example.test",
            utc(1, day, 7, 40),
        )
        .await
        .unwrap();
    }
    let reminded: Vec<DateTime<Utc>> =
        sqlx::query_scalar("SELECT occurrence_start FROM notifications WHERE kind = 'event'")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(reminded, [utc(1, 4, 8, 0)]);
}

#[tokio::test]
async fn a_source_counts_the_repeats_it_cannot_read() {
    // Dates given one by one as periods, without a rule and next to one that is read.
    let dates = "UID:dates\r\nSUMMARY:Dates\r\nDTSTART:20270104T080000Z\r\n\
        RDATE;VALUE=PERIOD:20270106T080000Z/PT1H,20270113T080000Z/PT1H\r\n";
    let both = "UID:both\r\nSUMMARY:Both\r\nDTSTART:20270104T080000Z\r\n\
        RRULE:FREQ=WEEKLY;COUNT=2\r\nRDATE;VALUE=PERIOD:20270106T080000Z/PT2H\r\n";
    let app = App::with(calendar(&[TWICE, dates, both, CALL])).await;
    assert_eq!(app.unsupported_repeats().await, 3);
    let events = app.get("/api/events?from=2027-01-04&to=2027-01-06").await;
    let mut supported: Vec<(&str, bool)> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["title"].as_str().unwrap(),
                e["rrule_supported"].as_bool().unwrap(),
            )
        })
        .collect();
    supported.sort();
    assert_eq!(
        supported,
        [
            ("Both", false),
            ("Call", true),
            ("Dates", false),
            ("Stand-up", false)
        ]
    );

    // An event in the trash is not shown: nothing to warn about.
    sqlx::query("UPDATE events SET trashed_at = now() WHERE uid = 'both'")
        .execute(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(app.unsupported_repeats().await, 2);
    sqlx::query("UPDATE events SET trashed_at = NULL")
        .execute(&app.state.pool)
        .await
        .unwrap();

    // The calendar now writes rules that Helvyx reads.
    let readable = TWICE.replace(";BYHOUR=9,14", "");
    let dates = dates.replace(
        "RDATE;VALUE=PERIOD:20270106T080000Z/PT1H,20270113T080000Z/PT1H\r\n",
        "",
    );
    let both = both.replace("RDATE;VALUE=PERIOD:20270106T080000Z/PT2H\r\n", "");
    app.resync(calendar(&[&readable, &dates, &both, CALL]))
        .await;
    assert_eq!(app.unsupported_repeats().await, 0);
}
