//! Owns how this app refreshes its access token: the [`Refresher`] the shared
//! [`tessera_client::Keeper`] drives, and keeping the browser's tabs on one token.

use crate::platform;
use crate::state::{jwt, use_session, Ended, Session};
use dioxus::prelude::*;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use tankovault_api_client::Client;
use tessera_client::{Claim, Election, Keeper, Pending, RefreshOutcome, Refresher, TabMessage};

/// How long before the access token's `exp` it is refreshed: comfortably inside any configured
/// `auth.access_ttl_minutes`.
pub(crate) const REFRESH_BUFFER_MS: f64 = 60_000.0;

/// How long a refresh request may take before it counts as a transient failure. Without a
/// deadline, an endpoint that accepted the connection and never answered held every call waiting
/// on the shared refresh until the browser gave up on the request.
const REFRESH_DEADLINE_MS: u32 = 15_000;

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

    /// The session this refreshes.
    pub(crate) fn session(&self) -> Session {
        self.session
    }

    /// Takes a peer tab's word for when its token expires on this device's clock.
    fn adopt_peer_expiry(&self, token: &str, at_ms: f64) {
        if let Some(exp) = jwt::expires_at(token) {
            self.shared.expiry.set(Some(LocalExpiry { exp, at_ms }));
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
    ///
    /// The session's change count is bound here, before any wait: a sign-in and sign-out during
    /// the tab election must still stop this attempt from installing a token.
    async fn run(&self) -> RefreshOutcome {
        attempt(
            self.session,
            async {
                if platform::tabs_supported() {
                    self.follow_peer().await
                } else {
                    None
                }
            },
            || self.request_refresh(),
        )
        .await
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

    async fn request_refresh(&self) -> Answer {
        // Cookie-authenticated, so no bearer token; it still needs the absolute base URL, since
        // reqwest rejects a relative path outright.
        let base = self.base.read().clone();
        let client = Client::new_with_client(
            &base,
            super::build_refresh_client(),
            super::dpop::signer(self.session, None),
        );
        let request = async move {
            match client.refresh().send().await {
                Ok(response) => Answer::Token(response.into_inner().access_token),
                // Only a genuine 401 means the session is gone (expired, rotated away or
                // reuse-revoked). Anything else leaves the cookie valid and is retried.
                Err(e) if e.status() == Some(reqwest::StatusCode::UNAUTHORIZED) => {
                    Answer::Unauthorized
                }
                Err(_) => Answer::Transient,
            }
        };
        within_deadline(request, platform::sleep_ms(REFRESH_DEADLINE_MS)).await
    }
}

/// `request`'s answer, or [`Answer::Transient`] if `deadline` comes first: the session is left as
/// it is and every call waiting on the refresh is released.
async fn within_deadline(
    request: impl Future<Output = Answer>,
    deadline: impl Future<Output = ()>,
) -> Answer {
    let request = std::pin::pin!(request);
    let deadline = std::pin::pin!(deadline);
    match futures_util::future::select(request, deadline).await {
        futures_util::future::Either::Left((answer, _)) => answer,
        futures_util::future::Either::Right(((), _)) => Answer::Transient,
    }
}

/// One refresh attempt against `session`: wait for a peer tab through `follow`, else `request`
/// one, applying the answer only to the session that asked.
///
/// The change count is bound before any wait: a sign-in and sign-out during the tab election
/// must still stop this attempt from requesting, let alone installing, a token.
async fn attempt<Req>(
    session: Session,
    follow: impl Future<Output = Option<RefreshOutcome>>,
    request: impl FnOnce() -> Req,
) -> RefreshOutcome
where
    Req: Future<Output = Answer>,
{
    let changes = session.changes();
    if !may_refresh(session.token.peek().is_some(), changes) {
        return RefreshOutcome::SignedOut;
    }
    if let Some(outcome) = follow.await {
        return outcome;
    }
    if session.changes() != changes {
        // A newer token stands; a sign-out stays a sign-out.
        let holds_token = session.token.peek().is_some();
        return if holds_token {
            RefreshOutcome::Fresh
        } else {
            RefreshOutcome::SignedOut
        };
    }
    let answer = request().await;
    settle(session, changes, answer)
}

/// What the refresh endpoint answered.
enum Answer {
    Token(String),
    Unauthorized,
    Transient,
}

/// Applies a refresh's `answer` to `session`, unless the session moved since `changes` was read.
fn settle(session: Session, changes: u64, answer: Answer) -> RefreshOutcome {
    // Bound before acting: a token read guard held across the writes below panics with
    // `AlreadyBorrowed`.
    let meanwhile = resolve_meanwhile(session.changes() != changes, session.token.peek().is_some());
    match (answer, meanwhile) {
        (Answer::Token(token), Meanwhile::Unchanged) => {
            session.set_token(token);
            RefreshOutcome::Fresh
        }
        (Answer::Transient, Meanwhile::Unchanged) => RefreshOutcome::Transient,
        // A 401 for the session that asked, or a sign-out while this was in flight (here or in
        // another tab, with or without a token held). Installing an answer would sign the reader
        // back in; clearing again also forgets, on desktop, the credential it wrote back.
        (Answer::Unauthorized, Meanwhile::Unchanged) | (_, Meanwhile::SignedOut) => {
            session.clear();
            RefreshOutcome::SignedOut
        }
        // A sign-in or a peer's token landed meanwhile and is newer than this answer, a failure
        // included: a late 401 must not end the session that replaced it.
        (_, Meanwhile::Replaced) => RefreshOutcome::Fresh,
    }
}

/// Applies a peer tab's sign-out: recorded as exchanged so it is not echoed back, then cleared.
///
/// Even without a token held: the clear marks the session changed, which is what stops a
/// boot-time adoption already in flight from installing its answer.
fn apply_peer_sign_out(session: Session, mut synced: Signal<Option<String>>, sid: Option<String>) {
    synced.set(None);
    session.clear_after_peer();
    session.note_ended(sid);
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

/// Whether a refresh may start: with a token held, or, without one, only while the session has
/// never changed since boot (`changes == 0`), which is the adoption from the refresh cookie.
///
/// Any later refresh without a token would follow a sign-out, and the cookie a failed logout
/// left behind would sign the reader back in.
fn may_refresh(holds_token: bool, changes: u64) -> bool {
    holds_token || changes == 0
}

/// How the session moved while a refresh was in flight.
#[derive(Debug, PartialEq, Eq)]
enum Meanwhile {
    Unchanged,
    SignedOut,
    Replaced,
}

fn resolve_meanwhile(changed: bool, holds_token: bool) -> Meanwhile {
    match (changed, holds_token) {
        (false, _) => Meanwhile::Unchanged,
        (true, false) => Meanwhile::SignedOut,
        (true, true) => Meanwhile::Replaced,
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
/// must decode, must not have expired by the sender's own account (a message delivered after a
/// suspended tab resumes can be stale), and must outlive the token held, which also stops a
/// delayed message from replacing a fresher one.
///
/// With no token held, a tab that saw a session end (its own, or one a peer's sign-out named)
/// takes only a token from a session minted after it: a peer's renewal posted before the
/// sign-out can arrive after it, and while the logout request failed that token is still valid
/// and would sign the reader back in. A token with no `sid` cannot show it is newer and is
/// refused there, and so is every token after an end that named no session, since nothing can
/// be shown newer than it; boot, before any sign-out, takes either.
///
/// "Newer" compares session ids, which are `UUIDv7`s minted when each session began, not at
/// renewal: a renewal of the ended session carries its own id and is refused by equality, and a
/// different session sorting after it was begun after it, give or take the clock skew between
/// API replicas, which is far below a session's age.
fn adoptable(
    incoming: &str,
    expires_at_ms: f64,
    current: Option<&str>,
    ended: Option<&Ended>,
    now_ms: f64,
) -> bool {
    let Some(exp) = jwt::expires_at(incoming) else {
        return false;
    };
    let after_sign_out = match (current, ended) {
        (None, Some(ended)) => jwt::session_id(incoming).is_some_and(|sid| {
            ended
                .sid
                .as_deref()
                .is_some_and(|old| jwt::newer_session(&sid, old))
        }),
        _ => true,
    };
    expires_at_ms > now_ms
        && after_sign_out
        && current
            .and_then(jwt::expires_at)
            .is_none_or(|held| exp > held)
}

/// Installs a peer tab's token into `session` if [`adoptable`], then runs `adopted`; whether it
/// did.
///
/// Only an installed token answers a tab waiting on the election: counting a refused one had
/// `follow_peer` report the token the server had just refused as fresh, and the call retried
/// with it into another `401`.
fn take_peer_token(
    session: Session,
    mut synced: Signal<Option<String>>,
    incoming: &str,
    expires_at_ms: f64,
    now_ms: f64,
    adopted: impl FnOnce(),
) -> bool {
    let current = session.token.peek().clone();
    let ended = session.ended();
    if !adoptable(
        incoming,
        expires_at_ms,
        current.as_deref(),
        ended.as_ref(),
        now_ms,
    ) {
        return false;
    }
    synced.set(Some(incoming.to_owned()));
    session.set_token(incoming.to_owned());
    adopted();
    true
}

/// What to tell the other tabs after this tab's token became `token`, given the token last
/// exchanged with them; `None` when it came from them, so it is not echoed back. A sign-out
/// names `ended`, the session that ended.
fn outgoing(
    token: Option<&str>,
    synced: Option<&str>,
    tab: u64,
    expires_at_ms: f64,
    ended: Option<&str>,
) -> Option<TabMessage> {
    if token == synced {
        return None;
    }
    Some(match token {
        Some(access_token) => TabMessage::Token {
            tab,
            access_token: access_token.to_owned(),
            expires_at_ms,
        },
        None => TabMessage::SignedOut {
            tab,
            sid: ended.map(str::to_owned),
        },
    })
}

/// What a peer's message does besides changing the session.
trait PeerEffects {
    /// A peer announced it is about to refresh.
    fn claim(&self, claim: Claim);
    /// This tab installed a peer's token.
    fn adopted(&self, token: &str, expires_at_ms: f64);
    /// A peer answered a tab waiting on the election.
    fn answered(&self, tab: u64);
}

impl PeerEffects for Keeper<SessionRefresher> {
    fn claim(&self, claim: Claim) {
        self.refresher().record_claim(claim);
    }

    fn adopted(&self, token: &str, expires_at_ms: f64) {
        self.refresher().adopt_peer_expiry(token, expires_at_ms);
        self.note_external_refresh();
    }

    fn answered(&self, tab: u64) {
        self.refresher().peer_answered(tab);
    }
}

/// Applies one message from another tab to `session`.
fn receive(
    message: TabMessage,
    session: Session,
    synced: Signal<Option<String>>,
    now_ms: f64,
    effects: &impl PeerEffects,
) {
    match message {
        TabMessage::Intent { tab, at_ms } => effects.claim(Claim { at_ms, tab }),
        TabMessage::Token {
            tab,
            access_token,
            expires_at_ms,
        } => {
            take_peer_token(
                session,
                synced,
                &access_token,
                expires_at_ms,
                now_ms,
                || {
                    effects.adopted(&access_token, expires_at_ms);
                    effects.answered(tab);
                },
            );
        }
        TabMessage::SignedOut { tab, sid } => {
            apply_peer_sign_out(session, synced, sid);
            effects.answered(tab);
        }
    }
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
        loop {
            let text = listener.next().await;
            let Some(message) = TabMessage::decode(&text) else {
                continue;
            };
            if message.tab() == platform::tab_id() {
                continue;
            }
            receive(message, session, synced, platform::now_ms(), &*keeper);
        }
    });

    use_effect(move || {
        let token = session.token.read().clone();
        let last = synced.peek().clone();
        let expires_at_ms = api
            .keeper()
            .refresher()
            .remaining_ms()
            .map_or(0.0, |remaining| platform::now_ms() + remaining);
        let ended = session.ended().and_then(|ended| ended.sid);
        if let Some(message) = outgoing(
            token.as_deref(),
            last.as_deref(),
            platform::tab_id(),
            expires_at_ms,
            ended.as_deref(),
        ) {
            post(&message);
            synced.set(token);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        adoptable, apply_peer_sign_out, attempt, may_refresh, outgoing, receive, resolve_meanwhile,
        settle, take_peer_token, within_deadline, Answer, Meanwhile, PeerEffects,
    };
    use crate::state::Session;
    use base64::Engine as _;
    use dioxus::dioxus_core::{NoOpMutations, ScopeId, VirtualDom};
    use dioxus::prelude::*;
    use tessera_client::{RefreshOutcome, TabMessage};

    /// Drives an already-runnable future to completion: the futures here never wait on I/O.
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
        }
    }

    /// Runs `body` where signals can be created and written, as the app's runtime would.
    fn in_runtime(body: impl FnOnce()) {
        let mut dom = VirtualDom::new(|| rsx! {});
        dom.rebuild(&mut NoOpMutations);
        dom.in_scope(ScopeId::APP, body);
    }

    fn token(exp: i64) -> String {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(format!(r#"{{"sub":"reader","exp":{exp}}}"#));
        format!("header.{payload}.signature")
    }

    fn session_token(sid: &str, exp: i64) -> String {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(format!(r#"{{"sub":"reader","sid":"{sid}","exp":{exp}}}"#));
        format!("header.{payload}.signature")
    }

    /// The review caught it: a refresh endpoint that accepted the connection and never answered
    /// held the shared refresh, and every call waiting on it, with no deadline.
    #[test]
    fn a_refresh_that_never_answers_is_transient_at_the_deadline() {
        assert!(matches!(
            block_on(within_deadline(
                std::future::pending(),
                std::future::ready(())
            )),
            Answer::Transient
        ));
        assert!(matches!(
            block_on(within_deadline(
                std::future::ready(Answer::Unauthorized),
                std::future::pending()
            )),
            Answer::Unauthorized
        ));
    }

    const OLDER: &str = "01900000-0000-7000-8000-000000000001";
    const ENDED: &str = "01900000-0000-7000-8000-000000000002";
    const NEWER: &str = "01900000-0000-7000-8000-000000000003";

    /// Takes a peer token into `session`, counting how often the handler's follow-up ran.
    fn take(session: Session, incoming: &str, now: f64) -> (bool, u32) {
        let synced = Signal::new(None::<String>);
        let mut answered = 0;
        let took = take_peer_token(session, synced, incoming, now + 1.0, now, || answered += 1);
        (took, answered)
    }

    /// The review caught it: a peer's renewal posted before this tab signed out arrived after
    /// it, found no token held, and signed the reader back in. A different session is not enough
    /// either: only one minted after the end is a newer sign-in.
    #[test]
    fn after_a_sign_out_only_a_newer_session_is_taken() {
        in_runtime(|| {
            let now = 1_000.0;
            let session = Session::new();
            session.set_token(session_token(ENDED, 2_000));
            session.clear();

            assert_eq!(take(session, &session_token(ENDED, 3_000), now), (false, 0));
            assert_eq!(take(session, &session_token(OLDER, 3_000), now), (false, 0));
            assert_eq!(
                take(session, &token(3_000), now),
                (false, 0),
                "a token that cannot name its session"
            );
            assert_eq!(session.token.peek().clone(), None);
            assert_eq!(
                take(session, &session_token(NEWER, 3_000), now),
                (true, 1),
                "a newer sign-in in another tab"
            );
        });
    }

    /// The review caught it: a peer's sign-out reaching a tab that held no token recorded no
    /// ended session, so a late renewal of that session still signed the tab in. The sign-out now
    /// names the session.
    #[test]
    fn a_peer_sign_out_names_the_session_a_tokenless_tab_then_refuses() {
        in_runtime(|| {
            let now = 1_000.0;
            let session = Session::new();
            let wire = super::outgoing(None, Some("t"), 9, 0.0, Some(ENDED))
                .and_then(|message| message.encode())
                .expect("a sign-out is broadcast");
            let Some(TabMessage::SignedOut { sid, .. }) = TabMessage::decode(&wire) else {
                panic!("a sign-out decodes as one");
            };
            apply_peer_sign_out(session, Signal::new(None), sid);

            assert_eq!(take(session, &session_token(ENDED, 3_000), now), (false, 0));
            assert_eq!(take(session, &session_token(NEWER, 3_000), now), (true, 1));
        });
    }

    /// The review caught it: a sign-out that named no session (an older tab's) left a tokenless
    /// tab taking any token with a `sid`, a late renewal of the ended session included.
    #[test]
    fn after_an_unnamed_sign_out_no_peer_token_is_taken() {
        in_runtime(|| {
            let session = Session::new();
            apply_peer_sign_out(session, Signal::new(None), None);
            assert_eq!(
                take(session, &session_token(NEWER, 3_000), 1_000.0),
                (false, 0)
            );
        });
    }

    /// The review caught it: after a named end, a later unnamed sign-out kept the older name, so
    /// a late renewal of the session that unnamed sign-out ended still cleared the bar.
    #[test]
    fn an_unnamed_sign_out_after_a_named_end_refuses_every_peer_token() {
        in_runtime(|| {
            let session = Session::new();
            apply_peer_sign_out(session, Signal::new(None), Some(ENDED.to_owned()));
            apply_peer_sign_out(session, Signal::new(None), None);
            assert_eq!(
                take(session, &session_token(NEWER, 3_000), 1_000.0),
                (false, 0)
            );
            apply_peer_sign_out(session, Signal::new(None), Some(NEWER.to_owned()));
            assert_eq!(
                take(session, &session_token(NEWER, 3_000), 1_000.0),
                (false, 0),
                "a named end does not lift an unnamed one"
            );
        });
    }

    /// Records what the handler did besides the session.
    #[derive(Default)]
    struct Recorded {
        adopted: std::cell::Cell<u32>,
        answered: std::cell::Cell<u32>,
    }

    impl PeerEffects for Recorded {
        fn claim(&self, _claim: tessera_client::Claim) {}
        fn adopted(&self, _token: &str, _expires_at_ms: f64) {
            self.adopted.set(self.adopted.get() + 1);
        }
        fn answered(&self, _tab: u64) {
            self.answered.set(self.answered.get() + 1);
        }
    }

    /// The review caught it: the tab-sync handler counted a refused peer token as an answer, so
    /// `follow_peer` reported the token the server had just refused as fresh.
    #[test]
    fn the_handler_answers_only_for_an_installed_token_or_a_sign_out() {
        in_runtime(|| {
            let now = 1_000.0;
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            session.set_token(token(2_000));
            let effects = Recorded::default();

            let stale = TabMessage::Token {
                tab: 3,
                access_token: token(1_500),
                expires_at_ms: now - 1.0,
            };
            receive(stale, session, synced, now, &effects);
            assert_eq!((effects.adopted.get(), effects.answered.get()), (0, 0));

            let fresh = TabMessage::Token {
                tab: 3,
                access_token: token(3_000),
                expires_at_ms: now + 1.0,
            };
            receive(fresh, session, synced, now, &effects);
            assert_eq!((effects.adopted.get(), effects.answered.get()), (1, 1));

            receive(
                TabMessage::SignedOut { tab: 3, sid: None },
                session,
                synced,
                now,
                &effects,
            );
            assert_eq!(effects.answered.get(), 2);
        });
    }

    /// Boot, before any sign-out, still adopts whatever a peer holds.
    #[test]
    fn boot_adopts_a_peer_token() {
        in_runtime(|| {
            let session = Session::new();
            assert_eq!(take(session, &token(3_000), 1_000.0), (true, 1));
        });
    }

    /// The review caught it: a refused peer token still answered the election, so `follow_peer`
    /// reported the token the server had just refused as fresh. The handler's follow-up, which
    /// is what answers it, runs only for an installed token.
    #[test]
    fn a_refused_peer_token_answers_nothing() {
        in_runtime(|| {
            let now = 1_000.0;
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            let refused = token(2_000);
            session.set_token(refused.clone());

            let mut answered = 0;
            assert!(!take_peer_token(
                session,
                synced,
                &token(1_500),
                now - 1.0,
                now,
                || answered += 1
            ));
            assert_eq!(answered, 0);
            assert_eq!(session.token.peek().clone(), Some(refused));
        });
    }

    /// Two tabs bouncing one token between them forever is the loop `synced` exists to stop: a
    /// token adopted from a peer must not be broadcast back.
    #[test]
    fn a_token_from_a_peer_is_not_echoed_but_local_changes_are_broadcast() {
        let peer = token(2_000);
        assert_eq!(
            outgoing(Some(&peer), Some(&peer), 1, 5.0, None),
            None,
            "adopted from a peer"
        );

        let signed_in = token(3_000);
        assert!(matches!(
            outgoing(Some(&signed_in), Some(&peer), 1, 5.0, None),
            Some(TabMessage::Token { tab: 1, .. })
        ));
        assert_eq!(
            outgoing(None, Some(&signed_in), 1, 5.0, None),
            Some(TabMessage::SignedOut { tab: 1, sid: None })
        );
        assert_eq!(
            outgoing(None, None, 1, 5.0, None),
            None,
            "nothing happened at boot"
        );
    }

    #[test]
    fn a_peer_token_must_decode_be_unexpired_and_outlive_the_one_held() {
        let now = 1_000.0;
        assert!(adoptable(&token(2_000), now + 1.0, None, None, now));
        assert!(adoptable(
            &token(2_000),
            now + 1.0,
            Some(&token(1_000)),
            None,
            now
        ));
        assert!(
            !adoptable(&token(1_000), now + 1.0, Some(&token(2_000)), None, now),
            "a stale delivery"
        );
        assert!(
            !adoptable("not-a-jwt", now + 1.0, None, None, now),
            "garbage on the channel"
        );
        // A message delivered after a suspended tab resumed carried a token already expired,
        // which then got a whole fresh lifetime on the receiving tab.
        assert!(
            !adoptable(&token(2_000), now - 1.0, None, None, now),
            "expired by the sender's clock"
        );
    }

    /// The bugs this pins: a refresh still in flight when the reader signed out installed its
    /// token on arrival; at boot, with no token held, a peer's sign-out was invisible to a token
    /// comparison; and a late 401 cleared the session a sign-in had just installed.
    #[test]
    fn a_refresh_answer_only_lands_on_the_session_that_sent_it() {
        assert_eq!(resolve_meanwhile(false, true), Meanwhile::Unchanged);
        assert_eq!(
            resolve_meanwhile(false, false),
            Meanwhile::Unchanged,
            "boot adoption"
        );
        assert_eq!(resolve_meanwhile(true, false), Meanwhile::SignedOut);
        assert_eq!(resolve_meanwhile(true, true), Meanwhile::Replaced);
    }

    /// The review follow-up: a sign-in and sign-out during the tab election, before the count
    /// was captured, let a tokenless refresh run and install a token after the sign-out. Without
    /// a token, only the boot adoption may refresh, and a transient boot failure keeps retrying
    /// while nothing has changed.
    #[test]
    fn only_the_untouched_boot_session_may_refresh_without_a_token() {
        assert!(
            may_refresh(false, 0),
            "boot adoption, and its retry after a transient failure"
        );
        assert!(!may_refresh(false, 2), "after a sign-in and a sign-out");
        assert!(!may_refresh(false, 1), "after a peer's sign-out at boot");
        assert!(may_refresh(true, 7), "a held token always may");
    }

    /// The panic the review caught: the refresh held a read guard on the token signal while it
    /// installed or cleared the token, and Dioxus answered with `AlreadyBorrowed` on the very
    /// first refresh after boot. Drives the real writes, both of them.
    #[test]
    fn settling_a_refresh_writes_the_token_without_panicking() {
        in_runtime(|| {
            let session = Session::new();
            let installed = settle(session, session.changes(), Answer::Token(token(2_000)));
            assert_eq!(installed, RefreshOutcome::Fresh);
            assert_eq!(session.token.peek().clone(), Some(token(2_000)));

            let refused = settle(session, session.changes(), Answer::Unauthorized);
            assert_eq!(refused, RefreshOutcome::SignedOut);
            assert_eq!(session.token.peek().clone(), None);
        });
    }

    /// The sequence the review asked for: a boot adoption starts with no token, another tab's
    /// sign-out arrives on the channel, then the refresh answers with a token. Comparing tokens
    /// saw nothing change (none before, none after) and installed it, signing the reader back in.
    #[test]
    fn a_peer_sign_out_during_the_boot_adoption_keeps_the_reader_signed_out() {
        in_runtime(|| {
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            let changes = session.changes();

            let wire = TabMessage::SignedOut { tab: 9, sid: None }
                .encode()
                .expect("encodes");
            let Some(TabMessage::SignedOut { .. }) = TabMessage::decode(&wire) else {
                panic!("a sign-out decodes as one");
            };
            apply_peer_sign_out(session, synced, None);

            let outcome = settle(session, changes, Answer::Token(token(2_000)));
            assert_eq!(outcome, RefreshOutcome::SignedOut);
            assert_eq!(session.token.peek().clone(), None);
        });
    }

    /// A sign-in that lands while an older refresh is in flight keeps its own token, even when
    /// that refresh then fails with a 401.
    #[test]
    fn a_late_answer_never_replaces_or_clears_a_newer_sign_in() {
        in_runtime(|| {
            let session = Session::new();
            session.set_token(token(1_000));
            let changes = session.changes();
            session.set_token(token(3_000));

            assert_eq!(
                settle(session, changes, Answer::Unauthorized),
                RefreshOutcome::Fresh
            );
            assert_eq!(
                settle(session, changes, Answer::Token(token(2_000))),
                RefreshOutcome::Fresh
            );
            assert_eq!(session.token.peek().clone(), Some(token(3_000)));
        });
    }

    /// The review's follow-up: a sign-in and sign-out landing while the attempt waits on the tab
    /// election, with no peer answering, must not reach the server, let alone install a token.
    #[test]
    fn a_sign_out_during_the_election_stops_the_attempt_before_it_asks() {
        in_runtime(|| {
            let session = Session::new();
            let requested = std::cell::Cell::new(false);
            let outcome = block_on(attempt(
                session,
                async {
                    session.set_token(token(2_000));
                    session.clear();
                    None
                },
                || {
                    requested.set(true);
                    async { Answer::Token(token(3_000)) }
                },
            ));
            assert_eq!(outcome, RefreshOutcome::SignedOut);
            assert!(!requested.get(), "the server was asked after the sign-out");
            assert_eq!(session.token.peek().clone(), None);
        });
    }

    /// A transient failure of the boot adoption leaves the session untouched, so the retry may
    /// still adopt; once anything has changed it may not.
    #[test]
    fn a_boot_adoption_retries_after_a_transient_failure_until_the_session_changes() {
        in_runtime(|| {
            let session = Session::new();
            let failed = block_on(attempt(session, async { None }, || async {
                Answer::Transient
            }));
            assert_eq!(failed, RefreshOutcome::Transient);
            let adopted = block_on(attempt(session, async { None }, || async {
                Answer::Token(token(2_000))
            }));
            assert_eq!(adopted, RefreshOutcome::Fresh);
            assert_eq!(session.token.peek().clone(), Some(token(2_000)));

            session.clear();
            let after_sign_out = block_on(attempt(session, async { None }, || async {
                Answer::Token(token(3_000))
            }));
            assert_eq!(after_sign_out, RefreshOutcome::SignedOut);
            assert_eq!(session.token.peek().clone(), None);
        });
    }
}
