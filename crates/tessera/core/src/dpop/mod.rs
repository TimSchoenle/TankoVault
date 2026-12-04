//! `DPoP` (RFC 9449): proofs that bind a token to a key the client holds, so a token or refresh
//! cookie copied off the device is useless without that key.
//!
//! Replay protection is layered so the read path needs no shared state: a proof is bound to one
//! access token (`ath`), carries a stateless server nonce that expires within two buckets, and
//! its `jti` is remembered per instance for that long. Requests that change state claim the
//! `jti` in a [`ReplayGuard`] every instance shares instead ([`crate::Gate::admit`] does it), as
//! do sign-in and refresh, which no token vouches for ([`verify_proof_once`]).

mod error;
mod htu;
mod jti;
mod key;
mod nonce;
mod proof;

pub use error::{ClaimError, DpopError};
pub use htu::normalise_htu;
pub use jti::{JtiClaim, JtiWheel, ReplayGuard, replay_key};
pub use key::{ProofKey, access_token_hash, proof_key_thumbprint, thumbprint};
pub use nonce::Nonces;
pub(crate) use proof::check_proof;
pub use proof::{
    DpopConfig, ProofCheck, VerifiedProof, changes_state, claim_shared, verify_proof,
    verify_proof_once,
};

#[cfg(test)]
pub(crate) mod test_keys;
