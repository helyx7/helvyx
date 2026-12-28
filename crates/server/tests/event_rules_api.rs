//! The repeat rules and the extra dates (`RDATE`) that Helvyx reads (#143): the Agenda, the reminders, the digest,
//! the statistics and the exported calendar give the same dates. The user is in Zurich.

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
            "helvyx-event-rules-{}-{}",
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
}

fn utc(month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, month, day, hour, minute, 0)
        .unwrap()
}

/// Starts reminded of when the clock passes 20 minutes before each hour of these days of March 2027.
async fn reminded(app: &App, days: std::ops::RangeInclusive<u32>) -> Vec<DateTime<Utc>> {
    let pool = &app.state.pool;
    // The sync queues reminders on the real clock: start from none.
    sqlx::query("DELETE FROM notifications")
        .execute(pool)
        .await
        .unwrap();
    for (day, hour) in days.flat_map(|day| (0..24).map(move |hour| (day, hour))) {
        let now = utc(3, day, hour, 40);
        enqueue_event_reminders_at(
            pool,
            &app.state.notifier,
            "https://helvyx.example.test",
            now,
        )
        .await
        .unwrap();
    }
    sqlx::query_scalar(
        "SELECT occurrence_start FROM notifications WHERE kind = 'event' ORDER BY occurrence_start",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The days of March 2027 whose morning digest has an event.
async fn digests(app: &App, days: std::ops::RangeInclusive<u32>) -> Vec<u32> {
    let mut found = Vec::new();
    for day in days {
        let kinds = KindSettings::default();
        let digest = build_digest(&app.state.pool, ZURICH, &kinds, utc(3, day, 5, 0)).await;
        if digest.unwrap().is_some() {
            found.push(day);
        }
    }
    found
}

/// The days with hours in the statistics, among the seven from this one of March 2027.
async fn counted(app: &App, day: u32) -> Vec<(String, f64)> {
    let period = helvyx_core::stats::Period::Days7;
    let now = utc(3, day, 1, 0);
    let stats = helvyx_core::stats::compute(&app.state.pool, ZURICH, now, period, &|_| None)
        .await
        .unwrap();
    assert_eq!(stats.unread_series, 0);
    let days = stats.coming.days.value.into_iter();
    days.filter(|d| d.hours > 0.0)
        .map(|d| (d.day.to_string(), d.hours))
        .collect()
}

/// Every reader gives these starts (Agenda, on the clock of Zurich), and so does the exported calendar read again.
async fn same_everywhere(
    event: &str,
    starts: &[&str],
    days: &[u32],
    hour_utc: impl Fn(u32) -> u32,
) {
    let app = App::with(calendar(&[event])).await;
    assert_eq!(app.starts("2027-03-01", "2027-03-22").await, starts);
    let events = app.get("/api/events?from=2027-03-01&to=2027-03-22").await;
    for event in events.as_array().unwrap() {
        assert_eq!(
            (&event["rrule_supported"], &event["recurring"]),
            (&json!(true), &json!(true))
        );
    }
    assert_eq!(app.unsupported_repeats().await, 0);
    let instants: Vec<_> = days
        .iter()
        .map(|day| utc(3, *day, hour_utc(*day), 0))
        .collect();
    assert_eq!(reminded(&app, 1..=21).await, instants);
    assert_eq!(digests(&app, 1..=21).await, days);
    let mut hours = Vec::new();
    for week in [1, 8, 15] {
        hours.extend(counted(&app, week).await);
    }
    let one_hour: Vec<_> = days
        .iter()
        .map(|d| (format!("2027-03-{d:02}"), 1.0))
        .collect();
    assert_eq!(hours, one_hour);

    let again = App::with(app.export().await).await;
    assert_eq!(
        again.agenda("2027-01-01", "2027-12-31").await,
        app.agenda("2027-01-01", "2027-12-31").await
    );
    assert_eq!(again.unsupported_repeats().await, 0);
}

/// 9:00 in New York is 14:00 UTC, then 13:00 from 14 March.
fn new_york_morning(day: u32) -> u32 {
    if day < 14 { 14 } else { 13 }
}

#[tokio::test]
async fn working_days_are_the_same_everywhere_over_a_clock_change() {
    same_everywhere(
        "UID:workdays\r\nSUMMARY:Stand-up\r\nDTSTART;TZID=America/New_York:20270311T090000\r\n\
         DTEND;TZID=America/New_York:20270311T100000\r\n\
         RRULE:FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR;COUNT=4\r\n",
        &[
            "Thu 11 Mar 15:00",
            "Fri 12 Mar 15:00",
            "Mon 15 Mar 14:00",
            "Tue 16 Mar 14:00",
        ],
        &[11, 12, 15, 16],
        new_york_morning,
    )
    .await;
}

#[tokio::test]
async fn extra_dates_join_the_rule_without_doubles_nor_deleted_dates() {
    // The rule gives 1, 8 and 15 March. RDATE repeats the 15th and adds the 3rd, 17th and 18th; EXDATE takes the
    // 8th, a date of the rule, and the 18th, an extra one.
    same_everywhere(
        "UID:extra\r\nSUMMARY:Class\r\nDTSTART;TZID=America/New_York:20270301T090000\r\n\
         DTEND;TZID=America/New_York:20270301T100000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n\
         RDATE;TZID=America/New_York:20270303T090000,20270315T090000\r\n\
         RDATE;VALUE=DATE:20270317\r\nRDATE:20270318T130000Z\r\n\
         EXDATE;TZID=America/New_York:20270308T090000,20270318T090000\r\n",
        &[
            "Mon 1 Mar 15:00",
            "Wed 3 Mar 15:00",
            "Mon 15 Mar 14:00",
            "Wed 17 Mar 14:00",
        ],
        &[1, 3, 15, 17],
        new_york_morning,
    )
    .await;
}

#[tokio::test]
async fn extra_dates_without_a_rule_are_a_series() {
    // One of them comes before the start, one was moved to another day.
    let dates = "UID:dates\r\nSUMMARY:Club\r\nDTSTART:20270309T140000Z\r\nDTEND:20270309T150000Z\r\n\
        RDATE:20270302T140000Z,20270311T140000Z\r\n";
    same_everywhere(
        dates,
        &["Tue 2 Mar 15:00", "Tue 9 Mar 15:00", "Thu 11 Mar 15:00"],
        &[2, 9, 11],
        |_| 14,
    )
    .await;
    let moved = "UID:dates\r\nSUMMARY:Moved\r\nRECURRENCE-ID:20270311T140000Z\r\nDTSTART:20270312T140000Z\r\n";
    let app = App::with(calendar(&[dates, moved])).await;
    let starts = app.starts("2027-03-01", "2027-03-22").await;
    assert_eq!(
        starts,
        ["Tue 2 Mar 15:00", "Tue 9 Mar 15:00", "Fri 12 Mar 15:00"]
    );
    let again = App::with(app.export().await).await;
    assert_eq!(again.starts("2027-03-01", "2027-03-22").await, starts);
}

#[tokio::test]
async fn whole_days_have_extra_dates_too() {
    let app = App::with(calendar(&[
        "UID:days\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20270326\r\n\
         RRULE:FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3\r\nRDATE;VALUE=DATE:20270329,20270502\r\n\
         EXDATE;VALUE=DATE:20270430\r\n",
    ]))
    .await;
    // Clocks change on 28 March in Zurich: each one still starts at midnight.
    let starts = [
        "Fri 26 Mar 00:00",
        "Mon 29 Mar 00:00",
        "Wed 31 Mar 00:00",
        "Sun 2 May 00:00",
    ];
    assert_eq!(app.starts("2027-03-01", "2027-06-01").await, starts);
    let again = App::with(app.export().await).await;
    assert_eq!(again.starts("2027-03-01", "2027-06-01").await, starts);
}

/// The instants of 2027 the Agenda gives, and those of the exported calendar read again.
async fn instants_and_again(events: &[&str]) -> (Vec<String>, Vec<String>, String) {
    let app = App::with(calendar(events)).await;
    let out = app.export().await;
    let again = App::with(out.clone()).await;
    let read = async |app: &App| -> Vec<String> {
        let events = app.get("/api/events?from=2027-01-01&to=2027-12-31").await;
        let events = events.as_array().unwrap().iter();
        events
            .map(|e| e["occurrence_start"].as_str().unwrap().to_string())
            .collect()
    };
    (read(&app).await, read(&again).await, out)
}

/// A day deleted or moved by its date takes the extra date of that day, which has its own time.
#[tokio::test]
async fn an_extra_date_of_a_deleted_day_does_not_come_back_after_an_export() {
    // Mondays at 9:00, and Wednesday 3 March at 17:00.
    let series = "UID:s\r\nSUMMARY:Class\r\nDTSTART;TZID=Europe/Zurich:20270301T090000\r\n\
        RRULE:FREQ=WEEKLY;COUNT=2\r\nRDATE;TZID=Europe/Zurich:20270303T170000\r\n";
    let deleted = format!("{series}EXDATE;VALUE=DATE:20270303\r\n");
    let (first, again, out) = instants_and_again(&[&deleted]).await;
    assert_eq!(first, ["2027-03-01T08:00:00Z", "2027-03-08T08:00:00Z"]);
    assert_eq!(again, first, "{out}");
    assert!(
        out.contains("EXDATE;TZID=Europe/Zurich:20270303T170000\r\n"),
        "{out}"
    );

    let moved = "UID:s\r\nSUMMARY:Moved\r\nRECURRENCE-ID;VALUE=DATE:20270303\r\n\
        DTSTART;TZID=Europe/Zurich:20270304T100000\r\n";
    let (first, again, out) = instants_and_again(&[series, moved]).await;
    assert_eq!(
        first,
        [
            "2027-03-01T08:00:00Z",
            "2027-03-04T09:00:00Z",
            "2027-03-08T08:00:00Z"
        ]
    );
    assert_eq!(again, first, "{out}");
    // The slot is the one of the extra date, or another reader shows both.
    assert!(
        out.contains("RECURRENCE-ID;TZID=Europe/Zurich:20270303T170000\r\n"),
        "{out}"
    );
}

/// 02:30 happens twice on 31 October in Zurich: 00:30 UTC, then 01:30 UTC.
#[tokio::test]
async fn an_extra_date_in_the_repeated_hour_of_autumn_keeps_its_instant() {
    let series = "UID:s\r\nSUMMARY:Night\r\nDTSTART;TZID=Europe/Zurich:20271029T023000\r\n\
        RDATE:20271031T013000Z\r\n";
    let (first, again, out) = instants_and_again(&[series]).await;
    assert_eq!(first, ["2027-10-29T00:30:00Z", "2027-10-31T01:30:00Z"]);
    assert_eq!(again, first, "{out}");
    // Deleted or moved, the second one leaves the first one alone.
    let both = format!("{series}RDATE:20271031T003000Z\r\n");
    let deleted = format!("{both}EXDATE:20271031T013000Z\r\n");
    let (first, again, out) = instants_and_again(&[&deleted]).await;
    assert_eq!(first, ["2027-10-29T00:30:00Z", "2027-10-31T00:30:00Z"]);
    assert_eq!(again, first, "{out}");
    let moved =
        "UID:s\r\nSUMMARY:Moved\r\nRECURRENCE-ID:20271031T013000Z\r\nDTSTART:20271101T080000Z\r\n";
    let (first, again, out) = instants_and_again(&[&both, moved]).await;
    assert_eq!(
        first,
        [
            "2027-10-29T00:30:00Z",
            "2027-10-31T00:30:00Z",
            "2027-11-01T08:00:00Z"
        ]
    );
    assert_eq!(again, first, "{out}");
}

#[tokio::test]
async fn what_is_still_unread_keeps_its_mark_and_the_dates_that_are_known() {
    let end = "SUMMARY:Class\r\nDTSTART:20270301T140000Z\r\n";
    let rule =
        format!("UID:rule\r\n{end}RRULE:FREQ=DAILY;BYHOUR=9,14\r\nRDATE:20270303T140000Z\r\n");
    let period = format!(
        "UID:period\r\n{end}RDATE;VALUE=PERIOD:20270304T140000Z/PT2H\r\nRDATE:20270305T140000Z\r\n"
    );
    let app = App::with(calendar(&[&rule, &period])).await;
    assert_eq!(app.unsupported_repeats().await, 2);
    let events = app.get("/api/events?from=2027-03-01&to=2027-03-22").await;
    assert!(
        events
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["rrule_supported"] == false)
    );
    assert_eq!(
        app.starts("2027-03-01", "2027-03-22").await,
        [
            "Mon 1 Mar 15:00",
            "Mon 1 Mar 15:00",
            "Wed 3 Mar 15:00",
            "Fri 5 Mar 15:00"
        ]
    );
}

/// A new list of extra dates replaces the old one, with its reminders.
#[tokio::test]
async fn a_calendar_that_changes_its_extra_dates_is_followed() {
    let event = |rdate: &str| {
        calendar(&[&format!(
            "UID:s\r\nSUMMARY:Class\r\nDTSTART:20270301T140000Z\r\n{rdate}"
        )])
    };
    let app = App::with(event("RDATE:20270303T140000Z\r\n")).await;
    assert_eq!(reminded(&app, 3..=3).await, [utc(3, 3, 14, 0)]);
    app.resync(event("RDATE:20270304T140000Z\r\n")).await;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE kind = 'event' AND status = 'pending'",
    )
    .fetch_one(&app.state.pool)
    .await
    .unwrap();
    assert_eq!(waiting, 0);
    assert_eq!(
        app.starts("2027-03-02", "2027-03-22").await,
        ["Thu 4 Mar 15:00"]
    );
    app.resync(event("")).await;
    assert!(app.starts("2027-03-02", "2027-03-22").await.is_empty());
}
