//! Owns the timelines: the vertical event log and the horizontal point strip.

use crate::skin::{use_skin, Flag, Part, Variant};
use dioxus::prelude::*;

/// A vertical log of events, newest first, in the monospace face.
#[component]
pub fn Timeline(#[props(default)] class: String, children: Element) -> Element {
    let class = use_skin().class_with(Part::Timeline, &[], &class);
    rsx! {
        div { class, role: "list", {children} }
    }
}

/// One event of a [`Timeline`]: what happened, in the text colour, then its details.
#[component]
pub fn TimelineEntry(
    what: String,
    /// When, who and why, each led by its own separator.
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class(Part::TimelineEntry, &[]), role: "listitem",
            span { class: skin.class(Part::TimelineWhat, &[]), "{what}" }
            {children}
        }
    }
}

/// A horizontal strip of evenly spaced points, one selectable, with a label under each end.
///
/// For a series of snapshots: each point is a button named by its label, the chosen one is
/// pressed, and choosing calls `on_select` with its index.
#[component]
pub fn PointStrip(
    /// Each point's accessible name, oldest first.
    points: Vec<String>,
    #[props(default)] selected: Option<usize>,
    on_select: EventHandler<usize>,
    /// The group's accessible name.
    label: String,
    #[props(default)] start_label: Option<String>,
    #[props(default)] end_label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::PointStrip, &[], &class), role: "group", "aria-label": "{label}",
            div { class: skin.class(Part::PointTrack, &[]),
                for (index , name) in points.into_iter().enumerate() {
                    button {
                        key: "{index}",
                        class: skin.class(Part::Point, &[Variant::flag(selected == Some(index), Flag::Selected)]),
                        r#type: "button",
                        title: "{name}",
                        "aria-label": "{name}",
                        "aria-pressed": if selected == Some(index) { "true" } else { "false" },
                        onclick: move |_| on_select.call(index),
                    }
                }
            }
            if start_label.is_some() || end_label.is_some() {
                div { class: skin.class(Part::PointEnds, &[]),
                    span { {start_label.unwrap_or_default()} }
                    span { {end_label.unwrap_or_default()} }
                }
            }
        }
    }
}
