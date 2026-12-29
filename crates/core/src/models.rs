use crate::stamp::Stamp;
use crate::task::{TaskState, TaskStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Encode, FromRow, Postgres, Type};

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub created_at: Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Source {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub config: String,
    pub enabled: bool,
    pub schedule_hours: i64,
    pub last_sync_at: Option<Stamp>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    /// Warning of the last full read (unreadable events); kept by a 304 and by an error.
    #[serde(default)]
    pub unreadable_note: Option<String>,
    pub created_at: Stamp,
    #[serde(skip)]
    pub http_etag: Option<String>,
    #[serde(skip)]
    pub http_last_modified: Option<String>,
    /// Chosen calendar hue (palette value as text), `None` for the automatic one.
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Item {
    pub id: i64,
    pub source_id: Option<i64>,
    pub external_id: String,
    pub kind: String,
    pub title: String,
    pub summary: Option<String>,
    pub body_md: Option<String>,
    pub url: Option<String>,
    pub author: Option<String>,
    pub category: Option<String>,
    pub labels: Option<String>,
    pub due_at: Option<Stamp>,
    pub start_at: Option<Stamp>,
    pub end_at: Option<Stamp>,
    pub status: String,
    pub priority: i64,
    pub content_hash: Option<String>,
    pub raw: Option<String>,
    pub fetched_at: Stamp,
    pub created_at: Stamp,
    pub updated_at: Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Document {
    pub id: i64,
    pub item_id: Option<i64>,
    pub title: String,
    pub path: String,
    pub mime: Option<String>,
    pub sha256: String,
    pub size: i64,
    pub pages: Option<i64>,
    pub created_at: Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Annotation {
    pub id: i64,
    pub document_id: i64,
    pub user_id: i64,
    pub page: i64,
    pub kind: String,
    pub rect: Option<String>,
    pub color: Option<String>,
    pub note_md: Option<String>,
    pub created_at: Stamp,
    pub updated_at: Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Note {
    pub id: i64,
    pub item_id: Option<i64>,
    pub document_id: Option<i64>,
    pub title: String,
    pub body_md: String,
    /// JSON array of tags.
    pub tags: String,
    pub pinned: bool,
    pub created_at: Stamp,
    pub updated_at: Stamp,
    pub event_id: Option<i64>,
    /// Empty when the note has none.
    pub category: String,
    /// Filled by the notes API only (absent from `SELECT *`).
    #[sqlx(default)]
    #[serde(default)]
    pub event_title: Option<String>,
    #[sqlx(default)]
    #[serde(default)]
    pub document_title: Option<String>,
    /// Changes with the stored content. Opaque: compare it, nothing else. Set by [`Note::versioned`].
    #[sqlx(default)]
    #[serde(default)]
    pub version: String,
}

impl Note {
    /// Fills `version`: a hash of the stored fields. `updated_at` alone only has seconds.
    pub fn versioned(mut self) -> Self {
        let stored = serde_json::json!([
            self.id,
            self.item_id,
            self.document_id,
            self.title,
            self.body_md,
            self.tags,
            self.pinned,
            self.updated_at,
            self.event_id,
            self.category,
        ]);
        self.version = hex::encode(Sha256::digest(stored.to_string()));
        self
    }
}

/// A boolean that the API has always sent as 0 or 1 (#135).
pub mod zero_one {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(flag: &bool, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64((*flag).into())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
        Ok(i64::deserialize(d)? != 0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Event {
    pub id: i64,
    pub item_id: Option<i64>,
    pub uid: String,
    pub title: String,
    pub start_at: Stamp,
    pub end_at: Option<Stamp>,
    #[serde(with = "zero_one")]
    pub all_day: bool,
    pub location: Option<String>,
    pub rrule: Option<String>,
    /// IANA zone the series is repeated in; `None`: the user's (see `recurrence::series_tz`).
    pub rrule_tz: Option<String>,
    /// Extra occurrences given one by one (`RDATE`): JSON array of RFC3339 instants.
    pub rdates: Option<String>,
    /// The calendar gives extra dates that could not be read, so they are not shown.
    #[serde(default)]
    pub has_rdate: bool,
    pub category: Option<String>,
    pub labels: Option<String>,
    pub created_at: Stamp,
    pub description: Option<String>,
    pub color: Option<String>,
    pub reminder_minutes: Option<i64>,
    #[serde(with = "zero_one")]
    pub hidden: bool,
    pub note: Option<String>,
    #[serde(with = "zero_one")]
    pub manual: bool,
    pub updated_at: Option<Stamp>,
    pub trashed_at: Option<Stamp>,
    #[serde(with = "zero_one")]
    pub archived: bool,
    /// Deleted occurrences of the series: JSON array of RFC3339 instants.
    pub exdates: Option<String>,
    /// Minutes before. `None`: the setting shared by every event; empty: no reminder.
    pub reminders: Option<Vec<i64>>,
    pub url: Option<String>,
    /// Filled by the event queries only (absent from `SELECT *`): the source
    /// of the event's item, `None` for manual events.
    #[sqlx(default)]
    #[serde(default)]
    pub source_id: Option<i64>,
    #[sqlx(default)]
    #[serde(default)]
    pub source_name: Option<String>,
    /// Calendar hue of the source (`None` = automatic, or a manual event).
    #[sqlx(default)]
    #[serde(default)]
    pub source_color: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Task {
    pub id: i64,
    pub item_id: Option<i64>,
    pub title: String,
    pub due_at: Option<Stamp>,
    pub remind_at: Option<Stamp>,
    pub done_at: Option<Stamp>,
    pub priority: i64,
    pub category: Option<String>,
    pub labels: Option<String>,
    pub status: TaskStatus,
    pub created_at: Stamp,
    #[serde(with = "zero_one")]
    pub managed_by_source: bool,
    /// The user's description, else the linked item's body (see `TASK_COLUMNS`).
    pub description: Option<String>,
    #[serde(with = "zero_one")]
    pub due_all_day: bool,
    pub recurrence: Option<String>,
    pub estimate_minutes: Option<i64>,
    pub event_id: Option<i64>,
    pub position: i64,
    pub origin: String,
    pub updated_at: Option<Stamp>,
    pub trashed_at: Option<Stamp>,
    /// Days written in an Obsidian note (⏳ and 🛫): when to work on it, not when it is due.
    pub scheduled_date: Option<chrono::NaiveDate>,
    pub start_date: Option<chrono::NaiveDate>,
}

impl Task {
    pub fn state(&self) -> TaskState {
        TaskState::new(self.status, self.trashed_at.clone(), self.due_at.clone())
    }
}

impl TaskState {
    /// From the columns of a `tasks` row.
    pub fn new(status: TaskStatus, trashed_at: Option<Stamp>, due_at: Option<Stamp>) -> Self {
        Self {
            status,
            trashed_at: trashed_at.map(Into::into),
            due_at: due_at.map(Into::into),
        }
    }
}

/// `tasks.status` is a `text` column.
impl Type<Postgres> for TaskStatus {
    fn type_info() -> PgTypeInfo {
        <str as Type<Postgres>>::type_info()
    }

    fn compatible(ty: &PgTypeInfo) -> bool {
        <str as Type<Postgres>>::compatible(ty)
    }
}

impl Encode<'_, Postgres> for TaskStatus {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        let word = match self {
            Self::Open => "open",
            Self::Late => "late",
            Self::Done => "done",
            Self::Dismissed => "dismissed",
        };
        <&str as Encode<Postgres>>::encode(word, buf)
    }
}

impl<'r> Decode<'r, Postgres> for TaskStatus {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        match <&str as Decode<Postgres>>::decode(value)? {
            "open" => Ok(Self::Open),
            "late" => Ok(Self::Late),
            "done" => Ok(Self::Done),
            "dismissed" => Ok(Self::Dismissed),
            other => Err(format!("invalid value {other:?} for enum TaskStatus").into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Notification {
    pub id: i64,
    pub item_id: Option<i64>,
    pub title: String,
    pub body: Option<String>,
    pub channel: String,
    pub priority: i64,
    pub scheduled_at: Option<Stamp>,
    pub sent_at: Option<Stamp>,
    pub status: String,
    pub actions: Option<String>,
    pub created_at: Stamp,
    pub dedupe_key: Option<String>,
    pub kind: String,
    pub task_id: Option<i64>,
    pub tags: Option<String>,
    pub click: Option<String>,
    pub error: Option<String>,
    pub attempts: i64,
    pub event_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SyncRun {
    pub id: i64,
    pub source_id: i64,
    pub started_at: Stamp,
    pub finished_at: Option<Stamp>,
    pub status: String,
    pub items_new: i64,
    pub items_updated: i64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub rules: String,
    pub sort: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dashboard {
    pub totals: Totals,
    pub by_kind: Vec<CountRow>,
    pub per_day: Vec<DayRow>,
    pub upcoming: Vec<Item>,
    pub overdue: Vec<Item>,
    pub recent: Vec<Item>,
    pub last_runs: Vec<SyncRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, FromRow)]
pub struct Totals {
    pub items: i64,
    pub unread: i64,
    pub documents: i64,
    pub notes: i64,
    pub events_upcoming: i64,
    pub tasks_open: i64,
    pub tasks_overdue: i64,
    /// Past events waiting for a decision (À décider).
    pub past_events: i64,
    /// Trashed tasks and events.
    pub trash: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CountRow {
    pub key: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct DayRow {
    pub day: String,
    pub count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskStatus::{Dismissed, Done, Late, Open};

    #[tokio::test]
    async fn json_and_sql_values_are_the_ones_already_stored() {
        let pool = crate::testdb::pool().await;
        for (status, text) in [
            (Open, "open"),
            (Late, "late"),
            (Done, "done"),
            (Dismissed, "dismissed"),
        ] {
            assert_eq!(serde_json::to_value(status).unwrap(), text);
            assert_eq!(
                serde_json::from_value::<TaskStatus>(text.into()).unwrap(),
                status
            );
            let (stored, read): (String, TaskStatus) = sqlx::query_as("SELECT $1, $2")
                .bind(status)
                .bind(text)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!((stored.as_str(), read), (text, status));
        }
    }
}
