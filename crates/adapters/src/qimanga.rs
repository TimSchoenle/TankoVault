//! Owns the adapter for Qi Manga, an Angular site whose server-rendered pages embed the API
//! responses they were built from as `ng-state`.
//!
//! The JSON API itself is off limits: `api.qimanga.com/robots.txt` disallows everything for every
//! agent, while the reader host allows its catalogue and series pages. So this adapter reads only
//! those pages. **Do not "simplify" it into an API client.**
//!
//! That choice has a cost: a series page embeds only its newest 30 chapters, and the rest sit
//! behind an API cursor. See [`QiMangaAdapter::fetch_chapters`](SourceAdapter::fetch_chapters).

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
use tankovault_domain::{ContentType, SeriesStatus};
use tankovault_fetch::FetchResponse;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Separates alternative titles on most series; the rest use commas.
const ALT_TITLE_BULLET: char = '•';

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
}

#[derive(Debug, Deserialize)]
struct Genre {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterList {
    data: Vec<ChapterRow>,
    /// Chapters the series has in all, of which the page embeds the newest.
    total_items: Option<u32>,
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
            path: format!("{}/{}", series_path.trim_end_matches('/'), self.slug),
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
    ///
    /// Ingest only upserts, so a stored chapter is kept as it leaves this window, but no longer
    /// updated: one still paid at that point stays locked. Older chapters are never seen.
    async fn fetch_chapters(
        &self,
        ctx: &Ctx,
        path: &str,
    ) -> Result<Vec<ChapterMeta>, AdapterError> {
        let resp = ctx.fetch(path).await?;
        let series_path = path.to_owned();
        let provider = ctx.provider_slug.clone();
        parse_blocking(resp, move |root, resp| {
            let list: ChapterList = embedded(root, resp, "qimanga chapters", is_chapter_list)?;
            tracing::debug!(
                %provider,
                series = %series_path,
                embedded = list.data.len(),
                total = ?list.total_items,
                "qimanga series page read"
            );
            Ok(list
                .data
                .into_iter()
                .map(|row| row.into_meta(&series_path))
                .collect())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::{alt_titles, credits, endpoint_of, is_chapter_list, is_series_detail};
    use serde_json::json;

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
