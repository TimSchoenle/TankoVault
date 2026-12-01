//! The forgot-password lifecycle and the password column it writes. A reset token is stored as
//! a SHA-256 hash; single-use is enforced by [`consume_password_reset`]'s atomic `used_at` flip.

use super::CiText;
use super::credentials::UserRow;
use crate::error::{DbError, DbResult};
use sqlx::{FromRow, PgExecutor};
use tankovault_domain::{AccountStatus, User, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Looks up a user by email address (the forgot-password entry point). `None` lets the handler
/// respond identically whether or not the address is registered.
///
/// # Errors
/// [`DbError::Sqlx`] only; an unregistered address is `Ok(None)`, not [`DbError::NotFound`].
pub async fn find_by_email<'e, E: PgExecutor<'e>>(exec: E, email: &str) -> DbResult<Option<User>> {
    let row = sqlx::query_as!(
        UserRow,
        "SELECT id, email, username, status AS \"status: AccountStatus\", created_at \
         FROM users WHERE email = $1",
        CiText(email) as _,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(Into::into))
}

/// A stored password-reset token record (hash only; the plaintext lives only in the email).
pub struct PasswordResetRecord {
    /// Primary key of the token row, not the token.
    pub id: Uuid,
    /// The account whose password the token resets.
    pub user_id: UserId,
    /// After this instant the token is refused. Expiry is checked on use, not swept.
    pub expires_at: OffsetDateTime,
    /// When it was redeemed. `Some` makes it single-use: a replay is refused.
    pub used_at: Option<OffsetDateTime>,
}

/// Persists a freshly issued password-reset token as its SHA-256 hash.
///
/// A duplicate `token_hash` is a generator fault (500), not a client-triggerable
/// [`DbError::Conflict`] (409).
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn insert_password_reset<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
    token_hash: &str,
    expires_at: OffsetDateTime,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO password_reset_tokens (id, user_id, token_hash, expires_at) \
         VALUES ($1,$2,$3,$4)",
        Uuid::now_v7(),
        user_id.as_uuid(),
        token_hash,
        expires_at,
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Finds a password-reset token by its hash, regardless of expiry/use.
///
/// Expiry and use are record fields for the caller to check.
///
/// # Errors
/// [`DbError::Sqlx`] only; an unknown token is `Ok(None)`.
pub async fn find_password_reset<'e, E: PgExecutor<'e>>(
    exec: E,
    token_hash: &str,
) -> DbResult<Option<PasswordResetRecord>> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        expires_at: OffsetDateTime,
        used_at: Option<OffsetDateTime>,
    }
    let row = sqlx::query_as!(
        Row,
        "SELECT id, user_id, expires_at, used_at FROM password_reset_tokens \
         WHERE token_hash = $1",
        token_hash,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| PasswordResetRecord {
        id: r.id,
        user_id: UserId::from_uuid(r.user_id),
        expires_at: r.expires_at,
        used_at: r.used_at,
    }))
}

/// Marks a reset token consumed, atomically, so it is single-use.
///
/// The expiry is re-checked here, not only in the caller's lookup: the handler hashes the new
/// password between the two, and a token must not be honoured past its expiry for as long as
/// that hash waited. `clock_timestamp()`, because `now()` is the start of a transaction that has
/// since waited for the session lock.
///
/// # Errors
/// [`DbError::Sqlx`] only; an unknown, already used or expired token is `Ok(0)`, whether or not
/// a concurrent request consumed it.
pub async fn consume_password_reset<'e, E: PgExecutor<'e>>(exec: E, id: Uuid) -> DbResult<u64> {
    let result = sqlx::query!(
        "UPDATE password_reset_tokens SET used_at = now() \
         WHERE id = $1 AND used_at IS NULL AND expires_at > clock_timestamp()",
        id,
    )
    .execute(exec)
    .await?;
    Ok(result.rows_affected())
}

/// Expires every unused reset link a user holds, when the password or address changes.
///
/// A link names the account, not the address it was sent to: one mailed to the old address would
/// otherwise set the password of an account that has left it.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn void_password_resets<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<()> {
    sqlx::query!(
        "UPDATE password_reset_tokens SET expires_at = LEAST(expires_at, now()) \
         WHERE user_id = $1 AND used_at IS NULL",
        user_id.as_uuid(),
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Replaces a user's password hash (pre-computed argon2id PHC string).
///
/// An unknown `id` is an error, so a reset never reports success while the old password stays
/// live.
///
/// # Errors
/// [`DbError::NotFound`] for an unknown `id`, [`DbError::Sqlx`] otherwise.
pub async fn update_password<'e, E: PgExecutor<'e>>(
    exec: E,
    id: UserId,
    password_hash: &str,
) -> DbResult<()> {
    let result = sqlx::query!(
        "UPDATE users SET password_hash = $2 WHERE id = $1",
        id.as_uuid(),
        password_hash,
    )
    .execute(exec)
    .await?;
    if result.rows_affected() == 0 {
        return Err(DbError::NotFound);
    }
    Ok(())
}
