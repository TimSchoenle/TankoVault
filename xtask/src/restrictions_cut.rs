//! Owns carrying processing restrictions and objections across the tabula cut-over.
//!
//! Migration 0085 copies the ones in force out of the `dsr` schema into
//! `privacy_restriction_carryover` before it drops `dsr`; every processing site treats a row
//! there as in force. `import` records each row in tabula and deletes it in the same
//! transaction, so a retry after a failure, or after upkeep lifted an imported restriction,
//! never records one twice.

use tabula_core::{NewRestriction, Purpose, RestrictionBasis, RestrictionStore as _, SubjectRef};
use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_db::PgPool;
use time::OffsetDateTime;

/// One carried-over restriction.
#[derive(sqlx::FromRow)]
struct Carried {
    id: i64,
    subject_ref: String,
    purpose: String,
    basis: String,
    since: OffsetDateTime,
    lift_due_at: Option<OffsetDateTime>,
    lift_note: Option<String>,
    external_ref: Option<String>,
}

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
    let rows: Vec<Carried> = sqlx::query_as(
        "SELECT id, subject_ref, purpose, basis, since, lift_due_at, lift_note, external_ref \
         FROM privacy_restriction_carryover ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    let (mut recorded, mut scheduled) = (0_usize, 0_usize);
    for row in rows {
        // Row ids only: an error must not echo a subject id into the operator's log.
        let basis = RestrictionBasis::parse(&row.basis)
            .ok_or_else(|| anyhow::anyhow!("row {}: unknown basis", row.id))?;
        let mut new = NewRestriction::new(
            SubjectRef::new(row.subject_ref)
                .map_err(|_| anyhow::anyhow!("row {}: not a subject", row.id))?,
            Purpose::new(row.purpose)
                .map_err(|_| anyhow::anyhow!("row {}: not a purpose", row.id))?,
            basis,
        );
        new.external_ref = row.external_ref;
        let mut tx = store.begin().await?;
        let id = store.restrict(&mut *tx, &new, row.since).await?;
        if let (Some(due), Some(note)) = (row.lift_due_at, row.lift_note.as_deref())
            && store
                .schedule_lift(&mut *tx, id, note, due, OffsetDateTime::now_utc())
                .await?
                .is_some()
        {
            scheduled += 1;
        }
        let host = tabula_store_pg::transaction(&mut *tx)
            .ok_or_else(|| anyhow::anyhow!("the store opened a transaction of another kind"))?;
        sqlx::query("DELETE FROM privacy_restriction_carryover WHERE id = $1")
            .bind(row.id)
            .execute(&mut **host)
            .await?;
        store.commit(tx).await?;
        recorded += 1;
    }
    println!("recorded {recorded} restrictions in tabula, {scheduled} with a scheduled lift");
    Ok(())
}
