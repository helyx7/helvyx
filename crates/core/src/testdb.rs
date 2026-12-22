//! A fresh, migrated database per test, on a throwaway PostgreSQL. They are never dropped at the
//! end: the server itself is meant to be deleted (`scripts/test-db.sh`).

use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, PgConnection, PgPool};
use std::sync::atomic::{AtomicU32, Ordering};

const DEFAULT_SERVER: &str = "postgres://postgres:test@127.0.0.1:55432";

/// Address of a new empty database.
pub async fn url() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let server = std::env::var("HELVYX_TEST_DATABASE_SERVER").unwrap_or(DEFAULT_SERVER.into());
    let name = format!(
        "helvyx_test_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let mut admin = PgConnection::connect(&format!("{server}/postgres"))
        .await
        .expect("PostgreSQL de test absent : lance scripts/test-db.sh start");
    // A process id comes back after a while: an old database may have this name.
    for sql in [
        format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
        format!("CREATE DATABASE {name}"),
    ] {
        sqlx::query(&sql).execute(&mut admin).await.unwrap();
    }
    admin.close().await.unwrap();
    format!("{server}/{name}")
}

/// A new database with the schema and no rows.
pub async fn pool() -> PgPool {
    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect(&url().await)
        .await
        .unwrap();
    crate::db::MIGRATOR.run(&pool).await.unwrap();
    pool
}
