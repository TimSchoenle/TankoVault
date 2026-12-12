//! Owns applying recorded erasures again after a database restore brought erased accounts back.
//!
//! tabula's blob-store ledger is the record: a restored database carries an older ledger table,
//! but the objects were never part of the backup. Every account whose keyed digest is in the
//! objects is frozen and queued for a normal erasure, which the privacy service then runs.
//!
//! Not `tabula_runtime::reapply_erasures`: that creates the job alone, and an erasure here must
//! start with the host's freeze in the same transaction.

use tabula_core::{LedgerKey, SubjectRef, TaskClass};
use tabula_runtime::BlobLedger;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure::{self, Freeze, FreezeOutcome, Origin, Refusal};
use tankovault_db::repo::privacy::sections::SINGLETON_CLASS;
use tankovault_domain::UserId;
use time::OffsetDateTime;

/// What one run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReapplyReport {
    /// Entries read from the ledger objects.
    pub ledger_entries: usize,
    /// Accounts found again, and the erasure jobs queued for them.
    pub queued: Vec<tabula_core::JobId>,
    /// Accounts already being erased; nothing was done.
    pub already_erasing: usize,
    /// Accounts the guards refused, by reason; nothing was done.
    pub refused: Vec<Refusal>,
}

/// Freezes and queues an erasure for every account the ledger names.
///
/// Safe to run twice: an account already frozen is counted, not frozen again.
///
/// # Errors
/// The first blob-store or database failure; accounts handled before it stay handled.
pub async fn reapply_erasures(
    pool: &PgPool,
    ledger: &BlobLedger,
    key: &LedgerKey,
    max_attempts: u32,
) -> anyhow::Result<ReapplyReport> {
    let erased = ledger.recorded().await?;
    let mut report = ReapplyReport {
        ledger_entries: erased.len(),
        ..ReapplyReport::default()
    };
    if erased.is_empty() {
        return Ok(report);
    }
    let singleton_class = TaskClass::new(SINGLETON_CLASS)?;
    for id in erasure::account_ids(pool).await? {
        let subject = SubjectRef::new(id.to_string())?;
        if !erased.contains(&(subject.tenant().clone(), key.digest(&subject))) {
            continue;
        }
        let freeze = Freeze {
            subject: UserId::from_uuid(id),
            actor: None,
            refuse_self: false,
            request: None,
            origin: Origin::Reapply,
            deadline: None,
            max_attempts,
            singleton_class: singleton_class.clone(),
        };
        let mut tx = tankovault_db::begin(pool).await?;
        match erasure::freeze(&mut tx, &freeze, OffsetDateTime::now_utc()).await? {
            FreezeOutcome::Frozen(job) => {
                tankovault_db::commit(tx).await?;
                report.queued.push(job);
            }
            FreezeOutcome::AlreadyErasing(_) => report.already_erasing += 1,
            FreezeOutcome::Refused(refusal) => report.refused.push(refusal),
            FreezeOutcome::NotFound => {}
        }
    }
    Ok(report)
}
