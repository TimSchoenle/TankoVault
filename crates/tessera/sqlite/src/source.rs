//! The change source over SQLite, which has no notifications: the subscription polls.

use crate::{from_micros, micros};
use sqlx::SqlitePool;
use std::collections::VecDeque;
use std::time::Duration;
use tessera_core::Event;
use tessera_feed::{ChangeSource, Message, Subscription};
use time::OffsetDateTime;
use uuid::Uuid;

/// How far each poll looks back before the newest change it has seen, against a clock that
/// stepped backwards between two writes. Re-applied changes merge by maximum.
const OVERLAP_MICROS: i64 = 1_000_000;

/// The `tessera_` tables as a [`ChangeSource`].
///
/// Its subscription reads the database every `interval` and reports each new change as a hint,
/// and a successful read with no change as proof that it is alive, so `interval` must be well
/// under the policy's revocation lag or the feed degrades for silence.
#[derive(Debug, Clone)]
pub struct SqliteChangeSource {
    pool: SqlitePool,
    interval: Duration,
}

impl SqliteChangeSource {
    /// A source on `pool`, polling every `interval`.
    #[must_use]
    pub fn new(pool: SqlitePool, interval: Duration) -> Self {
        Self { pool, interval }
    }
}

/// A poller standing in for a notification channel.
///
/// Its cursor is the newest change seen, not the time of the last read. Writers hold the write
/// lock from their first statement to their commit and stamp their changes inside it, so a change
/// not yet committed at one read carries a stamp later than every change that read saw, and the
/// next read still finds it.
pub struct SqliteSubscription {
    pool: SqlitePool,
    interval: Duration,
    /// When the next read is due. Kept here, not slept on inside `recv`: the feed drops `recv`
    /// whenever one of its timers fires first, and a sleep restarted on every drop never ends.
    next_read: tokio::time::Instant,
    cursor: i64,
    pending: VecDeque<Event>,
}

impl Subscription for SqliteSubscription {
    type Error = sqlx::Error;

    async fn recv(&mut self) -> Result<Option<Message>, sqlx::Error> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(Some(Message::Hint(event)));
        }
        tokio::time::sleep_until(self.next_read).await;
        let since = self.cursor.saturating_sub(OVERLAP_MICROS);
        // Nothing below changes `self` until the read completes, so a drop mid-read only repeats it.
        let changes = read_changes(&self.pool, since).await?;
        self.next_read = tokio::time::Instant::now() + self.interval;
        for (stamp, event) in changes {
            self.cursor = self.cursor.max(stamp);
            self.pending.push_back(event);
        }
        Ok(Some(
            self.pending
                .pop_front()
                .map_or(Message::Heard, Message::Hint),
        ))
    }
}

impl ChangeSource for SqliteChangeSource {
    type Error = sqlx::Error;
    type Subscription = SqliteSubscription;

    async fn subscribe(&self) -> Result<SqliteSubscription, sqlx::Error> {
        // Starts at the database's present: what came before is the feed's first load.
        let cursor = database_now(&self.pool).await?;
        Ok(SqliteSubscription {
            pool: self.pool.clone(),
            interval: self.interval,
            next_read: tokio::time::Instant::now() + self.interval,
            cursor,
            pending: VecDeque::new(),
        })
    }

    fn heartbeat(&self) -> impl Future<Output = Result<(), sqlx::Error>> + Send {
        // The subscription proves itself on every poll.
        std::future::ready(Ok(()))
    }

    async fn now(&self) -> Result<OffsetDateTime, sqlx::Error> {
        let now = database_now(&self.pool).await?;
        from_micros(now).ok_or_else(|| corrupt("the database clock is out of range"))
    }

    async fn changes_since(&self, since: OffsetDateTime) -> Result<Vec<Event>, sqlx::Error> {
        Ok(read_changes(&self.pool, micros(since))
            .await?
            .into_iter()
            .map(|(_, event)| event)
            .collect())
    }

    async fn confirm(&self, hint: &Event) -> Result<Option<Event>, sqlx::Error> {
        confirm(&self.pool, hint).await
    }
}

fn corrupt(what: &'static str) -> sqlx::Error {
    sqlx::Error::Decode(what.into())
}

fn stamped(stamp: i64) -> Result<OffsetDateTime, sqlx::Error> {
    from_micros(stamp).ok_or_else(|| corrupt("a stored time is out of range"))
}

async fn database_now(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!("SELECT CAST(unixepoch('subsec') * 1000000 AS INTEGER) AS \"now!: i64\"")
        .fetch_one(pool)
        .await
}

/// Every epoch bump and ended session stamped after `since` by the database's clock, with its
/// stamp: the cursor and `since` are on that clock too, never on a caller's.
pub(crate) async fn read_changes(
    pool: &SqlitePool,
    since: i64,
) -> Result<Vec<(i64, Event)>, sqlx::Error> {
    let epochs = sqlx::query!(
        "SELECT subject, epoch, bumped_at FROM tessera_subject_epochs WHERE bumped_at > $1",
        since,
    )
    .fetch_all(pool)
    .await?;
    let ended = sqlx::query!(
        "SELECT id AS \"id: Uuid\", revoked_at AS \"revoked_at!\", \
                revoked_stamp AS \"revoked_stamp!\" \
         FROM tessera_sessions WHERE revoked_stamp > $1",
        since,
    )
    .fetch_all(pool)
    .await?;
    let mut changes = Vec::with_capacity(epochs.len() + ended.len());
    for r in epochs {
        changes.push((
            r.bumped_at,
            Event::Epoch {
                subject: r.subject,
                epoch: r.epoch,
                at: stamped(r.bumped_at)?,
            },
        ));
    }
    for r in ended {
        changes.push((
            r.revoked_stamp,
            Event::SessionEnded {
                session: r.id,
                at: stamped(r.revoked_at)?,
            },
        ));
    }
    Ok(changes)
}

/// The change a hint claims, as the database records it; `None` when it records no such change.
pub(crate) async fn confirm(pool: &SqlitePool, hint: &Event) -> Result<Option<Event>, sqlx::Error> {
    match hint {
        Event::Epoch { subject, .. } | Event::SubjectGone { subject, .. } => {
            let Some(row) = sqlx::query!(
                "SELECT epoch, bumped_at FROM tessera_subject_epochs WHERE subject = $1",
                subject,
            )
            .fetch_optional(pool)
            .await?
            else {
                return Ok(None);
            };
            Ok(Some(Event::Epoch {
                subject: subject.clone(),
                epoch: row.epoch,
                at: stamped(row.bumped_at)?,
            }))
        }
        Event::SessionEnded { session, .. } => {
            let revoked = sqlx::query_scalar!(
                "SELECT revoked_at AS \"revoked_at!\" FROM tessera_sessions \
                 WHERE id = $1 AND revoked_at IS NOT NULL",
                session,
            )
            .fetch_optional(pool)
            .await?;
            revoked
                .map(|at| {
                    Ok(Event::SessionEnded {
                        session: *session,
                        at: stamped(at)?,
                    })
                })
                .transpose()
        }
    }
}
