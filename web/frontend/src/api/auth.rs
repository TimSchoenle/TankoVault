//! Owns how this app refreshes its access token: the [`Refresher`] the shared
//! [`tessera_client::Keeper`] drives, and keeping the browser's tabs on one token.

use crate::platform;
use crate::state::{jwt, use_session, Session};
use dioxus::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use tankovault_api_client::Client;
use tessera_client::{Claim, Election, Pending, RefreshOutcome, Refresher, TabMessage};

/// How long before the access token's `exp` it is refreshed: comfortably inside any configured
/// `auth.access_ttl_minutes`.
pub(crate) const REFRESH_BUFFER_MS: f64 = 60_000.0;

/// How often a tab that lost the refresh election checks whether the leader answered.
const FOLLOWER_POLL_MS: u32 = 100;

/// Refreshes through `POST /v1/auth/refresh`, letting another tab do it where one is already
/// about to.
#[derive(Clone)]
pub(crate) struct SessionRefresher {
    session: Session,
    base: CopyValue<String>,
    shared: Rc<Shared>,
}

#[derive(Default)]
struct Shared {
    election: RefCell<Election>,
    /// Bumped whenever a peer tab answers with a token or a sign-out, which is what a tab that
    /// lost the election waits for. A counter, not the token: a peer's sign-out reaches a tab
    /// that holds no token yet, and a token that arrived during the election still counts.
    peer_answers: Cell<u64>,
    /// The refresh running right now, which a new caller joins instead of starting another.
    in_flight: RefCell<Option<Pending<RefreshOutcome>>>,
    /// When the current token expires by this tab's clock: see [`SessionRefresher::remaining_ms`].
    expiry: Cell<Option<LocalExpiry>>,
}

/// A token's `exp` claim, and the local time it expires at.
#[derive(Clone, Copy)]
struct LocalExpiry {
    exp: i64,
    at_ms: f64,
}

impl SessionRefresher {
    pub(crate) fn new(session: Session, base: CopyValue<String>) -> Self {
        Self {
            session,
            base,
            shared: Rc::default(),
        }
    }

    /// Records a peer tab's intent to refresh.
    fn record_claim(&self, claim: Claim) {
        self.shared
            .election
            .borrow_mut()
            .record(claim, platform::now_ms());
    }

    /// Records that `tab` answered, with a token or a sign-out.
    fn peer_answered(&self, tab: u64) {
        self.shared.election.borrow_mut().forget(tab);
        self.shared
            .peer_answers
            .set(self.shared.peer_answers.get() + 1);
    }

    /// Runs one refresh to completion: through a peer tab if one is about to, else the server.
    async fn run(&self) -> RefreshOutcome {
        if platform::tabs_supported() {
            if let Some(outcome) = self.follow_peer().await {
                return outcome;
            }
        }
        self.refresh_from_server().await
    }

    /// Announces this tab's intent and, if an earlier tab claimed the refresh, waits for its
    /// answer. `None` means this tab should refresh itself: it leads, or the leader never answered.
    async fn follow_peer(&self) -> Option<RefreshOutcome> {
        let answers = self.shared.peer_answers.get();
        let now = platform::now_ms();
        let mine = Claim {
            at_ms: now,
            tab: platform::tab_id(),
        };
        self.shared.election.borrow_mut().record(mine, now);
        post(&TabMessage::Intent {
            tab: mine.tab,
            at_ms: mine.at_ms,
        });
        platform::sleep_ms(tessera_client::ELECTION_MS).await;

        let mut waited = 0;
        loop {
            if self.shared.peer_answers.get() != answers {
                return Some(if self.session.token.peek().is_some() {
                    RefreshOutcome::Fresh
                } else {
                    RefreshOutcome::SignedOut
                });
            }
            if waited == 0
                && self
                    .shared
                    .election
                    .borrow()
                    .leads(mine, platform::now_ms())
            {
                return None;
            }
            if waited >= tessera_client::FOLLOWER_WAIT_MS {
                return None;
            }
            platform::sleep_ms(FOLLOWER_POLL_MS).await;
            waited += FOLLOWER_POLL_MS;
        }
    }

    async fn refresh_from_server(&self) -> RefreshOutcome {
        // Cookie-authenticated, so no bearer token; it still needs the absolute base URL, since
        // reqwest rejects a relative path outright.
        let base = self.base.read().clone();
        let client = Client::new_with_client(&base, super::build_http_client(None));
        let before = self.session.token.peek().clone();
        match client.refresh().send().await {
            Ok(response) => {
                let token = response.into_inner().access_token;
                adopt_refreshed(self.session, before.as_deref(), token)
            } // Only a genuine 401 means the session is gone (expired, rotated away or
            // reuse-revoked). Anything else leaves the cookie valid and is retried.
            Err(e) if e.status() == Some(reqwest::StatusCode::UNAUTHORIZED) => {
                self.session.clear();
                RefreshOutcome::SignedOut
            }
            Err(_) => RefreshOutcome::Transient,
        }
    }
}

impl Refresher for SessionRefresher {
    /// Measured on this tab's clock from when it first saw the token, not by comparing `exp`
    /// with the wall clock: a device clock running ahead by more than a token lifetime made every
    /// token look expired, and every call then refreshed first. `exp - iat` is the lifetime the
    /// server granted; the loop in `Shell` looks at the token within seconds of its arrival.
    fn remaining_ms(&self) -> Option<f64> {
        let token = self.session.token.peek().clone()?;
        let Some(exp) = jwt::expires_at(&token) else {
            return self.session.expires_in_ms();
        };
        let now = platform::now_ms();
        let known = self.shared.expiry.get().filter(|known| known.exp == exp);
        let expiry = match (known, jwt::issued_at(&token)) {
            (Some(known), _) => known,
            (None, Some(iat)) => {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "a token lifetime in seconds is far below f64's exact-integer range"
                )]
                let lifetime_ms = (exp - iat) as f64 * 1_000.0;
                let fresh = LocalExpiry {
                    exp,
                    at_ms: now + lifetime_ms,
                };
                self.shared.expiry.set(Some(fresh));
                fresh
            }
            (None, None) => return self.session.expires_in_ms(),
        };
        Some(expiry.at_ms - now)
    }

    /// Joins the refresh already running, or starts one on a task the app owns.
    ///
    /// Owned by the app, not by the caller: a caller dropped mid-refresh (a screen left, a
    /// resource restarted) used to drop the request with it and release the lock, and the next
    /// caller then rotated the same refresh token a second time.
    async fn refresh(&self) -> RefreshOutcome {
        let existing = self.shared.in_flight.borrow().clone();
        let pending = if let Some(pending) = existing {
            pending
        } else {
            let pending = Pending::default();
            *self.shared.in_flight.borrow_mut() = Some(pending.clone());
            let refresher = self.clone();
            let producer = pending.clone();
            dioxus::dioxus_core::spawn_forever(async move {
                let outcome = refresher.run().await;
                *refresher.shared.in_flight.borrow_mut() = None;
                producer.resolve(outcome);
            });
            pending
        };
        pending.wait().await
    }
}

/// Installs a refreshed token, unless the session changed while the request was in flight.
///
/// A sign-out that landed mid-refresh must stay a sign-out: installing the token would sign the
/// reader back in. Clearing again also forgets, on desktop, the credential the response just
/// wrote back into the cookie jar. A sign-in that landed meanwhile keeps its own token.
fn adopt_refreshed(session: Session, before: Option<&str>, token: String) -> RefreshOutcome {
    match resolve_refreshed(before, session.token.peek().as_deref()) {
        Refreshed::Install => {
            session.set_token(token);
            RefreshOutcome::Fresh
        }
        Refreshed::SignedOutMeanwhile => {
            session.clear();
            RefreshOutcome::SignedOut
        }
        Refreshed::ReplacedMeanwhile => RefreshOutcome::Fresh,
    }
}

/// What to do with a refreshed token, given the token held when the request left and now.
#[derive(Debug, PartialEq, Eq)]
enum Refreshed {
    Install,
    SignedOutMeanwhile,
    ReplacedMeanwhile,
}

fn resolve_refreshed(before: Option<&str>, now: Option<&str>) -> Refreshed {
    match (before, now) {
        (Some(_), None) => Refreshed::SignedOutMeanwhile,
        (before, Some(now)) if before != Some(now) => Refreshed::ReplacedMeanwhile,
        _ => Refreshed::Install,
    }
}

fn post(message: &TabMessage) {
    if let Some(text) = message.encode() {
        platform::tabs_post(&text);
    }
}

/// Whether a token broadcast by a peer may replace `current`.
///
/// The channel is open to any script on the origin, so a peer's token is input, not truth: it
/// must decode, and must outlive the token held, which also stops a delayed message from
/// replacing a fresher one.
fn adoptable(incoming: &str, current: Option<&str>) -> bool {
    let Some(exp) = jwt::expires_at(incoming) else {
        return false;
    };
    current
        .and_then(jwt::expires_at)
        .is_none_or(|held| exp > held)
}

/// What to tell the other tabs after this tab's token became `token`, given the token last
/// exchanged with them; `None` when it came from them, so it is not echoed back.
fn outgoing(token: Option<&str>, synced: Option<&str>, tab: u64) -> Option<TabMessage> {
    if token == synced {
        return None;
    }
    Some(match token {
        Some(access_token) => TabMessage::Token {
            tab,
            access_token: access_token.to_owned(),
        },
        None => TabMessage::SignedOut { tab },
    })
}

/// Keeps this tab's session in step with the others: adopts a token or a sign-out another tab
/// broadcast, records their refresh intents, and broadcasts this tab's own changes.
///
/// Call once, in the component that provides the API. A no-op on desktop, which runs one
/// instance.
pub(crate) fn use_tab_sync() {
    let session = use_session();
    let api = super::use_api();
    // The token last exchanged with the other tabs, in either direction. What arrived from a
    // peer is recorded here before it is applied, so the effect below does not echo it back:
    // without that, two tabs would bounce one token between them forever.
    let mut synced = use_signal(|| None::<String>);

    use_future(move || async move {
        let Some(mut listener) = platform::tabs_listen() else {
            return;
        };
        let keeper = api.keeper();
        let refresher = keeper.refresher();
        loop {
            let text = listener.next().await;
            let Some(message) = TabMessage::decode(&text) else {
                continue;
            };
            if message.tab() == platform::tab_id() {
                continue;
            }
            match message {
                TabMessage::Intent { tab, at_ms } => refresher.record_claim(Claim { at_ms, tab }),
                TabMessage::Token { tab, access_token } => {
                    let current = session.token.peek().clone();
                    if adoptable(&access_token, current.as_deref()) {
                        synced.set(Some(access_token.clone()));
                        session.set_token(access_token);
                        keeper.note_external_refresh();
                    }
                    refresher.peer_answered(tab);
                }
                TabMessage::SignedOut { tab } => {
                    if session.token.peek().is_some() {
                        synced.set(None);
                        session.clear();
                    }
                    refresher.peer_answered(tab);
                }
            }
        }
    });

    use_effect(move || {
        let token = session.token.read().clone();
        let last = synced.peek().clone();
        if let Some(message) = outgoing(token.as_deref(), last.as_deref(), platform::tab_id()) {
            post(&message);
            synced.set(token);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{adoptable, outgoing, resolve_refreshed, Refreshed};
    use base64::Engine as _;
    use tessera_client::TabMessage;

    fn token(exp: i64) -> String {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(format!(r#"{{"sub":"reader","exp":{exp}}}"#));
        format!("header.{payload}.signature")
    }

    /// Two tabs bouncing one token between them forever is the loop `synced` exists to stop: a
    /// token adopted from a peer must not be broadcast back.
    #[test]
    fn a_token_from_a_peer_is_not_echoed_but_local_changes_are_broadcast() {
        let peer = token(2_000);
        assert_eq!(
            outgoing(Some(&peer), Some(&peer), 1),
            None,
            "adopted from a peer"
        );

        let signed_in = token(3_000);
        assert!(matches!(
            outgoing(Some(&signed_in), Some(&peer), 1),
            Some(TabMessage::Token { tab: 1, .. })
        ));
        assert_eq!(
            outgoing(None, Some(&signed_in), 1),
            Some(TabMessage::SignedOut { tab: 1 })
        );
        assert_eq!(outgoing(None, None, 1), None, "nothing happened at boot");
    }

    #[test]
    fn a_peer_token_must_decode_and_outlive_the_one_held() {
        assert!(adoptable(&token(2_000), None));
        assert!(adoptable(&token(2_000), Some(&token(1_000))));
        assert!(
            !adoptable(&token(1_000), Some(&token(2_000))),
            "a stale delivery"
        );
        assert!(!adoptable("not-a-jwt", None), "garbage on the channel");
    }

    /// The bug the security review caught: a refresh still in flight when the reader signed out
    /// installed its token on arrival, signing them back in.
    #[test]
    fn a_refresh_that_outlives_a_sign_out_is_discarded() {
        let held = token(1_000);
        assert_eq!(
            resolve_refreshed(Some(&held), None),
            Refreshed::SignedOutMeanwhile
        );
        assert_eq!(
            resolve_refreshed(Some(&held), Some(&held)),
            Refreshed::Install
        );
        assert_eq!(
            resolve_refreshed(None, None),
            Refreshed::Install,
            "boot adoption"
        );
        assert_eq!(
            resolve_refreshed(None, Some(&token(2_000))),
            Refreshed::ReplacedMeanwhile,
            "a sign-in during the refresh keeps its own token"
        );
    }
}
