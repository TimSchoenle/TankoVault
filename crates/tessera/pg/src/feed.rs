//! The change feed: keeps one instance's [`RevocationCache`] in step with the database.
//!
//! Listens on [`CHANNEL`] before reading the markers, so every change lands in the listener or
//! the read. Any doubt (a lost connection, a heartbeat that does not come back) degrades the
//! cache, which then has requests checked against the database, and reloads it.
//!
//! A notification is only a hint. `pg_notify` needs no privilege, so any role that can connect
//! could send one; each is confirmed against the table it names before it changes the cache,
//! and a forged one changes nothing.

use crate::CHANNEL;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tessera_core::{Event, Policy, RevocationCache};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// How often the feed checks itself.
#[derive(Debug, Clone, Copy)]
pub struct FeedConfig {
    /// How often a heartbeat is sent through the pool and must come back on the listener.
    pub heartbeat: Duration,
    /// How often changes are also read directly, in case a notification was lost.
    pub poll: Duration,
    /// How long to wait before reconnecting after a failure.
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

#[derive(Debug, thiserror::Error)]
enum FeedError {
    #[error("the change feed's query failed")]
    Sqlx(#[from] sqlx::Error),
    #[error("the change feed's connection was lost")]
    Lost,
    #[error("the change feed's heartbeat did not come back")]
    Stalled,
}

/// Follows the change feed into `cache` until `cancel` fires, reconnecting and reloading after
/// every failure.
pub async fn run_feed(
    pool: PgPool,
    cache: Arc<RevocationCache>,
    policy: Policy,
    config: FeedConfig,
    cancel: CancellationToken,
) {
    loop {
        match follow(&pool, &cache, &policy, &config, &cancel).await {
            Ok(()) => return,
            Err(error) => {
                tracing::warn!(
                    %error,
                    "session change feed lost; requests are checked against the database until it reloads"
                );
                cache.mark_degraded(OffsetDateTime::now_utc());
            }
        }
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(config.reconnect_delay) => {}
        }
    }
}

async fn follow(
    pool: &PgPool,
    cache: &RevocationCache,
    policy: &Policy,
    config: &FeedConfig,
    cancel: &CancellationToken,
) -> Result<(), FeedError> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(CHANNEL).await?;
    let window = policy.marker_window();
    let mut polled_from = database_now(pool).await? - window;
    let events = changes_since(pool, polled_from).await?;
    cache.load(events, OffsetDateTime::now_utc());

    let lag = policy.revocation_lag.unsigned_abs();
    let mut last_heard = Instant::now();
    let mut heartbeat = tokio::time::interval(config.heartbeat);
    let mut reread = tokio::time::interval(config.poll);
    reread.tick().await;
    loop {
        tokio::select! {
            () = cancel.cancelled() => return Ok(()),
            received = listener.try_recv() => {
                let notification = received?.ok_or(FeedError::Lost)?;
                last_heard = Instant::now();
                if let Some(hint) = parse(notification.payload())
                    && let Some(event) = confirm(pool, &hint).await?
                {
                    cache.apply(&event, OffsetDateTime::now_utc());
                }
            }
            _ = heartbeat.tick() => {
                if last_heard.elapsed() > lag {
                    return Err(FeedError::Stalled);
                }
                sqlx::query!("SELECT pg_notify($1, '{\"k\":\"hb\"}')", CHANNEL)
                    .execute(pool)
                    .await?;
            }
            _ = reread.tick() => {
                // Overlapping windows: a change applied twice merges by maximum.
                let now = database_now(pool).await?;
                for event in changes_since(pool, polled_from).await? {
                    cache.apply(&event, OffsetDateTime::now_utc());
                }
                polled_from = now - lag;
                cache.sweep(OffsetDateTime::now_utc());
            }
        }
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
