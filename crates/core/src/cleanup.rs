//! Editable defaults (#54): how long retired tasks, done tasks and past
//! events stay visible, and how long the trash keeps them. `config.toml` gives
//! the defaults; values saved in the database (`settings`, key `cleanup`) win.

use crate::db;
use crate::lang::tr;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::PgPool;

pub const KEY: &str = "cleanup";
/// Keys a client may set, in display order.
pub const KEYS: [&str; 5] = [
    "read_item_days",
    "retired_task_days",
    "done_task_days",
    "past_event_days",
    "trash_days",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanupSettings {
    /// Days a read inbox item stays before it is archived (1 to 365).
    pub read_item_days: i64,
    /// Days a retired task stays in the lists before the Corbeille (1 to 30).
    pub retired_task_days: i64,
    /// Days a done task stays struck through in the lists (1 to 30).
    pub done_task_days: i64,
    /// Days a past event stays in the agenda before it is archived (1 to 30).
    pub past_event_days: i64,
    /// Days trashed items wait before they are deleted for good (1 to 365).
    pub trash_days: i64,
}

impl Default for CleanupSettings {
    fn default() -> Self {
        Self {
            read_item_days: 7,
            retired_task_days: 3,
            done_task_days: 1,
            past_event_days: 2,
            trash_days: 30,
        }
    }
}

impl CleanupSettings {
    /// Check one value. Errors are French, user-facing.
    pub fn check(key: &str, value: i64) -> Result<(), String> {
        match key {
            "trash_days" | "read_item_days" if (1..=365).contains(&value) => Ok(()),
            "trash_days" => Err(tr(
                "trash: between 1 and 365 days",
                "corbeille : entre 1 et 365 jours",
            )
            .into()),
            "read_item_days" => Err(tr(
                "archiving read items: between 1 and 365 days",
                "archivage des éléments lus : entre 1 et 365 jours",
            )
            .into()),
            "retired_task_days" | "done_task_days" | "past_event_days"
                if (1..=30).contains(&value) =>
            {
                Ok(())
            }
            "retired_task_days" | "done_task_days" | "past_event_days" => Err(tr(
                "delay: between 1 and 30 days",
                "délai : entre 1 et 30 jours",
            )
            .into()),
            other => Err(tr!("unknown setting: {other}", "réglage inconnu : {other}")),
        }
    }

    fn get(&self, key: &str) -> i64 {
        match key {
            "read_item_days" => self.read_item_days,
            "retired_task_days" => self.retired_task_days,
            "done_task_days" => self.done_task_days,
            "past_event_days" => self.past_event_days,
            _ => self.trash_days,
        }
    }

    fn set(&mut self, key: &str, value: i64) {
        match key {
            "read_item_days" => self.read_item_days = value,
            "retired_task_days" => self.retired_task_days = value,
            "done_task_days" => self.done_task_days = value,
            "past_event_days" => self.past_event_days = value,
            _ => self.trash_days = value,
        }
    }

    /// The effective value of every key, as a JSON object.
    pub fn to_json(&self) -> Value {
        Value::Object(
            KEYS.iter()
                .map(|k| (k.to_string(), Value::from(self.get(k))))
                .collect(),
        )
    }
}

/// Saved overrides (a JSON object holding any subset of [`KEYS`]).
pub async fn overrides(pool: &PgPool) -> Result<Map<String, Value>> {
    let raw = db::get_setting(pool, KEY).await?;
    Ok(raw
        .and_then(|r| serde_json::from_str::<Value>(&r).ok())
        .and_then(|v| match v {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default())
}

/// Effective settings: `defaults` (from config.toml) overlaid by the valid saved overrides.
pub async fn load(pool: &PgPool, defaults: &CleanupSettings) -> Result<CleanupSettings> {
    let mut out = defaults.clone();
    for (key, value) in overrides(pool).await? {
        if let Some(n) = value.as_i64()
            && CleanupSettings::check(&key, n).is_ok()
        {
            out.set(&key, n);
        }
    }
    Ok(out)
}

/// Change some keys (`None` gives a key back to its default). The stored object is
/// locked while it is changed, so two requests that touch different keys at the
/// same moment cannot drop each other's value.
pub async fn apply_changes(pool: &PgPool, changes: &[(String, Option<i64>)]) -> Result<()> {
    if let Some((key, _)) = changes.iter().find(|(k, _)| !KEYS.contains(&k.as_str())) {
        anyhow::bail!("unknown cleanup key {key}");
    }
    let mut tx = pool.begin().await?;
    // The row must exist to be locked.
    sqlx::query("INSERT INTO settings (key, value) VALUES ($1, '{}') ON CONFLICT (key) DO NOTHING")
        .bind(KEY)
        .execute(&mut *tx)
        .await?;
    let raw: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = $1 FOR UPDATE")
        .bind(KEY)
        .fetch_one(&mut *tx)
        .await?;
    // A damaged value is replaced.
    let mut map: Map<String, Value> = serde_json::from_str(&raw).unwrap_or_default();
    for (key, value) in changes {
        match value {
            Some(days) => map.insert(key.clone(), Value::from(*days)),
            None => map.remove(key),
        };
    }
    sqlx::query("UPDATE settings SET value = $1 WHERE key = $2")
        .bind(serde_json::to_string(&map)?)
        .bind(KEY)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn save_overrides(pool: &PgPool, map: &Map<String, Value>) -> Result<()> {
    db::set_setting(pool, KEY, &serde_json::to_string(map)?).await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> PgPool {
        crate::testdb::pool().await
    }

    #[test]
    fn bounds_are_checked_per_key() {
        assert!(CleanupSettings::check("retired_task_days", 1).is_ok());
        assert!(CleanupSettings::check("done_task_days", 30).is_ok());
        assert!(CleanupSettings::check("past_event_days", 31).is_err());
        assert!(CleanupSettings::check("past_event_days", 0).is_err());
        assert!(CleanupSettings::check("trash_days", 365).is_ok());
        assert!(CleanupSettings::check("trash_days", 366).is_err());
        assert!(CleanupSettings::check("read_item_days", 7).is_ok());
        assert!(CleanupSettings::check("read_item_days", 0).is_err());
        assert!(CleanupSettings::check("nope", 1).is_err());
    }

    #[tokio::test]
    async fn saved_overrides_win_and_bad_ones_are_ignored() {
        let pool = pool().await;
        let defaults = CleanupSettings {
            trash_days: 14,
            ..CleanupSettings::default()
        };
        assert_eq!(load(&pool, &defaults).await.unwrap(), defaults);

        let mut map = Map::new();
        map.insert("done_task_days".into(), Value::from(7));
        map.insert("past_event_days".into(), Value::from(99)); // out of bounds: ignored
        save_overrides(&pool, &map).await.unwrap();
        let effective = load(&pool, &defaults).await.unwrap();
        assert_eq!(effective.done_task_days, 7);
        assert_eq!(
            effective.past_event_days, 2,
            "invalid saved value falls back"
        );
        assert_eq!(effective.trash_days, 14, "config default still applies");
    }

    #[tokio::test]
    async fn changes_touch_only_their_key_and_null_resets() {
        let pool = pool().await;
        let defaults = CleanupSettings::default();
        apply_changes(&pool, &[("done_task_days".into(), Some(5))])
            .await
            .unwrap();
        apply_changes(
            &pool,
            &[
                ("trash_days".into(), Some(60)),
                ("read_item_days".into(), Some(3)),
            ],
        )
        .await
        .unwrap();
        let s = load(&pool, &defaults).await.unwrap();
        assert_eq!(
            (s.done_task_days, s.trash_days, s.read_item_days),
            (5, 60, 3)
        );
        apply_changes(&pool, &[("trash_days".into(), None)])
            .await
            .unwrap();
        let s = load(&pool, &defaults).await.unwrap();
        assert_eq!((s.done_task_days, s.trash_days), (5, defaults.trash_days));
        // A damaged stored value is replaced, not fatal.
        db::set_setting(&pool, KEY, "not json").await.unwrap();
        apply_changes(&pool, &[("past_event_days".into(), Some(9))])
            .await
            .unwrap();
        assert_eq!(load(&pool, &defaults).await.unwrap().past_event_days, 9);
        assert!(
            apply_changes(&pool, &[("nope".into(), Some(1))])
                .await
                .is_err()
        );
    }
}
