//! Postgres storage for the tessera session system, in its own `tessera` schema: the
//! [`PgStore`] behind [`tessera_core::Sessions`], the change feed that keeps each instance's
//! [`tessera_core::RevocationCache`] current, and the shared `DPoP` replay guard.
//!
//! [`start`] does all of it in one call. The host runs it (or [`migrate`]) **before** its own
//! migrations: its triggers call
//! `tessera.bump_epoch`, and this schema references no host table.

mod feed;
mod replay;
mod store;

pub use feed::{FeedError, PgChangeSource, PgSubscription, run_feed};
pub use replay::PgReplayGuard;
pub use store::{PgStore, PgStoreError};
pub use tessera_feed::FeedConfig;

use std::sync::Arc;
use tessera_core::{Host, Policy, RevocationCache, Sessions, TokenKeys};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

/// The schema everything lives in.
pub const SCHEMA: &str = "tessera";

/// The migration history table, kept apart from the host's.
pub const HISTORY_TABLE: &str = "tessera._sqlx_migrations";

/// The `LISTEN` channel epoch bumps and ended sessions are announced on.
pub const CHANNEL: &str = "tessera_auth";

/// Runs this crate's migrations.
///
/// The history lives in [`HISTORY_TABLE`], not the host's `public._sqlx_migrations`, so the two
/// migrators never see each other's versions.
///
/// # Errors
/// The migration error from sqlx.
pub async fn migrate(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.create_schema(SCHEMA);
    migrator.dangerous_set_table_name(HISTORY_TABLE);
    migrator.run(pool).await
}

/// The session system on Postgres, started by [`start`].
pub struct Started<H: Host<PgStore>> {
    /// The session system: start, refresh, end and list sessions through it.
    pub sessions: Arc<Sessions<H, PgStore>>,
    /// This instance's revocation cache, which the feed keeps; hand it to the gate.
    pub cache: Arc<RevocationCache>,
    /// The `DPoP` replay guard every instance shares; prune it periodically
    /// ([`PgReplayGuard::prune`]).
    pub replay: PgReplayGuard,
    /// The change feed, running until the cancellation token fires. It degrades the cache
    /// itself if it ever stops for another reason.
    pub feed: tokio::task::JoinHandle<Result<(), FeedError>>,
}

/// Starts the session system on `pool` in one call: runs [`migrate`], builds [`Sessions`] over a
/// [`PgStore`] with `host`, `keys` and `policy`, and spawns the change feed into a fresh
/// revocation cache until `cancel` fires.
///
/// Call it before the host's own migrations, which may reference `tessera.bump_epoch`. The
/// cache starts degraded, so a gate checks every token in storage until the feed has loaded it.
///
/// # Errors
/// The migration error from sqlx.
pub async fn start<H: Host<PgStore>>(
    pool: sqlx::PgPool,
    host: H,
    keys: TokenKeys,
    policy: Policy,
    cancel: CancellationToken,
) -> Result<Started<H>, sqlx::migrate::MigrateError> {
    migrate(&pool).await?;
    let cache = Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc()));
    let feed = tokio::spawn(run_feed(
        pool.clone(),
        Arc::clone(&cache),
        policy,
        FeedConfig::for_policy(&policy),
        cancel,
    ));
    Ok(Started {
        sessions: Arc::new(Sessions::new(
            host,
            PgStore::new(pool.clone()),
            keys,
            policy,
        )),
        cache,
        replay: PgReplayGuard::new(pool),
        feed,
    })
}
