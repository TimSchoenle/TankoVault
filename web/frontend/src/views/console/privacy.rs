//! Owns the GDPR data-subject request queue: what people have asked for, when it is due, and the
//! actions that answer it. Ordered by urgency, with overdue requests marked, since an overdue
//! request is a compliance breach in progress.
//!
//! Fulfilment is deliberately two buttons, not one: "resolve" records how a request was
//! answered, while "export" and "erase" do the thing. Merging them would lose the trail's ability
//! to distinguish *we said we did it* from *we did it*: also why erasure requires the subject's
//! username typed back.

use crate::api;
use crate::components::{async_list, use_step_up_gate, ConsolePanel, StepUpGate, StepUpGuard};
use crate::hooks::{use_busy, use_outcome, use_reload, Busy, Reload};
use crate::i18n::use_i18n;
use crate::models::{ExportJobStatusExt as _, RequestKindExt as _, RequestStatusExt as _};
use crate::state::capabilities::use_capabilities;
use crate::util::iso_date;
use crate::views::console::{use_console_nav, ConsoleQuery, RefreshTick};
use crate::wire::types::{
    AdminExportJob, AdminRequestRow, Feature, FulfilErasure, LiftRestrictionRequest, Permission,
    ProcessingPurpose, ProcessingRestrictionView, RequestKind, RequestStatus, ResolveRequest,
};
use dioxus::prelude::*;
use inkstone_ui::{Button, Chip, Gap, Hint, Pill, Row, Size, Tone};
use progenitor_client::ResponseValue;
/// What this reader may do with a subject's export.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ExportPermit {
    Refused,
    /// Download it, to answer the request by hand.
    Download,
    /// Also start one that is delivered to the subject's own account.
    DownloadAndDeliver,
}

/// What this reader is allowed to do to the queue at all.
///
/// `erase` is deliberately the conjunction of two permissions: answering an erasure request
/// destroys an account, so holding the privacy queue's write permission is not on its own
/// enough; the reader must also be trusted to delete users.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct QueuePermits {
    write: bool,
    export: ExportPermit,
    erase: bool,
}

impl QueuePermits {
    fn of(caps: &crate::state::capabilities::CapabilitySet) -> Self {
        let write = caps.can(Permission::PrivacyWrite);
        Self {
            write,
            export: match (
                caps.can(Permission::PrivacyExport),
                caps.has_feature(Feature::PrivacyAsyncExport),
            ) {
                (false, _) => ExportPermit::Refused,
                (true, false) => ExportPermit::Download,
                (true, true) => ExportPermit::DownloadAndDeliver,
            },
            erase: write && caps.can(Permission::UsersDelete),
        }
    }
}

/// A control a queue row can offer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RowAction {
    /// Takes ownership of a request nobody is working.
    Claim,
    /// Release the subject's data export.
    Export,
    /// Start an export that is delivered to the subject's own account.
    Deliver,
    /// Carry out the erasure.
    Erase,
    /// Records how the request was answered.
    Resolve,
}

/// Whether a row offers `action`, given the reader's permissions and the request's own state.
///
/// Every arm that acts on the person requires the person to still be there: a completed erasure
/// leaves its row in the queue with `user_id: None`, and offering export or erasure over an
/// account that is already gone is a call the server refuses.
///
/// `needs_export` is the server's answer instead of a re-derivation from `kind`: the set of
/// kinds that disclose an export belongs where the export is produced (see the field's own doc).
pub(super) fn offers(row: &AdminRequestRow, permits: QueuePermits, action: RowAction) -> bool {
    let open = row.request.status.is_open();
    let subject_present = row.user_id.is_some();
    match action {
        RowAction::Claim => permits.write && row.request.status == RequestStatus::Pending,
        RowAction::Export => {
            permits.export != ExportPermit::Refused && row.needs_export && subject_present
        }
        RowAction::Deliver => {
            permits.export == ExportPermit::DownloadAndDeliver
                && open
                && row.needs_export
                && subject_present
                && !row
                    .export_job
                    .as_ref()
                    .is_some_and(|job| job.status.is_active())
        }
        RowAction::Erase => {
            permits.erase
                && open
                && row.request.kind == RequestKind::Erasure
                && subject_present
                && row.erasure_job.is_none()
        }
        RowAction::Resolve => permits.write && open,
    }
}

/// Every purpose an operator can restrict, in the order the server's registry lists them.
const PURPOSES: [ProcessingPurpose; 6] = [
    ProcessingPurpose::RecsysProfiling,
    ProcessingPurpose::NotifyInApp,
    ProcessingPurpose::NotifyPush,
    ProcessingPurpose::NotifyEmail,
    ProcessingPurpose::SyncAnilistPush,
    ProcessingPurpose::SyncAnilistPull,
];

/// The translation key naming a purpose.
fn purpose_key(purpose: ProcessingPurpose) -> &'static str {
    match purpose {
        ProcessingPurpose::RecsysProfiling => "console.privacy.purpose.recsysProfiling",
        ProcessingPurpose::NotifyInApp => "console.privacy.purpose.notifyInApp",
        ProcessingPurpose::NotifyPush => "console.privacy.purpose.notifyPush",
        ProcessingPurpose::NotifyEmail => "console.privacy.purpose.notifyEmail",
        ProcessingPurpose::SyncAnilistPush => "console.privacy.purpose.syncAnilistPush",
        ProcessingPurpose::SyncAnilistPull => "console.privacy.purpose.syncAnilistPull",
    }
}

/// Whether completing this request records restrictions, so it needs purposes chosen.
pub(super) fn restricts(row: &AdminRequestRow) -> bool {
    matches!(
        row.request.kind,
        RequestKind::Restriction | RequestKind::Objection
    )
}

/// Whether the typed confirmation releases the erasure.
///
/// A subject with no username left can never be confirmed: matching "nothing typed" against
/// "no name" would arm the most destructive control on the page with an empty field.
pub(super) fn erasure_confirmed(username: Option<&str>, typed: &str) -> bool {
    username.is_some_and(|name| typed.trim() == name)
}

#[component]
pub(super) fn PrivacyQueuePanel(tick: RefreshTick) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let caps = use_capabilities();
    let reload = use_reload();
    let nav = use_console_nav();
    // `?status=all` is the only non-default here: the queue is a work list, so open-only is
    // what a bare link should show.
    let include_resolved = nav.query().status_token() == "all";

    let permits = QueuePermits::of(&caps);

    let requests = use_resource(move || {
        tick.track();
        reload.track();
        let client = api.client();
        async move {
            client
                .list_privacy_queue()
                .include_resolved(include_resolved)
                .send()
                .await
                .map(ResponseValue::into_inner)
                .map_err(|e| api::friendly_error(i18n, e))
        }
    });

    rsx! {
        ConsolePanel {
            title: i18n.t("console.tab.privacy"),
            intro: i18n.t("console.privacy.intro"),
            actions: rsx! {
                Chip {
                    label: i18n.t("console.privacy.includeResolved"),
                    active: include_resolved,
                    size: Size::Xs,
                    on_toggle: move |()| {
                        let next = ConsoleQuery {
                            status: (!include_resolved).then(|| "all".to_owned()),
                            ..nav.query()
                        };
                        nav.filter(next);
                    },
                }
            },
            {
                async_list(
                    &requests,
                    reload,
                    || rsx! { crate::components::SkeletonRows { count: 3, height: 22 } },
                    &i18n.t("console.privacy.empty"),
                    |rows| rsx! {
                        for row in rows.iter().cloned() {
                            QueueRow { key: "{row.request.id}", row, permits, reload }
                        }
                    },
                )
            }
        }
    }
}

/// One queue entry: who asked, for what, by when, and what can be done about it.
#[component]
fn QueueRow(row: AdminRequestRow, permits: QueuePermits, reload: Reload) -> Element {
    let i18n = use_i18n();
    let busy = use_busy();
    // Per row, beside the row's own outcome line: only the request the operator acted on is
    // refused, and a queue-wide prompt would not say which one it was about.
    let gate = use_step_up_gate();
    let mut confirm_erase = use_signal(|| false);
    let mut typed = use_signal(String::new);
    let mut chosen = use_signal(Vec::<ProcessingPurpose>::new);
    let outcome = use_outcome();

    let id = row.request.id;
    let needs_purposes = restricts(&row);
    let open = row.request.status.is_open();
    let can_erase = offers(&row, permits, RowAction::Erase);
    let subject = row
        .username
        .clone()
        .unwrap_or_else(|| i18n.t("console.privacy.subjectErased"));
    let filed = iso_date(Some(&row.request.requested_at)).to_owned();
    let due = iso_date(Some(&row.request.due_at)).to_owned();

    let matches_subject = erasure_confirmed(row.username.as_deref(), &typed.read());

    rsx! {
        div { class: "ik-row", style: "align-items:flex-start;",
            div { class: "grow",
                Row { gap: Gap::Sm,
                    span {
                        class: if row.overdue { "ik-pill vermilion" } else { "ik-pill" },
                        {i18n.t(row.request.status.label_key())}
                    }
                    strong { style: "font-size:13px;", {i18n.t(row.request.kind.label_key())} }
                    span { class: "ik-muted", style: "font-size:13px;", "{subject}" }
                    if row.overdue {
                        Pill {
                            tone: Tone::Accent,
                            {i18n.t("console.privacy.overdue")}
                        }
                    }
                }
                div { class: "ik-mono ik-muted", style: "font-size:11px;margin-top:2px;",
                    {i18n.args("console.privacy.filedOn", &[("date", &filed)])}
                    if open {
                        " · "
                        {i18n.args("console.privacy.dueBy", &[("date", &due)])}
                    }
                    if let Some(email) = row.email.clone() {
                        " · "
                        "{email}"
                    }
                }
                if let Some(detail) = row.request.detail.clone() {
                    p { style: "font-size:12px;margin:6px 0 0;max-width:74ch;", "“{detail}”" }
                }
                if let Some(note) = row.request.resolution_note.clone() {
                    Hint { size: Size::Sm, above: Gap::Xs, "{note}" }
                }
                if let Some(by) = row.claimed_by.clone() {
                    div { class: "ik-mono ik-muted", style: "font-size:11px;margin-top:2px;",
                        {i18n.args("console.privacy.claimedBy", &[("user", &by)])}
                    }
                }
                if let Some(job) = row.export_job.clone() {
                    ExportJobLine { job }
                }
                if let Some(job) = row.erasure_job.clone() {
                    super::erasure::ErasureJobLine { job, can_retry: permits.erase, reload }
                }
                for restriction in row.restrictions.iter().cloned() {
                    RestrictionLine {
                        key: "{restriction.id}",
                        restriction,
                        can_lift: permits.write,
                        busy,
                        reload,
                        outcome,
                        gate,
                    }
                }
                if needs_purposes && offers(&row, permits, RowAction::Resolve) {
                    div { class: "ik-field", style: "margin-top:8px;",
                        span { class: "ik-muted", style: "font-size:12px;",
                            {i18n.t("console.privacy.purposesLabel")}
                        }
                        for purpose in PURPOSES {
                            label { style: "display:flex;gap:6px;align-items:center;font-size:12px;",
                                input {
                                    r#type: "checkbox",
                                    checked: chosen.read().contains(&purpose),
                                    onchange: move |e| {
                                        let mut list = chosen.write();
                                        list.retain(|p| *p != purpose);
                                        if e.checked() {
                                            list.push(purpose);
                                        }
                                    },
                                }
                                {i18n.t(purpose_key(purpose))}
                            }
                        }
                    }
                }
                StepUpGuard { gate, intro: Some(i18n.t("console.stepUp.intro")) }
                crate::components::OutcomeLine { outcome: outcome.read().clone() }

                if *confirm_erase.read() {
                    div { class: "ik-field", style: "margin-top:10px;max-width:420px;",
                        label { r#for: "tv-erase-{id}",
                            {i18n.args("console.privacy.eraseConfirmLabel", &[("username", &subject)])}
                        }
                        input {
                            id: "tv-erase-{id}",
                            class: "ik-input",
                            autocomplete: "off",
                            value: "{typed}",
                            oninput: move |e| typed.set(e.value()),
                        }
                    }
                    Row { class: "ik-mt-sm",
                        EraseButton {
                            id,
                            confirm: typed.read().trim().to_owned(),
                            enabled: matches_subject,
                            busy,
                            reload,
                            outcome,
                            gate,
                        }
                        Button {
                            on_click: move |_| {
                                confirm_erase.set(false);
                                typed.set(String::new());
                            },
                            {i18n.t("common.cancel")}
                        }
                    }
                }
            }

            div { class: "ik-flex", style: "gap:6px;flex-shrink:0;flex-wrap:wrap;",
                if offers(&row, permits, RowAction::Claim) {
                    ActionButton {
                        id,
                        action: QueueAction::Claim,
                        label: i18n.t("console.privacy.claim"),
                        purposes: Vec::new(),
                        enabled: true,
                        busy,
                        reload,
                        outcome,
                        gate,
                    }
                }
                if offers(&row, permits, RowAction::Export) {
                    ExportButton { id, busy, outcome, gate }
                }
                if offers(&row, permits, RowAction::Deliver) {
                    DeliverButton { id, busy, reload, outcome, gate }
                }
                if can_erase && !*confirm_erase.read() {
                    Button {
                        style: "color:var(--vermilion);",
                        on_click: move |_| confirm_erase.set(true),
                        {i18n.t("console.privacy.erase")}
                    }
                }
                if offers(&row, permits, RowAction::Resolve) {
                    ActionButton {
                        id,
                        action: QueueAction::Complete,
                        label: i18n.t("console.privacy.complete"),
                        purposes: chosen.read().clone(),
                        enabled: !needs_purposes || !chosen.read().is_empty(),
                        busy,
                        reload,
                        outcome,
                        gate,
                    }
                    ActionButton {
                        id,
                        action: QueueAction::Reject,
                        label: i18n.t("console.privacy.reject"),
                        purposes: Vec::new(),
                        enabled: true,
                        gate,
                        busy,
                        reload,
                        outcome,
                    }
                }
            }
        }
    }
}

/// The non-destructive queue transitions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum QueueAction {
    Claim,
    Complete,
    Reject,
}

/// Claim, complete or reject a request.
#[component]
fn ActionButton(
    id: uuid::Uuid,
    action: QueueAction,
    label: String,
    /// The purposes a completed restriction or objection records; empty otherwise.
    purposes: Vec<ProcessingPurpose>,
    enabled: bool,
    busy: Busy,
    reload: Reload,
    outcome: Signal<crate::hooks::Outcome>,
    gate: StepUpGate,
) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let mut outcome = outcome;

    let click = move |_| {
        let purposes = purposes.clone();
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            let purposes = purposes.clone();
            spawn(async move {
                let result = match action {
                    QueueAction::Claim => client
                        .claim_privacy_request()
                        .id(id)
                        .send()
                        .await
                        .map(|_| ()),
                    QueueAction::Complete => client
                        .resolve_privacy_request()
                        .id(id)
                        .body(ResolveRequest {
                            status: RequestStatus::Completed,
                            note: None,
                            purposes,
                        })
                        .send()
                        .await
                        .map(|_| ()),
                    // Rejections must state reasons (Art. 12(4)); the server enforces that, so this
                    // sends a standing one.
                    QueueAction::Reject => client
                        .resolve_privacy_request()
                        .id(id)
                        .body(ResolveRequest {
                            status: RequestStatus::Rejected,
                            note: Some(i18n.t("console.privacy.defaultRejectionReason")),
                            purposes: Vec::new(),
                        })
                        .send()
                        .await
                        .map(|_| ()),
                };
                match result {
                    Ok(()) => reload.bump(),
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
        Button {
            disabled: busy.is_busy() || !enabled,
            on_click: click,
            "{label}"
        }
    }
}

/// One restriction a resolved request put in force, with the lift an operator can announce.
///
/// The lift takes a reason because the subject is shown it before the lift takes effect
/// (GDPR Art. 18(3)); the server schedules it after its notice period.
#[component]
fn RestrictionLine(
    restriction: ProcessingRestrictionView,
    can_lift: bool,
    busy: Busy,
    reload: Reload,
    outcome: Signal<crate::hooks::Outcome>,
    gate: StepUpGate,
) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let mut outcome = outcome;
    let mut note = use_signal(String::new);
    let id = restriction.id;
    let state = if let Some(lifted) = restriction.lifted_at.as_deref() {
        i18n.args(
            "console.privacy.restrictionLifted",
            &[("date", iso_date(Some(lifted)))],
        )
    } else if let Some(due) = restriction.lift_due_at.as_deref() {
        i18n.args(
            "console.privacy.restrictionLiftDue",
            &[("date", iso_date(Some(due)))],
        )
    } else {
        i18n.t("console.privacy.restrictionInForce")
    };
    let liftable = can_lift && restriction.lifted_at.is_none() && restriction.lift_due_at.is_none();

    let lift = move |_| {
        let reason = note.read().trim().to_owned();
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            let reason = reason.clone();
            spawn(async move {
                let result = client
                    .lift_restriction()
                    .id(id)
                    .body(LiftRestrictionRequest { note: reason })
                    .send()
                    .await;
                match result {
                    Ok(_) => reload.bump(),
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
        div { class: "ik-mono ik-muted", style: "font-size:11px;margin-top:4px;",
            {i18n.t(purpose_key(restriction.purpose))}
            " · {state}"
        }
        if liftable {
            Row { class: "ik-mt-sm",
                input {
                    class: "ik-input",
                    style: "max-width:320px;",
                    placeholder: i18n.t("console.privacy.liftReason"),
                    value: "{note}",
                    oninput: move |e| note.set(e.value()),
                }
                Button {
                    disabled: busy.is_busy() || note.read().trim().is_empty(),
                    on_click: lift,
                    {i18n.t("console.privacy.lift")}
                }
            }
        }
    }
}

/// Downloads the subject's export to fulfil an access or portability request.
#[component]
fn ExportButton(
    id: uuid::Uuid,
    busy: Busy,
    outcome: Signal<crate::hooks::Outcome>,
    gate: StepUpGate,
) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let mut outcome = outcome;

    let click = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                // Filename carries the request id, not the subject's: naming it after a person
                // risks the export becoming personal data in someone's downloads folder.
                let filename = format!("tankovault-export-{id}.json");
                match client.export_subject_data().id(id).send().await {
                    Ok(response) => {
                        let body = response.into_inner();
                        let saved = match serde_json::to_string_pretty(&body) {
                            Ok(json) => {
                                crate::platform::save_text_file(
                                    &filename,
                                    "application/json",
                                    &json,
                                )
                                .await
                            }
                            Err(_) => Err("console.privacy.exportFailed"),
                        };
                        match saved {
                            Ok(()) => outcome.set(Some(Ok(i18n.t("console.privacy.exportDone")))),
                            Err(key) => outcome.set(Some(Err(i18n.t(key)))),
                        }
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
        Button {
            disabled: busy.is_busy(),
            on_click: click,
            {i18n.t("console.privacy.export")}
        }
    }
}

/// Where the request's background export is, when its subject was told, and when they fetched it.
#[component]
fn ExportJobLine(job: AdminExportJob) -> Element {
    let i18n = use_i18n();
    let status = i18n.t(job.status.label_key());
    let delivered = iso_date(job.delivered_at.as_deref()).to_owned();
    let downloaded = iso_date(job.first_download_at.as_deref()).to_owned();
    rsx! {
        div { class: "ik-mono ik-muted", style: "font-size:11px;margin-top:2px;",
            {i18n.args("console.privacy.archive.line", &[("status", &status)])}
            if job.delivered_at.is_some() {
                " · "
                {i18n.args("console.privacy.archive.delivered", &[("date", &delivered)])}
            }
            if job.first_download_at.is_some() {
                " · "
                {i18n.args("console.privacy.archive.downloaded", &[("date", &downloaded)])}
            }
            if let Some(error) = job.error {
                " · {error}"
            }
        }
    }
}

/// Starts a background export for the subject, delivered to their own account.
#[component]
fn DeliverButton(
    id: uuid::Uuid,
    busy: Busy,
    reload: Reload,
    outcome: Signal<crate::hooks::Outcome>,
    gate: StepUpGate,
) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let mut outcome = outcome;

    let click = move |_| {
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let client = gate.client(api);
            spawn(async move {
                match client.start_subject_export_job().id(id).send().await {
                    Ok(_) => {
                        outcome.set(Some(Ok(i18n.t("console.privacy.archive.started"))));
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
        Button {
            disabled: busy.is_busy(),
            on_click: click,
            {i18n.t("console.privacy.archive.start")}
        }
    }
}

/// Carries out an erasure request. Disabled until the subject's username has been typed back.
#[component]
fn EraseButton(
    id: uuid::Uuid,
    confirm: String,
    enabled: bool,
    busy: Busy,
    reload: Reload,
    outcome: Signal<crate::hooks::Outcome>,
    gate: StepUpGate,
) -> Element {
    let api = api::use_api();
    let i18n = use_i18n();
    let mut outcome = outcome;

    let click = move |_| {
        // Cloned per click: the gate holds the action to replay it, so it cannot be handed
        // something moved out of the handler.
        let confirm = confirm.clone();
        gate.attempt(move || {
            if !busy.claim() {
                return;
            }
            outcome.set(None);
            let body = FulfilErasure {
                confirm_username: confirm.clone(),
            };
            let client = gate.client(api);
            spawn(async move {
                match client.fulfil_erasure().id(id).body(body).send().await {
                    Ok(_) => reload.bump(),
                    // Frozen and queued; the row shows the job once the queue reloads.
                    Err(e) if api::accepted(&e) => {
                        outcome.set(Some(Ok(i18n.t("console.erasure.started"))));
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
        Button {
            style: "color:var(--vermilion);",
            disabled: busy.is_busy() || !enabled,
            on_click: click,
            {i18n.t("console.privacy.eraseConfirmCta")}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::types::{ExportJobProgress, ExportJobStatus, RequestRow};

    const ALL: QueuePermits = QueuePermits {
        write: true,
        export: ExportPermit::DownloadAndDeliver,
        erase: true,
    };

    fn row(kind: RequestKind, status: RequestStatus, subject: Option<&str>) -> AdminRequestRow {
        AdminRequestRow {
            claimed_by: None,
            email: None,
            export_job: None,
            erasure_job: None,
            // The server's answer; the console must not re-derive it from `kind`.
            needs_export: kind != RequestKind::Erasure,
            overdue: false,
            request: RequestRow {
                detail: None,
                due_at: "2026-08-28T00:00:00Z".to_owned(),
                id: uuid::Uuid::from_u128(1),
                kind,
                requested_at: "2026-07-29T00:00:00Z".to_owned(),
                resolution_note: None,
                resolved_at: None,
                status,
            },
            resolved_by: None,
            restrictions: Vec::new(),
            user_id: subject.map(|_| "11111111-1111-1111-1111-111111111111".to_owned()),
            username: subject.map(ToOwned::to_owned),
        }
    }

    /// Completing a restriction or objection records restrictions, so the console asks for
    /// purposes on exactly those two kinds, which the server requires.
    #[test]
    fn only_restriction_and_objection_requests_ask_for_purposes() {
        for kind in [RequestKind::Restriction, RequestKind::Objection] {
            assert!(restricts(&row(kind, RequestStatus::Pending, Some("u"))));
        }
        for kind in [
            RequestKind::Access,
            RequestKind::Portability,
            RequestKind::Rectification,
            RequestKind::Erasure,
        ] {
            assert!(!restricts(&row(kind, RequestStatus::Pending, Some("u"))));
        }
    }

    /// Erasure is gated on two permissions, not one. `privacy.write` alone advances the queue's
    /// paperwork; destroying the account behind it also needs `users.delete`, and a reader with
    /// only the former must not be shown a control the server would refuse.
    #[test]
    fn erasing_needs_both_the_privacy_and_the_delete_permission() {
        let request = row(RequestKind::Erasure, RequestStatus::Pending, Some("kaori"));
        let write_only = QueuePermits {
            erase: false,
            ..ALL
        };
        assert!(!offers(&request, write_only, RowAction::Erase));
        assert!(offers(&request, ALL, RowAction::Erase));
    }

    /// A completed erasure leaves its row in the queue with the subject gone. Every action that
    /// acts on the person must disappear with them, or the row offers calls the server refuses.
    #[test]
    fn an_already_erased_subject_offers_nothing_that_acts_on_them() {
        let gone = row(RequestKind::Erasure, RequestStatus::InProgress, None);
        assert!(!offers(&gone, ALL, RowAction::Erase));
        assert!(!offers(&gone, ALL, RowAction::Export));
        // Resolving is paperwork about the request, not about the person, so it stays.
        assert!(offers(&gone, ALL, RowAction::Resolve));
    }

    /// Erasure is offered on erasure requests only: never as a shortcut out of an access or
    /// rectification request that merely happens to be open.
    #[test]
    fn only_an_erasure_request_offers_erasure() {
        for kind in [
            RequestKind::Access,
            RequestKind::Portability,
            RequestKind::Rectification,
        ] {
            let request = row(kind, RequestStatus::Pending, Some("kaori"));
            assert!(
                !offers(&request, ALL, RowAction::Erase),
                "`{kind}` offered the erase control"
            );
        }
    }

    /// A closed request is finished: nothing may still be done to it, and claiming is offered
    /// only while it is unclaimed.
    #[test]
    fn a_resolved_request_offers_no_transitions() {
        for status in [RequestStatus::Completed, RequestStatus::Rejected] {
            let request = row(RequestKind::Erasure, status, Some("kaori"));
            assert!(
                !offers(&request, ALL, RowAction::Erase),
                "`{status}` offered the erase control"
            );
            assert!(
                !offers(&request, ALL, RowAction::Resolve),
                "`{status}` offered a resolution"
            );
            assert!(
                !offers(&request, ALL, RowAction::Claim),
                "`{status}` offered a claim"
            );
        }
        let taken = row(
            RequestKind::Access,
            RequestStatus::InProgress,
            Some("kaori"),
        );
        assert!(!offers(&taken, ALL, RowAction::Claim));
    }

    /// The export control follows the server's `needs_export`, which is why that field exists:
    /// a console re-deriving it from `kind` drifts from the server.
    #[test]
    fn the_export_control_follows_the_servers_own_answer() {
        let mut request = row(RequestKind::Access, RequestStatus::Pending, Some("kaori"));
        assert!(offers(&request, ALL, RowAction::Export));
        request.needs_export = false;
        assert!(!offers(&request, ALL, RowAction::Export));
    }

    /// One background export at a time: the server refuses a second with `409`.
    #[test]
    fn a_running_export_job_withdraws_the_deliver_control() {
        let mut request = row(RequestKind::Access, RequestStatus::Pending, Some("kaori"));
        assert!(offers(&request, ALL, RowAction::Deliver));
        for (status, offered) in [
            (ExportJobStatus::Queued, false),
            (ExportJobStatus::Running, false),
            (ExportJobStatus::Completed, true),
            (ExportJobStatus::Failed, true),
        ] {
            request.export_job = Some(AdminExportJob {
                created_at: "2026-07-29T00:00:00Z".to_owned(),
                delivered_at: None,
                error: None,
                finished_at: None,
                first_download_at: None,
                id: uuid::Uuid::from_u128(2),
                progress: ExportJobProgress { done: 0, total: 1 },
                status,
            });
            assert_eq!(
                offers(&request, ALL, RowAction::Deliver),
                offered,
                "{status}"
            );
        }
        let off = QueuePermits {
            export: ExportPermit::Download,
            ..ALL
        };
        assert!(!offers(&request, off, RowAction::Deliver));
    }

    /// The typed confirmation must match the subject exactly, and an already-erased subject can
    /// never be confirmed: comparing an empty field against a missing name would arm the most
    /// destructive control on the page with nothing typed at all.
    #[test]
    fn the_erasure_confirmation_needs_the_exact_username() {
        assert!(erasure_confirmed(Some("kaori"), "  kaori "));
        assert!(!erasure_confirmed(Some("kaori"), "Kaori"));
        assert!(!erasure_confirmed(Some("kaori"), ""));
        assert!(!erasure_confirmed(None, ""));
        assert!(!erasure_confirmed(None, "   "));
    }
}
