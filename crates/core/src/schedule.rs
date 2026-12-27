//! Automatic sync schedule: runtime settings (stored in `settings`, key
//! `sync`, over `config.toml` defaults) and the next-run computation.

use crate::config::{SyncConfig, parse_hhmm};
use crate::db;
use crate::lang::tr;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

pub const SETTINGS_KEY: &str = "sync";
pub const LAST_FULL_KEY: &str = "sync_last_full_at";
pub const MIN_INTERVAL_MINUTES: i64 = 15;
pub const MAX_INTERVAL_MINUTES: i64 = 7 * 24 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    /// Every `interval_minutes`.
    Interval,
    /// Once a day at `daily_time` (local).
    Daily,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSettings {
    pub mode: SyncMode,
    pub interval_minutes: i64,
    pub daily_time: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncSettingsPatch {
    pub mode: Option<SyncMode>,
    pub interval_minutes: Option<i64>,
    pub daily_time: Option<String>,
}

impl SyncSettings {
    pub fn from_config(cfg: &SyncConfig) -> Self {
        Self {
            mode: SyncMode::Interval,
            interval_minutes: cfg
                .interval_minutes
                .clamp(MIN_INTERVAL_MINUTES, MAX_INTERVAL_MINUTES),
            daily_time: "06:00".into(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&self.interval_minutes) {
            return Err(tr!(
                "sync interval must be between {MIN_INTERVAL_MINUTES} minutes and 7 days",
                "l'intervalle de synchronisation doit être entre {MIN_INTERVAL_MINUTES} minutes et 7 jours"
            ));
        }
        if parse_hhmm(&self.daily_time).is_none() {
            return Err(tr(
                "invalid sync time (HH:MM format)",
                "heure de synchronisation invalide (format HH:MM)",
            )
            .into());
        }
        Ok(())
    }

    pub fn patched(&self, p: SyncSettingsPatch) -> Result<Self, String> {
        let mut next = self.clone();
        if let Some(m) = p.mode {
            next.mode = m;
        }
        if let Some(i) = p.interval_minutes {
            next.interval_minutes = i;
        }
        if let Some(t) = p.daily_time {
            next.daily_time = t.trim().to_string();
        }
        next.validate()?;
        Ok(next)
    }

    /// When the next automatic full sync is due.
    ///
    /// Interval: `last + interval` (now if never synced). Daily: today's
    /// `daily_time` unless a full sync already ran since then, else tomorrow's.
    pub fn next_run(
        &self,
        last_full: Option<DateTime<Utc>>,
        tz: Tz,
        now: DateTime<Utc>,
    ) -> DateTime<Utc> {
        match self.mode {
            SyncMode::Interval => match last_full {
                Some(last) => last + Duration::minutes(self.interval_minutes),
                None => now,
            },
            SyncMode::Daily => {
                let at = parse_hhmm(&self.daily_time).unwrap_or_default();
                let today = now.with_timezone(&tz).date_naive();
                let slot = |d: chrono::NaiveDate| {
                    crate::recurrence::to_utc(tz, d.and_time(at)).unwrap_or(now)
                };
                let today_slot = slot(today);
                if last_full.is_some_and(|l| l >= today_slot) {
                    slot(today + Duration::days(1))
                } else {
                    today_slot
                }
            }
        }
    }
}

pub async fn load_settings(pool: &PgPool, cfg: &SyncConfig) -> Result<SyncSettings> {
    let mut defaults = SyncSettings::from_config(cfg);
    // Older servers stored only a minute count under `sync_interval_minutes`.
    if let Some(minutes) = db::get_setting(pool, "sync_interval_minutes")
        .await?
        .and_then(|raw| raw.trim().parse::<i64>().ok())
    {
        defaults.interval_minutes = minutes.clamp(MIN_INTERVAL_MINUTES, MAX_INTERVAL_MINUTES);
    }
    let Some(raw) = db::get_setting(pool, SETTINGS_KEY).await? else {
        return Ok(defaults);
    };
    match serde_json::from_str::<SyncSettings>(&raw) {
        Ok(s) if s.validate().is_ok() => Ok(s),
        _ => {
            tracing::warn!("ignoring invalid saved sync settings");
            Ok(defaults)
        }
    }
}

pub async fn save_settings(pool: &PgPool, s: &SyncSettings) -> Result<()> {
    db::set_setting(pool, SETTINGS_KEY, &serde_json::to_string(s)?).await
}

pub async fn last_full_sync(pool: &PgPool) -> Result<Option<DateTime<Utc>>> {
    Ok(db::get_setting(pool, LAST_FULL_KEY)
        .await?
        .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
        .map(|d| d.with_timezone(&Utc)))
}

pub async fn mark_full_sync(pool: &PgPool, at: DateTime<Utc>) -> Result<()> {
    db::set_setting(pool, LAST_FULL_KEY, &at.to_rfc3339()).await
}

/// `(last_full_sync_at, next_sync_at)` for the API.
pub async fn status(
    pool: &PgPool,
    cfg: &SyncConfig,
    tz: Tz,
) -> Result<(SyncSettings, Option<DateTime<Utc>>, DateTime<Utc>)> {
    let settings = load_settings(pool, cfg).await?;
    let last = last_full_sync(pool).await?;
    let next = settings.next_run(last, tz, Utc::now());
    Ok((settings, last, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurrence::to_utc;
    use chrono::NaiveDateTime;

    const TZ: Tz = chrono_tz::Europe::Zurich;

    fn local(s: &str) -> DateTime<Utc> {
        to_utc(
            TZ,
            NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap(),
        )
        .unwrap()
    }

    fn settings(mode: SyncMode) -> SyncSettings {
        SyncSettings {
            mode,
            interval_minutes: 60,
            daily_time: "06:00".into(),
        }
    }

    #[test]
    fn interval_mode() {
        let s = settings(SyncMode::Interval);
        let now = local("2026-12-01 10:00");
        assert_eq!(s.next_run(None, TZ, now), now);
        assert_eq!(
            s.next_run(Some(local("2026-12-01 09:30")), TZ, now),
            local("2026-12-01 10:30")
        );
    }

    #[test]
    fn daily_mode_runs_once_per_day_and_catches_up() {
        let s = settings(SyncMode::Daily);
        // Ran yesterday, it's 10:00: today's 06:00 slot was missed -> due.
        assert_eq!(
            s.next_run(
                Some(local("2026-11-30 06:01")),
                TZ,
                local("2026-12-01 10:00")
            ),
            local("2026-12-01 06:00")
        );
        // Already ran after today's slot -> tomorrow.
        assert_eq!(
            s.next_run(
                Some(local("2026-12-01 06:02")),
                TZ,
                local("2026-12-01 10:00")
            ),
            local("2026-12-02 06:00")
        );
        // Before today's slot -> today.
        assert_eq!(
            s.next_run(
                Some(local("2026-11-30 06:01")),
                TZ,
                local("2026-12-01 05:00")
            ),
            local("2026-12-01 06:00")
        );
    }

    #[test]
    fn validation() {
        let s = SyncSettings::from_config(&SyncConfig::default());
        assert_eq!(s.interval_minutes, 15);
        assert!(
            s.patched(SyncSettingsPatch {
                interval_minutes: Some(5),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            s.patched(SyncSettingsPatch {
                daily_time: Some("25:00".into()),
                ..Default::default()
            })
            .is_err()
        );
        let d = s
            .patched(SyncSettingsPatch {
                mode: Some(SyncMode::Daily),
                daily_time: Some("07:15".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!((d.mode, d.daily_time.as_str()), (SyncMode::Daily, "07:15"));
    }
}
