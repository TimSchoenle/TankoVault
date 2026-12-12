//! The process's copy of the restrictions in force, for the sites that process many users at
//! once and must not join the engine's table.

use std::collections::HashSet;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use tabula_core::{Clock, Purpose, RestrictionCache, SubjectRef, TenantId};
use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_domain::{ProcessingPurpose, UserId};
use time::OffsetDateTime;

use crate::error::{DbError, DbResult};

/// How often [`Restrictions::run`] reads the change feed.
pub const REFRESH_EVERY: Duration = Duration::from_secs(5);

/// How old the copy may grow before it refuses to answer.
///
/// Twelve missed refreshes: long enough to ride out a database failover, short enough that a
/// restriction recorded through the API stops processing within a minute everywhere.
pub const MAX_AGE: Duration = Duration::from_secs(60);

struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// The restrictions in force, copied from `tabula.processing_restrictions`' change feed and from
/// the rows migration 0085 carried over that the import has not moved into tabula yet.
///
/// Empty and stale until the first [`Self::refresh`]; every answer then fails with
/// [`DbError::Restrictions`], and callers treat that as "restricted" (fail closed). Cloning is
/// cheap and shares the copy.
#[derive(Clone, Debug)]
pub struct Restrictions {
    cache: RestrictionCache,
    carryover: Arc<Carryover>,
}

/// `(subject_ref, purpose)` of every carried-over row, as of the last refresh.
#[derive(Debug)]
struct Carryover {
    pool: sqlx::PgPool,
    rows: RwLock<HashSet<(String, String)>>,
    /// Set once a refresh found the table empty: nothing writes to it after 0085, so it stays so.
    drained: AtomicBool,
}

impl Restrictions {
    /// An empty copy of the default tenant's restrictions, read over `pool`.
    #[must_use]
    pub fn new(pool: sqlx::PgPool) -> Self {
        let feed = Arc::new(PgJobStore::new(pool.clone(), PgStoreConfig::default()));
        Self {
            carryover: Arc::new(Carryover {
                pool,
                rows: RwLock::default(),
                drained: AtomicBool::new(false),
            }),
            cache: RestrictionCache::new(
                feed,
                Arc::new(WallClock),
                Some(TenantId::default()),
                MAX_AGE,
            ),
        }
    }

    /// Reads the carried-over rows, then every change since the last refresh. Returns how many
    /// changes it read.
    ///
    /// # Errors
    /// [`DbError::Sqlx`] when the carried-over rows cannot be read, [`DbError::JobStore`] when
    /// the feed cannot be read; the feed's copy is then left as it was and goes stale.
    pub async fn refresh(&self) -> DbResult<usize> {
        // Carry-over is read first: the import moves a row into tabula and deletes it in one
        // transaction, so reading the feed first could miss it in both places. It is published
        // last, and only shrinks once the feed caught up past the read: until then the moved
        // row may be absent from the copy's feed (held back, or a failed read), and dropping it
        // from the carry-over would leave it in neither.
        let read_at = OffsetDateTime::now_utc();
        let carried = self.carryover.read().await?;
        let changes = self.cache.refresh().await;
        let caught_up = changes.is_ok() && self.cache.synced_at().is_some_and(|at| at >= read_at);
        if let Some(rows) = carried {
            self.carryover.publish(rows, caught_up);
        }
        Ok(changes?)
    }

    /// Whether a refresh has reached the end of the feed within [`MAX_AGE`].
    #[must_use]
    pub fn synced(&self) -> bool {
        self.cache
            .synced_at()
            .is_some_and(|at| OffsetDateTime::now_utc() - at <= MAX_AGE)
    }

    /// Returns once the copy is fresh, refreshing it every second meanwhile.
    ///
    /// For a consumer whose redeliveries are counted: waiting here costs none of them, where
    /// failing on a stale copy spends one per attempt and can exhaust them during a long
    /// transaction that holds the feed back.
    pub async fn until_synced(&self) {
        while !self.synced() {
            if let Err(e) = self.refresh().await {
                tracing::warn!(error = %e, "restriction refresh failed");
            }
            if self.synced() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Refreshes every [`REFRESH_EVERY`] until `stop` resolves. A failed refresh is logged and
    /// retried on the next tick; the copy goes stale on its own if they keep failing.
    pub async fn run(self, stop: impl Future<Output = ()>) {
        let mut tick = tokio::time::interval(REFRESH_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tokio::pin!(stop);
        loop {
            tokio::select! {
                () = &mut stop => return,
                _ = tick.tick() => {}
            }
            // A refresh stalled on the database must not hold up shutdown; dropping it
            // leaves the copy as it was.
            tokio::select! {
                () = &mut stop => return,
                refreshed = self.refresh() => {
                    if let Err(e) = refreshed {
                        tracing::warn!(error = %e, "restriction refresh failed");
                    }
                }
            }
        }
    }

    /// Whether `user` has a restriction in force for `purpose`.
    ///
    /// # Errors
    /// [`DbError::Restrictions`] when the copy is stale; the caller must not process.
    pub fn is_restricted(&self, user: UserId, purpose: ProcessingPurpose) -> DbResult<bool> {
        let subject = subject(user)?;
        let purpose = Purpose::new(purpose.as_str())
            .map_err(|e| DbError::JobStore(tabula_core::StoreError::Corrupt(e.to_string())))?;
        let in_tabula = self.cache.is_restricted(&subject, &purpose)?;
        Ok(in_tabula || self.carryover.holds(subject.id(), purpose.as_str()))
    }
}

impl Carryover {
    /// The carried-over rows now, or `None` once the table was seen empty.
    async fn read(&self) -> DbResult<Option<HashSet<(String, String)>>> {
        if self.drained.load(Ordering::Acquire) {
            return Ok(None);
        }
        let rows =
            sqlx::query!("SELECT DISTINCT subject_ref, purpose FROM privacy_restriction_carryover")
                .fetch_all(&self.pool)
                .await?;
        Ok(Some(
            rows.into_iter()
                .map(|r| (r.subject_ref, r.purpose))
                .collect(),
        ))
    }

    /// Installs `rows`; without `replace`, adds them to the rows already held.
    fn publish(&self, rows: HashSet<(String, String)>, replace: bool) {
        let mut held = self.rows.write().unwrap_or_else(PoisonError::into_inner);
        if replace {
            *held = rows;
        } else {
            held.extend(rows);
        }
        if held.is_empty() {
            // Nothing writes to the table after 0085, so it stays empty.
            self.drained.store(true, Ordering::Release);
        }
    }

    fn holds(&self, subject: &str, purpose: &str) -> bool {
        self.rows
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(subject.to_owned(), purpose.to_owned()))
    }
}

fn subject(user: UserId) -> DbResult<SubjectRef> {
    SubjectRef::new(user.as_uuid().to_string())
        .map_err(|e| DbError::JobStore(tabula_core::StoreError::Corrupt(e.to_string())))
}
