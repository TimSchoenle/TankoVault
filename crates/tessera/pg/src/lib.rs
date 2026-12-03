//! Postgres storage for the tessera session system, in its own `tessera` schema: the
//! [`PgStore`] behind [`tessera_core::Sessions`], the change feed that keeps each instance's
//! [`tessera_core::RevocationCache`] current, and the shared `DPoP` replay guard.
//!
//! The host runs [`migrate`] **before** its own migrations: its triggers call
//! `tessera.bump_epoch`, and this schema references no host table.

mod feed;
mod replay;
mod store;

pub use feed::{FeedError, PgChangeSource, PgSubscription, run_feed};
pub use replay::PgReplayGuard;
pub use store::{PgStore, PgStoreError};
pub use tessera_feed::FeedConfig;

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
