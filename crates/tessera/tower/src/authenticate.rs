//! Authenticating a request: the token, its proof, the revocation cache, then the shared claim
//! of a state-changing request's proof.

use crate::challenge::{Challenge, DPOP_NONCE, challenge};
use crate::headers::{Scheme, credentials};
use http::header::WWW_AUTHENTICATE;
use http::request::Parts;
use http::{HeaderMap, HeaderValue, Response, StatusCode};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tessera_core::dpop::{DpopConfig, JtiWheel, ReplayGuard};
use tessera_core::{
    AdmitError, Admitted, Gate, Presented, Rejection, RevocationCache, TokenKeys, VersionedClaims,
};
use time::{Duration, OffsetDateTime};

/// Everything authenticating a request needs; shared by the layer.
pub struct Authenticator<G> {
    /// The token keys.
    pub keys: Arc<TokenKeys>,
    /// This instance's revocation cache.
    pub cache: Arc<RevocationCache>,
    /// `DPoP` verification.
    pub dpop: DpopConfig,
    /// This instance's proof memory.
    pub wheel: Arc<JtiWheel>,
    /// The replay guard every instance shares, which a state-changing request's proof is
    /// claimed in.
    pub replay: G,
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
    /// The shared replay guard could not be asked, so a state-changing request cannot be
    /// admitted: answer `503`, never treat it as anonymous.
    Unavailable(Arc<dyn std::error::Error + Send + Sync>),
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

impl Refusal {
    /// The status every refusal answers with.
    pub const STATUS: StatusCode = StatusCode::UNAUTHORIZED;

    /// The response headers it carries: the challenge, and the nonce when there is one.
    #[must_use]
    pub fn headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(WWW_AUTHENTICATE, challenge(self.challenge));
        if let Some(value) = self
            .nonce
            .as_deref()
            .and_then(|n| HeaderValue::from_str(n).ok())
        {
            headers.insert(DPOP_NONCE, value);
        }
        headers
    }

    /// The refusal as a response with `body`.
    #[must_use]
    pub fn into_response<B>(self, body: B) -> Response<B> {
        let mut response = Response::new(body);
        *response.status_mut() = Self::STATUS;
        *response.headers_mut() = self.headers();
        response
    }
}

impl<G: ReplayGuard> Authenticator<G> {
    /// Authenticates a request with `parts` at `now`.
    pub async fn authenticate<C: DeserializeOwned + VersionedClaims>(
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
        match gate.admit::<C, G>(&request, &self.replay, now).await {
            Ok(admitted) => Outcome::Admitted(admitted),
            Err(AdmitError::Rejected(rejection)) => {
                Outcome::Refused(self.refusal(rejection, presented.proof, now))
            }
            Err(AdmitError::Unavailable(error)) => Outcome::Unavailable(Arc::new(error)),
        }
    }

    fn refusal(&self, rejection: Rejection, proof: Option<&str>, now: OffsetDateTime) -> Refusal {
        match rejection {
            Rejection::Invalid | Rejection::SessionEnded => Refusal {
                challenge: Challenge::Unauthorized,
                nonce: None,
            },
            Rejection::Stale | Rejection::Outdated => Refusal {
                challenge: Challenge::InvalidToken,
                nonce: None,
            },
            Rejection::Proof(error) => Refusal {
                challenge: if error.wants_nonce() {
                    Challenge::UseNonce
                } else {
                    Challenge::InvalidProof
                },
                nonce: self.dpop.retry_nonce(error, proof, now),
            },
        }
    }
}
