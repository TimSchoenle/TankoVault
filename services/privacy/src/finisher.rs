//! Owns the host's assemble and deliver hooks: sealing the archive, and telling the subject.

use std::sync::Arc;

use async_trait::async_trait;
use tabula_archive::{ArchiveConfig, ArchiveJob, Terms};
use tabula_core::{
    BlobStores, ClaimedTask, Clock, JobPart, KeyProvider, NewArtifact, SectionError,
    SectionRegistry,
};
use tabula_runtime::Finisher;
use tankovault_service::CancellationToken;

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
        blobs: &BlobStores,
    ) -> Result<Vec<NewArtifact>, SectionError> {
        // Parts extracted before an erasure must not be sealed after it.
        if !self.delivery.subject_exists(task).await? {
            return Err(SectionError::permanent("the account no longer exists"));
        }
        // `assemble`'s future is not provably `Send` (a higher-ranked closure inside it), so it
        // runs to completion on a blocking thread; dropping this future cancels it.
        let (registry, archive, terms) = (self.registry.clone(), self.archive.clone(), self.terms);
        let (keys, clock, blobs) = (
            Arc::clone(&self.keys),
            Arc::clone(&self.clock),
            blobs.clone(),
        );
        let (parts, task) = (parts.to_vec(), task.clone());
        let runtime = tokio::runtime::Handle::current();
        let stop = CancellationToken::new();
        let _stop_on_drop = stop.clone().drop_guard();
        tokio::task::spawn_blocking(move || {
            let job = ArchiveJob {
                job: task.job_id,
                lease: task.lease,
                as_of: task.as_of,
                registry: &registry,
                parts: &parts,
                part_key: task.part_key.as_ref(),
                region: task.region.as_ref(),
            };
            runtime.block_on(async {
                tokio::select! {
                    assembled = tabula_archive::assemble(
                        &archive,
                        job,
                        terms,
                        &blobs,
                        keys.as_ref(),
                        clock.as_ref(),
                    ) => Some(assembled),
                    () = stop.cancelled() => None,
                }
            })
        })
        .await
        .map_err(|_| SectionError::transient("the assembly stopped"))?
        .ok_or_else(|| SectionError::transient("the assembly was cancelled"))?
        .map_err(SectionError::from)
    }

    async fn deliver(&self, task: &ClaimedTask) -> Result<(), SectionError> {
        self.delivery.notify(task).await
    }
}
