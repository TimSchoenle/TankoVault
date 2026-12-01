//! Audits the purge of an export volume.

use std::sync::Arc;

use async_trait::async_trait;
use dsr_core::PurgeClaim;
use dsr_runtime::PurgeAudit;
use serde_json::json;
use tankovault_service::audit::{AuditEvent, AuditSink};

/// Writes one audit record per purged volume. It names the job, not the subject.
pub struct AuditedPurge(pub Arc<dyn AuditSink>);

#[async_trait]
impl PurgeAudit for AuditedPurge {
    async fn purged(&self, purge: &PurgeClaim) {
        let event = AuditEvent::new("privacy.export_purged")
            .target(purge.job.to_string())
            .detail(json!({ "volume": purge.volume, "reason": purge.reason.as_str() }));
        self.0.record(event).await;
    }
}
