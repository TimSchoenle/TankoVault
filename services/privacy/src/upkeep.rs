//! Owns the privacy service's periodic upkeep beside the worker: lifting restrictions whose
//! announced lift is due, and auditing erasures that failed.

use std::sync::Arc;
use std::time::Duration;

use tabula_core::{JobKind, RestrictionStore};
use tabula_store_pg::PgJobStore;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure;
use tankovault_service::CancellationToken;
use tankovault_service::audit::{AuditEvent, AuditOutcome, AuditSink};
use time::OffsetDateTime;

/// Most failed erasures one pass audits, and most restrictions one lift call returns.
const BATCH: u32 = 100;

/// What one [`Upkeep::pass`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpkeepReport {
    /// Restrictions of processing whose announced lift took effect.
    pub lifted: usize,
    /// Failed erasures audited.
    pub audited: usize,
}

/// Lifts due restrictions and audits failed erasures, every `interval`.
pub struct Upkeep {
    /// The catalogue, for the audit lookups.
    pub pool: PgPool,
    /// The job and restriction store.
    pub store: Arc<PgJobStore>,
    /// Where `privacy.restriction.lifted` and `privacy.erasure.failed` are recorded.
    pub audit: Arc<dyn AuditSink>,
    /// How far back a failed erasure is still audited.
    pub lookback: Duration,
    /// Time between passes.
    pub interval: Duration,
}

impl Upkeep {
    /// One pass.
    ///
    /// # Errors
    /// The first database failure; the next pass retries.
    pub async fn pass(&self, now: OffsetDateTime) -> anyhow::Result<UpkeepReport> {
        let mut report = UpkeepReport::default();
        // Lifts announced to their subjects (Art. 18(3)) take effect here, at the time announced.
        loop {
            let lifted = RestrictionStore::lift_due(&*self.store, now, BATCH).await?;
            for restriction in &lifted {
                let event = AuditEvent::new("privacy.restriction.lifted")
                    .target(restriction.id.to_string())
                    .detail(serde_json::json!({
                        "purpose": restriction.purpose.as_str(),
                        "basis": restriction.basis.as_str(),
                    }));
                self.audit.record(event).await;
            }
            report.lifted += lifted.len();
            if lifted.len() < usize::try_from(BATCH).unwrap_or(usize::MAX) {
                break;
            }
        }

        // Failures older than the lookback were audited long ago or have aged out with it. Pages
        // move on by finish time, so audited failures cannot hold back later ones.
        let mut since = now - self.lookback;
        loop {
            let page = self.store.failed_jobs(JobKind::Erase, since, BATCH).await?;
            for failed in &page {
                let target = failed.id.to_string();
                if erasure::audited_since(
                    &self.pool,
                    erasure::FAILED_ACTION,
                    &target,
                    failed.finished_at,
                )
                .await?
                {
                    continue;
                }
                let event = AuditEvent::new(erasure::FAILED_ACTION)
                    .target(target)
                    .detail(crate::erasure::failure_detail(failed.error.as_deref()))
                    .outcome(AuditOutcome::Failure);
                self.audit.record(event).await;
                report.audited += 1;
            }
            // A full page that all finished at one instant cannot be paged past; the next pass
            // retries it.
            match page.last() {
                Some(last)
                    if page.len() == usize::try_from(BATCH).unwrap_or(usize::MAX)
                        && last.finished_at > since =>
                {
                    since = last.finished_at;
                }
                _ => break,
            }
        }
        Ok(report)
    }

    /// Runs a pass every `interval` until `stop`.
    pub async fn run(&self, stop: CancellationToken) {
        while !stop.is_cancelled() {
            match self.pass(OffsetDateTime::now_utc()).await {
                Ok(report) if report != UpkeepReport::default() => tracing::info!(
                    lifted = report.lifted,
                    audited = report.audited,
                    "privacy upkeep"
                ),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "privacy upkeep failed"),
            }
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(self.interval) => {}
            }
        }
    }
}
