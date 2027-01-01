//! Tests the Qi Manga adapter against fixtures, through the *shipped* preset.
//!
//! Every fixture is a live page reduced to its `ng-state` block and a few rows of each listing.
//! `browse.html` and `home.html` also carry a novel row from the site's `type=NOVEL` listing.

use async_trait::async_trait;
use std::sync::{Arc, Mutex};
use tankovault_adapters::{
    AdapterError, ChapterAccess, Ctx, SourceAdapter, build_adapter, builtin_presets,
};
use tankovault_domain::{ContentType, SeriesStatus};
use tankovault_fetch::{FetchError, FetchRequest, FetchResponse, Fetcher};
use time::macros::datetime;

const BROWSE: &str = include_str!("../fixtures/qimanga/browse.html");
const BROWSE_PAST_END: &str = include_str!("../fixtures/qimanga/browse-past-end.html");
const BROWSE_NO_LISTING: &str = include_str!("../fixtures/qimanga/browse-no-listing.html");
const HOME: &str = include_str!("../fixtures/qimanga/home.html");
const SERIES: &str = include_str!("../fixtures/qimanga/series.html");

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
