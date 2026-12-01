//! Owns the host side of an erasure job: the erasers for data held outside Postgres, and the
//! finalise that commits the last writes with the job's success.

use std::sync::Arc;

use async_trait::async_trait;
use dsr_core::{
    BlobKey, BlobStore, ClaimedTask, Clock, JobKind, JobStore, Partition, SectionEraser,
    SectionError, Settle, StoreTx, SubjectRef,
};
use dsr_runtime::Finalizer;
use dsr_store_pg::PgJobStore;
use secrecy::SecretSlice;
use serde_json::json;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure::{self, EraseOptions, FinalizeRefusal};
use tankovault_db::repo::privacy::sections::{self, JOB_BLOBS, LINKED_ACCOUNTS, REDIS_STATE};
use tankovault_domain::UserId;
use tankovault_service::audit::{AuditEvent, AuditSink};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ledger::BlobLedger;

/// A step of the finalise, in order. A test names one to fail after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalizeStep {
    /// Locked the account and re-checked the guards.
    Lock,
    /// Resolved the linked request and closed the subject's other open ones.
    Requests,
    /// Inserted the ledger row.
    Ledger,
    /// Forgot the subject in the job store.
    Forget,
    /// Marked the task done and the job succeeded.
    Complete,
    /// Deleted the account.
    Delete,
}

/// The finalise of an erasure, in one transaction.
///
/// It re-checks the guards, resolves the subject's requests, records the ledger entry, forgets
/// the subject, completes the job and deletes the account. All of it commits, or none of it does.
pub struct EraseFinalizer {
    /// What the ledger digests account ids under.
    pub ledger_key: Arc<SecretSlice<u8>>,
    /// The blob-store copy of the ledger, appended after commit.
    pub ledger: BlobLedger,
    /// Where `privacy.erasure.finalized` is recorded.
    pub audit: Arc<dyn AuditSink>,
    /// Dates the ledger entry.
    pub clock: Arc<dyn Clock>,
    /// Fails the finalise right after this step, rolling it back. For tests only; `None` in
    /// every production build.
    pub fail_after: Option<FinalizeStep>,
}

impl EraseFinalizer {
    fn check(&self, step: FinalizeStep) -> Result<(), SectionError> {
        if self.fail_after == Some(step) {
            return Err(SectionError::transient(format!(
                "injected failure after {step:?}"
            )));
        }
        Ok(())
    }
}

#[async_trait]
impl Finalizer for EraseFinalizer {
    async fn finalize(
        &self,
        task: &ClaimedTask,
        store: &dyn JobStore,
        tx: &mut dyn StoreTx,
    ) -> Result<(), SectionError> {
        let subject_ref = subject_ref_of(task)?;
        let user = user_of(&subject_ref)?;
        let options: EraseOptions = serde_json::from_value(task.options.clone())
            .map_err(|_| SectionError::permanent("the erasure's options do not parse"))?;
        let now = self.clock.now();

        let pg = pg_tx(tx)?;
        let refused = erasure::lock_for_finalize(&mut *pg, user, &options)
            .await
            .map_err(|e| db_failure(&e))?;
        match refused {
            None => {}
            Some(FinalizeRefusal::SuperUser) => {
                return Err(SectionError::permanent(
                    "the subject is the deployment's super user",
                ));
            }
            Some(FinalizeRefusal::LastAdministrator) => {
                return Err(SectionError::permanent(
                    "the subject is the last active administrator; grant that permission to \
                     another account and retry the job",
                ));
            }
        }
        self.check(FinalizeStep::Lock)?;

        let operator = options.actor.map(UserId::from_uuid);
        erasure::resolve_requests(&mut *pg, user, options.request, operator)
            .await
            .map_err(|e| db_failure(&e))?;
        self.check(FinalizeStep::Requests)?;

        let digest = tankovault_auth::ledger::subject_digest(&self.ledger_key, user.as_uuid());
        erasure::insert_ledger(&mut **pg, &digest, now)
            .await
            .map_err(|e| db_failure(&e))?;
        self.check(FinalizeStep::Ledger)?;

        store
            .forget_subject(tx, &subject_ref)
            .await
            .map_err(|e| store_failure(&e))?;
        self.check(FinalizeStep::Forget)?;

        match store
            .complete_finalize(tx, task.id, task.lease, now)
            .await
            .map_err(|e| store_failure(&e))?
        {
            Settle::Applied => {}
            Settle::LeaseLost => return Err(SectionError::transient("the lease was lost")),
        }
        self.check(FinalizeStep::Complete)?;

        let pg = pg_tx(tx)?;
        erasure::delete_account(&mut *pg, user)
            .await
            .map_err(|e| db_failure(&e))?;
        self.check(FinalizeStep::Delete)
    }

    async fn finalized(&self, task: &ClaimedTask) {
        // The subject reference is still on the claim, which is in memory only.
        if let Some(user) = task
            .subject
            .as_ref()
            .and_then(|s| Uuid::parse_str(s.as_str()).ok())
        {
            let digest = tankovault_auth::ledger::subject_digest(&self.ledger_key, user);
            if let Err(error) = self.ledger.append(&digest, self.clock.now()).await {
                tracing::warn!(%error, job = %task.job_id, "erasure ledger append failed; the reconciler will copy it");
            }
        }
        self.audit
            .record(AuditEvent::new("privacy.erasure.finalized").target(task.job_id.to_string()))
            .await;
        tracing::info!(job = %task.job_id, "erasure finalised");
    }
}

/// Linked tracker accounts: the stored tokens and the account rows.
///
/// `AniList` documents no endpoint that revokes an access token (they are valid for a year and
/// have no refresh token), so nothing is called there; the tokens are deleted here and the
/// section's description tells the subject to revoke the app at `AniList`.
pub struct LinkedAccountsEraser {
    inner: Arc<dyn SectionEraser>,
}

impl LinkedAccountsEraser {
    /// The eraser over `pool`, in batches of `settings`.
    ///
    /// # Errors
    /// The section is missing from the registry, which is a bug in `tankovault-db`.
    pub fn new(pool: &PgPool, settings: sections::EraseSettings) -> anyhow::Result<Self> {
        let inner = sections::table_eraser(pool, settings, LINKED_ACCOUNTS)
            .ok_or_else(|| anyhow::anyhow!("the {LINKED_ACCOUNTS} section is not registered"))?;
        Ok(Self { inner })
    }
}

#[async_trait]
impl SectionEraser for LinkedAccountsEraser {
    fn name(&self) -> &str {
        LINKED_ACCOUNTS
    }

    fn after(&self) -> &[&str] {
        sections::erase_after(LINKED_ACCOUNTS)
    }

    async fn erase(&self, subject: &SubjectRef, batch: &Partition) -> Result<u64, SectionError> {
        self.inner.erase(subject, batch).await
    }

    async fn verify_erased(&self, subject: &SubjectRef) -> Result<bool, SectionError> {
        self.inner.verify_erased(subject).await
    }
}

/// The subject's keys in Redis: rate-limit buckets and stream tickets the freeze could not delete.
///
/// Without a Redis configured there is nothing to delete: every replica then keeps these in its
/// own memory, where they expire within minutes.
pub struct RedisEraser {
    client: Option<fred::clients::Client>,
}

impl RedisEraser {
    /// The eraser over `client`, or a no-op without one.
    #[must_use]
    pub fn new(client: Option<fred::clients::Client>) -> Self {
        Self { client }
    }
}

#[async_trait]
impl SectionEraser for RedisEraser {
    fn name(&self) -> &str {
        REDIS_STATE
    }

    async fn erase(&self, subject: &SubjectRef, _batch: &Partition) -> Result<u64, SectionError> {
        let Some(client) = &self.client else {
            return Ok(0);
        };
        tankovault_service::redis::delete_user_keys(client, subject.as_str())
            .await
            .map_err(|e| redis_failure(&e))
    }

    async fn verify_erased(&self, subject: &SubjectRef) -> Result<bool, SectionError> {
        let Some(client) = &self.client else {
            return Ok(true);
        };
        tankovault_service::redis::user_keys(client, subject.as_str())
            .await
            .map(|keys| keys.is_empty())
            .map_err(|e| redis_failure(&e))
    }
}

/// Most of the subject's export jobs one pass looks at.
const EXPORT_JOBS: u32 = 1_000;

/// Whatever is left in the blob store under the subject's export jobs.
pub struct JobBlobsEraser {
    store: Arc<PgJobStore>,
    blobs: Arc<dyn BlobStore>,
    clock: Arc<dyn Clock>,
}

impl JobBlobsEraser {
    /// The eraser over `store`'s jobs and `blobs`.
    #[must_use]
    pub fn new(store: Arc<PgJobStore>, blobs: Arc<dyn BlobStore>, clock: Arc<dyn Clock>) -> Self {
        Self {
            store,
            blobs,
            clock,
        }
    }

    async fn prefixes(&self, subject: &SubjectRef) -> Result<Vec<BlobKey>, SectionError> {
        let jobs = self
            .store
            .jobs_for_subject(JobKind::Export, subject, EXPORT_JOBS)
            .await
            .map_err(|e| store_failure(&e))?;
        jobs.iter()
            .map(|job| {
                BlobKey::new(format!("jobs/{}", job.record.id))
                    .map_err(|e| SectionError::permanent(e.to_string()))
            })
            .collect()
    }
}

#[async_trait]
impl SectionEraser for JobBlobsEraser {
    fn name(&self) -> &str {
        JOB_BLOBS
    }

    async fn erase(&self, subject: &SubjectRef, _batch: &Partition) -> Result<u64, SectionError> {
        // Idempotent: cancels and purges whatever the plan's pass left, then deletes the files.
        self.store
            .end_subject_exports(subject, self.clock.now())
            .await
            .map_err(|e| store_failure(&e))?;
        let mut deleted = 0;
        for prefix in self.prefixes(subject).await? {
            deleted += self
                .blobs
                .delete_prefix(&prefix)
                .await
                .map_err(|e| blob_failure(&e))?;
        }
        Ok(deleted)
    }

    async fn verify_erased(&self, subject: &SubjectRef) -> Result<bool, SectionError> {
        use futures::StreamExt as _;

        let far = OffsetDateTime::now_utc() + time::Duration::days(1);
        for prefix in self.prefixes(subject).await? {
            let mut keys = self
                .blobs
                .list_before(&prefix, far)
                .await
                .map_err(|e| blob_failure(&e))?;
            if keys.next().await.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn pg_tx(
    tx: &mut dyn StoreTx,
) -> Result<&mut sqlx::Transaction<'static, sqlx::Postgres>, SectionError> {
    dsr_store_pg::transaction(tx)
        .ok_or_else(|| SectionError::permanent("the finalise transaction is not Postgres"))
}

fn subject_ref_of(task: &ClaimedTask) -> Result<SubjectRef, SectionError> {
    task.subject
        .clone()
        .ok_or_else(|| SectionError::permanent("the erasure has no subject"))
}

fn user_of(subject: &SubjectRef) -> Result<UserId, SectionError> {
    Uuid::parse_str(subject.as_str())
        .map(UserId::from_uuid)
        .map_err(|_| SectionError::permanent("the erasure's subject is not a user id"))
}

/// The detail goes to the log, not to the job: a job's error is shown to operators.
fn db_failure(err: &tankovault_db::DbError) -> SectionError {
    tracing::warn!(error = %err, "erasure finalise query failed");
    SectionError::transient("the database failed")
}

fn store_failure(err: &dsr_core::StoreError) -> SectionError {
    tracing::warn!(error = %err, "erasure job store call failed");
    SectionError::transient("the job store failed")
}

fn redis_failure(err: &fred::error::Error) -> SectionError {
    tracing::warn!(error = %err, "erasure redis call failed");
    SectionError::transient("redis failed")
}

fn blob_failure(err: &dsr_core::BlobError) -> SectionError {
    tracing::warn!(error = %err, "erasure blob call failed");
    SectionError::transient("the blob store failed")
}

/// Detail for a failed-erasure audit record: the job's error, which never holds subject data.
pub(crate) fn failure_detail(error: Option<&str>) -> serde_json::Value {
    json!({ "error": error })
}
