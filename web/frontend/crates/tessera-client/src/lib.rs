//! The client half of the tessera session system: keeps an access token fresh without ever
//! running two refreshes at once, retries a call once when its token was refused, and defines
//! the messages browser tabs use to share a single refresh.
//!
//! Renderer-free and transport-free: the host supplies the refresh itself through
//! [`Refresher`] and the message transport (a `BroadcastChannel` on the web), so the policy here
//! is testable without either.

mod backoff;
mod keeper;
mod pending;
mod tabs;

pub use backoff::Backoff;
pub use keeper::{
    needs_refresh, Classified, Freshness, Generation, Keeper, Mode, RefreshOutcome, Refresher,
};
pub use pending::Pending;
pub use tabs::{
    Claim, Election, TabMessage, CHANNEL, CLAIM_WINDOW_MS, ELECTION_MS, FOLLOWER_WAIT_MS,
};

#[cfg(test)]
mod test_executor;
