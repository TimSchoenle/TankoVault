//! The extractor handlers take, over the outcome [`tessera_tower::AuthLayer`] leaves behind.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use tessera_core::Admitted;
use tessera_tower::{Challenge, Outcome, Refusal};

/// A refusal as an axum response: `401` with its challenge and any nonce, and no body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(pub Refusal);

impl IntoResponse for Rejected {
    fn into_response(self) -> Response {
        self.0.into_response(axum::body::Body::empty())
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
            Some(Outcome::Refused(refusal)) => Err(Rejected(refusal.clone())),
            Some(Outcome::Anonymous) | None => Err(Rejected(Refusal {
                challenge: Challenge::Unauthorized,
                nonce: None,
            })),
        })
    }
}
