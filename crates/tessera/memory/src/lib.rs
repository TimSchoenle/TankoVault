//! In-memory storage for the tessera session system, for an application that runs as one
//! process: [`MemoryStore`] behind [`tessera_core::Sessions`], [`MemoryReplayGuard`], and
//! [`MemoryChangeSource`] for `tessera_feed::run_feed`.
//!
//! Nothing survives a restart: every session ends with the process. Several processes cannot
//! share it; use `tessera-pg` or `tessera-sqlite` for that.

mod replay;
mod source;
mod state;
mod store;

pub use replay::MemoryReplayGuard;
pub use source::{MemoryChangeSource, MemorySubscription};
pub use store::{MemoryStore, MemoryStoreError, MemoryTx};

use std::convert::Infallible;
use tessera_core::Policy;
use tokio_util::sync::CancellationToken;

/// Spawns `store`'s periodic cleanup until `cancel` fires: ended sessions and dead refresh tokens
/// older than `history` go every [`tessera_feed::SESSION_PRUNE_EVERY`].
///
/// `history` is raised to [`Policy::marker_window`] if shorter, because an ended session's record
/// is what refuses its last access tokens until they expire. The replay guard needs no
/// sweep: it prunes itself as it claims.
pub fn spawn_maintenance(
    store: MemoryStore,
    policy: &Policy,
    history: time::Duration,
    cancel: CancellationToken,
) {
    let history = history.max(policy.marker_window());
    tessera_feed::spawn_periodic(
        "tessera sessions",
        tessera_feed::SESSION_PRUNE_EVERY,
        cancel,
        move |now| {
            let store = store.clone();
            async move {
                // A history reaching before the earliest representable time keeps everything.
                let Some(before) = now.checked_sub(history) else {
                    return Ok(0);
                };
                let (sessions, tokens) = store.prune(before).await;
                Ok::<_, Infallible>(sessions + tokens)
            }
        },
    );
}
