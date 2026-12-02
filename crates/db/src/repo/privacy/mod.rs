//! GDPR data-subject operations: portability (Art. 20) and erasure (Art. 17).
//!
//! The export is the explicit section list in [`sections`], not a walk over the schema, so a table
//! added later forces a visible change there; `privacy_coverage` fails until it does.

pub mod erasure;
pub mod restrictions;
pub mod sections;

use crate::error::DbResult;
use serde_json::Value as Json;
use sqlx::{PgExecutor, PgPool};
use tankovault_domain::UserId;

/// Assembles everything the system holds about one user as one portable JSON document.
///
/// One short statement per section, inside one `REPEATABLE READ` read-only transaction: every
/// section sees the same snapshot, and no single statement aggregates the whole record, which is
/// what made the former one-statement export run into the statement timeout.
///
/// Credentials (password hash, session and OAuth tokens, `WebAuthn` key material, the TOTP secret,
/// recovery-code hashes) are excluded, because an export is a commonly emailed file; the
/// projections and their reasons live in [`sections`]. The subject's `audit_log` rows carry no
/// `detail` and a `target` only when it names the subject (Art. 15(4)).
///
/// # Errors
/// `Sqlx` only; an unknown `user_id` returns a document with `exported_at`, a null `profile` and
/// empty arrays, not `NotFound`.
pub async fn export_user_data(pool: &PgPool, user_id: UserId) -> DbResult<Json> {
    let mut tx = pool.begin().await?;
    // Unchecked on purpose: a `SET` cannot be `EXPLAIN`ed, so it must stay out of the sqlx cache
    // that `repo_query_plans` sweeps.
    sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let exported_at = sqlx::query_scalar!("SELECT to_jsonb(now()) AS \"now!\"")
        .fetch_one(&mut *tx)
        .await?;
    let mut doc = sections::document(&mut tx, user_id.as_uuid()).await?;
    tx.commit().await?;
    doc.insert("exported_at".to_owned(), exported_at);
    Ok(Json::Object(doc))
}

/// Erases a user and everything they own (GDPR Art. 17), returning `false` when no such user
/// existed.
///
/// `audit_log.actor_id` is `ON DELETE SET NULL`, not cascaded, which keeps the audit trail
/// pseudonymised under legitimate interest (Art. 6(1)(f)) once the identity link is gone.
///
/// # Errors
/// `Sqlx` only; "no such user" is `Ok(false)`, not `NotFound`.
pub async fn erase_user<'e, E: PgExecutor<'e>>(exec: E, user_id: UserId) -> DbResult<bool> {
    let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", user_id.as_uuid())
        .execute(exec)
        .await?
        .rows_affected();
    Ok(deleted > 0)
}
