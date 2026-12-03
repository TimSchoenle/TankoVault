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
