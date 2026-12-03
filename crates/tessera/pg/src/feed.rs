//! The change feed over Postgres: [`PgChangeSource`] takes its hints from `LISTEN` on
//! [`CHANNEL`], and [`run_feed`] follows it with `tessera-feed`'s loop.
//!
//! A notification is only a hint. `pg_notify` needs no privilege, so any role that can connect
//! could send one; each is confirmed against the table it names before it changes the cache,
//! and a forged one changes nothing.

use crate::CHANNEL;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use std::sync::Arc;
use tessera_core::{Event, Policy, RevocationCache};
use tessera_feed::{ChangeSource, FeedConfig, Message, Subscription};
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Why the feed could not run, or stopped trusting itself.
pub type FeedError = tessera_feed::FeedError<sqlx::Error>;

/// Follows the change feed into `cache` until `cancel` fires, reconnecting and reloading after
/// every failure.
///
/// # Errors
/// [`tessera_feed::FeedError::ZeroInterval`] when a [`FeedConfig`] duration is zero; any other
/// failure is retried, with the cache degraded meanwhile.
pub async fn run_feed(
    pool: PgPool,
    cache: Arc<RevocationCache>,
    policy: Policy,
    config: FeedConfig,
    cancel: CancellationToken,
) -> Result<(), FeedError> {
    tessera_feed::run_feed(PgChangeSource::new(pool), cache, policy, config, cancel).await
}

/// The `tessera` schema as a [`ChangeSource`]: hints from `LISTEN`, everything else read from
/// the tables.
#[derive(Debug, Clone)]
pub struct PgChangeSource {
    pool: PgPool,
}

impl PgChangeSource {
    /// A source on `pool`, whose database has run [`crate::migrate`].
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// A `LISTEN` on [`CHANNEL`], read by a task of its own.
///
/// `PgListener::try_recv` is not cancel-safe while it reconnects: dropped during the `LISTEN`
/// it re-issues, it loses its notification buffer, and hints arriving then are lost. The feed
/// drops `recv` whenever a timer fires first, so the listener runs in a task no timer cancels,
/// and `recv` reads a channel, which is cancel-safe.
pub struct PgSubscription {
    messages: mpsc::Receiver<Result<Option<Message>, sqlx::Error>>,
    pump: tokio::task::JoinHandle<()>,
}

impl PgSubscription {
    fn spawn(listener: PgListener) -> Self {
        let (sender, messages) = mpsc::channel(16);
        Self {
            messages,
            pump: tokio::spawn(pump(listener, sender)),
        }
    }
}

impl Drop for PgSubscription {
    fn drop(&mut self) {
        self.pump.abort();
    }
}

/// Forwards every `try_recv` outcome until one fails or the subscription is dropped.
async fn pump(
    mut listener: PgListener,
    sender: mpsc::Sender<Result<Option<Message>, sqlx::Error>>,
) {
    loop {
        let next = listener.try_recv().await.map(|notification| {
            notification.map(|notification| {
                tessera_feed::hint::decode(notification.payload())
                    .map_or(Message::Heard, Message::Hint)
            })
        });
        let failed = next.is_err();
        if sender.send(next).await.is_err() || failed {
            return;
        }
    }
}

impl Subscription for PgSubscription {
    type Error = sqlx::Error;

    async fn recv(&mut self) -> Result<Option<Message>, sqlx::Error> {
        // A closed channel is a pump that already delivered its failure: the subscription is lost.
        Ok(self.messages.recv().await.transpose()?.flatten())
    }
}

impl ChangeSource for PgChangeSource {
    type Error = sqlx::Error;
    type Subscription = PgSubscription;

    async fn subscribe(&self) -> Result<PgSubscription, sqlx::Error> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen(CHANNEL).await?;
        Ok(PgSubscription::spawn(listener))
    }

    async fn heartbeat(&self) -> Result<(), sqlx::Error> {
        sqlx::query!("SELECT pg_notify($1, '{\"k\":\"hb\"}')", CHANNEL)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn now(&self) -> Result<OffsetDateTime, sqlx::Error> {
        database_now(&self.pool).await
    }

    async fn changes_since(&self, since: OffsetDateTime) -> Result<Vec<Event>, sqlx::Error> {
        changes_since(&self.pool, since).await
    }

    async fn confirm(&self, hint: &Event) -> Result<Option<Event>, sqlx::Error> {
        confirm(&self.pool, hint).await
    }
}

async fn database_now(pool: &PgPool) -> Result<OffsetDateTime, sqlx::Error> {
    sqlx::query_scalar!("SELECT now() AS \"now!\"")
        .fetch_one(pool)
        .await
}

/// Every epoch bump and ended session since `since`.
async fn changes_since(pool: &PgPool, since: OffsetDateTime) -> Result<Vec<Event>, sqlx::Error> {
    let epochs = sqlx::query!(
        "SELECT subject, epoch, bumped_at FROM tessera.subject_epochs WHERE bumped_at > $1",
        since,
    )
    .fetch_all(pool)
    .await?;
    let ended = sqlx::query!(
        "SELECT id, revoked_at AS \"revoked_at!\" FROM tessera.sessions WHERE revoked_at > $1",
        since,
    )
    .fetch_all(pool)
    .await?;
    Ok(epochs
        .into_iter()
        .map(|r| Event::Epoch {
            subject: r.subject,
            epoch: r.epoch,
            at: r.bumped_at,
        })
        .chain(ended.into_iter().map(|r| Event::SessionEnded {
            session: r.id,
            at: r.revoked_at,
        }))
        .collect())
}

/// The change a hint claims, as the database records it; `None` when it records no such change.
async fn confirm(pool: &PgPool, hint: &Event) -> Result<Option<Event>, sqlx::Error> {
    match hint {
        Event::Epoch { subject, .. } | Event::SubjectGone { subject, .. } => Ok(sqlx::query!(
            "SELECT epoch, bumped_at FROM tessera.subject_epochs WHERE subject = $1",
            subject,
        )
        .fetch_optional(pool)
        .await?
        .map(|row| Event::Epoch {
            subject: subject.clone(),
            epoch: row.epoch,
            at: row.bumped_at,
        })),
        Event::SessionEnded { session, .. } => Ok(sqlx::query_scalar!(
            "SELECT revoked_at AS \"revoked_at!\" FROM tessera.sessions              WHERE id = $1 AND revoked_at IS NOT NULL",
            session,
        )
        .fetch_optional(pool)
        .await?
        .map(|at| Event::SessionEnded {
            session: *session,
            at,
        })),
    }
}
