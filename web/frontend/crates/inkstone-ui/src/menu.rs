//! Owns the anchored popover menu and the transparent layer that closes it.

use crate::skin::{use_skin, Flag, Part, Variant};
use crate::tone::Tone;
use dioxus::prelude::*;
use std::rc::Rc;

/// One entry of a [`Menu`].
#[derive(Clone, PartialEq, Debug, Default)]
pub struct MenuEntry {
    /// What the entry says.
    pub label: String,
    /// Destroys or removes something: drawn in the danger ink.
    pub danger: bool,
    /// Starts a new group: a rule is drawn above it.
    pub separated: bool,
    /// `Some` makes the entry one choice of a set (`menuitemradio`), ticked when `true`.
    pub checked: Option<bool>,
    /// A trailing glyph, such as the tick of the chosen entry.
    pub trailing: Option<Element>,
}

impl MenuEntry {
    /// A plain entry.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }
}

/// A full-viewport layer that catches the click closing a popover, without dimming the page.
///
/// A layer and not a document-level listener: it closes on an outside click without reaching
/// outside this subtree, and stops that click landing on whatever is underneath.
#[component]
pub fn MenuCatch(on_close: EventHandler<()>, #[props(default)] class: String) -> Element {
    let class = use_skin().class_with(Part::MenuCatch, &[], &class);
    rsx! {
        div {
            class,
            "aria-hidden": "true",
            onclick: move |event| {
                event.stop_propagation();
                on_close.call(());
            },
        }
    }
}

/// A popover list of actions, anchored by the host to a `position: relative` parent.
///
/// The first entry takes focus on open, the arrow keys move it and wrap, `Escape` closes, and so
/// does a click outside (see [`MenuCatch`]). Choosing an entry calls `on_select` with its index;
/// closing afterwards is the host's call.
#[component]
pub fn Menu(
    entries: Vec<MenuEntry>,
    on_select: EventHandler<usize>,
    on_close: EventHandler<()>,
    /// The accessible name.
    #[props(default)]
    label: Option<String>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    let mut cursor = use_signal(|| 0usize);
    let mut handles = use_signal(Vec::<Option<Rc<MountedData>>>::new);
    let count = entries.len();

    let mut move_cursor = move |to: usize| {
        cursor.set(to);
        if let Some(Some(handle)) = handles.read().get(to).cloned() {
            spawn(async move {
                // Best-effort: a refused focus call (a node detached mid-close) is not worth
                // surfacing.
                let _ = handle.set_focus(true).await;
            });
        }
    };

    rsx! {
        MenuCatch { on_close }
        div {
            class: skin.class_with(Part::Menu, &[], &class),
            role: "menu",
            "aria-label": label.unwrap_or_default(),
            onclick: move |event| event.stop_propagation(),
            onkeydown: move |event| {
                if count == 0 {
                    return;
                }
                match event.key() {
                    Key::ArrowDown => {
                        event.prevent_default();
                        move_cursor((*cursor.peek() + 1) % count);
                    }
                    Key::ArrowUp => {
                        event.prevent_default();
                        move_cursor((*cursor.peek() + count - 1) % count);
                    }
                    Key::Escape => {
                        event.prevent_default();
                        on_close.call(());
                    }
                    _ => {}
                }
            },
            // The separator is drawn by a group wrapping the entry after it, not emitted as a
            // loop sibling: `rsx!` only allows a `key` on a block's first node, so a conditional
            // divider ahead of the button would leave it unkeyed and the menu rebuilt every render.
            for (index , entry) in entries.into_iter().enumerate() {
                div {
                    key: "{index}",
                    class: skin.class(Part::MenuGroup, &[Variant::flag(entry.separated, Flag::Apart)]),
                    button {
                        class: skin.class(
                            Part::MenuItem,
                            &[if entry.danger { Variant::Tone(Tone::Danger) } else { Variant::None }],
                        ),
                        r#type: "button",
                        role: if entry.checked.is_some() { "menuitemradio" } else { "menuitem" },
                        "aria-checked": entry.checked.map(|on| if on { "true" } else { "false" }),
                        tabindex: if index == *cursor.read() { "0" } else { "-1" },
                        onmounted: move |event| {
                            let mut handles = handles.write();
                            if handles.len() <= index {
                                handles.resize(index + 1, None);
                            }
                            handles[index] = Some(event.data());
                            if index == 0 {
                                let handle = event.data();
                                spawn(async move {
                                    let _ = handle.set_focus(true).await;
                                });
                            }
                        },
                        onclick: move |_| on_select.call(index),
                        "{entry.label}"
                        {entry.trailing}
                    }
                }
            }
        }
    }
}
