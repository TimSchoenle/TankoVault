//! Authenticating a request: the token, its proof, the revocation cache, then the shared claim
//! of a state-changing request's proof.

use crate::challenge::{Challenge, DPOP_NONCE, challenge};
use crate::headers::{HeaderError, Scheme, credentials, dpop_proof};
use http::header::WWW_AUTHENTICATE;
use http::request::Parts;
use http::{HeaderMap, HeaderValue, Response, StatusCode};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tessera_core::dpop::{
    ClaimError, DpopConfig, DpopError, JtiWheel, ProofCheck, ReplayGuard, verify_proof_once,
};
use tessera_core::{
    AdmitError, Admitted, Gate, Host, Presented, Rejection, RevocationCache, Sessions, SharedKeys,
    Store, VersionedClaims,
};
use time::{Duration, OffsetDateTime};

/// How many proofs [`Authenticator::new`]'s wheel remembers; past it, proofs are refused with a
/// new nonce until the oldest bucket drains.
pub const DEFAULT_PROOF_MEMORY: usize = 1_000_000;

/// Everything authenticating a request needs; shared by the layer.
pub struct Authenticator<G> {
    /// The token keys, shared with the session system that mints
    /// (`tessera_core::Sessions::shared_keys`), so a key renewal reaches the gate at once.
    pub keys: SharedKeys,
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

/// Why [`Authenticator::prove_key`] refused a sign-in or refresh proof.
#[derive(Debug, Clone)]
pub enum ProofRefused {
    /// The proof is missing or was refused: `401` with the refusal's challenge.
    Refused(Refusal),
    /// The shared replay guard could not be asked: `503`, never admitted unchecked.
    Unavailable(Arc<dyn std::error::Error + Send + Sync>),
}

impl<G: ReplayGuard> Authenticator<G> {
    /// An authenticator for the tokens `sessions` mints: its keys (following every renewal) and
    /// its policy's leeway, `cache` kept by the change feed, `dpop` and the shared `replay`
    /// guard. Every token must be bound; the wheel remembers [`DEFAULT_PROOF_MEMORY`] proofs.
    #[must_use]
    pub fn new<H: Host<S>, S: Store>(
        sessions: &Sessions<H, S>,
        cache: Arc<RevocationCache>,
        dpop: DpopConfig,
        replay: G,
    ) -> Self {
        Self {
            keys: sessions.shared_keys(),
            cache,
            dpop,
            wheel: Arc::new(JtiWheel::new(DEFAULT_PROOF_MEMORY)),
            replay,
            leeway: sessions.policy().leeway,
            require_binding: true,
        }
    }

    /// Authenticates a request with `parts` at `now`, against the path in its URI.
    pub async fn authenticate<C: DeserializeOwned + VersionedClaims>(
        &self,
        parts: &Parts,
        now: OffsetDateTime,
    ) -> Outcome<C> {
        self.authenticate_at(&parts.headers, parts.method.as_str(), parts.uri.path(), now)
            .await
    }

    /// Authenticates a request to `method` `path` carrying `headers`, at `now`.
    ///
    /// For a host that authenticates inside a nested router, whose URI no longer holds the path
    /// the client signed: pass the original one.
    pub async fn authenticate_at<C: DeserializeOwned + VersionedClaims>(
        &self,
        headers: &HeaderMap,
        method: &str,
        path: &str,
        now: OffsetDateTime,
    ) -> Outcome<C> {
        let presented = match credentials(headers) {
            Ok(None) => return Outcome::Anonymous,
            Ok(Some(presented)) => presented,
            Err(error) => return Outcome::Refused(header_refusal(error)),
        };
        // One snapshot for the whole check: a key swap mid-request must not split it.
        let keys = self.keys.load();
        let gate = Gate {
            keys: &keys,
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
            method,
            path,
        };
        match gate.admit::<C, G>(&request, &self.replay, now).await {
            Ok(admitted) => Outcome::Admitted(admitted),
            Err(AdmitError::Rejected(rejection)) => {
                Outcome::Refused(self.refusal(rejection, presented.proof, now))
            }
            Err(AdmitError::Unavailable(error)) => Outcome::Unavailable(Arc::new(error)),
        }
    }

    /// The thumbprint of the key a sign-in or refresh to `method` `path` proves with the `DPoP`
    /// header in `headers`, claiming the proof in the shared replay guard.
    ///
    /// Not through this instance's [`JtiWheel`]: anyone can send a sign-in, and a capped wheel
    /// they could fill would refuse every bound request on the instance until it drained.
    ///
    /// # Errors
    /// [`ProofRefused::Refused`] for a missing, repeated or refused proof (with a nonce when one
    /// would help); [`ProofRefused::Unavailable`] when the replay guard fails.
    pub async fn prove_key(
        &self,
        headers: &HeaderMap,
        method: &str,
        path: &str,
        now: OffsetDateTime,
    ) -> Result<String, ProofRefused> {
        let refused = || {
            ProofRefused::Refused(Refusal {
                challenge: Challenge::InvalidProof,
                nonce: None,
            })
        };
        let proof = dpop_proof(headers)
            .map_err(|_| refused())?
            .ok_or_else(refused)?;
        let check = ProofCheck {
            method,
            path,
            access_token: None,
            bound_jkt: None,
        };
        match verify_proof_once(proof, &check, &self.dpop, &self.replay, now).await {
            Ok(verified) => Ok(verified.jkt),
            Err(ClaimError::Proof(error)) => Err(ProofRefused::Refused(self.proof_refusal(
                error,
                Some(proof),
                now,
            ))),
            Err(ClaimError::Unavailable(error)) => Err(ProofRefused::Unavailable(Arc::new(error))),
        }
    }

    /// A fresh nonce for proofs by the key `jkt`.
    #[must_use]
    pub fn nonce(&self, jkt: &str, now: OffsetDateTime) -> String {
        self.dpop.nonces.issue(jkt, now)
    }

    fn proof_refusal(&self, error: DpopError, proof: Option<&str>, now: OffsetDateTime) -> Refusal {
        Refusal {
            challenge: if error.wants_nonce() {
                Challenge::UseNonce
            } else {
                Challenge::InvalidProof
            },
            nonce: self.dpop.retry_nonce(error, proof, now),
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
            Rejection::Proof(error) => self.proof_refusal(error, proof, now),
        }
    }
}

/// The refusal for credential headers that cannot be read.
///
/// `Authorization: DPoP` without its proof is `invalid_dpop_proof` (RFC 9449 §7.1), so the
/// client knows to send one rather than to sign in again.
fn header_refusal(error: HeaderError) -> Refusal {
    Refusal {
        challenge: match error {
            HeaderError::MissingProof => Challenge::InvalidProof,
            HeaderError::Repeated | HeaderError::Malformed => Challenge::Unauthorized,
        },
        nonce: None,
    }
}
