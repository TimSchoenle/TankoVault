//! Owns the app's two-tier confirmation: the kit's [`inkstone_ui::InlineConfirm`] and
//! [`inkstone_ui::TypeToConfirm`] with their fixed wording supplied from the catalogue.

use crate::i18n::use_i18n;
use dioxus::prelude::*;

/// A reversible destructive action: state the consequence, ask once more, act.
#[component]
pub(crate) fn InlineConfirm(
    title: String,
    body: String,
    cta: String,
    busy: bool,
    on_cancel: EventHandler<()>,
    on_confirm: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        inkstone_ui::InlineConfirm {
            title,
            body,
            cta,
            cancel_label: i18n.t("common.cancel"),
            busy,
            on_cancel,
            on_confirm,
        }
    }
}

/// An irreversible destructive action, gated on typing the exact identifier.
#[component]
pub(crate) fn TypeToConfirm(
    title: String,
    /// What will actually be destroyed, with real counts.
    body: String,
    /// The exact string the operator has to type.
    expect: String,
    cta: String,
    busy: bool,
    on_confirm: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        inkstone_ui::TypeToConfirm {
            title,
            body,
            input_label: i18n.args("console.confirm.label", &[("value", &expect)]),
            expect,
            cta,
            prompt: i18n.t("console.confirm.type"),
            placeholder: i18n.t("console.confirm.placeholder"),
            busy,
            on_confirm,
        }
    }
}
