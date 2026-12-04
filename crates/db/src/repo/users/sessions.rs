//! The account half of the session lock, and the session epoch.
//!
//! Sessions themselves are the session system's: they are started, listed and ended through
//! `tessera_core::Sessions`, never by statements here.

use crate::error::DbResult;
use sqlx::PgExecutor;
use tankovault_domain::UserId;

/// Locks the user's account row until the transaction ends, returning whether it exists.
///
/// The first half of the session lock: take it before anything else in the transaction, then
/// the session system's subject lock (`Sessions::lock`, or any `Sessions::end_*`). In that order
/// only, or a revocation and a refresh of the same session deadlock on each other's rows.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown user is `Ok(false)`.
pub async fn lock_account(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: UserId,
) -> DbResult<bool> {
    let exists = sqlx::query!(
        "SELECT 1 AS \"one!\" FROM users WHERE id = $1 FOR NO KEY UPDATE",
        user_id.as_uuid(),
    )
    .fetch_optional(&mut **tx)
    .await?;
    Ok(exists.is_some())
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
