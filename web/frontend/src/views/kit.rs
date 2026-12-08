//! Owns the component gallery at `/kit`: every kit part in each tone and size, drawn once per
//! theme through the real skin. Debug builds only; a release build answers the route as a 404.
//!
//! Each theme column carries its own `data-theme` and `data-accent`, which the token sheet's bare
//! attribute selectors honour on any element, so the three themes render side by side in one
//! page. The copy is English on purpose: this is a developer fixture, not a reader's screen.

use dioxus::prelude::*;
use inkstone_ui::{
    button_class, cover_card_class, AlphaDivider, AlphaIndex, AlphaLetter, Avatar, Badge,
    Breadcrumbs, Button, Callout, Checkbox, Chip, CodeBlock, CoverArt, CoverCardContent, Crumb,
    DangerRow, DangerZone, EmptyBox, Hint, InlineConfirm, Live, LiveDot, Menu, MenuEntry, Meter,
    MeterSegment, PageTitle, Pager, PagerLabels, Pill, PointStrip, Row, RunRing, SegControl, Sheet,
    SheetPlacement, Size, Skeleton, Stack, StatGrid, StatTile, StatusDot, Switch, TextInput,
    Timeline, TimelineEntry, Toast, ToastDismiss, ToastRegion, Tone, Tooltip, TypeToConfirm,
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
                    Gallery { theme: (*theme).to_owned() }
                }
            }
        }
    }
}

/// One theme's worth of parts. `theme` keeps element ids unique across the columns.
#[component]
fn Gallery(theme: String) -> Element {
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
            Composites { theme: theme.clone() }
            Group { title: "Empty and loading",
                EmptyBox { message: "Nothing here yet.".to_owned(), compact: true }
                Skeleton { height: 24 }
                Hint { size: Size::Sm, "Hint text, small." }
            }
        }
    }
}

/// The overlays, navigation and composites, split from [`Gallery`] to keep each component short.
#[component]
fn Composites(theme: String) -> Element {
    let mut menu_open = use_signal(|| false);
    let mut sheet_open = use_signal(|| false);
    let mut sheet_opener = use_signal(|| None::<std::rc::Rc<MountedData>>);
    let mut armed = use_signal(|| false);
    let mut point = use_signal(|| Some(5_usize));
    // Ids, not a count: a dismiss has to remove its own toast, not the last one.
    let mut toasts = use_signal(|| vec![0_usize]);
    let mut next_toast = use_signal(|| 1_usize);
    rsx! {
        Stack {
            Group { title: "Breadcrumbs",
                Breadcrumbs { label: "Breadcrumb".to_owned(),
                    Crumb { a { href: "#", "Console" } }
                    Crumb { a { href: "#", "Providers" } }
                    Crumb { current: true, "mangadex" }
                }
            }
            Group { title: "Menu and sheet",
                Row { wrap: true,
                    div { class: "ik-kit-anchor",
                        Button { expanded: menu_open(), on_click: move |_| menu_open.toggle(), "Open menu" }
                        if menu_open() {
                            Menu {
                                label: "Row actions".to_owned(),
                                entries: vec![
                                    MenuEntry::new("Move to Reading"),
                                    MenuEntry::new("Mark all read"),
                                    MenuEntry { danger: true, separated: true, ..MenuEntry::new("Remove") },
                                ],
                                on_select: move |_| menu_open.set(false),
                                on_close: move |()| menu_open.set(false),
                            }
                        }
                    }
                    Button {
                        on_mounted: move |event: MountedEvent| sheet_opener.set(Some(event.data())),
                        on_click: move |_| sheet_open.set(true),
                        "Open sheet"
                    }
                }
                if sheet_open() {
                    Sheet {
                        label: "Settings".to_owned(),
                        title: "Settings".to_owned(),
                        close_label: "Close".to_owned(),
                        close_icon: rsx! { "×" },
                        placement: SheetPlacement::Center,
                        on_close: move |()| {
                            sheet_open.set(false);
                            if let Some(opener) = sheet_opener.peek().clone() {
                                spawn(async move {
                                    let _ = opener.set_focus(true).await;
                                });
                            }
                        },
                        Hint { "A sheet holds a set of controls rather than asking one question." }
                    }
                }
            }
            Group { title: "Danger zone",
                DangerZone {
                    if armed() {
                        InlineConfirm {
                            title: "Blocklist".to_owned(),
                            body: "Stops every scan of this source until it is lifted.".to_owned(),
                            cta: "Blocklist".to_owned(),
                            cancel_label: "Cancel".to_owned(),
                            on_cancel: move |()| armed.set(false),
                            on_confirm: move |()| armed.set(false),
                        }
                    } else {
                        DangerRow {
                            title: "Blocklist".to_owned(),
                            body: "Stops every scan of this source until it is lifted.".to_owned(),
                            Button { size: Size::Xs, on_click: move |_| armed.set(true), "Blocklist" }
                        }
                    }
                    TypeToConfirm {
                        title: "Delete".to_owned(),
                        body: "Removes 1,204 series and 88,310 chapters.".to_owned(),
                        expect: "mangadex".to_owned(),
                        cta: "Delete".to_owned(),
                        prompt: "Type".to_owned(),
                        input_label: "Type mangadex to confirm".to_owned(),
                        on_confirm: move |()| {},
                    }
                }
            }
            Group { title: "Timeline",
                Timeline {
                    TimelineEntry { what: "merged".to_owned(), " · 2 h ago · operator" }
                    TimelineEntry { what: "flagged".to_owned(), " · yesterday · title mismatch" }
                }
                PointStrip {
                    label: "Snapshots".to_owned(),
                    points: (1..=9).map(|day| format!("1 Mar + {day}d")).collect::<Vec<_>>(),
                    selected: point(),
                    start_label: "1 Mar".to_owned(),
                    end_label: "10 Mar".to_owned(),
                    on_select: move |index| point.set(Some(index)),
                }
            }
            Group { title: "Cover card",
                div { class: "ik-kit-covers",
                    div { class: cover_card_class(),
                        CoverCardContent {
                            cover: rsx! { CoverArt { src: None, alt: "Moonlit Archive".to_owned(), fallback: "M".to_owned() } },
                            title: "Moonlit Archive".to_owned(),
                            Hint { size: Size::Sm, "Manga · Ongoing" }
                        }
                    }
                    div { class: cover_card_class(),
                        CoverCardContent {
                            cover: rsx! { CoverArt { src: Some("data:,broken".to_owned()), alt: "A title long enough to wrap onto a second line".to_owned(), fallback: "A".to_owned() } },
                            title: "A title long enough to wrap onto a second line".to_owned(),
                            badge: rsx! { Pill { tone: Tone::Danger, class: "ik-kit-badge", "18+" } },
                        }
                    }
                }
            }
            Group { title: "Tooltip and toast",
                Row { wrap: true,
                    Tooltip { id: format!("kit-tip-{theme}"), text: "Copies the address to the clipboard.".to_owned(),
                        button {
                            class: button_class(Tone::Neutral, Size::Md, false),
                            r#type: "button",
                            "aria-describedby": "kit-tip-{theme}",
                            "Copy"
                        }
                    }
                    Button {
                        on_click: move |_| {
                            let id = next_toast();
                            next_toast += 1;
                            toasts.write().push(id);
                        },
                        "Add toast"
                    }
                }
                ToastRegion { label: "Notifications".to_owned(), class: "ik-kit-toasts",
                    for id in toasts() {
                        Toast {
                            key: "{id}",
                            tone: if id % 2 == 0 { Tone::Positive } else { Tone::Danger },
                            dismiss: ToastDismiss {
                                label: "Dismiss".to_owned(),
                                on_dismiss: EventHandler::new(move |()| toasts.write().retain(|&kept| kept != id)),
                            },
                            dismiss_icon: rsx! { "×" },
                            if id % 2 == 0 { "Saved." } else { "Could not reach the server." }
                        }
                    }
                }
            }
            Group { title: "Alpha index",
                AlphaIndex {
                    label: "Jump to letter".to_owned(),
                    id_prefix: format!("kit-alpha-{theme}-"),
                    current: "B".to_owned(),
                    letters: ["#", "A", "B", "C", "D", "E"]
                        .iter()
                        .map(|letter| AlphaLetter {
                            letter: (*letter).to_owned(),
                            present: ALPHA_PRESENT.contains(letter),
                        })
                        .collect::<Vec<_>>(),
                }
                // One divider per present letter, under the index's own prefix, so every link
                // has a target and the three theme columns do not share ids.
                for letter in ALPHA_PRESENT {
                    AlphaDivider { key: "{letter}", letter: letter.to_owned(), id_prefix: format!("kit-alpha-{theme}-") }
                }
            }
        }
    }
}

/// The gallery index's letters that have a divider to jump to.
const ALPHA_PRESENT: [&str; 3] = ["A", "B", "C"];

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
