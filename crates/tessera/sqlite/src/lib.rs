//! SQLite storage for the tessera session system, in `tessera_`-prefixed tables: the
//! [`SqliteStore`] behind [`tessera_core::Sessions`], the polling [`SqliteChangeSource`] that keeps
//! each process's [`tessera_core::RevocationCache`] current, and the [`SqliteReplayGuard`].
//!
//! **Locking.** SQLite has no row locks; it has one write lock per database. Every transaction
//! this crate opens starts with `BEGIN IMMEDIATE`, which takes that lock at once instead of at the
//! first write, so transactions that may write run one at a time, in the order they began. That
//! is what Postgres's subject row lock gives `tessera-pg`, for every subject at once: an epoch
//! bump waits for a mint in progress, so the token is current or stale the moment the bump
//! commits, never a stale token that looks current. The lock order (host rows first, then the
//! subject) cannot deadlock here, because the first write lock is the only lock. Readers are not
//! blocked in WAL mode, which [`connect_options`] selects. Every connection must have a busy
//! timeout, or a second writer fails at once with `SQLITE_BUSY` instead of waiting.
//!
//! Run [`migrate`] **before** the host's own migrations if its triggers insert into
//! `tessera_epoch_bumps`.

mod replay;
mod source;
mod store;

pub use replay::SqliteReplayGuard;
pub use source::{SqliteChangeSource, SqliteSubscription, ZeroPollInterval};
pub use store::{SqliteStore, SqliteStoreError};

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool};
use std::time::Duration;
use time::OffsetDateTime;

/// The migration history table, kept apart from the host's `_sqlx_migrations`.
pub const HISTORY_TABLE: &str = "tessera_sqlx_migrations";

/// How long a connection waits for another's write lock before failing.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Connection options for a database at `filename`: created if missing, WAL journal, foreign keys
/// on, and [`BUSY_TIMEOUT`]. A host that builds its own options must keep the last three.
#[must_use]
pub fn connect_options(filename: impl AsRef<std::path::Path>) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(filename)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT)
}

/// Runs this crate's migrations, recording them in [`HISTORY_TABLE`].
///
/// # Errors
/// The migration error from sqlx.
pub async fn migrate(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.dangerous_set_table_name(HISTORY_TABLE);
    let mut migrating = Migrating {
        connection: pool.acquire().await?,
        done: false,
    };
    migrator.run(&mut *migrating.connection).await?;
    migrating.done = true;
    Ok(())
}

/// A table rebuild turns foreign keys off and holds a transaction until its last statement. A
/// migration that fails or is cancelled before then must not hand that connection back to the
/// host's pool, so it is closed unless the run completed.
struct Migrating {
    connection: sqlx::pool::PoolConnection<sqlx::Sqlite>,
    done: bool,
}

impl Drop for Migrating {
    fn drop(&mut self) {
        if !self.done {
            self.connection.close_on_drop();
        }
    }
}

/// How long `tessera_changes` records are kept at least; see [`spawn_maintenance`].
pub const CHANGE_LOG_RETENTION: time::Duration = time::Duration::hours(1);

/// Spawns this backend's periodic cleanup on `pool` until `cancel` fires.
///
/// Ended sessions and dead refresh tokens older than `history` go every
/// [`tessera_feed::SESSION_PRUNE_EVERY`]; spent `DPoP` proof claims, and `source`'s change records
/// older than [`CHANGE_LOG_RETENTION`] (or twice the revocation lag, if longer), every
/// [`tessera_feed::REPLAY_PRUNE_EVERY`]. `history` is raised to
/// [`tessera_core::Policy::marker_window`] if shorter, because an ended session's row is what
/// refuses its last access tokens until they expire.
pub fn spawn_maintenance(
    pool: SqlitePool,
    source: SqliteChangeSource,
    policy: &tessera_core::Policy,
    history: time::Duration,
    cancel: tokio_util::sync::CancellationToken,
) {
    let history = history.max(policy.marker_window());
    let store = SqliteStore::new(pool.clone());
    tessera_feed::spawn_periodic(
        "tessera sessions",
        tessera_feed::SESSION_PRUNE_EVERY,
        cancel.clone(),
        move |now| {
            let store = store.clone();
            async move {
                let Some(before) = tessera_feed::cutoff(now, history) else {
                    return Ok(0);
                };
                let (sessions, tokens) = store.prune(before).await?;
                Ok::<_, SqliteStoreError>(sessions + tokens)
            }
        },
    );
    let retention = CHANGE_LOG_RETENTION.max(policy.revocation_lag * 2);
    let replay = SqliteReplayGuard::new(pool);
    tessera_feed::spawn_periodic(
        "tessera DPoP replay guard",
        tessera_feed::REPLAY_PRUNE_EVERY,
        cancel.clone(),
        move |now| {
            let replay = replay.clone();
            async move { replay.prune(now).await }
        },
    );
    tessera_feed::spawn_periodic(
        "tessera change log",
        tessera_feed::REPLAY_PRUNE_EVERY,
        cancel,
        move |now| {
            let source = source.clone();
            async move {
                let Some(before) = tessera_feed::cutoff(now, retention) else {
                    return Ok(0);
                };
                source.prune(before).await
            }
        },
    );
}

/// `at` as stored: microseconds since the Unix epoch, saturating outside `i64`.
pub(crate) fn micros(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1_000).unwrap_or(if at.unix_timestamp() < 0 {
        i64::MIN
    } else {
        i64::MAX
    })
}

/// A stored time; `None` for a value this crate never writes.
pub(crate) fn from_micros(stored: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(stored) * 1_000).ok()
}

#[cfg(test)]
mod tests {
    use super::{from_micros, micros};
    use time::OffsetDateTime;

    #[test]
    fn a_time_round_trips_through_its_stored_form_to_the_microsecond() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_800_000_000_123_456_789)
            .expect("timestamp");
        let back = from_micros(micros(at)).expect("in range");
        assert_eq!(back.unix_timestamp_nanos(), 1_800_000_000_123_456_000);
        assert_eq!(micros(OffsetDateTime::UNIX_EPOCH), 0);
        assert_eq!(from_micros(i64::MAX), None, "beyond what `time` represents");
    }
}
