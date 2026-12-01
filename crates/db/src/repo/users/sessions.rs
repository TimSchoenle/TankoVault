//! Sessions as the user sees them, and the three ways they end. A *session* is a rotation
//! family, not a token, so every read/write here is scoped to the whole family.

use crate::error::DbResult;
use sqlx::{FromRow, PgExecutor};
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

/// An active login session, derived from a live (unrevoked, unexpired) refresh token. Only
/// non-secret metadata is exposed.
#[derive(Debug, Clone)]
pub struct SessionInfo {
    /// The live refresh token's row id. It changes on every rotation, so it names the current
    /// token, not the session.
    pub id: Uuid,
    /// The rotation family, which is what a user means by "this session" and what revoking one
    /// ends.
    pub family_id: Uuid,
    /// When this token was issued, so a rotation moves it. The family's first sign-in is not
    /// recorded here.
    pub created_at: OffsetDateTime,
    /// When the session stops being renewable, from `auth.refresh_ttl_days`.
    pub expires_at: OffsetDateTime,
}

/// Lists a user's active sessions (live refresh tokens), newest first.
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
        family_id: Uuid,
        created_at: OffsetDateTime,
        expires_at: OffsetDateTime,
    }
    let rows = sqlx::query_as!(
        Row,
        "SELECT id, family_id, created_at, expires_at FROM refresh_tokens \
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now() \
         ORDER BY created_at DESC",
        user_id.as_uuid(),
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| SessionInfo {
            id: r.id,
            family_id: r.family_id,
            created_at: r.created_at,
            expires_at: r.expires_at,
        })
        .collect())
}

/// Locks the user's sessions until the transaction ends, so a rotation and a revocation cannot
/// overlap.
///
/// Take it before anything else in the transaction. Without it a revocation misses a successor
/// that a concurrent rotation has inserted but not committed, and that session outlives the
/// sign-out. The lock leaves foreign-key checks from other tables alone. Sign-ins do not take it.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown user locks nothing and is `Ok(())`.
pub async fn lock_sessions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: UserId,
) -> DbResult<()> {
    sqlx::query!(
        "SELECT 1 AS \"one!\" FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id.as_uuid(),
    )
    .fetch_optional(&mut **tx)
    .await?;
    Ok(())
}

/// Revokes one of the user's own sessions (its whole rotation family), returning the tokens
/// revoked. A foreign `session_id` revokes `0`, which prevents probing other users' session ids.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; a foreign `session_id` is `Ok(0)`, not
/// [`crate::DbError::NotFound`].
pub async fn revoke_session<'e, E: PgExecutor<'e>>(
    exec: E,
    user_id: UserId,
    session_id: Uuid,
) -> DbResult<u64> {
    let result = sqlx::query!(
        "UPDATE refresh_tokens SET revoked_at = now() \
         WHERE revoked_at IS NULL AND family_id = ( \
             SELECT family_id FROM refresh_tokens WHERE id = $2 AND user_id = $1 \
         )",
        user_id.as_uuid(),
        session_id,
    )
    .execute(exec)
    .await?;
    Ok(result.rows_affected())
}

/// Revokes every live session for a user, returning tokens invalidated. Distinct from
/// [`revoke_all_for_user`] only in that it reports the count, for an operator-forced sign-out.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; nothing live is `Ok(0)`.
pub async fn revoke_all_sessions<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<u64> {
    let result = sqlx::query!(
        "UPDATE refresh_tokens SET revoked_at = now() \
         WHERE user_id = $1 AND revoked_at IS NULL",
        user_id.as_uuid(),
    )
    .execute(exec)
    .await?;
    Ok(result.rows_affected())
}

/// Revokes every live refresh token for a user, after a password reset, so a stolen session does
/// not survive the changed credential. Callers must propagate the error.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn revoke_all_for_user<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<()> {
    sqlx::query!(
        "UPDATE refresh_tokens SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
        user_id.as_uuid(),
    )
    .execute(exec)
    .await?;
    Ok(())
}
