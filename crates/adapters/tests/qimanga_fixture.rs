//! Tests the Qi Manga adapter against fixtures, through the *shipped* preset.
//!
//! Every fixture is a live page reduced to its `ng-state` block and a few rows of each listing.
//! `browse.html` and `home.html` also carry a novel row from the site's `type=NOVEL` listing.

use async_trait::async_trait;
use std::sync::{Arc, Mutex};
use tankovault_adapters::{
    AdapterError, ChapterAccess, ChapterMeta, Ctx, SourceAdapter, build_adapter, builtin_presets,
};
use tankovault_domain::{ContentType, SeriesStatus};
use tankovault_fetch::{FetchError, FetchRequest, FetchResponse, Fetcher};
use time::macros::datetime;

const BROWSE: &str = include_str!("../fixtures/qimanga/browse.html");
const BROWSE_PAST_END: &str = include_str!("../fixtures/qimanga/browse-past-end.html");
const BROWSE_NO_LISTING: &str = include_str!("../fixtures/qimanga/browse-no-listing.html");
const HOME: &str = include_str!("../fixtures/qimanga/home.html");
const SERIES: &str = include_str!("../fixtures/qimanga/series.html");

const CHAPTER_PAID: &str = include_str!("../fixtures/qimanga/chapter-paid.html");
const CHAPTER_FREE: &str = include_str!("../fixtures/qimanga/chapter-free.html");
const CHAPTER_FIRST: &str = include_str!("../fixtures/qimanga/chapter-first.html");

const SERIES_PATH: &str = "/series/solo-farming-in-the-tower";

/// Serves one page for every request and records the URLs asked for.
struct PageFetcher {
    body: &'static str,
    requested: Mutex<Vec<String>>,
}

#[async_trait]
impl Fetcher for PageFetcher {
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        self.requested
            .lock()
            .expect("no test panics while holding the lock")
            .push(req.url.clone());
        Ok(FetchResponse {
            status: 200,
            url: req.url,
            headers: Vec::new(),
            body: self.body.to_owned(),
            from_cache: false,
        })
    }
}

fn serving(body: &'static str) -> (Box<dyn SourceAdapter>, Ctx, Arc<PageFetcher>) {
    let preset = builtin_presets()
        .into_iter()
        .find(|p| p.slug == "qimanga")
        .expect("the qimanga preset ships");
    let adapter = build_adapter(preset.adapter, preset.slug, &preset.config)
        .expect("the shipped preset builds");
    let fetcher = Arc::new(PageFetcher {
        body,
        requested: Mutex::new(Vec::new()),
    });
    let ctx = Ctx {
        base_url: preset.base_url.to_owned(),
        provider_slug: preset.slug.to_owned(),
        fetcher: fetcher.clone(),
    };
    (adapter, ctx, fetcher)
}

#[tokio::test]
async fn the_catalogue_lists_comics_and_pages_on_the_sites_own_marker() {
    let (adapter, ctx, _) = serving(BROWSE);
    let page = adapter.list_catalog(&ctx, 1).await.expect("page parses");

    let rows: Vec<_> = page
        .items
        .iter()
        .map(|i| (i.path.as_str(), i.title.as_str()))
        .collect();
    // The novel is gone, and the leading space the site stores titles with is too.
    assert_eq!(
        rows,
        [
            (
                "/series/i-have-zero-magic-power-but-i'm-the-strongest-with-physical-magic!",
                "I Have Zero Magic Power, but I'm the Strongest With Physical Magic!"
            ),
            ("/series/i-will-become-a-god", "I Will Become a God"),
        ]
    );
    assert!(page.has_next);

    let (adapter, ctx, _) = serving(BROWSE_PAST_END);
    let past_end = adapter.list_catalog(&ctx, 999).await.expect("page parses");
    assert!(past_end.items.is_empty());
    assert!(!past_end.has_next, "`next` is null, so the walk ends");
}

/// A page without the embedded listing is an error, never an empty catalogue.
///
/// The site renders exactly this for a `sort` value it does not know. Read as "no series", it
/// would end a full scan at page 1 and report success.
#[tokio::test]
async fn a_page_without_its_listing_is_an_error() {
    let (adapter, ctx, _) = serving(BROWSE_NO_LISTING);
    assert!(matches!(
        adapter.list_catalog(&ctx, 1).await,
        Err(AdapterError::Missing(_))
    ));
    assert!(matches!(
        adapter.list_latest(&ctx).await,
        Err(AdapterError::Missing(_))
    ));
    // The page does embed `series/genres`, which must not be taken for a series record.
    assert!(matches!(
        adapter.fetch_series(&ctx, SERIES_PATH).await,
        Err(AdapterError::Missing(_))
    ));
    assert!(matches!(
        adapter.fetch_chapters(&ctx, SERIES_PATH).await,
        Err(AdapterError::Missing(_))
    ));
}

#[tokio::test]
async fn the_feed_reads_the_latest_list_without_banners_or_novels() {
    let (adapter, ctx, _) = serving(HOME);
    let updates = adapter.list_latest(&ctx).await.expect("feed parses");

    let rows: Vec<_> = updates
        .iter()
        .map(|u| (u.path.as_str(), u.latest_chapter))
        .collect();
    assert_eq!(
        rows,
        [
            ("/series/chronicles-of-the-demon-faction", 204.0),
            ("/series/blade-of-the-discarded", 15.0),
        ]
    );
}

#[tokio::test]
async fn series_metadata_comes_from_the_series_own_record() {
    let (adapter, ctx, _) = serving(SERIES);
    let meta = adapter
        .fetch_series(&ctx, SERIES_PATH)
        .await
        .expect("series parses");

    assert_eq!(meta.title, "Solo Farming in the Tower");
    assert_eq!(
        meta.alt_titles,
        [
            "我獨自在高塔種田",
            "Dungeon Farming on My Own",
            "I'm the Only One Farming in the Dungeon",
            "나혼자 탑에서 농사"
        ]
    );
    let description = meta.description.expect("a synopsis is published");
    assert!(description.starts_with("Sejun, your average Seoul underdog"));
    assert!(!description.contains('<'), "markup survived: {description}");
    assert!(
        meta.cover_url
            .is_some_and(|u| u.starts_with("https://media.qimanga.com/"))
    );
    assert_eq!(meta.tags, ["tower", "Action"]);
    assert_eq!(meta.authors, ["Lim Hyeong", "Studio 389"]);
    assert_eq!(meta.status, SeriesStatus::Ongoing);
    assert_eq!(meta.content_type, ContentType::Manhwa);
}

/// A paid chapter stays locked with no date: the site states only a price, and reading the
/// missing date as "open" would count a chapter the reader cannot open as unread.
#[tokio::test]
async fn chapters_carry_their_paywall_and_a_reader_path() {
    let (adapter, ctx, _) = serving(SERIES);
    let chapters = adapter
        .fetch_chapters(&ctx, SERIES_PATH)
        .await
        .expect("chapters parse");

    assert_eq!(chapters.len(), 3);
    let paid = &chapters[0];
    assert!((paid.number - 160.0).abs() < f64::EPSILON);
    assert_eq!(paid.title.as_deref(), Some("Waves of crisis"));
    assert_eq!(
        paid.path,
        "/series/solo-farming-in-the-tower/chapter-160-waves-of-crisis"
    );
    assert_eq!(
        paid.published_at,
        Some(datetime!(2027-01-01 19:21:33.294 UTC))
    );
    assert_eq!(paid.access, ChapterAccess::EarlyAccess { unlocks_at: None });
    assert!(
        chapters[1..]
            .iter()
            .all(|c| c.access == ChapterAccess::Free)
    );
}

/// Security/policy: `api.qimanga.com/robots.txt` disallows every path, so no request may go there.
#[tokio::test]
async fn only_the_reader_host_is_ever_requested() {
    let mut requested = Vec::new();
    let (adapter, ctx, fetcher) = serving(BROWSE);
    adapter.list_catalog(&ctx, 2).await.expect("page parses");
    requested.append(&mut fetcher.requested.lock().expect("lock"));
    let (adapter, ctx, fetcher) = serving(HOME);
    adapter.list_latest(&ctx).await.expect("feed parses");
    requested.append(&mut fetcher.requested.lock().expect("lock"));
    let (adapter, ctx, fetcher) = serving(SERIES);
    adapter.fetch_series(&ctx, SERIES_PATH).await.expect("ok");
    adapter.fetch_chapters(&ctx, SERIES_PATH).await.expect("ok");
    requested.append(&mut fetcher.requested.lock().expect("lock"));

    assert_eq!(
        requested,
        [
            "https://qimanga.com/browse?sort=alphabetical&page=2",
            "https://qimanga.com/",
            "https://qimanga.com/series/solo-farming-in-the-tower",
            "https://qimanga.com/series/solo-farming-in-the-tower",
        ]
    );
}

const LONG_PATH: &str = "/series/long-runner";

/// Serves one generated series of `total` chapters the way the site does: the series page embeds
/// the newest `window`, and each reader page links the chapter before it.
struct LongSeries {
    total: u32,
    window: u32,
    /// Chapters that are still paid.
    paid: Vec<u32>,
    /// Chapters whose reader page answers 500.
    broken: Vec<u32>,
    /// Chapters whose reader page is gone (404).
    removed: Vec<u32>,
    /// Chapters whose `navigation` is replaced with this.
    links: Vec<(u32, serde_json::Value)>,
    /// Chapters whose reader page holds another chapter's record instead.
    swapped: Vec<(u32, u32)>,
    requested: Mutex<Vec<String>>,
}

impl LongSeries {
    fn of(total: u32) -> Self {
        Self {
            total,
            window: 3,
            paid: Vec::new(),
            broken: Vec::new(),
            removed: Vec::new(),
            links: Vec::new(),
            swapped: Vec::new(),
            requested: Mutex::new(Vec::new()),
        }
    }

    fn row(&self, n: u32) -> serde_json::Value {
        serde_json::json!({
            "slug": format!("chapter-{n}"), "number": n, "title": null,
            "createdAt": "2026-01-01T00:00:00.000Z", "isFree": !self.paid.contains(&n)
        })
    }

    fn page(&self, path: &str) -> serde_json::Value {
        let api = |endpoint: &str, body: serde_json::Value| {
            serde_json::json!({
                "u": format!("https://api.qimanga.com/api/v1/{endpoint}"), "b": body
            })
        };
        if let Some(n) = path.strip_prefix(&format!("{LONG_PATH}/chapter-")) {
            let n: u32 = n.parse().expect("a chapter path");
            let n = self
                .swapped
                .iter()
                .find_map(|(at, holds)| (*at == n).then_some(*holds))
                .unwrap_or(n);
            let mut body = self.row(n);
            body["navigation"] = serde_json::json!({
                "prev": (n > 1).then(|| serde_json::json!({
                    "slug": format!("chapter-{}", n - 1), "number": n - 1
                })),
                "next": null
            });
            if let Some((_, links)) = self.links.iter().find(|(at, _)| *at == n) {
                body["navigation"] = links.clone();
            }
            let endpoint = format!("series/long-runner/chapters/chapter-{n}");
            return serde_json::json!({ "1": api(&endpoint, body) });
        }
        let oldest = self.total.saturating_sub(self.window) + 1;
        let rows: Vec<_> = (oldest..=self.total).rev().map(|n| self.row(n)).collect();
        serde_json::json!({
            "1": api("series/long-runner", serde_json::json!({
                "title": "Long Runner",
                "navigation": { "first": { "slug": "chapter-1", "number": 1 } }
            })),
            "2": api("series/long-runner/chapters", serde_json::json!({
                "data": rows, "hasMore": oldest > 1
            }))
        })
    }

    /// The reader pages asked for, by chapter number, in order.
    fn chapters_read(&self) -> Vec<u32> {
        self.requested
            .lock()
            .expect("lock")
            .iter()
            .filter_map(|p| p.rsplit_once("/chapter-")?.1.parse().ok())
            .collect()
    }
}

#[async_trait]
impl Fetcher for LongSeries {
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        let path = req
            .url
            .strip_prefix("https://qimanga.com")
            .expect("only the reader host is requested")
            .to_owned();
        self.requested.lock().expect("lock").push(path.clone());
        let among = |numbers: &[u32]| {
            numbers
                .iter()
                .any(|n| path.ends_with(&format!("/chapter-{n}")))
        };
        let status = if among(&self.broken) {
            500
        } else if among(&self.removed) {
            404
        } else {
            200
        };
        Ok(FetchResponse {
            status,
            url: req.url,
            headers: Vec::new(),
            body: format!(
                "<script id=\"ng-state\" type=\"application/json\">{}</script>",
                self.page(&path)
            ),
            from_cache: false,
        })
    }
}

/// Scans `site` through the shipped preset with `known` already stored.
async fn scan(
    site: LongSeries,
    known: Vec<ChapterMeta>,
) -> (Result<Vec<ChapterMeta>, AdapterError>, Vec<u32>) {
    let (adapter, mut ctx, _) = serving("");
    // Through `build_adapter`'s prose guard: a wrapper that did not forward this would leave the
    // worker on the newest chapters alone.
    assert!(adapter.lists_newest_chapters_only());
    let site = Arc::new(site);
    ctx.fetcher = site.clone();
    let result = adapter.fetch_chapter_history(&ctx, LONG_PATH, known).await;
    let read = site.chapters_read();
    (result, read)
}

fn stored(numbers: impl IntoIterator<Item = u32>) -> Vec<ChapterMeta> {
    numbers
        .into_iter()
        .map(|n| ChapterMeta {
            number: f64::from(n),
            title: None,
            path: format!("{LONG_PATH}/chapter-{n}"),
            published_at: None,
            access: ChapterAccess::Free,
        })
        .collect()
}

fn numbers(chapters: &[ChapterMeta]) -> Vec<f64> {
    chapters.iter().map(|c| c.number).collect()
}

fn newest_first(total: u32) -> Vec<f64> {
    (1..=total).rev().map(f64::from).collect()
}

#[tokio::test]
async fn a_first_scan_reads_the_whole_history() {
    let (result, _) = scan(LongSeries::of(10), Vec::new()).await;
    let chapters = result.expect("scans");

    assert_eq!(numbers(&chapters), newest_first(10));
    assert_eq!(chapters[9].path, "/series/long-runner/chapter-1");
    assert!(chapters.iter().all(|c| c.published_at.is_some()));
}

/// A stored history is not read again: at a request per chapter, doing so would make every scan of
/// the site tens of thousands of pages.
#[tokio::test]
async fn a_stored_history_costs_no_chapter_pages() {
    let (result, read) = scan(LongSeries::of(10), stored(1..=8)).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(10));
    assert!(read.is_empty(), "read {read:?}");
}

#[tokio::test]
async fn a_series_shorter_than_the_window_costs_no_chapter_pages() {
    let (result, read) = scan(LongSeries::of(2), Vec::new()).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(2));
    assert!(read.is_empty(), "read {read:?}");
}

#[tokio::test]
async fn releases_that_outran_the_window_are_filled_in() {
    let (result, read) = scan(LongSeries::of(10), stored(1..=5)).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(10));
    assert_eq!(
        read,
        [8, 7, 6],
        "down to the stored chapters and no further"
    );
}

/// A gap that cannot be filled fails the scan. Storing the window without it would leave a hole
/// every later scan takes for stored history.
#[tokio::test]
async fn an_unfilled_gap_is_an_error() {
    let site = LongSeries {
        broken: vec![7],
        ..LongSeries::of(10)
    };
    assert!(scan(site, stored(1..=5)).await.0.is_err());
}

/// Links that end without reaching a stored chapter fail the scan too, however they end.
///
/// The bug: only a fetch error counted as a failure, so a loop, an early null or a renamed `prev`
/// stored the window above a hole, which the next scan took for complete history.
#[tokio::test]
async fn a_gap_whose_links_end_early_is_an_error() {
    for links in [
        serde_json::json!({ "prev": null }),
        serde_json::json!({ "previous": { "slug": "chapter-6", "number": 6 } }),
        serde_json::json!({ "prev": { "slug": "chapter-8", "number": 8 } }),
    ] {
        let site = LongSeries {
            links: vec![(7, links.clone())],
            ..LongSeries::of(10)
        };
        let (result, _) = scan(site, stored(1..=5)).await;
        assert!(matches!(result, Err(AdapterError::Parse(_))), "{links}");
    }
}

/// A page that holds another chapter than its link named fails the scan.
///
/// The bug: the walk went on from the chapter it got, so the one it asked for was skipped and the
/// gap around it passed for filled.
#[tokio::test]
async fn a_gap_page_holding_another_chapter_is_an_error() {
    let site = LongSeries {
        swapped: vec![(7, 6)],
        ..LongSeries::of(10)
    };
    let (result, _) = scan(site, stored(1..=5)).await;
    assert!(matches!(result, Err(AdapterError::Parse(_))));
}

/// A gap walk is bounded too. The bug: it had no page limit, so a site whose links never reach a
/// stored chapter could hold a worker forever.
#[tokio::test]
async fn a_gap_that_never_reaches_a_stored_chapter_is_abandoned() {
    let (result, read) = scan(LongSeries::of(2_000), stored(1..=5)).await;
    assert!(matches!(result, Err(AdapterError::Parse(_))));
    assert_eq!(read.len(), 501, "the anchor and one walk's budget");
}

/// A chapter added before the first one is stored like any other.
///
/// The bug: it was taken for a gap with nothing stored below it, which failed every scan of the
/// series and kept its new releases out with it.
#[tokio::test]
async fn a_prologue_added_to_a_short_series_is_stored() {
    let (result, read) = scan(LongSeries::of(3), stored(2..=3)).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(3));
    assert!(read.is_empty(), "read {read:?}");
}

/// A stored chapter the site has since removed does not end the history: the one after it links
/// whatever precedes it now.
#[tokio::test]
async fn a_history_resumes_past_an_unreadable_chapter() {
    for (removed, broken) in [(vec![5], vec![]), (vec![], vec![5])] {
        let site = LongSeries {
            broken,
            removed,
            links: vec![(
                6,
                serde_json::json!({ "prev": { "slug": "chapter-4", "number": 4 } }),
            )],
            ..LongSeries::of(10)
        };
        let (result, read) = scan(site, stored(5..=10)).await;
        assert_eq!(numbers(&result.expect("scans")), newest_first(10));
        assert_eq!(read, [5, 6, 4, 3, 2, 1]);
    }
}

/// A longer history than one scan reads is finished by the next.
#[tokio::test]
async fn a_very_long_history_is_read_over_several_scans() {
    let (result, _) = scan(LongSeries::of(600), Vec::new()).await;
    let partial = result.expect("scans");
    assert_eq!(partial.len(), 503, "the window and one scan's budget");

    let (result, _) = scan(LongSeries::of(600), partial).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(600));
}

/// An interrupted first walk keeps what it read, and the next scan resumes from there.
#[tokio::test]
async fn an_interrupted_history_resumes_where_it_stopped() {
    let site = LongSeries {
        broken: vec![4],
        ..LongSeries::of(10)
    };
    let (result, _) = scan(site, Vec::new()).await;
    let partial = result.expect("the chapters read so far are kept");
    assert_eq!(numbers(&partial), [10.0, 9.0, 8.0, 7.0, 6.0, 5.0]);

    let (result, read) = scan(LongSeries::of(10), partial).await;
    assert_eq!(numbers(&result.expect("scans")), newest_first(10));
    assert_eq!(read, [5, 4, 3, 2, 1]);
}

/// A chapter that left the window while paid is re-read until it opens; otherwise it would stay
/// hidden from readers for good.
#[tokio::test]
async fn a_paid_chapter_outside_the_window_is_refreshed() {
    let mut known = stored(1..=10);
    for n in [3, 5] {
        known[n - 1].access = ChapterAccess::EarlyAccess { unlocks_at: None };
    }
    let site = LongSeries {
        paid: vec![5],
        ..LongSeries::of(10)
    };
    let (result, read) = scan(site, known).await;
    let chapters = result.expect("scans");

    assert_eq!(read, [3, 5]);
    let locked: Vec<_> = chapters
        .iter()
        .filter(|c| c.access != ChapterAccess::Free)
        .map(|c| c.number)
        .collect();
    assert_eq!(locked, [5.0], "3 has opened, 5 has not");
}

/// A paid chapter that cannot be read, for now or for good, must not keep the ones after it locked.
#[tokio::test]
async fn an_unreadable_paid_chapter_does_not_block_the_others() {
    for (removed, broken) in [(vec![3], vec![]), (vec![], vec![3])] {
        let mut known = stored(1..=10);
        for n in [3, 5] {
            known[n - 1].access = ChapterAccess::EarlyAccess { unlocks_at: None };
        }
        let site = LongSeries {
            broken,
            removed,
            ..LongSeries::of(10)
        };
        let (result, _) = scan(site, known).await;
        let locked: Vec<_> = result
            .expect("scans")
            .iter()
            .filter(|c| c.access != ChapterAccess::Free)
            .map(|c| c.number)
            .collect();
        assert_eq!(locked, [3.0]);
    }
}

/// Serves the captured live pages by path, and a 404 for every other.
struct LivePages;

#[async_trait]
impl Fetcher for LivePages {
    async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        let body = match req.url.rsplit('/').next() {
            Some("solo-farming-in-the-tower") => Some(SERIES),
            Some("chapter-160-waves-of-crisis") => Some(CHAPTER_PAID),
            Some("chapter-131") => Some(CHAPTER_FREE),
            Some("chapter-1") => Some(CHAPTER_FIRST),
            _ => None,
        };
        Ok(FetchResponse {
            status: if body.is_some() { 200 } else { 404 },
            url: req.url,
            headers: Vec::new(),
            body: body.unwrap_or_default().to_owned(),
            from_cache: false,
        })
    }
}

/// The live reader pages, paid and first ones included, carry what a walk needs. Every other
/// history test generates its pages, and would pass on a shape the site does not have.
#[tokio::test]
async fn the_live_reader_pages_are_read() {
    let (adapter, mut ctx, _) = serving("");
    ctx.fetcher = Arc::new(LivePages);
    let row = |slug: &str, number: f64, access| ChapterMeta {
        number,
        title: None,
        path: format!("{SERIES_PATH}/{slug}"),
        published_at: None,
        access,
    };
    let locked = ChapterAccess::EarlyAccess { unlocks_at: None };

    // The captured series page lists 160 to 158; all three pages below are re-read as paid
    // chapters that left that window.
    let known = vec![
        row("chapter-1", 1.0, locked),
        row("chapter-131", 131.0, locked),
        row("chapter-160-waves-of-crisis", 157.0, locked),
        row("chapter-158-become-a-companion", 158.0, ChapterAccess::Free),
    ];
    let chapters = adapter
        .fetch_chapter_history(&ctx, SERIES_PATH, known)
        .await
        .expect("scans");
    let verdicts: Vec<_> = chapters[3..]
        .iter()
        .map(|c| (c.number, c.access, c.published_at))
        .collect();
    assert_eq!(
        verdicts,
        [
            // Its page says 160, so it is not taken for 157.
            (157.0, locked, None),
            (
                131.0,
                ChapterAccess::Free,
                Some(datetime!(2026-06-18 20:28:48.475 UTC))
            ),
            (
                1.0,
                ChapterAccess::Free,
                Some(datetime!(2025-08-29 17:20:28.345 UTC))
            ),
        ]
    );
}

/// Each way a page can stop carrying its data is named for what it is: a missing block is not
/// malformed data, and a renamed field must not read as an empty or free chapter list.
#[tokio::test]
async fn a_page_that_changed_shape_is_reported_as_such() {
    let (adapter, ctx, _) = serving("<html><body>no state</body></html>");
    assert!(matches!(
        adapter.list_catalog(&ctx, 1).await,
        Err(AdapterError::Missing(_))
    ));

    let (adapter, ctx, _) = serving(r#"<script id="ng-state">{"1": </script>"#);
    assert!(matches!(
        adapter.list_catalog(&ctx, 1).await,
        Err(AdapterError::Parse(_))
    ));

    // `isFree` renamed: defaulting it either way would misreport every chapter.
    let (adapter, ctx, _) = serving(
        r#"<script id="ng-state">{"1": {
            "u": "https://api.qimanga.com/api/v2/series/x/chapters",
            "b": {"data": [{"slug": "chapter-1", "number": 1, "free": true}], "hasMore": false}
        }}</script>"#,
    );
    assert!(matches!(
        adapter.fetch_chapters(&ctx, "/series/x").await,
        Err(AdapterError::Parse(_))
    ));
}
