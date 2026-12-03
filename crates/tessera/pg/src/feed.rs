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

/// Why the feed could not run, or stopped trusting itself.
#[derive(Debug, thiserror::Error)]
pub enum FeedError {
    /// A [`FeedConfig`] duration is zero, which `tokio::time::interval` cannot take.
    #[error("the change feed's {0} interval is zero")]
    ZeroInterval(&'static str),
    /// A database call outlasted the policy's revocation lag.
    #[error("the change feed's database call outlasted the revocation lag")]
    Deadline,
    /// A query failed.
    #[error("the change feed's query failed")]
    Sqlx(#[from] sqlx::Error),
    /// The listener's connection was lost.
    #[error("the change feed's connection was lost")]
    Lost,
    /// The heartbeat did not come back in time.
    #[error("the change feed's heartbeat did not come back")]
    Stalled,
}

/// Follows the change feed into `cache` until `cancel` fires, reconnecting and reloading after
/// every failure.
///
/// # Errors
/// [`FeedError::ZeroInterval`] when a [`FeedConfig`] duration is zero; any other failure is
/// retried, with the cache degraded meanwhile.
pub async fn run_feed(
    pool: PgPool,
    cache: Arc<RevocationCache>,
    policy: Policy,
    config: FeedConfig,
    cancel: CancellationToken,
) -> Result<(), FeedError> {
    // Checked up front: `tokio::time::interval` panics on a zero period.
    for (name, period) in [("heartbeat", config.heartbeat), ("poll", config.poll)] {
        if period.is_zero() {
            return Err(FeedError::ZeroInterval(name));
        }
    }
    loop {
        match follow(&pool, &cache, &policy, &config, &cancel).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                tracing::warn!(
                    %error,
                    "session change feed lost; requests are checked against the database until it reloads"
                );
                cache.mark_degraded(OffsetDateTime::now_utc());
            }
        }
        tokio::select! {
            () = cancel.cancelled() => return Ok(()),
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
    let lag = policy.revocation_lag.unsigned_abs();
    let window = policy.marker_window();
    let events = within(lag, read_window(pool, window)).await?;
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
            () = tokio::time::sleep_until(tokio::time::Instant::from_std(last_heard + lag)) => {
                return Err(FeedError::Stalled);
            }
            received = listener.try_recv() => {
                let notification = received?.ok_or(FeedError::Lost)?;
                // Checked before it counts: a notification that lost the race with the deadline
                // above must not extend a lag that has already run out.
                if last_heard.elapsed() >= lag {
                    return Err(FeedError::Stalled);
                }
                last_heard = Instant::now();
                if let Some(hint) = parse(notification.payload())
                    && let Some(event) =
                        within(budget(last_heard.elapsed(), lag)?, confirm(pool, &hint)).await?
                {
                    cache.apply(&event, OffsetDateTime::now_utc());
                }
            }
            _ = heartbeat.tick() => {
                within(
                    budget(last_heard.elapsed(), lag)?,
                    sqlx::query!("SELECT pg_notify($1, '{\"k\":\"hb\"}')", CHANNEL)
                        .execute(pool),
                )
                .await?;
            }
            _ = reread.tick() => {
                let events =
                    within(budget(last_heard.elapsed(), lag)?, read_window(pool, window)).await?;
                cache.sweep(OffsetDateTime::now_utc());
                // `load`, not `apply`: it is what restores trust once the markers fit under the
                // cap again, which `sweep` alone never does.
                cache.load(events, OffsetDateTime::now_utc());
            }
        }
    }
}

/// What is left of the revocation lag `elapsed` after the feed last heard from the database;
/// [`FeedError::Stalled`] once none is.
///
/// Every database call runs under this, not a fresh lag of its own: the cache claims to be at
/// most one lag behind, and a call started late in the lag would otherwise stretch that to two.
fn budget(elapsed: Duration, lag: Duration) -> Result<Duration, FeedError> {
    lag.checked_sub(elapsed)
        .filter(|left| !left.is_zero())
        .ok_or(FeedError::Stalled)
}

/// Every change inside the marker window, read against the database's clock.
///
/// The whole window, not just what is new since the last read: a change is timestamped before it
/// commits, and one that commits late would otherwise fall behind a cursor that only moves
/// forward. Re-applying a change merges by maximum.
async fn read_window(pool: &PgPool, window: time::Duration) -> Result<Vec<Event>, sqlx::Error> {
    let now = database_now(pool).await?;
    changes_since(pool, window_start(now, window)).await
}

/// The start of the window ending at `now`; never before the Unix epoch, so an extreme window
/// neither overflows nor leaves the range Postgres stores.
fn window_start(now: OffsetDateTime, window: time::Duration) -> OffsetDateTime {
    now.checked_sub(window)
        .map_or(OffsetDateTime::UNIX_EPOCH, |start| {
            start.max(OffsetDateTime::UNIX_EPOCH)
        })
}

/// Runs `call` with `deadline` as its deadline. Without one, a stuck query would stop the
/// heartbeat from running while the cache still reported itself healthy.
async fn within<T, E>(
    deadline: Duration,
    call: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, FeedError>
where
    FeedError: From<E>,
{
    match tokio::time::timeout(deadline, call).await {
        Ok(result) => result.map_err(FeedError::from),
        Err(_) => Err(FeedError::Deadline),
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
    use super::{FeedError, budget, parse, window_start};
    use std::time::Duration;
    use tessera_core::Event;
    use time::OffsetDateTime;
    use uuid::Uuid;

    /// The review caught it: each call had a fresh lag of its own, so a heartbeat started late in
    /// the lag could run a whole second lag before the cache degraded.
    #[test]
    fn a_call_started_partway_through_the_lag_gets_only_what_is_left() {
        let lag = Duration::from_secs(5);
        assert_eq!(budget(Duration::ZERO, lag).ok(), Some(lag));
        assert_eq!(
            budget(Duration::from_secs(4), lag).ok(),
            Some(Duration::from_secs(1))
        );
        for spent in [lag, Duration::from_secs(9)] {
            assert!(matches!(budget(spent, lag), Err(FeedError::Stalled)));
        }
    }

    /// The review caught it: subtracting an extreme window from the database's time overflowed.
    #[test]
    fn an_extreme_window_starts_at_the_unix_epoch() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp");
        assert_eq!(
            window_start(now, time::Duration::MAX),
            OffsetDateTime::UNIX_EPOCH
        );
        assert_eq!(
            window_start(now, time::Duration::hours(1)),
            now - time::Duration::hours(1)
        );
    }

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
