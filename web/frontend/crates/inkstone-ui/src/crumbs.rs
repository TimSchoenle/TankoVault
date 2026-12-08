//! Owns the breadcrumb trail.

use crate::skin::{use_skin, Part};
use dioxus::prelude::*;

/// Where a screen sits in a hierarchy, as a `nav` landmark of [`Crumb`]s.
///
/// Router-agnostic: each crumb's link is the host's own element, passed as its children.
#[component]
pub fn Breadcrumbs(
    /// The landmark's accessible name: "Breadcrumb".
    label: String,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        nav { class: skin.class_with(Part::Breadcrumbs, &[], &class), "aria-label": "{label}",
            ol { {children} }
        }
    }
}

/// One step of [`Breadcrumbs`]. The `current` one is the screen itself and is not a link.
#[component]
pub fn Crumb(#[props(default = false)] current: bool, children: Element) -> Element {
    let skin = use_skin();
    rsx! {
        li { class: skin.class(Part::Crumb, &[]),
            if current {
                span { "aria-current": "page", {children} }
            } else {
                {children}
            }
        }
    }
}
