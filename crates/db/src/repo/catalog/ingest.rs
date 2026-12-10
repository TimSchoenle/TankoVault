//! Composite ingest (worker `series` task): one transaction, idempotent, returning the
//! genuinely new chapters for the `chapter.discovered` fan-out.

use super::chapters::{ChapterUpsert, upsert_chapters};
use super::enrichment::{
    TagLink, TitleOrigin, add_series_authors, add_series_tags, add_series_titles,
    mark_adult_inferred,
};
use super::metadata::merge_metadata;
use super::series::{SeriesUpsert, SourceRef, resolve_canonical_series};
use super::sources::{
    attached_series, replace_source_external_ids, update_source_scan, upsert_source,
};
use crate::error::{DbError, DbResult};
use tankovault_domain::matching::Canonicaliser;
use tankovault_domain::{
    AdultTagSet, ExternalIdKind, MetadataPriority, MetadataSource, ProviderId, SeriesId,
    SeriesSourceId, TermBlocklist,
};

/// A fully-scanned series ready to persist: canonical metadata, alternative titles,
/// and the full chapter list, plus the content hash for change detection.
pub struct ScannedSeries {
    /// The provider the scan read.
    pub provider_id: ProviderId,
    /// The relative path of the page it read, which with the provider is the identity.
    pub source_path: String,
    /// The title that provider spells the series under, `None` when it gave none.
    pub provider_title: Option<String>,
    /// The canonical fields to upsert onto the series.
    pub meta: SeriesUpsert,
    /// `(title, normalized)` pairs to add. Never removes one already held.
    pub alt_titles: Vec<(String, String)>,
    /// Genre names to attach, by name.
    pub tags: Vec<String>,
    /// Credits to attach, by name.
    pub authors: Vec<String>,
    /// Tracker ids the provider links this source to; replaces what the source held.
    pub external_ids: Vec<(ExternalIdKind, String)>,
    /// When the page carrying `external_ids` was fetched; an older snapshot never replaces a
    /// newer one (two scan modes, on any replica, can write the same source out of order).
    pub external_ids_seen_at: time::OffsetDateTime,
    /// Every chapter the page listed, not only the new ones.
    pub chapters: Vec<ChapterUpsert>,
    /// Hash of the metadata and chapter list, so an unchanged page skips the write.
    pub content_hash: Vec<u8>,
}

/// Result of ingesting a scanned series.
pub struct IngestOutcome {
    /// The canonical series the source resolved to, whether matched or created.
    pub series_id: SeriesId,
    /// The provider page, whether matched or created.
    pub source_id: SeriesSourceId,
    /// Newly-discovered chapter numbers, in input order (for `chapter.discovered`).
    pub new_chapters: Vec<f64>,
}

/// Persists a scanned series and its chapters in a single transaction.
///
/// All writes are idempotent, so a replay under at-least-once delivery converges without
/// false-new chapters.
///
/// `canonicaliser` decides which series the scan belongs to; `priority` decides which of the
/// scan's values are allowed to replace what another source already wrote; `blocked` decides
/// which scraped terms are neither tags nor credits; `adult` decides which of them classify the
/// series as adult. This function only writes.
///
/// Only a new source is canonicalised; a registered one is ingested into the series it is filed
/// under. Canonicalising a known source again, on a title `AniList` has since renamed, would
/// create an empty duplicate per scan and a `chapter.discovered` naming a series nobody
/// watches.
///
/// A crash after commit but before the caller publishes `chapter.discovered` can lose events,
/// and a replay must not report false-new chapters.
///
/// # Errors
/// [`crate::DbError::Sqlx`] for any database failure, rolling back the whole transaction so a
/// series never exists with only some of its chapters; [`crate::DbError::Conflict`] if the source
/// was re-filed under another series during both attempts.
pub async fn ingest_series(
    pool: &sqlx::PgPool,
    scanned: &ScannedSeries,
    canonicaliser: &dyn Canonicaliser,
    priority: &MetadataPriority,
    blocked: &TermBlocklist,
    adult: &AdultTagSet,
) -> DbResult<IngestOutcome> {
    // A lost registration race is retried once: the winner's source row is committed by then, so
    // the second attempt takes the attached path.
    for _ in 0..2 {
        if let Some(outcome) =
            try_ingest(pool, scanned, canonicaliser, priority, blocked, adult).await?
        {
            return Ok(outcome);
        }
    }
    Err(DbError::Conflict(format!(
        "source {} on provider {} was re-filed under another series on every attempt",
        scanned.source_path, scanned.provider_id,
    )))
}

/// Returns one ingest attempt; `None` when the source was filed under another series in the
/// meantime and everything this attempt wrote has been rolled back.
async fn try_ingest(
    pool: &sqlx::PgPool,
    scanned: &ScannedSeries,
    canonicaliser: &dyn Canonicaliser,
    priority: &MetadataPriority,
    blocked: &TermBlocklist,
    adult: &AdultTagSet,
) -> DbResult<Option<IngestOutcome>> {
    let mut tx = pool.begin().await?;

    let attached = attached_series(&mut *tx, scanned.provider_id, &scanned.source_path).await?;
    let series_id = if let Some(id) = attached {
        id
    } else {
        let source = SourceRef {
            provider_id: scanned.provider_id,
            source_path: &scanned.source_path,
        };
        resolve_canonical_series(&mut tx, &scanned.meta, source, canonicaliser)
            .await?
            .series_id
    };
    merge_metadata(
        &mut tx,
        series_id,
        MetadataSource::Adapter,
        &scanned.meta.candidate(),
        priority,
    )
    .await?;
    if !scanned.alt_titles.is_empty() {
        add_series_titles(
            &mut tx,
            series_id,
            &scanned.alt_titles,
            TitleOrigin::Adapter,
        )
        .await?;
    }
    if !scanned.tags.is_empty() {
        // Classified from the *raw* scrape, before the blocklist runs. The blocklist drops
        // template labels but is operator-editable, and a term added to it must not hide an adult
        // signal from the gate.
        if adult.classifies_any(&scanned.tags) {
            mark_adult_inferred(&mut *tx, series_id).await?;
        }
        // A scraped tag is a bare genre name: no rank to carry, so it is wholly present.
        let links: Vec<TagLink<'_>> = scanned.tags.iter().map(|t| TagLink::genre(t)).collect();
        add_series_tags(&mut tx, series_id, &links, blocked).await?;
    }
    if !scanned.authors.is_empty() {
        add_series_authors(&mut tx, series_id, &scanned.authors, blocked).await?;
    }

    let (source_id, filed_under) = upsert_source(
        &mut *tx,
        series_id,
        scanned.provider_id,
        &scanned.source_path,
        scanned.provider_title.as_deref(),
    )
    .await?;
    if filed_under != series_id {
        // A concurrent registration or a merge moved the source; dropping `tx` rolls back every
        // write above, including a series this attempt created.
        return Ok(None);
    }
    replace_source_external_ids(
        &mut *tx,
        source_id,
        &scanned.external_ids,
        scanned.external_ids_seen_at,
    )
    .await?;

    // One statement, not a per-chapter loop: this transaction holds row locks on shared `tags`
    // and `authors` rows, so per-chapter round trips would stall other providers' ingests.
    //
    // `source_path` goes with it because `chapters.path` is stored relative to it (migration
    // 0055). The compression is the repo layer's business, so the scan hands over whole paths.
    let mut new_chapters =
        upsert_chapters(&mut *tx, source_id, &scanned.source_path, &scanned.chapters).await?;
    // `RETURNING` doesn't promise order; sort for a deterministic notification stream.
    new_chapters.sort_by(f64::total_cmp);

    let count = i32::try_from(scanned.chapters.len()).unwrap_or(i32::MAX);
    update_source_scan(&mut *tx, source_id, &scanned.content_hash, count).await?;

    tx.commit().await?;
    Ok(Some(IngestOutcome {
        series_id,
        source_id,
        new_chapters,
    }))
}
