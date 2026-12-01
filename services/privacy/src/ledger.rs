//! Owns the blob-store copy of the erasure ledger, the one a database restore cannot roll back,
//! and the reconciler that keeps it complete.
//!
//! One append-only object per month, `ledger/erasures-<yyyy-mm>.ndjson`, one entry per line. An
//! append is a read-modify-write, so two workers appending at once can lose a line; the
//! reconciler copies every table row missing from the objects, which heals that and any append
//! that failed after its finalise committed.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use dsr_core::{BlobError, BlobKey, BlobStore};
use futures::TryStreamExt as _;
use serde::{Deserialize, Serialize};
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::erasure;
use tankovault_service::CancellationToken;
use tankovault_service::audit::{AuditEvent, AuditSink};
use time::format_description::well_known::Rfc3339;
use time::{Month, OffsetDateTime};
use tokio::sync::Mutex;

/// Prefix of every ledger object.
pub const LEDGER_PREFIX: &str = "ledger";

/// Most failed erasures one pass audits.
const AUDIT_BATCH: u32 = 100;

/// One ledger entry, as a line of an object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerLine {
    /// Keyed digest of the erased account id.
    pub subject_hmac: String,
    /// When the erasure finalised, RFC 3339.
    pub erased_at: String,
}

/// The ledger objects in a blob store.
#[derive(Clone)]
pub struct BlobLedger {
    blobs: Arc<dyn BlobStore>,
    lock: Arc<Mutex<()>>,
}

/// The object holding the entries of `at`'s month.
///
/// # Errors
/// [`BlobError::Key`], which a date cannot cause.
pub fn object_for(at: OffsetDateTime) -> Result<BlobKey, BlobError> {
    let at = at.to_offset(time::UtcOffset::UTC);
    Ok(BlobKey::new(format!(
        "{LEDGER_PREFIX}/erasures-{:04}-{:02}.ndjson",
        at.year(),
        u8::from(at.month())
    ))?)
}

/// The first instant after the month an object holds, or `None` for a key that is not one.
fn month_end(key: &str) -> Option<OffsetDateTime> {
    let stem = key
        .strip_prefix(&format!("{LEDGER_PREFIX}/erasures-"))?
        .strip_suffix(".ndjson")?;
    let (year, month) = stem.split_once('-')?;
    let year: i32 = year.parse().ok()?;
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    let (year, month) = if month == Month::December {
        (year + 1, Month::January)
    } else {
        (year, month.next())
    };
    let date = time::Date::from_calendar_date(year, month, 1).ok()?;
    Some(date.midnight().assume_utc())
}

impl BlobLedger {
    /// The ledger in `blobs`.
    #[must_use]
    pub fn new(blobs: Arc<dyn BlobStore>) -> Self {
        Self {
            blobs,
            lock: Arc::new(Mutex::new(())),
        }
    }

    /// Every object's key.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn objects(&self) -> Result<Vec<BlobKey>, BlobError> {
        let prefix = BlobKey::new(LEDGER_PREFIX)?;
        let far = OffsetDateTime::now_utc() + time::Duration::days(1);
        let mut keys: Vec<BlobKey> = self
            .blobs
            .list_before(&prefix, far)
            .await?
            .try_collect()
            .await?;
        keys.sort();
        Ok(keys)
    }

    /// The entries of one object. A line that does not parse is skipped and logged.
    ///
    /// # Errors
    /// The blob store's, other than a missing object, which has no entries.
    pub async fn read(&self, key: &BlobKey) -> Result<Vec<LedgerLine>, BlobError> {
        let body = match self.blobs.get_stream(key).await {
            Ok(body) => body,
            Err(BlobError::NotFound(_)) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let chunks: Vec<Bytes> = body.try_collect().await?;
        let text = String::from_utf8_lossy(&chunks.concat()).into_owned();
        Ok(text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| match serde_json::from_str::<LedgerLine>(line) {
                Ok(entry) => Some(entry),
                Err(error) => {
                    tracing::warn!(%error, object = %key, "skipping an unreadable ledger line");
                    None
                }
            })
            .collect())
    }

    /// Every entry of every object.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn entries(&self) -> Result<Vec<LedgerLine>, BlobError> {
        let mut all = Vec::new();
        for key in self.objects().await? {
            all.extend(self.read(&key).await?);
        }
        Ok(all)
    }

    /// Appends one entry to its month's object, unless the object already holds the digest.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn append(
        &self,
        subject_hmac: &str,
        erased_at: OffsetDateTime,
    ) -> Result<(), BlobError> {
        self.append_all(&[(subject_hmac.to_owned(), erased_at)])
            .await
    }

    async fn append_all(&self, entries: &[(String, OffsetDateTime)]) -> Result<(), BlobError> {
        let _guard = self.lock.lock().await;
        let mut by_object: std::collections::BTreeMap<BlobKey, Vec<LedgerLine>> =
            std::collections::BTreeMap::new();
        for (digest, at) in entries {
            let line = LedgerLine {
                subject_hmac: digest.clone(),
                erased_at: at
                    .format(&Rfc3339)
                    .map_err(|e| BlobError::Io(std::io::Error::other(e)))?,
            };
            by_object.entry(object_for(*at)?).or_default().push(line);
        }
        for (key, new) in by_object {
            let mut lines = self.read(&key).await?;
            let known: BTreeSet<String> = lines.iter().map(|l| l.subject_hmac.clone()).collect();
            let before = lines.len();
            lines.extend(new.into_iter().filter(|l| !known.contains(&l.subject_hmac)));
            if lines.len() == before {
                continue;
            }
            let mut body = String::new();
            for line in &lines {
                body.push_str(
                    &serde_json::to_string(line)
                        .map_err(|e| BlobError::Io(std::io::Error::other(e)))?,
                );
                body.push('\n');
            }
            let stream = futures::stream::once(async move { Ok(Bytes::from(body)) });
            self.blobs.put_stream(&key, Box::pin(stream)).await?;
        }
        Ok(())
    }

    /// Deletes every object whose month ended before `cutoff`, returning how many.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn sweep(&self, cutoff: OffsetDateTime) -> Result<u64, BlobError> {
        let _guard = self.lock.lock().await;
        let mut deleted = 0;
        for key in self.objects().await? {
            if month_end(key.as_str()).is_some_and(|end| end <= cutoff) {
                self.blobs.delete(&key).await?;
                deleted += 1;
            }
        }
        Ok(deleted)
    }
}

/// What one reconcile pass changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Table rows copied into the objects.
    pub copied: usize,
    /// Expired table rows deleted.
    pub swept_rows: u64,
    /// Expired objects deleted.
    pub swept_objects: u64,
    /// Failed erasures audited.
    pub audited: usize,
}

/// The reconciler: copies table rows into the objects, sweeps both past retention, and audits
/// failed erasures.
pub struct Reconciler {
    /// The catalogue.
    pub pool: PgPool,
    /// The job store, for failed erasures.
    pub store: Arc<dsr_store_pg::PgJobStore>,
    /// The objects.
    pub ledger: BlobLedger,
    /// Where `privacy.erasure.failed` is recorded.
    pub audit: Arc<dyn AuditSink>,
    /// How long entries are kept.
    pub retention: Duration,
    /// Time between passes.
    pub interval: Duration,
}

impl Reconciler {
    /// One pass.
    ///
    /// # Errors
    /// The first database or blob-store failure; the next pass retries.
    pub async fn pass(&self, now: OffsetDateTime) -> anyhow::Result<ReconcileReport> {
        let mut report = ReconcileReport::default();
        let cutoff = now - self.retention;
        report.swept_rows = erasure::sweep_ledger(&self.pool, cutoff).await?;
        report.swept_objects = self.ledger.sweep(cutoff).await?;

        let present: BTreeSet<String> = self
            .ledger
            .entries()
            .await?
            .into_iter()
            .map(|l| l.subject_hmac)
            .collect();
        let missing: Vec<(String, OffsetDateTime)> = erasure::ledger(&self.pool)
            .await?
            .into_iter()
            .filter(|row| !present.contains(&row.subject_hmac))
            .map(|row| (row.subject_hmac, row.erased_at))
            .collect();
        report.copied = missing.len();
        if !missing.is_empty() {
            self.ledger.append_all(&missing).await?;
        }

        // Failures older than the retention were audited long ago or have aged out with it.
        for failed in self
            .store
            .failed_jobs(dsr_core::JobKind::Erase, cutoff, AUDIT_BATCH)
            .await?
        {
            let target = failed.id.to_string();
            if erasure::audited_since(
                &self.pool,
                erasure::FAILED_ACTION,
                &target,
                failed.finished_at,
            )
            .await?
            {
                continue;
            }
            let event = AuditEvent::new(erasure::FAILED_ACTION)
                .target(target)
                .detail(crate::erasure::failure_detail(failed.error.as_deref()))
                .outcome(tankovault_service::audit::AuditOutcome::Failure);
            self.audit.record(event).await;
            report.audited += 1;
        }
        Ok(report)
    }

    /// Runs a pass every `interval` until `stop`.
    pub async fn run(&self, stop: &CancellationToken) {
        while !stop.is_cancelled() {
            match self.pass(OffsetDateTime::now_utc()).await {
                Ok(report) if report != ReconcileReport::default() => tracing::info!(
                    copied = report.copied,
                    swept_rows = report.swept_rows,
                    swept_objects = report.swept_objects,
                    audited = report.audited,
                    "erasure ledger reconciled"
                ),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "erasure ledger reconcile failed"),
            }
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(self.interval) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_is_named_by_its_month_and_ends_with_it() {
        let at = time::macros::datetime!(2026-12-31 23:59 UTC);
        let key = object_for(at).expect("key");
        assert_eq!(key.as_str(), "ledger/erasures-2026-12.ndjson");
        assert_eq!(
            month_end(key.as_str()),
            Some(time::macros::datetime!(2027-01-01 0:00 UTC))
        );
        assert_eq!(month_end("ledger/other.ndjson"), None);
    }
}
