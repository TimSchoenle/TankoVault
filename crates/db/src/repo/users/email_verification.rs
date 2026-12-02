//! Email confirmation on sign-up: a hashed single-use token, mirroring
//! [`super::password_reset`]'s shape.

use super::CiText;
use crate::error::DbResult;
use sqlx::{FromRow, PgExecutor};
use tankovault_domain::{AccountStatus, User, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Looks up a user by email together with whether their address is already confirmed, for the
/// resend-confirmation flow.
///
/// An unregistered address is `None`, which avoids leaking account existence.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unregistered address is `Ok(None)`, not
/// [`crate::DbError::NotFound`].
pub async fn find_by_email_with_verification<'e, E: PgExecutor<'e>>(
    exec: E,
    email: &str,
) -> DbResult<Option<(User, bool)>> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        email: String,
        username: String,
        status: AccountStatus,
        created_at: OffsetDateTime,
        email_verified: bool,
    }
    let row = sqlx::query_as!(
        Row,
        "SELECT id, email, username, status AS \"status: AccountStatus\", created_at, \
                (email_verified_at IS NOT NULL) AS \"email_verified!\" \
         FROM users WHERE email = $1",
        CiText(email) as _,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| {
        (
            User {
                id: UserId::from_uuid(r.id),
                email: r.email,
                username: r.username,
                status: r.status,
                created_at: r.created_at,
            },
            r.email_verified,
        )
    }))
}

/// A stored email-verification token record (hash only). Mirrors
/// [`PasswordResetRecord`](super::password_reset::PasswordResetRecord).
pub struct EmailVerificationRecord {
    /// Primary key of the token row, not the token.
    pub id: Uuid,
    /// The account the token confirms.
    pub user_id: UserId,
    /// After this instant the token is refused. Expiry is checked on use, not swept.
    pub expires_at: OffsetDateTime,
    /// When it was redeemed. `Some` makes it single-use: a replay is refused.
    pub used_at: Option<OffsetDateTime>,
}

/// Persists a freshly issued email-verification token as its SHA-256 hash.
///
/// A duplicate `token_hash` is a generator fault (500), not a client-triggerable
/// [`crate::DbError::Conflict`] (409).
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn insert_email_verification<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
    token_hash: &str,
    expires_at: OffsetDateTime,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO email_verification_tokens (id, user_id, token_hash, expires_at) \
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

/// Finds an email-verification token by its hash, regardless of expiry/use.
///
/// Expiry and use are record fields for the caller to check.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown token is `Ok(None)`.
pub async fn find_email_verification<'e, E: PgExecutor<'e>>(
    exec: E,
    token_hash: &str,
) -> DbResult<Option<EmailVerificationRecord>> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        user_id: Uuid,
        expires_at: OffsetDateTime,
        used_at: Option<OffsetDateTime>,
    }
    let row = sqlx::query_as!(
        Row,
        "SELECT id, user_id, expires_at, used_at FROM email_verification_tokens \
         WHERE token_hash = $1",
        token_hash,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| EmailVerificationRecord {
        id: r.id,
        user_id: UserId::from_uuid(r.user_id),
        expires_at: r.expires_at,
        used_at: r.used_at,
    }))
}

/// Atomically marks a verification token consumed (single-use), returning the rows updated.
///
/// `0` means no live token has `id`: it is unknown, expired, was consumed earlier, or a
/// concurrent request consumed it first.
///
/// The expiry is re-checked here, not only in the caller's lookup, so a token cannot be honoured
/// past its expiry by a request that read it just before. `clock_timestamp()`, because `now()` is
/// the start of a transaction that has since waited for the session lock.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; every `0` case is `Ok(0)`, not an error.
pub async fn consume_email_verification<'e, E: PgExecutor<'e>>(exec: E, id: Uuid) -> DbResult<u64> {
    let result = sqlx::query!(
        "UPDATE email_verification_tokens SET used_at = now() \
         WHERE id = $1 AND used_at IS NULL AND expires_at > clock_timestamp()",
        id,
    )
    .execute(exec)
    .await?;
    Ok(result.rows_affected())
}

/// Marks a user's email address confirmed. Idempotent: re-confirming leaves the original timestamp
/// untouched so the "verified since" instant stays stable.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown `user_id` updates nothing and is still `Ok(())`.
pub async fn mark_email_verified<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<()> {
    sqlx::query!(
        "UPDATE users SET email_verified_at = COALESCE(email_verified_at, now()) WHERE id = $1",
        user_id.as_uuid(),
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Voids a user's outstanding confirmation links, for a change of address.
///
/// A link names the account, not the address it was sent to: one issued for the old address would
/// confirm a new one nobody has proved they can read.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn void_email_verifications<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
) -> DbResult<()> {
    sqlx::query!(
        "UPDATE email_verification_tokens SET expires_at = LEAST(expires_at, now()) \
         WHERE user_id = $1 AND used_at IS NULL",
        user_id.as_uuid(),
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Returns whether a user's email address has been confirmed.
///
/// The one-column read for sign-in paths, such as passkeys, that already know who is signing in.
/// An unknown `user_id` is `false`, the safe default for a gate.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown `user_id` is `Ok(false)` (safe default for a gate).
pub async fn is_email_verified<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<bool> {
    let verified = sqlx::query_scalar!(
        "SELECT (email_verified_at IS NOT NULL) AS \"verified!\" FROM users WHERE id = $1",
        user_id.as_uuid(),
    )
    .fetch_optional(exec)
    .await?;
    Ok(verified.unwrap_or(false))
}

/// Returns whether [`release_unconfirmed_username`] would refuse to release `username`.
///
/// Must stay the exact complement of that statement: registration answers 409 from this one, and
/// a gap between the two tells a prober whether an email is registered. A free name is `false`.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn is_username_protected<'e, E: PgExecutor<'e>>(
    exec: E,
    username: &str,
) -> DbResult<bool> {
    let protected = sqlx::query_scalar!(
        "SELECT (u.email_verified_at IS NOT NULL OR u.email_previously_verified_at IS NOT NULL \
                 OR u.last_login_at IS NOT NULL \
                 OR EXISTS (SELECT 1 FROM refresh_tokens r WHERE r.user_id = u.id) \
                 OR EXISTS (SELECT 1 FROM tessera.sessions s WHERE s.subject = u.id::text) \
                 OR EXISTS (SELECT 1 FROM user_permissions p WHERE p.user_id = u.id)) \
                AS \"protected!\" \
         FROM users u WHERE u.username = $1",
        CiText(username) as _,
    )
    .fetch_optional(exec)
    .await?;
    Ok(protected.unwrap_or(false))
}

/// Deletes the account holding `username` if it is unconfirmed and holds no permission.
///
/// Returns its id: a changed address is unconfirmed too, so it can be an established account whose
/// data outside this schema the caller still has to erase.
///
/// Anyone who ever signed in counts as confirmed: with email confirmation switched off an
/// unconfirmed account is usable, and switching it on again must not put its data at stake.
///
/// Registration calls this so an unconfirmed sign-up does not reserve its username: if it did,
/// registering a name with a target email and then again with a throwaway one would answer
/// differently depending on whether the target email already had an account. The permission
/// guard keeps an account the bootstrap or an owner reconciliation promoted out of reach even if
/// it is somehow unconfirmed.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; nothing to release is `Ok(None)`.
pub async fn release_unconfirmed_username<'e, E: PgExecutor<'e>>(
    exec: E,
    username: &str,
) -> DbResult<Option<UserId>> {
    let deleted = sqlx::query_scalar!(
        "DELETE FROM users u WHERE u.username = $1 AND u.email_verified_at IS NULL \
         AND u.email_previously_verified_at IS NULL AND u.last_login_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM refresh_tokens r WHERE r.user_id = u.id) \
         AND NOT EXISTS (SELECT 1 FROM tessera.sessions s WHERE s.subject = u.id::text) \
         AND NOT EXISTS (SELECT 1 FROM user_permissions p WHERE p.user_id = u.id) \
         RETURNING u.id",
        CiText(username) as _,
    )
    .fetch_optional(exec)
    .await?;
    Ok(deleted.map(UserId::from_uuid))
}
