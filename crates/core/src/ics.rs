use crate::lang::tr;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;

#[derive(Debug, Clone)]
pub struct IcsEvent {
    pub uid: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: DateTime<Utc>,
    pub end: Option<DateTime<Utc>>,
    pub all_day: bool,
    pub rrule: Option<String>,
    /// Zone of DTSTART, which the series is repeated in: its `TZID`, or UTC for a `…Z` time.
    /// `None` (whole day, no known zone): the user's.
    pub rrule_tz: Option<Tz>,
    /// `RDATE`: extra dates given one by one, in order.
    pub rdates: Vec<DateTime<Utc>>,
    /// Some `RDATE` could not be read (a period): it is reported (#143).
    pub has_rdate: bool,
    /// `STATUS:CANCELLED`: the organiser cancelled it.
    pub cancelled: bool,
    /// `RECURRENCE-ID`: this VEVENT moves or cancels the occurrence of the series
    /// that starts at this instant (`uid` of a moved one is `<UID>#<instant>`).
    pub recurrence_id: Option<DateTime<Utc>>,
    /// The RECURRENCE-ID was a date (`VALUE=DATE`): it names a whole day.
    pub recurrence_is_date: bool,
    /// `SEQUENCE`: revision of the event; the highest one of several overrides wins.
    pub sequence: i64,
    /// `EXDATE`: occurrences of the series that were deleted.
    pub exdates: Vec<DateTime<Utc>>,
    /// `EXDATE;VALUE=DATE`: deleted days (any occurrence on that day).
    pub exdate_days: Vec<NaiveDate>,
}

#[derive(Default)]
struct Raw {
    uid: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    dtstart: Option<(String, Vec<String>)>,
    dtend: Option<(String, Vec<String>)>,
    duration: Option<String>,
    rrule: Option<String>,
    rdates: Vec<(String, Vec<String>)>,
    status: Option<String>,
    recurrence_id: Option<(String, Vec<String>)>,
    exdates: Vec<(String, Vec<String>)>,
    sequence: Option<i64>,
}

impl Raw {
    fn set(&mut self, key: &str, value: &str) {
        let mut parts = key.split(';');
        let name = parts.next().unwrap_or("").to_ascii_uppercase();
        let params: Vec<String> = parts.map(|p| p.to_string()).collect();
        match name.as_str() {
            "UID" => self.uid = Some(value.to_string()),
            "SUMMARY" => self.summary = Some(unescape(value)),
            "DESCRIPTION" => self.description = Some(unescape(value)),
            "LOCATION" => self.location = Some(unescape(value)),
            "DTSTART" => self.dtstart = Some((value.to_string(), params)),
            "DTEND" => self.dtend = Some((value.to_string(), params)),
            "DURATION" => self.duration = Some(value.trim().to_string()),
            "RRULE" => self.rrule = Some(value.to_string()),
            "RDATE" => self.rdates.extend(
                value
                    .split(',')
                    .filter(|v| !v.trim().is_empty())
                    .map(|v| (v.to_string(), params.clone())),
            ),
            "SEQUENCE" => self.sequence = value.trim().parse().ok(),
            "STATUS" => self.status = Some(value.trim().to_ascii_uppercase()),
            "RECURRENCE-ID" => {
                self.recurrence_id = Some((value.trim().to_string(), params.clone()))
            }
            // One line can hold several dates, comma-separated.
            "EXDATE" => self
                .exdates
                .extend(value.split(',').map(|v| (v.to_string(), params.clone()))),
            _ => {}
        }
    }

    fn into_event(self, default_tz: Tz) -> Option<IcsEvent> {
        let (raw_start, start_params) = self.dtstart?;
        let (start, all_day) = parse_dt(&raw_start, &start_params, default_tz)?;
        let recurrence_is_date = self
            .recurrence_id
            .as_ref()
            .is_some_and(|(v, p)| is_date_value(v, p));
        let recurrence_id = match self.recurrence_id {
            Some((v, p)) => Some(parse_dt(&v, &p, default_tz)?.0),
            None => None,
        };
        // DTEND wins; an unreadable DTEND or DURATION leaves the end empty, the event is kept.
        let end = self
            .dtend
            .and_then(|(v, p)| parse_dt(&v, &p, default_tz).map(|(d, _)| d))
            .or_else(|| {
                let duration = parse_duration(self.duration.as_deref()?)?;
                // A whole-day duration on an all-day event ends at local midnight, so DST days stay right.
                if all_day && duration.num_seconds() > 0 && duration.num_seconds() % 86400 == 0 {
                    return all_day_end(start, duration.num_days(), default_tz);
                }
                start.checked_add_signed(duration)
            });
        let rrule_tz = (!all_day)
            .then(|| named_zone(&raw_start, &start_params))
            .flatten();
        let read: Vec<Option<DateTime<Utc>>> = self
            .rdates
            .iter()
            .map(|(v, p)| {
                let (at, is_date) = parse_dt(v, p, default_tz)?;
                match (all_day, is_date) {
                    // A whole day of a timed series: at its usual time.
                    (false, true) => {
                        let day = at.with_timezone(&default_tz).date_naive();
                        local_start_on(start, day, rrule_tz.unwrap_or(default_tz))
                    }
                    // A time in a series of whole days: that day.
                    (true, false) => parse_dt(v.trim().get(..8)?, &[], default_tz).map(|d| d.0),
                    _ => Some(at),
                }
            })
            .collect();
        let has_rdate = read.contains(&None);
        // Some calendars list the start too: it is no extra date.
        let mut rdates: Vec<_> = read.into_iter().flatten().filter(|d| *d != start).collect();
        rdates.sort_unstable();
        rdates.dedup();
        Some(IcsEvent {
            uid: self
                .uid
                .unwrap_or_else(|| format!("helvyx-{}", start.timestamp())),
            title: self
                .summary
                .unwrap_or_else(|| tr("(untitled)", "(sans titre)").into()),
            description: self.description,
            location: self.location,
            start,
            end,
            all_day,
            rrule: self.rrule,
            rrule_tz,
            rdates,
            has_rdate,
            cancelled: self.status.as_deref() == Some("CANCELLED"),
            recurrence_id,
            recurrence_is_date,
            sequence: self.sequence.unwrap_or(0),
            exdates: self
                .exdates
                .iter()
                .filter(|(v, p)| !is_date_value(v, p))
                .filter_map(|(v, p)| parse_dt(v, p, default_tz).map(|(d, _)| d))
                .collect(),
            exdate_days: self
                .exdates
                .iter()
                .filter(|(v, p)| is_date_value(v, p))
                .filter_map(|(v, _)| NaiveDate::parse_from_str(v.trim(), "%Y%m%d").ok())
                .collect(),
        })
    }
}

/// A moved occurrence is kept as `<master>#<original start>` (see `parse`): split it back.
// shortcut: a feed UID that itself ends in #<UTC stamp> is taken for a moved row; store a moved flag if a real feed does that.
pub fn split_moved_uid(uid: &str) -> (&str, Option<DateTime<Utc>>) {
    // The last '#' separates the stamp: a master UID may itself contain '#'.
    match uid.rsplit_once('#') {
        Some((master, stamp)) if !master.is_empty() => {
            match NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ") {
                Ok(naive) => (master, Some(Utc.from_utc_datetime(&naive))),
                Err(_) => (uid, None),
            }
        }
        _ => (uid, None),
    }
}

/// The series' local start time on `day`, in UTC (`None` if that local time does not exist).
fn local_start_on(start: DateTime<Utc>, day: NaiveDate, tz: Tz) -> Option<DateTime<Utc>> {
    let time = start.with_timezone(&tz).time();
    // A time inside a DST gap moves one hour later, as occurrences do (recurrence::to_utc).
    crate::recurrence::to_utc(tz, day.and_time(time))
}

/// End of the all-day span `start..end`: the local midnight nearest to `end`, so a 23 h or 25 h day stays one day.
/// Also puts right the ends stored as "start + n x 24 h".
pub fn whole_days_end(start: DateTime<Utc>, end: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
    let first = start.with_timezone(&tz).date_naive();
    let last = (end + Duration::hours(12)).with_timezone(&tz).date_naive();
    all_day_end(start, (last - first).num_days(), tz).unwrap_or(end)
}

/// End of an all-day event lasting `days` local days: local midnight of the day after, in UTC.
pub fn all_day_end(start: DateTime<Utc>, days: i64, tz: Tz) -> Option<DateTime<Utc>> {
    let first = start.with_timezone(&tz).date_naive();
    let last = first.checked_add_signed(Duration::try_days(days)?)?;
    match tz
        .from_local_datetime(&last.and_hms_opt(0, 0, 0)?)
        .earliest()
    {
        Some(local) => Some(local.with_timezone(&Utc)),
        // Midnight does not exist that day (a zone that switches at 00:00): keep the duration instead.
        None => start.checked_add_signed(Duration::try_days(days)?),
    }
}

/// RFC 5545 §3.3.6 duration for an event: `PnW`, or `PnDTnHnMnS` with any part
/// optional. No sign: a negative DURATION is refused.
fn parse_duration(value: &str) -> Option<Duration> {
    // RFC 5545 §3.3.6: a leading '+' is allowed, a '-' is refused (an event cannot end before it starts).
    let value = value.strip_prefix('+').unwrap_or(value);
    let body = value.strip_prefix('P')?;
    let (date, time) = match body.split_once('T') {
        Some((d, t)) if !t.is_empty() => (d, t),
        Some(_) => return None,
        None => (body, ""),
    };
    let mut total = Duration::zero();
    let mut units = Vec::new();
    for (part, allowed) in [(date, "WD"), (time, "HMS")] {
        let mut digits = String::new();
        for c in part.chars() {
            if c.is_ascii_digit() {
                digits.push(c);
                continue;
            }
            if !allowed.contains(c) || digits.is_empty() || units.contains(&c) {
                return None;
            }
            units.push(c);
            let n: i64 = digits.parse().ok()?;
            digits.clear();
            let piece = match c {
                'W' => Duration::try_weeks(n)?,
                'D' => Duration::try_days(n)?,
                'H' => Duration::try_hours(n)?,
                'M' => Duration::try_minutes(n)?,
                _ => Duration::try_seconds(n)?,
            };
            total = total.checked_add(&piece)?;
        }
        if !digits.is_empty() {
            return None;
        }
    }
    // Weeks stand alone in RFC 5545 (`P2W`, not `P2W1D`).
    if units.is_empty() || (units.contains(&'W') && units.len() > 1) {
        return None;
    }
    Some(total)
}

/// Result of [`parse`].
pub struct Parsed {
    pub events: Vec<IcsEvent>,
    /// UIDs of VEVENT blocks that could not be read (bad or unsupported DTSTART…).
    /// Cancelled events and overrides left out on purpose are not counted.
    pub rejected_uids: Vec<String>,
    /// Unreadable blocks without a UID: their event cannot be told apart from a vanished one.
    pub rejected_without_uid: usize,
    /// Uids of moved rows whose master is unreadable: their overrides are
    /// dropped, and the rows already stored must not be removed meanwhile.
    pub protected_uids: Vec<String>,
}

/// Overrides of one occurrence: (series UID, original instant) and its revisions.
type OverrideSlot = ((String, DateTime<Utc>), Vec<IcsEvent>);

/// Events of a feed. An occurrence override (`RECURRENCE-ID`) is left out when
/// its series master (same UID, no `RECURRENCE-ID`) is in the same feed: the
/// master's RRULE already shows the series, and the override would duplicate
/// it. Without a master the override is kept as a normal event.
pub fn parse(input: &str, default_tz: Tz) -> Parsed {
    let unfolded = input
        .replace("\r\n ", "")
        .replace("\r\n\t", "")
        .replace("\n ", "")
        .replace("\n\t", "");

    let mut out = Vec::new();
    let mut rejected_uids = Vec::new();
    let mut rejected_without_uid = 0;
    let mut cur: Option<Raw> = None;
    for line in unfolded.lines() {
        let line = line.trim_end_matches('\r');
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            cur = Some(Raw::default());
        } else if line.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(raw) = cur.take() {
                let uid = raw.uid.clone();
                match raw.into_event(default_tz) {
                    Some(ev) => out.push(ev),
                    None => match uid {
                        Some(uid) => rejected_uids.push(uid),
                        None => rejected_without_uid += 1,
                    },
                }
            }
        } else if let Some(raw) = cur.as_mut()
            && let Some((k, v)) = line.split_once(':')
        {
            raw.set(k, v);
        }
    }
    // Occurrence overrides. The original slot is deleted from its series; a
    // moved override is then its own event, a cancelled one only deletes.
    // An override without a master in the feed stays a normal event.
    let (mut events, overrides): (Vec<IcsEvent>, Vec<IcsEvent>) =
        out.into_iter().partition(|e| e.recurrence_id.is_none());
    // Overrides of one occurrence (same series, same original instant) share a
    // slot: the highest SEQUENCE is the current revision, the last one in the feed on a tie.
    let mut slots: Vec<OverrideSlot> = Vec::new();
    for ov in overrides {
        let Some(original) = ov.recurrence_id else {
            continue;
        };
        // shortcut: a date-valued and a timed override of the same occurrence are separate slots (both can show); merge by local day if a real feed ever mixes them.
        let key = (ov.uid.clone(), original);
        match slots.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(ov),
            None => slots.push((key, vec![ov])),
        }
    }
    let mut protected_uids = Vec::new();
    for ((series, original), group) in slots {
        // The uid is always suffixed: a moved row must never overwrite its master's row.
        if rejected_uids.contains(&series) {
            // The master's row still shows the series; leave its moved rows as they are.
            protected_uids.push(format!("{series}#{}", original.format("%Y%m%dT%H%M%SZ")));
            continue;
        }
        // The current revision is the highest SEQUENCE, the last one in the feed on a tie.
        let Some(winner) = group.into_iter().max_by_key(|o| o.sequence) else {
            continue;
        };
        if let Some(master) = events.iter_mut().find(|m| m.uid == series) {
            if winner.recurrence_is_date {
                master
                    .exdate_days
                    .push(original.with_timezone(&default_tz).date_naive());
            } else {
                master.exdates.push(original);
            }
        }
        if winner.cancelled {
            continue;
        }
        let mut moved = winner;
        moved.uid = format!("{series}#{}", original.format("%Y%m%dT%H%M%SZ"));
        events.push(moved);
    }
    Parsed {
        events,
        rejected_uids,
        rejected_without_uid,
        protected_uids,
    }
}

fn is_date_value(value: &str, params: &[String]) -> bool {
    params.iter().any(|p| p.eq_ignore_ascii_case("VALUE=DATE")) || value.trim().len() == 8
}

/// The zone a date-time names: UTC for `…Z`, else its `TZID` when it is known.
fn named_zone(value: &str, params: &[String]) -> Option<Tz> {
    if value.trim().ends_with('Z') {
        return Some(chrono_tz::UTC);
    }
    let name = params.iter().find_map(|p| p.strip_prefix("TZID="))?;
    let name = name.trim().trim_matches('"');
    name.parse().ok().or_else(|| windows_tz(name))
}

fn parse_dt(value: &str, params: &[String], default_tz: Tz) -> Option<(DateTime<Utc>, bool)> {
    let value = value.trim();
    let is_date = params.iter().any(|p| p.eq_ignore_ascii_case("VALUE=DATE")) || value.len() == 8;
    if is_date {
        let d = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
        let naive = d.and_hms_opt(0, 0, 0)?;
        let local = default_tz.from_local_datetime(&naive).earliest()?;
        return Some((local.with_timezone(&Utc), true));
    }
    if let Some(stripped) = value.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        return Some((Utc.from_utc_datetime(&naive), false));
    }
    let naive = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M"))
        .ok()?;
    let tz = named_zone(value, params).unwrap_or(default_tz);
    // shortcut: a time inside a DST gap (02:30 on spring day) is read one hour later, upgrade if an exact offset is needed
    let local = tz.from_local_datetime(&naive).earliest().or_else(|| {
        tz.from_local_datetime(&(naive + chrono::Duration::hours(1)))
            .earliest()
    })?;
    Some((local.with_timezone(&Utc), false))
}

/// Outlook writes Windows zone names in `TZID`. Mapping from CLDR
/// `windowsZones.xml`, territory 001: https://raw.githubusercontent.com/unicode-org/cldr/main/common/supplemental/windowsZones.xml
const WINDOWS_ZONES: &[(&str, &str)] = &[
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Alberta Standard Time", "America/Edmonton"),
    ("Aleutian Standard Time", "America/Adak"),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Argentina Standard Time", "America/Buenos_Aires"),
    ("Astrakhan Standard Time", "Europe/Astrakhan"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Bahia Standard Time", "America/Bahia"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("British Columbia Standard Time", "America/Vancouver"),
    ("Canada Central Standard Time", "America/Regina"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Central Asia Standard Time", "Asia/Bishkek"),
    ("Central Brazilian Standard Time", "America/Cuiaba"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("Central Standard Time", "America/Chicago"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Cuba Standard Time", "America/Havana"),
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Easter Island Standard Time", "Pacific/Easter"),
    ("Eastern Standard Time", "America/New_York"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("GMT Standard Time", "Europe/London"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("Greenland Standard Time", "America/Godthab"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("India Standard Time", "Asia/Calcutta"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Jordan Standard Time", "Asia/Amman"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Line Islands Standard Time", "Pacific/Kiritimati"),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("Magallanes Standard Time", "America/Punta_Arenas"),
    ("Manitoba Standard Time", "America/Winnipeg"),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Montevideo Standard Time", "America/Montevideo"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("Mountain Standard Time", "America/Denver"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Myanmar Standard Time", "Asia/Rangoon"),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Nepal Standard Time", "Asia/Katmandu"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    ("North Asia Standard Time", "Asia/Krasnoyarsk"),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("Paraguay Standard Time", "America/Asuncion"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("Russia Time Zone 11", "Asia/Kamchatka"),
    ("Russia Time Zone 3", "Europe/Samara"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    ("Samoa Standard Time", "Pacific/Apia"),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("US Eastern Standard Time", "America/Indianapolis"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("UTC", "Etc/UTC"),
    ("UTC+12", "Etc/GMT-12"),
    ("UTC+13", "Etc/GMT-13"),
    ("UTC-02", "Etc/GMT+2"),
    ("UTC-08", "Etc/GMT+8"),
    ("UTC-09", "Etc/GMT+9"),
    ("UTC-11", "Etc/GMT+11"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("Vladivostok Standard Time", "Asia/Vladivostok"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("West Bank Standard Time", "Asia/Hebron"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Yakutsk Standard Time", "Asia/Yakutsk"),
    ("Yukon Standard Time", "America/Whitehorse"),
];

fn windows_tz(name: &str) -> Option<Tz> {
    let (_, iana) = WINDOWS_ZONES
        .iter()
        .find(|(win, _)| win.eq_ignore_ascii_case(name))?;
    iana.parse().ok()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// TEXT value escaping (RFC 5545 §3.3.11). CRLF/CR become `\n`; other
/// control characters are dropped so a title cannot inject a property line.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// UID and RRULE are not TEXT values: keep a safe character set only.
fn sanitize_token(s: &str, allowed: impl Fn(char) -> bool) -> String {
    s.chars()
        .filter(|c| !c.is_control() && allowed(*c))
        .take(500)
        .collect()
}

fn fold(line: &str) -> String {
    if line.chars().count() <= 73 {
        return format!("{line}\r\n");
    }
    let mut out = String::new();
    let mut count = 0;
    for c in line.chars() {
        if count == 73 {
            out.push_str("\r\n ");
            count = 1;
        } else {
            count += 1;
        }
        out.push(c);
    }
    out.push_str("\r\n");
    out
}

/// A timed property: `NAME;TZID=<zone>:<local time>` with a zone, `NAME:<UTC>` without.
fn timed(name: &str, at: DateTime<Utc>, zone: Option<Tz>) -> String {
    fold(&match zone {
        Some(tz) => format!(
            "{name};TZID={}:{}",
            tz.name(),
            at.with_timezone(&tz).format("%Y%m%dT%H%M%S")
        ),
        None => format!("{name}:{}", at.format("%Y%m%dT%H%M%SZ")),
    })
}

/// The slot of a series, as `timed`. In UTC when its local time names another instant: the second 02:30 of an
/// autumn night, which only an extra date can be.
fn slot(name: &str, at: DateTime<Utc>, zone: Option<Tz>) -> String {
    let same =
        |tz: &Tz| crate::recurrence::to_utc(*tz, at.with_timezone(tz).naive_local()) == Some(at);
    timed(name, at, zone.filter(same))
}

/// The slots of a timed series on a day given by date: its extra dates of that day, then its usual time.
fn slots_on(series: &IcsEvent, day: NaiveDate, tz: Tz) -> Vec<DateTime<Utc>> {
    let mut slots = series.rdates.clone();
    slots.retain(|at| at.with_timezone(&tz).date_naive() == day);
    let usual = local_start_on(series.start, day, tz);
    slots.extend(usual.filter(|at| !series.rdates.contains(at)));
    slots
}

/// The `VTIMEZONE` block: the clock changes of `year`, repeated every year from 1970.
// shortcut: one yearly rule per change, as the zone does this year; a zone with irregular changes (Morocco) would need
// each date listed. Calendar apps mostly read the IANA name in TZID and not this block.
fn vtimezone(tz: Tz, year: i32) -> String {
    let offset = |at: NaiveDateTime| tz.offset_from_utc_datetime(&at).fix().local_minus_utc();
    let hhmm = |secs: i32| {
        let sign = if secs < 0 { '-' } else { '+' };
        format!(
            "{sign}{:02}{:02}",
            secs.abs() / 3600,
            secs.abs() % 3600 / 60
        )
    };
    let mut s = format!("BEGIN:VTIMEZONE\r\nTZID:{}\r\n", tz.name());
    let mut at = NaiveDate::from_ymd_opt(year, 1, 1)
        .unwrap_or_default()
        .and_time(chrono::NaiveTime::MIN);
    let first = offset(at);
    let mut changes = 0;
    while at.year() == year {
        let next = at + Duration::minutes(15);
        let (from, to) = (offset(at), offset(next));
        at = next;
        if from == to {
            continue;
        }
        changes += 1;
        // The onset is written on the clock in force before the change.
        let local = next + Duration::seconds(from.into());
        let (month, day, weekday) = (local.month(), local.day(), local.weekday());
        let last = NaiveDate::from_ymd_opt(year, month, day + 7).is_none();
        let nth = if last { -1 } else { (day as i32 - 1) / 7 + 1 };
        // The same rule in 1970, before any event of the file.
        let in_1970 = if last {
            (1..=5)
                .rev()
                .find_map(|n| NaiveDate::from_weekday_of_month_opt(1970, month, weekday, n))
        } else {
            NaiveDate::from_weekday_of_month_opt(1970, month, weekday, nth as u8)
        };
        let kind = if to > from { "DAYLIGHT" } else { "STANDARD" };
        s.push_str(&format!(
            "BEGIN:{kind}\r\nDTSTART:{}\r\nTZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\nRRULE:FREQ=YEARLY;BYMONTH={month};BYDAY={nth}{}\r\nEND:{kind}\r\n",
            in_1970.unwrap_or_default().and_time(local.time()).format("%Y%m%dT%H%M%S"),
            hhmm(from),
            hhmm(to),
            &weekday.to_string().to_uppercase()[..2],
        ));
    }
    if changes == 0 {
        let fixed = hhmm(first);
        s.push_str(&format!(
            "BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:{fixed}\r\nTZOFFSETTO:{fixed}\r\nEND:STANDARD\r\n"
        ));
    }
    s.push_str("END:VTIMEZONE\r\n");
    s
}

/// Write a calendar. Repeated timed events are written in their own zone (`rrule_tz`, else `tz`), so they keep their time across clock changes. All-day dates are written in `tz` (they are stored as
/// local midnight in UTC, which is the previous day east of Greenwich).
pub fn calendar(name: &str, events: &[IcsEvent], tz: Tz) -> String {
    let mut s = String::new();
    s.push_str("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//helvyx//hub//FR\r\nCALSCALE:GREGORIAN\r\nMETHOD:PUBLISH\r\n");
    s.push_str(&fold(&format!("X-WR-CALNAME:{}", escape(name))));
    // A series, and an occurrence moved out of one, is written in the zone its repeats are computed in.
    let zone_of = |e: &IcsEvent| {
        let repeats = e.rrule.is_some()
            || !e.rdates.is_empty()
            || e.recurrence_id.is_some()
            || split_moved_uid(&e.uid).1.is_some();
        let zone = e.rrule_tz.unwrap_or(tz);
        (repeats && !e.all_day && zone != chrono_tz::UTC).then_some(zone)
    };
    let mut zones: Vec<Tz> = events.iter().filter_map(zone_of).collect();
    zones.sort_by_key(|z| z.name());
    zones.dedup();
    for zone in zones {
        s.push_str(&vtimezone(zone, Utc::now().year()));
    }
    // A move given by date sits at the extra date of that day, else at the series' start time, or no instance
    // matches it. The date was read as midnight in `tz`; a slot the series excludes as an instant was not given by date.
    let dated_slot = |master: &str, original: DateTime<Utc>| {
        let day = original.with_timezone(&tz).date_naive();
        events
            .iter()
            .find(|m| {
                m.uid == master
                    && !m.all_day
                    && m.exdate_days.contains(&day)
                    && !m.exdates.contains(&original)
            })
            .and_then(|m| slots_on(m, day, m.rrule_tz.unwrap_or(tz)).first().copied())
    };
    // Slots written as a moved row. Excluding them too would hide the row in some readers. A slot is the instant;
    // the day is kept as well, for all-day series and for exclusions given by date.
    let moved_slots: Vec<(&str, DateTime<Utc>, NaiveDate)> = events
        .iter()
        .filter_map(|e| {
            let (master, moved_from) = split_moved_uid(&e.uid);
            let original = e.recurrence_id.or(moved_from)?;
            let day = original.with_timezone(&tz).date_naive();
            Some((
                master,
                dated_slot(master, original).unwrap_or(original),
                day,
            ))
        })
        .collect();
    for e in events {
        let zone = zone_of(e);
        let own_tz = e.rrule_tz.unwrap_or(tz);
        s.push_str("BEGIN:VEVENT\r\n");
        let (master, moved_from) = split_moved_uid(&e.uid);
        let uid = sanitize_token(master, |c| {
            c.is_ascii_graphic() && !matches!(c, ';' | ',' | ':' | '"')
        });
        s.push_str(&fold(&format!(
            "UID:{}",
            if uid.is_empty() {
                "helvyx-event".into()
            } else {
                uid
            }
        )));
        s.push_str(&fold(&format!(
            "DTSTAMP:{}",
            Utc::now().format("%Y%m%dT%H%M%SZ")
        )));
        if e.all_day {
            let start = e.start.with_timezone(&tz);
            s.push_str(&fold(&format!(
                "DTSTART;VALUE=DATE:{}",
                start.format("%Y%m%d")
            )));
            let end = e
                .end
                .map(|d| whole_days_end(e.start, d, tz).with_timezone(&tz))
                .unwrap_or(start + chrono::Duration::days(1));
            s.push_str(&fold(&format!("DTEND;VALUE=DATE:{}", end.format("%Y%m%d"))));
        } else {
            s.push_str(&timed("DTSTART", e.start, zone));
            if let Some(end) = e.end {
                s.push_str(&timed("DTEND", end, zone));
            }
        }
        // A moved occurrence is linked to its series: same UID, plus the slot it moved from.
        if let Some(original) = e.recurrence_id.or(moved_from) {
            // The moved row may be all-day while its series is timed: the slot follows the series, zone included.
            let series = events.iter().find(|m| m.uid == master);
            if series.map_or(e.all_day, |m| m.all_day) {
                s.push_str(&fold(&format!(
                    "RECURRENCE-ID;VALUE=DATE:{}",
                    original.with_timezone(&tz).format("%Y%m%d")
                )));
            } else {
                let at = dated_slot(master, original).unwrap_or(original);
                s.push_str(&slot("RECURRENCE-ID", at, series.map_or(zone, zone_of)));
            }
        }
        s.push_str(&fold(&format!("SUMMARY:{}", escape(&e.title))));
        if let Some(d) = &e.description {
            s.push_str(&fold(&format!("DESCRIPTION:{}", escape(d))));
        }
        if let Some(l) = &e.location {
            s.push_str(&fold(&format!("LOCATION:{}", escape(l))));
        }
        if let Some(r) = &e.rrule {
            let r = sanitize_token(r.trim_start_matches("RRULE:"), |c| {
                c.is_ascii_alphanumeric() || matches!(c, '=' | ';' | ',' | '-' | '+')
            });
            if !r.is_empty() {
                s.push_str(&fold(&format!("RRULE:{r}")));
            }
        }
        for x in &e.rdates {
            if e.all_day {
                s.push_str(&fold(&format!(
                    "RDATE;VALUE=DATE:{}",
                    x.with_timezone(&tz).format("%Y%m%d")
                )));
            } else {
                s.push_str(&slot("RDATE", *x, zone));
            }
        }
        let is_series = e.recurrence_id.or(moved_from).is_none();
        let moved = |at: Option<DateTime<Utc>>, day: NaiveDate| {
            is_series
                && moved_slots.iter().any(|(m, slot, on)| {
                    *m == master
                        && if e.all_day {
                            *on == day
                        } else {
                            at == Some(*slot)
                        }
                })
        };
        for x in &e.exdates {
            if moved(Some(*x), x.with_timezone(&tz).date_naive()) {
                continue;
            }
            if e.all_day {
                s.push_str(&fold(&format!(
                    "EXDATE;VALUE=DATE:{}",
                    x.with_timezone(&tz).format("%Y%m%d")
                )));
            } else {
                s.push_str(&slot("EXDATE", *x, zone));
            }
        }
        for d in &e.exdate_days {
            if e.all_day {
                if !moved(None, *d) {
                    s.push_str(&fold(&format!("EXDATE;VALUE=DATE:{}", d.format("%Y%m%d"))));
                }
                continue;
            }
            // RFC 5545: the EXDATE value type matches DTSTART, so a timed series excludes each of its times that day.
            for at in slots_on(e, *d, own_tz) {
                if !moved(Some(at), *d) {
                    s.push_str(&slot("EXDATE", at, zone));
                }
            }
        }
        s.push_str("END:VEVENT\r\n");
    }
    s.push_str("END:VCALENDAR\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_cannot_inject_properties_and_all_day_uses_local_date() {
        let tz = chrono_tz::Europe::Zurich;
        let start = tz
            .with_ymd_and_hms(2026, 12, 24, 0, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let ev = IcsEvent {
            uid: "x\r\nATTENDEE:evil@x;y".into(),
            title: "Noël\r\nATTENDEE:mailto:evil@example.com\u{7}".into(),
            description: Some("ligne 1\rligne 2".into()),
            location: None,
            start,
            end: None,
            all_day: true,
            rrule: Some("FREQ=DAILY\r\nATTENDEE:x".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdates: vec![],
            exdate_days: vec![],
        };
        let out = calendar("Test", &[ev], tz);
        assert!(!out.lines().any(|l| l.starts_with("ATTENDEE")), "{out}");
        assert!(
            out.contains("SUMMARY:Noël\\nATTENDEE:mailto:evil@example.com\r\n"),
            "{out}"
        );
        assert!(out.contains("DESCRIPTION:ligne 1\\nligne 2"));
        assert!(out.contains("DTSTART;VALUE=DATE:20261224"), "{out}");
        assert!(out.contains("DTEND;VALUE=DATE:20261225"));
        assert!(out.contains("UID:xATTENDEEevil@xy"), "{out}");
        assert!(out.contains("RRULE:FREQ=DAILYATTENDEEx"));
    }

    #[test]
    fn all_day_export_keeps_its_days_when_the_stored_end_is_off_by_an_hour() {
        let tz = chrono_tz::Europe::Zurich;
        for (start, end, days) in [
            (
                "2027-03-27T23:00:00Z",
                "2027-03-28T23:00:00Z",
                ["20270328", "20270329"],
            ),
            (
                "2027-10-30T22:00:00Z",
                "2027-10-31T22:00:00Z",
                ["20271031", "20271101"],
            ),
        ] {
            let input = format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                "20270101T000000Z"
            );
            let mut ev = parse(&input, tz).events.remove(0);
            ev.all_day = true;
            ev.start = DateTime::parse_from_rfc3339(start).unwrap().to_utc();
            ev.end = Some(DateTime::parse_from_rfc3339(end).unwrap().to_utc());
            let out = calendar("Test", &[ev], tz);
            assert!(
                out.contains(&format!("DTSTART;VALUE=DATE:{}", days[0])),
                "{out}"
            );
            assert!(
                out.contains(&format!("DTEND;VALUE=DATE:{}", days[1])),
                "{out}"
            );
        }
    }

    /// Events of `input` as Helvyx stores its own: without a zone, so repeated in the user's.
    fn in_user_zone(input: &str, tz: Tz) -> Vec<IcsEvent> {
        let mut events = parse(input, tz).events;
        events.iter_mut().for_each(|e| e.rrule_tz = None);
        events
    }

    /// 20:00 in New York is the next day in Zurich: each slot is named on the clock of the series.
    #[test]
    fn slots_of_a_series_from_another_zone_are_exported_in_its_zone() {
        let input = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU\r\nDTSTART;TZID=America/New_York:20270104T200000\r\nEXDATE;VALUE=DATE:20270119\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=America/New_York:20270118T200000\r\nDTSTART;VALUE=DATE:20270121\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;VALUE=DATE:20270125\r\nDTSTART:20270126T150000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let tz = chrono_tz::Europe::Zurich;
        let out = calendar("Test", &parse(input, tz).events, tz);
        let named =
            |name: &str| -> Vec<&str> { out.lines().filter(|l| l.starts_with(name)).collect() };
        assert_eq!(
            named("RECURRENCE-ID"),
            [
                "RECURRENCE-ID;TZID=America/New_York:20270118T200000",
                "RECURRENCE-ID;TZID=America/New_York:20270125T200000"
            ],
            "{out}"
        );
        assert_eq!(
            named("EXDATE"),
            ["EXDATE;TZID=America/New_York:20270119T200000"],
            "{out}"
        );
        // A subscriber in another zone reads the same slots.
        let back = parse(&out, chrono_tz::Asia::Tokyo).events;
        let at = |day| Utc.with_ymd_and_hms(2027, 1, day, 1, 0, 0).unwrap();
        assert_eq!(back[0].exdates, [at(20), at(19), at(26)]);
    }

    #[test]
    fn a_repeated_timed_event_is_exported_in_its_time_zone() {
        let tz = chrono_tz::Europe::Zurich;
        // Thursdays 23:30, one deleted and one moved; Mondays just after midnight.
        let input = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20270204T223000Z\r\nDTEND:20270204T231500Z\r\nEXDATE:20270401T213000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20271104T223000Z\r\nDTSTART:20271105T080000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:m\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nDTSTART:20270131T233000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:once\r\nDTSTART:20270204T223000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = in_user_zone(input, tz);
        let out = calendar("Test", &events, tz);
        for line in [
            "DTSTART;TZID=Europe/Zurich:20270204T233000",
            "DTEND;TZID=Europe/Zurich:20270205T001500",
            "EXDATE;TZID=Europe/Zurich:20270401T233000",
            "RECURRENCE-ID;TZID=Europe/Zurich:20271104T233000",
            "DTSTART;TZID=Europe/Zurich:20271105T090000",
            // Monday in the zone, where BYDAY is read; it is still Sunday in UTC.
            "DTSTART;TZID=Europe/Zurich:20270201T003000",
            // A single event stays in UTC.
            "DTSTART:20270204T223000Z",
            "BEGIN:VTIMEZONE\r\nTZID:Europe/Zurich",
            "BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
            "BEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU",
        ] {
            assert!(out.contains(&format!("{line}\r\n")), "{line}\n{out}");
        }
        assert_eq!(out.matches("BEGIN:VTIMEZONE").count(), 1);
        assert!(
            !out.contains("EXDATE;TZID=Europe/Zurich:20271104T233000"),
            "{out}"
        );
        // Same UIDs and same instants read back: a subscriber sees no new event.
        let back = parse(&out, chrono_tz::UTC).events;
        // The reader adds a moved slot to the excluded ones again: compare them as a set.
        let key = |e: &IcsEvent| {
            let mut excluded = e.exdates.clone();
            excluded.sort();
            excluded.dedup();
            (e.uid.clone(), e.start, excluded)
        };
        assert_eq!(
            back.iter().map(key).collect::<Vec<_>>(),
            events.iter().map(key).collect::<Vec<_>>()
        );
        // No time zone block when nothing uses it.
        assert!(!calendar("Test", &events[2..3], tz).contains("VTIMEZONE"));
        assert!(!calendar("Test", &events, chrono_tz::UTC).contains("TZID"));
    }

    #[test]
    fn a_moved_date_is_not_also_excluded_and_a_deleted_one_stays() {
        let tz = chrono_tz::Europe::Zurich;
        // A timed and an all-day series, each with one date deleted and one moved; and a move given by date only.
        let input = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nUID:t\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20270204T180000Z\r\nEXDATE:20270218T180000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:t\r\nRECURRENCE-ID:20270211T180000Z\r\nDTSTART:20270212T090000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nRRULE:FREQ=WEEKLY\r\nDTSTART;VALUE=DATE:20270307\r\nEXDATE;VALUE=DATE:20270321\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nRECURRENCE-ID;VALUE=DATE:20270404\r\nDTSTART;VALUE=DATE:20270406\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:p\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20270301T070000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:p\r\nRECURRENCE-ID;VALUE=DATE:20270405\r\nDTSTART:20270406T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = in_user_zone(input, tz);
        let out = calendar("Test", &events, tz);
        let excluded: Vec<&str> = out.lines().filter(|l| l.starts_with("EXDATE")).collect();
        assert_eq!(
            excluded,
            [
                "EXDATE;TZID=Europe/Zurich:20270218T190000",
                "EXDATE;VALUE=DATE:20270321"
            ],
            "{out}"
        );
        assert_eq!(out.matches("RECURRENCE-ID").count(), 3, "{out}");
        // A moved row that is not exported (deleted here) leaves its slot excluded.
        let master = calendar("Test", &events[..1], tz);
        assert!(
            master.contains("EXDATE;TZID=Europe/Zurich:20270211T190000"),
            "{master}"
        );
    }

    #[test]
    fn only_the_moved_time_loses_its_exclusion_on_a_day_with_two() {
        let tz = chrono_tz::Europe::Zurich;
        // Two times a day: 09:00 is moved, 17:00 is deleted.
        let input = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nUID:h\r\nRRULE:FREQ=DAILY;BYHOUR=9,17\r\nDTSTART:20270201T080000Z\r\nEXDATE:20270202T160000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:h\r\nRECURRENCE-ID:20270202T080000Z\r\nDTSTART:20270202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let out = calendar("Test", &in_user_zone(input, tz), tz);
        let excluded: Vec<&str> = out.lines().filter(|l| l.starts_with("EXDATE")).collect();
        assert_eq!(
            excluded,
            ["EXDATE;TZID=Europe/Zurich:20270202T170000"],
            "{out}"
        );
    }

    #[test]
    fn parses_tzid_and_all_day() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Test\r\nDTSTART;TZID=Europe/Zurich:20261125T080000\r\nDTEND;TZID=Europe/Zurich:20261125T090000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Jour\r\nDTSTART;VALUE=DATE:20261126\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::Europe::Zurich).events;
        assert_eq!(evs.len(), 2);
        assert!(!evs[0].all_day);
        assert_eq!(evs[0].start.format("%H:%M").to_string(), "07:00");
        assert!(evs[1].all_day);
    }

    #[test]
    fn reads_cancelled_status() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSTATUS:CANCELLED\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSTATUS:CONFIRMED\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(
            evs.iter().map(|e| e.cancelled).collect::<Vec<_>>(),
            [true, false]
        );
    }

    #[test]
    fn moved_override_is_its_own_event_and_frees_the_original_slot() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Zurich:20261202T090000\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(evs.len(), 2);
        // 09:00 Zurich is 08:00Z: the master no longer shows that slot.
        let master = evs.iter().find(|e| e.uid == "s").unwrap();
        assert_eq!(master.rrule.as_deref(), Some("FREQ=WEEKLY"));
        assert_eq!(
            master.exdates,
            [Utc.with_ymd_and_hms(2026, 12, 2, 8, 0, 0).unwrap()]
        );
        let moved = evs.iter().find(|e| e.uid == "s#20261202T080000Z").unwrap();
        assert_eq!(
            moved.start,
            Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap()
        );
        assert_eq!(moved.rrule, None);
    }

    #[test]
    fn highest_sequence_decides_a_cancelled_older_revision_is_overridden() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\nSEQUENCE:1\r\nSTATUS:CANCELLED\r\nDTSTART:20261202T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\nSEQUENCE:2\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        let moved = evs
            .iter()
            .find(|e| e.uid == "s#20261202T080000Z")
            .expect("the SEQUENCE 2 move is current");
        assert_eq!(
            moved.start,
            Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap()
        );
        assert_eq!(evs.len(), 2);
    }

    #[test]
    fn a_cancellation_with_the_highest_sequence_leaves_nothing() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\nSEQUENCE:1\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\nSEQUENCE:2\r\nSTATUS:CANCELLED\r\nDTSTART:20261202T080000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(
            evs.len(),
            1,
            "only the master: the cancellation is the current revision"
        );
        assert_eq!(
            evs[0].exdates,
            [Utc.with_ymd_and_hms(2026, 12, 2, 8, 0, 0).unwrap()]
        );
    }

    #[test]
    fn exdate_form_comes_from_the_winning_override() {
        // Same instant (midnight UTC): the older timed revision, then the date-valued winner.
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T000000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T000000Z\r\nSEQUENCE:1\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;VALUE=DATE:20261202\r\nSEQUENCE:2\r\nDTSTART:20261202T110000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        let master = evs.iter().find(|e| e.uid == "s").unwrap();
        assert!(master.exdates.is_empty(), "{:?}", master.exdates);
        assert_eq!(
            master.exdate_days,
            [NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()]
        );
    }

    #[test]
    fn highest_sequence_wins_and_ties_go_to_the_last_in_the_feed() {
        let slot = |seq: &str, start: &str| {
            format!(
                "BEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\n{seq}DTSTART:{start}\r\nSUMMARY:{start}\r\nEND:VEVENT\r\n"
            )
        };
        let series = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\n";
        // Sequence 2 comes first in the feed but still wins over sequence 1.
        let input = format!(
            "BEGIN:VCALENDAR\r\n{series}{}{}END:VCALENDAR\r\n",
            slot("SEQUENCE:2\r\n", "20261202T100000Z\r\n"),
            slot("SEQUENCE:1\r\n", "20261202T110000Z\r\n")
        );
        let evs = parse(&input, chrono_tz::UTC).events;
        let moved: Vec<_> = evs.iter().filter(|e| e.uid.starts_with("s#")).collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(
            moved[0].start,
            Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap()
        );
        // Same sequence: the last one in the feed wins.
        let input = format!(
            "BEGIN:VCALENDAR\r\n{series}{}{}END:VCALENDAR\r\n",
            slot("", "20261202T100000Z\r\n"),
            slot("", "20261202T110000Z\r\n")
        );
        let evs = parse(&input, chrono_tz::UTC).events;
        let moved: Vec<_> = evs.iter().filter(|e| e.uid.starts_with("s#")).collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(
            moved[0].start,
            Utc.with_ymd_and_hms(2026, 12, 2, 11, 0, 0).unwrap()
        );
    }

    #[test]
    fn date_valued_override_frees_the_whole_day_of_a_timed_master() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;VALUE=DATE:20261202\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::Europe::Zurich).events;
        let master = evs.iter().find(|e| e.uid == "s").unwrap();
        assert!(master.exdates.is_empty());
        assert_eq!(
            master.exdate_days,
            [NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()]
        );
        assert!(
            evs.iter()
                .any(|e| e.start == Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
        );
    }

    #[test]
    fn cancelled_override_only_deletes_its_occurrence() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T080000Z\r\nSTATUS:CANCELLED\r\nDTSTART:20261202T080000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(evs.len(), 1, "no event for the cancelled override");
        assert_eq!(
            evs[0].exdates,
            [Utc.with_ymd_and_hms(2026, 12, 2, 8, 0, 0).unwrap()]
        );
    }

    #[test]
    fn override_without_master_is_kept_as_an_event() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Europe/Zurich:20261202T090000\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(evs.len(), 1);
        assert_eq!(
            evs[0].recurrence_id,
            Some(Utc.with_ymd_and_hms(2026, 12, 2, 8, 0, 0).unwrap())
        );
        // Suffixed even without a master, so it never overwrites a master row.
        assert_eq!(evs[0].uid, "s#20261202T080000Z");
    }

    #[test]
    fn counts_unreadable_blocks_but_not_dropped_overrides() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:nope\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID:20261202T090000Z\r\nDTSTART:20261202T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let parsed = parse(input, chrono_tz::UTC);
        assert_eq!(parsed.rejected_uids, ["a"]);
        assert_eq!(parsed.rejected_without_uid, 0);
        // The master and the moved occurrence.
        assert_eq!(parsed.events.len(), 2);
    }

    #[test]
    fn unreadable_block_without_uid_is_counted_apart() {
        let input =
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:nope\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let parsed = parse(input, chrono_tz::UTC);
        assert!(parsed.rejected_uids.is_empty());
        assert_eq!(parsed.rejected_without_uid, 1);
    }

    #[test]
    fn reads_every_exdate_line_and_value() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261125T080000Z\r\n\
            EXDATE:20261202T080000Z\r\nEXDATE:20261209T080000Z,20261216T080000Z\r\n\
            EXDATE;TZID=Europe/Zurich:20261223T090000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        let days: Vec<String> = evs[0]
            .exdates
            .iter()
            .map(|d| d.format("%m-%d %H:%M").to_string())
            .collect();
        // 09:00 Zurich in December is 08:00 UTC.
        assert_eq!(
            days,
            ["12-02 08:00", "12-09 08:00", "12-16 08:00", "12-23 08:00"]
        );
    }

    #[test]
    fn exdates_survive_export_and_reparse() {
        let tz = chrono_tz::Europe::Zurich;
        let ev = IcsEvent {
            uid: "series".into(),
            title: "Cours".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 11, 30, 8, 0, 0).unwrap(),
            end: None,
            all_day: false,
            rrule: Some("FREQ=WEEKLY".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdate_days: vec![NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()],
            exdates: vec![
                Utc.with_ymd_and_hms(2026, 12, 7, 8, 0, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 12, 21, 8, 0, 0).unwrap(),
            ],
        };
        let out = calendar("Test", std::slice::from_ref(&ev), tz);
        assert!(
            out.contains("EXDATE;TZID=Europe/Zurich:20261207T090000\r\n"),
            "{out}"
        );
        assert!(
            out.contains("EXDATE;TZID=Europe/Zurich:20261221T090000\r\n"),
            "{out}"
        );
        assert!(
            out.contains("EXDATE;TZID=Europe/Zurich:20261214T090000\r\n"),
            "{out}"
        );
        assert!(!out.contains("EXDATE;VALUE=DATE:20261214"), "{out}");
        let back = &parse(&out, tz).events[0];
        // The day comes back as its occurrence at the series' start time.
        let mut expected = ev.exdates.clone();
        expected.push(Utc.with_ymd_and_hms(2026, 12, 14, 8, 0, 0).unwrap());
        assert_eq!(back.exdates, expected);
        assert!(back.exdate_days.is_empty());
    }

    #[test]
    fn all_day_exdate_survives_export_and_reparse() {
        let tz = chrono_tz::Europe::Zurich;
        let ev = IcsEvent {
            uid: "holiday-series".into(),
            title: "Journée".into(),
            description: None,
            location: None,
            start: tz
                .with_ymd_and_hms(2026, 12, 7, 0, 0, 0)
                .earliest()
                .unwrap()
                .with_timezone(&Utc),
            end: None,
            all_day: true,
            rrule: Some("FREQ=WEEKLY".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdate_days: vec![NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()],
            exdates: vec![],
        };
        let out = calendar("Test", std::slice::from_ref(&ev), tz);
        assert!(out.contains("EXDATE;VALUE=DATE:20261207\r\n"), "{out}");
        let back = &parse(&out, tz).events[0];
        assert_eq!(back.exdate_days, ev.exdate_days);
        assert!(back.all_day);
    }

    #[test]
    fn roundtrip() {
        let ev = IcsEvent {
            uid: "x".into(),
            title: "Cours; test".into(),
            description: Some("ligne\nsuite".into()),
            location: None,
            start: Utc.with_ymd_and_hms(2026, 11, 25, 8, 0, 0).unwrap(),
            end: None,
            all_day: false,
            rrule: None,
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdates: vec![],
            exdate_days: vec![],
        };
        let out = calendar("Test", &[ev], chrono_tz::Europe::Zurich);
        assert!(out.contains("SUMMARY:Cours\\; test"));
        assert!(out.contains("DTSTART:20261125T080000Z"));
    }

    #[test]
    fn windows_zone_names_use_their_offset_and_dst() {
        let winter = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:w\r\nDTSTART;TZID=W. Europe Standard Time:20261125T080000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nDTSTART;TZID=W. Europe Standard Time:20260715T080000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(winter, chrono_tz::UTC).events;
        assert_eq!(
            evs[0].start,
            Utc.with_ymd_and_hms(2026, 11, 25, 7, 0, 0).unwrap()
        );
        assert_eq!(
            evs[1].start,
            Utc.with_ymd_and_hms(2026, 7, 15, 6, 0, 0).unwrap()
        );
    }

    #[test]
    fn every_windows_zone_name_maps_to_a_known_zone() {
        for (win, _) in WINDOWS_ZONES {
            assert!(windows_tz(win).is_some(), "{win}");
        }
    }

    #[test]
    fn unknown_tzid_keeps_the_default_zone() {
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:u\r\nDTSTART;TZID=Nowhere Standard Time:20261125T080000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::Europe::Zurich).events;
        assert_eq!(
            evs[0].start,
            Utc.with_ymd_and_hms(2026, 11, 25, 7, 0, 0).unwrap()
        );
    }

    #[test]
    fn tzid_name_ignores_quotes_case_and_spaces() {
        for tzid in [
            "\"W. Europe Standard Time\"",
            "w. europe standard time",
            "W. Europe Standard Time ",
        ] {
            let input = format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:n\r\nDTSTART;TZID={tzid}:20261125T080000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            let evs = parse(&input, chrono_tz::UTC).events;
            assert_eq!(
                evs[0].start,
                Utc.with_ymd_and_hms(2026, 11, 25, 7, 0, 0).unwrap(),
                "{tzid}"
            );
        }
    }

    #[test]
    fn time_in_a_dst_gap_is_kept_one_hour_later() {
        // 2026-03-29: Zurich clocks jump from 02:00 to 03:00, so 02:30 does not exist.
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:g\r\nDTSTART;TZID=Europe/Zurich:20260329T023000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse(input, chrono_tz::UTC).events;
        assert_eq!(evs.len(), 1);
        assert_eq!(
            evs[0].start,
            Utc.with_ymd_and_hms(2026, 3, 29, 1, 30, 0).unwrap()
        );
    }

    /// One event with the given DTSTART/DTEND/DURATION lines, read in UTC.
    fn one_event(lines: &str) -> IcsEvent {
        let input = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:d\r\n{lines}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let mut evs = parse(&input, chrono_tz::UTC).events;
        assert_eq!(evs.len(), 1, "{lines}");
        evs.remove(0)
    }

    #[test]
    fn rdate_forms_are_read_and_a_period_is_reported() {
        let at = |month, day, hour| Utc.with_ymd_and_hms(2027, month, day, hour, 0, 0).unwrap();
        let timed = "DTSTART;TZID=America/New_York:20270301T090000\r\n";
        for (lines, dates, unread) in [
            // A zone, UTC, the start again, twice the same instant. New York changes its clocks on 14 March.
            (
                "RDATE;TZID=America/New_York:20270315T090000,20270302T090000\r\n\
                 RDATE:20270302T140000Z,20270301T140000Z",
                vec![at(3, 2, 14), at(3, 15, 13)],
                false,
            ),
            // A date alone: at the time of the series.
            ("RDATE;VALUE=DATE:20270315", vec![at(3, 15, 13)], false),
            (
                "RDATE;VALUE=PERIOD:20270303T140000Z/PT1H\r\nRDATE:20270302T140000Z",
                vec![at(3, 2, 14)],
                true,
            ),
            ("RDATE:tomorrow", vec![], true),
            ("RDATE:", vec![], false),
        ] {
            let e = one_event(&format!("{timed}{lines}"));
            assert_eq!((e.rdates, e.has_rdate), (dates, unread), "{lines}");
        }
        // Whole days: a time gives its day.
        let e = one_event(
            "DTSTART;VALUE=DATE:20270301\r\nRDATE;VALUE=DATE:20270304\r\nRDATE:20270306T100000",
        );
        assert_eq!(
            (e.rdates, e.has_rdate),
            (vec![at(3, 4, 0), at(3, 6, 0)], false)
        );
    }

    #[test]
    fn duration_pt1h30m_sets_the_end() {
        let e = one_event("DTSTART:20261125T080000Z\r\nDURATION:PT1H30M");
        assert_eq!(e.end, Some(e.start + Duration::minutes(90)));
    }

    #[test]
    fn duration_p1d_on_an_all_day_event() {
        let e = one_event("DTSTART;VALUE=DATE:20261126\r\nDURATION:P1D");
        assert!(e.all_day);
        assert_eq!(
            e.end,
            Some(Utc.with_ymd_and_hms(2026, 11, 27, 0, 0, 0).unwrap())
        );
    }

    #[test]
    fn duration_p1w_is_seven_days() {
        let e = one_event("DTSTART:20261125T080000Z\r\nDURATION:P1W");
        assert_eq!(e.end, Some(e.start + Duration::days(7)));
    }

    #[test]
    fn duration_pt0s_gives_an_empty_span() {
        let e = one_event("DTSTART:20261125T080000Z\r\nDURATION:PT0S");
        assert_eq!(e.end, Some(e.start));
    }

    #[test]
    fn dtend_wins_over_duration() {
        let e = one_event("DTSTART:20261125T080000Z\r\nDTEND:20261125T090000Z\r\nDURATION:PT5H");
        assert_eq!(
            e.end,
            Some(Utc.with_ymd_and_hms(2026, 11, 25, 9, 0, 0).unwrap())
        );
    }

    #[test]
    fn all_day_end_falls_back_to_the_duration_when_midnight_does_not_exist() {
        // Santiago switches at 24:00 on 2026-09-05: local midnight of 2026-09-06 does not exist.
        let santiago = chrono_tz::America::Santiago;
        let start = santiago
            .with_ymd_and_hms(2026, 9, 5, 0, 0, 0)
            .earliest()
            .unwrap()
            .with_timezone(&Utc);
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART;VALUE=DATE:20260905\r\nDURATION:P1D\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let e = parse(input, santiago).events.remove(0);
        assert_eq!(e.start, start);
        assert_eq!(e.end, start.checked_add_signed(Duration::days(1)));
    }

    #[test]
    fn moved_occurrence_round_trips_under_its_series() {
        let tz = chrono_tz::Europe::Zurich;
        let at = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        let master = IcsEvent {
            uid: "series".into(),
            title: "Cours".into(),
            description: None,
            location: None,
            start: at(1, 8),
            end: Some(at(1, 9)),
            all_day: false,
            rrule: Some("FREQ=WEEKLY".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdate_days: vec![],
            exdates: vec![],
        };
        // The 7 Dec 08:00 slot was moved to 10:00.
        let moved = IcsEvent {
            uid: "series#20261207T080000Z".into(),
            title: "Cours déplacé".into(),
            start: at(7, 10),
            end: Some(at(7, 11)),
            recurrence_id: None,
            ..master.clone()
        };
        let out = calendar("Test", &[master, moved], tz);
        assert_eq!(out.matches("UID:series\r\n").count(), 2, "{out}");
        assert!(
            out.contains("RECURRENCE-ID;TZID=Europe/Zurich:20261207T090000\r\n"),
            "{out}"
        );

        let back = parse(&out, tz).events;
        let master = back.iter().find(|e| e.uid == "series").expect("master");
        assert_eq!(master.exdates, vec![at(7, 8)]);
        let moved = back
            .iter()
            .find(|e| e.uid == "series#20261207T080000Z")
            .expect("moved event");
        assert_eq!(
            (moved.title.as_str(), moved.start, moved.end),
            ("Cours déplacé", at(7, 10), Some(at(7, 11)))
        );
    }

    #[test]
    fn exdate_inside_a_dst_gap_is_still_written() {
        // A 02:30 series on Sundays; 2026-03-29 02:30 does not exist in Zurich (the clocks jump 02:00 → 03:00).
        let tz = chrono_tz::Europe::Zurich;
        let ev = IcsEvent {
            uid: "gap".into(),
            title: "Tôt".into(),
            description: None,
            location: None,
            start: tz
                .with_ymd_and_hms(2026, 3, 22, 2, 30, 0)
                .unwrap()
                .with_timezone(&Utc),
            end: None,
            all_day: false,
            rrule: Some("FREQ=WEEKLY".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            recurrence_is_date: false,
            sequence: 0,
            exdate_days: vec![NaiveDate::from_ymd_opt(2026, 3, 29).unwrap()],
            exdates: vec![],
        };
        let out = calendar("Test", &[ev], tz);
        // 02:30 CET moved to 03:30 CEST, which is 01:30 UTC.
        assert!(
            out.contains("EXDATE;TZID=Europe/Zurich:20260329T033000\r\n"),
            "{out}"
        );
    }

    #[test]
    fn moved_occurrence_of_a_uid_with_a_hash_keeps_its_series() {
        let tz = chrono_tz::Europe::Zurich;
        let at = |d: u32, h: u32| Utc.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        let master = IcsEvent {
            uid: "abc#x@dom".into(),
            title: "Cours".into(),
            description: None,
            location: None,
            start: at(1, 8),
            end: None,
            all_day: false,
            rrule: Some("FREQ=WEEKLY".into()),
            rrule_tz: None,
            rdates: vec![],
            has_rdate: false,
            cancelled: false,
            recurrence_id: None,
            exdate_days: vec![],
            exdates: vec![],
            recurrence_is_date: false,
            sequence: 0,
        };
        let moved = IcsEvent {
            uid: "abc#x@dom#20261207T080000Z".into(),
            start: at(7, 10),
            ..master.clone()
        };
        let out = calendar("Test", &[master, moved], tz);
        assert_eq!(out.matches("UID:abc#x@dom\r\n").count(), 2, "{out}");
        assert!(
            out.contains("RECURRENCE-ID;TZID=Europe/Zurich:20261207T090000\r\n"),
            "{out}"
        );
        assert_eq!(split_moved_uid("abc#x@dom"), ("abc#x@dom", None));
        assert_eq!(split_moved_uid("abc#x@dom#20261207T080000Z").0, "abc#x@dom");
    }

    #[test]
    fn date_override_of_a_timed_series_is_exported_at_the_series_time() {
        let tz = chrono_tz::Europe::Zurich;
        let input = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:series\r\nRRULE:FREQ=WEEKLY\r\nDTSTART:20261130T070000Z\r\nDTEND:20261130T080000Z\r\nSUMMARY:Cours\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:series\r\nRECURRENCE-ID;VALUE=DATE:20261207\r\nDTSTART:20261207T100000Z\r\nDTEND:20261207T110000Z\r\nSUMMARY:Déplacé\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = in_user_zone(input, tz);
        let out = calendar("Test", &events, tz);
        // 08:00 CET on 7 Dec is 07:00 UTC: the moved row's slot must match an instance of the series.
        assert!(
            out.contains("RECURRENCE-ID;TZID=Europe/Zurich:20261207T080000\r\n"),
            "{out}"
        );
        assert!(!out.contains("RECURRENCE-ID;VALUE=DATE"), "{out}");
    }

    #[test]
    fn plus_sign_is_accepted_on_a_duration() {
        let e = one_event("DTSTART:20261125T080000Z\r\nDURATION:+PT15M");
        assert_eq!(
            e.end,
            Some(Utc.with_ymd_and_hms(2026, 11, 25, 8, 15, 0).unwrap())
        );
    }

    #[test]
    fn all_day_duration_ends_at_local_midnight_across_dst() {
        // 2026-03-29 is the Europe/Zurich switch day (23 h): +24 h would end at 01:00 local, not midnight.
        let zurich = chrono_tz::Europe::Zurich;
        for (duration, expected) in [
            ("P1D", "2026-03-29T22:00:00Z"),
            ("P2D", "2026-03-30T22:00:00Z"),
            ("P1W", "2026-04-04T22:00:00Z"),
        ] {
            let input = format!(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:d\r\nDTSTART;VALUE=DATE:20260329\r\nDURATION:{duration}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            );
            let e = parse(&input, zurich).events.remove(0);
            assert!(e.all_day);
            assert_eq!(e.end, Some(expected.parse().unwrap()), "{duration}");
        }
    }

    #[test]
    fn unreadable_or_negative_duration_keeps_the_event_without_end() {
        for bad in [
            "PTxH",
            "P",
            "PT",
            "P1DT",
            "-PT15M",
            "PT1H2H",
            "P2W1D",
            "garbage",
            "P99999999999999D",
        ] {
            let e = one_event(&format!("DTSTART:20261125T080000Z\r\nDURATION:{bad}"));
            assert_eq!(e.end, None, "{bad}");
        }
    }
}
