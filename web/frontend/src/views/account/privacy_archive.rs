//! Owns the archive card under Privacy & data: start a background export, follow it, download its
//! volumes, and cancel or delete it.

use crate::api;
use crate::components::{
    async_list, use_step_up_gate, OutcomeLine, PanelCard, SkeletonRows, StepUpGate, StepUpGuard,
};
use crate::hooks::{use_busy, use_outcome, use_reload, Outcome, Reload};
use crate::i18n::use_i18n;
use crate::icons::Icon;
use crate::models::ExportJobStatusExt as _;
use crate::state::use_session;
use crate::util::{encode_component, file_size, iso_date};
use crate::wire::types::{ExportJob, ExportJobStatus, ExportVolume};
use dioxus::prelude::*;
use inkstone_ui::{Button, Gap, Hint, Section, Size, Tone};
use progenitor_client::ResponseValue;

/// Wait before the first poll of a running job, and the ceiling it backs off to.
const POLL_MIN_MS: u32 = 2_000;
const POLL_MAX_MS: u32 = 30_000;

/// The wait after one of `wait` milliseconds.
fn next_wait(wait: u32) -> u32 {
    (wait + wait / 2).min(POLL_MAX_MS)
}

/// Prepares the reader's record as an archive and lists the ones already prepared.
#[component]
pub(super) fn ArchiveCard() -> Element {
    let i18n = use_i18n();
    let api = api::use_api();
    let session = use_session();
    let gate = use_step_up_gate();
    let reload = use_reload();
    let busy = use_busy();
    let mut outcome = use_outcome();

    let jobs = use_resource(move || {
        reload.track();
        let client = api.client();
        let authed = session.is_authenticated();
        async move {
            if !authed {
                return Ok(Vec::new());
            }
            client
                .list_export_jobs()
                .send()
                .await
                .map(ResponseValue::into_inner)
                .map_err(|e| api::friendly_error(i18n, e))
        }
    });
    let running = matches!(
        &*jobs.read(),
        Some(Ok(jobs)) if jobs.iter().any(|job| job.status.is_active())
    );

    let start = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                match client.start_export_job().send().await {
                    Ok(_) => {
                        outcome.set(Some(Ok(i18n.t("account.privacy.archive.started"))));
                        reload.bump();
                    }
                    Err(e) => {
                        if !gate.refused(api::Refusal::of(&e)) {
                            outcome.set(Some(Err(api::friendly_error(i18n, e))));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    rsx! {
        PanelCard { icon: Icon::Download, title: i18n.t("account.privacy.archive.title"),
            Hint { below: Gap::Md, {i18n.t("account.privacy.archive.intro")} }
            OutcomeLine { outcome: outcome.read().clone() }
            // One prompt for the card, shared with every row below.
            StepUpGuard { gate }
            Button {
                tone: Tone::Primary,
                style: "margin-top:12px;",
                disabled: busy.is_busy() || running,
                on_click: start,
                {i18n.t("account.privacy.archive.cta")}
            }
            Section { label: i18n.t("account.privacy.archive.mine"), class: "ik-mt-lg",
                {
                    async_list(
                        &jobs,
                        reload,
                        || rsx! { SkeletonRows { count: 2 } },
                        &i18n.t("account.privacy.archive.empty"),
                        |rows| rsx! {
                            for job in rows.iter().cloned() {
                                // Keyed by status too: the row polls into its own state, and a
                                // reload has to replace that.
                                JobRow {
                                    key: "{job.id}-{job.status}",
                                    initial: job,
                                    reload,
                                    gate,
                                    outcome,
                                }
                            }
                        },
                    )
                }
            }
        }
    }
}

/// One export: where it is, its volumes, and the button that ends it.
#[component]
fn JobRow(
    initial: ExportJob,
    reload: Reload,
    gate: StepUpGate,
    outcome: Signal<Outcome>,
) -> Element {
    let i18n = use_i18n();
    let api = api::use_api();
    let busy = use_busy();
    let mut outcome = outcome;
    let id = initial.id;
    let mut current = use_signal(move || initial);

    // Ends with the job: a finished row asks nothing.
    use_future(move || async move {
        let mut wait = POLL_MIN_MS;
        while current.peek().status.is_active() {
            crate::platform::sleep_ms(wait).await;
            wait = next_wait(wait);
            if let Ok(job) = api.client().get_export_job().id(id).send().await {
                let job = job.into_inner();
                let ended = !job.status.is_active();
                current.set(job);
                if ended {
                    reload.bump();
                }
            }
        }
    });

    let end = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                match client.delete_export_job().id(id).send().await {
                    Ok(_) => {
                        // A delete leaves the status as it was, so the key does not change.
                        if let Ok(job) = api.client().get_export_job().id(id).send().await {
                            current.set(job.into_inner());
                        }
                        reload.bump();
                    }
                    Err(e) => {
                        if !gate.refused(api::Refusal::of(&e)) {
                            outcome.set(Some(Err(api::friendly_error(i18n, e))));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    let job = current.read().clone();
    let active = job.status.is_active();
    // A job waiting for its archive has no volumes yet, and must be deletable all the same.
    let deletable = job.status == ExportJobStatus::PartsReady
        || job.volumes.iter().any(|volume| !volume.purged);
    let started = iso_date(Some(&job.created_at)).to_owned();
    let done = job.progress.done.to_string();
    let total = job.progress.total.to_string();

    rsx! {
        div { class: "ik-row", style: "align-items:flex-start;",
            div { class: "grow",
                div { style: "font-weight:600;font-size:13px;", {i18n.t(job.status.label_key())} }
                Hint { size: Size::Xs, class: "ik-mono",
                    {i18n.args("account.privacy.archive.startedOn", &[("date", &started)])}
                    if job.status == ExportJobStatus::Running {
                        " · "
                        {i18n.args(
                            "account.privacy.archive.progress",
                            &[("done", &done), ("total", &total)],
                        )}
                    }
                }
                if let Some(error) = job.error.clone() {
                    Hint { size: Size::Sm, above: Gap::Xs, "{error}" }
                }
                for volume in job.volumes.iter().cloned() {
                    VolumeRow {
                        key: "{volume.number}",
                        job: id,
                        volume,
                        gate,
                        outcome,
                        current,
                    }
                }
            }
            if active || deletable {
                Button {
                    disabled: busy.is_busy(),
                    on_click: end,
                    if active {
                        {i18n.t("account.privacy.archive.cancel")}
                    } else {
                        {i18n.t("account.privacy.archive.delete")}
                    }
                }
            }
        }
    }
}

/// One volume: what it weighs, how long and how often it can still be downloaded, and the button.
#[component]
fn VolumeRow(
    job: uuid::Uuid,
    volume: ExportVolume,
    gate: StepUpGate,
    outcome: Signal<Outcome>,
    current: Signal<ExportJob>,
) -> Element {
    let i18n = use_i18n();
    let api = api::use_api();
    let busy = use_busy();
    let mut outcome = outcome;
    let mut current = current;
    let number = volume.number;

    let download = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                let name = format!("tankovault-export-{job}-{number:03}.zip");
                let target = match crate::platform::choose_download(&name).await {
                    Ok(target) => target,
                    Err(key) => {
                        outcome.set(Some(Err(i18n.t(key))));
                        busy.release();
                        return;
                    }
                };
                match client
                    .export_download_ticket()
                    .id(job)
                    .n(number)
                    .send()
                    .await
                {
                    Ok(ticket) => {
                        // The ticket is the only credential: the download carries no access token,
                        // which a browser could not attach to it.
                        let url = format!(
                            "{}/v1/privacy/downloads/{}",
                            api.base_url().trim_end_matches('/'),
                            encode_component(&ticket.into_inner().ticket),
                        );
                        let said = match crate::platform::download_url(&url, &target).await {
                            Ok(()) => Ok(i18n.t("account.privacy.archive.downloadStarted")),
                            Err(key) => Err(i18n.t(key)),
                        };
                        outcome.set(Some(said));
                        if let Ok(job) = api.client().get_export_job().id(job).send().await {
                            current.set(job.into_inner());
                        }
                    }
                    Err(e) => {
                        if !gate.refused(api::Refusal::of(&e)) {
                            outcome.set(Some(Err(api::friendly_error(i18n, e))));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    let label = number.to_string();
    let size = file_size(volume.bytes);
    let expires = iso_date(Some(&volume.expires_at)).to_owned();
    let left = i64::from(volume.downloads_remaining);

    rsx! {
        div { class: "ik-flex", style: "margin-top:8px;align-items:flex-start;",
            div { class: "grow",
                div { style: "font-size:13px;",
                    {i18n.args("account.privacy.archive.volume", &[("number", &label)])}
                    " · {size}"
                }
                Hint { size: Size::Xs, class: "ik-mono",
                    if volume.purged {
                        {i18n.t("account.privacy.archive.purged")}
                    } else {
                        {i18n.args("account.privacy.archive.expires", &[("date", &expires)])}
                        " · "
                        {i18n.plural("account.privacy.archive.left", left, &[])}
                    }
                }
                div { class: "ik-mono ik-muted", style: "font-size:11px;word-break:break-all;",
                    {i18n.args("account.privacy.archive.checksum", &[("sha256", &volume.sha256)])}
                }
            }
            if !volume.purged && left > 0 {
                Button {
                    disabled: busy.is_busy(),
                    on_click: download,
                    {i18n.t("account.privacy.archive.download")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins a tight poll loop: the wait only grows, and stops growing at the ceiling.
    #[test]
    fn the_poll_backs_off_to_its_ceiling() {
        let mut wait = POLL_MIN_MS;
        for _ in 0..20 {
            let next = next_wait(wait);
            assert!(next > wait || next == POLL_MAX_MS);
            wait = next;
        }
        assert_eq!(wait, POLL_MAX_MS);
    }
}
