//! Owns the transient notes: the tooltip and the toast.
//!
//! Neither uses a portal: the kit has none (see [`crate::Modal`]). A tooltip is positioned
//! against its trigger, so an ancestor with `overflow: hidden` clips it; a toast region is
//! `position: fixed`, which escapes every ancestor but one with a `transform`.

use crate::skin::{use_skin, Flag, Part, Variant};
use crate::tone::Tone;
use dioxus::prelude::*;

/// A short description shown above its trigger on hover and on keyboard focus.
///
/// The trigger is the children; give its focusable element `aria-describedby` set to `id`, so
/// the text is read out and not only seen. The bubble stays up while the pointer moves onto it,
/// and `Escape` hides it until the pointer or focus leaves (WCAG 1.4.13). `Escape` only reaches
/// it while focus is inside the trigger: a tooltip shown by hover alone, with focus elsewhere,
/// needs a document-level key listener the kit does not have.
#[component]
pub fn Tooltip(
    text: String,
    /// The bubble's element id, for the trigger's `aria-describedby`.
    id: String,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let skin = use_skin();
    let mut dismissed = use_signal(|| false);
    rsx! {
        span {
            class: skin.class_with(Part::Tooltip, &[Variant::flag(dismissed(), Flag::Muted)], &class),
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    dismissed.set(true);
                }
            },
            onmouseleave: move |_| dismissed.set(false),
            onfocusout: move |_| dismissed.set(false),
            {children}
            span { class: skin.class(Part::TooltipBubble, &[]), id: "{id}", role: "tooltip", "{text}" }
        }
    }
}

/// The fixed corner a page's toasts stack in, newest last. A polite live region, so a toast is
/// announced when it is added.
#[component]
pub fn ToastRegion(
    /// The region's accessible name: "Notifications".
    label: String,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let class = use_skin().class_with(Part::ToastRegion, &[], &class);
    rsx! {
        div { class, role: "status", "aria-live": "polite", "aria-label": "{label}", {children} }
    }
}

/// A [`Toast`]'s dismiss button: the handler and its accessible name, which cannot be given apart.
#[derive(Clone, PartialEq)]
pub struct ToastDismiss {
    label: String,
    on_dismiss: EventHandler<()>,
}

impl ToastDismiss {
    /// A dismiss button named `label` ("Dismiss") that calls `on_dismiss`; removing the toast is
    /// the host's job. `None` when `label` is blank, since the button would have no name.
    #[must_use]
    pub fn new(label: impl Into<String>, on_dismiss: EventHandler<()>) -> Option<Self> {
        usable_label(&label.into()).map(|label| Self { label, on_dismiss })
    }
}

/// `label` trimmed, or `None` when nothing is left to name a control with.
fn usable_label(label: &str) -> Option<String> {
    let trimmed = label.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// One toast in a [`ToastRegion`]. The kit keeps no timer: how long a toast stays is the host's
/// call, and a toast that carries an action should stay until it is dismissed.
#[component]
pub fn Toast(
    #[props(default)] tone: Tone,
    /// With it, a dismiss button is drawn.
    #[props(default)]
    dismiss: Option<ToastDismiss>,
    /// The dismiss button's glyph: the kit has no icon set.
    #[props(default)]
    dismiss_icon: Option<Element>,
    #[props(default)] class: String,
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::Toast, &[Variant::Tone(tone)], &class),
            div { class: skin.class(Part::ToastBody, &[]), {children} }
            if let Some(ToastDismiss { label, on_dismiss }) = dismiss {
                button {
                    class: skin.class(Part::ToastDismiss, &[]),
                    r#type: "button",
                    "aria-label": "{label}",
                    onclick: move |_| on_dismiss.call(()),
                    {dismiss_icon}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::usable_label;

    /// A blank label once drew a dismiss button with no accessible name.
    #[test]
    fn blank_dismiss_label_is_refused() {
        assert_eq!(usable_label(""), None);
        assert_eq!(usable_label("  \t"), None);
        assert_eq!(usable_label(" Dismiss ").as_deref(), Some("Dismiss"));
    }
}
