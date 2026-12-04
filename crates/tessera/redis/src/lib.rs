//! A [`ChangeSource`] whose hints travel by Redis pub/sub, for a store with no notifications of
//! its own (SQLite) or a deployment that already runs Redis.
//!
//! The store stays the authority: [`RedisChangeSource`] reads its clock, its changes and every
//! confirmation from the inner source it wraps, and takes only hints and heartbeats from Redis.
//! A forged message, which anyone with publish rights on the channel can send, is confirmed
//! against the store and changes nothing.
//!
//! **Publishing is the host's job.** Unlike Postgres's `NOTIFY`, a publish is not part of the
//! store's transaction: call [`RedisHints::publish`] after committing any change the feed must
//! see (an epoch bump, an ended session; `Host::audit` runs after commit and sees every session
//! the flows end). A publish lost to a crash between commit and publish is caught by the feed's
//! next full re-read, so it is delayed by at most the feed's poll interval, not lost.
//!
//! [`RedisReplayGuard`] is the shared `DPoP` replay guard on the same server.

use fred::clients::Client;
use fred::interfaces::{ClientLike as _, EventInterface as _, PubsubInterface as _};
use fred::types::config::{Config, ReconnectPolicy, Server};
use fred::types::{Builder, Message as RedisMessage};
use secrecy::{ExposeSecret as _, SecretString};
use std::time::Duration;
use tessera_core::Event;
use tessera_feed::{ChangeSource, Message, Subscription, hint};
use time::OffsetDateTime;
use tokio::sync::broadcast;

mod replay;

pub use replay::{DEFAULT_REPLAY_PREFIX, RedisReplayGuard};

/// The channel hints are published on unless the host names another.
pub const DEFAULT_CHANNEL: &str = "tessera_auth";

/// How long a publish may take before it fails. A heartbeat stuck on a dead connection must fail
/// within the lag, not hold the feed until it degrades for silence.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);

/// Both connections reconnect on their own, forever, backing off to 10 s: without a policy fred
/// leaves a dropped connection down, and every follower stayed degraded until a restart.
fn builder(config: &Config) -> Builder {
    let mut builder = Builder::from_config(config.clone());
    builder
        .set_policy(ReconnectPolicy::new_exponential(0, 100, 10_000, 2))
        .with_performance_config(|performance| {
            performance.default_command_timeout = COMMAND_TIMEOUT;
        });
    builder
}

/// A Redis or inner-store failure.
#[derive(Debug, thiserror::Error)]
pub enum RedisSourceError<E> {
    /// Redis refused or failed.
    #[error("the Redis change channel failed")]
    Redis(#[from] fred::error::Error),
    /// The inner store failed.
    #[error("the session store failed")]
    Store(#[source] E),
}

/// Where hints go: one Redis server and channel.
#[derive(Clone)]
pub struct RedisHints {
    config: Config,
    publisher: Client,
    channel: String,
}

impl std::fmt::Debug for RedisHints {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The configuration holds the password; only the channel is printed.
        f.debug_struct("RedisHints")
            .field("channel", &self.channel)
            .finish_non_exhaustive()
    }
}

impl RedisHints {
    /// Connects a publisher to the server at `url` for `channel`.
    ///
    /// # Errors
    /// [`fred::error::Error`] for a malformed URL or a failed connection.
    pub async fn connect(url: &SecretString, channel: &str) -> Result<Self, fred::error::Error> {
        let config = Config::from_url(url.expose_secret())?;
        let publisher = builder(&config).build()?;
        publisher.init().await?;
        Ok(Self {
            config,
            publisher,
            channel: channel.to_owned(),
        })
    }

    /// Announces `event`. Call after the transaction that made the change has committed.
    ///
    /// # Errors
    /// Redis's error; the change is still picked up by the feed's next re-read.
    pub async fn publish(&self, event: &Event) -> Result<(), fred::error::Error> {
        self.send(hint::encode(event)).await
    }

    async fn send(&self, payload: String) -> Result<(), fred::error::Error> {
        self.publisher
            .publish::<(), _, _>(self.channel.as_str(), payload)
            .await
    }
}

/// Hints from Redis, everything else from `S`.
#[derive(Debug, Clone)]
pub struct RedisChangeSource<S> {
    inner: S,
    hints: RedisHints,
}

impl<S> RedisChangeSource<S> {
    /// A source taking hints from `hints` and confirming them against `inner`.
    #[must_use]
    pub fn new(inner: S, hints: RedisHints) -> Self {
        Self { inner, hints }
    }
}

/// A subscription on its own connection, closed when dropped.
pub struct RedisSubscription<E> {
    client: Client,
    messages: broadcast::Receiver<RedisMessage>,
    reconnects: broadcast::Receiver<Server>,
    _store_error: std::marker::PhantomData<fn() -> E>,
}

impl<E> Drop for RedisSubscription<E> {
    fn drop(&mut self) {
        let client = self.client.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                // Best effort: the server drops the connection's subscriptions with it anyway.
                let _closed = client.quit().await;
            });
        }
    }
}

impl<E: std::error::Error + Send + Sync + 'static> Subscription for RedisSubscription<E> {
    type Error = RedisSourceError<E>;

    async fn recv(&mut self) -> Result<Option<Message>, RedisSourceError<E>> {
        tokio::select! {
            received = self.messages.recv() => Ok(received.ok().map(|message: RedisMessage| {
                message
                    .value
                    .as_string()
                    .and_then(|payload: String| hint::decode(&payload))
                    .map_or(Message::Heard, Message::Hint)
            })),
            // Messages published while the connection was down are gone: report the
            // subscription lost, so the feed reloads.
            _ = self.reconnects.recv() => Ok(None),
        }
    }
}

impl<S: ChangeSource> ChangeSource for RedisChangeSource<S> {
    type Error = RedisSourceError<S::Error>;
    type Subscription = RedisSubscription<S::Error>;

    async fn subscribe(&self) -> Result<Self::Subscription, Self::Error> {
        let client = builder(&self.hints.config).build()?;
        let messages = client.message_rx();
        client.init().await?;
        // Taken after the first connection, which counts as a reconnect too.
        let reconnects = client.reconnect_rx();
        client.subscribe(self.hints.channel.as_str()).await?;
        Ok(RedisSubscription {
            client,
            messages,
            reconnects,
            _store_error: std::marker::PhantomData,
        })
    }

    async fn heartbeat(&self) -> Result<(), Self::Error> {
        Ok(self.hints.send(hint::HEARTBEAT.to_owned()).await?)
    }

    async fn now(&self) -> Result<OffsetDateTime, Self::Error> {
        self.inner.now().await.map_err(RedisSourceError::Store)
    }

    async fn changes_since(&self, since: OffsetDateTime) -> Result<Vec<Event>, Self::Error> {
        self.inner
            .changes_since(since)
            .await
            .map_err(RedisSourceError::Store)
    }

    async fn confirm(&self, hint: &Event) -> Result<Option<Event>, Self::Error> {
        self.inner
            .confirm(hint)
            .await
            .map_err(RedisSourceError::Store)
    }
}
