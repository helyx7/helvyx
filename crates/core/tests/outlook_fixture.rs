//! Outlook-style calendar (synthetic, anonymised) for the iCalendar migration (#36).
//!
//! Tests that pass today pin what the parser already does. Tests marked
//! `#[ignore]` describe what is still missing: `cargo test -- --ignored` lists them.

use chrono::{DateTime, Duration, TimeZone, Utc};
use helvyx_core::ics::{IcsEvent, parse};
use helvyx_core::recurrence::RRule;

const FIXTURE: &str = include_str!("fixtures/outlook.ics");
const SERIES: &str = "series-cours@example.com";

fn events() -> Vec<IcsEvent> {
    parse(FIXTURE, chrono_tz::Europe::Berlin).events
}

fn one<'a>(evs: &'a [IcsEvent], uid: &str) -> &'a IcsEvent {
    evs.iter()
        .find(|e| e.uid == uid)
        .unwrap_or_else(|| panic!("no event {uid}"))
}

fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
}

#[test]
fn every_vevent_is_read_and_none_is_rejected() {
    let parsed = parse(FIXTURE, chrono_tz::Europe::Berlin);
    assert!(parsed.rejected_uids.is_empty());
    assert_eq!(parsed.rejected_without_uid, 0);
    for uid in [
        SERIES,
        "annule@example.com",
        "duree@example.com",
        "journee@example.com",
        "utc@example.com",
    ] {
        one(&parsed.events, uid);
    }
}

#[test]
fn series_master_keeps_rrule_and_windows_zone_time() {
    // 10:00 Berlin in November (UTC+1) is 09:00Z; the VTIMEZONE block is not an event.
    let evs = events();
    let master = evs
        .iter()
        .find(|e| e.uid == SERIES && e.recurrence_id.is_none())
        .unwrap();
    assert_eq!(master.start, utc(2026, 11, 2, 9, 0));
    assert_eq!(master.end, Some(utc(2026, 11, 2, 10, 0)));
    assert_eq!(master.rrule.as_deref(), Some("FREQ=WEEKLY;COUNT=6"));
    // The Windows name is kept as its IANA name.
    assert_eq!(master.rrule_tz, Some(chrono_tz::Europe::Berlin));
    assert!(!master.all_day);
}

#[test]
fn weekly_rule_expands_to_six_mondays() {
    let rule = RRule::parse("FREQ=WEEKLY;COUNT=6", chrono_tz::Europe::Berlin).unwrap();
    let starts = rule.occurrences(
        utc(2026, 11, 2, 9, 0),
        Duration::hours(1),
        chrono_tz::Europe::Berlin,
        utc(2026, 10, 1, 0, 0),
        utc(2027, 1, 1, 0, 0),
        100,
    );
    assert_eq!(starts.len(), 6);
    assert_eq!(starts[0], utc(2026, 11, 2, 9, 0));
    assert_eq!(starts[5], utc(2026, 12, 7, 9, 0));
}

#[test]
fn summary_location_and_description_are_unescaped_and_unfolded() {
    let evs = events();
    let master = one(&evs, SERIES);
    assert_eq!(master.title, "Cours, algorithmique; salle B");
    assert_eq!(master.location.as_deref(), Some("Salle B, bâtiment 2"));
    assert_eq!(
        master.description.as_deref(),
        Some(
            "Apporter le livre et la calculatrice. Ce texte est une ligne tres longue pour \
             tester le pliage des lignes selon la RFC 5545, il doit etre replie sur plusieurs \
             lignes, puis relu a la lecture.\nDeuxieme ligne."
        ),
    );
}

#[test]
fn cancelled_event_is_flagged_not_dropped() {
    let evs = events();
    assert!(one(&evs, "annule@example.com").cancelled);
    assert!(!one(&evs, "utc@example.com").cancelled);
}

#[test]
fn all_day_event_spans_its_days_with_exclusive_end() {
    // DTEND is exclusive: 24 to 26 December is two days, stored as midnight Berlin (23:00Z).
    let evs = events();
    let day = one(&evs, "journee@example.com");
    assert!(day.all_day);
    assert_eq!(day.start, utc(2026, 12, 23, 23, 0));
    assert_eq!(day.end, Some(utc(2026, 12, 25, 23, 0)));
}

#[test]
fn utc_event_keeps_its_instants() {
    let evs = events();
    let e = one(&evs, "utc@example.com");
    assert_eq!(e.start, utc(2026, 11, 10, 9, 0));
    assert_eq!(e.end, Some(utc(2026, 11, 10, 10, 0)));
    assert!(!e.all_day);
}

#[test]
fn moved_occurrence_is_shown_at_its_new_time() {
    // 16 Nov moved from 10:00 to 14:00 Berlin: 13:00Z, its own event; its
    // original slot (09:00Z) is deleted from the series.
    let evs = events();
    let moved = one(&evs, &format!("{SERIES}#20261116T090000Z"));
    assert_eq!(moved.start, utc(2026, 11, 16, 13, 0));
    assert!(one(&evs, SERIES).exdates.contains(&utc(2026, 11, 16, 9, 0)));
}

#[test]
fn duration_sets_the_end() {
    // 13:00 Berlin + PT1H30M = 12:00Z + 90 min.
    let evs = events();
    let e = one(&evs, "duree@example.com");
    assert_eq!(e.end, Some(e.start + Duration::minutes(90)));
}

#[test]
fn exdate_removes_two_occurrences() {
    // 9 and 23 Nov, 10:00 Berlin (CET) = 09:00Z.
    let evs = events();
    let series = one(&evs, SERIES);
    assert!(series.exdates.contains(&utc(2026, 11, 9, 9, 0)));
    assert!(series.exdates.contains(&utc(2026, 11, 23, 9, 0)));
}
