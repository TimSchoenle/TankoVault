//! Owns restriction of processing (Art. 18) and objection (Art. 21) on the host side.
//!
//! The operator's resolution of such a request, the lift the subject is told about first, and the
//! derived data an objection deletes. The purposes and what each one stops are
//! [`ProcessingPurpose`]; the record of what is in force is the engine's
//! `tabula.processing_restrictions`, which batch sites read through [`crate::Restrictions`].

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
/// a site that processes many subjects asks [`crate::Restrictions`] instead.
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

/// Every user with a restriction in force for `purpose`: the engine's, read in pages, and the
/// carried-over rows the import has not moved yet.
///
/// For a batch pass that must leave those users out of a set-based statement. Read once per
/// pass, not per page, and not from [`crate::Restrictions`], which answers per subject only.
///
/// # Errors
/// [`DbError::Sqlx`] or [`DbError::JobStore`] when either source cannot be read.
pub async fn restricted_users(
    pool: &sqlx::PgPool,
    purpose: ProcessingPurpose,
) -> DbResult<Vec<UserId>> {
    const PAGE: u32 = 10_000;
    // Carry-over first, for the same reason as `Restrictions::refresh`.
    let carried = sqlx::query_scalar!(
        "SELECT DISTINCT subject_ref FROM privacy_restriction_carryover WHERE purpose = $1",
        purpose.as_str(),
    )
    .fetch_all(pool)
    .await?;
    let mut users: Vec<UserId> = carried
        .iter()
        .filter_map(|s| Uuid::parse_str(s).ok().map(UserId::from_uuid))
        .collect();
    let store = PgJobStore::new(pool.clone(), tabula_store_pg::PgStoreConfig::default());
    let tenant = tabula_core::TenantId::default();
    let purpose = Purpose::new(purpose.as_str()).map_err(invalid)?;
    let mut after: Option<String> = None;
    loop {
        let page = store
            .restricted_subjects(&tenant, &purpose, after.as_deref(), PAGE)
            .await?;
        let last_page = page.len() < PAGE as usize;
        after = page.last().map(|s| s.id().to_owned());
        // A subject id that is not a user id names no row the pass reads.
        users.extend(
            page.iter()
                .filter_map(|s| Uuid::parse_str(s.id()).ok().map(UserId::from_uuid)),
        );
        if last_page {
            return Ok(users);
        }
    }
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
/// Carried-over rows go first; tabula's are touched only once none is left, so one batch never
/// exceeds `limit`.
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
    if carried > 0 {
        return Ok(carried);
    }
    Ok(sqlx::query!(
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

/// What [`import_carryover`] moved into tabula.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CarryoverImport {
    /// Restrictions recorded.
    pub recorded: usize,
    /// Of those, the ones with a lift scheduled.
    pub scheduled: usize,
}

/// One carried-over restriction.
struct Carried {
    id: i64,
    subject_ref: String,
    purpose: String,
    basis: String,
    since: OffsetDateTime,
    lift_due_at: Option<OffsetDateTime>,
    lift_note: Option<String>,
    external_ref: Option<String>,
}

/// Records every row of `privacy_restriction_carryover` in tabula, keeping its start time and any
/// scheduled lift, and deletes it in the same transaction.
///
/// A row whose subject already has a restriction in force for its purpose leaves that one
/// standing, without the legacy lift.
///
/// Each row is claimed with `DELETE … RETURNING` inside that transaction before it is recorded: a
/// second import running at the same time, or one working from an older list after upkeep lifted
/// an imported restriction, finds the row gone and records nothing.
///
/// # Errors
/// [`DbError::JobStore`] when a row does not parse or the store fails, [`DbError::Sqlx`] when a
/// statement fails. Rows recorded before the failure are gone from the table; the failed row and
/// the rest stay, and stay in force.
pub async fn import_carryover(
    pool: &sqlx::PgPool,
    store: &PgJobStore,
) -> DbResult<CarryoverImport> {
    let ids: Vec<i64> =
        sqlx::query_scalar!("SELECT id FROM privacy_restriction_carryover ORDER BY id")
            .fetch_all(pool)
            .await?;
    let mut done = CarryoverImport::default();
    for id in ids {
        let mut tx = RestrictionStore::begin(store).await?;
        let host = tabula_store_pg::transaction(&mut *tx)
            .ok_or_else(|| invalid("the store opened a transaction of another kind"))?;
        let Some(row) = sqlx::query_as!(
            Carried,
            "DELETE FROM privacy_restriction_carryover WHERE id = $1 \
             RETURNING id, subject_ref, purpose, basis, since, lift_due_at, lift_note, external_ref",
            id,
        )
        .fetch_optional(&mut **host)
        .await?
        else {
            continue;
        };
        // Row ids only: an error must not echo a subject id into the operator's log.
        let basis = RestrictionBasis::parse(&row.basis)
            .ok_or_else(|| invalid(format!("carried-over row {}: unknown basis", row.id)))?;
        let mut new = NewRestriction::new(
            SubjectRef::new(row.subject_ref)
                .map_err(|_| invalid(format!("carried-over row {}: not a subject", row.id)))?,
            Purpose::new(row.purpose)
                .map_err(|_| invalid(format!("carried-over row {}: not a purpose", row.id)))?,
            basis,
        );
        new.external_ref = row.external_ref;
        let restriction = store.restrict(&mut *tx, &new, row.since).await?;
        // `restrict` returns a restriction already in force instead of recording this one. The
        // legacy lift belongs to the carried row only: attached to a newer objection, upkeep
        // would end that objection when the old lift fell due.
        let host = tabula_store_pg::transaction(&mut *tx)
            .ok_or_else(|| invalid("the store opened a transaction of another kind"))?;
        let ours = sqlx::query_scalar!(
            "SELECT since = $2 AND basis = $3 AS \"ours!\" \
             FROM tabula.processing_restrictions WHERE id = $1",
            restriction.as_uuid(),
            row.since,
            row.basis,
        )
        .fetch_one(&mut **host)
        .await?;
        if let (true, Some(due), Some(note)) = (ours, row.lift_due_at, row.lift_note.as_deref())
            && store
                .schedule_lift(&mut *tx, restriction, note, due, OffsetDateTime::now_utc())
                .await?
                .is_some()
        {
            done.scheduled += 1;
        }
        RestrictionStore::commit(store, tx).await?;
        done.recorded += 1;
    }
    Ok(done)
}
