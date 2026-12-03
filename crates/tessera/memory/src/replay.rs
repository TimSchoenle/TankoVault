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
            let before = claims.map.len();
            claims.map.retain(|_, expires_at| *expires_at > now);
            (before - claims.map.len()) as u64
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
            // even if the host never calls `prune`. The next sweep waits until the map has
            // doubled past what this one left (and at least `SWEEP_EVERY`), so sweeping stays
            // amortised: a size that a sweep cannot shrink, or replays that never grow the map,
            // must not turn every claim into a full pass.
            if claims.map.len() >= claims.sweep_at {
                let now = OffsetDateTime::now_utc();
                claims.map.retain(|_, lapses| *lapses > now);
                claims.sweep_at = claims.map.len().saturating_mul(2).max(SWEEP_EVERY);
            }
            match claims.map.entry(key) {
                std::collections::hash_map::Entry::Occupied(_) => false,
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(expires_at);
                    true
                }
            }
        })))
    }
}
