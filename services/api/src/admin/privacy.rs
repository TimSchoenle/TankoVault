//! Owns the operator side of the data-subject request queue: triage, fulfilment and the record of
//! how each request was answered. Duplicates [`crate::me::privacy`] deliberately, since these
//! act on another person's account under separately audited permissions.

use super::users::{guard_not_last_administrator, guard_not_super_user};
use crate::audit::{audit, audit_erased_actor, audit_failure};
use crate::erasure_jobs::{self, Erasure, Filter};
use crate::error::{ApiError, ApiResult};
use crate::openapi::ADMIN_PRIVACY_TAG;
use crate::state::{AppState, AuthUser};
use crate::views::{IntoStored, IntoView};
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tankovault_contracts::admin::{AdminErasureJobView, AdminPrivacyRequestView};
use tankovault_contracts::me::{
    ErasureJobStatus, ErasureJobView, ExportJobView, PrivacyRequestStatus,
    ProcessingRestrictionView,
};
use tankovault_db::repo::gdpr::RequestKind;
use tankovault_db::repo::privacy::erasure::Origin;
use tankovault_db::repo::privacy::restrictions;
use tankovault_domain::{Feature, Permission, ProcessingPurpose, UserId};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Queue page size. The queue is a work list, not an archive; an operator who needs the full
/// history reads the audit trail.
const QUEUE_LIMIT: i64 = 200;

#[derive(Debug, Deserialize, IntoParams)]
pub struct QueueQuery {
    /// Show only unresolved requests. Defaults to `true`: the queue's job is the work
    /// outstanding, and resolved requests are the compliance record behind it.
    #[serde(default)]
    pub include_resolved: bool,
}

/// The request `id` as the queue shows it.
async fn request_view(state: &AppState, id: Uuid) -> ApiResult<AdminPrivacyRequestView> {
    let row = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
    let subject = row.user_id;
    let mut views = [row.into_view()];
    attach_export_jobs(state, &mut views).await?;
    let [mut view] = views;
    if let Some(subject) = subject {
        let request = id.to_string();
        view.restrictions =
            restrictions::history(&state.export_jobs.store, UserId::from_uuid(subject))
                .await?
                .iter()
                .filter(|r| r.external_ref.as_deref() == Some(request.as_str()))
                .filter_map(crate::views::restriction_view)
                .collect();
    }
    Ok(view)
}

/// Adds each request's newest export job and erasure job.
async fn attach_export_jobs(
    state: &AppState,
    views: &mut [AdminPrivacyRequestView],
) -> ApiResult<()> {
    let ids: Vec<Uuid> = views.iter().map(|view| view.request.id).collect();
    let mut jobs = state.export_jobs.for_requests(&ids).await?;
    let mut erasures = erasure_jobs::for_requests(state, &ids).await?;
    for view in views {
        view.export_job = jobs.remove(&view.request.id);
        view.erasure_job = erasures.remove(&view.request.id);
    }
    Ok(())
}

/// List data-subject requests
///
/// The privacy queue, most urgent first: open requests ordered by their Art. 12(3) deadline,
/// each flagged if that deadline has passed.
#[utoipa::path(
    get,
    path = "/v1/admin/privacy/requests",
    tag = ADMIN_PRIVACY_TAG,
    params(QueueQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The request queue", body = Vec<AdminPrivacyRequestView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_privacy_queue(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<QueueQuery>,
) -> ApiResult<Json<Vec<AdminPrivacyRequestView>>> {
    user.require(Permission::PrivacyRead).await?;
    let rows = tankovault_db::repo::gdpr::list_admin(&state.pool, !q.include_resolved, QUEUE_LIMIT)
        .await?;
    let mut views: Vec<AdminPrivacyRequestView> = rows.into_view();
    attach_export_jobs(&state, &mut views).await?;
    Ok(Json(views))
}

/// Claim a data-subject request
///
/// Takes ownership of a pending request so two operators do not work the same one. Refuses if
/// somebody already claimed it, instead of silently taking it over.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/requests/{id}/claim",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The claimed request", body = AdminPrivacyRequestView),
        (status = 409, description = "already claimed or already resolved", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request", body = crate::error::ProblemDetails),
    )
)]
pub async fn claim_privacy_request(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AdminPrivacyRequestView>> {
    user.require(Permission::PrivacyWrite).await?;

    if !tankovault_db::repo::gdpr::claim(&state.pool, id, user.user_id).await? {
        // Distinguish "gone" from "someone got there first": the second is a normal race
        // between two operators opening the same queue, and saying so is more useful than 404.
        let _ = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
        return Err(ApiError::Conflict(
            "this request has already been claimed or resolved".to_owned(),
        ));
    }

    audit(
        &state,
        &user,
        "privacy.request.claim",
        &id.to_string(),
        &serde_json::json!({}),
    )
    .await;
    Ok(Json(request_view(&state, id).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResolveRequest {
    /// How it ends. Only `completed` and `rejected` are operator decisions; `cancelled` belongs
    /// to the subject and is refused here.
    pub status: PrivacyRequestStatus,
    /// What was done, or, for a rejection, why.
    ///
    /// Mandatory on a rejection: Art. 12(4) obliges the controller to give reasons for refusing
    /// to act, so a rejection without one is not a lawful response.
    #[serde(default)]
    pub note: Option<String>,
    /// For a restriction or objection completed: the processing it stops. Required then, and
    /// refused for any other request. The request's resolution and these restrictions are
    /// recorded together or not at all.
    #[serde(default)]
    pub purposes: Vec<ProcessingPurpose>,
}

/// Resolve a data-subject request
///
/// Marks a request completed or rejected. Only transitions out of an open state, so a
/// resolution cannot be recorded twice or rewritten later.
///
/// Does **not** perform the underlying action: completing an erasure request does not erase.
/// Fulfilment is [`fulfil_erasure`] and [`export_subject_data`], each with its own permission,
/// so "we said we did it" and "we did it" are separate records.
///
/// The exception is a restriction or objection: completing one requires `purposes`, and puts
/// those restrictions in force in the same transaction as the resolution. An objection to
/// `recsys.profiling` also deletes the recommendation data derived from the subject's reading.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/requests/{id}/resolve",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    request_body = ResolveRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The resolved request", body = AdminPrivacyRequestView),
        (status = 400, description = "invalid target status, or a rejection with no reason", body = crate::error::ProblemDetails),
        (status = 409, description = "the request was already resolved", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request", body = crate::error::ProblemDetails),
    )
)]
pub async fn resolve_privacy_request(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ResolveRequest>,
) -> ApiResult<Json<AdminPrivacyRequestView>> {
    user.require(Permission::PrivacyWrite).await?;

    if !matches!(
        body.status,
        PrivacyRequestStatus::Completed | PrivacyRequestStatus::Rejected
    ) {
        return Err(ApiError::BadRequest(
            "a request can only be resolved as completed or rejected".to_owned(),
        ));
    }

    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(note) = note {
        crate::auth::validate_free_text("note", note)?;
    }
    if body.status == PrivacyRequestStatus::Rejected && note.is_none() {
        return Err(ApiError::BadRequest(
            "a rejection must state its reasons (GDPR Art. 12(4))".to_owned(),
        ));
    }

    let request = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
    let restricts = matches!(
        request.request.kind,
        RequestKind::Restriction | RequestKind::Objection
    );
    let mut purposes = body.purposes.clone();
    purposes.sort_unstable();
    purposes.dedup();
    if body.status == PrivacyRequestStatus::Completed && restricts {
        if purposes.is_empty() {
            return Err(ApiError::BadRequest(
                "completing a restriction or objection names the purposes it stops".to_owned(),
            ));
        }
        let resolution = restrictions::Resolution {
            request: id,
            operator: user.user_id,
            note,
            purposes: &purposes,
        };
        match restrictions::resolve_with_restrictions(
            &state.export_jobs.store,
            &resolution,
            time::OffsetDateTime::now_utc(),
        )
        .await?
        {
            restrictions::ResolveOutcome::Resolved(_) => {}
            restrictions::ResolveOutcome::AlreadyResolved => {
                return Err(ApiError::Conflict(
                    "this request has already been resolved".to_owned(),
                ));
            }
            restrictions::ResolveOutcome::NotApplicable => {
                return Err(ApiError::BadRequest(
                    "the subject of this request no longer exists".to_owned(),
                ));
            }
        }
    } else {
        if !purposes.is_empty() {
            return Err(ApiError::BadRequest(
                "purposes are only recorded when completing a restriction or objection".to_owned(),
            ));
        }
        if !tankovault_db::repo::gdpr::resolve(
            &state.pool,
            id,
            body.status.into_stored(),
            Some(user.user_id),
            note,
        )
        .await?
        {
            return Err(ApiError::Conflict(
                "this request has already been resolved".to_owned(),
            ));
        }
    }

    audit(
        &state,
        &user,
        "privacy.request.resolve",
        &id.to_string(),
        &serde_json::json!({ "status": body.status, "note": note, "purposes": purposes }),
    )
    .await;
    Ok(Json(request_view(&state, id).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LiftRestrictionRequest {
    /// Why the restriction ends. Mandatory: the subject is shown it before the lift takes
    /// effect.
    pub note: String,
}

/// Lift a restriction of processing
///
/// Tells the subject now, with the reason, and lifts the restriction once the notice period
/// (`privacy.restriction_lift_notice_days`) has passed: GDPR Art. 18(3) requires the subject to
/// be informed before a restriction is lifted. Until then the restriction stays in force and
/// shows its `lift_due_at`.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/restrictions/{id}/lift",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Restriction id")),
    request_body = LiftRestrictionRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The restriction, with its lift scheduled", body = ProcessingRestrictionView),
        (status = 400, description = "no reason given", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such restriction in force, or its lift is already scheduled", body = crate::error::ProblemDetails),
    )
)]
pub async fn lift_restriction(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<LiftRestrictionRequest>,
) -> ApiResult<Json<ProcessingRestrictionView>> {
    user.require(Permission::PrivacyWrite).await?;
    let note = body.note.trim();
    if note.is_empty() {
        return Err(ApiError::BadRequest(
            "a lift states its reason: the subject is told it first (GDPR Art. 18(3))".to_owned(),
        ));
    }
    crate::auth::validate_free_text("note", note)?;
    let notice =
        time::Duration::try_from(state.export_jobs.lift_notice).map_err(|_| ApiError::Internal)?;
    let now = time::OffsetDateTime::now_utc();
    let due = now + notice;
    let outcome = restrictions::schedule_lift(
        &state.export_jobs.store,
        tabula_core::RestrictionId::from_uuid(id),
        note,
        due,
        now,
    )
    .await?;
    let restrictions::LiftOutcome::Scheduled(restriction) = outcome else {
        return Err(ApiError::NotFound);
    };
    audit(
        &state,
        &user,
        "privacy.restriction.lift",
        &id.to_string(),
        &serde_json::json!({
            "purpose": restriction.purpose.as_str(),
            "lift_due_at": due.unix_timestamp(),
            "note": note,
        }),
    )
    .await;
    crate::views::restriction_view(&restriction)
        .map(Json)
        .ok_or(ApiError::Internal)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ExtendRequest {
    /// The new deadline, RFC 3339.
    #[schema(value_type = String)]
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: time::OffsetDateTime,
    /// Why an extension is needed. Art. 12(3) requires the subject to be told of the extension
    /// and its reasons, so recording one is part of taking it.
    pub reason: String,
}

/// Extend a request's deadline
///
/// Art. 12(3) allows up to two further months for complex requests. Only moves a deadline
/// later: the subject has been told a date, and a controller shortening its own window after
/// the fact is not an extension.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/requests/{id}/extend",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    request_body = ExtendRequest,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The request with its new deadline", body = AdminPrivacyRequestView),
        (status = 400, description = "the request is resolved, or the new date is not later", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request", body = crate::error::ProblemDetails),
    )
)]
pub async fn extend_privacy_request(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ExtendRequest>,
) -> ApiResult<Json<AdminPrivacyRequestView>> {
    user.require(Permission::PrivacyWrite).await?;

    let reason = body.reason.trim();
    if reason.is_empty() {
        return Err(ApiError::BadRequest(
            "an extension must state its reasons (GDPR Art. 12(3))".to_owned(),
        ));
    }
    crate::auth::validate_free_text("reason", reason)?;

    if !tankovault_db::repo::gdpr::extend_due(&state.pool, id, body.due_at).await? {
        let _ = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
        return Err(ApiError::BadRequest(
            "the request is already resolved, or the new deadline is not later than the current one"
                .to_owned(),
        ));
    }

    audit(
        &state,
        &user,
        "privacy.request.extend",
        &id.to_string(),
        &serde_json::json!({ "due_at": body.due_at, "reason": reason }),
    )
    .await;
    Ok(Json(request_view(&state, id).await?))
}

/// Export a subject's data for a request
///
/// Produces the same document as the subject's own export, for delivery in answer to an access
/// (Art. 15) or portability (Art. 20) request.
///
/// Gated on [`Permission::PrivacyExport`], not `privacy.write`, and audited under its own
/// action: this is the one operation in the queue that *discloses* another person's entire
/// record, and it needs to be separately grantable and separately searchable afterwards.
///
/// Refused for request kinds that are not about disclosure: an erasure request is not a licence
/// to read the account first. Refused once the request is resolved, so answering one access
/// request is not a standing licence to re-read the account.
#[utoipa::path(
    get,
    path = "/v1/admin/privacy/requests/{id}/export",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The subject's complete personal-data export", body = serde_json::Value),
        (status = 400, description = "this request kind does not call for an export", body = crate::error::ProblemDetails),
        (status = 409, description = "the request was already resolved", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request, or its subject no longer exists", body = crate::error::ProblemDetails),
    )
)]
pub async fn export_subject_data(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    user.require(Permission::PrivacyExport).await?;

    let request = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
    if !request.request.kind.needs_export() {
        return Err(ApiError::BadRequest(
            "this request is not an access or portability request".to_owned(),
        ));
    }
    if !request.request.status.is_open() {
        return Err(ApiError::Conflict(
            "this request has already been resolved".to_owned(),
        ));
    }
    // A missing subject means the account is gone, which for a completed erasure is the
    // expected end state, not an error in this system.
    let subject = request
        .user_id
        .map(UserId::from_uuid)
        .ok_or(ApiError::NotFound)?;

    let export = tankovault_db::repo::privacy::export_user_data(&state.pool, subject).await?;

    audit(
        &state,
        &user,
        "privacy.subject.export",
        &id.to_string(),
        &serde_json::json!({ "subject_id": subject.as_uuid(), "kind": request.request.kind }),
    )
    .await;
    tracing::info!(
        request_id = %id,
        actor = %user.user_id.as_uuid(),
        "personal data exported to fulfil a data-subject request"
    );

    let filename = format!("tankovault-export-{}.json", subject.as_uuid());
    let mut response = Json(export).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

/// Start an export job for a request
///
/// Starts a background export of the request's subject, for an access (Art. 15) or portability
/// (Art. 20) request. The operator receives the job only, never the subject's data: the export is
/// delivered to the subject's own account. Same permission and the same refusals as
/// [`export_subject_data`]; the job's deadline is the request's Art. 12(3) deadline.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/requests/{id}/export-job",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 202, description = "The started job", body = ExportJobView),
        (status = 400, description = "this request kind does not call for an export", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request, its subject no longer exists, or background export jobs are switched off", body = crate::error::ProblemDetails),
        (status = 409, description = "the request was already resolved, or its subject already has an export job queued or running", body = crate::error::ProblemDetails),
    )
)]
pub async fn start_subject_export_job(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<ExportJobView>)> {
    user.require(Permission::PrivacyExport).await?;

    let request = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
    if !request.request.kind.needs_export() {
        return Err(ApiError::BadRequest(
            "this request is not an access or portability request".to_owned(),
        ));
    }
    if !request.request.status.is_open() {
        return Err(ApiError::Conflict(
            "this request has already been resolved".to_owned(),
        ));
    }
    let subject = request
        .user_id
        .map(UserId::from_uuid)
        .ok_or(ApiError::NotFound)?;

    let job = state
        .export_jobs
        .start(subject, id.to_string(), Some(request.request.due_at))
        .await?;

    audit(
        &state,
        &user,
        "privacy.subject.export_job",
        &id.to_string(),
        &serde_json::json!({
            "subject_id": subject.as_uuid(),
            "kind": request.request.kind,
            "job_id": job.id,
        }),
    )
    .await;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FulfilErasure {
    /// The subject's username, typed back as confirmation.
    pub confirm_username: String,
}

/// Carry out an erasure request
///
/// Erases the subject's account and everything it owns, then resolves the request as completed
/// in the same call, so the compliance record cannot end up saying an erasure was done when it
/// was not, or the reverse.
///
/// Requires [`Permission::UsersDelete`] as well as [`Permission::PrivacyWrite`]: working the
/// privacy queue and being able to destroy an account are separate authorities, and this is the
/// one action that needs both.
///
/// Refuses the deployment's super user and the last administrator, as administrative erasure does.
///
/// With `privacy.async_erasure` on, the account is frozen at once and erased by a background
/// job, and the answer is `202` with that job. The request stays open until the job finalises,
/// which resolves it in the transaction that deletes the account.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/requests/{id}/fulfil-erasure",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Request id")),
    request_body = FulfilErasure,
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The completed request (`privacy.async_erasure` off)", body = AdminPrivacyRequestView),
        (status = 202, description = "Account frozen and its erasure queued (`privacy.async_erasure` on)", body = ErasureJobView),
        (status = 409, description = "the request was already resolved, or the account is frozen with no erasure running", body = crate::error::ProblemDetails),
        (status = 400, description = "not an erasure request, the confirmation did not match, or the subject is the super user or the last administrator", body = crate::error::ProblemDetails),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such request, or its subject no longer exists", body = crate::error::ProblemDetails),
    )
)]
pub async fn fulfil_erasure(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<FulfilErasure>,
) -> ApiResult<Response> {
    user.require_all(&[Permission::PrivacyWrite, Permission::UsersDelete])
        .await?;

    let request = tankovault_db::repo::gdpr::get_admin(&state.pool, id).await?;
    if !request.request.kind.is_erasure() {
        return Err(ApiError::BadRequest(
            "this is not an erasure request".to_owned(),
        ));
    }
    if !request.request.status.is_open() {
        return Err(ApiError::Conflict(
            "this request has already been resolved".to_owned(),
        ));
    }
    let subject = request
        .user_id
        .map(UserId::from_uuid)
        .ok_or(ApiError::NotFound)?;
    guard_not_super_user(&state, &user, subject, "privacy.request.fulfil_erasure").await?;
    guard_not_last_administrator(&state, &user, subject, "privacy.request.fulfil_erasure").await?;

    let account = tankovault_db::repo::users::get(&state.pool, subject).await?;
    if body.confirm_username.trim() != account.username {
        return Err(ApiError::BadRequest(
            "confirmation did not match the subject's username".to_owned(),
        ));
    }

    state.export_jobs.end_all(subject).await?;

    // The attempt is recorded before erasing, with its actor: an operator fulfilling their own
    // request has no row left to point at afterwards, and a crash must not hide it.
    let detail =
        serde_json::json!({ "subject_id": subject.as_uuid(), "username": account.username });
    let action = "privacy.request.fulfil_erasure";
    let attempt = "privacy.request.fulfil_erasure.attempt";
    audit(&state, &user, attempt, &id.to_string(), &detail).await;
    if state.features.is_enabled(Feature::PrivacyAsyncErasure) {
        let erasure = Erasure {
            subject,
            refuse_self: false,
            request: Some(id),
            deadline: Some(request.request.due_at),
            origin: Origin::Request,
            reauthorize: false,
        };
        let job = erasure_jobs::freeze(&state, &user, erasure).await?;
        tracing::info!(
            request_id = %id,
            actor = %user.user_id.as_uuid(),
            job = %job.id,
            "account frozen for erasure to fulfil a data-subject request"
        );
        return Ok((StatusCode::ACCEPTED, Json(job)).into_response());
    }
    if let Err(error) = resolve_and_erase(&state, id, subject, user.user_id).await {
        let detail = serde_json::json!({ "reason": "erasure_failed" });
        audit_failure(&state, &user, action, &id.to_string(), &detail).await;
        return Err(error);
    }
    state.export_jobs.end_all_after_erasure(subject).await;
    if subject == user.user_id {
        audit_erased_actor(&state, action, &id.to_string(), &detail).await;
    } else {
        audit(&state, &user, action, &id.to_string(), &detail).await;
    }
    tracing::info!(
        request_id = %id,
        actor = %user.user_id.as_uuid(),
        "account erased to fulfil a data-subject request"
    );

    Ok(Json(request_view(&state, id).await?).into_response())
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ErasureJobsQuery {
    /// Only jobs in this status.
    #[serde(default)]
    #[param(value_type = Option<String>)]
    pub status: Option<ErasureJobStatus>,
    /// Only jobs past their request's deadline and not completed.
    #[serde(default)]
    pub overdue: bool,
}

/// List erasure jobs
///
/// The background erasure jobs, newest first, each with its progress and, for one that fulfils
/// a request, the request's deadline and whether it has passed.
#[utoipa::path(
    get,
    path = "/v1/admin/privacy/jobs",
    tag = ADMIN_PRIVACY_TAG,
    params(ErasureJobsQuery),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The erasure jobs", body = Vec<AdminErasureJobView>),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "background erasure jobs are switched off", body = crate::error::ProblemDetails),
    )
)]
pub async fn list_erasure_jobs(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<ErasureJobsQuery>,
) -> ApiResult<Json<Vec<AdminErasureJobView>>> {
    user.require(Permission::PrivacyRead).await?;
    let filter = Filter {
        status: q.status,
        overdue: q.overdue,
    };
    Ok(Json(erasure_jobs::list(&state, filter).await?))
}

/// Read an erasure job
///
/// One erasure job with every step: the plan, each section's erasure by level, the
/// verification and the finalise.
#[utoipa::path(
    get,
    path = "/v1/admin/privacy/jobs/{id}",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Job id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The job", body = AdminErasureJobView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such erasure job, or background erasure jobs are switched off", body = crate::error::ProblemDetails),
    )
)]
pub async fn get_erasure_job(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AdminErasureJobView>> {
    user.require(Permission::PrivacyRead).await?;
    erasure_jobs::detail(&state, id)
        .await?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

/// Retry a failed erasure job
///
/// Runs a failed erasure again from the steps that did not finish. The account stays frozen
/// while it waits; an erasure is never rolled back to an active account.
///
/// Requires [`Permission::UsersDelete`] as well as [`Permission::PrivacyWrite`], like starting an
/// erasure from the queue.
#[utoipa::path(
    post,
    path = "/v1/admin/privacy/jobs/{id}/retry",
    tag = ADMIN_PRIVACY_TAG,
    params(("id" = Uuid, Path, description = "Job id")),
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "The job, queued again", body = AdminErasureJobView),
        (status = 401, description = "authentication required", body = crate::error::ProblemDetails),
        (status = 403, description = "no second factor is enrolled, a step-up is required, or the caller does not hold the required permission", body = crate::error::ProblemDetails),
        (status = 404, description = "no such erasure job, or background erasure jobs are switched off", body = crate::error::ProblemDetails),
        (status = 409, description = "the job has not failed", body = crate::error::ProblemDetails),
    )
)]
pub async fn retry_erasure_job(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AdminErasureJobView>> {
    user.require_all(&[Permission::PrivacyWrite, Permission::UsersDelete])
        .await?;
    if !erasure_jobs::retry(&state, id).await? {
        return Err(ApiError::Conflict(
            "only a failed job can be retried".to_owned(),
        ));
    }
    audit(
        &state,
        &user,
        "privacy.erasure.retried",
        &id.to_string(),
        &serde_json::json!({}),
    )
    .await;
    erasure_jobs::detail(&state, id)
        .await?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

/// One transaction, so a failed erasure leaves the request open. Locks the account first, as the
/// administrative erasure does, or the two deadlock.
async fn resolve_and_erase(
    state: &AppState,
    request: Uuid,
    subject: UserId,
    operator: UserId,
) -> ApiResult<()> {
    let mut tx = tankovault_db::begin(&state.pool).await?;
    crate::session_host::lock_sessions(&state.sessions, &mut tx, subject).await?;
    // Resolve before erasing: erasure nulls the request's `user_id`, so resolving afterward
    // would record the outcome against a row whose subject link is already gone.
    let resolved = tankovault_db::repo::gdpr::resolve(
        &mut *tx,
        request,
        PrivacyRequestStatus::Completed.into_stored(),
        Some(operator),
        Some("erasure carried out"),
    )
    .await?;
    if !resolved {
        return Err(ApiError::Conflict(
            "this request has already been resolved".to_owned(),
        ));
    }
    if !tankovault_db::repo::privacy::erase_user(&mut *tx, subject).await? {
        return Err(ApiError::NotFound);
    }
    tankovault_db::commit(tx).await?;
    Ok(())
}
