//! Owns the call-site helpers for the audit trail: thin wrappers so recording an action is a single
//! line, over the sink in `tankovault-service` that decides at boot whether anything is
//! actually written.

use crate::state::{AppState, AuthUser, ClientContext};
use serde_json::Value;
use tankovault_domain::UserId;
use tankovault_service::{AuditEvent, AuditOutcome};

/// Records a successful privileged action.
///
/// Best-effort: the sink swallows its own failures, so an audit problem never fails the
/// action the user asked for.
pub(crate) async fn audit(
    state: &AppState,
    user: &AuthUser,
    action: &'static str,
    target: &str,
    detail: &Value,
) {
    record(state, user, action, target, detail, AuditOutcome::Success).await;
}

/// Records a successful action that erased the account of whoever took it.
///
/// Without an actor: the column references `users`, and naming the erased account would have the
/// sink drop the record.
pub(crate) async fn audit_erased_actor(
    state: &AppState,
    action: &'static str,
    target: &str,
    detail: &Value,
) {
    let event = AuditEvent::new(action)
        .target(target)
        .detail(detail.clone())
        .outcome(AuditOutcome::Success);
    state.audit.record(event).await;
}

/// Records a privileged action that was attempted and failed.
///
/// Distinct from a denial: the caller was entitled to act, and the action did not take
/// effect. Both matter after an incident, and collapsing them loses the distinction
/// between "was refused" and "tried and broke".
pub(crate) async fn audit_failure(
    state: &AppState,
    user: &AuthUser,
    action: &'static str,
    target: &str,
    detail: &Value,
) {
    record(state, user, action, target, detail, AuditOutcome::Failure).await;
}

/// Records an action on an unauthenticated route.
///
/// The credential endpoints have no [`AuthUser`] to carry the actor or the request origin,
/// yet they are exactly where an audit trail earns its keep: a burst of failed logins, or
/// a refresh-token reuse, is the clearest signal of compromise this system can emit.
///
/// `actor` is the account the attempt *targeted* where that is known (a real user typed
/// the wrong password) and `None` where it is not (the identifier matched nobody).
pub(crate) async fn audit_anonymous(
    state: &AppState,
    client: &ClientContext,
    actor: Option<UserId>,
    action: &'static str,
    target: &str,
    detail: &Value,
    outcome: AuditOutcome,
) {
    // Every credential endpoint funnels through here, which makes it the one place the
    // authentication outcome becomes a metric as well as a row. The audit log answers "who,
    // when, from where" and needs a query; this answers "is something hammering us right now"
    // and needs a graph. Both labels are `&'static str`, so neither is caller-controlled.
    metrics::counter!(
        "auth_attempts_total",
        "operation" => action,
        "result" => outcome.as_str(),
    )
    .increment(1);

    let mut event = AuditEvent::new(action)
        .target(target)
        .detail(detail.clone())
        .outcome(outcome)
        .client(client.ip.clone(), client.user_agent.clone());
    if let Some(actor) = actor {
        event = event.actor(actor);
    }
    state.audit.record(event).await;
}

/// Records a spent export download ticket. The route has no [`AuthUser`]; the ticket names the
/// account.
pub(crate) async fn audit_download(
    state: &AppState,
    client: &ClientContext,
    subject: UserId,
    job: uuid::Uuid,
    volume: u32,
) {
    let event = AuditEvent::new("account.export.downloaded")
        .actor(subject)
        .target(job.to_string())
        .detail(serde_json::json!({ "volume": volume }))
        .client(client.ip.clone(), client.user_agent.clone());
    state.audit.record(event).await;
}

async fn record(
    state: &AppState,
    user: &AuthUser,
    action: &'static str,
    target: &str,
    detail: &Value,
    outcome: AuditOutcome,
) {
    state
        .audit
        .record(
            user.event(action)
                .target(target)
                .detail(detail.clone())
                .outcome(outcome),
        )
        .await;
}
