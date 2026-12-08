//! Owns the app's cover art and catalogue cover card, on the kit's `CoverArt` and
//! `CoverCardContent`.

use crate::i18n::use_i18n;
use crate::models::{ContentTypeExt, SeriesStatusExt, SeriesSummary};
use crate::util::initial;
use crate::Route;
use dioxus::prelude::*;
use inkstone_ui::{cover_card_class, CoverArt, CoverCardContent};

/// A cover image, falling back to the title's initial when there is no artwork to show.
#[component]
pub(crate) fn Cover(url: Option<String>, title: String) -> Element {
    rsx! {
        CoverArt { src: url, fallback: initial(&title), alt: title }
    }
}

/// A single cover card in the Discover/Search/recommendation grids.
///
/// Says four things about a series, not two. Type and status alone answered almost nothing a
/// reader chooses on: whether a title has enough of a backlog to be worth starting, when it is
/// from, and what it is about are the questions a grid of covers has to answer before one gets
/// clicked. Chapter count is deliberately the *de-duplicated* one: the number of sources a
/// series happens to be carried by is an operational fact about this deployment's crawlers, and
/// showing it where a reader expects a length taught them to read it as one.
#[component]
pub(crate) fn CoverCard(series: ReadSignal<SeriesSummary>) -> Element {
    let i18n = use_i18n();
    let series = series.read();
    rsx! {
        Link { to: Route::Series { id: series.id.to_string() }, class: cover_card_class(),
            CoverCardContent {
                cover: rsx! { Cover { url: series.cover_url.clone(), title: series.title.clone() } },
                title: series.title.clone(),
                // Only ever rendered for a reader who opted in, since a card carrying this flag
                // has already passed the gate. It marks what they chose to see; it does not hide.
                badge: series.is_adult.then(|| rsx! {
                    span { class: "ik-adult-badge", {i18n.t("account.content.badge")} }
                }),
                CardMeta {
                    content_type: series.content_type,
                    status: series.status,
                    chapter_count: series.chapter_count,
                    release_year: series.release_year,
                    blurb: series.blurb.clone(),
                    tags: series.tags.clone(),
                }
            }
        }
    }
}

/// The two meta rows every catalogue card shares, so a recommendation and a search hit describe
/// a series identically.
#[component]
pub(crate) fn CardMeta(
    content_type: crate::models::ContentType,
    status: crate::models::SeriesStatus,
    chapter_count: i64,
    release_year: Option<i32>,
    /// The opening of the description, already trimmed server-side.
    #[props(default)]
    blurb: Option<String>,
    tags: Vec<String>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "ik-card-meta",
            span { style: "color:{content_type.color()};",
                span { class: "ik-typemark", {content_type.initial()} }
                {i18n.t(content_type.label_key())}
            }
            span { class: "ik-card-dot", "·" }
            span { style: "color:{status.color()};", {i18n.t(status.label_key())} }
            if let Some(year) = release_year {
                span { class: "ik-card-dot", "·" }
                span { class: "ik-mono", "{year}" }
            }
        }
        div { class: "ik-card-meta",
            span { class: "ik-mono ik-c-text-2",
                {i18n.plural("series.chapterTally", chapter_count, &[])}
            }
        }
        // What the series is about, not "up to 412": that number is the same fact as the tally
        // beside it in every ordinary case (a series numbered from one with nothing skipped), so
        // the card would spend a line restating itself, and a reader deciding whether to open
        // something would learn nothing from either.
        if let Some(blurb) = blurb {
            p { class: "ik-card-blurb", "{blurb}" }
        }
        if !tags.is_empty() {
            div { class: "ik-card-tags",
                for tag in tags {
                    span { key: "{tag}", class: "ik-minitag", "{tag}" }
                }
            }
        }
    }
}
