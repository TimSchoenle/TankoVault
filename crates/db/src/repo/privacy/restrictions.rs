//! Owns restriction of processing (Art. 18) and objection (Art. 21) on the host side.
//!
//! The operator's resolution of such a request, the lift the subject is told about first, and the
//! derived data an objection deletes. The purposes and what each one stops are
//! [`ProcessingPurpose`]; the record of what is in force is the engine's
//! `tabula.processing_restrictions`, which every processing site joins.

use sqlx::{PgConnection, PgExecutor};
use tabula_core::{
    NewRestriction, Purpose, Restriction, RestrictionBasis, RestrictionId, RestrictionStore,
    StoreError, SubjectRef,
};
use tabula_store_pg::PgJobStore;
use tankovault_domain::{NotificationKind, ProcessingPurpose, UserId};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::error::{DbError, DbResult};
use crate::repo::gdpr::{self, RequestKind, RequestStatus};

/// Whether `user` has a restriction in force for `purpose`. For a single subject's own request;
/// a site that processes many subjects joins `tabula.processing_restrictions` instead.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn is_restricted<'e, E: PgExecutor<'e>>(
    exec: E,
    user: UserId,
    purpose: ProcessingPurpose,
) -> DbResult<bool> {
    let restricted = sqlx::query_scalar!(
        "SELECT (EXISTS (SELECT 1 FROM tabula.processing_restrictions \
                         WHERE tenant_id = 'default' AND purpose = $1 AND subject_ref = $2 AND lifted_at IS NULL) \
                 OR EXISTS (SELECT 1 FROM privacy_restriction_carryover \
                            WHERE purpose = $1 AND subject_ref = $2)) \
                AS \"restricted!\"",
        purpose.as_str(),
        user.as_uuid().to_string(),
    )
    .fetch_one(exec)
    .await?;
    Ok(restricted)
}

/// Deletes the recommendation data derived from `user`'s reading: affinity, taste profile and
/// the cached shelf. Their feedback stays: it is what they told us, not what we derived. Returns
/// the rows deleted.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn forget_recsys_derived(conn: &mut PgConnection, user: UserId) -> DbResult<u64> {
    let id = user.as_uuid();
    let mut deleted = sqlx::query!("DELETE FROM user_series_affinity WHERE user_id = $1", id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    deleted += sqlx::query!("DELETE FROM user_taste_profile WHERE user_id = $1", id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    deleted += sqlx::query!("DELETE FROM user_recommendations WHERE user_id = $1", id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    Ok(deleted)
}

/// Deletes up to `limit` of `user`'s restriction rows, in force, lifted or not yet imported, for
/// the erasure of their account. Returns how many went.
///
/// # Errors
/// The statement's.
pub(crate) async fn delete_batch(
    conn: &mut PgConnection,
    user: Uuid,
    limit: i64,
) -> Result<u64, sqlx::Error> {
    let carried = sqlx::query!(
        "DELETE FROM privacy_restriction_carryover WHERE id IN ( \
           SELECT id FROM privacy_restriction_carryover WHERE subject_ref = $1 LIMIT $2)",
        user.to_string(),
        limit,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(carried + sqlx::query!(
        "DELETE FROM tabula.processing_restrictions WHERE id IN ( \
           SELECT id FROM tabula.processing_restrictions WHERE tenant_id = 'default' AND subject_ref = $1 LIMIT $2)",
        user.to_string(),
        limit,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Whether no restriction row of `user` remains.
///
/// # Errors
/// The statement's.
pub(crate) async fn none_left(conn: &mut PgConnection, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT NOT EXISTS (SELECT 1 FROM tabula.processing_restrictions WHERE tenant_id = 'default' AND subject_ref = $1) \
                AND NOT EXISTS (SELECT 1 FROM privacy_restriction_carryover WHERE subject_ref = $1) \
                AS \"none!\"",
        user.to_string(),
    )
    .fetch_one(conn)
    .await
}

/// The resolution of a restriction or objection request.
#[derive(Debug, Clone)]
pub struct Resolution<'a> {
    /// The request.
    pub request: Uuid,
    /// Who resolved it.
    pub operator: UserId,
    /// What was done.
    pub note: Option<&'a str>,
    /// The purposes restricted. At least one.
    pub purposes: &'a [ProcessingPurpose],
}

/// Outcome of [`resolve_with_restrictions`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveOutcome {
    /// Resolved as completed, with the restrictions now in force.
    Resolved(Vec<RestrictionId>),
    /// The request is not a restriction or objection, has no subject left, or names no purpose.
    NotApplicable,
    /// The request was already resolved; nothing was written.
    AlreadyResolved,
}

fn invalid(error: impl std::fmt::Display) -> DbError {
    DbError::JobStore(StoreError::Corrupt(error.to_string()))
}

/// Resolves a restriction or objection request and puts its restrictions in force, atomically.
///
/// Either the request is resolved with every restriction recorded, or nothing changed. An
/// objection to a purpose whose derived data can be regenerated also deletes that data, in the
/// same transaction.
///
/// # Errors
/// [`DbError::Sqlx`] when a statement fails, or [`DbError::JobStore`] when the restriction store
/// does; nothing is committed either way.
pub async fn resolve_with_restrictions(
    store: &PgJobStore,
    resolution: &Resolution<'_>,
    now: OffsetDateTime,
) -> DbResult<ResolveOutcome> {
    if resolution.purposes.is_empty() {
        return Ok(ResolveOutcome::NotApplicable);
    }
    let request = gdpr::get_admin(store.pool(), resolution.request).await?;
    let basis = match request.request.kind {
        RequestKind::Restriction => RestrictionBasis::Restriction,
        RequestKind::Objection => RestrictionBasis::Objection,
        _ => return Ok(ResolveOutcome::NotApplicable),
    };
    let Some(subject) = request.user_id.map(UserId::from_uuid) else {
        return Ok(ResolveOutcome::NotApplicable);
    };
    let subject_ref = SubjectRef::new(subject.as_uuid().to_string()).map_err(invalid)?;

    let mut tx = RestrictionStore::begin(store).await?;
    let conn = tabula_store_pg::transaction(&mut *tx)
        .ok_or_else(|| invalid("not a Postgres store transaction"))?;
    if !gdpr::resolve(
        &mut **conn,
        resolution.request,
        RequestStatus::Completed,
        Some(resolution.operator),
        resolution.note,
    )
    .await?
    {
        return Ok(ResolveOutcome::AlreadyResolved);
    }
    if basis == RestrictionBasis::Objection
        && resolution
            .purposes
            .iter()
            .any(|p| p.objection_deletes_derived_data())
    {
        forget_recsys_derived(conn, subject).await?;
    }
    let mut ids = Vec::with_capacity(resolution.purposes.len());
    for purpose in resolution.purposes {
        let mut new = NewRestriction::new(
            subject_ref.clone(),
            Purpose::new(purpose.as_str()).map_err(invalid)?,
            basis,
        );
        new.external_ref = Some(resolution.request.to_string());
        ids.push(store.restrict(&mut *tx, &new, now).await?);
    }
    RestrictionStore::commit(store, tx).await?;
    Ok(ResolveOutcome::Resolved(ids))
}

/// Outcome of [`schedule_lift`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiftOutcome {
    /// The subject was told, and the lift takes effect at `due`.
    Scheduled(Restriction),
    /// No such restriction in force, or a lift is already scheduled.
    NotFound,
}

/// Tells the subject a restriction will be lifted, and schedules the lift for `due`, atomically.
///
/// GDPR Art. 18(3): the subject is informed *before* the restriction is lifted.
///
/// The notification row is written first and commits with the schedule; the restriction stays
/// in force until the privacy service's due-lift pass reaches `due`, so processing never resumes
/// before the subject could read why.
///
/// # Errors
/// [`DbError::Sqlx`] when a statement fails, or [`DbError::JobStore`] when the restriction store
/// does; nothing is committed either way.
pub async fn schedule_lift(
    store: &PgJobStore,
    id: RestrictionId,
    note: &str,
    due: OffsetDateTime,
    now: OffsetDateTime,
) -> DbResult<LiftOutcome> {
    let Some(current) = store.get(id).await? else {
        return Ok(LiftOutcome::NotFound);
    };
    if !current.is_active() || current.lift_due_at.is_some() {
        return Ok(LiftOutcome::NotFound);
    }
    let Ok(subject) = Uuid::parse_str(current.subject.id()).map(UserId::from_uuid) else {
        return Ok(LiftOutcome::NotFound);
    };
    let mut tx = RestrictionStore::begin(store).await?;
    let conn = tabula_store_pg::transaction(&mut *tx)
        .ok_or_else(|| invalid("not a Postgres store transaction"))?;
    let payload = serde_json::json!({
        "restriction_id": id.as_uuid(),
        "purpose": current.purpose.as_str(),
        "lifts_at": due.format(&Rfc3339).map_err(invalid)?,
        "reason": note.trim(),
    });
    // Written before the schedule, in the same transaction; a group key per restriction keeps a
    // retried call from telling the subject twice.
    crate::repo::tracking::notification_insert_once(
        &mut **conn,
        subject,
        NotificationKind::PrivacyRestrictionLift.as_str(),
        &format!("privacy_restriction_lift:{id}"),
        &payload,
    )
    .await?;
    let Some(scheduled) = store.schedule_lift(&mut *tx, id, note, due, now).await? else {
        return Ok(LiftOutcome::NotFound);
    };
    RestrictionStore::commit(store, tx).await?;
    Ok(LiftOutcome::Scheduled(scheduled))
}

/// The subject's restrictions, in force and lifted, newest first.
///
/// # Errors
/// [`DbError::JobStore`] when the store fails.
pub async fn history(store: &PgJobStore, user: UserId) -> DbResult<Vec<Restriction>> {
    let subject = SubjectRef::new(user.as_uuid().to_string()).map_err(invalid)?;
    Ok(store.history_for(&subject).await?)
}
