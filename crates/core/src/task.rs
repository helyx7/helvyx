//! Task rules: which action is allowed from which status and where it leads, what a request
//! changes ([`decide`]), plus the times offered by « Me le rappeler » and « Reporter d'un jour ». No query and no HTTP.
//! Diagram and invariants: `docs/domain/tasks.md`.

use crate::lang::tr;
use crate::recurrence::to_utc;
use chrono::{DateTime, Datelike, Duration, NaiveDate, SubsecRound, Timelike, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

/// `tasks.status`. The trash is not a status: see [`TaskState::trashed_at`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Open,
    /// Kept overdue on purpose.
    Late,
    Done,
    /// Retired from Helvyx, source untouched.
    Dismissed,
}

/// What [`transition`] needs to know about a task.
#[derive(Debug, Clone)]
pub struct TaskState {
    pub status: TaskStatus,
    pub trashed_at: Option<String>,
    pub due_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskAction {
    Complete,
    /// The source ticked the line (`- [x]`) the task comes from.
    CompleteFromSource,
    KeepOverdue,
    /// New due date: `reschedule`, the ntfy postpone button, or a `PATCH` of the date.
    Reschedule,
    Snooze,
    CancelReminder,
    Dismiss,
    Reopen,
    /// The source moved the due date of a task that follows it. The state given
    /// to [`transition`] carries the new date (#81).
    SourceDueChange,
    /// Out of the trash, or out of the retired tasks.
    Restore,
    /// Leaves a tombstone. Whether the user may ask for it: `trash::can_delete_for_good`.
    DeleteForGood,
}

/// Why an action is refused; the text is shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskRefusal {
    Trashed,
    Inactive,
    NotOverdue,
    UnknownAction,
    NoDueDate,
    DueDatePast,
    NoReminder,
    ReminderPast,
    UnknownSnooze,
    InvalidDate,
}

impl std::fmt::Display for TaskRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Trashed => tr(
                "this task is in the trash: restore it first",
                "cette tâche est dans la corbeille : restaure-la d'abord",
            ),
            Self::Inactive => tr(
                "this task is no longer active",
                "cette tâche n'est plus active",
            ),
            Self::NotOverdue => tr(
                "this task is not overdue yet",
                "cette tâche n'est pas encore en retard",
            ),
            Self::UnknownAction => tr("invalid task action", "action de tâche invalide"),
            Self::NoDueDate => tr("choose a new due date", "choisis une nouvelle échéance"),
            Self::DueDatePast => tr(
                "the new due date must be in the future",
                "la nouvelle échéance doit être dans le futur",
            ),
            Self::NoReminder => tr("choose when to be reminded", "choisis quand te le rappeler"),
            Self::ReminderPast => tr(
                "the reminder must be in the future",
                "le rappel doit être dans le futur",
            ),
            Self::UnknownSnooze => tr(
                "invalid reminder time (1h, evening, tomorrow, monday)",
                "report invalide (1h, evening, tomorrow, monday)",
            ),
            Self::InvalidDate => tr(
                "invalid date: use an ISO date with timezone",
                "date invalide : utilise une date ISO avec fuseau",
            ),
        })
    }
}

impl std::error::Error for TaskRefusal {}

impl TaskState {
    pub fn require_not_trashed(&self) -> Result<(), TaskRefusal> {
        if self.trashed_at.is_some() {
            return Err(TaskRefusal::Trashed);
        }
        Ok(())
    }

    pub fn require_active(&self) -> Result<(), TaskRefusal> {
        self.require_not_trashed()?;
        match self.status {
            TaskStatus::Open | TaskStatus::Late => Ok(()),
            TaskStatus::Done | TaskStatus::Dismissed => Err(TaskRefusal::Inactive),
        }
    }

    fn is_overdue(&self, now: DateTime<Utc>) -> bool {
        self.due_at
            .as_deref()
            .and_then(|due| DateTime::parse_from_rfc3339(due).ok())
            .is_some_and(|due| due < now)
    }
}

/// The status after `action`, or why it is refused. The same status back means
/// the action does not move the task.
pub fn transition(
    state: &TaskState,
    action: TaskAction,
    now: DateTime<Utc>,
) -> Result<TaskStatus, TaskRefusal> {
    use TaskStatus::{Dismissed, Done, Late, Open};
    let status = state.status;
    match action {
        // Already there: accepted without effect, even in the trash.
        TaskAction::Complete if status == Done => Ok(Done),
        TaskAction::KeepOverdue if status == Late => Ok(Late),
        TaskAction::Dismiss if status == Dismissed => Ok(Dismissed),

        TaskAction::Complete => state.require_active().map(|()| Done),
        TaskAction::KeepOverdue => {
            state.require_active()?;
            if state.is_overdue(now) {
                Ok(Late)
            } else {
                Err(TaskRefusal::NotOverdue)
            }
        }
        TaskAction::Dismiss => state.require_active().map(|()| Dismissed),
        TaskAction::Reschedule => state.require_active().map(|()| Open),
        // A snoozed overdue task counts as kept, so it leaves « À décider ».
        TaskAction::Snooze => {
            state.require_active()?;
            Ok(if state.is_overdue(now) { Late } else { status })
        }
        TaskAction::CancelReminder => state.require_active().map(|()| status),
        TaskAction::Reopen => {
            state.require_not_trashed()?;
            Ok(match status {
                Done | Dismissed => Open,
                Open | Late => status,
            })
        }

        // The sync and the trash act on trashed tasks too.
        TaskAction::CompleteFromSource => match status {
            Open | Late => Ok(Done),
            Done | Dismissed => Err(TaskRefusal::Inactive),
        },
        // A later source date takes a kept-late task out of « en retard ».
        TaskAction::SourceDueChange => match status {
            Late if !state.is_overdue(now) => Ok(Open),
            Open | Late => Ok(status),
            Done | Dismissed => Err(TaskRefusal::Inactive),
        },
        TaskAction::Restore => Ok(match status {
            Dismissed => Open,
            Open | Late | Done => status,
        }),
        TaskAction::DeleteForGood => Ok(match status {
            Open | Late => Dismissed,
            Done | Dismissed => status,
        }),
    }
}

/// What the user asks of a task: the body of `POST /api/tasks/{id}/action`.
#[derive(Deserialize)]
pub struct TaskActionRequest {
    action: String,
    due_at: Option<String>,
    /// For `snooze`: an exact time to be reminded at...
    remind_at: Option<String>,
    /// ...or a preset: 1h | evening | tomorrow | monday.
    #[serde(default)]
    preset: Option<String>,
}

/// What an accepted [`TaskActionRequest`] changes, with the new status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskChange {
    /// Already so.
    Nothing,
    Complete,
    KeepOverdue(TaskStatus),
    /// The new due date.
    Reschedule(TaskStatus, DateTime<Utc>),
    Dismiss(TaskStatus),
    /// When to remind. The original due date is kept, the task leaves the
    /// active lists until then.
    Snooze(TaskStatus, DateTime<Utc>),
    CancelReminder,
    Reopen(TaskStatus),
}

/// What `req` changes, or why it is refused. The state is checked before the rest of the request.
pub fn decide(
    state: &TaskState,
    req: &TaskActionRequest,
    now: DateTime<Utc>,
    tz: Tz,
) -> Result<TaskChange, TaskRefusal> {
    let next_status = |action| transition(state, action, now);
    let unless_same = |status, change| {
        if status == state.status {
            TaskChange::Nothing
        } else {
            change
        }
    };
    Ok(match req.action.as_str() {
        "complete" => unless_same(next_status(TaskAction::Complete)?, TaskChange::Complete),
        "keep_overdue" => {
            let status = next_status(TaskAction::KeepOverdue)?;
            unless_same(status, TaskChange::KeepOverdue(status))
        }
        "reschedule" => {
            let status = next_status(TaskAction::Reschedule)?;
            let due_at = parse_time(req.due_at.as_deref().ok_or(TaskRefusal::NoDueDate)?)?;
            if due_at <= now {
                return Err(TaskRefusal::DueDatePast);
            }
            TaskChange::Reschedule(status, due_at)
        }
        "dismiss" => {
            let status = next_status(TaskAction::Dismiss)?;
            unless_same(status, TaskChange::Dismiss(status))
        }
        "snooze" => {
            let status = next_status(TaskAction::Snooze)?;
            let remind = match (req.preset.as_deref(), req.remind_at.as_deref()) {
                (Some(preset), _) => Snooze::parse(preset)?.target(now, tz),
                (None, Some(raw)) => parse_time(raw)?,
                (None, None) => return Err(TaskRefusal::NoReminder),
            };
            if remind <= now {
                return Err(TaskRefusal::ReminderPast);
            }
            TaskChange::Snooze(status, remind)
        }
        "cancel_reminder" => {
            next_status(TaskAction::CancelReminder)?;
            TaskChange::CancelReminder
        }
        "reopen" => {
            let status = next_status(TaskAction::Reopen)?;
            unless_same(status, TaskChange::Reopen(status))
        }
        _ => return Err(TaskRefusal::UnknownAction),
    })
}

/// A time as the API takes it, to the second.
pub fn parse_time(raw: &str) -> Result<DateTime<Utc>, TaskRefusal> {
    let date = DateTime::parse_from_rfc3339(raw).map_err(|_| TaskRefusal::InvalidDate)?;
    Ok(date.with_timezone(&Utc).trunc_subsecs(0))
}

/// Snooze presets shared by the API (`action: "snooze"`) and ntfy buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snooze {
    /// +1 h from now.
    Hour,
    /// Next 18:00 (today, or tomorrow when it is already past).
    Evening,
    /// Tomorrow 08:00.
    Tomorrow,
    /// Next Monday 08:00 (a week later when today is Monday).
    Monday,
}

impl Snooze {
    pub fn parse(raw: &str) -> Result<Self, TaskRefusal> {
        match raw {
            "1h" => Ok(Self::Hour),
            "evening" => Ok(Self::Evening),
            "tomorrow" => Ok(Self::Tomorrow),
            "monday" => Ok(Self::Monday),
            _ => Err(TaskRefusal::UnknownSnooze),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hour => tr("in 1 h", "dans 1 h"),
            Self::Evening => tr("tonight 18:00", "ce soir 18:00"),
            Self::Tomorrow => tr("tomorrow 08:00", "demain 08:00"),
            Self::Monday => tr("Monday 08:00", "lundi 08:00"),
        }
    }

    /// Target time, computed in the calendar timezone.
    pub fn target(self, now: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
        let local = now.with_timezone(&tz);
        let today = local.date_naive();
        let at = |d: NaiveDate, h: u32| {
            to_utc(tz, d.and_hms_opt(h, 0, 0).unwrap_or_default()).unwrap_or(now)
        };
        match self {
            Self::Hour => (now + Duration::hours(1))
                .with_second(0)
                .unwrap_or(now + Duration::hours(1)),
            Self::Evening => {
                let tonight = at(today, 18);
                if tonight > now {
                    tonight
                } else {
                    at(today + Duration::days(1), 18)
                }
            }
            Self::Tomorrow => at(today + Duration::days(1), 8),
            Self::Monday => {
                let ahead = (7 - local.weekday().num_days_from_monday()) % 7;
                let ahead = if ahead == 0 { 7 } else { ahead };
                debug_assert_eq!(
                    (today + Duration::days(ahead as i64)).weekday(),
                    Weekday::Mon
                );
                at(today + Duration::days(ahead as i64), 8)
            }
        }
    }
}

/// Next due date for "Reporter d'un jour": one day later, keeping the time
/// of day, and at least an hour ahead. The hour matters: the reminder key of
/// the new due time is written now, and a due time a moment away would turn
/// overdue (and push) before the next reminder cycle (#39).
///
/// "One day" is a calendar day in the notifier timezone, not 24 h: across a
/// DST change the local wall time (e.g. 09:00) stays the same.
pub fn postponed_due(due: Option<&str>, now: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
    let base = due
        .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(now);
    let mut next = add_local_day(base, tz);
    while next <= now + Duration::hours(1) {
        next = add_local_day(next, tz);
    }
    next
}

/// Same local time on the next day. A time that does not exist (spring DST
/// gap) moves one hour later; 24 h is the last-resort fallback.
fn add_local_day(at: DateTime<Utc>, tz: Tz) -> DateTime<Utc> {
    let local = at.with_timezone(&tz).naive_local() + Duration::days(1);
    to_utc(tz, local).unwrap_or(at + Duration::days(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskRefusal::{Inactive, NotOverdue, Trashed};
    use TaskStatus::{Dismissed, Done, Late, Open};
    use chrono::TimeZone;

    const STATUSES: [TaskStatus; 4] = [Open, Late, Done, Dismissed];
    const ACTIONS: [TaskAction; 11] = [
        TaskAction::Complete,
        TaskAction::CompleteFromSource,
        TaskAction::KeepOverdue,
        TaskAction::Reschedule,
        TaskAction::Snooze,
        TaskAction::CancelReminder,
        TaskAction::Dismiss,
        TaskAction::Reopen,
        TaskAction::Restore,
        TaskAction::DeleteForGood,
        TaskAction::SourceDueChange,
    ];

    /// No wildcard: a new variant stops the build here. Add it to the list above too.
    #[test]
    fn the_tables_cover_every_status_and_action() {
        for (i, status) in STATUSES.into_iter().enumerate() {
            let position = match status {
                Open => 0,
                Late => 1,
                Done => 2,
                Dismissed => 3,
            };
            assert_eq!(position, i);
        }
        for (i, action) in ACTIONS.into_iter().enumerate() {
            let position = match action {
                TaskAction::Complete => 0,
                TaskAction::CompleteFromSource => 1,
                TaskAction::KeepOverdue => 2,
                TaskAction::Reschedule => 3,
                TaskAction::Snooze => 4,
                TaskAction::CancelReminder => 5,
                TaskAction::Dismiss => 6,
                TaskAction::Reopen => 7,
                TaskAction::Restore => 8,
                TaskAction::DeleteForGood => 9,
                TaskAction::SourceDueChange => 10,
            };
            assert_eq!(position, i);
        }
    }

    type Outcome = Result<TaskStatus, TaskRefusal>;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap()
    }

    fn act(status: TaskStatus, action: TaskAction, due: Option<&str>, trashed: bool) -> Outcome {
        let state = TaskState {
            status,
            trashed_at: trashed.then(|| "2026-12-17T00:00:00Z".into()),
            due_at: due.map(Into::into),
        };
        transition(&state, action, now())
    }

    /// Outcomes from open, late, done, dismissed, in that order.
    fn check(action: TaskAction, due: Option<&str>, trashed: bool, expected: [Outcome; 4]) {
        for (from, expected) in STATUSES.into_iter().zip(expected) {
            assert_eq!(
                act(from, action, due, trashed),
                expected,
                "{action:?} from {from:?}, due {due:?}, trashed {trashed}"
            );
        }
    }

    const PAST: Option<&str> = Some("2026-12-18T11:59:59Z");
    const FUTURE: Option<&str> = Some("2026-12-18T12:00:01Z");
    const REFUSED: Outcome = Err(Inactive);
    const IN_TRASH: Outcome = Err(Trashed);

    #[test]
    fn only_an_active_task_can_be_completed() {
        for due in [None, PAST, FUTURE] {
            check(
                TaskAction::Complete,
                due,
                false,
                [Ok(Done), Ok(Done), Ok(Done), REFUSED],
            );
        }
    }

    #[test]
    fn a_ticked_source_line_completes_an_active_task_even_in_the_trash() {
        for trashed in [false, true] {
            check(
                TaskAction::CompleteFromSource,
                FUTURE,
                trashed,
                [Ok(Done), Ok(Done), REFUSED, REFUSED],
            );
        }
    }

    #[test]
    fn only_an_overdue_task_can_be_kept_late() {
        check(
            TaskAction::KeepOverdue,
            PAST,
            false,
            [Ok(Late), Ok(Late), REFUSED, REFUSED],
        );
        for due in [None, FUTURE, Some("pas une date")] {
            check(
                TaskAction::KeepOverdue,
                due,
                false,
                [Err(NotOverdue), Ok(Late), REFUSED, REFUSED],
            );
        }
    }

    #[test]
    fn a_task_due_right_now_is_not_overdue() {
        let due = Some("2026-12-18T13:00:00+01:00");
        assert_eq!(
            act(Open, TaskAction::KeepOverdue, due, false),
            Err(NotOverdue)
        );
        assert_eq!(act(Open, TaskAction::Snooze, due, false), Ok(Open));
        let state = TaskState {
            status: Open,
            trashed_at: None,
            due_at: due.map(Into::into),
        };
        let later = now() + Duration::seconds(1);
        assert_eq!(transition(&state, TaskAction::KeepOverdue, later), Ok(Late));
    }

    #[test]
    fn a_new_due_date_reopens_a_late_task_but_not_a_closed_one() {
        for due in [None, PAST, FUTURE] {
            check(
                TaskAction::Reschedule,
                due,
                false,
                [Ok(Open), Ok(Open), REFUSED, REFUSED],
            );
        }
    }

    #[test]
    fn a_later_source_date_takes_a_late_task_out_of_late() {
        for (due, late_becomes) in [(FUTURE, Open), (None, Open), (PAST, Late)] {
            for trashed in [false, true] {
                check(
                    TaskAction::SourceDueChange,
                    due,
                    trashed,
                    [Ok(Open), Ok(late_becomes), REFUSED, REFUSED],
                );
            }
        }
    }

    #[test]
    fn snoozing_an_overdue_open_task_keeps_it_late() {
        check(
            TaskAction::Snooze,
            PAST,
            false,
            [Ok(Late), Ok(Late), REFUSED, REFUSED],
        );
        for due in [None, FUTURE] {
            check(
                TaskAction::Snooze,
                due,
                false,
                [Ok(Open), Ok(Late), REFUSED, REFUSED],
            );
        }
    }

    #[test]
    fn cancelling_a_reminder_never_changes_the_status() {
        check(
            TaskAction::CancelReminder,
            PAST,
            false,
            [Ok(Open), Ok(Late), REFUSED, REFUSED],
        );
    }

    #[test]
    fn only_an_active_task_can_be_dismissed() {
        check(
            TaskAction::Dismiss,
            PAST,
            false,
            [Ok(Dismissed), Ok(Dismissed), REFUSED, Ok(Dismissed)],
        );
    }

    #[test]
    fn reopening_brings_a_closed_task_back_and_leaves_an_active_one_alone() {
        check(
            TaskAction::Reopen,
            PAST,
            false,
            [Ok(Open), Ok(Late), Ok(Open), Ok(Open)],
        );
    }

    #[test]
    fn in_the_trash_user_actions_are_refused_unless_already_done() {
        let t = IN_TRASH;
        check(TaskAction::Complete, PAST, true, [t, t, Ok(Done), t]);
        check(TaskAction::KeepOverdue, PAST, true, [t, Ok(Late), t, t]);
        check(TaskAction::Dismiss, PAST, true, [t, t, t, Ok(Dismissed)]);
        for action in [
            TaskAction::Reschedule,
            TaskAction::Snooze,
            TaskAction::CancelReminder,
            TaskAction::Reopen,
        ] {
            check(action, PAST, true, [t; 4]);
        }
    }

    #[test]
    fn restoring_only_reopens_a_dismissed_task() {
        for trashed in [false, true] {
            check(
                TaskAction::Restore,
                PAST,
                trashed,
                [Ok(Open), Ok(Late), Ok(Done), Ok(Open)],
            );
        }
    }

    #[test]
    fn a_tombstone_is_never_active() {
        for trashed in [false, true] {
            check(
                TaskAction::DeleteForGood,
                PAST,
                trashed,
                [Ok(Dismissed), Ok(Dismissed), Ok(Done), Ok(Dismissed)],
            );
        }
    }

    /// Invariants over every status, action, due date and trash state.
    #[test]
    fn invariants_hold_for_every_transition() {
        for from in STATUSES {
            for action in ACTIONS {
                for due in [None, PAST, FUTURE] {
                    for trashed in [false, true] {
                        let Ok(to) = act(from, action, due, trashed) else {
                            continue;
                        };
                        let context = format!("{action:?} from {from:?}, due {due:?}");
                        if from != Late && to == Late {
                            assert_eq!((from, due), (Open, PAST), "late: {context}");
                        }
                        if from != Done && to == Done {
                            assert!(matches!(from, Open | Late), "done: {context}");
                        }
                        if matches!(from, Done | Dismissed) && matches!(to, Open | Late) {
                            assert_eq!(to, Open, "{context}");
                            assert!(
                                matches!(action, TaskAction::Reopen | TaskAction::Restore),
                                "back to active: {context}"
                            );
                        }
                        assert_ne!((from, to), (Done, Dismissed), "{context}");
                        assert_ne!((from, to), (Dismissed, Done), "{context}");
                    }
                }
            }
        }
    }

    const TZ: Tz = chrono_tz::Europe::Zurich;

    #[test]
    fn a_request_is_decided_from_the_state_then_from_its_time() {
        let ask = |status, action: &str, at: Option<&str>| {
            let state = TaskState {
                status,
                trashed_at: None,
                due_at: PAST.map(Into::into),
            };
            let req = TaskActionRequest {
                action: action.into(),
                due_at: at.map(Into::into),
                remind_at: at.map(Into::into),
                preset: None,
            };
            decide(&state, &req, now(), TZ)
        };
        let soon = now() + Duration::seconds(1);
        for (status, action, at, expected) in [
            (
                Open,
                "reschedule",
                FUTURE,
                Ok(TaskChange::Reschedule(Open, soon)),
            ),
            (Open, "snooze", FUTURE, Ok(TaskChange::Snooze(Late, soon))),
            (Late, "keep_overdue", None, Ok(TaskChange::Nothing)),
            (Late, "reopen", None, Ok(TaskChange::Nothing)),
            // Right now is not in the future.
            (
                Open,
                "reschedule",
                Some("2026-12-18T12:00:00.9Z"),
                Err(TaskRefusal::DueDatePast),
            ),
            (
                Open,
                "snooze",
                Some("2026-12-18T12:00:00.9Z"),
                Err(TaskRefusal::ReminderPast),
            ),
            (Done, "snooze", None, Err(Inactive)),
            (Done, "supprimer", None, Err(TaskRefusal::UnknownAction)),
        ] {
            assert_eq!(
                ask(status, action, at),
                expected,
                "{action} from {status:?}"
            );
        }
    }

    fn local(s: &str) -> DateTime<Utc> {
        to_utc(
            TZ,
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap(),
        )
        .unwrap()
    }

    fn fmt(d: DateTime<Utc>) -> String {
        d.with_timezone(&TZ).format("%a %d.%m %H:%M").to_string()
    }

    #[test]
    fn snooze_presets_in_local_time() {
        let mon_10 = local("2026-11-30 10:00"); // Monday
        assert_eq!(fmt(Snooze::Hour.target(mon_10, TZ)), "Mon 30.11 11:00");
        assert_eq!(fmt(Snooze::Evening.target(mon_10, TZ)), "Mon 30.11 18:00");
        assert_eq!(
            fmt(Snooze::Evening.target(local("2026-11-30 19:00"), TZ)),
            "Tue 01.12 18:00"
        );
        assert_eq!(fmt(Snooze::Tomorrow.target(mon_10, TZ)), "Tue 01.12 08:00");
        assert_eq!(fmt(Snooze::Monday.target(mon_10, TZ)), "Mon 07.12 08:00");
        assert_eq!(
            fmt(Snooze::Monday.target(local("2026-12-03 23:30"), TZ)),
            "Mon 07.12 08:00"
        );
        assert!(Snooze::parse("2h").is_err());
    }

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn postpone_never_lands_within_the_hour() {
        // 11:00 today is only 30 min away: the postpone goes to tomorrow 11:00.
        let now = utc("2026-11-29T10:30:00Z");
        let next = postponed_due(Some("2026-11-28T11:00:00Z"), now, chrono_tz::UTC);
        assert_eq!(next.to_rfc3339(), "2026-11-30T11:00:00+00:00");
    }

    #[test]
    fn postpone_keeps_time_and_lands_in_future() {
        let now = utc("2026-11-29T10:00:00Z");
        let tz = chrono_tz::UTC;
        let soon = postponed_due(Some("2026-11-29T14:00:00Z"), now, tz);
        assert_eq!(soon.to_rfc3339(), "2026-11-30T14:00:00+00:00");
        let late = postponed_due(Some("2026-11-25T08:00:00Z"), now, tz);
        assert_eq!(late.to_rfc3339(), "2026-11-30T08:00:00+00:00");
        let none = postponed_due(None, now, tz);
        assert_eq!(none.to_rfc3339(), "2026-11-30T10:00:00+00:00");
    }

    #[test]
    fn postpone_keeps_local_wall_time_across_dst() {
        let tz = chrono_tz::Europe::Zurich;
        // Spring: 2026-03-28 09:00 CET (08:00Z) -> 2026-03-29 09:00 CEST (07:00Z).
        let spring = postponed_due(
            Some("2026-03-28T08:00:00Z"),
            utc("2026-03-28T06:00:00Z"),
            tz,
        );
        assert_eq!(spring, utc("2026-03-29T07:00:00Z"));
        // Autumn: 2026-10-24 09:00 CEST (07:00Z) -> 2026-10-25 09:00 CET (08:00Z).
        let autumn = postponed_due(
            Some("2026-10-24T07:00:00Z"),
            utc("2026-10-24T06:00:00Z"),
            tz,
        );
        assert_eq!(autumn, utc("2026-10-25T08:00:00Z"));
        // 02:30 on 2026-03-29 does not exist in Zurich: moved to 03:30 CEST.
        let gap = postponed_due(
            Some("2026-03-28T01:30:00Z"),
            utc("2026-03-28T00:00:00Z"),
            tz,
        );
        assert_eq!(gap, utc("2026-03-29T01:30:00Z"));
    }

    #[test]
    fn every_snooze_preset_has_a_name_and_a_label() {
        for (raw, preset, label) in [
            ("1h", Snooze::Hour, "in 1 h"),
            ("evening", Snooze::Evening, "tonight 18:00"),
            ("tomorrow", Snooze::Tomorrow, "tomorrow 08:00"),
            ("monday", Snooze::Monday, "Monday 08:00"),
        ] {
            assert_eq!(Snooze::parse(raw), Ok(preset));
            assert_eq!(preset.label(), label);
        }
        assert_eq!(
            Snooze::parse("2h").unwrap_err().to_string(),
            "invalid reminder time (1h, evening, tomorrow, monday)"
        );
    }

    #[test]
    fn a_snooze_always_lands_in_the_future() {
        // At 18:00 sharp, "this evening" is tomorrow evening.
        let six = local("2026-12-18 18:00");
        assert_eq!(fmt(Snooze::Evening.target(six, TZ)), "Sat 19.12 18:00");
        // 08:00 stays 08:00 local after the spring clock change (29.03.2026).
        let before = local("2026-03-28 10:00");
        assert_eq!(
            Snooze::Tomorrow.target(before, TZ),
            utc("2026-03-29T06:00:00Z")
        );
        for hour in 0..24 * 8 {
            let now = six + Duration::hours(hour);
            for preset in [
                Snooze::Hour,
                Snooze::Evening,
                Snooze::Tomorrow,
                Snooze::Monday,
            ] {
                assert!(preset.target(now, TZ) > now, "{preset:?} at {now}");
            }
        }
    }

    #[test]
    fn postponing_an_unreadable_date_counts_from_now() {
        let now = utc("2026-12-18T10:00:00Z");
        assert_eq!(
            postponed_due(Some("pas une date"), now, TZ),
            utc("2026-12-19T10:00:00Z")
        );
    }
}
