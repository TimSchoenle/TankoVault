//! Owns the read-only displays: meters, stat tiles, page headings, live and run-state marks and
//! code blocks.

use crate::skin::{use_skin, Flag, Part, Variant};
use crate::tone::{Size, Tone};
use dioxus::prelude::*;

/// One filled run of a [`Meter`]: its share of the track in percent and the tone it is drawn in.
#[derive(Clone, PartialEq, Debug)]
pub struct MeterSegment {
    /// The share of the track, 0 to 100. Clamped when drawn.
    pub percent: f64,
    /// The colour the run is drawn in.
    pub tone: Tone,
}

/// The width a segment is drawn at, clamped to the track.
fn width(percent: f64) -> f64 {
    if percent.is_finite() {
        percent.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

/// A horizontal progress or proportion bar.
///
/// `percent` draws one fill; `segments` draws several side by side (done and failed, so a run
/// where every task failed does not read as a full bar). With neither, the bar is indeterminate:
/// work is happening that the caller cannot measure.
#[component]
pub fn Meter(
    #[props(default)] percent: Option<f64>,
    #[props(default)] segments: Vec<MeterSegment>,
    /// The tone of the single fill `percent` draws.
    #[props(default)]
    tone: Tone,
    /// The accessible name. Without it the bar is decorative: the number is written beside it.
    #[props(default)]
    label: Option<String>,
    /// `Size::Sm` draws the thin track.
    #[props(default)]
    size: Size,
    #[props(default)] class: String,
    #[props(default)] style: Option<String>,
) -> Element {
    let skin = use_skin();
    let segments = match percent {
        Some(percent) => vec![MeterSegment { percent, tone }],
        None => segments,
    };
    let indeterminate = segments.is_empty();
    let class = skin.class_with(
        Part::Meter,
        &[
            Variant::Size(size),
            Variant::flag(indeterminate, Flag::Busy),
        ],
        &class,
    );
    let now = segments
        .first()
        .map(|segment| width(segment.percent).round());
    let decorative = label.is_none();
    rsx! {
        div {
            class,
            style: style.unwrap_or_default(),
            role: if decorative { "presentation" } else { "progressbar" },
            "aria-label": label.unwrap_or_default(),
            "aria-valuemin": if decorative || indeterminate { None } else { Some("0") },
            "aria-valuemax": if decorative || indeterminate { None } else { Some("100") },
            "aria-valuenow": if decorative { None } else { now.map(|now| now.to_string()) },
            if indeterminate {
                span { class: skin.class(Part::MeterFill, &[]) }
            }
            for segment in segments {
                span {
                    class: skin.class(Part::MeterFill, &[Variant::Tone(segment.tone)]),
                    // The one computed value the bar has; everything else is the stylesheet's.
                    style: "width:{width(segment.percent)}%;",
                }
            }
        }
    }
}

/// A grid of [`StatTile`]s that fills the row.
#[component]
pub fn StatGrid(#[props(default)] class: String, children: Element) -> Element {
    let class = use_skin().class_with(Part::StatGrid, &[], &class);
    rsx! {
        div { class, {children} }
    }
}

/// A headline number: a label, the value, and an optional supporting line.
#[component]
pub fn StatTile(
    label: String,
    value: String,
    #[props(default)] sub: String,
    /// The value's colour: `Positive` for a healthy figure, `Accent` or `Caution` for one that
    /// wants attention, `Danger` for a failure.
    #[props(default)]
    tone: Tone,
    /// `Size::Sm` for a row of six where the default would wrap.
    #[props(default)]
    size: Size,
    #[props(default)] class: String,
    /// Content under the value in place of `sub`, for a line with its own markup.
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::StatTile, &[], &class),
            div { class: skin.class(Part::StatLabel, &[]), "{label}" }
            div { class: skin.class(Part::StatValue, &[Variant::Tone(tone), Variant::Size(size)]),
                "{value}"
            }
            if !sub.is_empty() {
                div { class: skin.class(Part::StatSub, &[]), "{sub}" }
            }
            {children}
        }
    }
}

/// A screen's `h1`.
#[component]
pub fn PageTitle(
    #[props(default)] class: String,
    #[props(default)] style: Option<String>,
    children: Element,
) -> Element {
    let class = use_skin().class_with(Part::PageTitle, &[], &class);
    rsx! {
        h1 { class, style: style.unwrap_or_default(), {children} }
    }
}

/// A screen's header: an optional kicker, the title and a supporting line on the left, its
/// primary actions on the right. Wraps on a narrow viewport so the actions drop below the title.
#[component]
pub fn PageHead(
    title: String,
    #[props(default)] kicker: Option<String>,
    #[props(default)] actions: Option<Element>,
    #[props(default)] class: String,
    /// The supporting line under the title.
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::PageHead, &[], &class),
            div { class: skin.class(Part::PageHeadText, &[]),
                if let Some(kicker) = kicker {
                    span { class: skin.class(Part::Kicker, &[]), "{kicker}" }
                }
                h1 { class: skin.class(Part::PageTitle, &[]), "{title}" }
                {children}
            }
            {actions}
        }
    }
}

/// A connection or freshness pill: a dot and a word, pulsing while `on`.
///
/// A polite live region, so a change of state is announced and not left to the dot's colour.
#[component]
pub fn Live(on: bool, label: String, #[props(default)] class: String) -> Element {
    let skin = use_skin();
    rsx! {
        span {
            class: skin.class_with(Part::Live, &[Variant::flag(on, Flag::Active)], &class),
            "aria-live": "polite",
            span { class: skin.class(Part::LiveDot, &[]) }
            "{label}"
        }
    }
}

/// The bare dot of a [`Live`] pill, in the text colour, for a count that is still moving.
#[component]
pub fn LiveDot(#[props(default)] class: String) -> Element {
    let class = use_skin().class_with(Part::LiveDot, &[Variant::Size(Size::Sm)], &class);
    rsx! {
        span { class, "aria-hidden": "true" }
    }
}

/// The run-state mark: a hollow ring while a run is queued or going, filled once it has settled.
///
/// The tone is health, never identity: `Positive` running or done, `Danger` failed, `Neutral`
/// queued or cancelled. The state's name goes in `label`; shape and colour are not the only cue.
#[component]
pub fn RunRing(
    #[props(default)] tone: Tone,
    #[props(default = false)] settled: bool,
    #[props(default)] label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let class = use_skin().class_with(
        Part::Ring,
        &[Variant::Tone(tone), Variant::flag(settled, Flag::Settled)],
        &class,
    );
    let decorative = label.is_none();
    rsx! {
        span {
            class,
            role: if decorative { "presentation" } else { "img" },
            "aria-label": label.clone().unwrap_or_default(),
            title: label.unwrap_or_default(),
        }
    }
}

/// Preformatted text in the monospace face, scrolled in place.
///
/// `wrap` breaks long lines instead of scrolling sideways and caps the height, for a document
/// read rather than edited. `action` sits above the block's trailing edge (a copy button: the kit
/// has no clipboard access of its own).
#[component]
pub fn CodeBlock(
    text: String,
    #[props(default = false)] wrap: bool,
    #[props(default)] action: Option<Element>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    let class = skin.class_with(Part::CodeBlock, &[Variant::flag(wrap, Flag::Wrap)], &class);
    match action {
        Some(action) => rsx! {
            div { class: skin.class(Part::CodeBlockWrap, &[]),
                div { class: skin.class(Part::CodeBlockAction, &[]), {action} }
                pre { class, "{text}" }
            }
        },
        None => rsx! {
            pre { class, "{text}" }
        },
    }
}

/// An editable monospace block, such as a JSON configuration. Controlled.
#[component]
pub fn CodeEditor(
    value: String,
    on_input: EventHandler<String>,
    /// The accessible name.
    label: String,
    /// Draws the block as rejected, such as JSON that does not parse.
    #[props(default = false)]
    invalid: bool,
    #[props(default = false)] disabled: bool,
    #[props(default)] class: String,
) -> Element {
    let class = use_skin().class_with(
        Part::CodeBlock,
        &[Variant::flag(invalid, Flag::Err)],
        &class,
    );
    rsx! {
        textarea {
            class,
            spellcheck: "false",
            disabled,
            "aria-label": "{label}",
            "aria-invalid": if invalid { "true" } else { "false" },
            value: "{value}",
            oninput: move |event| on_input.call(event.value()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::width;

    /// A segment computed from a zero total (`0.0 / 0.0`) is NaN, and `width:NaN%` is dropped
    /// by the browser, which then draws the span at its content width instead of empty.
    #[test]
    fn widths_clamp_to_the_track() {
        assert!((width(f64::NAN) - 0.0).abs() < f64::EPSILON);
        assert!((width(140.0) - 100.0).abs() < f64::EPSILON);
        assert!((width(-3.0) - 0.0).abs() < f64::EPSILON);
        assert!((width(42.5) - 42.5).abs() < f64::EPSILON);
    }
}
