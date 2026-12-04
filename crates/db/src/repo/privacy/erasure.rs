//! Account erasure as a job: the freeze that starts one, the finalising writes that end it, and
//! the erasure ledger that lets it be applied again after a backup restore.
//!
//! The freeze and the finalise each take one advisory lock before checking who else administers
//! the deployment, so two erasures of the last two administrators are decided one after the
//! other, never on the same stale count.

use dsr_core::{JobId, JobKind, NewJob, SubjectRef, TaskClass};
use dsr_store_pg::CreateOutcome;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor, Postgres, Transaction};
use tankovault_domain::{AccountStatus, Permission, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{DbError, DbResult};
use crate::repo::{gdpr, permissions, users};

/// Advisory lock key serialising every check of "is this the last administrator" made by an
/// erasure, at its freeze and at its finalise.
const ADMIN_LOCK: &str = "tankovault.erasure.administrators";

/// Note on a request resolved by the erasure it asked for.
pub const ERASURE_CARRIED_OUT: &str = "erasure carried out";

/// Note on the subject's other open requests, closed by the erasure.
pub const CLOSED_BY_ERASURE: &str = "closed automatically: the subject erased their own account";

/// Which path started an erasure. Stored in the job's options; never personal data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// `DELETE /v1/me`.
    SelfService,
    /// `DELETE /v1/admin/users/{id}`.
    Administrator,
    /// An erasure request fulfilled from the privacy queue.
    Request,
    /// `xtask privacy reapply-erasures`, after a backup restore.
    Reapply,
}

/// What the finalise needs from the freeze, stored as the job's options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseOptions {
    /// The path that started it.
    pub origin: Origin,
    /// Who started it; `None` for a system path.
    pub actor: Option<Uuid>,
    /// The request it fulfils, which the finalise resolves.
    pub request: Option<Uuid>,
    /// Whether the subject could administer permissions when frozen. Its grants are erased before
    /// the finalise, which therefore re-checks the last-administrator rule from this.
    pub administrator: bool,
}

/// A freeze to perform.
#[derive(Clone, Debug)]
pub struct Freeze {
    /// The account to erase.
    pub subject: UserId,
    /// Who asked; `None` for a system path.
    pub actor: Option<UserId>,
    /// Refuse when the actor is the subject (administrative erasure).
    pub refuse_self: bool,
    /// The request this fulfils, linked as the job's `external_ref`.
    pub request: Option<Uuid>,
    /// The path that started it.
    pub origin: Origin,
    /// The job's deadline, the request's `due_at` where there is one.
    pub deadline: Option<OffsetDateTime>,
    /// Attempts per task.
    pub max_attempts: u32,
    /// Class of the job's single-task phases.
    pub singleton_class: TaskClass,
}

/// Why a freeze was refused. Nothing was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// An administrative erasure aimed at the caller's own account.
    SelfTarget,
    /// The deployment's super user.
    SuperUser,
    /// The only other account able to administer permissions.
    LastAdministrator,
}

/// What a freeze did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreezeOutcome {
    /// The account is frozen and its erasure job queued.
    Frozen(JobId),
    /// The account was already frozen; its active job, if one is queued or running.
    AlreadyErasing(Option<JobId>),
    /// Refused; nothing was written.
    Refused(Refusal),
    /// No such account.
    NotFound,
}

/// Takes an advisory lock until `tx` ends.
async fn lock_administrators(tx: &mut PgConnection) -> DbResult<()> {
    sqlx::query_scalar!(
        // Not the store's spelling of the same call: the workspace sqlx cache drops an entry
        // whose text matches one of `dsr-store-pg`'s.
        r#"SELECT pg_advisory_xact_lock(hashtextextended($1, 0))::text AS "admin_lock""#,
        ADMIN_LOCK,
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(())
}

/// Whether erasing an administrator `subject` would leave nobody active able to administer
/// permissions. Call under an advisory lock.
async fn last_administrator(tx: &mut PgConnection, subject: UserId) -> DbResult<bool> {
    let others =
        permissions::other_active_holders(&mut *tx, Permission::UsersPermissions, subject).await?;
    Ok(others == 0)
}

/// Freezes `freeze.subject` and queues its erasure, in `tx`: re-checks the guards, sets the
/// account `erasing`, revokes every session and step-up, and creates the job. The caller commits.
///
/// Idempotent: an account already frozen is reported, not frozen again, which is what makes a
/// re-run of `reapply-erasures` safe.
///
/// # Errors
/// `Sqlx`, or [`DbError::JobStore`] when the job cannot be created.
pub async fn freeze(
    tx: &mut Transaction<'_, Postgres>,
    freeze: &Freeze,
    now: OffsetDateTime,
) -> DbResult<FreezeOutcome> {
    lock_administrators(tx).await?;
    lock_subject(tx, freeze.subject).await?;
    let Some(principal) = permissions::resolve(&mut **tx, freeze.subject).await? else {
        return Ok(FreezeOutcome::NotFound);
    };
    let subject_ref = subject_ref(freeze.subject)?;
    if principal.status == AccountStatus::Erasing {
        let active = active_erasure(tx, &subject_ref).await?;
        return Ok(FreezeOutcome::AlreadyErasing(active));
    }
    if freeze.refuse_self && freeze.actor == Some(freeze.subject) {
        return Ok(FreezeOutcome::Refused(Refusal::SelfTarget));
    }
    if principal.permissions.is_super_user() {
        return Ok(FreezeOutcome::Refused(Refusal::SuperUser));
    }
    let administrator = principal.permissions.has(Permission::UsersPermissions);
    if administrator && last_administrator(tx, freeze.subject).await? {
        return Ok(FreezeOutcome::Refused(Refusal::LastAdministrator));
    }

    sqlx::query!(
        "UPDATE users SET status = 'erasing' WHERE id = $1",
        freeze.subject.as_uuid()
    )
    .execute(&mut **tx)
    .await?;
    end_sessions(&mut **tx, freeze.subject).await?;
    users::mfa::revoke_step_ups(&mut **tx, freeze.subject).await?;

    let options = EraseOptions {
        origin: freeze.origin,
        actor: freeze.actor.map(UserId::as_uuid),
        request: freeze.request,
        administrator,
    };
    let job = NewJob {
        id: JobId::new(),
        kind: JobKind::Erase,
        subject: Some(subject_ref),
        external_ref: freeze.request.map_or_else(String::new, |r| r.to_string()),
        priority: 0,
        deadline: freeze.deadline,
        as_of: now,
        options: serde_json::to_value(&options)?,
        max_attempts: freeze.max_attempts,
        singleton_class: freeze.singleton_class.clone(),
    };
    let id = job.id;
    match dsr_store_pg::create_job_unless_active_in(tx, job, now).await? {
        CreateOutcome::Created => Ok(FreezeOutcome::Frozen(id)),
        CreateOutcome::Active(active) => Ok(FreezeOutcome::AlreadyErasing(Some(active))),
    }
}

/// Locks the account row, then tessera's subject row: the order every session end takes.
async fn lock_subject(tx: &mut Transaction<'_, Postgres>, subject: UserId) -> DbResult<()> {
    if users::lock_account(tx, subject).await? {
        sqlx::query_scalar!(
            "SELECT tessera.lock_subject($1::uuid::text) AS \"epoch!\"",
            subject.as_uuid(),
        )
        .fetch_one(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Ends every session of `subject` in the freeze's transaction.
///
/// Straight through tessera's SQL rather than `Sessions::end_all`: the privacy service re-runs
/// freezes with no session host, and the hooks that host would run (download tickets, step-ups)
/// are covered by the freeze itself and by its caller.
async fn end_sessions(tx: &mut PgConnection, subject: UserId) -> DbResult<()> {
    sqlx::query_scalar!(
        "SELECT tessera.end_subject_sessions($1::uuid::text, $2) AS \"ended!\"",
        subject.as_uuid(),
        "erasure",
    )
    .fetch_one(tx)
    .await?;
    Ok(())
}

async fn active_erasure(
    tx: &mut Transaction<'_, Postgres>,
    subject: &SubjectRef,
) -> DbResult<Option<JobId>> {
    Ok(dsr_store_pg::active_job_in(tx, JobKind::Erase, subject).await?)
}

fn subject_ref(user: UserId) -> DbResult<SubjectRef> {
    SubjectRef::new(user.as_uuid().to_string())
        .map_err(|e| DbError::Conflict(format!("user id is not a subject reference: {e}")))
}

/// Why a finalise was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalizeRefusal {
    /// The subject became the deployment's super user after its freeze.
    SuperUser,
    /// Nobody else active can administer permissions any more.
    LastAdministrator,
}

/// Locks the subject's row for the finalise and re-checks the guards against the current state.
///
/// The last-administrator rule can race with another erasure, which is why this takes
/// an advisory lock. `Ok(None)` when the erasure may go ahead, including when the account is
/// already gone.
///
/// # Errors
/// `Sqlx` only.
pub async fn lock_for_finalize(
    tx: &mut PgConnection,
    subject: UserId,
    options: &EraseOptions,
) -> DbResult<Option<FinalizeRefusal>> {
    lock_administrators(tx).await?;
    let exists = sqlx::query_scalar!(
        r#"SELECT true AS "exists!" FROM users WHERE id = $1 FOR UPDATE"#,
        subject.as_uuid()
    )
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_none() {
        return Ok(None);
    }
    let super_user = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM user_permissions WHERE user_id = $1 AND permission = $2)
           AS "e!""#,
        subject.as_uuid(),
        Permission::SuperUser.as_str(),
    )
    .fetch_one(&mut *tx)
    .await?;
    if super_user {
        return Ok(Some(FinalizeRefusal::SuperUser));
    }
    let administrator = options.administrator
        || permissions::resolve(&mut *tx, subject)
            .await?
            .is_some_and(|p| p.permissions.has(Permission::UsersPermissions));
    if administrator && last_administrator(tx, subject).await? {
        return Ok(Some(FinalizeRefusal::LastAdministrator));
    }
    Ok(None)
}

/// Resolves `request` as completed by the erasure, then closes every other open request of the
/// subject. Returns whether `request` was resolved by this call.
///
/// # Errors
/// `Sqlx` only.
pub async fn resolve_requests(
    tx: &mut PgConnection,
    subject: UserId,
    request: Option<Uuid>,
    operator: Option<UserId>,
) -> DbResult<bool> {
    let mut resolved = false;
    if let Some(request) = request {
        // A resolver that no longer exists (erased meanwhile) would fail the foreign key.
        let operator = match operator {
            Some(op) if users::get(&mut *tx, op).await.is_ok() => Some(op),
            _ => None,
        };
        resolved = gdpr::resolve(
            &mut *tx,
            request,
            gdpr::RequestStatus::Completed,
            operator,
            Some(ERASURE_CARRIED_OUT),
        )
        .await?;
    }
    sqlx::query!(
        "UPDATE gdpr_requests SET status = 'completed', resolved_at = now(), resolution_note = $2
         WHERE user_id = $1 AND status IN ('pending','in_progress')",
        subject.as_uuid(),
        CLOSED_BY_ERASURE,
    )
    .execute(&mut *tx)
    .await?;
    Ok(resolved)
}

/// Records the erasure in the ledger. A digest already recorded keeps its first date.
///
/// # Errors
/// `Sqlx` only.
pub async fn insert_ledger<'e, E: PgExecutor<'e>>(
    exec: E,
    subject_hmac: &str,
    erased_at: OffsetDateTime,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO privacy_erasure_ledger (subject_hmac, erased_at) VALUES ($1, $2)
         ON CONFLICT (subject_hmac) DO NOTHING",
        subject_hmac,
        erased_at,
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// One ledger row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerEntry {
    /// Keyed digest of the erased user id.
    pub subject_hmac: String,
    /// When the erasure finalised.
    pub erased_at: OffsetDateTime,
}

/// Every ledger row, oldest first.
///
/// # Errors
/// `Sqlx` only.
pub async fn ledger<'e, E: PgExecutor<'e>>(exec: E) -> DbResult<Vec<LedgerEntry>> {
    Ok(sqlx::query_as!(
        LedgerEntry,
        "SELECT subject_hmac, erased_at FROM privacy_erasure_ledger
         ORDER BY erased_at, subject_hmac"
    )
    .fetch_all(exec)
    .await?)
}

/// Deletes ledger rows recorded before `cutoff`, returning how many.
///
/// # Errors
/// `Sqlx` only.
pub async fn sweep_ledger<'e, E: PgExecutor<'e>>(exec: E, cutoff: OffsetDateTime) -> DbResult<u64> {
    Ok(sqlx::query!(
        "DELETE FROM privacy_erasure_ledger WHERE erased_at < $1",
        cutoff
    )
    .execute(exec)
    .await?
    .rows_affected())
}

/// Deletes the account row, cascading over everything the batches left.
///
/// # Errors
/// `Sqlx` only.
pub async fn delete_account(tx: &mut PgConnection, subject: UserId) -> DbResult<bool> {
    let deleted = sqlx::query!("DELETE FROM users WHERE id = $1", subject.as_uuid())
        .execute(&mut *tx)
        .await?
        .rows_affected();
    Ok(deleted > 0)
}

/// Every account id, for matching against the ledger after a restore. Ids only, in id order.
///
/// # Errors
/// `Sqlx` only.
pub async fn account_ids<'e, E: PgExecutor<'e>>(exec: E) -> DbResult<Vec<Uuid>> {
    Ok(sqlx::query_scalar!("SELECT id FROM users ORDER BY id")
        .fetch_all(exec)
        .await?)
}

/// Replaces the frozen account's identifying columns with values derived from its id, so the
/// row carries nothing personal while the job runs. Only an `erasing` account is touched.
/// Returns the rows changed: `0` once scrubbed.
pub(crate) async fn scrub_profile(tx: &mut PgConnection, subject: Uuid) -> sqlx::Result<u64> {
    Ok(sqlx::query!(
        "UPDATE users
         SET username = 'erased-' || replace(id::text, '-', ''),
             email = 'erased-' || replace(id::text, '-', '') || '@erased.invalid',
             password_hash = '!', notification_prefs = '{}'::jsonb, suspension_reason = NULL,
             last_login_at = NULL, adult_opt_in = false, age_attested_at = NULL
         WHERE id = $1 AND status = 'erasing'
           AND username <> 'erased-' || replace(id::text, '-', '')",
        subject,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected())
}

/// Whether the profile holds nothing personal any more: scrubbed, or gone.
pub(crate) async fn profile_scrubbed(conn: &mut PgConnection, subject: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar!(
        r#"SELECT NOT EXISTS (
               SELECT 1 FROM users
               WHERE id = $1 AND username <> 'erased-' || replace(id::text, '-', '')
           ) AS "scrubbed!""#,
        subject,
    )
    .fetch_one(&mut *conn)
    .await
}

/// Audit action of an erasure job that failed.
pub const FAILED_ACTION: &str = "privacy.erasure.failed";

/// Whether `action` was audited against `target` at or after `since`.
///
/// # Errors
/// `Sqlx` only.
pub async fn audited_since<'e, E: PgExecutor<'e>>(
    exec: E,
    action: &str,
    target: &str,
    since: OffsetDateTime,
) -> DbResult<bool> {
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM audit_log WHERE action = $1 AND target = $2 AND created_at >= $3
           ) AS "e!""#,
        action,
        target,
        since,
    )
    .fetch_one(exec)
    .await?)
}
