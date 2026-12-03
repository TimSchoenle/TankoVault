//! The `DPoP` replay guard in memory.

use crate::MemoryStore;
use std::convert::Infallible;
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;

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
    pub async fn prune(&self, now: OffsetDateTime) -> u64 {
        self.store
            .read(|state| {
                let before = state.jti.len();
                state.jti.retain(|_, expires_at| *expires_at > now);
                (before - state.jti.len()) as u64
            })
            .await
    }
}

impl ReplayGuard for MemoryReplayGuard {
    type Error = Infallible;

    async fn claim(&self, key: [u8; 32], expires_at: OffsetDateTime) -> Result<bool, Infallible> {
        Ok(self
            .store
            .read(|state| match state.jti.entry(key) {
                std::collections::hash_map::Entry::Occupied(_) => false,
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(expires_at);
                    true
                }
            })
            .await)
    }
}
