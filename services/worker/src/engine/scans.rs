//! Owns the inline (one-shot) full and fast scan entry points.

use tankovault_adapters::{AdapterError, CatalogPage, Ctx, SourceAdapter};
use tankovault_domain::Provider;

use super::{Engine, ScanSummary, StageReporter, catalog_truncated};

impl Engine {
    /// One-shot full scan of a provider without the broker (the CLI `worker scan` path).
    ///
    /// Two phases: walk the entire catalogue registering every series, then fetch
    /// chapters and metadata per series. A malformed series fails only that series.
    pub(crate) async fn run_full_scan_inline(
        &self,
        provider: &Provider,
    ) -> anyhow::Result<ScanSummary> {
        let (adapter, ctx) = self.provider_context(provider)?;
        let mut summary = ScanSummary::default();

        // Phase 1, collect every series: walk every catalogue page and register each series
        // immediately (metadata-light, no chapters).
        let mut paths: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let register = async |page: u32, catalog: CatalogPage| {
            // Skip cross-page duplicates, then register the rest in one batch: a
            // 20k-entry sitemap page costs one existence query, not 20k.
            let fresh: Vec<(&str, &str)> = catalog
                .items
                .iter()
                .filter(|item| seen.insert(item.path.clone()))
                .map(|item| (item.path.as_str(), item.title.as_str()))
                .collect();
            summary.series_seen += fresh.len();
            match tankovault_db::repo::catalog::register_source_stubs(
                &self.pool,
                provider.id,
                &fresh,
                &self.matching,
            )
            .await
            {
                Ok(registered) => tracing::info!(
                    provider = %provider.slug,
                    page,
                    items = catalog.items.len(),
                    fresh = fresh.len(),
                    registered,
                    "catalog page walked"
                ),
                Err(e) => tracing::warn!(
                    provider = %provider.slug,
                    page,
                    items = fresh.len(),
                    error = %e,
                    next = "the page's series are still enriched below, which creates their \
                            source rows",
                    "catalog page registration failed"
                ),
            }
            paths.extend(fresh.iter().map(|(path, _)| (*path).to_owned()));
        };
        match walk_catalog(adapter.as_ref(), &ctx, self.max_catalog_pages, register).await {
            WalkEnd::LastPage => {}
            WalkEnd::Failed { page, error } => tracing::warn!(
                provider = %provider.slug,
                page,
                pages_walked = page.saturating_sub(1),
                series_collected = paths.len(),
                %error,
                next = "catalogue walk stops here; the series already collected are still \
                        enriched, later pages are not seen this run",
                "catalog page failed"
            ),
            WalkEnd::PageCap => {
                tracing::warn!(
                    provider = %provider.slug,
                    max_catalog_pages = self.max_catalog_pages,
                    "catalog walk stopped at the page safety cap while the catalogue still had \
                     more pages; increase worker.max_catalog_pages if this is a legitimately \
                     large site"
                );
                catalog_truncated(&provider.slug);
            }
        }

        // Phase 2, enrich: fetch chapters and full metadata for every collected series.
        //
        // Detached: this path has no task row to report a stage to. The reporter still travels
        // because `process_series` is shared with the broker path, where it does.
        let stage = StageReporter::detached(self.pool.clone());
        for path in &paths {
            match self
                .process_series(provider, adapter.as_ref(), &ctx, path, &stage)
                .await
            {
                Ok(new) => summary.new_chapters += new,
                Err(e) => {
                    summary.series_failed += 1;
                    tracing::warn!(
                        provider = %provider.slug,
                        target = %path,
                        error = %e,
                        next = "series skipped; the rest of the scan continues and the next run \
                                retries it",
                        "series ingest failed"
                    );
                }
            }
        }
        Ok(summary)
    }

    /// One-shot fast scan: read the latest feed and re-ingest each updated series.
    pub(crate) async fn run_fast_scan_inline(
        &self,
        provider: &Provider,
    ) -> anyhow::Result<ScanSummary> {
        let (adapter, ctx) = self.provider_context(provider)?;
        let mut summary = ScanSummary::default();

        let updates = adapter.list_latest(&ctx).await?;
        let stage = StageReporter::detached(self.pool.clone());
        for update in &updates {
            summary.series_seen += 1;
            // Ingest is idempotent and reports only genuinely new chapters (via
            // `xmax = 0`), so re-ingesting an unchanged series emits no false-new events.
            match self
                .process_series(provider, adapter.as_ref(), &ctx, &update.path, &stage)
                .await
            {
                Ok(new) => summary.new_chapters += new,
                Err(e) => {
                    summary.series_failed += 1;
                    tracing::warn!(
                        provider = %provider.slug,
                        target = %update.path,
                        error = %e,
                        next = "series skipped; the rest of the feed continues and the next fast \
                                scan retries it",
                        "fast-scan series failed"
                    );
                }
            }
        }
        Ok(summary)
    }
}

/// Why a catalogue walk ended.
enum WalkEnd {
    LastPage,
    /// The page cap was reached while the catalogue still had more.
    PageCap,
    Failed {
        page: u32,
        error: AdapterError,
    },
}

/// Hands every catalogue page to `on_page`, in order, until the adapter reports the last one.
///
/// `has_next` alone ends the walk, as it does on the broker path: a page can be empty in the
/// middle of a catalogue when everything on it was filtered out.
async fn walk_catalog(
    adapter: &dyn SourceAdapter,
    ctx: &Ctx,
    max_pages: u32,
    mut on_page: impl AsyncFnMut(u32, CatalogPage),
) -> WalkEnd {
    for page in 1..=max_pages {
        let catalog = match adapter.list_catalog(ctx, page).await {
            Ok(catalog) => catalog,
            Err(error) => return WalkEnd::Failed { page, error },
        };
        let has_next = catalog.has_next;
        on_page(page, catalog).await;
        if !has_next {
            return WalkEnd::LastPage;
        }
    }
    WalkEnd::PageCap
}

#[cfg(test)]
mod tests {
    use super::{WalkEnd, walk_catalog};
    use futures::future::BoxFuture;
    use std::sync::Arc;
    use tankovault_adapters::{Ctx, build_adapter, builtin_presets};
    use tankovault_fetch::{FetchError, FetchRequest, FetchResponse, Fetcher};

    /// A Qi Manga catalogue of two pages: a novel alone on the first, a comic on the second.
    struct NovelsFirst;

    impl Fetcher for NovelsFirst {
        fn get<'life0, 'async_trait>(
            &'life0 self,
            req: FetchRequest,
        ) -> BoxFuture<'async_trait, Result<FetchResponse, FetchError>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            let (medium, next) = if req.url.ends_with("page=1") {
                ("NOVEL", Some(2))
            } else {
                ("MANHWA", None)
            };
            let state = serde_json::json!({ "1": {
                "u": "https://api.qimanga.com/api/v1/series",
                "b": {
                    "data": [{ "slug": "a-title", "title": "A Title", "type": medium }],
                    "next": next
                }
            }});
            Box::pin(async move {
                Ok(FetchResponse {
                    status: 200,
                    url: req.url,
                    headers: Vec::new(),
                    body: format!("<script id=\"ng-state\">{state}</script>"),
                    from_cache: false,
                })
            })
        }
    }

    /// The bug: the inline walk also stopped on an empty page, so one holding only novels hid every
    /// catalogue page after it from `worker scan`.
    #[tokio::test]
    async fn a_page_of_nothing_but_novels_does_not_end_the_walk() {
        let preset = builtin_presets()
            .into_iter()
            .find(|p| p.slug == "qimanga")
            .expect("the qimanga preset ships");
        let adapter = build_adapter(preset.adapter, preset.slug, &preset.config)
            .expect("the shipped preset builds");
        let ctx = Ctx {
            base_url: preset.base_url.to_owned(),
            provider_slug: preset.slug.to_owned(),
            fetcher: Arc::new(NovelsFirst),
        };

        let mut pages = Vec::new();
        let end = walk_catalog(adapter.as_ref(), &ctx, 10, async |page, catalog| {
            pages.push((page, catalog.items.len()));
        })
        .await;

        assert!(matches!(end, WalkEnd::LastPage));
        assert_eq!(pages, [(1, 0), (2, 1)]);
    }
}
