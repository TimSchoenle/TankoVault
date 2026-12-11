//! The process's copy of the restrictions in force, for the sites that process many users at
//! once and must not join the engine's table.

use std::future::Future;
use std::sync::Arc;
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

/// The restrictions in force, copied from `tabula.processing_restrictions`' change feed.
///
/// Empty and stale until the first [`Self::refresh`]; every answer then fails with
/// [`DbError::Restrictions`], and callers treat that as "restricted" (fail closed). Cloning is
/// cheap and shares the copy.
#[derive(Clone, Debug)]
pub struct Restrictions {
    cache: RestrictionCache,
}

impl Restrictions {
    /// An empty copy of the default tenant's restrictions, read over `pool`.
    #[must_use]
    pub fn new(pool: sqlx::PgPool) -> Self {
        let feed = Arc::new(PgJobStore::new(pool, PgStoreConfig::default()));
        Self {
            cache: RestrictionCache::new(
                feed,
                Arc::new(WallClock),
                Some(TenantId::default()),
                MAX_AGE,
            ),
        }
    }

    /// Reads every change since the last refresh. Returns how many it read.
    ///
    /// # Errors
    /// [`DbError::JobStore`] when the feed cannot be read; the copy is then left as it was.
    pub async fn refresh(&self) -> DbResult<usize> {
        Ok(self.cache.refresh().await?)
    }

    /// Whether a refresh has reached the end of the feed within [`MAX_AGE`].
    #[must_use]
    pub fn synced(&self) -> bool {
        self.cache
            .synced_at()
            .is_some_and(|at| OffsetDateTime::now_utc() - at <= MAX_AGE)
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
                _ = tick.tick() => {
                    if let Err(e) = self.refresh().await {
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
        Ok(self.cache.is_restricted(&subject, &purpose)?)
    }
}

fn subject(user: UserId) -> DbResult<SubjectRef> {
    SubjectRef::new(user.as_uuid().to_string())
        .map_err(|e| DbError::JobStore(tabula_core::StoreError::Corrupt(e.to_string())))
}
