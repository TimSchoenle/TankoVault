//! Owns carrying processing restrictions and objections across the tabula cut-over.
//!
//! Migration 0085 copies the ones in force out of the `dsr` schema into
//! `privacy_restriction_carryover` before it drops `dsr`; every processing site treats a row
//! there as in force. `import` moves each row into tabula through
//! [`restrictions::import_carryover`].

use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::restrictions;

/// `xtask privacy import-restrictions`: records every carried-over restriction in tabula, keeping
/// its start time and any scheduled lift, and empties `privacy_restriction_carryover`.
///
/// # Errors
/// When the cut-over migration has not run, a row does not parse, or the store fails; rows
/// recorded before the failure are gone from the table, the rest stay in force there.
pub(crate) async fn import(pool: &PgPool) -> anyhow::Result<()> {
    let migrated: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_tables \
                        WHERE schemaname = 'public' AND tablename = 'privacy_restriction_carryover')",
    )
    .fetch_one(pool)
    .await?;
    anyhow::ensure!(
        migrated,
        "privacy_restriction_carryover does not exist: deploy the release with the cut-over migration first"
    );
    let store = PgJobStore::new(pool.clone(), PgStoreConfig::default());
    let done = restrictions::import_carryover(pool, &store).await?;
    println!(
        "recorded {} restrictions in tabula, {} with a scheduled lift",
        done.recorded, done.scheduled
    );
    Ok(())
}
