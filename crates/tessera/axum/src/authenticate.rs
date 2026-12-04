//! The extractor handlers take, over the outcome [`tessera_tower::AuthLayer`] leaves behind.

use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use std::sync::Arc;
use tessera_core::Admitted;
use tessera_tower::{Challenge, Outcome, Refusal};

/// Why the extractor refused a request, as an axum response with no body.
#[derive(Debug, Clone)]
pub enum Rejected {
    /// `401` with the refusal's challenge and any nonce.
    Refused(Refusal),
    /// `503`: the shared replay guard could not be asked. The error is kept for the host to log;
    /// it never reaches the response.
    Unavailable(Arc<dyn std::error::Error + Send + Sync>),
}

impl IntoResponse for Rejected {
    fn into_response(self) -> Response {
        match self {
            Self::Refused(refusal) => refusal.into_response(axum::body::Body::empty()),
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
}

/// Extracts an admitted token, refusing the request otherwise.
///
/// Fails closed: a route reached without [`tessera_tower::AuthLayer`] in front is refused as
/// unauthenticated, never admitted.
#[derive(Debug, Clone)]
pub struct Authenticated<C>(pub Admitted<C>);

impl<C, S> FromRequestParts<S> for Authenticated<C>
where
    C: Clone + Send + Sync + 'static,
    S: Send + Sync,
{
    type Rejection = Rejected;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(match parts.extensions.get::<Outcome<C>>() {
            Some(Outcome::Admitted(admitted)) => Ok(Self(admitted.clone())),
            Some(Outcome::Refused(refusal)) => Err(Rejected::Refused(refusal.clone())),
            Some(Outcome::Unavailable(error)) => Err(Rejected::Unavailable(Arc::clone(error))),
            Some(Outcome::Anonymous) | None => Err(Rejected::Refused(Refusal {
                challenge: Challenge::Unauthorized,
                nonce: None,
            })),
        })
    }
}
