//! The change feed: keeps one instance's [`RevocationCache`] in step with a session store.
//!
//! A backend implements [`ChangeSource`]; [`run_feed`] does the rest. It subscribes to the
//! store's change hints before reading its markers, so every change lands in the subscription or
//! the read. Any doubt (a lost subscription, a failed or slow call, silence past the revocation
//! lag) degrades the cache, which then has requests checked against the store, and reloads it.
//!
//! A hint is only a hint: whoever can publish on the channel could forge one, so each is
//! confirmed against the store before it changes the cache, and a forged one changes nothing.
//!
//! It also owns an instance's other background work: [`spawn_key_file_watch`] for a signing key
//! renewed in place, and [`spawn_periodic`], the loop each backend's pruning runs in.

pub mod hint;
mod key_file;
mod periodic;

pub use key_file::{KeyFile, KeyFileError, spawn_key_file_watch};
pub use periodic::{REPLAY_PRUNE_EVERY, SESSION_PRUNE_EVERY, cutoff, spawn_periodic};

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::{Event, Policy, RevocationCache};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

/// One message from a [`Subscription`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// A change the store announced, still to be confirmed.
    Hint(Event),
    /// Anything else that proves the subscription is alive: a heartbeat, or a payload this feed
    /// does not read.
    Heard,
}

/// A live subscription to a store's change hints.
pub trait Subscription: Send {
    /// A subscription failure.
    type Error: std::error::Error + Send + Sync + 'static;

    /// The next message; `Ok(None)` when the subscription is lost.
    ///
    /// Must be cancel-safe: the feed races it against its timers and drops it whenever one fires
    /// first, so a message must not be lost, nor a wait restarted, by a drop.
    fn recv(&mut self) -> impl Future<Output = Result<Option<Message>, Self::Error>> + Send;
}

/// What the feed needs from a session store.
///
/// Every timestamp is the store's own: the feed never compares the store's clock with the
/// instance's.
pub trait ChangeSource: Send + Sync {
    /// A storage failure.
    type Error: std::error::Error + Send + Sync + 'static;
    /// Its subscription.
    type Subscription: Subscription<Error = Self::Error>;

    /// Subscribes to change hints. Called before the markers are read.
    fn subscribe(&self) -> impl Future<Output = Result<Self::Subscription, Self::Error>> + Send;

    /// Asks for a message to arrive on the subscription, proving the path from the store to it
    /// end to end. A source whose subscription produces messages on its own (a poller) does
    /// nothing here.
    fn heartbeat(&self) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The store's current time.
    fn now(&self) -> impl Future<Output = Result<OffsetDateTime, Self::Error>> + Send;

    /// Every epoch bump and ended session recorded after `since`.
    fn changes_since(
        &self,
        since: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Event>, Self::Error>> + Send;

    /// The change `hint` claims, as the store records it; `None` when it records no such change.
    fn confirm(
        &self,
        hint: &Event,
    ) -> impl Future<Output = Result<Option<Event>, Self::Error>> + Send;
}

/// How often the feed checks itself.
#[derive(Debug, Clone, Copy)]
pub struct FeedConfig {
    /// How often a heartbeat is requested, which must come back on the subscription.
    pub heartbeat: Duration,
    /// How often the whole marker window is also read directly, in case a hint was lost.
    pub poll: Duration,
    /// How long to wait before resubscribing after a failure.
    pub reconnect_delay: Duration,
}

impl Default for FeedConfig {
    fn default() -> Self {
        Self {
            heartbeat: Duration::from_secs(2),
            poll: Duration::from_secs(30),
            reconnect_delay: Duration::from_secs(1),
        }
    }
}

impl FeedConfig {
    /// The defaults, with the heartbeat cut to half of `policy`'s revocation lag when that is
    /// shorter.
    ///
    /// A heartbeat at or past the lag lets a healthy, quiet feed fall silent for longer than the
    /// lag between beats, so it degrades the cache and reconnects over and over.
    #[must_use]
    pub fn for_policy(policy: &Policy) -> Self {
        let defaults = Self::default();
        Self {
            heartbeat: defaults
                .heartbeat
                .min(policy.revocation_lag.unsigned_abs() / 2),
            ..defaults
        }
    }
}

/// Why the feed could not run, or stopped trusting itself.
#[derive(Debug, thiserror::Error)]
pub enum FeedError<E> {
    /// A [`FeedConfig`] duration is zero, which `tokio::time::interval` cannot take.
    #[error("the change feed's {0} interval is zero")]
    ZeroInterval(&'static str),
    /// The policy's revocation lag is too long to schedule a deadline with.
    #[error("the revocation lag is too long to schedule")]
    LagOutOfRange,
    /// A store call outlasted what was left of the revocation lag.
    #[error("the change feed's store call outlasted the revocation lag")]
    Deadline,
    /// The store failed.
    #[error("the change feed's store failed")]
    Source(#[source] E),
    /// The subscription was lost.
    #[error("the change feed's subscription was lost")]
    Lost,
    /// Nothing was heard from the store within the revocation lag.
    #[error("the change feed heard nothing within the revocation lag")]
    Stalled,
}

/// Follows `source` into `cache` until `cancel` fires, resubscribing and reloading after every
/// failure.
///
/// The cache is marked degraded whenever this stops for any reason but `cancel`: an error, a
/// panic, or the task running it being aborted. A feed that stopped while the cache stayed
/// healthy would leave it vouching for sessions that have since ended.
///
/// # Errors
/// [`FeedError::ZeroInterval`] when a [`FeedConfig`] duration is zero; any other failure is
/// retried, with the cache degraded meanwhile.
pub async fn run_feed<S: ChangeSource>(
    source: S,
    cache: Arc<RevocationCache>,
    policy: Policy,
    config: FeedConfig,
    cancel: CancellationToken,
) -> Result<(), FeedError<S::Error>> {
    let mut guard = DegradeOnExit {
        cache: &cache,
        armed: true,
    };
    // Checked up front: `tokio::time::interval` panics on a zero period.
    for (name, period) in [("heartbeat", config.heartbeat), ("poll", config.poll)] {
        if period.is_zero() {
            return Err(refused(FeedError::ZeroInterval(name)));
        }
    }
    // Checked up front, with room for a long-running process: `Instant + Duration` panics on
    // overflow, and the loop adds the lag to every moment it hears from the store.
    let lag = policy.revocation_lag.unsigned_abs();
    if Instant::now().checked_add(lag.saturating_mul(2)).is_none() {
        return Err(refused(FeedError::LagOutOfRange));
    }
    loop {
        match follow(&source, &cache, &policy, &config, &cancel).await {
            Ok(()) => {
                guard.armed = false;
                return Ok(());
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    "session change feed lost; requests are checked against the store until it reloads"
                );
                cache.mark_degraded(OffsetDateTime::now_utc());
            }
        }
        tokio::select! {
            () = cancel.cancelled() => {
                guard.armed = false;
                return Ok(());
            }
            () = tokio::time::sleep(config.reconnect_delay) => {}
        }
    }
}

/// Logs a configuration the feed cannot run with, which the host may never read off the handle.
fn refused<E>(error: FeedError<E>) -> FeedError<E>
where
    FeedError<E>: std::fmt::Display,
{
    tracing::error!(%error, "the session change feed cannot start");
    error
}

/// Degrades the cache when dropped while armed: the drop runs on every exit, unwinding and
/// task abortion included, which a check after the `await` would miss.
struct DegradeOnExit<'a> {
    cache: &'a RevocationCache,
    armed: bool,
}

impl Drop for DegradeOnExit<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.cache.mark_degraded(OffsetDateTime::now_utc());
            // Logged here because a host that drops the feed's handle would otherwise never
            // learn that every request now goes to the store.
            if std::thread::panicking() {
                tracing::error!(
                    "the session change feed panicked; requests are checked against the store"
                );
            } else {
                tracing::error!(
                    "the session change feed stopped; requests are checked against the store"
                );
            }
        }
    }
}

async fn follow<S: ChangeSource>(
    source: &S,
    cache: &RevocationCache,
    policy: &Policy,
    config: &FeedConfig,
    cancel: &CancellationToken,
) -> Result<(), FeedError<S::Error>> {
    let mut subscription = source.subscribe().await.map_err(FeedError::Source)?;
    let lag = policy.revocation_lag.unsigned_abs();
    let window = policy.marker_window();
    let events = within(lag, read_window(source, window)).await?;
    cache.load(events, OffsetDateTime::now_utc());
    let mut last_heard = Instant::now();
    let mut heartbeat = tokio::time::interval(config.heartbeat);
    let mut reread = tokio::time::interval(config.poll);
    reread.tick().await;
    loop {
        tokio::select! {
            () = cancel.cancelled() => return Ok(()),
            // Silence is a failure in its own right, not only something a heartbeat tick notices:
            // with the tick slower than the lag, the cache would stay trusted past its promise.
            () = tokio::time::sleep_until(deadline(last_heard, lag)) => {
                return Err(FeedError::Stalled);
            }
            received = subscription.recv() => {
                let message = received.map_err(FeedError::Source)?.ok_or(FeedError::Lost)?;
                // Checked before it counts: a message that lost the race with the deadline above
                // must not extend a lag that has already run out.
                if last_heard.elapsed() >= lag {
                    return Err(FeedError::Stalled);
                }
                last_heard = Instant::now();
                if let Message::Hint(hint) = message
                    && let Some(event) =
                        within(budget(last_heard.elapsed(), lag)?, source.confirm(&hint)).await?
                {
                    cache.apply(&event, OffsetDateTime::now_utc());
                }
            }
            _ = heartbeat.tick() => {
                within(budget(last_heard.elapsed(), lag)?, source.heartbeat()).await?;
            }
            _ = reread.tick() => {
                let events =
                    within(budget(last_heard.elapsed(), lag)?, read_window(source, window)).await?;
                cache.sweep(OffsetDateTime::now_utc());
                // `load`, not `apply`: it is what restores trust once the markers fit under the
                // cap again, which `sweep` alone never does.
                cache.load(events, OffsetDateTime::now_utc());
            }
        }
    }
}

/// When silence since `last_heard` exceeds `lag`. `run_feed` refuses a lag this could overflow
/// on, so the saturation is a last resort, not a schedule anyone relies on.
fn deadline(last_heard: Instant, lag: Duration) -> tokio::time::Instant {
    tokio::time::Instant::from_std(last_heard.checked_add(lag).unwrap_or(last_heard))
}

/// What is left of the revocation lag `elapsed` after the feed last heard from the store;
/// [`FeedError::Stalled`] once none is.
///
/// Every store call runs under this, not a fresh lag of its own: the cache claims to be at most
/// one lag behind, and a call started late in the lag would otherwise stretch that to two.
fn budget<E>(elapsed: Duration, lag: Duration) -> Result<Duration, FeedError<E>> {
    lag.checked_sub(elapsed)
        .filter(|left| !left.is_zero())
        .ok_or(FeedError::Stalled)
}

/// Every change inside the marker window, read against the store's clock.
///
/// The whole window, not just what is new since the last read: a change is timestamped before it
/// commits, and one that commits late would otherwise fall behind a cursor that only moves
/// forward. Re-applying a change merges by maximum.
async fn read_window<S: ChangeSource>(
    source: &S,
    window: time::Duration,
) -> Result<Vec<Event>, S::Error> {
    let now = source.now().await?;
    source.changes_since(window_start(now, window)).await
}

/// The start of the window ending at `now`; never before the Unix epoch, so an extreme window
/// neither overflows nor leaves the range a store keeps.
#[must_use]
pub fn window_start(now: OffsetDateTime, window: time::Duration) -> OffsetDateTime {
    now.checked_sub(window)
        .map_or(OffsetDateTime::UNIX_EPOCH, |start| {
            start.max(OffsetDateTime::UNIX_EPOCH)
        })
}

/// Runs `call` with `deadline` as its deadline. Without one, a stuck call would stop the
/// heartbeat from running while the cache still reported itself healthy.
async fn within<T, E>(
    deadline: Duration,
    call: impl Future<Output = Result<T, E>>,
) -> Result<T, FeedError<E>> {
    match tokio::time::timeout(deadline, call).await {
        Ok(result) => result.map_err(FeedError::Source),
        Err(_) => Err(FeedError::Deadline),
    }
}

#[cfg(test)]
mod tests;
