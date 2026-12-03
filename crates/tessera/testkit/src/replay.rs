//! The shared `DPoP` replay guard's contract.

use tessera_core::dpop::ReplayGuard;
use time::{Duration, OffsetDateTime};

/// A proof is admitted once: a second claim of the same key is refused, another key is not.
/// A guard that admitted twice would let a captured write be replayed.
///
/// # Panics
/// When the guard breaks its contract or fails.
pub async fn a_proof_is_claimed_once<G: ReplayGuard>(guard: G) {
    let expires = OffsetDateTime::now_utc() + Duration::minutes(4);
    assert!(guard.claim([1; 32], expires).await.expect("claim"));
    assert!(
        !guard.claim([1; 32], expires).await.expect("claim"),
        "a replayed proof must be refused"
    );
    assert!(guard.claim([2; 32], expires).await.expect("claim"));
}
