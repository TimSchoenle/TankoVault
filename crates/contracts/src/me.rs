//! Response bodies for the signed-in user's own surface (`/v1/me/*`).
//!
//! They live here for the reason given in [`crate::admin`], which also explains the pinned
//! `OpenAPI` component names.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

/// Lifetime reading figures for the Home and Profile headline (frontend §9.3).
///
/// Every figure is derived from stored progress markers. There is no per-chapter read log, so
/// there is no daily streak.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[schema(as = MeStats)]
pub struct MeStatsView {
    /// Series on the watchlist at any status.
    pub tracking: i64,
    /// Of those, held at `reading`.
    pub reading: i64,
    /// Of those, held at `completed`.
    pub completed: i64,
    /// Whole chapters below the last-read marker, summed across every tracked series.
    pub chapters_read: i64,
    /// Whole chapters above those markers: what is waiting.
    pub unread: i64,
}

/// The right a data subject is exercising (GDPR Chapter III).
///
/// Mirrors the `gdpr_request_kind` SQL enum. Its `sqlx`-typed counterpart stays in
/// `tankovault_db`, because this crate must not depend on the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = RequestKind)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyRequestKind {
    /// Art. 15: what do you hold about me.
    Access,
    /// Art. 20: give it to me in a machine-readable form.
    Portability,
    /// Art. 16: correct it.
    Rectification,
    /// Art. 17: delete it.
    Erasure,
    /// Art. 18: stop processing it, but keep it.
    Restriction,
    /// Art. 21: stop processing it on legitimate-interest grounds.
    Objection,
}

/// Where a data-subject request is in its lifecycle. Mirrors the `gdpr_request_status` SQL
/// enum; see [`PrivacyRequestKind`] for why the mirror exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = RequestStatus)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyRequestStatus {
    /// Filed, and nobody has claimed it.
    Pending,
    /// An operator has claimed it and is working it.
    InProgress,
    /// Fulfilled.
    Completed,
    /// Refused, with the Art. 12(4) reasons in `resolution_note`.
    Rejected,
    /// Withdrawn by the subject before it was resolved.
    Cancelled,
}

/// Which right a processing restriction rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RestrictionBasis {
    /// Art. 18: the data is kept but not used.
    Restriction,
    /// Art. 21: the subject objected, and processing for the purpose stopped.
    Objection,
}

/// One restriction of processing, as the subject and the operator see it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessingRestrictionView {
    /// The restriction, which is what a lift names.
    pub id: Uuid,
    /// The processing it stops.
    pub purpose: tankovault_domain::ProcessingPurpose,
    /// A sentence describing that processing.
    pub description: String,
    /// The right it rests on.
    pub basis: RestrictionBasis,
    /// When it took effect.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub since: OffsetDateTime,
    /// When an announced lift takes effect; `null` unless one is scheduled. Still in force
    /// until then.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub lift_due_at: Option<OffsetDateTime>,
    /// When it was lifted, `null` while in force.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub lifted_at: Option<OffsetDateTime>,
    /// Why it was, or will be, lifted.
    pub lift_note: Option<String>,
}

/// A request as the subject sees it, and the shape the operator queue extends.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = RequestRow)]
pub struct PrivacyRequestView {
    /// The request, which is what a resolve or a withdrawal names.
    pub id: Uuid,
    /// Which right is being exercised.
    pub kind: PrivacyRequestKind,
    /// Where it is in its lifecycle.
    pub status: PrivacyRequestStatus,
    /// What the subject wrote when filing, `null` when they wrote nothing.
    pub detail: Option<String>,
    /// When it was filed, which is what the Art. 12(3) deadline runs from.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub requested_at: OffsetDateTime,
    /// The Art. 12(3) deadline. Past it with the request open is what `overdue` reports.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub due_at: OffsetDateTime,
    /// When it settled, `null` while it is still open.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>)]
    pub resolved_at: Option<OffsetDateTime>,
    /// How it was resolved, or for a rejection, why. Art. 12(4) obliges the controller to give
    /// reasons for a refusal, so a rejected request without this is incomplete.
    pub resolution_note: Option<String>,
}

/// Where a background export job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ExportJobStatus)]
#[serde(rename_all = "snake_case")]
pub enum ExportJobStatus {
    /// Waiting for a worker.
    Queued,
    /// Reading data.
    Running,
    /// Every part is written and verified, and waits for the privacy service to package it.
    PartsReady,
    /// Packaged and ready.
    Completed,
    /// Stopped by an error; `error` says why.
    Failed,
    /// Stopped before it finished.
    Cancelled,
}

/// How far an export job has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = ExportJobProgress)]
pub struct ExportJobProgress {
    /// Steps finished.
    pub done: u64,
    /// Steps known so far; grows once the job has planned its work.
    pub total: u64,
}

/// A background export job.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ExportJob)]
pub struct ExportJobView {
    /// The job.
    pub id: Uuid,
    /// Where it is.
    pub status: ExportJobStatus,
    /// How far it has got.
    pub progress: ExportJobProgress,
    /// When the job was requested. Not a data cutoff: key ranges are fixed when the job is
    /// planned, and rows are read as they stand when their part is written, so a row added or
    /// changed later can be included, and one added after planning can be left out.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub as_of: OffsetDateTime,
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
    /// The archives to download, in order. Empty until the job has completed.
    #[serde(default)]
    pub volumes: Vec<ExportVolumeView>,
}

/// Where an account erasure job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ErasureJobStatus)]
pub enum ErasureJobStatus {
    /// Frozen, waiting for a worker.
    Queued,
    /// Erasing.
    Running,
    /// Erased: the account is gone.
    Completed,
    /// Stopped by an error and waiting for an operator to retry it. The account stays frozen.
    Failed,
}

/// An account erasure, as an erasure path answers it: the account is frozen and the job queued.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ErasureJob)]
pub struct ErasureJobView {
    /// The job.
    pub id: Uuid,
    /// Where it is.
    pub status: ErasureJobStatus,
    /// How far it has got.
    pub progress: ExportJobProgress,
    /// When it was started, which is when the account was frozen.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub created_at: OffsetDateTime,
    /// Whether every session of the account was revoked by the freeze. Always `true`: after
    /// `DELETE /v1/me` the caller's own session has ended, and nothing authenticated answers it.
    pub sessions_revoked: bool,
}

/// One archive of a completed export. Each opens on its own.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = ExportVolume)]
pub struct ExportVolumeView {
    /// Position among the export's volumes, from 1.
    pub number: u32,
    /// Size of the download in bytes.
    pub bytes: u64,
    /// Lowercase hex sha256 of the download.
    pub sha256: String,
    /// When it stops being downloadable.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String)]
    pub expires_at: OffsetDateTime,
    /// Downloads it still allows.
    pub downloads_remaining: u32,
    /// Whether it has been deleted.
    pub purged: bool,
}
