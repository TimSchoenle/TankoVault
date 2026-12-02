//! The per-instance memory of proofs already seen.

use sha2::{Digest as _, Sha256};
use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, PoisonError};

/// What happened to a claimed `jti`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JtiClaim {
    /// First sighting; recorded.
    Fresh,
    /// Seen before.
    Replayed,
    /// The wheel is full: refuse, and have the client retry with a fresh nonce once the oldest
    /// bucket drains, rather than forget a proof and admit its replay.
    Full,
}

/// The key a proof is remembered by, here and in a shared [`ReplayGuard`]: its `jti` scoped to
/// its key, so two clients choosing the same `jti` do not collide.
#[must_use]
pub fn replay_key(jkt: &str, jti: &str) -> [u8; 32] {
    Sha256::new()
        .chain_update(jkt.as_bytes())
        .chain_update([0])
        .chain_update(jti.as_bytes())
        .finalize()
        .into()
}

/// A store every instance shares, claiming a proof once across all of them: what keeps a
/// state-changing request from being replayed on another instance.
pub trait ReplayGuard: Send + Sync {
    /// A storage failure; the caller refuses the request rather than admit it unchecked.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Claims `key` until `expires_at`; `false` if it was already claimed.
    fn claim(
        &self,
        key: [u8; 32],
        expires_at: time::OffsetDateTime,
    ) -> impl std::future::Future<Output = Result<bool, Self::Error>> + Send;
}

/// Proofs seen in the current nonce bucket and the one before, which covers every proof whose
/// nonce is still accepted. Whole buckets are dropped at once, so nothing is swept entry by entry.
pub struct JtiWheel {
    cap: usize,
    state: Mutex<VecDeque<(u64, HashSet<[u8; 32]>)>>,
}

impl JtiWheel {
    /// A wheel holding at most `cap` proofs.
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            state: Mutex::new(VecDeque::new()),
        }
    }

    /// Records the proof `jti` by `jkt` in `bucket`, unless it was seen before.
    pub fn claim(&self, jkt: &str, jti: &str, bucket: u64) -> JtiClaim {
        let key = replay_key(jkt, jti);
        // A panic elsewhere while holding the lock leaves the sets intact; keep using them.
        let mut buckets = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        buckets.retain(|(b, _)| b + 1 >= bucket);
        if buckets.iter().any(|(_, seen)| seen.contains(&key)) {
            return JtiClaim::Replayed;
        }
        if buckets.iter().map(|(_, seen)| seen.len()).sum::<usize>() >= self.cap {
            return JtiClaim::Full;
        }
        if let Some((_, seen)) = buckets.iter_mut().find(|(b, _)| *b == bucket) {
            seen.insert(key);
        } else {
            buckets.push_back((bucket, HashSet::from([key])));
        }
        JtiClaim::Fresh
    }
}

#[cfg(test)]
mod tests {
    use super::{JtiClaim, JtiWheel};

    #[test]
    fn a_proof_is_fresh_once_and_replayed_after() {
        let wheel = JtiWheel::new(10);
        assert_eq!(wheel.claim("k", "j1", 5), JtiClaim::Fresh);
        assert_eq!(wheel.claim("k", "j1", 5), JtiClaim::Replayed);
        assert_eq!(
            wheel.claim("k", "j1", 6),
            JtiClaim::Replayed,
            "next bucket still remembers"
        );
        assert_eq!(
            wheel.claim("other", "j1", 6),
            JtiClaim::Fresh,
            "keyed by proof key too"
        );
    }

    #[test]
    fn buckets_older_than_the_nonce_lifetime_are_dropped() {
        let wheel = JtiWheel::new(10);
        wheel.claim("k", "j1", 5);
        assert_eq!(wheel.claim("k", "j1", 7), JtiClaim::Fresh);
    }

    #[test]
    fn a_full_wheel_refuses_instead_of_forgetting() {
        let wheel = JtiWheel::new(1);
        assert_eq!(wheel.claim("k", "j1", 5), JtiClaim::Fresh);
        assert_eq!(wheel.claim("k", "j2", 5), JtiClaim::Full);
    }
}
