//! Owns the host's assemble and deliver hooks: sealing the archive, and telling the subject.

use std::sync::Arc;

use async_trait::async_trait;
use dsr_archive::{ArchiveConfig, ArchiveJob, Terms};
use dsr_core::{
    BlobStore, ClaimedTask, Clock, JobPart, KeyProvider, NewArtifact, SectionError, SectionRegistry,
};
use dsr_runtime::Finisher;

use crate::delivery::Delivery;

/// Seals a job's parts into volumes, then notifies its subject.
pub struct ArchiveFinisher {
    /// Volume cap and file name prefix.
    pub archive: ArchiveConfig,
    /// How long and how often a volume can be downloaded.
    pub terms: Terms,
    /// Every section, for the manifest and README.
    pub registry: SectionRegistry,
    /// What volumes are sealed under.
    pub keys: Arc<dyn KeyProvider>,
    /// Dates the expiry.
    pub clock: Arc<dyn Clock>,
    /// Tells the subject.
    pub delivery: Delivery,
}

#[async_trait]
impl Finisher for ArchiveFinisher {
    async fn assemble(
        &self,
        task: &ClaimedTask,
        parts: &[JobPart],
        blobs: &dyn BlobStore,
    ) -> Result<Vec<NewArtifact>, SectionError> {
        // Parts extracted before an erasure must not be sealed after it.
        if !self.delivery.subject_exists(task).await? {
            return Err(SectionError::permanent("the account no longer exists"));
        }
        let job = ArchiveJob {
            job: task.job_id,
            lease: task.lease,
            as_of: task.as_of,
            registry: &self.registry,
            parts,
        };
        let volumes = dsr_archive::assemble(
            &self.archive,
            job,
            self.terms,
            blobs,
            self.keys.as_ref(),
            self.clock.as_ref(),
        )
        .await?;
        Ok(volumes)
    }

    async fn deliver(&self, task: &ClaimedTask) -> Result<(), SectionError> {
        self.delivery.notify(task).await
    }
}
