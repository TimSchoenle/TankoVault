//! The `DPoP` replay guard in memory.

use crate::MemoryStore;
use std::convert::Infallible;
use std::future::{Future, ready};
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;

/// How many claims may accumulate between sweeps of the expired ones.
const SWEEP_EVERY: usize = 1_024;

/// Claims proofs in the store's memory. Shared by every request of the one process it serves.
#[derive(Debug, Clone)]
pub struct MemoryReplayGuard {
    store: MemoryStore,
}

impl MemoryReplayGuard {
    /// A guard keeping its claims in `store`.
    #[must_use]
    pub fn new(store: MemoryStore) -> Self {
        Self { store }
    }

    /// Deletes claims that have expired, returning how many.
    #[must_use]
    pub fn prune(&self, now: OffsetDateTime) -> u64 {
        self.store.claims(|claims| {
            let before = claims.len();
            claims.retain(|_, expires_at| *expires_at > now);
            (before - claims.len()) as u64
        })
    }
}

impl ReplayGuard for MemoryReplayGuard {
    type Error = Infallible;

    fn claim(
        &self,
        key: [u8; 32],
        expires_at: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Infallible>> + Send {
        ready(Ok(self.store.claims(|claims| {
            // Expired claims go as the map grows, so it stays bounded by the claims still live
            // even if the host never calls `prune`. Amortised: a sweep at most every
            // `SWEEP_EVERY` claims.
            if claims.len() % SWEEP_EVERY == SWEEP_EVERY - 1 {
                let now = OffsetDateTime::now_utc();
                claims.retain(|_, lapses| *lapses > now);
            }
            match claims.entry(key) {
                std::collections::hash_map::Entry::Occupied(_) => false,
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(expires_at);
                    true
                }
            }
        })))
    }
}
