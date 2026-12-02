//! Authenticating a request once, in a middleware, for every handler, extractor and limiter
//! behind it to read.

use crate::challenge::{Challenge, DPOP_NONCE, challenge};
use crate::headers::{Scheme, credentials};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tessera_core::dpop::{DpopConfig, DpopError, JtiWheel, proof_key_thumbprint};
use tessera_core::{Admitted, Gate, KeyRing, Presented, Rejection, RevocationCache};
use time::{Duration, OffsetDateTime};

/// Everything authenticating a request needs; shared by the middleware.
pub struct Authenticator {
    /// The signing keys.
    pub keys: Arc<KeyRing>,
    /// This instance's revocation cache.
    pub cache: Arc<RevocationCache>,
    /// `DPoP` verification.
    pub dpop: DpopConfig,
    /// This instance's proof memory.
    pub wheel: Arc<JtiWheel>,
    /// Clock skew tolerated on `exp`.
    pub leeway: Duration,
    /// Whether every token must be bound.
    pub require_binding: bool,
}

/// What authentication concluded about a request.
#[derive(Debug, Clone)]
pub enum Outcome<C> {
    /// It presented no credentials.
    Anonymous,
    /// Its token was admitted.
    Admitted(Admitted<C>),
    /// Its credentials were refused.
    Refused(Refusal),
}

/// A refusal, as the response reports it: `401` with the challenge and, when a new nonce would
/// help, the nonce. The host may wrap it in its own error body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The challenge.
    pub challenge: Challenge,
    /// A fresh nonce for the proof's key, when the challenge asks for one.
    pub nonce: Option<String>,
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let mut response = StatusCode::UNAUTHORIZED.into_response();
        let headers = response.headers_mut();
        headers.insert(
            axum::http::header::WWW_AUTHENTICATE,
            challenge(self.challenge),
        );
        if let Some(value) = self.nonce.and_then(|n| HeaderValue::from_str(&n).ok()) {
            headers.insert(DPOP_NONCE, value);
        }
        response
    }
}

impl Authenticator {
    /// Authenticates a request with `parts` at `now`.
    pub fn authenticate<C: DeserializeOwned>(
        &self,
        parts: &Parts,
        now: OffsetDateTime,
    ) -> Outcome<C> {
        let presented = match credentials(&parts.headers) {
            Ok(None) => return Outcome::Anonymous,
            Ok(Some(presented)) => presented,
            Err(_) => {
                return Outcome::Refused(Refusal {
                    challenge: Challenge::Unauthorized,
                    nonce: None,
                });
            }
        };
        let gate = Gate {
            keys: &self.keys,
            cache: &self.cache,
            dpop: &self.dpop,
            wheel: &self.wheel,
            leeway: self.leeway,
            require_binding: self.require_binding,
        };
        let request = Presented {
            token: presented.token,
            dpop: presented.scheme == Scheme::Dpop,
            proof: presented.proof,
            method: parts.method.as_str(),
            path: parts.uri.path(),
        };
        match gate.admit::<C>(&request, now) {
            Ok(admitted) => Outcome::Admitted(admitted),
            Err(rejection) => Outcome::Refused(self.refusal(rejection, presented.proof, now)),
        }
    }

    fn refusal(&self, rejection: Rejection, proof: Option<&str>, now: OffsetDateTime) -> Refusal {
        match rejection {
            Rejection::Invalid | Rejection::SessionEnded => Refusal {
                challenge: Challenge::Unauthorized,
                nonce: None,
            },
            Rejection::Stale => Refusal {
                challenge: Challenge::InvalidToken,
                nonce: None,
            },
            Rejection::Proof(DpopError::UseNonce) => Refusal {
                challenge: Challenge::UseNonce,
                nonce: proof
                    .and_then(proof_key_thumbprint)
                    .map(|jkt| self.dpop.nonces.issue(&self.keys, &jkt, now)),
            },
            Rejection::Proof(_) => Refusal {
                challenge: Challenge::InvalidProof,
                nonce: None,
            },
        }
    }
}

/// Middleware: authenticates the request into its extensions as an [`Outcome`], and gives every
/// response to a bound token a fresh `DPoP-Nonce`, so the client's next proof needs no retry.
pub async fn authenticate<C>(
    State(authenticator): State<Arc<Authenticator>>,
    request: Request,
    next: Next,
) -> Response
where
    C: DeserializeOwned + Clone + Send + Sync + 'static,
{
    let now = OffsetDateTime::now_utc();
    let (mut parts, body) = request.into_parts();
    let outcome = authenticator.authenticate::<C>(&parts, now);
    let jkt = match &outcome {
        Outcome::Admitted(admitted) => admitted.claims.cnf.as_ref().map(|cnf| cnf.jkt.clone()),
        _ => None,
    };
    parts.extensions.insert(outcome);
    let mut response = next.run(Request::from_parts(parts, body)).await;
    if let Some(jkt) = jkt {
        // Issued at the response's time, not the request's: a handler that ran into the next
        // bucket would otherwise hand out a nonce the client's next proof is refused with.
        let nonce =
            authenticator
                .dpop
                .nonces
                .issue(&authenticator.keys, &jkt, OffsetDateTime::now_utc());
        if let Ok(value) = HeaderValue::from_str(&nonce) {
            response.headers_mut().insert(DPOP_NONCE, value);
        }
    }
    response
}

/// Extracts an admitted token, refusing the request otherwise.
///
/// Fails closed: a route reached without the [`authenticate`] middleware in front is refused as
/// unauthenticated, never admitted.
#[derive(Debug, Clone)]
pub struct Authenticated<C>(pub Admitted<C>);

impl<C, S> FromRequestParts<S> for Authenticated<C>
where
    C: Clone + Send + Sync + 'static,
    S: Send + Sync,
{
    type Rejection = Refusal;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl std::future::Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(match parts.extensions.get::<Outcome<C>>() {
            Some(Outcome::Admitted(admitted)) => Ok(Self(admitted.clone())),
            Some(Outcome::Refused(refusal)) => Err(refusal.clone()),
            Some(Outcome::Anonymous) | None => Err(Refusal {
                challenge: Challenge::Unauthorized,
                nonce: None,
            }),
        })
    }
}
