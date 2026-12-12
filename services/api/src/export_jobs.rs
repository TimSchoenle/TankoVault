//! Owns creating, reading and ending background export jobs, and the tabula-axum API a subject
//! follows and downloads its own through; the `privacy` service runs them.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tabula_archive::{ArchiveConfig, Delivery, ReloadingKeyRing};
use tabula_axum::{RequestApi, RequestPolicy, Stores};
use tabula_blob::{Access, Backend, BlobStoreSettings};
use tabula_core::{
    BlobError, BlobKey, BlobMeta, BlobStore, BlobStores, ByteStream, Clock, CreateOutcome, JobId,
    JobKind, JobRecord, JobStatus, JobStore, KeyProvider, KeyStream, NewJob, SubjectRef, TaskClass,
    TenantId, TicketHasher, TicketScheme, TicketStore,
};
use tabula_store_pg::{ArtifactSummary, JobSummary, PgJobStore, PgStoreConfig};
use tankovault_config::PrivacyConfig;
use tankovault_contracts::admin::AdminExportJobView;
use tankovault_contracts::me::{
    ExportJobProgress, ExportJobStatus, ExportJobView, ExportVolumeView,
};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::SINGLETON_CLASS;
use tankovault_domain::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::ApiError;

/// How often a mounted key ring is checked for a rotation.
const KEY_WATCH: Duration = Duration::from_secs(30);

/// The export job store, the settings jobs are created with, and the subject's API over them.
#[derive(Clone)]
pub struct ExportJobs {
    pub(crate) store: Arc<PgJobStore>,
    store_config: PgStoreConfig,
    pub(crate) max_attempts: u32,
    /// How long a subject is told in advance that a restriction will be lifted.
    pub(crate) lift_notice: Duration,
    /// The subject's requests and downloads, without the host's hooks: see
    /// [`crate::privacy_requests`].
    pub(crate) requests: RequestApi,
    /// The filesystem root downloads open, checked before a ticket is spent; `None` for a bucket.
    root: Option<Arc<OpenedPerCall>>,
}

struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

impl ExportJobs {
    /// Wraps `pool`; the `tabula` schema must already be migrated. A filesystem blob root is
    /// opened per download, so a deployment that never turns the feature on does not need it
    /// mounted. A key ring from a directory is watched for rotations on the current runtime until
    /// `shutdown`, so a replaced API generation stops polling it.
    ///
    /// # Errors
    /// An invalid `privacy` setting, a key ring that does not load, or a ticket key that is not
    /// standard base64 of at least 32 bytes.
    pub fn new(
        pool: PgPool,
        config: &PrivacyConfig,
        shutdown: &tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<Self> {
        config.validate_api()?;
        config.store.validate()?;
        let (keys, watched): (Arc<dyn KeyProvider>, _) = match config.keys.dir()? {
            Some(dir) => {
                let ring = Arc::new(ReloadingKeyRing::open(dir)?);
                (Arc::clone(&ring) as Arc<dyn KeyProvider>, Some(ring))
            }
            None => (
                Arc::new(config.keys.load().map_err(|error| {
                    anyhow::anyhow!(
                        "privacy.keys: {error}. Mount the key ring at privacy.keys.dir, the same \
                         as the privacy service's"
                    )
                })?),
                None,
            ),
        };
        // The ledger key's rules: standard base64, at least 32 bytes, no placeholder.
        let ticket_key = tankovault_auth::ledger::decode_ledger_key(&config.ticket_key)
            .map_err(|e| anyhow::anyhow!("privacy.ticket_key: {e}"))?;
        let scheme = TicketScheme::hmac(ticket_key)
            .map_err(|e| anyhow::anyhow!("privacy.ticket_key: {e}"))?;
        let store = Arc::new(PgJobStore::new(pool, config.store.clone()));
        let (volumes, root) = blob_store(&config.blob)?;
        let blobs = BlobStores::single(volumes);
        // Delivery reads the prefix (download file names) and the format, never the sizes:
        // those are the privacy service's to check, so they cannot keep the API from starting.
        let archive = ArchiveConfig::new(&config.archive.prefix, u64::MAX, 1)
            .map_err(|e| anyhow::anyhow!("privacy.archive: {e}"))?
            .with_format(config.archive.format);
        let delivery = Delivery::new(config.delivery.channel(), &archive, &blobs)
            .map_err(|e| anyhow::anyhow!("privacy.delivery: {e}"))?;
        let mut policy =
            RequestPolicy::new(TaskClass::new(SINGLETON_CLASS).map_err(anyhow::Error::msg)?);
        policy.max_attempts = config.host.max_attempts;
        policy.ticket_ttl = config.host.ticket_ttl();
        // A self-service export is not an access request: the deadline belongs to the operator's
        // export for a filed request, which carries one of its own.
        policy.statutory_deadline = false;
        let requests = RequestApi::new(
            Stores {
                jobs: Arc::clone(&store) as Arc<dyn JobStore>,
                tickets: Arc::clone(&store) as Arc<dyn TicketStore>,
                blobs: Arc::new(blobs),
                keys,
            },
            TicketHasher::new(scheme, None),
            delivery,
            crate::privacy_requests::authenticate(),
            Arc::new(WallClock),
            policy,
        )
        .map_err(|e| anyhow::anyhow!("privacy.host: {e}"))?;
        // Started only once nothing above can fail, so a refused construction leaves no watcher.
        if let Some(ring) = watched {
            tokio::spawn(ring.watch(KEY_WATCH, shutdown.clone().cancelled_owned()));
        }
        Ok(Self {
            store,
            store_config: config.store.clone(),
            max_attempts: config.host.max_attempts,
            lift_notice: config.host.restriction_lift_notice(),
            requests,
            root,
        })
    }

    /// Whether a download could open its volume now. tabula spends the ticket before it opens
    /// the volume and refunds only the allowance, so an unmounted root is refused before that.
    pub(crate) fn volumes_reachable(&self) -> bool {
        self.root.as_ref().is_none_or(|root| root.open().is_ok())
    }

    /// The same settings over `pool`, for a route tree that runs on its own pool.
    #[must_use]
    pub fn on_pool(&self, pool: PgPool) -> Self {
        Self {
            store: Arc::new(PgJobStore::new(pool, self.store_config.clone())),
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
        let mut job = NewJob::new(
            JobKind::Export,
            Some(subject_ref(subject)?),
            external_ref,
            now,
            TaskClass::new(SINGLETON_CLASS).map_err(|e| internal(&e))?,
        );
        job.deadline = deadline;
        job.max_attempts = self.max_attempts;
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
            .latest_jobs_for_refs(&TenantId::default(), JobKind::Export, &refs)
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
                NOT_RESUMABLE,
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
            Ok(subject) => TicketStore::void_tickets(self.store.as_ref(), &subject).await,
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

    async fn artifacts(
        &self,
        jobs: &[JobId],
    ) -> Result<HashMap<JobId, Vec<ArtifactSummary>>, ApiError> {
        self.store.artifacts(jobs).await.map_err(|e| internal(&e))
    }
}

fn subject_id(subject: &SubjectRef) -> Option<Uuid> {
    Uuid::parse_str(subject.id()).ok()
}

pub(crate) fn subject_ref(user: UserId) -> Result<SubjectRef, ApiError> {
    SubjectRef::new(user.as_uuid().to_string()).map_err(|e| internal(&e))
}

/// The failure message tabula's cancel treats as "waiting to be resumed". The host never resumes
/// an assembly, and no job fails with an empty message, so nothing matches it.
const NOT_RESUMABLE: &str = "";

pub(crate) fn internal(err: &dyn std::fmt::Display) -> ApiError {
    tracing::error!(error = %err, "export job store failed");
    ApiError::Internal
}

fn status(record: &JobRecord) -> ExportJobStatus {
    match record.status {
        JobStatus::Queued => ExportJobStatus::Queued,
        JobStatus::Running => ExportJobStatus::Running,
        JobStatus::Succeeded => ExportJobStatus::Completed,
        JobStatus::Failed => ExportJobStatus::Failed,
        JobStatus::Cancelled => ExportJobStatus::Cancelled,
    }
}

fn progress(record: &JobRecord) -> ExportJobProgress {
    ExportJobProgress {
        done: record.tasks_done,
        total: record.tasks_total,
    }
}

fn error(record: &JobRecord) -> Option<String> {
    (status(record) == ExportJobStatus::Failed)
        .then(|| record.error.clone())
        .flatten()
}

/// The subject's view of a job.
fn view(job: &JobSummary, artifacts: &[ArtifactSummary]) -> ExportJobView {
    ExportJobView {
        id: job.record.id.as_uuid(),
        status: status(&job.record),
        progress: progress(&job.record),
        as_of: job.as_of,
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: error(&job.record),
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
        status: status(&job.record),
        progress: progress(&job.record),
        created_at: job.created_at,
        finished_at: job.finished_at,
        error: error(&job.record),
        delivered_at: job.delivered_at,
        first_download_at: artifacts.iter().filter_map(|a| a.first_download_at).min(),
    }
}

/// The volume store, and the filesystem root again so downloads can check it first.
type Volumes = (Arc<dyn BlobStore>, Option<Arc<OpenedPerCall>>);

/// The volume store `blob` names, fanned out as the privacy service writes when `fanout` is on.
/// A bucket's client is built once and makes no request until the first download.
fn blob_store(blob: &BlobStoreSettings) -> anyhow::Result<Volumes> {
    blob.validate()
        .map_err(|e| anyhow::anyhow!("privacy.blob: {e}"))?;
    if blob.backend == Backend::Filesystem {
        let root = Arc::new(OpenedPerCall(blob.clone()));
        return Ok((Arc::clone(&root) as Arc<dyn BlobStore>, Some(root)));
    }
    let store = blob
        .open(Access::ReadOnly)
        .map_err(|e| anyhow::anyhow!("privacy.blob: {e}"))?;
    Ok((store, None))
}

/// The `privacy` service's directory, opened read-only on every call, so a deployment that never
/// turns exports on does not need it mounted.
struct OpenedPerCall(BlobStoreSettings);

impl OpenedPerCall {
    fn open(&self) -> Result<Arc<dyn BlobStore>, BlobError> {
        self.0.open(Access::ReadOnly).map_err(|e| {
            tracing::error!(
                error = %e,
                "the export blob root cannot be opened; mount the privacy service's volume"
            );
            BlobError::Backend(Box::new(e))
        })
    }
}

#[async_trait]
impl BlobStore for OpenedPerCall {
    async fn put_stream(&self, key: &BlobKey, body: ByteStream) -> Result<BlobMeta, BlobError> {
        self.open()?.put_stream(key, body).await
    }

    async fn get_stream(&self, key: &BlobKey) -> Result<ByteStream, BlobError> {
        self.open()?.get_stream(key).await
    }

    async fn get_range(
        &self,
        key: &BlobKey,
        start: u64,
        end: u64,
    ) -> Result<ByteStream, BlobError> {
        self.open()?.get_range(key, start, end).await
    }

    async fn head(&self, key: &BlobKey) -> Result<Option<BlobMeta>, BlobError> {
        self.open()?.head(key).await
    }

    async fn delete(&self, key: &BlobKey) -> Result<(), BlobError> {
        self.open()?.delete(key).await
    }

    async fn list_before(
        &self,
        prefix: &BlobKey,
        cutoff: OffsetDateTime,
    ) -> Result<KeyStream, BlobError> {
        self.open()?.list_before(prefix, cutoff).await
    }

    async fn delete_prefix(&self, prefix: &BlobKey) -> Result<u64, BlobError> {
        self.open()?.delete_prefix(prefix).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(status: JobStatus, error: Option<&str>) -> JobRecord {
        JobRecord {
            id: JobId::new(),
            kind: JobKind::Export,
            subject: None,
            status,
            error: error.map(str::to_owned),
            tasks_total: 4,
            tasks_done: 3,
            deadline: None,
            extension: None,
        }
    }

    #[test]
    fn any_other_failure_stays_a_failure_with_its_error() {
        let failed = record(JobStatus::Failed, Some("section sessions: database error"));
        assert_eq!(status(&failed), ExportJobStatus::Failed);
        assert_eq!(
            error(&failed).as_deref(),
            Some("section sessions: database error")
        );
        assert_eq!(progress(&failed), ExportJobProgress { done: 3, total: 4 });
    }
}
