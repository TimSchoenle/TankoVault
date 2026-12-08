//! Owns the application frame: rail, top bar, content, footer and bottom bar as slots.

use crate::skin::{use_skin, Part};
use dioxus::prelude::*;

/// The id the skip link targets; the content section carries it.
const CONTENT_ID: &str = "ik-content";

/// The frame of an app: a rail beside a column of top bar, content and footer, with an optional
/// bottom bar after it.
///
/// Every slot is the host's own component; the frame owns only the grid, the skip link and the
/// content landmark. Below 820px the rail column collapses: a host that hides its rail there and
/// shows a fixed `bottom` bar instead also clears the bar's height from the content. The rail's
/// width, the gutter and any window chrome above the frame are read from `--ik-rail-w`,
/// `--ik-gutter` and `--ik-chrome-h`.
#[component]
pub fn AppShell(
    /// The skip link's text: "Skip to content". The rail is ten or so tab stops ahead of the
    /// content on every screen, so a keyboard reader needs it.
    skip_label: String,
    rail: Element,
    top: Element,
    #[props(default)] footer: Option<Element>,
    /// Rendered after the main column, where a `position: fixed` bar belongs.
    #[props(default)]
    bottom: Option<Element>,
    /// Inline style on the main column, for custom properties every band in it reads.
    #[props(default)]
    main_style: Option<String>,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::AppShell, &[], &class),
            a { class: skin.class(Part::SkipLink, &[]), href: "#{CONTENT_ID}", "{skip_label}" }
            {rail}
            main { class: skin.class(Part::AppMain, &[]), style: main_style.unwrap_or_default(),
                {top}
                section { id: CONTENT_ID, class: skin.class(Part::AppContent, &[]), {children} }
                {footer}
            }
            {bottom}
        }
    }
}
