//! Owns the host's assemble and deliver hooks. Neither is built yet, so both fail permanently.

use async_trait::async_trait;
use dsr_core::{BlobStore, ClaimedTask, PartRecord, SectionError};
use dsr_runtime::Finisher;
use tankovault_db::repo::privacy::sections::ARCHIVE_PENDING;

/// Message a deliver task fails with until delivery exists.
pub const DELIVERY_PENDING: &str =
    "delivery is phase 3: no archive is built yet, so nothing can be delivered";

/// The finisher for an export whose archive packaging is not built yet.
///
/// Assemble fails permanently with exactly [`ARCHIVE_PENDING`], which ends the job `failed` with
/// that message once every part is extracted; the API reads that exact error as "parts ready". A
/// different message, or a transient failure that retries, would make it report a real failure.
#[derive(Clone, Copy, Debug, Default)]
pub struct PendingArchive;

#[async_trait]
impl Finisher for PendingArchive {
    async fn assemble(
        &self,
        _task: &ClaimedTask,
        _parts: &[PartRecord],
        _blobs: &dyn BlobStore,
    ) -> Result<(), SectionError> {
        Err(SectionError::permanent(ARCHIVE_PENDING))
    }

    async fn deliver(&self, _task: &ClaimedTask) -> Result<(), SectionError> {
        Err(SectionError::permanent(DELIVERY_PENDING))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsr_core::{
        BlobError, BlobKey, BlobMeta, ByteStream, JobId, JobKind, LeaseId, SectionErrorKind,
        TaskClass, TaskId, TaskPhase,
    };

    /// Refuses every call: the finisher must not touch the parts while packaging is unbuilt.
    struct NoBlobs;

    #[async_trait]
    impl BlobStore for NoBlobs {
        async fn put_stream(&self, _: &BlobKey, _: ByteStream) -> Result<BlobMeta, BlobError> {
            unreachable!("the pending finisher writes no blob")
        }
        async fn get_stream(&self, _: &BlobKey) -> Result<ByteStream, BlobError> {
            unreachable!("the pending finisher reads no blob")
        }
        async fn head(&self, _: &BlobKey) -> Result<Option<BlobMeta>, BlobError> {
            unreachable!("the pending finisher reads no blob")
        }
        async fn delete(&self, _: &BlobKey) -> Result<(), BlobError> {
            unreachable!("the pending finisher deletes no blob")
        }
        async fn delete_prefix(&self, _: &BlobKey) -> Result<u64, BlobError> {
            unreachable!("the pending finisher deletes no blob")
        }
    }

    fn task(phase: TaskPhase) -> ClaimedTask {
        ClaimedTask {
            id: TaskId::new(),
            lease: LeaseId::new(),
            job_id: JobId::new(),
            kind: JobKind::Export,
            phase,
            class: TaskClass::new(tankovault_db::repo::privacy::sections::SINGLETON_CLASS)
                .expect("the singleton class is a valid class name"),
            section: None,
            partition: None,
            seq: 0,
            attempts: 1,
            subject: None,
            as_of: time::OffsetDateTime::UNIX_EPOCH,
            options: serde_json::Value::Null,
        }
    }

    /// The API maps a job failed with exactly `ARCHIVE_PENDING` to "parts ready". A transient
    /// failure would retry until attempts run out, and any other text would surface as a real
    /// failure, so both the kind and the exact message are pinned.
    #[tokio::test]
    async fn assemble_fails_permanently_with_exactly_archive_pending() {
        let parts = [PartRecord {
            blob_key: "jobs/x/sections/s/part".to_owned(),
            sha256: "0".repeat(64),
            rows: 1,
            bytes: 1,
        }];
        let err = PendingArchive
            .assemble(&task(TaskPhase::Assemble), &parts, &NoBlobs)
            .await
            .expect_err("assemble must not report success while packaging is unbuilt");
        assert_eq!(err.kind, SectionErrorKind::Permanent);
        assert_eq!(err.message, ARCHIVE_PENDING);
    }

    /// Delivery must fail loudly, never succeed with nothing delivered.
    #[tokio::test]
    async fn deliver_fails_permanently() {
        let err = PendingArchive
            .deliver(&task(TaskPhase::Deliver))
            .await
            .expect_err("deliver must not report success with nothing delivered");
        assert_eq!(err.kind, SectionErrorKind::Permanent);
        assert_eq!(err.message, DELIVERY_PENDING);
    }
}
