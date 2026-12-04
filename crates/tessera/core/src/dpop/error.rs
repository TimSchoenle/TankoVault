//! Why a proof was refused.

/// A refused proof. Every variant but [`DpopError::UseNonce`] is reported to the client as
/// `invalid_dpop_proof`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DpopError {
    /// Missing, repeated, or not a compact JWS with the expected header.
    #[error("the DPoP proof is malformed")]
    Malformed,
    /// The header names an algorithm other than ES256.
    #[error("the DPoP proof uses an algorithm other than ES256")]
    Algorithm,
    /// The embedded key is not a public, canonically encoded P-256 key.
    #[error("the DPoP proof's key is not an acceptable public P-256 key")]
    Key,
    /// The signature does not verify.
    #[error("the DPoP proof's signature does not verify")]
    Signature,
    /// `htm` is not the request's method.
    #[error("the DPoP proof names another method")]
    Method,
    /// `htu` is not this deployment's URI for the request.
    #[error("the DPoP proof names another URI")]
    Target,
    /// The nonce is missing, stale or not ours: the client retries with the one we send.
    #[error("the DPoP proof needs a current nonce")]
    UseNonce,
    /// `iat` is outside the accepted window.
    #[error("the DPoP proof's issue time is outside the accepted window")]
    Clock,
    /// This proof was presented before.
    #[error("the DPoP proof was replayed")]
    Replayed,
    /// `ath` is missing, present where no token is, or not this token's hash.
    #[error("the DPoP proof is not bound to the presented token")]
    TokenBinding,
    /// The proof's key is not the key the token or session is bound to.
    #[error("the DPoP proof's key is not the bound key")]
    KeyBinding,
}

impl DpopError {
    /// Whether the client should retry with the nonce the response carries.
    #[must_use]
    pub fn wants_nonce(self) -> bool {
        self == Self::UseNonce
    }
}

/// A proof refused, or the shared [`super::ReplayGuard`] unable to say whether it was seen.
#[derive(Debug, thiserror::Error)]
pub enum ClaimError<E> {
    /// The proof was refused; [`DpopError::Replayed`] when another request claimed it first.
    #[error(transparent)]
    Proof(#[from] DpopError),
    /// The guard failed. The caller refuses the request: admitting it unchecked would let the
    /// proof be replayed.
    #[error("the shared DPoP replay guard could not be asked")]
    Unavailable(#[source] E),
}
