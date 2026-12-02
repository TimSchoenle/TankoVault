//! Privacy requests as the console reviews them.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

/// A queue entry as the operator sees it: the subject's identity (while they still exist) and
/// who is handling it.
///
/// The subject-facing fields are a nested `request`, not `#[serde(flatten)]`: `utoipa` gives a
/// flattened field no properties in the generated schema, so the typed client would lack every
/// field the queue renders.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = AdminRequestRow)]
pub struct AdminPrivacyRequestView {
    /// The subject-facing record, exactly as the subject sees it on their own page.
    pub request: crate::me::PrivacyRequestView,
    /// The subject's id, or `None` once they have been erased.
    #[schema(value_type = Option<String>)]
    pub user_id: Option<Uuid>,
    /// The subject's username. `null` means the account is gone, which for a completed erasure
    /// is the expected end state, not missing data.
    pub username: Option<String>,
    /// The subject's address, `null` once they have been erased.
    pub email: Option<String>,
    /// Operator who claimed it, if any.
    pub claimed_by: Option<String>,
    /// Operator who resolved it, if resolved.
    pub resolved_by: Option<String>,
    /// Whether the Art. 12(3) deadline has passed with the request still open. Computed in SQL
    /// against `now()`, so the queue agrees with itself about what is late whatever a client's
    /// clock says.
    pub overdue: bool,
    /// Whether fulfilling this request means disclosing the subject's data export, which is
    /// whether the queue offers the "release export" action on this row.
    ///
    /// Derived on the server from `RequestKind::needs_export`, so the set of kinds that
    /// disclose an export lives in one place and the button the operator sees matches what the
    /// server accepts.
    pub needs_export: bool,
    /// The newest background export started for this request, `null` when there is none.
    #[serde(default)]
    pub export_job: Option<AdminExportJobView>,
    /// The newest erasure job started for this request, `null` when there is none.
    #[serde(default)]
    pub erasure_job: Option<AdminErasureJobView>,
    /// The restrictions resolving this request put in force, empty for any other kind.
    #[serde(default)]
    pub restrictions: Vec<crate::me::ProcessingRestrictionView>,
}

/// A request's background export as the operator sees it: how far it is and whether the subject
/// was told and has fetched it, never what is in it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = AdminExportJob)]
pub struct AdminExportJobView {
    /// The job.
    pub id: Uuid,
    /// Where it is.
    pub status: crate::me::ExportJobStatus,
    /// How far it has got.
    pub progress: crate::me::ExportJobProgress,
    /// When it was started.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub created_at: OffsetDateTime,
    /// When it ended, `null` while it runs.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub finished_at: Option<OffsetDateTime>,
    /// Why it failed, `null` unless `status` is `failed`.
    pub error: Option<String>,
    /// When the subject was told it is ready, `null` until then.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub delivered_at: Option<OffsetDateTime>,
    /// When the subject first downloaded any of it, `null` until then.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub first_download_at: Option<OffsetDateTime>,
}

/// An erasure job as the console follows it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = AdminErasureJob)]
pub struct AdminErasureJobView {
    /// The job.
    pub id: Uuid,
    /// Where it is.
    pub status: crate::me::ErasureJobStatus,
    /// How far it has got.
    pub progress: crate::me::ExportJobProgress,
    /// The account being erased, `null` once it is gone.
    #[schema(value_type = Option<String>)]
    pub subject_id: Option<Uuid>,
    /// The request it fulfils, if one.
    #[schema(value_type = Option<String>)]
    pub request_id: Option<Uuid>,
    /// The request's deadline, if one.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub due_at: Option<OffsetDateTime>,
    /// Whether the deadline has passed with the job not completed.
    pub overdue: bool,
    /// When it was started.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub created_at: OffsetDateTime,
    /// When it ended, `null` while it runs.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub finished_at: Option<OffsetDateTime>,
    /// Why it failed, `null` unless `status` is `failed`.
    pub error: Option<String>,
    /// Its steps in order, each section's erasure among them. Empty in a listing.
    #[serde(default)]
    pub steps: Vec<AdminErasureStepView>,
}

/// Where one step of an erasure is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = AdminErasureStepStatus)]
pub enum AdminErasureStepStatus {
    /// Waits for the steps it is ordered after.
    Held,
    /// Ready for a worker.
    Queued,
    /// A worker holds it.
    Running,
    /// Finished.
    Done,
    /// Ran out of attempts.
    Failed,
    /// Stopped because another step failed.
    Cancelled,
}

/// One step of an erasure: planning, a section's erasure, the verification or the finalise.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = AdminErasureStep)]
pub struct AdminErasureStepView {
    /// `plan`, `erase`, `verify` or `finalize`.
    pub phase: String,
    /// The section an `erase` step works on.
    pub section: Option<String>,
    /// Its erase level: a level starts once every step of the levels below is done.
    pub level: u32,
    /// Where it is.
    pub status: AdminErasureStepStatus,
    /// Attempts made so far.
    pub attempts: u32,
    /// Its last failure, if any.
    pub error: Option<String>,
}
