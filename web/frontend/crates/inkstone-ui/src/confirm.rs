//! Owns the confirmation for destructive actions: the danger zone that frames them,
//! [`InlineConfirm`] for reversible ones and [`TypeToConfirm`] for irreversible ones.

use crate::button::Button;
use crate::layout::Row;
use crate::skin::{use_skin, Part};
use crate::tone::{Gap, Size, Tone};
use dioxus::prelude::*;

/// The bordered frame a screen's destructive actions sit in, one per row.
#[component]
pub fn DangerZone(#[props(default)] class: String, children: Element) -> Element {
    let class = use_skin().class_with(Part::DangerZone, &[], &class);
    rsx! {
        div { class, {children} }
    }
}

/// The title and consequence of a destructive action.
#[component]
fn ConfirmText(title: String, body: String) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class(Part::ConfirmTitle, &[]), "{title}" }
        div { class: skin.class(Part::ConfirmBody, &[]), "{body}" }
    }
}

/// One row of a [`DangerZone`] before it is armed: what the action does, and its button.
#[component]
pub fn DangerRow(
    title: String,
    body: String,
    #[props(default)] class: String,
    /// The action, usually a [`Button`] that arms an [`InlineConfirm`].
    children: Element,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::DangerRow, &[], &class),
            div { class: skin.class(Part::DangerRowText, &[]),
                ConfirmText { title, body }
            }
            {children}
        }
    }
}

/// A reversible destructive action, armed: the consequence, then cancel or confirm.
#[component]
pub fn InlineConfirm(
    title: String,
    body: String,
    cta: String,
    cancel_label: String,
    #[props(default = false)] busy: bool,
    on_cancel: EventHandler<()>,
    on_confirm: EventHandler<()>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    rsx! {
        div { class: skin.class_with(Part::InlineConfirm, &[], &class),
            div { class: skin.class(Part::DangerRowText, &[]),
                ConfirmText { title, body }
            }
            Row { gap: Gap::Sm,
                Button { size: Size::Xs, on_click: move |_| on_cancel.call(()), "{cancel_label}" }
                Button {
                    size: Size::Xs,
                    tone: Tone::Primary,
                    disabled: busy,
                    on_click: move |_| on_confirm.call(()),
                    "{cta}"
                }
            }
        }
    }
}

/// Whether what was typed arms a [`TypeToConfirm`]: the exact identifier, ignoring the
/// whitespace a paste brings along.
fn armed(typed: &str, expect: &str) -> bool {
    !expect.is_empty() && typed.trim() == expect
}

/// An irreversible destructive action, gated on typing the exact identifier.
///
/// The button is genuinely `disabled` until the typed value matches, so it is unreachable by
/// keyboard as well as unclickable: a dimmed-but-live control would be worse than none.
#[component]
pub fn TypeToConfirm(
    title: String,
    /// What will actually be destroyed, with real counts.
    body: String,
    /// The exact string the operator has to type.
    expect: String,
    cta: String,
    /// The words before the identifier: "Type".
    prompt: String,
    /// The input's accessible name.
    input_label: String,
    #[props(default)] placeholder: String,
    #[props(default = false)] busy: bool,
    on_confirm: EventHandler<()>,
    #[props(default)] class: String,
) -> Element {
    let skin = use_skin();
    let mut typed = use_signal(String::new);
    let matches = armed(&typed.read(), &expect);
    rsx! {
        div { class: skin.class_with(Part::DangerGrave, &[], &class),
            ConfirmText { title, body }
            div { class: skin.class(Part::ConfirmRow, &[]),
                span { class: skin.class(Part::ConfirmPrompt, &[]), "{prompt}" }
                span { class: skin.class(Part::ConfirmExpect, &[]), "{expect}" }
                input {
                    class: skin.class(Part::ConfirmInput, &[]),
                    autocomplete: "off",
                    spellcheck: "false",
                    "aria-label": "{input_label}",
                    placeholder: "{placeholder}",
                    value: "{typed}",
                    oninput: move |event| typed.set(event.value()),
                }
                Button {
                    size: Size::Sm,
                    tone: Tone::Primary,
                    disabled: busy || !matches,
                    on_click: move |_| on_confirm.call(()),
                    "{cta}"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::armed;

    /// An empty `expect` (a record whose name failed to load) must not arm the delete on an
    /// empty input.
    #[test]
    fn nothing_typed_never_arms() {
        assert!(!armed("", ""));
        assert!(!armed("  ", ""));
        assert!(armed(" everything ", "everything"));
        assert!(!armed("Everything", "everything"));
    }
}
