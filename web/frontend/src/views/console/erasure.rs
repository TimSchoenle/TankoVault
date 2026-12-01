//! Owns how the console shows an erasure job: its status, whether it is past its request's
//! deadline, each step by level on demand, and the retry of a failed one.

use crate::api;
use crate::components::{use_step_up_gate, StepUpGuard};
use crate::hooks::{use_busy, use_outcome, Reload};
use crate::i18n::use_i18n;
use crate::models::{ErasureJobStatusExt as _, ErasureStepStatusExt as _};
use crate::wire::types::{AdminErasureJob, ErasureJobStatus};
use dioxus::prelude::*;
use inkstone_ui::{Button, Pill, Tone};
use progenitor_client::ResponseValue;

/// One erasure job, as a line under its request or its user. `can_retry` is whether this reader
/// holds both authorities a retry needs.
#[component]
pub(crate) fn ErasureJobLine(job: AdminErasureJob, can_retry: bool, reload: Reload) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let busy = use_busy();
    let gate = use_step_up_gate();
    let mut outcome = use_outcome();
    let mut open = use_signal(|| false);
    let id = job.id;
    let status = i18n.t(job.status.label_key());
    let failed = job.status == ErasureJobStatus::Failed;

    let steps = use_resource(move || {
        let client = api.client();
        let wanted = *open.read();
        async move {
            if !wanted {
                return Ok(Vec::new());
            }
            client
                .get_erasure_job()
                .id(id)
                .send()
                .await
                .map(ResponseValue::into_inner)
                .map(|job| job.steps)
                .map_err(|e| api::friendly_error(i18n, e))
        }
    });

    let retry = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                match client.retry_erasure_job().id(id).send().await {
                    Ok(_) => {
                        outcome.set(Some(Ok(i18n.t("console.erasure.retried"))));
                        reload.bump();
                    }
                    Err(e) => {
                        if !gate.refused(api::Refusal::of(&e)) {
                            outcome.set(Some(Err(api::guarded_error(i18n, e))));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    rsx! {
        div { class: "ik-mono ik-muted", style: "font-size:11px;margin-top:2px;",
            {i18n.args("console.erasure.line", &[("status", &status)])}
            if job.overdue {
                " "
                Pill { tone: Tone::Accent, {i18n.t("console.erasure.overdue")} }
            }
            if let Some(error) = job.error.clone() {
                " · {error}"
            }
            " · "
            a {
                href: "#",
                onclick: move |e| {
                    e.prevent_default();
                    let next = !*open.peek();
                    open.set(next);
                },
                if *open.read() {
                    {i18n.t("console.erasure.hideSteps")}
                } else {
                    {i18n.t("console.erasure.showSteps")}
                }
            }
        }
        if *open.read() {
            match &*steps.read() {
                Some(Ok(list)) => rsx! {
                    ul { class: "ik-mono ik-muted", style: "font-size:11px;margin:4px 0 0 16px;",
                        for step in list.iter().cloned() {
                            li {
                                {i18n.args(
                                    "console.erasure.stepLine",
                                    &[
                                        ("phase", &step.phase),
                                        ("section", step.section.as_deref().unwrap_or("")),
                                        ("level", &step.level.to_string()),
                                        ("status", &i18n.t(step.status.label_key())),
                                    ],
                                )}
                                if step.attempts > 1 {
                                    " · "
                                    {i18n.args("console.erasure.attempts", &[("n", &step.attempts.to_string())])}
                                }
                                if let Some(error) = step.error.clone() {
                                    " · {error}"
                                }
                            }
                        }
                    }
                },
                Some(Err(message)) => rsx! {
                    div { class: "ik-muted", style: "font-size:11px;", "{message}" }
                },
                None => rsx! {},
            }
        }
        if failed && can_retry {
            StepUpGuard { gate, intro: Some(i18n.t("console.stepUp.intro")) }
            crate::components::OutcomeLine { outcome: outcome.read().clone() }
            div { style: "margin-top:6px;",
                Button { disabled: busy.is_busy(), on_click: retry, {i18n.t("console.erasure.retry")} }
            }
        }
    }
}
