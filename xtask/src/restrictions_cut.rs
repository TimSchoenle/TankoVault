//! Owns carrying processing restrictions and objections across the tabula cut-over.
//!
//! Migration 0085 drops the `dsr` schema, restrictions included. `export` reads the ones in force
//! out of `dsr` before that migration runs; `import` records them in tabula afterwards. A
//! restriction left behind would let processing resume that the subject stopped (Art. 18/21), so
//! both refuse to run on the wrong side of the cut.

use std::io::{BufRead as _, Write as _};

use serde::{Deserialize, Serialize};
use tabula_core::{
    NewRestriction, Purpose, RestrictionBasis, RestrictionStore as _, StoreError, SubjectRef,
};
use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_db::PgPool;
use time::OffsetDateTime;

/// One restriction in force, as the export file holds it.
#[derive(Serialize, Deserialize, sqlx::FromRow)]
struct Line {
    subject_ref: String,
    purpose: String,
    basis: String,
    #[serde(with = "time::serde::rfc3339")]
    since: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    lift_due_at: Option<OffsetDateTime>,
    lift_note: Option<String>,
    external_ref: Option<String>,
}

/// `xtask privacy export-restrictions --out <file>`: writes every restriction in force in `dsr`
/// as JSON lines. The file names subjects: keep it with the database backups, delete it after
/// the import.
///
/// # Errors
/// When the `dsr` schema is gone (the cut already ran), a query fails or the file cannot be
/// written.
pub(crate) async fn export(pool: &PgPool, args: &[String]) -> anyhow::Result<()> {
    let out = flag(args, "--out")?;
    let present: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'dsr')")
            .fetch_one(pool)
            .await?;
    anyhow::ensure!(
        present,
        "schema `dsr` does not exist: the cut-over migration already ran, run this before it"
    );
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT subject_ref, purpose, basis, since, lift_due_at, lift_note, external_ref \
         FROM dsr.processing_restrictions WHERE lifted_at IS NULL ORDER BY since, id",
    )
    .fetch_all(pool)
    .await?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // The file names subjects: readable by its owner only, from the moment it exists.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = std::io::BufWriter::new(
        options
            .open(out)
            .map_err(|e| anyhow::anyhow!("create {out}: {e}"))?,
    );
    for line in &rows {
        serde_json::to_writer(&mut file, line)?;
        file.write_all(b"\n")?;
    }
    file.flush()?;
    println!("exported {} restrictions in force to {out}", rows.len());
    Ok(())
}

/// `xtask privacy import-restrictions --in <file>`: records every exported restriction in tabula,
/// keeping its start time and any scheduled lift. Safe to run twice: a restriction already in
/// force for the same subject and purpose is kept, not duplicated.
///
/// # Errors
/// When the `dsr` schema still exists (the cut has not run), a line does not parse, or the store
/// fails; restrictions recorded before the failure stay recorded.
pub(crate) async fn import(pool: &PgPool, args: &[String]) -> anyhow::Result<()> {
    let path = flag(args, "--in")?;
    let present: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'dsr')")
            .fetch_one(pool)
            .await?;
    anyhow::ensure!(
        !present,
        "schema `dsr` still exists: deploy the release with the cut-over migration first"
    );
    let store = PgJobStore::new(pool.clone(), PgStoreConfig::default());
    let file = std::io::BufReader::new(
        std::fs::File::open(path).map_err(|e| anyhow::anyhow!("open {path}: {e}"))?,
    );
    let (mut recorded, mut scheduled) = (0_usize, 0_usize);
    for (n, line) in file.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        // Line numbers only: a parse error must not echo a subject id into the operator's log.
        let line: Line = serde_json::from_str(&line)
            .map_err(|_| anyhow::anyhow!("line {}: not an exported restriction", n + 1))?;
        let basis = RestrictionBasis::parse(&line.basis)
            .ok_or_else(|| anyhow::anyhow!("line {}: unknown basis", n + 1))?;
        let mut new = NewRestriction::new(
            SubjectRef::new(line.subject_ref)?,
            Purpose::new(line.purpose)?,
            basis,
        );
        new.external_ref = line.external_ref;
        let mut tx = store.begin().await?;
        let id = store.restrict(&mut *tx, &new, line.since).await?;
        if let (Some(due), Some(note)) = (line.lift_due_at, line.lift_note.as_deref()) {
            // `None` on a second run: the lift is already scheduled.
            if store
                .schedule_lift(&mut *tx, id, note, due, OffsetDateTime::now_utc())
                .await?
                .is_some()
            {
                scheduled += 1;
            }
        }
        store
            .commit(tx)
            .await
            .map_err(|e: StoreError| anyhow::anyhow!(e))?;
        recorded += 1;
    }
    println!("recorded {recorded} restrictions in tabula, {scheduled} with a scheduled lift");
    Ok(())
}

fn flag<'a>(args: &'a [String], name: &str) -> anyhow::Result<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
        .ok_or_else(|| anyhow::anyhow!("{name} <file> is required"))
}
