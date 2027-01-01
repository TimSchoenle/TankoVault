//! Owns processing one scanned series: ingest, outlier rejection and change detection.

use std::collections::HashMap;
use tankovault_adapters::{ChapterAccess, ChapterMeta, Ctx, SourceAdapter};
use tankovault_contracts::ChapterDiscovered;
use tankovault_db::repo::catalog::{ChapterUpsert, ScannedSeries, SeriesUpsert};
use tankovault_domain::{Provider, ScanStage, normalize_title};
use time::OffsetDateTime;

use super::{Engine, StageReporter, chapter_key, content_hash, drop_implausible, drop_unstorable};

impl Engine {
    /// Fetches, parses and idempotently ingests one series, and emits `chapter.discovered` for
    /// genuinely new chapters. Returns the count of new chapters.
    ///
    /// The three stages reported here are the ones a slow series divides into: two provider
    /// fetches and our own ingest. Which of the three a series is sitting in is the difference
    /// between a provider that has stopped answering and a database that is the bottleneck.
    pub(crate) async fn process_series(
        &self,
        provider: &Provider,
        adapter: &dyn SourceAdapter,
        ctx: &Ctx,
        path: &str,
        stage: &StageReporter,
    ) -> anyhow::Result<usize> {
        stage.enter(ScanStage::SeriesMetadata, Some(path)).await;
        let fetched_at = OffsetDateTime::now_utc();
        let mut meta = adapter.fetch_series(ctx, path).await?;
        stage.enter(ScanStage::SeriesChapters, Some(path)).await;
        let (mut chapters, history_floor) =
            self.scan_chapters(provider, adapter, ctx, path).await?;
        // Before the hash for the same reason the rejections are: a provider that keeps serving
        // an over-long field must keep hashing the same way, or every rescan looks like a change.
        super::bounds::bound_series(&mut meta);
        super::bounds::bound_chapters(&mut chapters);
        // Before the hash, not after: a source that keeps serving the same junk then hashes as
        // unchanged, so re-scans stay no-ops instead of re-deciding every time.
        drop_unstorable(provider, path, &mut chapters);
        drop_implausible(&self.outliers, provider, path, &mut chapters);
        let hash = content_hash(&meta, &chapters);

        // `meta`/`chapters` move into `scanned`, not copy: the fan-out below reads them
        // back out of `scanned`, so a 2,000-chapter series doesn't allocate a second copy
        // of every title and path.
        let normalized_title = normalize_title(&meta.title);
        let scanned = ScannedSeries {
            provider_id: provider.id,
            source_path: path.to_owned(),
            // The one surviving clone: the title is both the provider's label for this source
            // and the canonical series title, and the two are independent thereafter.
            provider_title: Some(meta.title.clone()),
            meta: SeriesUpsert {
                canonical_title: meta.title,
                normalized_title,
                description: meta.description,
                cover_url: meta.cover_url,
                content_type: meta.content_type,
                status: meta.status,
                release_year: meta.release_year,
            },
            alt_titles: meta
                .alt_titles
                .into_iter()
                .map(|t| {
                    let normalized = normalize_title(&t);
                    (t, normalized)
                })
                .collect(),
            tags: meta.tags,
            authors: meta.authors,
            external_ids: meta.external_ids,
            external_ids_seen_at: fetched_at,
            chapters: chapters.into_iter().map(to_upsert).collect(),
            content_hash: hash,
        };

        stage.enter(ScanStage::SeriesIngest, Some(path)).await;
        let outcome = tankovault_db::repo::catalog::ingest_series(
            &self.pool,
            &scanned,
            &self.matching,
            &self.metadata_priority,
            &self.term_blocklist,
            &self.adult_tags,
        )
        .await?;

        if let Some(bus) = &self.bus {
            // One indexing pass, then a lookup per new chapter: an O(n) scan per new
            // number would cost a 2,000-chapter series with 50 new chapters 100,000
            // comparisons.
            let by_number: HashMap<u64, &ChapterUpsert> = scanned
                .chapters
                .iter()
                .map(|c| (chapter_key(c.number), c))
                .collect();

            for number in outcome
                .new_chapters
                .iter()
                .filter(|n| !is_backfill(**n, history_floor))
            {
                if let Some(ch) = by_number.get(&chapter_key(*number)) {
                    let event = ChapterDiscovered {
                        series_id: outcome.series_id,
                        series_source_id: outcome.source_id,
                        provider_id: provider.id,
                        provider_slug: provider.slug.clone(),
                        chapter_number: ch.number,
                        chapter_title: ch.title.clone(),
                        chapter_path: ch.path.clone(),
                        published_at: ch.published_at,
                        access: ch.access,
                        unlocks_at: ch.unlocks_at,
                        discovered_at: OffsetDateTime::now_utc(),
                    };
                    if let Err(e) = bus.publish_chapter(&event).await {
                        tracing::warn!(error = %e, "failed to publish chapter.discovered");
                    }
                }
            }
        }

        if !outcome.new_chapters.is_empty() {
            metrics::counter!(
                "chapters_discovered_total",
                "provider" => provider.slug.clone()
            )
            .increment(outcome.new_chapters.len() as u64);
        }

        Ok(outcome.new_chapters.len())
    }

    /// Returns a series' whole chapter list, handing the stored chapters to an adapter whose
    /// listing shows only the newest, and the lowest number stored before, for [`is_backfill`].
    async fn scan_chapters(
        &self,
        provider: &Provider,
        adapter: &dyn SourceAdapter,
        ctx: &Ctx,
        path: &str,
    ) -> anyhow::Result<(Vec<ChapterMeta>, Option<f64>)> {
        if !adapter.lists_newest_chapters_only() {
            return Ok((adapter.fetch_chapters(ctx, path).await?, None));
        }
        let known: Vec<ChapterMeta> =
            tankovault_db::repo::catalog::stored_chapters(&self.pool, provider.id, path)
                .await?
                .into_iter()
                .map(|c| ChapterMeta {
                    number: c.number,
                    title: c.title,
                    path: c.path,
                    published_at: c.published_at,
                    access: ChapterAccess::from_columns(c.access, c.unlocks_at),
                })
                .collect();
        let floor = known.iter().map(|c| c.number).min_by(f64::total_cmp);
        let chapters = adapter.fetch_chapter_history(ctx, path, known).await?;
        Ok((chapters, floor))
    }
}

/// Splits the adapter's verdict into the two columns `chapters` stores it in. `to_columns` is the
/// single place that mapping lives, so a new access state cannot be added without every writer
/// being updated with it.
fn to_upsert(chapter: ChapterMeta) -> ChapterUpsert {
    let (access, unlocks_at) = chapter.access.to_columns();
    ChapterUpsert {
        number: chapter.number,
        title: chapter.title,
        path: chapter.path,
        published_at: chapter.published_at,
        access,
        unlocks_at,
    }
}

/// Returns whether a chapter new to us is history being read late, not a release.
///
/// A history read over several scans inserts chapters years old, and announcing those would notify
/// every watcher who has not started the series.
fn is_backfill(number: f64, history_floor: Option<f64>) -> bool {
    history_floor.is_some_and(|floor| number < floor)
}

#[cfg(test)]
mod tests {
    use super::is_backfill;

    #[test]
    fn only_chapters_below_the_stored_history_are_backfill() {
        assert!(is_backfill(4.0, Some(5.0)));
        assert!(!is_backfill(5.5, Some(5.0)), "a release, or a filled gap");
        assert!(!is_backfill(1.0, None), "nothing stored: a first scan");
    }
}
