//! Owns the profile panel: display name and email (`PATCH /v1/me/profile`).

use crate::api;
use crate::components::{use_step_up_gate, OutcomeLine, StepUpGuard};
use crate::hooks::{use_busy, use_outcome};
use crate::i18n::use_i18n;
use crate::models::ProfileUpdate;
use crate::state::use_session;
use dioxus::prelude::*;
use inkstone_ui::{Avatar, Button, Hint, Size, Tone};
#[component]
pub(crate) fn ProfilePanel(name: String, tier: String) -> Element {
    let session = use_session();
    let i18n = use_i18n();
    let api = api::use_api();
    let gate = use_step_up_gate();
    let busy = use_busy();
    let mut outcome = use_outcome();
    let mut username = use_signal(|| name.clone());
    let mut email = use_signal(String::new);

    // Through the gate, so a `403` is answered once and the save the reader asked for runs on
    // its own afterwards.
    let save = move |_| {
        gate.attempt(move || {
            let new_username = username.peek().trim().to_owned();
            let new_email = email.peek().trim().to_owned();
            if new_username.is_empty() && new_email.is_empty() {
                outcome.set(Some(Err(i18n.t("account.profile.nothingToSave"))));
                return;
            }
            let changing_email = !new_email.is_empty();
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            // The elevation the server demands. Absent is not a refusal here: the `403` is what
            // opens the prompt, which keeps the policy on the server where it belongs.
            let client = gate.client(api);
            spawn(async move {
                let update = ProfileUpdate {
                    username: (!new_username.is_empty()).then_some(new_username),
                    email: changing_email.then_some(new_email),
                };
                match client.patch_profile().body(update).send().await {
                    Ok(response) => {
                        let profile = response.into_inner();
                        // Reflect the server's canonical value everywhere the name appears; no
                        // relog.
                        username.set(profile.username.clone());
                        session.set_display_name(profile.username);
                        email.set(String::new());
                        outcome.set(Some(Ok(if changing_email {
                            // An address change revokes every session server-side, so say so:
                            // the next request will fail and the user should know why.
                            i18n.t("account.profile.emailChanged")
                        } else {
                            i18n.t("account.profile.updated")
                        })));
                    }
                    Err(e) => {
                        // `403` means "confirm it is you", not "you may not". Reporting the raw
                        // problem would tell a reader entitled to rename themselves that their
                        // privileges are insufficient.
                        if !gate.refused(api::Refusal::of(&e)) {
                            outcome.set(Some(Err(api::friendly_error(i18n, e))));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    let current_name = username.read().clone();
    rsx! {
        div { class: "ik-panel", style: "max-width:560px;",
            div { class: "ik-flex", style: "margin-bottom:16px;",
                Avatar {
                    name: current_name.clone(),
                    size: Size::Lg,
                    decorative: true,
                    style: "width:56px;height:56px;font-size:22px;",
                }
                div {
                    div { style: "font-family:var(--font-display);font-size:20px;font-weight:700;",
                        "{current_name}"
                    }
                    Hint { size: Size::Sm, class: "ik-mono", "{tier}" }
                }
            }
            div { class: "ik-field",
                label { r#for: "tv-profile-name", {i18n.t("account.profile.displayName")} }
                input {
                    id: "tv-profile-name",
                    class: "ik-input",
                    value: "{current_name}",
                    oninput: move |e| username.set(e.value()),
                }
            }
            div { class: "ik-field",
                label { r#for: "tv-profile-email", {i18n.t("auth.field.email")} }
                input {
                    id: "tv-profile-email",
                    class: "ik-input",
                    r#type: "email",
                    placeholder: i18n.t("account.profile.emailPlaceholder"),
                    value: "{email}",
                    oninput: move |e| email.set(e.value()),
                }
            }
            // No password field here: it would defend against the wrong attacker. Whoever stole the
            // session to get here is, more often than not, whoever phished the password to open it.
            // The prompt below asks for the second factor instead, and only once the server has
            // said it needs one.
            StepUpGuard { gate }
            OutcomeLine { outcome: outcome.read().clone() }
            Button {
                tone: Tone::Primary,
                style: "margin-top:12px;",
                disabled: busy.is_busy(),
                on_click: save,
                if busy.is_busy() {
                {i18n.t("common.saving")}
                } else {
                {i18n.t("account.profile.save")}
                }
            }
        }
    }
}
