//! Owns the archive card under Privacy & data: start a background export, follow it, download its
//! volumes, and cancel or delete it.

use crate::api;
use crate::components::{
    async_list, use_step_up_gate, OutcomeLine, PanelCard, SkeletonRows, StepUpGate, StepUpGuard,
};
use crate::hooks::{use_busy, use_outcome, use_reload, Outcome, Reload};
use crate::i18n::use_i18n;
use crate::icons::Icon;
use crate::state::use_session;
use crate::util::{encode_component, file_size, iso_date};
use crate::wire::types::{RequestSummary, RequestView, VolumeView};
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

/// Whether an export still has work to do: it can be cancelled, and is worth polling.
fn is_active(status: &str) -> bool {
    matches!(status, "queued" | "running")
}

/// The catalogue key of an export status's display name (see [`crate::i18n`]).
fn status_key(status: &str) -> &'static str {
    match status {
        "running" => "account.privacy.archive.status.running",
        "succeeded" => "account.privacy.archive.status.completed",
        "failed" => "account.privacy.archive.status.failed",
        "cancelled" => "account.privacy.archive.status.cancelled",
        _ => "account.privacy.archive.status.queued",
    }
}

/// The request half of a listing row.
fn view_of(summary: &RequestSummary) -> RequestView {
    RequestView {
        deadline: summary.deadline.clone(),
        deadline_extended: summary.deadline_extended,
        error: summary.error.clone(),
        id: summary.id,
        kind: summary.kind.clone(),
        status: summary.status.clone(),
        tasks_done: summary.tasks_done,
        tasks_total: summary.tasks_total,
        volumes: summary.volumes.clone(),
    }
}

/// Requests the card lists, newest first: the listing also carries erasures and cancelled
/// exports, which tabula's default of 20 would let crowd out a downloadable archive.
const HISTORY: i32 = 50;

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
                .list_requests()
                .limit(HISTORY)
                .send()
                .await
                .map(ResponseValue::into_inner)
                .map(|list| {
                    // The same listing carries the account's erasures.
                    list.requests
                        .into_iter()
                        .filter(|request| request.kind == "export")
                        .collect::<Vec<_>>()
                })
                .map_err(|e| api::friendly_error(i18n, e))
        }
    });
    let running = matches!(
        &*jobs.read(),
        Some(Ok(jobs)) if jobs.iter().any(|job| is_active(&job.status))
    );

    let start = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                match client.request_export().send().await {
                    Ok(_) => {
                        outcome.set(Some(Ok(i18n.t("account.privacy.archive.started"))));
                        reload.bump();
                    }
                    Err(e) => {
                        let (refusal, message) = api::undecoded_failure(i18n, e).await;
                        if !gate.refused(refusal) {
                            outcome.set(Some(Err(message)));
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
                class: "ik-mt-6",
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
                                    initial: view_of(&job),
                                    created_at: job.created_at.clone(),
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
    initial: RequestView,
    created_at: String,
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
        while is_active(&current.peek().status) {
            crate::platform::sleep_ms(wait).await;
            wait = next_wait(wait);
            if let Ok(job) = api.client().request_status().job(id).send().await {
                let job = job.into_inner();
                let ended = !is_active(&job.status);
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
                match client.cancel_request().job(id).send().await {
                    Ok(_) => {
                        // A delete leaves a finished export's status as it was, so the key does
                        // not change.
                        if let Ok(job) = api.client().request_status().job(id).send().await {
                            current.set(job.into_inner());
                        }
                        reload.bump();
                    }
                    Err(e) => {
                        let (refusal, message) = api::undecoded_failure(i18n, e).await;
                        if !gate.refused(refusal) {
                            outcome.set(Some(Err(message)));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    let job = current.read().clone();
    let active = is_active(&job.status);
    // Not `volumes`: a volume with no downloads left is no longer listed but is still stored
    // until it expires, and a delete purges it. Deleting a purged export again changes nothing.
    let deletable = job.status == "succeeded";
    let started = iso_date(Some(&created_at)).to_owned();
    let done = job.tasks_done.to_string();
    let total = job.tasks_total.to_string();

    rsx! {
        div { class: "ik-row ik-items-start",
            div { class: "grow",
                div { class: "ik-fw-600 ik-fs-ui", {i18n.t(status_key(&job.status))} }
                Hint { size: Size::Xs, class: "ik-mono",
                    {i18n.args("account.privacy.archive.startedOn", &[("date", &started)])}
                    if job.status == "running" {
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
                        key: "{volume.volume}",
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
    volume: VolumeView,
    gate: StepUpGate,
    outcome: Signal<Outcome>,
    current: Signal<RequestView>,
) -> Element {
    let i18n = use_i18n();
    let api = api::use_api();
    let busy = use_busy();
    let mut outcome = outcome;
    let mut current = current;
    let number = volume.volume;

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
                match client.mint_ticket().job(job).volume(number).send().await {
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
                        if let Ok(job) = api.client().request_status().job(job).send().await {
                            current.set(job.into_inner());
                        }
                    }
                    Err(e) => {
                        let (refusal, message) = api::undecoded_failure(i18n, e).await;
                        if !gate.refused(refusal) {
                            outcome.set(Some(Err(message)));
                        }
                    }
                }
                busy.release();
            });
        });
    };

    let label = number.to_string();
    let size = volume.bytes.map(file_size);
    let expires = iso_date(volume.expires_at.as_deref()).to_owned();
    let left = volume.downloads_left.map_or(0, i64::from);

    rsx! {
        div { class: "ik-flex ik-mt-4 ik-items-start",
            div { class: "grow",
                div { class: "ik-fs-ui",
                    {i18n.args("account.privacy.archive.volume", &[("number", &label)])}
                    if let Some(size) = size {
                        " · {size}"
                    }
                }
                Hint { size: Size::Xs, class: "ik-mono",
                    {i18n.args("account.privacy.archive.expires", &[("date", &expires)])}
                    " · "
                    {i18n.plural("account.privacy.archive.left", left, &[])}
                }
                if let Some(sha256) = volume.sha256.clone() {
                    div { class: "ik-mono ik-muted ik-fs-micro ik-break-all",
                        {i18n.args("account.privacy.archive.checksum", &[("sha256", &sha256)])}
                    }
                }
            }
            if left > 0 {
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

    /// Pins tabula's `succeeded` showing as a status no catalogue entry names: it is the old
    /// `completed`, and only `queued` and `running` keep the row polling.
    #[test]
    fn statuses_map_onto_the_catalogue() {
        assert_eq!(
            status_key("succeeded"),
            "account.privacy.archive.status.completed"
        );
        for (status, active) in [
            ("queued", true),
            ("running", true),
            ("succeeded", false),
            ("failed", false),
            ("cancelled", false),
        ] {
            assert_eq!(is_active(status), active, "{status}");
        }
    }
}
