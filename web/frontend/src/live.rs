//! Owns the live per-user notification stream (`docs/ARCHITECTURE.md` §14, §17.4).
//!
//! Connects to `/v1/me/stream`, updating the rail's unread badge, refreshing the token on a
//! `session` event (the account's claims changed) and refetching the features on a `features`
//! event. A dropped stream fails silently and just waits for the next navigation refetch.
//!
//! The query credential is a single-use ticket instead of the access token, so a transport's
//! own reconnect would replay a spent ticket into a `401` loop: [`run`] reconnects itself
//! instead, minting a fresh ticket each attempt (which also re-triggers the suspension check).

use crate::api::Api;
use crate::components::UnreadBadge;
use crate::i18n::Translator;
use crate::models::LiveNotification;
use crate::state::branding::Branding;
use crate::state::capabilities::CapabilitySet;
use dioxus::prelude::*;
use tessera_client::Mode;

/// The stream's event names this subscribes to.
const EVENTS: [&str; 3] = ["notification", SESSION_EVENT, FEATURES_EVENT];
/// Sent when the account's token claims changed (a grant, a suspension, a rename).
const SESSION_EVENT: &str = "session";
/// Sent when an operator switched a feature.
const FEATURES_EVENT: &str = "features";

/// First wait after a failed attempt; doubles up to [`RECONNECT_BACKOFF_MAX_MS`].
const RECONNECT_BACKOFF_START_MS: u32 = 1_000;
/// Ceiling on the reconnect wait. The stream is a nicety, so a slow retry is the right failure.
const RECONNECT_BACKOFF_MAX_MS: u32 = 60_000;
/// How long an attempt has to stay open before it counts as having worked.
///
/// The API deliberately ends each stream at the token's lifetime, which looks identical to a
/// failure here: duration tells them apart: a refused ticket fails in milliseconds, a served
/// stream lasts minutes. Without this, a healthy stream would ratchet the backoff up every
/// time it's recycled.
const SETTLED_MS: f64 = 5_000.0;

/// Subscribes to the live-notification stream, updating `badge` as pushes arrive.
///
/// Runs until dropped: the caller's `use_resource` does that on a token change or sign-out,
/// closing the stream.
pub(crate) async fn run(
    api: Api,
    badge: UnreadBadge,
    i18n: Translator,
    branding: Signal<Branding>,
    capabilities: CapabilitySet,
) {
    let mut backoff_ms = RECONNECT_BACKOFF_START_MS;
    loop {
        // A fresh ticket per attempt: redeeming one spends it.
        let Ok(response) = api.client().stream_ticket().send().await else {
            // Covers a gone-away session (401) and a suspension (403); backing off instead of
            // giving up resumes a recovered session without a reload.
            crate::platform::sleep_ms(backoff_ms).await;
            backoff_ms = backoff_ms.saturating_mul(2).min(RECONNECT_BACKOFF_MAX_MS);
            continue;
        };
        let ticket = response.into_inner().ticket;

        // The attempt that served a real stream resets the wait; a run of failures backs off.
        if consume(&api, &ticket, badge, i18n, branding, capabilities).await {
            backoff_ms = RECONNECT_BACKOFF_START_MS;
        }
        crate::platform::sleep_ms(backoff_ms).await;
        backoff_ms = backoff_ms.saturating_mul(2).min(RECONNECT_BACKOFF_MAX_MS);
    }
}

/// Opens one stream with `ticket` and pumps it until it ends.
///
/// Returns whether the attempt is judged to have *worked*: see [`SETTLED_MS`] for why that is a
/// duration instead of a status.
async fn consume(
    api: &Api,
    ticket: &str,
    badge: UnreadBadge,
    i18n: Translator,
    branding: Signal<Branding>,
    capabilities: CapabilitySet,
) -> bool {
    let url = format!("{}{}", api.base_url(), crate::api::stream_url(ticket));
    let Some(mut stream) = crate::platform::subscribe(&url, &EVENTS).await else {
        // A malformed URL or a refused connection; neither is actionable here.
        return false;
    };

    let started = crate::platform::now_ms();
    let mut badge = badge.0;
    while let Some((name, text)) = stream.next().await {
        match name.as_str() {
            SESSION_EVENT => {
                // The account's claims changed: the token in hand is stale, so replace it now
                // instead of waiting for a call to be refused.
                let keeper = api.keeper();
                keeper.ensure_fresh(Mode::After(keeper.generation())).await;
                continue;
            }
            FEATURES_EVENT => {
                capabilities.refetch_features();
                continue;
            }
            _ => {}
        }
        if let Ok(push) = serde_json::from_str::<LiveNotification>(&text) {
            // Read before the write: the toast is owed only for what *arrived*, and the push
            // carries a running total instead of an event. A recount that lands lower (the
            // reader cleared the inbox in another window) must not announce anything.
            let previous = *badge.peek();
            badge.set(push.unread_count);
            announce(api, i18n, branding, previous, push.unread_count).await;
        }
    }

    stream.close();
    crate::platform::now_ms() - started >= SETTLED_MS
}

/// Raises an OS notification for a push that added something to the inbox.
///
/// The push body carries only the recomputed count, so the *subject* has to be fetched: one
/// request for the newest row, worded by the inbox screen's own parser so the toast and the row
/// never disagree. Pushes are rare (a chapter landing), so this is not a poll in disguise.
///
/// Silent on every failure. A toast nobody could be shown is not worth interrupting a reader
/// over, and the badge behind it is already correct.
#[cfg(feature = "desktop")]
async fn announce(
    api: &Api,
    i18n: Translator,
    branding: Signal<Branding>,
    previous: i64,
    current: i64,
) {
    if current <= previous || !crate::platform::notifications_enabled() {
        return;
    }
    let Ok(response) = api.client().notifications().limit(1).offset(0).send().await else {
        return;
    };
    let Some(newest) = response.into_inner().items.first().cloned() else {
        return;
    };
    // The deployment's name, threaded down, not looked up: this runs in a spawned
    // stream loop, and a context lookup from outside a render is not something to rely on for
    // the one string that tells the reader whose app is interrupting them.
    let summary = branding.peek().name.clone();
    crate::platform::notify(
        &summary,
        &crate::views::notifications::headline(&newest, i18n),
    );
}

/// Nothing to raise: the browser build has the bell, the rail badge and the tab title, and asking
/// for the `Notification` permission is a decision for a screen to make, not a background stream.
#[cfg(feature = "web")]
#[expect(
    clippy::unused_async,
    reason = "mirrors the desktop signature, which fetches the subject of the toast"
)]
async fn announce(
    _api: &Api,
    _i18n: Translator,
    _branding: Signal<Branding>,
    _previous: i64,
    _current: i64,
) {
}
