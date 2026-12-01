//! Owns applying recorded erasures again after a database restore brought erased accounts back.
//!
//! The blob-store ledger is the record: a restored database carries an older ledger table, or
//! none, but the objects were never part of the backup. Every account whose keyed digest is in
//! the objects is frozen and queued for a normal erasure, which the privacy service then runs.

use std::collections::BTreeSet;

use dsr_core::TaskClass;
use secrecy::SecretSlice;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure::{self, Freeze, FreezeOutcome, Origin, Refusal};
use tankovault_db::repo::privacy::sections::SINGLETON_CLASS;
use tankovault_domain::UserId;
use time::OffsetDateTime;

use crate::ledger::BlobLedger;

/// What one run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReapplyReport {
    /// Entries read from the ledger objects.
    pub ledger_entries: usize,
    /// Accounts found again, and the erasure jobs queued for them.
    pub queued: Vec<dsr_core::JobId>,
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
    key: &SecretSlice<u8>,
    max_attempts: u32,
) -> anyhow::Result<ReapplyReport> {
    let entries = ledger.entries().await?;
    let erased: BTreeSet<String> = entries.iter().map(|e| e.subject_hmac.clone()).collect();
    let mut report = ReapplyReport {
        ledger_entries: entries.len(),
        ..ReapplyReport::default()
    };
    if erased.is_empty() {
        return Ok(report);
    }
    let singleton_class = TaskClass::new(SINGLETON_CLASS)?;
    for id in erasure::account_ids(pool).await? {
        if !erased.contains(&tankovault_auth::ledger::subject_digest(key, id)) {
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
