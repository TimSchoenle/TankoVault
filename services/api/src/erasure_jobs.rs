//! Owns starting an account erasure as a job (the freeze) and reading erasure jobs back; the
//! `privacy` service runs them.

use std::collections::HashMap;

use tabula_core::{JobId, JobKind, JobStatus, TaskClass, TaskPhase, TaskStatus};
use tabula_store_pg::{JobSummary, TaskProgress};
use tankovault_contracts::admin::{
    AdminErasureJobView, AdminErasureStepStatus, AdminErasureStepView,
};
use tankovault_contracts::me::{ErasureJobStatus, ErasureJobView, ExportJobProgress};
use tankovault_db::repo::privacy::erasure::{self, FreezeOutcome, Origin, Refusal};
use tankovault_db::repo::privacy::sections::SINGLETON_CLASS;
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit::audit;
use crate::error::{ApiError, ApiResult};
use crate::export_jobs::internal;
use crate::state::{AppState, AuthUser};

/// Most jobs one listing returns.
const LIST_LIMIT: u32 = 200;

/// An erasure to start.
pub(crate) struct Erasure {
    /// The account to erase.
    pub subject: UserId,
    /// Refuse when the caller is the subject (administrative erasure).
    pub refuse_self: bool,
    /// The request it fulfils.
    pub request: Option<Uuid>,
    /// The request's deadline.
    pub deadline: Option<OffsetDateTime>,
    /// The path that started it.
    pub origin: Origin,
    /// Re-check the caller's own session and elevation under the lock (self-service).
    pub reauthorize: bool,
}

/// Freezes the account and queues its erasure, then deletes what the freeze cannot reach in its
/// transaction (Redis keys, download tickets) and audits `privacy.erasure.started`. An account
/// already frozen answers with its running job.
///
/// # Errors
/// `BadRequest` for a guard that refuses, `NotFound` for a missing account, `Conflict` for an
/// account frozen with no job running, `Internal` when a store fails.
pub(crate) async fn freeze(
    state: &AppState,
    user: &AuthUser,
    erasure: Erasure,
) -> ApiResult<ErasureJobView> {
    let freeze = erasure::Freeze {
        subject: erasure.subject,
        actor: Some(user.user_id),
        refuse_self: erasure.refuse_self,
        request: erasure.request,
        origin: erasure.origin,
        deadline: erasure.deadline,
        max_attempts: state.export_jobs.max_attempts,
        singleton_class: TaskClass::new(SINGLETON_CLASS).map_err(|e| internal(&e))?,
    };
    let mut tx = tankovault_db::begin(&state.pool).await?;
    crate::session_host::lock_sessions(&state.sessions, &mut tx, erasure.subject).await?;
    if erasure.reauthorize {
        user.reauthorize(state, &mut tx).await?;
    }
    let outcome = erasure::freeze(&mut tx, &freeze, OffsetDateTime::now_utc()).await?;
    let job = match outcome {
        FreezeOutcome::Frozen(job) => {
            tankovault_db::commit(tx).await?;
            job
        }
        FreezeOutcome::AlreadyErasing(Some(job)) => return job_view(state, job).await,
        FreezeOutcome::AlreadyErasing(None) => {
            return Err(ApiError::Conflict(
                "this account is being erased; a failed erasure is retried from the privacy \
                 console"
                    .to_owned(),
            ));
        }
        FreezeOutcome::NotFound => return Err(ApiError::NotFound),
        FreezeOutcome::Refused(refusal) => return Err(refused(refusal)),
    };

    // Outside the transaction, which cannot cover them; the erasure's own erasers delete what
    // these miss.
    match state.stream_tickets.erase_user(erasure.subject).await {
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(%error, %job, "could not delete an erased account's redis keys");
        }
    }
    state.export_jobs.void_tickets(erasure.subject).await;

    audit(
        state,
        user,
        "privacy.erasure.started",
        &job.to_string(),
        &serde_json::json!({
            "subject_id": erasure.subject.as_uuid(),
            "origin": erasure.origin,
            "request_id": erasure.request,
        }),
    )
    .await;
    job_view(state, job).await
}

fn refused(refusal: Refusal) -> ApiError {
    ApiError::BadRequest(
        match refusal {
            Refusal::SelfTarget => {
                "use your own account settings; administrative actions cannot target yourself"
            }
            Refusal::SuperUser => {
                "this is the deployment's super user; the account that owns the installation \
                 cannot be suspended or erased from here"
            }
            Refusal::LastAdministrator => {
                "this is the only active account that can administer permissions; grant that \
                 permission to someone else first"
            }
        }
        .to_owned(),
    )
}

async fn job_view(state: &AppState, job: JobId) -> ApiResult<ErasureJobView> {
    let summary = state
        .export_jobs
        .store
        .job_summary(job)
        .await
        .map_err(|e| internal(&e))?
        .ok_or(ApiError::Internal)?;
    Ok(ErasureJobView {
        id: summary.record.id.as_uuid(),
        status: status(summary.record.status),
        progress: progress(&summary),
        created_at: summary.created_at,
        sessions_revoked: true,
    })
}

fn status(status: JobStatus) -> ErasureJobStatus {
    match status {
        JobStatus::Queued => ErasureJobStatus::Queued,
        JobStatus::Running => ErasureJobStatus::Running,
        JobStatus::Succeeded => ErasureJobStatus::Completed,
        // An erasure cannot be cancelled; a stored one is reported as the failure it would be.
        JobStatus::Failed | JobStatus::Cancelled => ErasureJobStatus::Failed,
    }
}

fn progress(job: &JobSummary) -> ExportJobProgress {
    ExportJobProgress {
        done: job.record.tasks_done,
        total: job.record.tasks_total,
    }
}

/// Which erasure jobs a listing shows.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Filter {
    /// Only jobs in this status.
    pub status: Option<ErasureJobStatus>,
    /// Only jobs past their request's deadline and not completed.
    pub overdue: bool,
}

/// Erasure jobs, newest first.
///
/// # Errors
/// `Internal` when a store fails.
pub(crate) async fn list(state: &AppState, filter: Filter) -> ApiResult<Vec<AdminErasureJobView>> {
    let stored = filter.status.map(|s| match s {
        ErasureJobStatus::Queued => JobStatus::Queued,
        ErasureJobStatus::Running => JobStatus::Running,
        ErasureJobStatus::Completed => JobStatus::Succeeded,
        ErasureJobStatus::Failed => JobStatus::Failed,
    });
    let jobs = state
        .export_jobs
        .store
        .jobs_of_kind(JobKind::Erase, stored, LIST_LIMIT)
        .await
        .map_err(|e| internal(&e))?;
    let now = OffsetDateTime::now_utc();
    let mut views = Vec::with_capacity(jobs.len());
    for job in &jobs {
        let view = admin_view(state, job, Vec::new(), now).await?;
        if !filter.overdue || view.overdue {
            views.push(view);
        }
    }
    Ok(views)
}

/// One erasure job with its steps, or `None` when no erasure job has that id.
///
/// # Errors
/// `Internal` when a store fails.
pub(crate) async fn detail(state: &AppState, id: Uuid) -> ApiResult<Option<AdminErasureJobView>> {
    let job = JobId::from_uuid(id);
    let Some(summary) = state
        .export_jobs
        .store
        .job_summary(job)
        .await
        .map_err(|e| internal(&e))?
        .filter(|j| j.record.kind == JobKind::Erase)
    else {
        return Ok(None);
    };
    let steps = state
        .export_jobs
        .store
        .task_progress(job)
        .await
        .map_err(|e| internal(&e))?
        .into_iter()
        .map(step_view)
        .collect();
    Ok(Some(
        admin_view(state, &summary, steps, OffsetDateTime::now_utc()).await?,
    ))
}

/// Re-runs a failed erasure job. `false` when it is not failed.
///
/// # Errors
/// `NotFound` when no erasure job has that id; `Internal` when the store fails.
pub(crate) async fn retry(state: &AppState, id: Uuid) -> ApiResult<bool> {
    let job = JobId::from_uuid(id);
    let exists = state
        .export_jobs
        .store
        .job_summary(job)
        .await
        .map_err(|e| internal(&e))?
        .is_some_and(|j| j.record.kind == JobKind::Erase);
    if !exists {
        return Err(ApiError::NotFound);
    }
    state
        .export_jobs
        .store
        .retry_job(job, OffsetDateTime::now_utc())
        .await
        .map_err(|e| internal(&e))
}

/// The newest erasure job for each of `requests`, by request id.
///
/// # Errors
/// `Internal` when the store fails.
pub(crate) async fn for_requests(
    state: &AppState,
    requests: &[Uuid],
) -> ApiResult<HashMap<Uuid, AdminErasureJobView>> {
    let refs: Vec<String> = requests.iter().map(Uuid::to_string).collect();
    let jobs = state
        .export_jobs
        .store
        .latest_jobs_for_refs(&tabula_core::TenantId::default(), JobKind::Erase, &refs)
        .await
        .map_err(|e| internal(&e))?;
    let now = OffsetDateTime::now_utc();
    let mut out = HashMap::new();
    for job in &jobs {
        if let Ok(request) = Uuid::parse_str(&job.external_ref) {
            out.insert(request, admin_view(state, job, Vec::new(), now).await?);
        }
    }
    Ok(out)
}

/// The account's newest erasure job, while the account still exists.
///
/// # Errors
/// `Internal` when the store fails.
pub(crate) async fn for_subject(
    state: &AppState,
    subject: UserId,
) -> ApiResult<Option<AdminErasureJobView>> {
    let jobs = state
        .export_jobs
        .store
        .jobs_for_subject(
            JobKind::Erase,
            &crate::export_jobs::subject_ref(subject)?,
            1,
        )
        .await
        .map_err(|e| internal(&e))?;
    match jobs.first() {
        Some(job) => Ok(Some(
            admin_view(state, job, Vec::new(), OffsetDateTime::now_utc()).await?,
        )),
        None => Ok(None),
    }
}

async fn admin_view(
    state: &AppState,
    job: &JobSummary,
    steps: Vec<AdminErasureStepView>,
    now: OffsetDateTime,
) -> ApiResult<AdminErasureJobView> {
    let request_id = Uuid::parse_str(&job.external_ref).ok();
    let due_at = match request_id {
        Some(id) => match tankovault_db::repo::gdpr::get_admin(&state.pool, id).await {
            Ok(row) => Some(row.request.due_at),
            Err(tankovault_db::DbError::NotFound) => None,
            Err(error) => return Err(error.into()),
        },
        None => None,
    };
    let status = status(job.record.status);
    Ok(AdminErasureJobView {
        id: job.record.id.as_uuid(),
        status,
        progress: progress(job),
        subject_id: job
            .subject
            .as_ref()
            .and_then(|s| Uuid::parse_str(s.id()).ok()),
        request_id,
        due_at,
        overdue: due_at.is_some_and(|due| due < now) && status != ErasureJobStatus::Completed,
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: (status == ErasureJobStatus::Failed)
            .then(|| job.record.error.clone())
            .flatten(),
        steps,
    })
}

fn step_view(task: TaskProgress) -> AdminErasureStepView {
    let status = match task.status {
        TaskStatus::Queued if task.held => AdminErasureStepStatus::Held,
        TaskStatus::Queued => AdminErasureStepStatus::Queued,
        TaskStatus::Leased => AdminErasureStepStatus::Running,
        TaskStatus::Done => AdminErasureStepStatus::Done,
        TaskStatus::Failed => AdminErasureStepStatus::Failed,
        TaskStatus::Cancelled => AdminErasureStepStatus::Cancelled,
    };
    AdminErasureStepView {
        phase: task.phase.as_str().to_owned(),
        section: task.section.filter(|_| task.phase == TaskPhase::Erase),
        level: task.level,
        status,
        attempts: task.attempts,
        error: task.last_error,
    }
}
