//! Owns the blob-store copy of the erasure ledger, the one a database restore cannot roll back,
//! and the reconciler that keeps it complete.
//!
//! One object per entry, `ledger/<yyyy-mm>/<subject_hmac>.json`, written by an idempotent put:
//! object storage has no append, and an object per entry means two workers never race on one
//! object. The reconciler copies every table row missing from the objects, which heals a put that
//! failed after its finalise committed.
//!
//! Earlier releases kept one read-modify-write NDJSON object per month,
//! `ledger/erasures-<yyyy-mm>.ndjson`. [`BlobLedger::migrate_legacy`] splits those into entry
//! objects and deletes each source only once every one of its entries reads back; until then the
//! legacy objects are still read, so nothing they hold is ever invisible.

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

/// Prefix of every ledger object.
pub const LEDGER_PREFIX: &str = "ledger";

/// Most failed erasures one pass audits.
const AUDIT_BATCH: u32 = 100;

/// One ledger entry: the body of an entry object, or a line of a legacy object.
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
}

/// What [`BlobLedger::migrate_legacy`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// Legacy objects split and deleted.
    pub objects: usize,
    /// Entries written as their own objects.
    pub entries: usize,
}

/// The `yyyy-mm` of `at`, in UTC.
fn month_of(at: OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!("{:04}-{:02}", at.year(), u8::from(at.month()))
}

/// The object holding the entry for `subject_hmac`, erased at `at`.
///
/// # Errors
/// [`BlobError::Io`] with `InvalidInput` for a digest that is not lowercase hex.
pub fn object_for(at: OffsetDateTime, subject_hmac: &str) -> Result<BlobKey, BlobError> {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if subject_hmac.is_empty() || !subject_hmac.bytes().all(hex) {
        return Err(BlobError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "a ledger digest is lowercase hex",
        )));
    }
    Ok(BlobKey::new(format!(
        "{LEDGER_PREFIX}/{}/{subject_hmac}.json",
        month_of(at)
    ))?)
}

/// The legacy monthly object for `at`'s month.
///
/// # Errors
/// [`BlobError::Key`], which a date cannot cause.
pub fn legacy_object_for(at: OffsetDateTime) -> Result<BlobKey, BlobError> {
    Ok(BlobKey::new(format!(
        "{LEDGER_PREFIX}/erasures-{}.ndjson",
        month_of(at)
    ))?)
}

/// Where a ledger key sits in the layout.
#[derive(Debug, PartialEq, Eq)]
enum Layout<'a> {
    /// `ledger/<yyyy-mm>/<digest>.json`.
    Entry { month: &'a str, digest: &'a str },
    /// `ledger/erasures-<yyyy-mm>.ndjson`.
    Legacy { month: &'a str },
}

fn layout(key: &str) -> Option<Layout<'_>> {
    let rest = key.strip_prefix(LEDGER_PREFIX)?.strip_prefix('/')?;
    if let Some(month) = rest
        .strip_prefix("erasures-")
        .and_then(|r| r.strip_suffix(".ndjson"))
    {
        return month_end(month).map(|_| Layout::Legacy { month });
    }
    let (month, file) = rest.split_once('/')?;
    let digest = file.strip_suffix(".json")?;
    (month_end(month).is_some() && !digest.is_empty() && !digest.contains('/'))
        .then_some(Layout::Entry { month, digest })
}

/// The first instant after `yyyy-mm`, or `None` for text that is not one.
fn month_end(month: &str) -> Option<OffsetDateTime> {
    let (year, month) = month.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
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

fn json_error(error: serde_json::Error) -> BlobError {
    BlobError::Io(std::io::Error::other(error))
}

impl BlobLedger {
    /// The ledger in `blobs`.
    #[must_use]
    pub fn new(blobs: Arc<dyn BlobStore>) -> Self {
        Self { blobs }
    }

    /// Every ledger object's key, entry and legacy alike.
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
        keys.retain(|key| layout(key.as_str()).is_some());
        keys.sort();
        Ok(keys)
    }

    async fn read_body(&self, key: &BlobKey) -> Result<Option<String>, BlobError> {
        let body = match self.blobs.get_stream(key).await {
            Ok(body) => body,
            Err(BlobError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let chunks: Vec<Bytes> = body.try_collect().await?;
        Ok(Some(String::from_utf8_lossy(&chunks.concat()).into_owned()))
    }

    /// The entries of one object: one for an entry object, every line of a legacy one. A body
    /// that does not parse is skipped and logged.
    ///
    /// # Errors
    /// The blob store's, other than a missing object, which has no entries.
    pub async fn read(&self, key: &BlobKey) -> Result<Vec<LedgerLine>, BlobError> {
        let Some(text) = self.read_body(key).await? else {
            return Ok(Vec::new());
        };
        Ok(text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| match serde_json::from_str::<LedgerLine>(line) {
                Ok(entry) => Some(entry),
                Err(error) => {
                    tracing::warn!(%error, object = %key, "skipping an unreadable ledger entry");
                    None
                }
            })
            .collect())
    }

    /// Every entry of every object, legacy objects included until they are migrated.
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

    /// Every recorded digest. Entry objects are named by theirs, so only legacy objects are read.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn digests(&self) -> Result<BTreeSet<String>, BlobError> {
        let mut digests = BTreeSet::new();
        for key in self.objects().await? {
            match layout(key.as_str()) {
                Some(Layout::Entry { digest, .. }) => {
                    digests.insert(digest.to_owned());
                }
                Some(Layout::Legacy { .. }) => {
                    digests.extend(self.read(&key).await?.into_iter().map(|l| l.subject_hmac));
                }
                None => {}
            }
        }
        Ok(digests)
    }

    /// Records one entry. Writing it again writes the same object, so a retry is harmless.
    ///
    /// # Errors
    /// The blob store's, or [`BlobError::Io`] for a digest that is not lowercase hex.
    pub async fn append(
        &self,
        subject_hmac: &str,
        erased_at: OffsetDateTime,
    ) -> Result<(), BlobError> {
        let entry = LedgerLine {
            subject_hmac: subject_hmac.to_owned(),
            erased_at: erased_at
                .format(&Rfc3339)
                .map_err(|e| BlobError::Io(std::io::Error::other(e)))?,
        };
        self.put_entry(&object_for(erased_at, subject_hmac)?, &entry)
            .await
    }

    async fn put_entry(&self, key: &BlobKey, entry: &LedgerLine) -> Result<(), BlobError> {
        let body = Bytes::from(serde_json::to_vec(entry).map_err(json_error)?);
        let stream = futures::stream::once(async move { Ok(body) });
        self.blobs.put_stream(key, Box::pin(stream)).await?;
        Ok(())
    }

    /// Splits every legacy monthly object into entry objects, then deletes it once each of its
    /// entries reads back unchanged. Safe to run again at any point: a source is deleted last,
    /// and an entry already written is written again with the same content.
    ///
    /// # Errors
    /// Listing the store, or the first source that failed; every other source is still tried,
    /// and a failed one stays for the next run.
    pub async fn migrate_legacy(&self) -> Result<MigrationReport, BlobError> {
        let mut report = MigrationReport::default();
        let mut failed = Vec::new();
        for key in self.objects().await? {
            let Some(Layout::Legacy { month }) = layout(key.as_str()) else {
                continue;
            };
            // Sources are independent: one unreadable month must not hold back the others.
            match self.migrate_source(&key, month).await {
                Ok(Some(entries)) => {
                    report.objects += 1;
                    report.entries += entries;
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, source = %key, "legacy erasure ledger object not migrated");
                    failed.push(error);
                }
            }
        }
        let count = failed.len();
        match failed.into_iter().next() {
            None => Ok(report),
            Some(first) => Err(BlobError::Io(std::io::Error::other(format!(
                "{count} legacy ledger object(s) left in place ({} migrated); first: {first}",
                report.objects
            )))),
        }
    }

    /// Migrates one legacy object, returning how many entries it held, or `None` if it is gone.
    async fn migrate_source(&self, key: &BlobKey, month: &str) -> Result<Option<usize>, BlobError> {
        let Some(text) = self.read_body(key).await? else {
            return Ok(None);
        };
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let mut written = Vec::with_capacity(lines.len());
        for line in lines {
            // A line that does not parse cannot be migrated, and deleting the source would
            // lose it: leave the whole object for an operator.
            let entry: LedgerLine = serde_json::from_str(line).map_err(|error| {
                BlobError::Io(std::io::Error::other(format!(
                    "legacy ledger object {key} has an unreadable line, left in place: {error}"
                )))
            })?;
            let at = OffsetDateTime::parse(&entry.erased_at, &Rfc3339)
                .map_err(|e| BlobError::Io(std::io::Error::other(e)))?;
            // An entry filed under another month means the object was edited by hand: leave it.
            if month_of(at) != month {
                return Err(BlobError::Io(std::io::Error::other(format!(
                    "legacy ledger object {key} holds an entry from another month, left in place"
                ))));
            }
            let target = object_for(at, &entry.subject_hmac)?;
            self.put_entry(&target, &entry).await?;
            written.push((target, entry));
        }
        for (target, entry) in &written {
            if self.read(target).await?.as_slice() != std::slice::from_ref(entry) {
                return Err(BlobError::Io(std::io::Error::other(format!(
                    "ledger entry {target} did not read back; legacy object {key} left in place"
                ))));
            }
        }
        self.blobs.delete(key).await?;
        Ok(Some(written.len()))
    }

    /// Deletes every entry and legacy object whose month ended before `cutoff`, returning how
    /// many objects went.
    ///
    /// # Errors
    /// The blob store's.
    pub async fn sweep(&self, cutoff: OffsetDateTime) -> Result<u64, BlobError> {
        let mut months = BTreeSet::new();
        let mut deleted = 0;
        for key in self.objects().await? {
            match layout(key.as_str()) {
                Some(Layout::Entry { month, .. }) => {
                    months.insert(month.to_owned());
                }
                Some(Layout::Legacy { month }) if month_end(month).is_some_and(|e| e <= cutoff) => {
                    self.blobs.delete(&key).await?;
                    deleted += 1;
                }
                _ => {}
            }
        }
        for month in &months {
            if month_end(month).is_some_and(|end| end <= cutoff) {
                let prefix = BlobKey::new(format!("{LEDGER_PREFIX}/{month}"))?;
                deleted += self.blobs.delete_prefix(&prefix).await?;
            }
        }
        Ok(deleted)
    }
}

/// What one reconcile pass changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Entries moved out of legacy monthly objects.
    pub migrated: usize,
    /// Table rows copied into the objects.
    pub copied: usize,
    /// Expired table rows deleted.
    pub swept_rows: u64,
    /// Expired objects deleted.
    pub swept_objects: u64,
    /// Failed erasures audited.
    pub audited: usize,
    /// Restrictions of processing whose announced lift took effect.
    pub lifted: usize,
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
        // First, so a store that still holds the legacy monthly objects is migrated by the first
        // pass after start, and retried by every pass until it succeeds.
        // A failure is logged, not returned: one unreadable legacy object must not stop the
        // sweeps, the copy of missing entries or the audit below. The source stays for an
        // operator, and is still read as part of the ledger meanwhile.
        match self.ledger.migrate_legacy().await {
            Ok(migrated) => {
                if migrated != MigrationReport::default() {
                    tracing::info!(
                        objects = migrated.objects,
                        entries = migrated.entries,
                        "legacy erasure ledger objects migrated to one object per entry"
                    );
                }
                report.migrated = migrated.entries;
            }
            Err(error) => tracing::warn!(%error, "legacy erasure ledger migration failed"),
        }
        report.swept_rows = erasure::sweep_ledger(&self.pool, cutoff).await?;
        report.swept_objects = self.ledger.sweep(cutoff).await?;

        let present = self.ledger.digests().await?;
        for row in erasure::ledger(&self.pool).await? {
            if !present.contains(&row.subject_hmac) {
                self.ledger.append(&row.subject_hmac, row.erased_at).await?;
                report.copied += 1;
            }
        }

        // Lifts announced to their subjects (Art. 18(3)) take effect here, at the time announced.
        for lifted in dsr_core::RestrictionStore::lift_due(&*self.store, now).await? {
            let event = AuditEvent::new("privacy.restriction.lifted")
                .target(lifted.id.to_string())
                .detail(serde_json::json!({
                    "purpose": lifted.purpose.as_str(),
                    "basis": lifted.basis.as_str(),
                }));
            self.audit.record(event).await;
            report.lifted += 1;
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
                    migrated = report.migrated,
                    copied = report.copied,
                    swept_rows = report.swept_rows,
                    swept_objects = report.swept_objects,
                    audited = report.audited,
                    lifted = report.lifted,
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

    const DIGEST: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

    #[test]
    fn an_entry_is_named_by_its_month_and_digest() {
        let at = time::macros::datetime!(2026-12-31 23:59 UTC);
        let key = object_for(at, DIGEST).expect("key");
        assert_eq!(key.as_str(), format!("ledger/2026-12/{DIGEST}.json"));
        assert_eq!(
            layout(key.as_str()),
            Some(Layout::Entry {
                month: "2026-12",
                digest: DIGEST
            })
        );
        assert_eq!(
            month_end("2026-12"),
            Some(time::macros::datetime!(2027-01-01 0:00 UTC))
        );
        assert!(object_for(at, "../x").is_err());
        assert!(object_for(at, "ABCDEF").is_err());
    }

    #[test]
    fn legacy_objects_are_recognised_and_strays_are_not() {
        let at = time::macros::datetime!(2026-03-05 12:00 UTC);
        let legacy = legacy_object_for(at).expect("key");
        assert_eq!(legacy.as_str(), "ledger/erasures-2026-03.ndjson");
        assert_eq!(
            layout(legacy.as_str()),
            Some(Layout::Legacy { month: "2026-03" })
        );
        for stray in [
            "ledger/other.ndjson",
            "ledger/2026-13/x.json",
            "ledger/x/y.json",
        ] {
            assert_eq!(layout(stray), None, "{stray}");
        }
    }
}
