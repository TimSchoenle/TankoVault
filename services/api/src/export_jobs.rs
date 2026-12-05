//! Owns creating, reading and ending background export jobs, and opening what they produced; the
//! `privacy` service runs them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dsr_archive::{AesKeyRing, SealedVolume, volume_file_name};
use dsr_blob::{FsBlobStore, S3BlobStore, S3Settings};
use dsr_core::{
    BlobKey, BlobStore, ByteStream, JobId, JobKind, JobStatus, NewJob, SubjectRef, TaskClass,
};
use dsr_store_pg::{
    ArtifactSummary, CreateOutcome, JobSummary, MintOutcome, PgJobStore, PgStoreConfig,
};
use secrecy::SecretString;
use tankovault_auth::{generate_refresh_token, hash_refresh_token};
use tankovault_config::PrivacyJobsConfig;
use tankovault_contracts::admin::AdminExportJobView;
use tankovault_contracts::me::{
    ExportJobProgress, ExportJobStatus, ExportJobView, ExportVolumeView,
};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::{ARCHIVE_PENDING, ARCHIVE_PREFIX, SINGLETON_CLASS};
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::ApiError;

/// Most jobs one listing returns.
const LIST_LIMIT: u32 = 50;

/// The export job store, and the settings jobs are created and downloaded with.
#[derive(Clone)]
pub struct ExportJobs {
    pub(crate) store: Arc<PgJobStore>,
    pub(crate) max_attempts: u32,
    ticket_ttl: Duration,
    /// How long a subject is told in advance that a restriction will be lifted.
    pub(crate) lift_notice: Duration,
    blobs: BlobSource,
    keys: Arc<AesKeyRing>,
}

/// Where volumes are read from.
#[derive(Clone)]
enum BlobSource {
    /// The `privacy` service's directory, opened per download, so a deployment that never turns
    /// the feature on does not need it mounted.
    Filesystem(Arc<Path>),
    /// The `privacy` service's bucket, through one client.
    S3(Arc<S3BlobStore>),
}

/// One opened volume, about to be sent.
pub(crate) struct Download {
    /// The user it is about, and who the ticket was minted for.
    pub subject: Uuid,
    /// The job it belongs to.
    pub job: Uuid,
    /// Its volume number.
    pub volume: u32,
    /// The name to save it under.
    pub file_name: String,
    /// Size in bytes.
    pub bytes: u64,
    /// Lowercase hex sha256.
    pub sha256: String,
    sealed: SealedVolume,
}

impl ExportJobs {
    /// Wraps `pool`; the `dsr` schema must already be migrated. The blob root is opened per
    /// download, so a deployment that never turns the feature on does not need it mounted.
    ///
    /// # Errors
    /// A ticket lifetime out of range, or a key set without a usable current key.
    pub fn new(pool: PgPool, config: &PrivacyJobsConfig) -> anyhow::Result<Self> {
        config.validate()?;
        let keys = config.kek.keys.iter().map(|(id, key)| (id.as_str(), key));
        let keys = AesKeyRing::from_base64(&config.kek.current, keys).map_err(|error| {
            anyhow::anyhow!(
                "privacy.kek: {error}. Set TANKOVAULT_PRIVACY__KEK__CURRENT to a key id and \
                 TANKOVAULT_PRIVACY__KEK__KEYS__<ID> to its key, the same as the privacy service; \
                 generate one with `openssl rand -base64 32`"
            )
        })?;
        Ok(Self {
            store: Arc::new(PgJobStore::new(pool, PgStoreConfig::default())),
            max_attempts: config.max_attempts,
            ticket_ttl: config.ticket_ttl(),
            lift_notice: config.restriction_lift_notice(),
            blobs: blob_source(config)?,
            keys: Arc::new(keys),
        })
    }

    /// The same settings over `pool`, for a route tree that runs on its own pool.
    #[must_use]
    pub fn on_pool(&self, pool: PgPool) -> Self {
        Self {
            store: Arc::new(PgJobStore::new(pool, PgStoreConfig::default())),
            ..self.clone()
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
        let ids: Vec<JobId> = jobs.iter().map(|j| j.record.id).collect();
        let mut artifacts = self.artifacts(&ids).await?;
        Ok(jobs
            .iter()
            .map(|j| view(j, &artifacts.remove(&j.record.id).unwrap_or_default()))
            .collect())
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
        let Some(job) = job.filter(|j| j.record.kind == JobKind::Export) else {
            return Ok(None);
        };
        let id = job.record.id;
        let artifacts = self.artifacts(&[id]).await?.remove(&id).unwrap_or_default();
        let subject = job.subject.as_ref().and_then(subject_id);
        Ok(Some((subject, view(&job, &artifacts))))
    }

    /// The newest export job started for each of `requests`, by its id.
    ///
    /// # Errors
    /// `ApiError::Internal` when the store fails.
    pub async fn for_requests(
        &self,
        requests: &[Uuid],
    ) -> Result<HashMap<Uuid, AdminExportJobView>, ApiError> {
        let refs: Vec<String> = requests.iter().map(Uuid::to_string).collect();
        let jobs = self
            .store
            .latest_jobs_for_refs(JobKind::Export, &refs)
            .await
            .map_err(|e| internal(&e))?;
        let ids: Vec<JobId> = jobs.iter().map(|j| j.record.id).collect();
        let artifacts = self.artifacts(&ids).await?;
        Ok(jobs
            .iter()
            .filter_map(|job| {
                let request = Uuid::parse_str(&job.external_ref).ok()?;
                let artifacts = artifacts.get(&job.record.id).map_or(&[][..], Vec::as_slice);
                Some((request, admin_view(job, artifacts)))
            })
            .collect())
    }

    /// Mints a ticket for one download of one volume of one of `subject`'s exports. Only its
    /// digest is stored. Returns it with the seconds it can be redeemed for.
    ///
    /// # Errors
    /// `ApiError::NotFound` when the subject has no such export or volume; `ApiError::Conflict`
    /// when the volume is deleted, expired or out of downloads; `ApiError::Internal`.
    pub async fn mint_ticket(
        &self,
        subject: UserId,
        job: Uuid,
        volume: u32,
    ) -> Result<(SecretString, u64), ApiError> {
        let ticket = generate_refresh_token();
        let outcome = self
            .store
            .mint_ticket(
                JobId::from_uuid(job),
                volume,
                &subject_ref(subject)?,
                &hash_refresh_token(&ticket),
                self.ticket_ttl,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|e| internal(&e))?;
        match outcome {
            MintOutcome::Minted => Ok((ticket, self.ticket_ttl.as_secs())),
            MintOutcome::NotFound => Err(ApiError::NotFound),
            MintOutcome::Unavailable => Err(ApiError::Conflict(
                "this volume has expired, was deleted, or has no downloads left".to_owned(),
            )),
        }
    }

    /// Spends `ticket` and counts a download. `None` when it is unknown, spent or expired, or its
    /// volume is no longer available; the four are indistinguishable on purpose.
    ///
    /// # Errors
    /// `ApiError::Internal` when the store fails.
    pub(crate) async fn redeem(&self, ticket: &SecretString) -> Result<Option<Download>, ApiError> {
        let grant = self
            .store
            .redeem_ticket(&hash_refresh_token(ticket), OffsetDateTime::now_utc())
            .await
            .map_err(|e| internal(&e))?;
        Ok(grant.and_then(|grant| {
            Some(Download {
                subject: subject_id(&grant.subject)?,
                job: grant.job.as_uuid(),
                volume: grant.volume,
                file_name: volume_file_name(ARCHIVE_PREFIX, grant.job, grant.volume),
                bytes: grant.bytes,
                sha256: grant.sha256,
                sealed: SealedVolume {
                    artifact: grant.artifact,
                    volume: grant.volume,
                    blob_key: grant.blob_key,
                    wrapped_key: grant.wrapped_key,
                    bytes: grant.bytes,
                },
            })
        }))
    }

    /// The blob store volumes are read from. Opened before a ticket is spent, so a missing mount
    /// does not cost the caller a download.
    ///
    /// # Errors
    /// `ApiError::Internal` when the filesystem root is not there.
    pub(crate) fn blobs(&self) -> Result<Arc<dyn BlobStore>, ApiError> {
        match &self.blobs {
            BlobSource::S3(store) => Ok(Arc::clone(store) as Arc<dyn BlobStore>),
            BlobSource::Filesystem(root) => match FsBlobStore::open_read_only(&**root) {
                Ok(store) => Ok(Arc::new(store)),
                Err(e) => {
                    tracing::error!(
                        error = %e,
                        root = %root.display(),
                        "the export blob root cannot be opened; mount the privacy service's volume"
                    );
                    Err(ApiError::Internal)
                }
            },
        }
    }

    /// The plaintext of `download`. Its first chunk is already authenticated.
    ///
    /// # Errors
    /// `ApiError::Internal` when the volume is missing, altered, or sealed under an unknown key.
    pub(crate) async fn open(
        &self,
        blobs: &dyn BlobStore,
        download: &Download,
    ) -> Result<ByteStream, ApiError> {
        dsr_archive::open_volume(blobs, self.keys.as_ref(), &download.sealed)
            .await
            .map_err(|e| {
                tracing::error!(
                    error = %e,
                    job = %download.job,
                    volume = download.volume,
                    "an export volume could not be opened"
                );
                ApiError::Internal
            })
    }

    /// Plaintext bytes `start..end` of `download`, decrypting only the chunks that cover them.
    /// Its first chunk is already authenticated.
    ///
    /// # Errors
    /// `ApiError::Internal` when the volume is missing, altered, or sealed under an unknown key.
    pub(crate) async fn open_range(
        &self,
        blobs: &dyn BlobStore,
        download: &Download,
        start: u64,
        end: u64,
    ) -> Result<ByteStream, ApiError> {
        dsr_archive::open_volume_range(blobs, self.keys.as_ref(), &download.sealed, start, end)
            .await
            .map_err(|e| {
                tracing::error!(
                    error = %e,
                    job = %download.job,
                    volume = download.volume,
                    "a range of an export volume could not be opened"
                );
                ApiError::Internal
            })
    }

    /// Cancels one of `subject`'s exports while it runs, or deletes its volumes once it has ended.
    /// Returns whether it was still running, with the number of volumes deleted.
    ///
    /// # Errors
    /// `ApiError::NotFound` when the subject has no such export; `ApiError::Internal`.
    pub async fn cancel_or_purge(
        &self,
        subject: UserId,
        job: Uuid,
    ) -> Result<(bool, u64), ApiError> {
        match self.get(job).await? {
            Some((Some(owner), _)) if owner == subject.as_uuid() => {}
            _ => return Err(ApiError::NotFound),
        }
        let (before, purged) = self
            .store
            .cancel_or_purge(
                JobId::from_uuid(job),
                ARCHIVE_PENDING,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|e| internal(&e))?;
        Ok((!before.is_terminal(), purged))
    }

    /// Cancels `subject`'s running exports and makes the finished ones unreadable. Every path that
    /// erases an account on request calls this before, so a failure erases nothing, and
    /// [`Self::end_all_after_erasure`] after, for an export started in between. Registration, which
    /// knows whom it released only afterwards, calls just the latter.
    ///
    /// # Errors
    /// `ApiError::Internal` when the store fails.
    pub async fn end_all(&self, subject: UserId) -> Result<(), ApiError> {
        self.store
            .cancel_or_purge_subject(
                &subject_ref(subject)?,
                ARCHIVE_PENDING,
                OffsetDateTime::now_utc(),
            )
            .await
            .map_err(|e| internal(&e))?;
        Ok(())
    }

    /// [`Self::end_all`] once the account is gone, when there is nothing left to fail. The privacy
    /// service refuses to seal an export for an account that no longer exists, which backs it up.
    pub async fn end_all_after_erasure(&self, subject: UserId) {
        if self.end_all(subject).await.is_err() {
            tracing::error!(
                user_id = %subject.as_uuid(),
                "an erased account's exports could not be ended"
            );
        }
    }

    /// Voids `subject`'s unspent tickets. Every path that ends sessions calls this after it did:
    /// a ticket is a credential of its own, and would outlive the sign-out of whoever minted it.
    ///
    /// Best effort, because the sessions are already gone; a ticket it misses lives for its TTL.
    pub async fn void_tickets(&self, subject: UserId) {
        let voided = match subject_ref(subject) {
            Ok(subject) => self.store.void_tickets(&subject).await,
            Err(_) => return,
        };
        if let Err(error) = voided {
            tracing::error!(
                %error,
                user_id = %subject.as_uuid(),
                "download tickets outlive the sessions they were minted from"
            );
        }
    }

    /// [`Self::void_tickets`] in the transaction that ends the sessions, so both commit together.
    ///
    /// # Errors
    /// The database's error.
    pub(crate) async fn void_tickets_in(
        &self,
        tx: &mut tankovault_db::PgTransaction<'static>,
        subject: UserId,
    ) -> Result<(), tessera_pg::PgStoreError> {
        let subject = SubjectRef::new(subject.as_uuid().to_string())
            .map_err(|_| tessera_pg::PgStoreError::Corrupt("a user id is not a subject ref"))?;
        Ok(PgJobStore::void_tickets_in(&mut **tx, &subject).await?)
    }

    /// Gives back the download [`Self::redeem`] counted for a volume that could not be opened.
    pub(crate) async fn refund(&self, download: &Download) {
        if let Err(error) = self.store.refund_download(download.sealed.artifact).await {
            tracing::error!(%error, job = %download.job, "a failed download could not be refunded");
        }
    }

    async fn artifacts(
        &self,
        jobs: &[JobId],
    ) -> Result<HashMap<JobId, Vec<ArtifactSummary>>, ApiError> {
        self.store.artifacts(jobs).await.map_err(|e| internal(&e))
    }
}

fn subject_id(subject: &SubjectRef) -> Option<Uuid> {
    Uuid::parse_str(subject.as_str()).ok()
}

pub(crate) fn subject_ref(user: UserId) -> Result<SubjectRef, ApiError> {
    SubjectRef::new(user.as_uuid().to_string()).map_err(|e| internal(&e))
}

pub(crate) fn internal(err: &dyn std::fmt::Display) -> ApiError {
    tracing::error!(error = %err, "export job store failed");
    ApiError::Internal
}

/// A job that failed with [`ARCHIVE_PENDING`] waits for the privacy service to resume it, so it
/// reads as `parts_ready`, not as a failure.
fn status(job: &JobSummary) -> ExportJobStatus {
    let record = &job.record;
    let parts_ready =
        record.status == JobStatus::Failed && record.error.as_deref() == Some(ARCHIVE_PENDING);
    match record.status {
        JobStatus::Queued => ExportJobStatus::Queued,
        JobStatus::Running => ExportJobStatus::Running,
        JobStatus::Succeeded => ExportJobStatus::Completed,
        JobStatus::Failed if parts_ready => ExportJobStatus::PartsReady,
        JobStatus::Failed => ExportJobStatus::Failed,
        JobStatus::Cancelled => ExportJobStatus::Cancelled,
    }
}

fn progress(job: &JobSummary) -> ExportJobProgress {
    ExportJobProgress {
        done: job.record.tasks_done,
        total: job.record.tasks_total,
    }
}

fn error(job: &JobSummary) -> Option<String> {
    (status(job) == ExportJobStatus::Failed)
        .then(|| job.record.error.clone())
        .flatten()
}

/// The subject's view of a job.
fn view(job: &JobSummary, artifacts: &[ArtifactSummary]) -> ExportJobView {
    ExportJobView {
        id: job.record.id.as_uuid(),
        status: status(job),
        progress: progress(job),
        as_of: job.as_of,
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: error(job),
        volumes: artifacts
            .iter()
            .map(|artifact| ExportVolumeView {
                number: artifact.volume,
                bytes: artifact.bytes,
                sha256: artifact.sha256.clone(),
                expires_at: artifact.expires_at,
                downloads_remaining: artifact.downloads_left,
                purged: artifact.purged_at.is_some(),
            })
            .collect(),
    }
}

/// The operator's view of a job.
fn admin_view(job: &JobSummary, artifacts: &[ArtifactSummary]) -> AdminExportJobView {
    AdminExportJobView {
        id: job.record.id.as_uuid(),
        status: status(job),
        progress: progress(job),
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: error(job),
        delivered_at: job.delivered_at,
        first_download_at: artifacts.iter().filter_map(|a| a.first_download_at).min(),
    }
}

/// The volume store `config.blob` selects. The S3 client is built once and makes no request
/// until the first download.
fn blob_source(config: &PrivacyJobsConfig) -> anyhow::Result<BlobSource> {
    use tankovault_config::BlobBackend;

    let blob = &config.blob;
    if blob.backend == BlobBackend::Filesystem {
        return Ok(BlobSource::Filesystem(Path::new(&config.blob_root).into()));
    }
    let mut settings = S3Settings::new(
        blob.region.clone(),
        blob.bucket.clone(),
        blob.access_key_id.clone(),
        blob.secret_access_key.clone(),
    )
    .with_path_style(blob.path_style);
    if let Some(endpoint) = blob.endpoint.as_deref().filter(|e| !e.trim().is_empty()) {
        settings = settings.with_endpoint(endpoint.trim());
    }
    if let Some(prefix) = blob.prefix.as_deref().filter(|p| !p.is_empty()) {
        let prefix = BlobKey::new(prefix.trim_matches('/'))
            .map_err(|e| anyhow::anyhow!("privacy.blob.prefix: {e}"))?;
        settings = settings.with_prefix(prefix);
    }
    Ok(BlobSource::S3(Arc::new(S3BlobStore::new(&settings)?)))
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
            delivered_at: None,
        }
    }

    /// A job an earlier release left failed with [`ARCHIVE_PENDING`] is resumed, so a client must
    /// see it as done-so-far, not as an error.
    #[test]
    fn archive_pending_reads_as_parts_ready_without_an_error() {
        let v = view(&summary(JobStatus::Failed, Some(ARCHIVE_PENDING)), &[]);
        assert_eq!(v.status, ExportJobStatus::PartsReady);
        assert_eq!(v.error, None);
    }

    #[test]
    fn any_other_failure_stays_a_failure_with_its_error() {
        let failed = summary(JobStatus::Failed, Some("section sessions: database error"));
        let v = view(&failed, &[]);
        assert_eq!(v.status, ExportJobStatus::Failed);
        assert_eq!(v.error.as_deref(), Some("section sessions: database error"));
        assert_eq!(v.progress, ExportJobProgress { done: 3, total: 4 });
    }
}
