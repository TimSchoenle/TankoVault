//! Owns the screen a reader lands on after asking for their account to be erased: static, because
//! their session is already revoked and nothing authenticated would answer.

use dioxus::prelude::*;
use inkstone_ui::{button_class, EmptyBox, Size, Tone};

/// Says the account is frozen and being erased. Calls no endpoint.
#[component]
pub(crate) fn ErasureInProgress() -> Element {
    let i18n = crate::i18n::use_i18n();
    rsx! {
        h1 { class: "ik-page-title", {i18n.t("erasure.title")} }
        EmptyBox {
            message: format!("{} {}", i18n.t("erasure.body"), i18n.t("erasure.anilist")),
            action: rsx! {
                Link { to: crate::Route::Home {}, class: button_class(Tone::Primary, Size::Md, false), {i18n.t("erasure.home")} }
            },
        }
    }
}
