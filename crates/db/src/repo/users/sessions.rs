//! Sessions as the user sees them, and the ways they end.
//!
//! Sessions live in the session system's own tables (`tessera.sessions`,
//! `tessera.refresh_tokens`); a session's id is stable across rotations, so every read and write
//! here is scoped to the whole session.

use crate::error::DbResult;
use sqlx::{FromRow, PgExecutor};
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

/// Why sessions end, as `tessera.sessions.revoked_reason` records it.
pub mod reason {
    /// The reader revoked it from their session list.
    pub const USER_REVOKED: &str = "user_revoked";
    /// An operator revoked it.
    pub const ADMIN_REVOKED: &str = "admin_revoked";
    /// The password was changed.
    pub const PASSWORD_CHANGED: &str = "password_changed";
    /// The password was reset.
    pub const PASSWORD_RESET: &str = "password_reset";
    /// The email address was changed.
    pub const EMAIL_CHANGED: &str = "email_changed";
    /// The account is being erased.
    pub const ERASURE: &str = "erasure";
}

/// An active login session. Only non-secret metadata is exposed.
#[derive(Debug, Clone)]
pub struct SessionInfo {
    /// The session's id, stable across rotations: what a reader revokes.
    pub id: Uuid,
    /// The same id, kept for the published shape that once told a token from its family.
    pub family_id: Uuid,
    /// When the session began.
    pub created_at: OffsetDateTime,
    /// When it stops being renewable: its idle limit, cut short by its absolute one.
    pub expires_at: OffsetDateTime,
}

/// Lists a user's active sessions, newest first.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; no live session is an empty `Vec`, not
/// [`crate::DbError::NotFound`].
pub async fn list_sessions<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
) -> DbResult<Vec<SessionInfo>> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        created_at: OffsetDateTime,
        expires_at: OffsetDateTime,
    }
    let rows = sqlx::query_as!(
        Row,
        "SELECT s.id, s.created_at, \
         least(s.absolute_expires_at, max(t.expires_at)) AS \"expires_at!\" \
         FROM tessera.sessions s \
         JOIN tessera.refresh_tokens t \
         ON t.session_id = s.id AND t.revoked_at IS NULL AND t.expires_at > now() \
         WHERE s.subject = $1::uuid::text AND s.revoked_at IS NULL \
         AND s.absolute_expires_at > now() \
         GROUP BY s.id \
         ORDER BY s.created_at DESC",
        user_id.as_uuid(),
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| SessionInfo {
            id: r.id,
            family_id: r.id,
            created_at: r.created_at,
            expires_at: r.expires_at,
        })
        .collect())
}

/// Locks the user's sessions until the transaction ends, so a rotation and a revocation cannot
/// overlap.
///
/// Take it before anything else in the transaction. It locks the `users` row, then the
/// subject's epoch row a refresh holds while it rotates: in that order only, or a revocation and
/// a refresh of the same session deadlock on each other's token and session rows. An unknown
/// user locks nothing.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown user is `Ok(())`.
pub async fn lock_sessions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: UserId,
) -> DbResult<()> {
    let exists = sqlx::query!(
        "SELECT 1 AS \"one!\" FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id.as_uuid(),
    )
    .fetch_optional(&mut **tx)
    .await?;
    if exists.is_some() {
        sqlx::query_scalar!(
            "SELECT tessera.lock_subject($1::uuid::text) AS \"epoch!\"",
            user_id.as_uuid(),
        )
        .fetch_one(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Ends one of the user's own sessions and revokes its refresh tokens, returning how many
/// sessions ended. A foreign `session_id` ends none, which prevents probing other users' sessions.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; a foreign `session_id` is `Ok(0)`, not
/// [`crate::DbError::NotFound`].
pub async fn revoke_session<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
    session_id: Uuid,
) -> DbResult<u64> {
    let ended = sqlx::query_scalar!(
        "WITH ended AS ( \
         UPDATE tessera.sessions SET revoked_at = now(), revoked_reason = $3 \
         WHERE id = $2 AND subject = $1::uuid::text AND revoked_at IS NULL \
         RETURNING id \
         ), revoked AS ( \
         UPDATE tessera.refresh_tokens SET revoked_at = now() \
         WHERE session_id IN (SELECT id FROM ended) AND revoked_at IS NULL \
         ) \
         SELECT count(*) AS \"ended!\" FROM ended",
        user_id.as_uuid(),
        session_id,
        reason::USER_REVOKED,
    )
    .fetch_one(exec)
    .await?;
    Ok(u64::try_from(ended).unwrap_or(0))
}

/// Ends every live session of a user and makes their outstanding access tokens stale, returning
/// how many sessions ended; `reason` is one of [`reason`]'s.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; nothing live is `Ok(0)`.
pub async fn revoke_all_sessions<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
    reason: &str,
) -> DbResult<u64> {
    let ended = sqlx::query_scalar!(
        "SELECT tessera.end_subject_sessions($1::uuid::text, $2) AS \"ended!\"",
        user_id.as_uuid(),
        reason,
    )
    .fetch_one(exec)
    .await?;
    Ok(u64::try_from(ended).unwrap_or(0))
}

/// The user's current session epoch: an access token minted below it is stale. `1`, the first
/// epoch, when nothing has bumped it yet.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn subject_epoch<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<i64> {
    let epoch = sqlx::query_scalar!(
        "SELECT coalesce( \
             (SELECT epoch FROM tessera.subject_epochs WHERE subject = $1::uuid::text), 1) \
             AS \"epoch!\"",
        user_id.as_uuid(),
    )
    .fetch_one(exec)
    .await?;
    Ok(epoch)
}
