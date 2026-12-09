//! Owns the duplicate-series merge queue: candidates, merges, dismissals, the standing sweep,
//! and the normalized-key rebuild the sweep depends on.

use crate::audit::audit;
use crate::error::{ApiError, ApiResult};
use crate::openapi::ADMIN_MATCHING_TAG;
use crate::state::{AppState, AuthUser};
use crate::views::IntoView;
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use tankovault_contracts::admin::{
    KeyRebuildView, MergeCandidateView, MergeFullSweepView, MergePolicyView, MergeSweepView,
    SeriesSplitView,
};
use tankovault_contracts::internal::{MergePolicyRequest, MergeSweepRequest};
use tankovault_contracts::routes::control_plane::{MERGE_POLICY, MERGE_SWEEP, MERGE_SWEEP_ALL};
use tankovault_db::repo::matching;
use tankovault_domain::{Permission, SeriesId, Tunable};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Page size cap for the review queue; safe because results are score-ordered, so a cap only
/// trims the low-confidence end.
const MAX_CANDIDATES: i64 = 200;

#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct CandidateFilter {
    /// Only return candidates at or above this confidence, in `[0,1]`.
    ///
    /// An operator works a large queue in bands: everything above 0.9 is nearly all genuine
    /// duplicates and can be actioned quickly, while the 0.6–0.7 band needs real attention per
    /// row. Out-of-range values are clamped, not rejected: this narrows a list, so the worst a
    /// nonsense value can do is return nothing.
    #[serde(default)]
    pub min_score: Option<f32>,
    /// `score` (the default) or `impact`: most readers affected first, then most chapters.
    #[serde(default)]
    pub order: Option<QueueOrderParam>,
}

/// The review queue's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum QueueOrderParam {
    /// Highest score first.
    Score,
    /// Most readers affected first, then most chapters, then score.
    Impact,
}

/// List merge candidates
///
/// The canonicalisation review queue (`docs/ARCHITECTURE.md` §10), highest confidence first.
#[utoipa::path(
    get,
    path = "/v1/admin/merge-candidates",
    tag = ADMIN_MATCHING_TAG,
    params(CandidateFilter),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 200 open merge candidates, highest score first", body = Vec<MergeCandidateView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_merge_candidates(
    State(state): State<AppState>,
    user: AuthUser,
    Query(filter): Query<CandidateFilter>,
) -> ApiResult<Json<Vec<MergeCandidateView>>> {
    user.require(Permission::MergeRead).await?;
    let min_score = filter.min_score.unwrap_or(0.0).clamp(0.0, 1.0);
    let order = match filter.order {
        Some(QueueOrderParam::Impact) => matching::QueueOrder::Impact,
        Some(QueueOrderParam::Score) | None => matching::QueueOrder::Score,
    };
    let rows =
        matching::list_open_merge_candidates_by(&state.pool, MAX_CANDIDATES, min_score, order)
            .await?;
    Ok(Json(rows.into_view()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MergeRequest {
    /// The surviving canonical series.
    pub keep: SeriesId,
    /// The series merged into `keep` and then deleted.
    pub merge: SeriesId,
    /// Merge even though an operator earlier marked sources of the two series as different works.
    #[serde(default)]
    pub force: bool,
}

/// Merge two series
///
/// Transactional re-parent and title/tag/progress/sync union (`docs/ARCHITECTURE.md` §10).
#[utoipa::path(
    post,
    path = "/v1/admin/series/merge",
    tag = ADMIN_MATCHING_TAG,
    request_body = MergeRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Acknowledged", body = serde_json::Value, example = json!({"ok": true})),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "One or both series not found", body = crate::error::ProblemDetails),
        (status = 409, description = "`keep` and `merge` are the same series, or an operator marked them different works and `force` is not set", body = crate::error::ProblemDetails),
    )
)]
pub async fn merge_series(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<MergeRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    user.require(Permission::MergeWrite).await?;
    let crossed = !matching::cannot_linked_pairs(&state.pool, &[(req.keep, req.merge)])
        .await?
        .is_empty();
    if crossed && !req.force {
        return Err(ApiError::Conflict(
            "an operator marked these series different works; set `force` to merge anyway"
                .to_owned(),
        ));
    }
    // Labelled before the merge: the label copies the pair's journal evidence, which names both
    // series as they were judged.
    record_label(
        &state,
        (req.keep, req.merge),
        matching::MatchLabel::Same,
        matching::LabelSource::QueueMerge,
        user.user_id,
    )
    .await;
    let undo = matching::merge_series(
        &state.pool,
        req.keep,
        req.merge,
        Some(user.user_id),
        "merged",
    )
    .await?;
    // The merge is committed; a journal failure only costs the one-click revert, so it is logged
    // rather than reported as a failed merge.
    if let Err(e) =
        matching::journal_operator_merge(&state.pool, &undo, Some(user.user_id), crossed).await
    {
        tracing::error!(error = %e, "could not journal an operator merge");
    }
    audit(
        &state,
        &user,
        "series.merge",
        &req.merge.to_string(),
        &serde_json::json!({ "keep": req.keep, "merged": req.merge }),
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SplitRequest {
    /// Each group of source ids leaves for a series of its own; the rest stay.
    pub parts: Vec<Vec<Uuid>>,
    /// Why. Required, and journalled with the split.
    pub reason: String,
    /// Journal the proposal without moving anything.
    #[serde(default)]
    pub dry_run: bool,
}

/// Split a series
///
/// Moves each group of sources onto a series of its own, journalled and revertible like a merge.
/// Readers whose watchlist entry pins a moved source follow it; everyone else stays. The parts
/// are marked different works at source level, so the sweep does not merge them back.
#[utoipa::path(
    post,
    path = "/v1/admin/series/{id}/split",
    tag = ADMIN_MATCHING_TAG,
    params(("id" = SeriesId, Path, description = "The series to split")),
    request_body = SplitRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The journal row and the created series", body = SeriesSplitView),
        (status = 400, description = "no reason given", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such series", body = crate::error::ProblemDetails),
        (status = 409, description = "a part is empty, names a source the series does not hold or another part names, or the split would leave the series empty", body = crate::error::ProblemDetails),
    )
)]
pub async fn split_series(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<SeriesId>,
    Json(req): Json<SplitRequest>,
) -> ApiResult<Json<SeriesSplitView>> {
    user.require(Permission::MergeWrite).await?;
    let reason = req.reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest("a reason is required".to_owned()));
    }
    let outcome = matching::split_series(
        &state.pool,
        id,
        &req.parts,
        matching::SplitContext {
            run_id: None,
            actor: Some(user.user_id),
            reason: "operator_split",
            shadow: req.dry_run,
        },
    )
    .await?;
    audit(
        &state,
        &user,
        "series.split",
        &id.to_string(),
        &serde_json::json!({
            "decision": outcome.decision_id,
            "created": outcome.created,
            "reason": reason,
            "dry_run": req.dry_run,
        }),
    )
    .await;
    Ok(Json(SeriesSplitView {
        decision_id: outcome.decision_id,
        created: outcome.created,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DismissRequest {
    pub id: Uuid,
}

/// Dismiss a merge candidate
///
/// Operator judged the two works distinct. The judgement is durable: the pair is suppressed
/// against re-scans and against the standing duplicate sweep, so the next scan that sees it
/// cannot re-insert it as a fresh open row.
#[utoipa::path(
    post,
    path = "/v1/admin/merge-candidates/dismiss",
    tag = ADMIN_MATCHING_TAG,
    request_body = DismissRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Whether a candidate was actually dismissed", body = serde_json::Value, example = json!({"dismissed": true})),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn dismiss_merge_candidate(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<DismissRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    user.require(Permission::MergeWrite).await?;
    let dismissed = dismiss_and_label(&state, req.id, user.user_id).await?;
    audit(
        &state,
        &user,
        "merge_candidate.dismiss",
        &req.id.to_string(),
        &serde_json::json!({ "dismissed": dismissed }),
    )
    .await;
    Ok(Json(serde_json::json!({ "dismissed": dismissed })))
}

/// Dismisses one queue row and, when it was open, labels its pair different.
async fn dismiss_and_label(
    state: &AppState,
    id: Uuid,
    actor: tankovault_domain::UserId,
) -> ApiResult<bool> {
    let dismissed = matching::dismiss_merge_candidate(&state.pool, id, Some(actor)).await?;
    if dismissed && let Some(pair) = matching::merge_candidate_pair(&state.pool, id).await? {
        record_label(
            state,
            pair,
            matching::MatchLabel::Different,
            matching::LabelSource::QueueDismiss,
            actor,
        )
        .await;
    }
    Ok(dismissed)
}

/// Records a label, best-effort: the decision it describes has already been taken.
async fn record_label(
    state: &AppState,
    pair: (SeriesId, SeriesId),
    label: matching::MatchLabel,
    source: matching::LabelSource,
    actor: tankovault_domain::UserId,
) {
    if let Err(e) = matching::label_pair(&state.pool, pair, label, source, Some(actor)).await {
        tracing::warn!(error = %e, "could not record a match label");
    }
}

/// Most rows one bulk dismissal takes: one page of the queue.
const MAX_BULK_DISMISS: usize = 200;

#[derive(Debug, Deserialize, ToSchema)]
pub struct BulkDismissRequest {
    /// Queue rows to dismiss, at most 200.
    pub ids: Vec<Uuid>,
}

/// Dismiss several merge candidates
///
/// The single dismissal, applied to each row in turn: every pair is suppressed durably and
/// labelled different for the evaluation set. Rows already resolved are skipped.
#[utoipa::path(
    post,
    path = "/v1/admin/merge-candidates/dismiss-bulk",
    tag = ADMIN_MATCHING_TAG,
    request_body = BulkDismissRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "How many rows were dismissed", body = serde_json::Value, example = json!({"dismissed": 12})),
        (status = 400, description = "More than 200 ids", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn dismiss_merge_candidates(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<BulkDismissRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    user.require(Permission::MergeWrite).await?;
    if req.ids.len() > MAX_BULK_DISMISS {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_BULK_DISMISS} ids per request"
        )));
    }
    let mut dismissed = 0_u32;
    for id in &req.ids {
        if dismiss_and_label(&state, *id, user.user_id).await? {
            dismissed += 1;
        }
    }
    audit(
        &state,
        &user,
        "merge_candidate.dismiss_bulk",
        &dismissed.to_string(),
        &serde_json::json!({ "requested": req.ids.len(), "dismissed": dismissed }),
    )
    .await;
    Ok(Json(serde_json::json!({ "dismissed": dismissed })))
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LabelValue {
    /// One work.
    Same,
    /// Two works.
    Different,
    /// Could not tell.
    Unsure,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LabelRequest {
    /// The judgement.
    pub label: LabelValue,
}

/// Label a merge candidate
///
/// Records a judgement of the pair for the evaluation set without merging or dismissing it.
#[utoipa::path(
    post,
    path = "/v1/admin/merge-candidates/{id}/label",
    tag = ADMIN_MATCHING_TAG,
    params(("id" = Uuid, Path, description = "The queue row")),
    request_body = LabelRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Whether a label was written; `false` when the journal holds no evidence for the pair", body = serde_json::Value, example = json!({"labelled": true})),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "No such queue row", body = crate::error::ProblemDetails),
    )
)]
pub async fn label_merge_candidate(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<LabelRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    user.require(Permission::MergeWrite).await?;
    let pair = matching::merge_candidate_pair(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let label = match req.label {
        LabelValue::Same => matching::MatchLabel::Same,
        LabelValue::Different => matching::MatchLabel::Different,
        LabelValue::Unsure => matching::MatchLabel::Unsure,
    };
    let labelled = matching::label_pair(
        &state.pool,
        pair,
        label,
        matching::LabelSource::Operator,
        Some(user.user_id),
    )
    .await?;
    Ok(Json(serde_json::json!({ "labelled": labelled })))
}

/// Run the duplicate sweep
///
/// Re-blocks the whole catalogue on the whitespace-insensitive title key, re-scores every
/// shortlisted pair with everything now known about both series, merges the certain ones and
/// queues the rest.
///
/// Forwarded to the control-plane, which owns the schedule and the leader election that keeps
/// two replicas from racing on the same destructive merge. The scheduled sweep is the normal
/// path; this is here so an operator changing a threshold can see the effect on one run.
#[utoipa::path(
    post,
    path = "/v1/admin/merge-candidates/sweep",
    tag = ADMIN_MATCHING_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "What the sweep did", body = MergeSweepView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "automatic duplicate merging is switched off", body = crate::error::ProblemDetails),
    )
)]
pub async fn sweep_merge_candidates(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<MergeSweepView>> {
    user.require(Permission::MergeWrite).await?;
    // The actor travels with the request so every candidate the sweep resolves records *who*
    // asked for it, instead of being indistinguishable from the hourly schedule.
    let Json(report): Json<MergeSweepView> = state
        .control_plane
        .post(
            MERGE_SWEEP,
            &MergeSweepRequest {
                actor: Some(user.user_id),
            },
        )
        .await?;
    audit(
        &state,
        &user,
        "merge.sweep",
        "-",
        &serde_json::to_value(report).unwrap_or_default(),
    )
    .await;
    Ok(Json(report))
}

/// Run an exhaustive duplicate sweep
///
/// The same sweep as `POST /v1/admin/merge-candidates/sweep`, drawn over and over until a round
/// shortlists nothing it has not already judged: one full rotation of the open queue and the
/// recheck set, and every newly-blocked pair besides. A single sweep only covers one budget's
/// worth of each and leaves the rest to the schedule; this is the button for "look at all of it
/// now", after a normalization change or a policy change that should not wait hours to land.
///
/// It runs to the end: the per-sweep automatic-merge ceiling bounds the *scheduled* sweeps, which
/// merge without anyone watching, and is lifted here because this is an operator asking for the
/// whole catalogue. `scanning.auto_merge` remains the switch for whether it may merge at all.
///
/// The run is detached and takes minutes, so this answers only whether one *started*. Progress,
/// the totals so far and how the last one ended are on `GET` of this same path, which the console
/// polls. A request arriving while a run is live answers `started: false`: the claim is what keeps
/// two runs off the same merges.
#[utoipa::path(
    post,
    path = "/v1/admin/merge-candidates/sweep-all",
    tag = ADMIN_MATCHING_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Whether a run was started", body = MergeFullSweepView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "automatic duplicate merging is switched off", body = crate::error::ProblemDetails),
    )
)]
pub async fn sweep_all_merge_candidates(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<MergeFullSweepView>> {
    user.require(Permission::MergeWrite).await?;
    // The actor travels with the request for the same reason as the single sweep: every merge
    // the run makes is attributable to the person who asked for it, not only to the schedule.
    let Json(view): Json<MergeFullSweepView> = state
        .control_plane
        .post(
            MERGE_SWEEP_ALL,
            &MergeSweepRequest {
                actor: Some(user.user_id),
            },
        )
        .await?;
    audit(
        &state,
        &user,
        "merge.sweep_all",
        "-",
        &serde_json::to_value(view).unwrap_or_default(),
    )
    .await;
    Ok(Json(view))
}

/// What the exhaustive duplicate sweep is doing, or last did.
///
/// The counters carry the same meanings as [`MergeSweepView`]'s, summed over every round the run
/// has drawn so far. `chains_deferred` has none here: it says the last *pass* skipped a pair
/// because of its own merge, and a run that keeps drawing rounds until nothing new appears has
/// already come back for it.
#[derive(Debug, Serialize, ToSchema)]
pub struct MergeFullSweepStatusView {
    /// Whether a run holds the claim and is still stamping it. A holder whose heartbeat has gone
    /// stale reads `false`, because that is the operator's actual question: is the button live.
    pub running: bool,
    /// RFC 3339. When the current or most recent run started.
    #[schema(example = "2026-08-20T12:00:00Z")]
    pub started_at: Option<String>,
    /// RFC 3339. When the most recent run released its claim; absent while one is running.
    #[schema(example = "2026-08-20T12:09:00Z")]
    pub finished_at: Option<String>,
    /// Rounds drawn. One round is one budgeted sweep.
    pub rounds: i32,
    /// Why the last run stopped: `exhausted` or `failed`. A run has no limit it can stop at, so
    /// anything but a failure means every shortlist was walked out. Absent before the first run,
    /// and while one is in flight. A stored row may also hold `merge_ceiling` or `round_cap`.
    pub stopped: Option<String>,
    /// How the last run ended when it ended badly. A failed run still releases its claim, so a
    /// failure shows up here instead of as a sweep that never finishes.
    pub error: Option<String>,
    pub pairs_examined: i64,
    pub auto_merged: i64,
    pub queued: i64,
    pub requeued: i64,
    pub reopened: i64,
    pub withdrawn: i64,
    pub distinct: i64,
    pub deferred: i64,
    pub blocked: i64,
}

/// Get the exhaustive duplicate sweep's state
///
/// Progress of the run `POST` of this path starts, and the outcome of the last one. Read from
/// the database, not from the control plane: the run writes its progress there after every
/// round, and asking the replica that happens to answer would get the state of whichever one was
/// asked instead of the run's.
#[utoipa::path(
    get,
    path = "/v1/admin/merge-candidates/sweep-all",
    tag = ADMIN_MATCHING_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The exhaustive sweep's current state", body = MergeFullSweepStatusView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn full_merge_sweep_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<MergeFullSweepStatusView>> {
    user.require(Permission::MergeRead).await?;
    let sweep = tankovault_db::repo::matching::read_full_sweep_state(&state.pool).await?;
    let rfc3339 = |at: Option<time::OffsetDateTime>| {
        at.and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
    };
    Ok(Json(MergeFullSweepStatusView {
        running: sweep.running,
        started_at: rfc3339(sweep.started_at),
        finished_at: rfc3339(sweep.finished_at),
        rounds: sweep.rounds,
        stopped: sweep.stopped,
        error: sweep.error,
        pairs_examined: sweep.counters.pairs_examined,
        auto_merged: sweep.counters.auto_merged,
        queued: sweep.counters.queued,
        requeued: sweep.counters.requeued,
        reopened: sweep.counters.reopened,
        withdrawn: sweep.counters.withdrawn,
        distinct: sweep.counters.distinct,
        deferred: sweep.counters.deferred,
        blocked: sweep.counters.blocked,
    }))
}

/// Get the automatic-merge policy
///
/// The threshold and the four guards the duplicate sweep applies, each with its effective
/// value, what this deployment falls back to without an override, and who last changed it.
///
/// Read from the control plane, not resolved here: the fallback is that image's
/// configured `matching` block, and a policy page that showed the *compiled* default would name
/// a value the sweep does not use and reset knobs to it.
#[utoipa::path(
    get,
    path = "/v1/admin/matching/policy",
    tag = ADMIN_MATCHING_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Every knob of the automatic-merge policy", body = Vec<MergePolicyView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn get_merge_policy(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<MergePolicyView>>> {
    user.require(Permission::MergeRead).await?;
    let Json(policy) = state.control_plane.get(MERGE_POLICY).await?;
    Ok(Json(policy))
}

/// A proposed new value for one knob of the automatic-merge policy.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SetMergePolicy {
    /// A guard is `1` or `0`; the threshold is a score in its published range.
    pub value: f64,
    /// Why, for the console and the audit record.
    #[serde(default)]
    pub note: Option<String>,
}

/// Set an automatic-merge policy value
///
/// Takes effect on the next sweep, including one an operator starts from this page. Nothing
/// already merged is revisited, and a queued pair keeps its recorded verdict until the sweep
/// re-scores it.
#[utoipa::path(
    put,
    path = "/v1/admin/matching/policy/{key}",
    tag = ADMIN_MATCHING_TAG,
    params(("key" = String, Path, description = "Policy key, e.g. `matching.auto_merge`")),
    request_body = SetMergePolicy,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The whole policy after the change", body = Vec<MergePolicyView>),
        (status = 400, description = "unknown key, or a value outside its range", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn set_merge_policy(
    State(state): State<AppState>,
    user: AuthUser,
    Path(key): Path<String>,
    Json(body): Json<SetMergePolicy>,
) -> ApiResult<Json<Vec<MergePolicyView>>> {
    user.require(Permission::MergeWrite).await?;
    write_merge_policy(&state, &user, &key, Some(body.value), body.note).await
}

/// Reset an automatic-merge policy value
///
/// Drops the stored override so the knob follows this deployment's configuration again.
/// Distinct from writing that same number, which records a decision that would survive a later
/// change to the configuration.
#[utoipa::path(
    delete,
    path = "/v1/admin/matching/policy/{key}",
    tag = ADMIN_MATCHING_TAG,
    params(("key" = String, Path, description = "Policy key, e.g. `matching.auto_merge`")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The whole policy after the reset", body = Vec<MergePolicyView>),
        (status = 400, description = "unknown key", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn reset_merge_policy(
    State(state): State<AppState>,
    user: AuthUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<MergePolicyView>>> {
    user.require(Permission::MergeWrite).await?;
    write_merge_policy(&state, &user, &key, None, None).await
}

/// Runs the half a set and a reset share: refuses an unknown key here, forwards the decision,
/// and records who took it.
///
/// The key is parsed against the registry before it travels, so an unknown one is a `400` from
/// this service instead of a round trip that reports the control plane's refusal, and the
/// forwarded key is the registry's own `'static` string, never the caller's.
async fn write_merge_policy(
    state: &AppState,
    user: &AuthUser,
    key: &str,
    value: Option<f64>,
    note: Option<String>,
) -> ApiResult<Json<Vec<MergePolicyView>>> {
    let tunable: Tunable = key
        .parse()
        .ok()
        .filter(|t: &Tunable| t.is_matching())
        .ok_or_else(|| {
            ApiError::BadRequest(format!("no automatic-merge setting is called \"{key}\""))
        })?;

    let Json(policy): Json<Vec<MergePolicyView>> = state
        .control_plane
        .post(
            MERGE_POLICY,
            &MergePolicyRequest {
                key: tunable.key().to_owned(),
                value,
                note: note.clone(),
                actor: user.user_id,
            },
        )
        .await?;

    audit(
        state,
        user,
        if value.is_some() {
            "matching.policy.set"
        } else {
            "matching.policy.reset"
        },
        tunable.key(),
        &serde_json::json!({ "value": value, "note": note }),
    )
    .await;
    Ok(Json(policy))
}

/// Rebuild the normalized matching keys
///
/// Re-derives `series.normalized_title` and `series_titles.normalized` for the whole catalogue
/// through the current `normalize_title`.
///
/// # Why this is an operator action
///
/// The normalized title is a *persisted* key: it is written once, when a series is created, and
/// every later match compares against the stored value. A change to the normalization rules
/// (like making an apostrophe join a word instead of splitting one) therefore leaves the entire
/// catalogue on keys derived by the previous rules, and the improvement only reaches rows that
/// happen to be re-scanned. Running this is what makes a rules change take effect, and it is
/// safe to run repeatedly: only rows whose key actually changed are written.
#[utoipa::path(
    post,
    path = "/v1/admin/matching/rebuild-keys",
    tag = ADMIN_MATCHING_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "What the rebuild changed", body = KeyRebuildView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn rebuild_matching_keys(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<KeyRebuildView>> {
    user.require(Permission::MergeWrite).await?;
    let report = tankovault_db::repo::matching::rebuild_normalized_keys(
        &state.pool,
        tankovault_domain::normalize_title,
    )
    .await?;
    let view = KeyRebuildView {
        series_scanned: report.series_scanned,
        series_updated: report.series_updated,
        titles_scanned: report.titles_scanned,
        titles_updated: report.titles_updated,
        titles_deduplicated: report.titles_deduplicated,
        titles_purged: report.titles_purged,
        sources_scanned: report.sources_scanned,
        sources_updated: report.sources_updated,
    };
    audit(
        &state,
        &user,
        "matching.rebuild_keys",
        "-",
        &serde_json::to_value(view).unwrap_or_default(),
    )
    .await;
    Ok(Json(view))
}
