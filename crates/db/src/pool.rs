//! Connection pool construction and migration running.

use crate::error::DbResult;
use secrecy::{ExposeSecret as _, SecretString};
use sqlx::Connection as _;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use std::str::FromStr as _;
use std::time::Duration;

/// How often a backend checks, while executing, that its client socket is still open.
///
/// What turns a closed connection into an aborted statement: Postgres otherwise notices a gone
/// client only when it next writes a result, which for a 30-second aggregate is 30 seconds of
/// work nobody will read.
const CLIENT_CONNECTION_CHECK: &str = "2s";

/// How long a released connection may take to answer a readiness probe before it is closed.
///
/// A healthy connection answers in one round trip. One that is still busy was released with a
/// statement in flight, because its caller's future was dropped, and keeping it would make the
/// next caller wait for that statement to finish.
const RELEASE_PROBE: Duration = Duration::from_secs(1);

/// The embedded migration set (compiled from `migrations/`, validated at build time).
///
/// `sqlx::migrate!` registers no dependency on the directory, so `build.rs` declares one.
/// Without it, adding a migration leaves the compiled set one behind and `migrate` reports
/// success having applied nothing; the first query against the missing table fails.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

/// How a pool is sized and how long its statements may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolSettings {
    /// Upper bound on open connections.
    pub max_connections: u32,
    /// How long a caller waits for a free connection before failing.
    pub acquire_timeout: Duration,
    /// Server-side ceiling on a single statement; `None` leaves Postgres's default (none).
    pub statement_timeout: Option<Duration>,
    /// Plan every execution of a prepared statement with its actual parameters.
    pub custom_plans: bool,
}

impl PoolSettings {
    /// Returns a pool with no statement ceiling.
    #[must_use]
    pub const fn new(max_connections: u32, acquire_timeout_secs: u64) -> Self {
        Self {
            max_connections,
            acquire_timeout: Duration::from_secs(acquire_timeout_secs),
            statement_timeout: None,
            custom_plans: false,
        }
    }

    /// Returns the same pool with every statement capped at `secs`; `0` removes the cap.
    #[must_use]
    pub const fn with_statement_timeout_secs(mut self, secs: u64) -> Self {
        self.statement_timeout = if secs == 0 {
            None
        } else {
            Some(Duration::from_secs(secs))
        };
        self
    }

    /// Returns the same pool, planning every statement for the parameters it was given.
    ///
    /// sqlx prepares each statement once per connection, and after five executions Postgres may
    /// switch it to a generic plan costed without parameter values. For a statement built from
    /// `$n IS NULL OR column = $n` arms that plan can use no partial or column index, so a filter
    /// that matches nothing walks the whole table: the console's flagged-decisions view measured
    /// 0.08 ms with a custom plan and 506 ms cold with the generic one, on a 100 000-row journal.
    /// The price is planning on every call, which is right for low-volume, filter-heavy traffic
    /// and wrong for a hot path.
    #[must_use]
    pub const fn with_custom_plans(mut self) -> Self {
        self.custom_plans = true;
        self
    }
}

/// Builds a Postgres connection pool.
///
/// `url` is a [`SecretString`], not `&str`: a DSN carries the password inline, and this is
/// the one funnel every service goes through, so it can't reach a log line as a bare `String`.
///
/// # Errors
/// Returns [`crate::DbError`] if the URL does not parse or the pool cannot establish an
/// initial connection.
pub async fn connect(url: &SecretString, settings: PoolSettings) -> DbResult<PgPool> {
    connect_with(PgConnectOptions::from_str(url.expose_secret())?, settings).await
}

/// [`connect`] for callers that already hold parsed options.
///
/// # A dropped query must not outlive its caller
///
/// sqlx cannot cancel a statement. When a request times out or its client disconnects, the
/// query future is dropped and the connection goes back to the pool with the statement still
/// running; the next caller to acquire it then blocks until that statement finishes before its
/// own is even sent. Under load that turns one slow aggregate into a queue of timeouts. Two
/// pieces close it, and both are needed:
///
/// - the release probe closes a connection that cannot answer within a second, so no
///   caller inherits a busy one;
/// - `client_connection_check_interval` makes the backend notice that close and abort the
///   statement, instead of finishing work nobody will read.
///
/// `statement_timeout` bounds what is left: a statement whose caller is still waiting.
///
/// # Errors
/// Returns [`crate::DbError`] if the pool cannot establish an initial connection.
pub async fn connect_with(options: PgConnectOptions, settings: PoolSettings) -> DbResult<PgPool> {
    let mut options =
        options.options([("client_connection_check_interval", CLIENT_CONNECTION_CHECK)]);
    if let Some(timeout) = settings.statement_timeout {
        options = options.options([("statement_timeout", format!("{}ms", timeout.as_millis()))]);
    }
    if settings.custom_plans {
        options = options.options([("plan_cache_mode", "force_custom_plan")]);
    }
    let pool = PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .acquire_timeout(settings.acquire_timeout)
        // Off trades a rare retryable error for skipping a `SELECT 1` probe per acquisition;
        // the pool already discards a connection whose query fails. The release probe below
        // runs in the pool's own task after the caller has its result, not on the request path.
        .test_before_acquire(false)
        .after_release(|conn, _| {
            Box::pin(async move {
                Ok(tokio::time::timeout(RELEASE_PROBE, conn.ping())
                    .await
                    .is_ok_and(|ping| ping.is_ok()))
            })
        })
        .connect_with(options)
        .await?;
    Ok(pool)
}

/// Begins a transaction under the pool's own statement ceiling.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn begin(pool: &PgPool) -> DbResult<sqlx::Transaction<'static, sqlx::Postgres>> {
    Ok(pool.begin().await?)
}

/// Commits `tx`.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only. An error does not prove a rollback: the connection can fail
/// after the server committed, so the outcome of a failed commit is unknown.
pub async fn commit(tx: sqlx::Transaction<'static, sqlx::Postgres>) -> DbResult<()> {
    Ok(tx.commit().await?)
}

/// Begins a transaction whose statements run under `ceiling` in place of the pool's own.
///
/// For work off the request path that is slower than the route class it is reached through,
/// such as a snapshot refresh that aggregates a whole table. The setting is transaction-local,
/// so the connection returns to the pool with its own ceiling intact.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn begin_with_statement_timeout(
    pool: &PgPool,
    ceiling: Duration,
) -> DbResult<sqlx::Transaction<'static, sqlx::Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query_scalar!(
        "SELECT set_config('statement_timeout', $1, true)",
        format!("{}ms", ceiling.as_millis()),
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(tx)
}

/// Runs all pending migrations. Safe to call on every service boot; the `render` tier or a
/// dedicated migration Job typically gates this before app rollout.
///
/// # Errors
/// Returns [`crate::DbError`] if a migration fails to apply.
pub async fn migrate(pool: &PgPool) -> DbResult<()> {
    MIGRATOR.run(pool).await?;
    Ok(())
}

/// The advisory lock [`lock_migrations`] takes, in the two-key form.
///
/// sqlx's migrator locks the single-`bigint` form, which Postgres keeps apart from this one, so
/// holding this never blocks the migrator it gates.
const MIGRATION_LOCK: (i32, i32) = (0x5456_4d47, 1);

/// How long [`lock_migrations`] waits between attempts while another session holds the lock.
const MIGRATION_LOCK_POLL: Duration = Duration::from_millis(250);

/// The deployment-wide migration lock, held on a session of its own until [`Self::release`].
///
/// Dropping it without `release` closes that session, which releases the lock as well.
pub struct MigrationLock {
    conn: sqlx::PgConnection,
}

impl MigrationLock {
    /// Releases the lock and closes its session.
    ///
    /// # Errors
    /// [`crate::DbError::Sqlx`] only; the lock is released with the session either way.
    pub async fn release(mut self) -> DbResult<()> {
        // Unchecked on purpose: a function call has nothing for the sqlx cache to check.
        sqlx::query("SELECT pg_advisory_unlock($1, $2)")
            .bind(MIGRATION_LOCK.0)
            .bind(MIGRATION_LOCK.1)
            .execute(&mut self.conn)
            .await?;
        self.conn.close().await?;
        Ok(())
    }
}

/// Takes the migration lock every migrator of a deployment runs under, polling until it is free.
///
/// Call it before the first migrator and hold it until the last has finished. A chart running
/// `bootstrap migrate` in every pod's initContainer starts a dozen migrators at once, and sqlx
/// serialises them with a blocking `pg_advisory_lock`: a session waiting in that call holds a
/// snapshot, and `CREATE INDEX CONCURRENTLY` waits for every older snapshot to end. The holder
/// then waits on the waiter while the waiter waits on the lock, and Postgres aborts one of them
/// as a deadlock. When it aborts the index build, the invalid index stays behind with its
/// migration unapplied, and every later run fails on "already exists" until someone drops it by
/// hand. `pg_try_advisory_lock` returns at once, so a session polling here never holds a
/// snapshot for longer than one round trip, and only the holder ever reaches sqlx's own lock.
///
/// The lock lives on a connection opened for it, not one from `pool`, so a pool of one
/// connection still has that connection for the migrators.
///
/// # Errors
/// [`crate::DbError::Sqlx`] when the session cannot be opened or a lock attempt fails.
pub async fn lock_migrations(pool: &PgPool) -> DbResult<MigrationLock> {
    let mut conn = sqlx::PgConnection::connect_with(&pool.connect_options()).await?;
    loop {
        // Unchecked on purpose: a function call has nothing for the sqlx cache to check.
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1, $2)")
            .bind(MIGRATION_LOCK.0)
            .bind(MIGRATION_LOCK.1)
            .fetch_one(&mut conn)
            .await?;
        if acquired {
            return Ok(MigrationLock { conn });
        }
        tokio::time::sleep(MIGRATION_LOCK_POLL).await;
    }
}

/// Drops and recreates the `public` schema, then reapplies every migration.
///
/// Destructive, and for local development only (`xtask reset`); no service calls it.
///
/// # Errors
/// Returns [`crate::DbError`] if the schema can't be recreated or a migration fails.
pub async fn reset(pool: &PgPool) -> DbResult<()> {
    sqlx::query("DROP SCHEMA IF EXISTS public CASCADE")
        .execute(pool)
        .await?;
    sqlx::query("CREATE SCHEMA public").execute(pool).await?;
    migrate(pool).await?;
    Ok(())
}
