//! Owns `GET /v1/features`: the features this deployment has switched on.
//!
//! Outside the sign-in surface on purpose: on a deployment behind `accounts.required` an
//! anonymous call is refused with `401 account_required`, which is how a signed-out client
//! learns the deployment is private. On an open deployment feature state is public anyway (a
//! gated route answers `404 feature_disabled` naming the feature).

use crate::openapi::FEATURES_TAG;
use crate::state::AppState;
use axum::Json;
use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::response::IntoResponse;
use serde::Serialize;
use tankovault_domain::Feature;
use utoipa::ToSchema;

/// The features switched on for this deployment.
#[derive(Debug, Serialize, ToSchema)]
pub struct DeploymentFeatures {
    /// Every enabled feature, in registry order. A membership list, not a map: the client asks
    /// "may I show this".
    pub features: Vec<Feature>,
}

/// Get this deployment's features
///
/// Every feature switched on here, for a client deciding which navigation and controls to
/// render. Not cacheable: an operator switching a feature off must be seen on the next fetch.
///
/// Answers anonymous callers on an open deployment; behind `accounts.required` it refuses them
/// with `account_required`.
#[utoipa::path(
    get,
    path = "/v1/features",
    tag = FEATURES_TAG,
    responses(
        (status = 200, description = "The enabled features", body = DeploymentFeatures),
        (status = 401, description = "the deployment requires an account", body = crate::error::ProblemDetails),
    )
)]
pub async fn features(State(state): State<AppState>) -> impl IntoResponse {
    (
        [(CACHE_CONTROL, "no-store")],
        Json(DeploymentFeatures {
            features: state.features.enabled_features(),
        }),
    )
}
