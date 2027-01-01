//! Owns the adapter for Qi Manga, an Angular site whose server-rendered pages embed the API
//! responses they were built from as `ng-state`.
//!
//! The JSON API itself is off limits: `api.qimanga.com/robots.txt` disallows everything for every
//! agent, while the reader host allows its catalogue and series pages. So this adapter reads only
//! those pages. **Do not "simplify" it into an API client.**
//!
//! That choice has a cost: a series page embeds only its newest 30 chapters, and the rest have to
//! be read one reader page at a time. See
//! [`fetch_chapter_history`](SourceAdapter::fetch_chapter_history).

use crate::error::AdapterError;
use crate::html::{map_status, parse_blocking, split_list, split_titles, text_from_fragment};
use crate::medium::is_prose_medium;
use crate::types::{
    CatalogItem, CatalogPage, ChapterAccess, ChapterMeta, Ctx, LatestUpdate, SeriesMeta,
    SourceAdapter,
};
use async_trait::async_trait;
use scraper::ElementRef;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use tankovault_domain::chapter_number::to_milli;
use tankovault_domain::{ContentType, SeriesStatus};
use tankovault_fetch::FetchResponse;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Separates alternative titles on most series; the rest use commas.
const ALT_TITLE_BULLET: char = '•';

/// Stored paid chapters re-read per scan, which bounds what a series that never frees its chapters
/// costs.
const MAX_LOCKED_REREADS: usize = 10;

/// Chapters one walk reads. The links are the site's, and each could name a page not seen before, so
/// nothing else bounds a walk. A longer history is finished by the scans after; a longer gap fails.
const MAX_HISTORY_PAGES: usize = 500;

/// Stored chapters tried as the place to resume a history from, oldest first.
const MAX_RESUME_ANCHORS: usize = 3;

/// One page of a listing, as both the catalogue and the home feed embed it.
#[derive(Debug, Deserialize)]
struct Listing {
    data: Vec<SeriesRow>,
    /// The next page's number, null on the last one.
    next: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct SeriesRow {
    slug: String,
    title: String,
    #[serde(rename = "type")]
    medium: Option<String>,
    /// Newest first. Only the home feed carries them.
    #[serde(default)]
    chapters: Vec<FeedChapter>,
}

#[derive(Debug, Deserialize)]
struct FeedChapter {
    number: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeriesDetail {
    title: String,
    alternative_titles: Option<String>,
    /// The synopsis, as the HTML the editor stored.
    description: Option<String>,
    author: Option<String>,
    artist: Option<String>,
    cover: Option<String>,
    #[serde(rename = "type")]
    medium: Option<String>,
    status: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    navigation: Option<SeriesNavigation>,
}

#[derive(Debug, Deserialize)]
struct SeriesNavigation {
    first: Option<ChapterLink>,
}

#[derive(Debug, Deserialize)]
struct ChapterLink {
    slug: String,
    number: f64,
}

#[derive(Debug, Deserialize)]
struct Genre {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterList {
    data: Vec<ChapterRow>,
    /// Whether the series has chapters older than these.
    has_more: bool,
    /// How many the series has in all.
    total_items: Option<u32>,
}

/// A chapter as its own reader page embeds it.
#[derive(Debug, Deserialize)]
struct ReaderChapter {
    #[serde(flatten)]
    chapter: ChapterRow,
    navigation: ChapterNavigation,
}

#[derive(Debug, Deserialize)]
struct ChapterNavigation {
    /// Null on the series' first chapter. Required all the same: an absent key read as null would
    /// end every walk after one page and pass for a complete history.
    #[serde(deserialize_with = "Option::deserialize")]
    prev: Option<ChapterLink>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterRow {
    slug: String,
    number: f64,
    title: Option<String>,
    created_at: Option<String>,
    /// Whether an anonymous visitor can read it. Required: defaulting it either way would
    /// misreport every chapter the day the field is renamed.
    is_free: bool,
}

/// Returns the API endpoint a transfer-state entry was fetched from, without its host, version
/// or query: `https://api.qimanga.com/api/v2/series/x/chapters?a=b` reads `series/x/chapters`.
fn endpoint_of(entry: &Value) -> Option<&str> {
    let (_, versioned) = entry.get("u")?.as_str()?.split_once("/api/")?;
    let (_, endpoint) = versioned.split_once('/')?;
    endpoint.split('?').next()
}

/// Returns whether `endpoint` is a series' own record, as opposed to a listing or a sub-resource.
///
/// Not matched against the requested slug, because a renamed series redirects to its new one.
fn is_series_detail(endpoint: &str) -> bool {
    endpoint
        .strip_prefix("series/")
        .is_some_and(|slug| !slug.is_empty() && slug != "genres" && !slug.contains('/'))
}

/// Returns whether `endpoint` is a series' chapter list.
fn is_chapter_list(endpoint: &str) -> bool {
    endpoint.starts_with("series/") && endpoint.ends_with("/chapters")
}

/// Returns whether `endpoint` is one chapter's own record.
fn is_chapter_detail(endpoint: &str) -> bool {
    endpoint
        .strip_prefix("series/")
        .and_then(|rest| rest.split_once("/chapters/"))
        .is_some_and(|(_, slug)| !slug.is_empty() && !slug.contains('/'))
}

/// Returns the reader path of the chapter `slug` names.
fn chapter_path_under(series_path: &str, slug: &str) -> String {
    format!("{}/{slug}", series_path.trim_end_matches('/'))
}

/// Decodes the API response embedded in the page whose endpoint satisfies `wanted`.
///
/// Entries are keyed by an opaque hash, so the endpoint is the only stable way to name one.
///
/// # Errors
/// Returns [`AdapterError::Missing`] when the page embeds no such response (or
/// [`AdapterError::missing`]'s reclassification of it), and [`AdapterError::Parse`] when the
/// response no longer has the expected shape.
fn embedded<T: DeserializeOwned>(
    root: ElementRef<'_>,
    resp: &FetchResponse,
    what: &str,
    wanted: impl Fn(&str) -> bool,
) -> Result<T, AdapterError> {
    let selector = crate::html::parse_selector("script#ng-state")?;
    let raw: String = root
        .select(&selector)
        .next()
        .ok_or_else(|| AdapterError::missing("qimanga ng-state", resp))?
        .text()
        .collect();
    let state: Value = serde_json::from_str(&raw)
        .map_err(|e| AdapterError::Parse(format!("qimanga ng-state is not JSON: {e}")))?;
    let body = state
        .as_object()
        .into_iter()
        .flat_map(|entries| entries.values())
        .find(|entry| endpoint_of(entry).is_some_and(&wanted))
        .and_then(|entry| entry.get("b"))
        .ok_or_else(|| AdapterError::missing(what, resp))?;
    T::deserialize(body).map_err(|e| AdapterError::Parse(format!("{what}: unexpected shape ({e})")))
}

/// Collapses the stray whitespace titles are stored with, which would otherwise reach the
/// matching key.
fn tidy(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns `value` trimmed, or `None` when it is blank: the site stores absent fields as either
/// null or `""`.
fn non_blank(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Splits the alternative-title field on whichever separator this series uses.
///
/// A bulleted list is never split on commas as well: `One Day, I Became a Hatchling` is one
/// title, and its halves would each become a matching key.
fn alt_titles(value: &str) -> Vec<String> {
    if !value.contains(ALT_TITLE_BULLET) {
        return split_titles(value).iter().map(|t| tidy(t)).collect();
    }
    value
        .split(ALT_TITLE_BULLET)
        .map(tidy)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Returns the credited names, author first, without repeating one who is also the artist.
fn credits(author: Option<&str>, artist: Option<&str>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in [author, artist].into_iter().flatten().flat_map(split_list) {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names
}

/// Maps the site's `type` to the medium.
fn content_type_of(medium: Option<&str>) -> ContentType {
    match medium {
        Some("MANGA") => ContentType::Manga,
        Some("MANHWA") => ContentType::Manhwa,
        Some("MANHUA") => ContentType::Manhua,
        _ => ContentType::Unknown,
    }
}

impl SeriesRow {
    /// Returns whether the row is a text novel, which the site lists among its comics.
    fn is_novel(&self) -> bool {
        self.medium.as_deref().is_some_and(is_prose_medium)
    }

    fn path(&self) -> String {
        format!("/series/{}", self.slug)
    }
}

impl ChapterRow {
    fn into_meta(self, series_path: &str) -> ChapterMeta {
        ChapterMeta {
            number: self.number,
            title: non_blank(self.title),
            path: chapter_path_under(series_path, &self.slug),
            published_at: self
                .created_at
                .and_then(|s| OffsetDateTime::parse(&s, &Rfc3339).ok()),
            // The site states a price, never the date a chapter becomes free.
            access: if self.is_free {
                ChapterAccess::Free
            } else {
                ChapterAccess::EarlyAccess { unlocks_at: None }
            },
        }
    }
}

/// The Qi Manga adapter.
///
/// Stateless: the base URL and the fetch stack arrive per call in [`Ctx`].
pub struct QiMangaAdapter;

#[async_trait]
impl SourceAdapter for QiMangaAdapter {
    async fn list_catalog(&self, ctx: &Ctx, page: u32) -> Result<CatalogPage, AdapterError> {
        // Alphabetical, because the default recency order reshuffles under a walk that spans
        // many requests, and a series that moves to page 1 mid-walk pushes another out of sight.
        let resp = ctx
            .fetch(&format!("/browse?sort=alphabetical&page={page}"))
            .await?;
        parse_blocking(resp, |root, resp| {
            let listing: Listing =
                embedded(root, resp, "qimanga catalogue", |path| path == "series")?;
            Ok(CatalogPage {
                // The site's own answer, so a page of nothing but novels does not end the walk.
                has_next: listing.next.is_some(),
                items: listing
                    .data
                    .iter()
                    .filter(|row| !row.is_novel())
                    .map(|row| CatalogItem {
                        path: row.path(),
                        title: tidy(&row.title),
                    })
                    .collect(),
            })
        })
        .await
    }

    async fn list_latest(&self, ctx: &Ctx) -> Result<Vec<LatestUpdate>, AdapterError> {
        // The home page lists the 40 most recently updated series; `/browse` lists 20.
        let resp = ctx.fetch("/").await?;
        parse_blocking(resp, |root, resp| {
            let listing: Listing = embedded(root, resp, "qimanga latest feed", |path| {
                path == "home/latest"
            })?;
            Ok(listing
                .data
                .iter()
                .filter(|row| !row.is_novel())
                .map(|row| LatestUpdate {
                    path: row.path(),
                    title: tidy(&row.title),
                    latest_chapter: row.chapters.first().map_or(0.0, |c| c.number),
                })
                .collect())
        })
        .await
    }

    async fn fetch_series(&self, ctx: &Ctx, path: &str) -> Result<SeriesMeta, AdapterError> {
        let resp = ctx.fetch(path).await?;
        parse_blocking(resp, |root, resp| {
            let detail: SeriesDetail = embedded(root, resp, "qimanga series", is_series_detail)?;
            Ok(SeriesMeta {
                title: tidy(&detail.title),
                alt_titles: detail
                    .alternative_titles
                    .as_deref()
                    .map_or_default(alt_titles),
                description: non_blank(detail.description.as_deref().map(text_from_fragment)),
                cover_url: non_blank(detail.cover),
                tags: detail.genres.iter().map(|g| tidy(&g.name)).collect(),
                authors: credits(detail.author.as_deref(), detail.artist.as_deref()),
                status: detail
                    .status
                    .as_deref()
                    .map_or(SeriesStatus::Unknown, map_status),
                content_type: content_type_of(detail.medium.as_deref()),
                release_year: None,
                external_ids: Vec::new(),
            })
        })
        .await
    }

    /// Returns the newest 30 chapters, which is all a series page embeds.
    async fn fetch_chapters(
        &self,
        ctx: &Ctx,
        path: &str,
    ) -> Result<Vec<ChapterMeta>, AdapterError> {
        Ok(series_page(ctx, path).await?.chapters)
    }

    fn lists_newest_chapters_only(&self) -> bool {
        true
    }

    /// Completes the newest 30 chapters with the stored ones, and reads the rest one reader page
    /// at a time by following each chapter's link to the one before it.
    ///
    /// The first scan of a series costs a request per older chapter; once its first chapter is
    /// stored, a scan costs none beyond the series page and the re-reads of paid chapters.
    async fn fetch_chapter_history(
        &self,
        ctx: &Ctx,
        path: &str,
        known: Vec<ChapterMeta>,
    ) -> Result<Vec<ChapterMeta>, AdapterError> {
        let page = series_page(ctx, path).await?;
        let listed = by_number(page.chapters);
        let known = by_number(known);
        let mut gap = BTreeMap::new();

        if let Some((number, oldest_listed)) = listed.first_key_value()
            && !known.is_empty()
            && !known.contains_key(number)
            // Otherwise the page lists the series from its start, and nothing can be missing.
            && page.has_more
            && page.first != Some(*number)
        {
            gap = fill_gap(ctx, path, &oldest_listed.path, &known, page.first).await?;
        }

        let mut chapters = known;
        refresh_locked(ctx, path, &mut chapters, &listed).await;
        chapters.extend(gap);
        // Last, so the series page's current verdict replaces the stored one.
        chapters.extend(listed);

        let reaches_first = page
            .first
            .is_some_and(|first| chapters.contains_key(&first));
        if page.has_more && !reaches_first {
            let older = resume_history(ctx, path, &chapters).await;
            chapters.extend(older);
        }
        tracing::debug!(
            provider = %ctx.provider_slug,
            series = %path,
            held = chapters.len(),
            total = ?page.total,
            "qimanga chapter history assembled"
        );

        Ok(chapters.into_values().rev().collect())
    }
}

/// Reads the chapters between the oldest listed one and the stored ones, when more came out since
/// the last scan than a series page lists.
///
/// # Errors
/// Any ending short of a stored chapter is an error, and must fail the scan: storing the listed
/// chapters without the gap would leave a hole that every later scan takes for stored history.
async fn fill_gap(
    ctx: &Ctx,
    series_path: &str,
    oldest_listed: &str,
    known: &BTreeMap<i32, ChapterMeta>,
    first: Option<i32>,
) -> Result<BTreeMap<i32, ChapterMeta>, AdapterError> {
    let walk = walk_back(ctx, series_path, oldest_listed, MAX_HISTORY_PAGES, |n| {
        known.contains_key(&n)
    })
    .await?;
    let reached = walk.chapters.first_key_value().map(|(number, _)| *number);
    match walk.ending {
        Ending::Stopped => Ok(walk.chapters),
        Ending::Start if first.is_some() && reached == first => Ok(walk.chapters),
        Ending::Failed(error) => Err(error),
        Ending::Start | Ending::Budget => Err(AdapterError::Parse(format!(
            "qimanga chapter links of {series_path} lead to no stored chapter"
        ))),
    }
}

/// Reads the chapters older than every one in `held`.
///
/// Never an error: what was read hangs off the held chapters without a hole, so the next scan
/// resumes from its end.
async fn resume_history(
    ctx: &Ctx,
    series_path: &str,
    held: &BTreeMap<i32, ChapterMeta>,
) -> BTreeMap<i32, ChapterMeta> {
    for anchor in held.values().take(MAX_RESUME_ANCHORS) {
        let error =
            match walk_back(ctx, series_path, &anchor.path, MAX_HISTORY_PAGES, |_| false).await {
                Ok(walk) => {
                    match walk.ending {
                        Ending::Start | Ending::Stopped => {}
                        Ending::Budget => tracing::info!(
                            provider = %ctx.provider_slug,
                            series = %series_path,
                            read = walk.chapters.len(),
                            next = "the next scan of this series reads on from here",
                            "qimanga chapter history partly read"
                        ),
                        Ending::Failed(error) => tracing::warn!(
                            provider = %ctx.provider_slug,
                            series = %series_path,
                            read = walk.chapters.len(),
                            %error,
                            next = "the next scan of this series resumes where this one stopped",
                            "qimanga chapter history interrupted"
                        ),
                    }
                    return walk.chapters;
                }
                Err(error) => error,
            };
        let host_wide = is_host_wide(&error);
        tracing::warn!(
            provider = %ctx.provider_slug,
            chapter = %anchor.path,
            %error,
            "qimanga chapter history cannot resume from this chapter"
        );
        // A chapter removed or renamed since it was stored fails every time; the one after it
        // links whatever precedes it now.
        if host_wide {
            break;
        }
    }
    BTreeMap::new()
}

/// What a series page says about its chapters.
struct SeriesPage {
    /// The newest chapters.
    chapters: Vec<ChapterMeta>,
    /// Whether older ones exist beyond them.
    has_more: bool,
    /// The number of the series' first chapter, as it is stored.
    first: Option<i32>,
    /// How many chapters the site counts.
    total: Option<u32>,
}

async fn series_page(ctx: &Ctx, path: &str) -> Result<SeriesPage, AdapterError> {
    let resp = ctx.fetch(path).await?;
    let series_path = path.to_owned();
    parse_blocking(resp, move |root, resp| {
        let list: ChapterList = embedded(root, resp, "qimanga chapters", is_chapter_list)?;
        let detail: SeriesDetail = embedded(root, resp, "qimanga series", is_series_detail)?;
        Ok(SeriesPage {
            has_more: list.has_more,
            total: list.total_items,
            first: detail
                .navigation
                .and_then(|n| n.first)
                .and_then(|c| to_milli(c.number)),
            chapters: list
                .data
                .into_iter()
                .map(|row| row.into_meta(&series_path))
                .collect(),
        })
    })
    .await
}

/// Reads one chapter's reader page: the chapter, and the path of the one before it.
async fn chapter_page(
    ctx: &Ctx,
    series_path: &str,
    chapter_path: &str,
) -> Result<(ChapterMeta, Option<PreviousChapter>), AdapterError> {
    let resp = ctx.fetch(chapter_path).await?;
    let series_path = series_path.to_owned();
    parse_blocking(resp, move |root, resp| {
        let row: ReaderChapter = embedded(root, resp, "qimanga chapter", is_chapter_detail)?;
        let previous = row.navigation.prev.map(|prev| PreviousChapter {
            number: prev.number,
            path: chapter_path_under(&series_path, &prev.slug),
        });
        Ok((row.chapter.into_meta(&series_path), previous))
    })
    .await
}

struct PreviousChapter {
    number: f64,
    path: String,
}

/// The chapters a backwards walk read, and why it read no further.
struct Walk {
    chapters: BTreeMap<i32, ChapterMeta>,
    ending: Ending,
}

enum Ending {
    /// The next chapter was the one the caller asked to stop at.
    Stopped,
    /// A chapter with none before it.
    Start,
    /// The caller's page budget ran out.
    Budget,
    /// A page could not be read, or the links loop.
    Failed(AdapterError),
}

/// Reads up to `budget` chapters before the one at `from`, newest first, until `stop` accepts a
/// number. `from` itself is not returned.
///
/// # Errors
/// Only when `from` itself cannot be read; a later failure is [`Ending::Failed`].
async fn walk_back(
    ctx: &Ctx,
    series_path: &str,
    from: &str,
    budget: usize,
    stop: impl Fn(i32) -> bool + Send,
) -> Result<Walk, AdapterError> {
    let (_, mut previous) = chapter_page(ctx, series_path, from).await?;
    let mut seen = HashSet::from([from.to_owned()]);
    let mut chapters = BTreeMap::new();
    let ending = loop {
        let Some(next) = previous else {
            break Ending::Start;
        };
        if to_milli(next.number).is_some_and(&stop) {
            break Ending::Stopped;
        }
        if seen.len() > budget {
            break Ending::Budget;
        }
        // The links are the site's, so a loop in them must end the walk instead of crawling it
        // forever.
        if !seen.insert(next.path.clone()) {
            break Ending::Failed(AdapterError::Parse(format!(
                "qimanga chapter links loop at {}",
                next.path
            )));
        }
        match chapter_page(ctx, series_path, &next.path).await {
            // Following the links of some other chapter would skip this one and report no gap.
            Ok((chapter, _)) if to_milli(chapter.number) != to_milli(next.number) => {
                break Ending::Failed(AdapterError::Parse(format!(
                    "qimanga chapter page {} holds chapter {} instead of {}",
                    next.path, chapter.number, next.number
                )));
            }
            Ok((chapter, before)) => {
                chapters.extend(by_number([chapter]));
                previous = before;
            }
            Err(error) => break Ending::Failed(error),
        }
    };
    Ok(Walk { chapters, ending })
}

/// Re-reads stored paid chapters the series page no longer lists.
///
/// Without it a chapter that leaves the window while paid is stored as locked for good. A failure
/// keeps the stored verdict: these are corrections, not worth losing the scan's new chapters for.
async fn refresh_locked(
    ctx: &Ctx,
    series_path: &str,
    chapters: &mut BTreeMap<i32, ChapterMeta>,
    listed: &BTreeMap<i32, ChapterMeta>,
) {
    let locked: Vec<i32> = chapters
        .iter()
        .filter(|(number, chapter)| {
            chapter.access != ChapterAccess::Free && !listed.contains_key(number)
        })
        .map(|(number, _)| *number)
        .collect();
    // An arbitrary turn, not one counted in hours: scans run on a fixed interval, which could land
    // on the same turn every time. Not nanoseconds, whose low digits are always zero on Windows.
    let turn = OffsetDateTime::now_utc().microsecond();
    for number in due_for_reread(&locked, turn) {
        let Some(stored) = chapters.get_mut(&number) else {
            continue;
        };
        match chapter_page(ctx, series_path, &stored.path).await {
            Ok((current, _)) => {
                if to_milli(current.number) == Some(number) {
                    *stored = current;
                }
            }
            Err(error) => {
                let host_wide = is_host_wide(&error);
                tracing::warn!(
                    provider = %ctx.provider_slug,
                    chapter = %stored.path,
                    %error,
                    next = "it stays locked until a later scan can read it",
                    "qimanga paid chapter not refreshed"
                );
                // A broken chapter fails every time, and must not keep the rest locked with it.
                if host_wide {
                    break;
                }
            }
        }
    }
}

/// Returns whether `error` is about the site and not one page of it, so that the next page would
/// fail the same way. A server error is counted as the page's: some chapters answer one for good.
fn is_host_wide(error: &AdapterError) -> bool {
    error.is_transient()
        && !matches!(
            error,
            AdapterError::Http {
                status: 500..=599,
                ..
            }
        )
}

/// Returns the chapters of `locked` whose turn it is, [`MAX_LOCKED_REREADS`] at a time, so that
/// chapters which never open cannot keep the others from being looked at.
fn due_for_reread(locked: &[i32], turn: u32) -> Vec<i32> {
    let turns = locked.len().div_ceil(MAX_LOCKED_REREADS);
    let Some(turn) = usize::try_from(turn)
        .ok()
        .and_then(|turn| turn.checked_rem(turns))
    else {
        return Vec::new();
    };
    locked
        .iter()
        .skip(turn * MAX_LOCKED_REREADS)
        .take(MAX_LOCKED_REREADS)
        .copied()
        .collect()
}

/// Keys chapters by the number they are stored under. One outside the storable range is dropped,
/// as ingest would drop it.
fn by_number(chapters: impl IntoIterator<Item = ChapterMeta>) -> BTreeMap<i32, ChapterMeta> {
    chapters
        .into_iter()
        .filter_map(|chapter| {
            let number = to_milli(chapter.number);
            if number.is_none() {
                tracing::warn!(
                    chapter = %chapter.path,
                    number = chapter.number,
                    "skipping a qimanga chapter number outside the storable range"
                );
            }
            Some((number?, chapter))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_LOCKED_REREADS, alt_titles, content_type_of, credits, due_for_reread, endpoint_of,
        is_chapter_detail, is_chapter_list, is_series_detail,
    };
    use serde_json::json;
    use tankovault_domain::ContentType;

    #[test]
    fn an_endpoint_is_read_without_host_version_or_query() {
        let entry = json!({"u": "https://api.qimanga.com/api/v1/home/latest?page=1&perPage=40"});
        assert_eq!(endpoint_of(&entry), Some("home/latest"));
        assert_eq!(endpoint_of(&json!([])), None, "Angular's own bookkeeping");
    }

    #[test]
    fn a_series_record_is_told_apart_from_its_sub_resources() {
        assert!(is_series_detail("series/the-fist-king's-rebirth"));
        assert!(!is_series_detail("series/the-fist-king's-rebirth/similar"));
        assert!(!is_series_detail("series"));
        assert!(!is_series_detail("series/genres"), "the genre list");
        assert!(is_chapter_list("series/the-fist-king's-rebirth/chapters"));
        assert!(!is_chapter_list("series/x/chapters/chapter-1"));
        assert!(is_chapter_detail("series/x/chapters/chapter-1"));
        assert!(!is_chapter_detail("series/x/chapters"));
    }

    /// A bulleted list keeps the commas inside its titles.
    ///
    /// The bug this prevents: `One Day` and `I Became a Hatchling` as separate matching keys,
    /// each able to pull an unrelated series onto this one.
    #[test]
    fn a_bulleted_alternative_title_keeps_its_comma() {
        assert_eq!(
            alt_titles("I Became a Hatchling • One Day, I Became a Hatchling • 某天变成了幼龙"),
            [
                "I Became a Hatchling",
                "One Day, I Became a Hatchling",
                "某天变成了幼龙"
            ]
        );
        assert_eq!(
            alt_titles("Extra in the Novel, TNE"),
            ["Extra in the Novel", "TNE"]
        );
        assert_eq!(alt_titles(""), Vec::<String>::new());
    }

    /// Every paid chapter gets a turn: always taking the oldest would leave the others locked for as
    /// long as those stay paid.
    #[test]
    fn paid_chapters_are_reread_in_turns() {
        let locked: Vec<i32> = (0..25).collect();
        let mut read: Vec<i32> = (7..10).flat_map(|t| due_for_reread(&locked, t)).collect();
        read.sort_unstable();
        assert_eq!(read, locked);
        assert_eq!(due_for_reread(&locked, 0).len(), MAX_LOCKED_REREADS);
        assert_eq!(due_for_reread(&[], 3), Vec::<i32>::new());
    }

    #[test]
    fn the_sites_medium_labels_map_to_the_domain_ones() {
        assert_eq!(content_type_of(Some("MANGA")), ContentType::Manga);
        assert_eq!(content_type_of(Some("MANHWA")), ContentType::Manhwa);
        assert_eq!(content_type_of(Some("MANHUA")), ContentType::Manhua);
        assert_eq!(content_type_of(None), ContentType::Unknown);
    }

    #[test]
    fn credits_split_co_authors_and_drop_repeats() {
        assert_eq!(
            credits(Some("Hamster, 판테라"), Some("Lipia")),
            ["Hamster", "판테라", "Lipia"]
        );
        assert_eq!(credits(Some("Zhena"), Some("zhena")), ["Zhena"]);
        assert_eq!(credits(Some(""), None), Vec::<String>::new());
    }
}
