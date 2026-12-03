//! The change source over SQLite, which has no notifications: the subscription polls.

use crate::{from_micros, micros};
use sqlx::SqlitePool;
use std::collections::VecDeque;
use std::time::Duration;
use tessera_core::Event;
use tessera_feed::{ChangeSource, Message, Subscription};
use time::OffsetDateTime;
use uuid::Uuid;

/// Why a [`SqliteChangeSource`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the SQLite change source's poll interval is zero")]
pub struct ZeroPollInterval;

/// The `tessera_` tables as a [`ChangeSource`].
///
/// Its subscription reads `tessera_changes` every `interval` and reports each new change as a
/// hint, and a successful read with no change as proof that it is alive, so `interval` must be
/// well under the policy's revocation lag or the feed degrades for silence.
#[derive(Debug, Clone)]
pub struct SqliteChangeSource {
    pool: SqlitePool,
    interval: Duration,
}

impl SqliteChangeSource {
    /// A source on `pool`, polling every `interval`.
    ///
    /// # Errors
    /// [`ZeroPollInterval`] for a zero `interval`, which would poll without pause.
    pub fn new(pool: SqlitePool, interval: Duration) -> Result<Self, ZeroPollInterval> {
        if interval.is_zero() {
            return Err(ZeroPollInterval);
        }
        Ok(Self { pool, interval })
    }

    /// Deletes change records written before `before`, returning how many. Run it now and then
    /// with `before` well behind the revocation lag: a follower further behind than that has
    /// already degraded and reloads from the tables, not from the records.
    ///
    /// # Errors
    /// The database's error.
    pub async fn prune(&self, before: OffsetDateTime) -> Result<u64, sqlx::Error> {
        let before = micros(before);
        Ok(
            sqlx::query!("DELETE FROM tessera_changes WHERE stamped_at < $1", before)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }
}

/// A poller standing in for a notification channel, its cursor the last `tessera_changes`
/// sequence number it reported.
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
        // Nothing below changes `self` until the read completes, so a drop mid-read only repeats it.
        let records = sqlx::query!(
            "SELECT seq, subject, session AS \"session: Uuid\" FROM tessera_changes              WHERE seq > $1 ORDER BY seq",
            self.cursor,
        )
        .fetch_all(&self.pool)
        .await?;
        self.next_read = tokio::time::Instant::now() + self.interval;
        let now = OffsetDateTime::now_utc();
        for record in records {
            self.cursor = self.cursor.max(record.seq);
            // Placeholders beside the identity: the feed confirms every hint against the tables,
            // which supply the epoch and the time.
            let hint = match (record.subject, record.session) {
                (Some(subject), _) => Event::Epoch {
                    subject,
                    epoch: 0,
                    at: now,
                },
                (None, Some(session)) => Event::SessionEnded { session, at: now },
                (None, None) => continue,
            };
            self.pending.push_back(hint);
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
        // Starts after the last committed change: what came before is the feed's first load, and
        // anything committed from here on has a higher sequence number.
        let cursor = sqlx::query_scalar!(
            "SELECT coalesce(max(seq), 0) AS \"seq!: i64\" FROM tessera_changes"
        )
        .fetch_one(&self.pool)
        .await?;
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
