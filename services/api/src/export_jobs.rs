//! Owns creating and reading background export jobs; the `privacy` service runs them.

use std::sync::Arc;

use dsr_core::{JobId, JobKind, JobStatus, NewJob, SubjectRef, TaskClass};
use dsr_store_pg::{CreateOutcome, JobSummary, PgJobStore, PgStoreConfig};
use tankovault_contracts::me::{ExportJobProgress, ExportJobStatus, ExportJobView};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::{ARCHIVE_PENDING, SINGLETON_CLASS};
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::ApiError;

/// Most jobs one listing returns.
const LIST_LIMIT: u32 = 50;

/// The export job store and the settings new jobs are created with.
#[derive(Clone)]
pub struct ExportJobs {
    store: Arc<PgJobStore>,
    max_attempts: u32,
}

impl ExportJobs {
    /// Wraps `pool`; the `dsr` schema must already be migrated.
    #[must_use]
    pub fn new(pool: PgPool, config: &tankovault_config::PrivacyJobsConfig) -> Self {
        Self {
            store: Arc::new(PgJobStore::new(pool, PgStoreConfig::default())),
            max_attempts: config.max_attempts,
        }
    }

    /// The same settings over `pool`, for a route tree that runs on its own pool.
    #[must_use]
    pub fn on_pool(&self, pool: PgPool) -> Self {
        Self {
            store: Arc::new(PgJobStore::new(pool, PgStoreConfig::default())),
            max_attempts: self.max_attempts,
        }
    }

    /// Starts an export of `subject`'s data, unless one is already queued or running.
    ///
    /// # Errors
    /// `ApiError::Conflict` when the subject has an active export job; `ApiError::Internal` when
    /// the store fails.
    pub async fn start(
        &self,
        subject: UserId,
        external_ref: String,
        deadline: Option<OffsetDateTime>,
    ) -> Result<ExportJobView, ApiError> {
        let now = OffsetDateTime::now_utc();
        let job = NewJob {
            id: JobId::new(),
            kind: JobKind::Export,
            subject: Some(subject_ref(subject)?),
            external_ref,
            priority: 0,
            deadline,
            as_of: now,
            options: serde_json::json!({}),
            max_attempts: self.max_attempts,
            singleton_class: TaskClass::new(SINGLETON_CLASS).map_err(|e| internal(&e))?,
        };
        let id = job.id;
        match self
            .store
            .create_job_unless_active(job, now)
            .await
            .map_err(|e| internal(&e))?
        {
            CreateOutcome::Created => {}
            CreateOutcome::Active(_) => {
                return Err(ApiError::Conflict(
                    "an export job for this account is already queued or running".to_owned(),
                ));
            }
        }
        self.get(id.as_uuid())
            .await?
            .map(|(_, view)| view)
            .ok_or(ApiError::Internal)
    }

    /// `subject`'s export jobs, newest first.
    ///
    /// # Errors
    /// `ApiError::Internal` when the store fails.
    pub async fn list(&self, subject: UserId) -> Result<Vec<ExportJobView>, ApiError> {
        let jobs = self
            .store
            .jobs_for_subject(JobKind::Export, &subject_ref(subject)?, LIST_LIMIT)
            .await
            .map_err(|e| internal(&e))?;
        Ok(jobs.iter().map(view).collect())
    }

    /// One export job and the user it is about, or `None` when no export job has that id.
    ///
    /// # Errors
    /// `ApiError::Internal` when the store fails.
    pub async fn get(&self, id: Uuid) -> Result<Option<(Option<Uuid>, ExportJobView)>, ApiError> {
        let job = self
            .store
            .job_summary(JobId::from_uuid(id))
            .await
            .map_err(|e| internal(&e))?;
        Ok(job.filter(|j| j.record.kind == JobKind::Export).map(|j| {
            let subject = j
                .subject
                .as_ref()
                .and_then(|s| Uuid::parse_str(s.as_str()).ok());
            (subject, view(&j))
        }))
    }
}

fn subject_ref(user: UserId) -> Result<SubjectRef, ApiError> {
    SubjectRef::new(user.as_uuid().to_string()).map_err(|e| internal(&e))
}

fn internal(err: &dyn std::fmt::Display) -> ApiError {
    tracing::error!(error = %err, "export job store failed");
    ApiError::Internal
}

/// The client's view of a job. A job that failed with [`ARCHIVE_PENDING`] finished everything
/// this release builds, so it reads as `parts_ready`, not as a failure.
fn view(job: &JobSummary) -> ExportJobView {
    let record = &job.record;
    let parts_ready =
        record.status == JobStatus::Failed && record.error.as_deref() == Some(ARCHIVE_PENDING);
    let status = match record.status {
        JobStatus::Queued => ExportJobStatus::Queued,
        JobStatus::Running => ExportJobStatus::Running,
        JobStatus::Succeeded => ExportJobStatus::Completed,
        JobStatus::Failed if parts_ready => ExportJobStatus::PartsReady,
        JobStatus::Failed => ExportJobStatus::Failed,
        JobStatus::Cancelled => ExportJobStatus::Cancelled,
    };
    ExportJobView {
        id: record.id.as_uuid(),
        status,
        progress: ExportJobProgress {
            done: record.tasks_done,
            total: record.tasks_total,
        },
        as_of: job.as_of,
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: if status == ExportJobStatus::Failed {
            record.error.clone()
        } else {
            None
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsr_core::JobRecord;

    fn summary(status: JobStatus, error: Option<&str>) -> JobSummary {
        JobSummary {
            record: JobRecord {
                id: JobId::new(),
                kind: JobKind::Export,
                status,
                error: error.map(str::to_owned),
                tasks_total: 4,
                tasks_done: 3,
            },
            subject: None,
            external_ref: String::new(),
            as_of: OffsetDateTime::UNIX_EPOCH,
            created_at: OffsetDateTime::UNIX_EPOCH,
            finished_at: None,
        }
    }

    /// The archive step is not built yet, so a job whose parts are all verified ends failed
    /// with [`ARCHIVE_PENDING`]; a client must see that as done-so-far, not as an error.
    #[test]
    fn archive_pending_reads_as_parts_ready_without_an_error() {
        let v = view(&summary(JobStatus::Failed, Some(ARCHIVE_PENDING)));
        assert_eq!(v.status, ExportJobStatus::PartsReady);
        assert_eq!(v.error, None);
    }

    #[test]
    fn any_other_failure_stays_a_failure_with_its_error() {
        let v = view(&summary(
            JobStatus::Failed,
            Some("section sessions: database error"),
        ));
        assert_eq!(v.status, ExportJobStatus::Failed);
        assert_eq!(v.error.as_deref(), Some("section sessions: database error"));
        assert_eq!(v.progress, ExportJobProgress { done: 3, total: 4 });
    }
}
