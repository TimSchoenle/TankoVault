//! Owns cover artwork and the cover card a grid of titles is made of.

use crate::skin::{use_skin, Part};
use dioxus::prelude::*;

/// A cover image, or `fallback` set large on the cover ground when there is none to show.
///
/// The fallback covers a missing `src` and one that fails to load. The second is why this holds
/// state: a broken `<img>` is replaced by the browser with an inline alt-text box that ignores
/// `aspect-ratio`, collapses to one line of text and drags every neighbour in its row with it.
/// Swapping the element keeps the box the layout reserved.
#[component]
pub fn CoverArt(
    src: Option<String>,
    alt: String,
    /// What stands in for the artwork: usually the title's initial.
    fallback: String,
) -> Element {
    let skin = use_skin();
    let mut broken = use_signal(|| false);
    // Cleared when the source changes: a list reuses this instance for the next row, and a
    // failure recorded for one title would otherwise suppress the next one's artwork.
    use_effect(use_reactive!(|src| {
        let _ = &src;
        broken.set(false);
    }));
    match src {
        Some(src) if !src.is_empty() && !*broken.read() => rsx! {
            img {
                class: skin.class(Part::CoverArt, &[]),
                src: "{src}",
                alt: "{alt}",
                loading: "lazy",
                decoding: "async",
                onerror: move |_| broken.set(true),
            }
        },
        _ => rsx! {
            // Named like the image it stands in for: in a link that holds only the artwork, this is
            // the link's whole accessible name.
            div {
                class: skin.class(Part::CoverFallback, &[]),
                role: "img",
                "aria-label": "{alt}",
                "{fallback}"
            }
        },
    }
}

/// The class of a cover card's outer element, under the skin in force.
///
/// The card is usually a router link, which the kit cannot render, so the host draws the
/// element with this class and puts [`CoverCardContent`] inside it. Call it during a render.
#[must_use]
pub fn cover_card_class() -> String {
    use_skin().class(Part::CoverCard, &[])
}

/// The inside of a cover card: the artwork with an optional corner badge, then the title and
/// whatever meta lines the host adds as children.
#[component]
pub fn CoverCardContent(
    cover: Element,
    title: String,
    /// Pinned to the artwork's corner, such as a content warning.
    #[props(default)]
    badge: Option<Element>,
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class(Part::CoverWrap, &[]),
            {cover}
            {badge}
        }
        div { class: skin.class(Part::CoverCardBody, &[]),
            div { class: skin.class(Part::CoverTitle, &[]), "{title}" }
            {children}
        }
    }
}
