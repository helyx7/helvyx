use crate::lang::tr;
use anyhow::{Result, anyhow};
use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::sync::LazyLock;

use crate::models::User;

pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow!("hashing password: {e}"))
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Password check of the login page. `None`: no account has this name. The work is the same,
/// so the answer's delay does not say which names exist.
pub fn check_login(hash: Option<&str>, password: &str) -> bool {
    static NOBODY: LazyLock<String> =
        LazyLock::new(|| hash_password(&new_token()).unwrap_or_default());
    verify_password(hash.unwrap_or(&NOBODY), password) && hash.is_some()
}

pub fn new_token() -> String {
    crate::config::random_hex(32)
}

pub fn token_hash(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Minimum password length for the first account created from the web page.
pub const SETUP_MIN_PASSWORD: usize = 10;

/// Minimum password length from the command line.
const MIN_PASSWORD: usize = 8;

/// Username rule shared by `helvyx user add` and the first-run page:
/// 1 to 64 characters, no spaces, no control characters.
pub fn check_username(username: &str) -> Result<()> {
    let n = username.chars().count();
    if n == 0 || n > 64 {
        return Err(anyhow!(tr(
            "username must be between 1 and 64 characters",
            "l'identifiant doit faire entre 1 et 64 caractères"
        )));
    }
    if username
        .chars()
        .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(anyhow!(tr(
            "username must not contain spaces or invisible characters",
            "l'identifiant ne doit contenir ni espace ni caractère invisible"
        )));
    }
    Ok(())
}

pub fn check_password(password: &str, min: usize) -> Result<()> {
    if password.chars().count() < min {
        return Err(anyhow!(tr!(
            "password must be at least {min} characters",
            "le mot de passe doit faire au moins {min} caractères"
        )));
    }
    Ok(())
}

pub async fn create_user(pool: &PgPool, username: &str, password: &str) -> Result<User> {
    check_username(username)?;
    check_password(password, MIN_PASSWORD)?;
    let hash = hash_password(password)?;
    Ok(
        sqlx::query_as("INSERT INTO users (username, password_hash) VALUES ($1, $2) RETURNING *")
            .bind(username)
            .bind(hash)
            .fetch_one(pool)
            .await?,
    )
}

/// Change a password and close every session of the account, or do neither.
/// Returns the number of sessions closed.
pub async fn set_password(pool: &PgPool, username: &str, password: &str) -> Result<u64> {
    check_password(password, MIN_PASSWORD)?;
    let hash = hash_password(password)?;
    let mut tx = pool.begin().await?;
    let id: i64 =
        sqlx::query_scalar("UPDATE users SET password_hash = $1 WHERE username = $2 RETURNING id")
            .bind(hash)
            .bind(username)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| {
                anyhow!(tr!(
                    "no account named “{username}”",
                    "aucun compte ne s'appelle « {username} »"
                ))
            })?;
    let closed = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(closed)
}

/// Create the first account, only while the table is empty. The lock
/// makes a second concurrent call wait, then see the first account.
/// Returns `None` when an account already exists.
pub async fn create_first_user(
    pool: &PgPool,
    username: &str,
    password: &str,
) -> Result<Option<User>> {
    check_username(username)?;
    check_password(password, SETUP_MIN_PASSWORD)?;
    let hash = hash_password(password)?;
    let mut tx = pool.begin().await?;
    sqlx::query("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let user = sqlx::query_as(
        "INSERT INTO users (username, password_hash)
         SELECT $1, $2 WHERE NOT EXISTS (SELECT 1 FROM users) RETURNING *",
    )
    .bind(username)
    .bind(hash)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(user)
}

pub async fn get_user(pool: &PgPool, id: i64) -> Result<Option<User>> {
    Ok(
        sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn find_user(pool: &PgPool, username: &str) -> Result<Option<User>> {
    Ok(
        sqlx::query_as::<_, User>("SELECT * FROM users WHERE username = $1")
            .bind(username)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn create_session(pool: &PgPool, user_id: i64, hours: i64) -> Result<String> {
    let token = new_token();
    let hash = token_hash(&token);
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at)
         VALUES ($1, $2, now(),
                 now() + $3::interval)",
    )
    .bind(hash)
    .bind(user_id)
    .bind(format!("+{hours} hours"))
    .execute(pool)
    .await?;
    Ok(token)
}

/// A session for `user`, only while the password hash is still the one that was checked: `None` after a change.
/// The row lock waits for a change in progress, and makes one that comes later wait, then close this session too.
pub async fn open_session(pool: &PgPool, user: &User, hours: i64) -> Result<Option<String>> {
    let token = new_token();
    let opened = sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at)
         SELECT $1, id, now(), now() + $4::interval FROM users
         WHERE id = $2 AND password_hash = $3 FOR SHARE",
    )
    .bind(token_hash(&token))
    .bind(user.id)
    .bind(&user.password_hash)
    .bind(format!("+{hours} hours"))
    .execute(pool)
    .await?
    .rows_affected();
    Ok((opened == 1).then_some(token))
}

pub async fn user_for_session(pool: &PgPool, token: &str) -> Result<Option<User>> {
    let hash = token_hash(token);
    let row = sqlx::query_as::<_, User>(
        "SELECT u.* FROM users u
         JOIN sessions s ON s.user_id = u.id
         WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(hash)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn delete_session(pool: &PgPool, token: &str) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token_hash(token))
        .execute(pool)
        .await?;
    Ok(())
}

/// Create the agent token (read-only, GET/HEAD only). Replaces any previous one.
pub async fn create_agent_token(pool: &PgPool) -> Result<String> {
    let token = new_token();
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM agent_tokens")
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO agent_tokens (token_hash) VALUES ($1)")
        .bind(token_hash(&token))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(token)
}

pub async fn revoke_agent_tokens(pool: &PgPool) -> Result<u64> {
    Ok(sqlx::query("DELETE FROM agent_tokens")
        .execute(pool)
        .await?
        .rows_affected())
}

pub async fn agent_token_valid(pool: &PgPool, token: &str) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM agent_tokens WHERE token_hash = $1)")
            .bind(token_hash(token))
            .fetch_one(pool)
            .await?,
    )
}

/// The single local account. Agent requests act as it, read-only.
pub async fn sole_user(pool: &PgPool) -> Result<Option<User>> {
    Ok(
        sqlx::query_as::<_, User>("SELECT * FROM users ORDER BY id LIMIT 1")
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn purge_expired_sessions(pool: &PgPool) -> Result<u64> {
    let r = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

pub async fn user_count(pool: &PgPool) -> Result<i64> {
    let row: (i64,) = sqlx::query_as("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await?;
    Ok(row.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn create_user_stores_an_argon2id_hash_never_the_password() {
        let pool = crate::testdb::pool().await;
        let password = "correct-horse-battery";
        let user = create_user(&pool, "admin", password).await.unwrap();
        let (stored,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1")
            .bind(user.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(stored.starts_with("$argon2id$"), "stored: {stored}");
        assert!(!stored.contains(password), "plain password in users row");
        assert!(verify_password(&stored, password));
        assert!(!verify_password(&stored, "wrong-password"));
    }

    async fn memory_pool() -> PgPool {
        crate::testdb::pool().await
    }

    #[tokio::test]
    async fn password_length_counts_characters_not_bytes() {
        let pool = memory_pool().await;
        // 8 accented letters: 16 bytes, 8 characters: accepted.
        create_user(&pool, "ok", "éèàçùöüä").await.unwrap();
        // 7 accented letters: 14 bytes, 7 characters: refused.
        let err = create_user(&pool, "short", "éèàçùöü").await.unwrap_err();
        assert!(err.to_string().contains("8 characters"), "{err}");
    }

    #[test]
    fn an_unknown_name_costs_as_much_as_a_wrong_password() {
        let hash = hash_password("correct-horse-battery").unwrap();
        assert!(check_login(Some(&hash), "correct-horse-battery"));
        let time = |hash: Option<&str>| {
            let start = std::time::Instant::now();
            assert!(!check_login(hash, "wrong-password"));
            start.elapsed()
        };
        time(None); // the first call also makes the hash it compares with
        let (known, unknown) = (time(Some(&hash)), time(None));
        // Without the work an unknown name answers thousands of times faster.
        assert!(unknown * 4 > known, "{unknown:?} against {known:?}");
    }

    #[tokio::test]
    async fn a_new_password_replaces_the_hash_and_closes_only_that_users_sessions() {
        let pool = memory_pool().await;
        let ana = create_user(&pool, "ana", "old-password").await.unwrap();
        let bob = create_user(&pool, "bob", "bob-password").await.unwrap();
        let first = create_session(&pool, ana.id, 1).await.unwrap();
        let second = create_session(&pool, ana.id, 1).await.unwrap();
        let other = create_session(&pool, bob.id, 1).await.unwrap();
        let hash = async || {
            find_user(&pool, "ana")
                .await
                .unwrap()
                .unwrap()
                .password_hash
        };

        // Refused: nothing changes.
        let before = hash().await;
        let err = set_password(&pool, "ana", "short").await.unwrap_err();
        assert!(err.to_string().contains("8 characters"), "{err}");
        assert!(set_password(&pool, "nobody", "new-password").await.is_err());
        assert_eq!(hash().await, before);
        assert!(user_for_session(&pool, &first).await.unwrap().is_some());

        assert_eq!(set_password(&pool, "ana", "new-password").await.unwrap(), 2);
        let after = hash().await;
        assert!(after.starts_with("$argon2id$"), "{after}");
        assert!(verify_password(&after, "new-password"));
        assert!(!verify_password(&after, "old-password"));
        for token in [&first, &second] {
            assert!(user_for_session(&pool, token).await.unwrap().is_none());
        }
        assert!(user_for_session(&pool, &other).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn sessions_that_cannot_be_closed_keep_the_old_password() {
        let pool = memory_pool().await;
        let ana = create_user(&pool, "ana", "old-password").await.unwrap();
        let token = create_session(&pool, ana.id, 1).await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql
             AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
             CREATE TRIGGER refuse BEFORE DELETE ON sessions
             FOR EACH ROW EXECUTE FUNCTION refuse();",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(set_password(&pool, "ana", "new-password").await.is_err());
        let hash = find_user(&pool, "ana")
            .await
            .unwrap()
            .unwrap()
            .password_hash;
        assert!(verify_password(&hash, "old-password"));
        assert!(user_for_session(&pool, &token).await.unwrap().is_some());
    }

    #[test]
    fn username_rule_refuses_empty_spaces_and_too_long() {
        assert!(check_username("admin").is_ok());
        assert!(check_username("é-user_1").is_ok());
        assert!(check_username("").is_err());
        assert!(check_username("a b").is_err());
        assert!(check_username(" admin").is_err());
        assert!(check_username("a\u{0007}").is_err());
        assert!(check_username(&"x".repeat(65)).is_err());
    }

    #[tokio::test]
    async fn first_user_only_while_table_is_empty() {
        let pool = memory_pool().await;
        let err = create_first_user(&pool, "admin", "123456789")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("10 characters"), "{err}");
        assert!(
            create_first_user(&pool, "admin", "1234567890")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            create_first_user(&pool, "other", "1234567890")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(user_count(&pool).await.unwrap(), 1);
    }
}
