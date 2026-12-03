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
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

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

/// A `LISTEN` on [`CHANNEL`].
pub struct PgSubscription(PgListener);

impl Subscription for PgSubscription {
    type Error = sqlx::Error;

    async fn recv(&mut self) -> Result<Option<Message>, sqlx::Error> {
        Ok(self.0.try_recv().await?.map(|notification| {
            parse(notification.payload()).map_or(Message::Heard, Message::Hint)
        }))
    }
}

impl ChangeSource for PgChangeSource {
    type Error = sqlx::Error;
    type Subscription = PgSubscription;

    async fn subscribe(&self) -> Result<PgSubscription, sqlx::Error> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen(CHANNEL).await?;
        Ok(PgSubscription(listener))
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

/// Reads a notification the migrations' functions and triggers send; `None` for a heartbeat or
/// anything unrecognised.
fn parse(payload: &str) -> Option<Event> {
    let value: serde_json::Value = serde_json::from_str(payload).ok()?;
    let at = at(value.get("t")?.as_f64()?)?;
    match value.get("k")?.as_str()? {
        "epoch" => Some(Event::Epoch {
            subject: value.get("s")?.as_str()?.to_owned(),
            epoch: value.get("e")?.as_i64()?,
            at,
        }),
        "gone" => Some(Event::SubjectGone {
            subject: value.get("s")?.as_str()?.to_owned(),
            at,
        }),
        "session" => Some(Event::SessionEnded {
            session: value.get("id")?.as_str()?.parse::<Uuid>().ok()?,
            at,
        }),
        _ => None,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "seconds since the epoch, as Postgres's `extract(epoch …)` gives them, fit i128 \
              nanoseconds with room to spare; sub-nanosecond digits are noise"
)]
fn at(seconds: f64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos((seconds * 1e9) as i128).ok()
}

#[cfg(test)]
mod tests {
    use super::parse;
    use tessera_core::Event;
    use uuid::Uuid;

    #[test]
    fn notifications_parse_into_events_and_heartbeats_into_nothing() {
        let epoch = parse(r#"{"k":"epoch","s":"u-1","e":3,"r":"admin_revoked","t":1800000000.25}"#);
        assert!(
            matches!(epoch, Some(Event::Epoch { ref subject, epoch: 3, .. }) if subject == "u-1")
        );
        let id = Uuid::now_v7();
        let ended = parse(&format!(r#"{{"k":"session","id":"{id}","t":1800000000}}"#));
        assert!(matches!(ended, Some(Event::SessionEnded { session, .. }) if session == id));
        assert!(matches!(
            parse(r#"{"k":"gone","s":"u-1","t":1800000000}"#),
            Some(Event::SubjectGone { .. })
        ));
        assert_eq!(parse(r#"{"k":"hb"}"#), None);
        assert_eq!(parse("not json"), None);
    }
}
