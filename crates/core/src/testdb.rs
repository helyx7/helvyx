//! A fresh, migrated database per test, on a throwaway PostgreSQL. The databases of a run
//! are dropped by the next one: they live in memory (`scripts/test-db.sh`).

use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::OnceCell;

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
        .expect("no test PostgreSQL: run scripts/test-db.sh start");
    static SWEPT: OnceCell<()> = OnceCell::const_new();
    SWEPT.get_or_init(|| sweep(&mut admin)).await;
    // A process id comes back after a while: an old database may have this name.
    for sql in [
        format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
        format!("CREATE DATABASE {name}"),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    admin.close().await.unwrap();
    format!("{server}/{name}")
}

/// Drop the databases of the test processes that have ended.
async fn sweep(admin: &mut PgConnection) {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT datname::text FROM pg_database WHERE datname LIKE 'helvyx\\_test\\_%'",
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    for name in names {
        let pid = name.split('_').nth(2).unwrap_or_default();
        if !std::path::Path::new("/proc").join(pid).exists() {
            // Another run may be dropping it too.
            let _ = sqlx::query(AssertSqlSafe(format!("DROP DATABASE IF EXISTS {name}")))
                .execute(&mut *admin)
                .await;
        }
    }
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

/// Run `job` while another connection has done `user_saves` and not committed yet. The
/// commit comes once `job` is really waiting for it: what `job` read before is then old.
pub async fn save_during<T>(pool: &PgPool, user_saves: &str, job: impl Future<Output = T>) -> T {
    save_twice_during(pool, user_saves, "SELECT 1", job).await
}

/// Same, with a second statement of the user once `job` waits: a deadlock if `job` already
/// holds the rows of `then`.
pub async fn save_twice_during<T>(
    pool: &PgPool,
    user_saves: &str,
    then: &str,
    job: impl Future<Output = T>,
) -> T {
    let mut user = pool.begin().await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(user_saves))
        .execute(&mut *user)
        .await
        .unwrap();
    let commit = async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
             WHERE datname = current_database() AND wait_event_type = 'Lock')",
        )
        .fetch_one(pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        sqlx::raw_sql(AssertSqlSafe(then))
            .execute(&mut *user)
            .await
            .unwrap();
        user.commit().await.unwrap();
    };
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(job, commit).0
    })
    .await
    .expect("the job never waited for the user, or never ended")
}

/// Migration 0008 replaces bad values with safe defaults and keeps the good ones.
#[cfg(test)]
pub async fn assert_0008_cleaned(pool: &PgPool) {
    let tasks: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT status, origin, priority FROM tasks ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(
        tasks,
        [
            ("open".into(), "source".into(), 0),
            ("done".into(), "manual".into(), 1)
        ]
    );
    let sources: Vec<(Option<String>, String)> = sqlx::query_as(
        "SELECT s.last_status, r.status FROM sources s
         JOIN sync_runs r ON r.source_id = s.id ORDER BY s.id",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(
        sources,
        [(None, "error".into()), (Some("error".into()), "ok".into())]
    );
}
