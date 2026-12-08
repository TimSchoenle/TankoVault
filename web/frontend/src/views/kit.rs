//! Owns the component gallery at `/kit`: every kit part in each tone and size, drawn once per
//! theme through the real skin. Debug builds only; a release build answers the route as a 404.
//!
//! Each theme column carries its own `data-theme` and `data-accent`, which the token sheet's bare
//! attribute selectors honour on any element, so the three themes render side by side in one
//! page. The copy is English on purpose: this is a developer fixture, not a reader's screen.

use dioxus::prelude::*;
use inkstone_ui::{
    Avatar, Badge, Button, Callout, Checkbox, Chip, CodeBlock, EmptyBox, Hint, Live, LiveDot,
    Meter, MeterSegment, PageTitle, Pager, PagerLabels, Pill, Row, RunRing, SegControl, Size,
    Skeleton, Stack, StatGrid, StatTile, StatusDot, Switch, TextInput, Tone,
};

/// The themes the token sheet declares, as `(data-theme, name)`.
const THEMES: [(&str, &str); 3] = [
    ("dark", "Inkstone Dark"),
    ("light", "Warm Paper"),
    ("contrast", "Ink Contrast"),
];
/// The accents the token sheet declares.
const ACCENTS: [&str; 5] = ["vermilion", "amber", "jade", "azure", "amethyst"];
/// Every built-in tone with its name.
const TONES: [(Tone, &str); 8] = [
    (Tone::Neutral, "Neutral"),
    (Tone::Primary, "Primary"),
    (Tone::Accent, "Accent"),
    (Tone::Danger, "Danger"),
    (Tone::Positive, "Positive"),
    (Tone::Caution, "Caution"),
    (Tone::Ghost, "Ghost"),
    (Tone::Bare, "Bare"),
];
const SIZES: [(Size, &str); 3] = [(Size::Md, "Md"), (Size::Sm, "Sm"), (Size::Xs, "Xs")];

#[component]
pub(crate) fn KitGallery() -> Element {
    if !cfg!(debug_assertions) {
        return rsx! {
            crate::views::NotFound { segments: vec!["kit".to_owned()] }
        };
    }
    let mut accent = use_signal(|| ACCENTS[0].to_owned());
    rsx! {
        PageTitle { "Inkstone components" }
        Hint { below: inkstone_ui::Gap::Md,
            "Every part, tone and size through the default skin, in each theme. Pick an accent to re-tint all three."
        }
        SegControl {
            options: ACCENTS.iter().map(|a| ((*a).to_owned(), (*a).to_owned())).collect(),
            selected: accent.read().clone(),
            on_select: move |value| accent.set(value),
            label: "Accent".to_owned(),
        }
        div { class: "ik-kit-grid",
            for (theme, name) in THEMES {
                section {
                    key: "{theme}",
                    class: "ik-kit-theme",
                    "data-theme": theme,
                    "data-accent": "{accent}",
                    h2 { class: "ik-kit-title", "{name}" }
                    Gallery {}
                }
            }
        }
    }
}

/// One theme's worth of parts.
#[component]
fn Gallery() -> Element {
    let mut switch_on = use_signal(|| true);
    let mut chip_on = use_signal(|| true);
    let mut checked = use_signal(|| true);
    let mut text = use_signal(String::new);
    let mut page = use_signal(|| 4_usize);
    rsx! {
        Stack {
            Group { title: "Button: tone × size",
                for (size, size_name) in SIZES {
                    Row { key: "{size_name}", wrap: true,
                        for (tone, tone_name) in TONES {
                            Button { key: "{tone_name}", tone, size, "{tone_name}" }
                        }
                    }
                }
                Row { wrap: true,
                    Button { tone: Tone::Primary, disabled: true, "Disabled" }
                    Button { tone: Tone::Primary, busy: true, "Busy" }
                }
            }
            Group { title: "Pill and StatusDot",
                Row { wrap: true,
                    for (tone, tone_name) in TONES {
                        Pill { key: "{tone_name}", tone, "{tone_name}" }
                    }
                }
                Row { wrap: true,
                    for (tone, tone_name) in TONES {
                        StatusDot { key: "{tone_name}", label: tone_name.to_owned(), tone }
                    }
                }
            }
            Group { title: "Callout",
                for (tone, tone_name) in [
                    (Tone::Neutral, "Neutral"),
                    (Tone::Accent, "Accent"),
                    (Tone::Danger, "Danger"),
                    (Tone::Caution, "Caution"),
                    (Tone::Positive, "Positive"),
                ] {
                    Callout { key: "{tone_name}", tone, title: tone_name.to_owned(),
                        "A message bar in the {tone_name} tone."
                    }
                }
            }
            Group { title: "Chip, Switch, Checkbox",
                Row { wrap: true,
                    Chip { label: "Active".to_owned(), active: chip_on(), on_toggle: move |()| chip_on.toggle() }
                    Chip { label: "Warn".to_owned(), active: true, warn: true, on_toggle: move |()| {} }
                    Chip { label: "Xs".to_owned(), active: false, size: Size::Xs, on_toggle: move |()| {} }
                }
                Row { wrap: true,
                    Switch { on: switch_on(), label: "Switch".to_owned(), on_toggle: move |on| switch_on.set(on) }
                    Switch { on: switch_on(), label: "Small switch".to_owned(), size: Size::Sm, on_toggle: move |on| switch_on.set(on) }
                    Switch { on: false, label: "Disabled switch".to_owned(), disabled: true, on_toggle: move |_| {} }
                }
                Checkbox {
                    id: "kit-check",
                    label: "Checkbox".to_owned(),
                    checked: checked(),
                    on_toggle: move |on| checked.set(on),
                }
            }
            Group { title: "Badge and Avatar",
                Row { wrap: true,
                    Badge { "3" }
                    Badge { label: "1240".to_owned(), "1.2k" }
                    Avatar { name: "Ada".to_owned(), size: Size::Sm }
                    Avatar { name: "Grace".to_owned() }
                    Avatar { name: "Lin".to_owned(), size: Size::Lg }
                    Avatar { name: "Muted".to_owned(), muted: true }
                }
            }
            Group { title: "Field",
                TextInput {
                    id: "kit-text",
                    label: "Text input".to_owned(),
                    value: text.read().clone(),
                    on_input: move |value| text.set(value),
                    placeholder: "Placeholder".to_owned(),
                    hint: "Help text under the control.".to_owned(),
                }
                TextInput {
                    id: "kit-text-error",
                    label: "With an error".to_owned(),
                    value: String::new(),
                    on_input: move |_| {},
                    error: "Say what failed and how to fix it.".to_owned(),
                }
            }
            Group { title: "Pager",
                Pager {
                    page: page(),
                    pages: 24,
                    labels: PagerLabels {
                        nav: "Pages".to_owned(),
                        prev: "Previous".to_owned(),
                        next: "Next".to_owned(),
                        jump: Some("Go to".to_owned()),
                        of_total: "of 24".to_owned(),
                        go: "Go".to_owned(),
                    },
                    jump_id: "kit-pager",
                    on_page: move |next| page.set(next),
                }
            }
            Group { title: "Meter",
                Meter { percent: 62.0, label: "Downloaded".to_owned() }
                Meter { percent: 30.0, tone: Tone::Positive, size: Size::Sm }
                Meter {
                    segments: vec![
                        MeterSegment { percent: 55.0, tone: Tone::Neutral },
                        MeterSegment { percent: 20.0, tone: Tone::Danger },
                    ],
                }
                Meter { label: "Working".to_owned() }
            }
            Group { title: "Stat tiles",
                StatGrid {
                    StatTile { label: "Series".to_owned(), value: "12,480".to_owned(), sub: "+31 this week".to_owned() }
                    StatTile { label: "Healthy".to_owned(), value: "98%".to_owned(), tone: Tone::Positive }
                    StatTile { label: "Pending".to_owned(), value: "7".to_owned(), tone: Tone::Accent, size: Size::Sm }
                }
            }
            Group { title: "Live and run state",
                Row { wrap: true,
                    Live { on: true, label: "Live".to_owned() }
                    Live { on: false, label: "Paused".to_owned() }
                    span { LiveDot {} " 42" }
                }
                Row { wrap: true,
                    RunRing { tone: Tone::Neutral, label: "Queued".to_owned() }
                    RunRing { tone: Tone::Positive, label: "Running".to_owned() }
                    RunRing { tone: Tone::Positive, settled: true, label: "Done".to_owned() }
                    RunRing { tone: Tone::Danger, settled: true, label: "Failed".to_owned() }
                }
            }
            Group { title: "Code",
                CodeBlock { text: "{\n  \"base_url\": \"https://example.org\"\n}".to_owned(), wrap: true }
            }
            Group { title: "Empty and loading",
                EmptyBox { message: "Nothing here yet.".to_owned(), compact: true }
                Skeleton { height: 24 }
                Hint { size: Size::Sm, "Hint text, small." }
            }
        }
    }
}

/// A titled group of examples.
#[component]
fn Group(title: String, children: Element) -> Element {
    rsx! {
        div { class: "ik-kit-group",
            h3 { class: "ik-kit-label", "{title}" }
            Stack { {children} }
        }
    }
}
