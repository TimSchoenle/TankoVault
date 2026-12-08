//! Owns the A to Z jump bar and the section dividers it jumps to.

use crate::skin::{use_skin, Flag, Part, Variant};
use dioxus::prelude::*;

/// One letter of an [`AlphaIndex`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AlphaLetter {
    /// What the bar shows, and the divider's id suffix: "A", or "#" for the rest.
    pub letter: String,
    /// Whether any entry starts with it. An absent letter is shown but not a link.
    pub present: bool,
}

/// The element id of the [`AlphaDivider`] for `letter`, under `prefix`.
fn anchor(prefix: &str, letter: &str) -> String {
    let suffix: String = letter
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{prefix}{suffix}")
}

/// A row of letters, each a same-page link to its [`AlphaDivider`].
///
/// Plain fragment links, not a scroll call: the jump works without script access, lands in the
/// history, and a divider can be linked to from outside.
#[component]
pub fn AlphaIndex(
    letters: Vec<AlphaLetter>,
    /// Prepended to each divider's id, so two indexes on a page do not collide.
    id_prefix: String,
    /// The `nav` landmark's accessible name.
    label: String,
    /// The section in view, marked `aria-current`.
    #[props(default)]
    current: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    rsx! {
        nav { class: skin.class_with(Part::AlphaIndex, &[], &class), "aria-label": "{label}",
            for entry in letters {
                if entry.present {
                    a {
                        key: "{entry.letter}",
                        class: skin.class(
                            Part::AlphaLetter,
                            &[Variant::flag(current.as_deref() == Some(entry.letter.as_str()), Flag::Active)],
                        ),
                        href: "#{anchor(&id_prefix, &entry.letter)}",
                        "aria-current": if current.as_deref() == Some(entry.letter.as_str()) { Some("true") } else { None },
                        "{entry.letter}"
                    }
                } else {
                    span {
                        key: "{entry.letter}",
                        class: skin.class(Part::AlphaLetter, &[Variant::flag(true, Flag::Muted)]),
                        "aria-hidden": "true",
                        "{entry.letter}"
                    }
                }
            }
        }
    }
}

/// The heading a section of an alphabetised list starts with: the target of its
/// [`AlphaIndex`] letter.
#[component]
pub fn AlphaDivider(letter: String, id_prefix: String, #[props(default)] class: String) -> Element {
    let class = use_skin().class_with(Part::AlphaDivider, &[], &class);
    rsx! {
        h2 { class, id: anchor(&id_prefix, &letter), "{letter}" }
    }
}

#[cfg(test)]
mod tests {
    use super::anchor;

    /// "#" as an id suffix makes `href="##"`, which a browser reads as the top of the page.
    #[test]
    fn anchors_are_valid_fragments() {
        assert_eq!(anchor("games-", "A"), "games-A");
        assert_eq!(anchor("games-", "#"), "games-_");
    }
}
