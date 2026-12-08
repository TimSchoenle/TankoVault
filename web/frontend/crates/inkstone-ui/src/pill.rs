//! Owns the status decorations: the pill, the filter chip and the state dot.

use crate::skin::{use_skin, Flag, Part, Variant};
use crate::tone::{Size, Tone};
use dioxus::prelude::*;

/// A small uppercase status label.
///
/// Decorative by default: the word inside carries the meaning, so nothing is announced twice.
/// Pass `announce` for a pill that is the *only* place a state appears, and it becomes a live
/// `status` region.

#[component]
pub fn Pill(
    #[props(default)] tone: Tone,
    #[props(default)] title: Option<String>,
    #[props(default = false)] announce: bool,
    #[props(default)] class: String,
    #[props(default)] style: Option<String>,
    children: Element,
) -> Element {
    let class = use_skin().class_with(Part::Pill, &[Variant::Tone(tone)], &class);
    rsx! {
        span {
            class,
            style: style.unwrap_or_default(),
            title: title.clone().unwrap_or_default(),
            role: if announce { "status" } else { "" },
            {children}
        }
    }
}

/// A filter chip: a pill-shaped toggle that is part of a set.
#[component]
pub fn Chip(
    #[props(default)] label: String,
    active: bool,
    on_toggle: EventHandler<()>,
    /// Amber styling for a chip that narrows to something exceptional (failures, blocked).
    #[props(default = false)]
    warn: bool,
    #[props(default = false)] disabled: bool,
    #[props(default = Size::Md)] size: Size,
    /// A mark shown before the label, e.g. a type glyph.
    #[props(default)]
    icon: Option<Element>,
) -> Element {
    let class = use_skin().class(
        Part::Chip,
        &[
            Variant::flag(active, Flag::Active),
            Variant::flag(warn, Flag::Warn),
            Variant::Size(size),
        ],
    );
    rsx! {
        button {
            class,
            r#type: "button",
            disabled,
            "aria-pressed": if active { "true" } else { "false" },
            onclick: move |_| on_toggle.call(()),
            {icon}
            "{label}"
        }
    }
}

/// A coloured dot for an inline state, with the state's name as its accessible label.
#[component]
pub fn StatusDot(label: String, #[props(default)] tone: Tone) -> Element {
    let class = use_skin().class(Part::StatusDot, &[Variant::Tone(tone)]);
    rsx! {
        span { class, role: "img", "aria-label": "{label}", title: "{label}" }
    }
}

/// A count on a solid accent fill: unread items, pending reviews.
///
/// The look is the kit's; where it sits is the caller's, through `class` (a nav link pins it to
/// the trailing edge, a tab or a cover tile to a corner). `label` is the full value for the
/// tooltip when `children` is an abbreviation such as "1.2k".
#[component]
pub fn Badge(
    #[props(default)] label: Option<String>,
    /// Hidden from assistive technology when the count is repeated in an accessible label
    /// nearby, as a bottom-bar tab does.
    #[props(default = false)]
    decorative: bool,
    /// A polite live region, for a count pushed while the reader is elsewhere on the page.
    #[props(default = false)]
    announce: bool,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let class = use_skin().class_with(Part::Badge, &[], &class);
    rsx! {
        span {
            class,
            title: label.unwrap_or_default(),
            "aria-hidden": if decorative { "true" } else { "false" },
            "aria-live": if announce { "polite" } else { "off" },
            {children}
        }
    }
}

/// A person's initial, or their picture, in a disc.
///
/// `name` is the accessible label. With no `src` the first letter of `name` is drawn; the disc
/// is jade, or the surface colour when `muted` (a non-staff account in the console).
#[component]
pub fn Avatar(
    name: String,
    #[props(default)] src: Option<String>,
    /// `Size::Sm` for a table row, `Size::Lg` for an inspector or profile header.
    #[props(default)]
    size: Size,
    #[props(default = false)] muted: bool,
    /// Hidden from assistive technology when the name is written beside it.
    #[props(default = false)]
    decorative: bool,
    #[props(default)] class: String,
    #[props(default)] style: Option<String>,
) -> Element {
    let class = use_skin().class_with(
        Part::Avatar,
        &[Variant::Size(size), Variant::flag(muted, Flag::Muted)],
        &class,
    );
    let initial = initial(&name);
    rsx! {
        span {
            class,
            style: style.unwrap_or_default(),
            role: if decorative { "presentation" } else { "img" },
            "aria-label": if decorative { String::new() } else { name.clone() },
            "aria-hidden": if decorative { "true" } else { "false" },
            if let Some(src) = src {
                img { src, alt: "" }
            } else {
                "{initial}"
            }
        }
    }
}

/// The upper-cased first letter of `name`, or `?` for an empty one.
#[must_use]
pub fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

#[cfg(test)]
mod tests {
    use super::initial;

    #[test]
    fn the_initial_is_the_first_letter_upper_cased() {
        assert_eq!(initial("  ada"), "A");
        assert_eq!(initial("ß"), "SS");
        assert_eq!(initial(""), "?");
    }
}
