pub mod auth;
pub mod cleanup;
pub mod config;
pub mod db;
pub mod health;
pub mod ics;
pub mod inbox;
pub mod mask;
pub mod models;
pub mod notifications;
pub mod readiness;
pub mod recurrence;
pub mod schedule;
pub mod sqlite_import;
pub mod stamp;
pub mod stats;
pub mod syncerr;
pub mod task;
#[cfg(any(test, feature = "testdb"))]
pub mod testdb;
pub mod trash;

pub use config::Config;

/// Version shown to people and sent in the user-agent: the `VERSION` file at the repo root
/// (four numbers, see docs/guides/VERSIONS.md). Cargo only takes three, so the crate version stays fixed.
pub const VERSION_FILE: &str = include_str!("../../../VERSION");

pub fn app_version() -> &'static str {
    VERSION_FILE.trim()
}

/// Version baked at build time (`git describe`, or « inconnue »): shown in À propos and État du hub.
pub const BUILD_VERSION: &str = env!("HELVYX_BUILD_VERSION");
