//! Owns the subject's side of an export: tabula-axum's router under [`PREFIX`], signed in, stepped
//! up and audited the way every other `/v1/me` route is.
//!
//! The router's download route carries its credential in the path; the shared HTTP stack
//! redacts every path under
//! [`EXPORT_DOWNLOAD_PREFIX`](tankovault_service::http::EXPORT_DOWNLOAD_PREFIX), which is this
//! prefix's `downloads/`.

use std::sync::Arc;

use async_trait::async_trait;
use axum::Router;
use axum::extract::{FromRequestParts as _, MatchedPath, Request, State};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use tabula_axum::{
    Audit, Authenticate, Authorize, Caller, Denied, Operation, RequestApi, RequestEvent,
    Unauthenticated,
};
use tabula_core::SubjectRef;
use tankovault_service::audit::{AuditEvent, AuditSink};
use uuid::Uuid;

use crate::error::ApiError;
use crate::state::{AppState, AuthUser, ClientContext};

/// Where the router is mounted.
pub const PREFIX: &str = "/v1/privacy";

/// The signed-in caller, admitted once per request by [`admit`] and read by the hooks below.
#[derive(Clone)]
struct Admitted(Arc<AuthUser>);

/// The router, mounted at [`PREFIX`], with the host's sign-in, step-up and audit log.
pub(crate) fn router(state: AppState, requests: RequestApi) -> Router {
    let audit = Arc::new(HostAudit {
        sink: Arc::clone(&state.audit),
    });
    let api = requests
        .with_authorize(Arc::new(StepUp {
            pool: state.pool.clone(),
        }))
        .with_audit(audit)
        .router()
        .route_layer(axum::middleware::from_fn_with_state(state, admit));
    Router::new().nest(PREFIX, api)
}

/// Reads the session the way [`AuthUser`] does on every other route, so a stale token, a
/// suspended account or a missing second factor is refused with the same answer the client
/// already handles. The download is exempt: its ticket is the credential.
async fn admit(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let (mut parts, body) = request.into_parts();
    let download = parts
        .extensions
        .get::<MatchedPath>()
        .is_some_and(|path| path.as_str().ends_with("/downloads/{ticket}"));
    if !download {
        match AuthUser::from_request_parts(&mut parts, &state).await {
            Ok(user) => {
                parts.extensions.insert(Admitted(Arc::new(user)));
            }
            Err(refused) => return refused.into_response(),
        }
    }
    next.run(Request::from_parts(parts, body)).await
}

/// tabula-axum's API description under [`PREFIX`], tagged and secured like the `/v1/me` routes:
/// every operation takes the bearer token but the download, whose ticket is the credential.
pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    use utoipa::openapi::security::SecurityRequirement;

    let mut api = utoipa::openapi::OpenApi::default().nest(PREFIX, RequestApi::openapi());
    for (path, item) in &mut api.paths.paths {
        let public = path.ends_with("/downloads/{ticket}");
        if path.ends_with("/openapi.json") {
            describe_document(item);
        }
        for operation in [
            item.get.as_mut(),
            item.post.as_mut(),
            item.delete.as_mut(),
            item.put.as_mut(),
            item.patch.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            operation.tags = Some(vec![crate::openapi::ME_ACCOUNT_TAG.to_owned()]);
            if !public {
                operation.security = Some(vec![SecurityRequirement::new(
                    crate::openapi::BEARER_AUTH,
                    Vec::<String>::new(),
                )]);
            }
        }
    }
    api
}

/// Gives the router's own document a body schema: tabula declares it as bare `application/json`,
/// which progenitor cannot generate a client method for.
fn describe_document(item: &mut utoipa::openapi::PathItem) {
    use utoipa::openapi::{ObjectBuilder, RefOr};

    let Some(get) = item.get.as_mut() else {
        return;
    };
    for response in get.responses.responses.values_mut() {
        let RefOr::T(response) = response else {
            continue;
        };
        for content in response.content.values_mut() {
            if let RefOr::T(content) = content
                && content.schema.is_none()
            {
                content.schema = Some(ObjectBuilder::new().into());
            }
        }
    }
}

/// The caller [`admit`] admitted.
struct HostAuth;

#[async_trait]
impl Authenticate for HostAuth {
    async fn caller(&self, parts: &Parts) -> Result<Caller, Unauthenticated> {
        let Admitted(user) = parts.extensions.get::<Admitted>().ok_or(Unauthenticated)?;
        let subject =
            SubjectRef::new(user.user_id.as_uuid().to_string()).map_err(|_| Unauthenticated)?;
        Ok(Caller::new(subject))
    }
}

/// The authentication [`router`] needs [`RequestApi::new`] built with.
pub(crate) fn authenticate() -> Arc<dyn Authenticate> {
    Arc::new(HostAuth)
}

/// Requesting, cancelling and downloading all end in, or keep from its subject, the caller's
/// entire record, so they need a step-up, as `GET /v1/me/export` does. Reading does not.
///
/// A download carries no session, only its ticket, so the account behind it is checked here: a
/// ticket minted before the account was suspended or erased must not still open the export.
struct StepUp {
    pool: tankovault_db::PgPool,
}

#[async_trait]
impl Authorize for StepUp {
    async fn authorize(
        &self,
        caller: &Caller,
        operation: Operation,
        parts: &Parts,
    ) -> Result<(), Denied> {
        if matches!(operation, Operation::Download { .. }) {
            return self.active(caller).await;
        }
        let sensitive = matches!(
            operation,
            Operation::RequestExport | Operation::CancelRequest(_) | Operation::MintTicket { .. }
        );
        let elevated = parts
            .extensions
            .get::<Admitted>()
            .is_some_and(|Admitted(user)| user.elevated);
        if sensitive && !elevated {
            return Err(Denied::new(ApiError::StepUpRequired));
        }
        Ok(())
    }

    fn asks_about_downloads(&self) -> bool {
        true
    }
}

impl StepUp {
    /// Lets the download through only for an account that is still active; anything else is
    /// answered as an unknown ticket, the same as the route before tabula-axum.
    async fn active(&self, caller: &Caller) -> Result<(), Denied> {
        let subject = Uuid::parse_str(caller.subject.id())
            .map(tankovault_domain::UserId::from_uuid)
            .map_err(|_| Denied::new(ApiError::NotFound))?;
        let principal = tankovault_db::repo::permissions::resolve(&self.pool, subject)
            .await
            .map_err(|error| Denied::new(ApiError::from(error)))?;
        if principal.is_none_or(|p| p.status != tankovault_domain::AccountStatus::Active) {
            return Err(Denied::new(ApiError::NotFound));
        }
        Ok(())
    }
}

/// Writes the router's changes to the audit log under the actions the old routes used.
struct HostAudit {
    sink: Arc<dyn AuditSink>,
}

#[async_trait]
impl Audit for HostAudit {
    async fn record(&self, event: RequestEvent, parts: &Parts) {
        let admitted = parts.extensions.get::<Admitted>();
        let event = match event {
            RequestEvent::ExportRequested { job, created, .. } => signed_in(
                admitted,
                "account.export.requested",
                job.as_uuid(),
                serde_json::json!({ "created": created }),
            ),
            RequestEvent::ExportCancelled { job, .. } => signed_in(
                admitted,
                "account.export.cancelled",
                job.as_uuid(),
                serde_json::json!({}),
            ),
            RequestEvent::VolumesPurged { job, volumes, .. } => signed_in(
                admitted,
                "account.export.purged",
                job.as_uuid(),
                serde_json::json!({ "volumes": volumes }),
            ),
            RequestEvent::TicketMinted { job, volume, .. } => signed_in(
                admitted,
                "account.export.ticket",
                job.as_uuid(),
                serde_json::json!({ "volume": volume }),
            ),
            RequestEvent::Downloaded {
                subject,
                job,
                volume,
            } => {
                // No session on this route: the ticket names its subject.
                let client = ClientContext::from_parts(parts);
                let mut event = AuditEvent::new("account.export.downloaded")
                    .target(job.as_uuid().to_string())
                    .detail(serde_json::json!({ "volume": volume }))
                    .client(client.ip, client.user_agent);
                if let Ok(id) = Uuid::parse_str(subject.id()) {
                    event = event.actor(tankovault_domain::UserId::from_uuid(id));
                }
                Some(event)
            }
            _ => None,
        };
        if let Some(event) = event {
            self.sink.record(event).await;
        }
    }
}

fn signed_in(
    admitted: Option<&Admitted>,
    action: &'static str,
    job: Uuid,
    detail: serde_json::Value,
) -> Option<AuditEvent> {
    admitted.map(|Admitted(user)| user.event(action).target(job.to_string()).detail(detail))
}
