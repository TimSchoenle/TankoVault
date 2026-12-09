//! Owns operator visibility and manual intervention for external-sync accounts and mappings.

use crate::audit::audit;
use crate::error::{ApiError, ApiResult};
use crate::openapi::ADMIN_SYNC_TAG;
use crate::slug::ProviderSlug;
use crate::state::{AppState, AuthUser};
use crate::views::IntoView;
use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use tankovault_contracts::internal::{SyncRunRequest, SyncUserRequest};
use tankovault_contracts::routes::sync as route;
use tankovault_contracts::sync::{Ack, PullReport, PushReport, Removed};
use tankovault_domain::{Permission, SeriesId, UserId, WatchStatus};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// List linked external accounts
///
/// Every linked external account across all users.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/accounts",
    tag = ADMIN_SYNC_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 200 linked accounts", body = Vec<tankovault_contracts::admin::SyncAccountView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_sync_accounts(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<tankovault_contracts::admin::SyncAccountView>>> {
    user.require(Permission::SyncAdminRead).await?;
    let rows = tankovault_db::repo::sync::admin_list_accounts(&state.pool, 200).await?;
    Ok(Json(rows.into_view()))
}

/// List series↔external mappings
///
/// Every series↔external mapping across all providers.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/mappings",
    tag = ADMIN_SYNC_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 200 mappings", body = Vec<tankovault_contracts::admin::SyncMappingView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_sync_mappings(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<tankovault_contracts::admin::SyncMappingView>>> {
    user.require(Permission::SyncAdminRead).await?;
    let rows = tankovault_db::repo::sync::admin_list_mappings(&state.pool, 200).await?;
    Ok(Json(rows.into_view()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SyncAccountTarget {
    pub user_id: UserId,
    // `ProviderSlug`, not `String`: interpolated into the upstream path by every handler below,
    // so it's the request-forgery surface `crate::slug` closes. Kept as `//` (with
    // `value_type = String`) because `///` here would publish into `openapi.json`.
    #[schema(value_type = String)]
    pub provider: ProviderSlug,
}

/// Force-pull another user's linked account
///
/// Operator-forced pull for another user's linked account.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/pull",
    tag = ADMIN_SYNC_TAG,
    request_body = SyncAccountTarget,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "What the pull fetched, matched and wrote", body = PullReport),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 409, description = "Account not linked", body = crate::error::ProblemDetails),
    )
)]
pub async fn admin_sync_pull(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<SyncAccountTarget>,
) -> ApiResult<Json<PullReport>> {
    user.require(Permission::SyncAdminWrite).await?;
    let body = crate::me::sync_proxy(
        &state,
        &route::pull(req.provider.as_str()),
        &SyncRunRequest {
            user_id: req.user_id,
            policy: None,
        },
    )
    .await?;
    audit(
        &state,
        &user,
        "sync.pull",
        &format!("{}:{}", req.provider, req.user_id.as_uuid()),
        &serde_json::json!({}),
    )
    .await;
    Ok(body)
}

/// Force-push another user's linked account
///
/// Operator-forced push for another user's linked account.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/push",
    tag = ADMIN_SYNC_TAG,
    request_body = SyncAccountTarget,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "What the push considered and wrote", body = PushReport),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 409, description = "Account not linked", body = crate::error::ProblemDetails),
    )
)]
pub async fn admin_sync_push(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<SyncAccountTarget>,
) -> ApiResult<Json<PushReport>> {
    user.require(Permission::SyncAdminWrite).await?;
    let body = crate::me::sync_proxy(
        &state,
        &route::push(req.provider.as_str()),
        &SyncRunRequest {
            user_id: req.user_id,
            policy: None,
        },
    )
    .await?;
    audit(
        &state,
        &user,
        "sync.push",
        &format!("{}:{}", req.provider, req.user_id.as_uuid()),
        &serde_json::json!({}),
    )
    .await;
    Ok(body)
}

/// Force-unlink another user's account
///
/// Operator-forced unlink of another user's linked account.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/unlink",
    tag = ADMIN_SYNC_TAG,
    request_body = SyncAccountTarget,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Whether a link was removed", body = Removed),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn admin_sync_unlink(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<SyncAccountTarget>,
) -> ApiResult<Json<Removed>> {
    user.require(Permission::SyncAdminWrite).await?;
    let Json(removed): Json<Removed> = state
        .sync
        .delete(
            &route::link(req.provider.as_str()),
            &SyncUserRequest {
                user_id: req.user_id,
            },
        )
        .await?;
    audit(
        &state,
        &user,
        "sync.unlink",
        &format!("{}:{}", req.provider, req.user_id.as_uuid()),
        &serde_json::json!({ "removed": removed.removed }),
    )
    .await;
    Ok(Json(removed))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SyncMappingTarget {
    pub series_id: SeriesId,
    pub provider: String,
}

/// Clear a series↔external mapping
///
/// Removes a bad series↔external mapping; the next pull/push (or targeted push) re-resolves it
/// from scratch.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/mappings/clear",
    tag = ADMIN_SYNC_TAG,
    request_body = SyncMappingTarget,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Whether a mapping was actually removed", body = Removed),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn clear_sync_mapping(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<SyncMappingTarget>,
) -> ApiResult<Json<Removed>> {
    user.require(Permission::SyncAdminWrite).await?;
    let removed =
        tankovault_db::repo::sync::delete_mapping(&state.pool, req.series_id, &req.provider)
            .await?;
    audit(
        &state,
        &user,
        "sync.mapping.clear",
        &format!("{}:{}", req.provider, req.series_id.as_uuid()),
        &serde_json::json!({ "removed": removed }),
    )
    .await;
    Ok(Json(Removed { removed }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpsertMapping {
    pub series_id: SeriesId,
    pub provider: String,
    pub external_id: String,
}

/// Create or correct a series↔external mapping
///
/// Manually creates or corrects a series↔external mapping (design: admin Sync console tab).
/// Lets an operator fix a wrong external id or add a missing one by hand from the per-series
/// "manga info" editor and the assign queue.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/mappings",
    tag = ADMIN_SYNC_TAG,
    request_body = UpsertMapping,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Acknowledged", body = Ack),
        (status = 400, description = "provider or external_id is empty", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn upsert_sync_mapping(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<UpsertMapping>,
) -> ApiResult<Json<Ack>> {
    user.require(Permission::SyncAdminWrite).await?;
    let provider = req.provider.trim();
    let external_id = req.external_id.trim();
    if provider.is_empty() || external_id.is_empty() {
        return Err(ApiError::BadRequest(
            "provider and external_id are required".to_owned(),
        ));
    }
    tankovault_db::repo::sync::upsert_mapping(
        &state.pool,
        req.series_id,
        provider,
        external_id,
        tankovault_db::repo::sync::MappingOrigin::Operator,
    )
    .await?;
    audit(
        &state,
        &user,
        "sync.mapping.upsert",
        &format!("{}:{}", provider, req.series_id.as_uuid()),
        &serde_json::json!({ "external_id": external_id }),
    )
    .await;
    Ok(Json(Ack::default()))
}

/// List a series' external mappings
///
/// Every external mapping recorded for one series, so the console can render a per-series
/// "manga info" panel showing what it is (and is not) synced to.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/series/{id}",
    tag = ADMIN_SYNC_TAG,
    params(("id" = SeriesId, Path, description = "Series id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Mappings for this series", body = Vec<tankovault_contracts::admin::SyncMappingView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_sync_mappings_for_series(
    State(state): State<AppState>,
    user: AuthUser,
    Path(series_id): Path<SeriesId>,
) -> ApiResult<Json<Vec<tankovault_contracts::admin::SyncMappingView>>> {
    user.require(Permission::SyncAdminRead).await?;
    let rows =
        tankovault_db::repo::sync::admin_list_mappings_for_series(&state.pool, series_id).await?;
    Ok(Json(rows.into_view()))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UnmappedQuery {
    /// External provider to check membership against (e.g. `anilist`).
    pub provider: String,
    /// Optional case-insensitive title filter.
    #[serde(default)]
    pub query: Option<String>,
}

/// List series without a mapping
///
/// The assign queue: canonical series without a mapping for the given provider, richest
/// first, so operators can review and hand-assign the ones the automatic matcher was not
/// confident enough to link.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/unmapped",
    tag = ADMIN_SYNC_TAG,
    params(UnmappedQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 100 unmapped series", body = Vec<tankovault_contracts::admin::UnmappedSeriesView>),
        (status = 400, description = "provider is empty", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_unmapped_series(
    State(state): State<AppState>,
    user: AuthUser,
    axum::extract::Query(q): axum::extract::Query<UnmappedQuery>,
) -> ApiResult<Json<Vec<tankovault_contracts::admin::UnmappedSeriesView>>> {
    user.require(Permission::SyncAdminRead).await?;
    let provider = q.provider.trim();
    if provider.is_empty() {
        return Err(ApiError::BadRequest("provider is required".to_owned()));
    }
    let rows = tankovault_db::repo::sync::admin_list_unmapped(
        &state.pool,
        provider,
        q.query.as_deref(),
        100,
    )
    .await?;
    Ok(Json(rows.into_view()))
}

/// List unmatched remote entries
///
/// The reverse assign queue: remote provider entries a pull fetched but the auto-matcher
/// could not confidently link to a local series, so an operator can reconcile **every**
/// loaded entry by hand (not just the confident matches).
#[utoipa::path(
    get,
    path = "/v1/admin/sync/unmatched",
    tag = ADMIN_SYNC_TAG,
    params(UnmappedQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 200 unmatched remote entries", body = Vec<tankovault_contracts::admin::RemoteEntryView>),
        (status = 400, description = "provider is empty", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_unmatched_remote(
    State(state): State<AppState>,
    user: AuthUser,
    axum::extract::Query(q): axum::extract::Query<UnmappedQuery>,
) -> ApiResult<Json<Vec<tankovault_contracts::admin::RemoteEntryView>>> {
    user.require(Permission::SyncAdminRead).await?;
    let provider = q.provider.trim();
    if provider.is_empty() {
        return Err(ApiError::BadRequest("provider is required".to_owned()));
    }
    let rows = tankovault_db::repo::sync::admin_list_unmatched_remote(
        &state.pool,
        provider,
        q.query.as_deref(),
        200,
    )
    .await?;
    Ok(Json(rows.into_view()))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SuggestQuery {
    /// The remote entry's title to match against the local catalogue.
    pub title: String,
    /// Optional local content-type token (`manga`/`manhwa`/…) to sharpen scoring.
    #[serde(default)]
    pub content_type: Option<String>,
    /// Optional release year to sharpen scoring.
    #[serde(default)]
    pub start_year: Option<i32>,
}

/// One ranked suggestion for the admin "match every loaded entry" screen: a local series the
/// matcher thinks the remote entry could be, with enough info (title, type, sources) to
/// eyeball it and its confidence `score` in `[0,1]`.
#[derive(Debug, Serialize, ToSchema)]
pub struct SuggestedMatch {
    pub series_id: Uuid,
    pub title: String,
    pub content_type: String,
    pub release_year: Option<i32>,
    pub source_count: i64,
    pub score: f32,
}

/// Suggest local matches for a remote entry
///
/// Ranks local catalogue series as likely matches for a fetched remote entry, so the operator gets
/// automatic suggestions instead of blind-searching. Uses the same trigram candidates as
/// auto-matching but returns the *full* ranked list (with scores), not only confident ones, so even
/// weak-but-plausible matches are offered.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/suggest",
    tag = ADMIN_SYNC_TAG,
    params(SuggestQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Up to 8 ranked suggestions, best score first", body = Vec<SuggestedMatch>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_suggestions(
    State(state): State<AppState>,
    user: AuthUser,
    axum::extract::Query(q): axum::extract::Query<SuggestQuery>,
) -> ApiResult<Json<Vec<SuggestedMatch>>> {
    user.require(Permission::SyncAdminRead).await?;
    let normalized = tankovault_domain::normalize_title(&q.title);
    if normalized.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let content_type = q
        .content_type
        .as_deref()
        .and_then(|c| tankovault_domain::ContentType::from_str(c).ok())
        .unwrap_or(tankovault_domain::ContentType::Unknown);

    let rows =
        tankovault_db::repo::sync::suggest_series_candidates(&state.pool, &normalized, 25).await?;
    let query = tankovault_matcher::Query {
        normalized_title: normalized,
        content_type,
        release_year: q.start_year,
        // This query shape carries no tag or author signal; an operator is eyeballing the
        // ranked list anyway, so scoring is title, type and year only.
        tags: Vec::new(),
        authors: Vec::new(),
    };
    let mut out: Vec<SuggestedMatch> = rows
        .into_iter()
        .map(|r| {
            let ct = tankovault_domain::ContentType::from_str(&r.content_type)
                .unwrap_or(tankovault_domain::ContentType::Unknown);
            let candidate = tankovault_matcher::Candidate {
                series_id: SeriesId::from_uuid(r.series_id),
                normalized_title: r.normalized_title,
                similarity: r.similarity,
                // No synonym list from `suggest_series_candidates`, so alias rules never fire;
                // the trigram query already searched `series_titles`, so ranking is unaffected.
                alt_normalized_titles: Vec::new(),
                source_titles: Vec::new(),
                canonical_listed: true,
                content_type: ct,
                release_year: r.release_year,
                tags: Vec::new(),
                authors: Vec::new(),
            };
            let score = tankovault_matcher::score(&query, &candidate);
            SuggestedMatch {
                series_id: r.series_id,
                title: r.title,
                content_type: r.content_type,
                release_year: r.release_year,
                source_count: r.source_count,
                score,
            }
        })
        .collect();
    // Best score first; the matcher can reorder relative to raw trigram similarity.
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(8);
    Ok(Json(out))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AssignRemoteEntry {
    pub user_id: UserId,
    pub provider: String,
    pub external_id: String,
    pub series_id: SeriesId,
}

/// Assign a remote entry to a local series
///
/// Hand-assigns a fetched remote entry to a local series. It records the mapping, imports the
/// entry onto the user's watchlist (status and progress from the stored snapshot) so the result
/// shows immediately, and clears it from the unmatched queue, with no fresh pull required.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/assign",
    tag = ADMIN_SYNC_TAG,
    request_body = AssignRemoteEntry,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Acknowledged", body = Ack),
        (status = 400, description = "Missing provider/external_id, no such remote entry, or the stored entry has an invalid status", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn assign_remote_entry(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<AssignRemoteEntry>,
) -> ApiResult<Json<Ack>> {
    user.require(Permission::SyncAdminWrite).await?;
    let provider = req.provider.trim();
    let external_id = req.external_id.trim();
    if provider.is_empty() || external_id.is_empty() {
        return Err(ApiError::BadRequest(
            "provider and external_id are required".to_owned(),
        ));
    }

    let snapshot = tankovault_db::repo::sync::get_remote_entry(
        &state.pool,
        req.user_id,
        provider,
        external_id,
    )
    .await?
    .ok_or_else(|| ApiError::BadRequest("no such remote entry".to_owned()))?;
    let status = WatchStatus::from_str(&snapshot.status)
        .map_err(|_| ApiError::BadRequest("stored entry has an invalid status".to_owned()))?;

    tankovault_db::repo::sync::upsert_mapping(
        &state.pool,
        req.series_id,
        provider,
        external_id,
        tankovault_db::repo::sync::MappingOrigin::Operator,
    )
    .await?;
    tankovault_db::repo::tracking::watchlist_set_status(
        &state.pool,
        req.user_id,
        req.series_id,
        status,
    )
    .await?;
    tankovault_db::repo::tracking::progress_set(
        &state.pool,
        req.user_id,
        req.series_id,
        snapshot.progress,
    )
    .await?;
    tankovault_db::repo::sync::mark_remote_entry_matched(
        &state.pool,
        req.user_id,
        provider,
        external_id,
        req.series_id,
    )
    .await?;

    audit(
        &state,
        &user,
        "sync.remote.assign",
        &format!("{provider}:{external_id}"),
        &serde_json::json!({
            "series_id": req.series_id.as_uuid(),
            "user_id": req.user_id.as_uuid(),
        }),
    )
    .await;
    Ok(Json(Ack::default()))
}

/// What the tokenless metadata-enrichment sweep is doing, or last did.
///
/// The `AniList` side of the sync service does two unrelated things: reconciling a *user's*
/// list (visible per account above) and walking the *catalogue* asking for metadata nobody's
/// account is involved in. This view covers the second, which fills in cover art, descriptions,
/// tags and release years.
#[derive(Debug, Serialize, ToSchema)]
pub struct EnrichmentSweepView {
    /// Whether a sweep is in flight. Advisory: the sweep is idempotent per series and does not
    /// take a claim, so this says "one is running", not "one may not start".
    pub running: bool,
    /// RFC 3339. When the current or most recent sweep started.
    #[schema(example = "2026-08-06T02:00:00Z")]
    pub started_at: Option<String>,
    /// RFC 3339. When the most recent sweep ended; absent while one is running.
    #[schema(example = "2026-08-06T02:04:00Z")]
    pub finished_at: Option<String>,
    /// Series examined. Written as the sweep advances, so this is progress while `running`.
    pub scanned: i32,
    /// Series an upstream provider resolved and supplied metadata for.
    pub enriched: i32,
    /// Series no public provider could resolve. A high figure beside a low `enriched` is the
    /// signal that titles are not matching upstream, not that the sweep is broken.
    pub unresolved: i32,
    /// How the last sweep ended when it ended badly, including the case where no registered
    /// provider offers public metadata at all.
    pub error: Option<String>,
    pub series_total: i64,
    /// Series the sweep has never attempted. These lead every work list, so a figure that does
    /// not fall between two reads means the sweep is not running.
    pub never_checked: i64,
    /// Series attempted in the last 24 hours: how much ground the recent runs covered.
    pub checked_last_day: i64,
}

/// Get metadata enrichment status
///
/// What the catalogue-wide `AniList` enrichment sweep did on its last run, how far it has got
/// through the catalogue, and its progress if one is running now.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/enrichment",
    tag = ADMIN_SYNC_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The sweep's current state", body = EnrichmentSweepView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn enrichment_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<EnrichmentSweepView>> {
    user.require(Permission::SyncAdminRead).await?;

    let sweep = tankovault_db::repo::catalog::read_sweep_state(&state.pool).await?;
    let coverage = tankovault_db::repo::catalog::read_sweep_coverage(&state.pool).await?;

    let rfc3339 = |at: Option<time::OffsetDateTime>| {
        at.and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
    };

    Ok(Json(EnrichmentSweepView {
        running: sweep.running,
        started_at: rfc3339(sweep.started_at),
        finished_at: rfc3339(sweep.finished_at),
        scanned: sweep.scanned,
        enriched: sweep.enriched,
        unresolved: sweep.unresolved,
        error: sweep.error,
        series_total: coverage.series_total,
        never_checked: coverage.never_checked,
        checked_last_day: coverage.checked_last_day,
    }))
}

/// The body that starts a mapping re-verification.
#[derive(Debug, Deserialize, ToSchema)]
pub struct MappingReverifyStart {
    /// Reports the failing mappings without removing them. Review a dry run before a real one.
    pub dry_run: bool,
}

/// What the re-verification of stored `AniList` mappings is doing, or last did.
#[derive(Debug, Serialize, ToSchema)]
pub struct MappingReverifyView {
    /// Whether a run holds the claim. Only one runs at a time.
    pub running: bool,
    /// Whether the current or last run only reported.
    pub dry_run: bool,
    /// RFC 3339. When the current or last run started.
    #[schema(example = "2026-10-19T02:00:00Z")]
    pub started_at: Option<String>,
    /// RFC 3339. When the last run ended; absent while one is running.
    #[schema(example = "2026-10-19T05:30:00Z")]
    pub finished_at: Option<String>,
    /// Mappings looked up so far.
    pub checked: i32,
    /// Of those, the ones whose record does not identify their series.
    pub failed: i32,
    /// Of the failed, the ones removed and blocked. Zero on a dry run.
    pub removed: i32,
    /// Lookups that errored. Those mappings were left as they were.
    pub unreachable: i32,
    /// The failing mappings of the last finished run, at most 1,000.
    pub failures: Vec<tankovault_contracts::sync::MappingReverifyFailure>,
    /// How the last run ended when it ended badly.
    pub error: Option<String>,
}

/// Get mapping re-verification status
///
/// The current or last re-verification of stored `AniList` mappings, with the mappings it
/// refused.
#[utoipa::path(
    get,
    path = "/v1/admin/sync/mappings/reverify",
    tag = ADMIN_SYNC_TAG,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The run's current state", body = MappingReverifyView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn mapping_reverify_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<MappingReverifyView>> {
    user.require(Permission::SyncAdminRead).await?;
    let run = tankovault_db::repo::sync::reverify_state(&state.pool).await?;
    let rfc3339 = |at: Option<time::OffsetDateTime>| {
        at.and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
    };
    // Written by this deployment's sync service only; a row it cannot read is reported as an
    // empty list instead of failing the whole view.
    let failures = serde_json::from_value(run.failures).unwrap_or_default();
    Ok(Json(MappingReverifyView {
        running: run.running,
        dry_run: run.dry_run,
        started_at: rfc3339(run.started_at),
        finished_at: rfc3339(run.finished_at),
        checked: run.counts.checked,
        failed: run.counts.failed,
        removed: run.counts.removed,
        unreachable: run.counts.unreachable,
        failures,
        error: run.error,
    }))
}

/// Re-verify stored mappings
///
/// Re-fetches every stored `AniList` mapping by id and refuses the ones whose record is not a
/// library format (a light novel) or whose titles do not identify the series. A refused
/// mapping is removed and blocked, so reconciliation does not write it back. Runs in the
/// background at `AniList`'s rate limit; follow it with the status endpoint.
#[utoipa::path(
    post,
    path = "/v1/admin/sync/mappings/reverify",
    tag = ADMIN_SYNC_TAG,
    request_body = MappingReverifyStart,
    security(("bearer_auth" = [])),
    responses(
        (status = 202, description = "The run started", body = Ack),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 409, description = "A run is already in flight", body = crate::error::ProblemDetails),
    )
)]
pub async fn start_mapping_reverify(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<MappingReverifyStart>,
) -> ApiResult<(axum::http::StatusCode, Json<Ack>)> {
    user.require(Permission::SyncAdminWrite).await?;
    let Json(started): Json<tankovault_contracts::sync::MappingReverifyStarted> = state
        .sync
        .post(
            route::REVERIFY_MAPPINGS,
            &tankovault_contracts::sync::MappingReverifyRequest {
                dry_run: req.dry_run,
                actor: Some(user.user_id),
            },
        )
        .await?;
    if !started.started {
        return Err(ApiError::Conflict(
            "a mapping re-verification is already running".to_owned(),
        ));
    }
    audit(
        &state,
        &user,
        "sync.mapping.reverify",
        "sync_mappings",
        &serde_json::json!({ "dry_run": req.dry_run }),
    )
    .await;
    Ok((axum::http::StatusCode::ACCEPTED, Json(Ack::default())))
}
