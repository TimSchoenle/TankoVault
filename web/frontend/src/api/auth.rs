//! Owns how this app refreshes its access token: the [`Refresher`] the shared
//! [`tessera_client::Keeper`] drives, and keeping the browser's tabs on one token.

use crate::platform;
use crate::state::{jwt, use_session, Ended, Session};
use dioxus::prelude::*;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use tankovault_api_client::{Client, Error};
use tessera_client::{Claim, Election, Keeper, Pending, RefreshOutcome, Refresher, TabMessage};

/// How long before the access token's `exp` it is refreshed: comfortably inside any configured
/// `auth.session.access_ttl`.
pub(crate) const REFRESH_BUFFER_MS: f64 = 60_000.0;

/// How long a refresh request may take before it counts as a transient failure. Without a
/// deadline, an endpoint that accepted the connection and never answered held every call waiting
/// on the shared refresh until the browser gave up on the request.
const REFRESH_DEADLINE_MS: u32 = 15_000;

/// How often a tab that lost the refresh election checks whether the leader answered.
const FOLLOWER_POLL_MS: u32 = 100;

/// The Web Lock every request that writes the refresh cookie holds: see [`cookie_exclusive`].
const COOKIE_LOCK: &str = "tessera-refresh-cookie";

/// Runs `work`, a request whose response writes the refresh cookie, while no other such request
/// is in flight in any tab.
///
/// The browser keeps whichever `Set-Cookie` it processes last. Two overlapping refreshes could
/// leave it holding the cookie the server had already rotated away, signing the reader out at
/// the next refresh; a refresh answering after a sign-in could restore the session the sign-in
/// replaced. Serialised, every response lands before the next request leaves.
pub(crate) async fn cookie_exclusive<T>(work: impl Future<Output = T>) -> T {
    platform::exclusive(COOKIE_LOCK, work).await
}

/// How long a sign-in, registration or sign-out may take, the wait for the cookie lock
/// included, before it is abandoned and the lock handed on.
const COOKIE_REQUEST_DEADLINE_MS: u32 = 15_000;

/// What a cookie-writing request that ran out of time answers with.
pub(crate) const COOKIE_REQUEST_TIMED_OUT: &str = "the server did not answer in time";

/// [`cookie_exclusive`] for an API call, bounded: a request that never answers would otherwise
/// hold the lock and stall every sign-in, sign-out and refresh in every tab. At the deadline it
/// answers [`TimesOut::timed_out`].
///
/// Boxed: a signed API request's future is large, and every sign-in path awaits one.
pub(crate) fn cookie_request<'a, R: TimesOut + 'a>(
    work: impl Future<Output = R> + 'a,
) -> std::pin::Pin<Box<dyn Future<Output = R> + 'a>> {
    Box::pin(async move {
        let work = std::pin::pin!(cookie_exclusive(work));
        let deadline = std::pin::pin!(platform::sleep_ms(COOKIE_REQUEST_DEADLINE_MS));
        match futures_util::future::select(work, deadline).await {
            futures_util::future::Either::Left((result, _)) => result,
            futures_util::future::Either::Right(((), _)) => R::timed_out(),
        }
    })
}

/// An API call's outcome that can say it ran out of time.
pub(crate) trait TimesOut {
    /// The outcome of a call abandoned at its deadline.
    fn timed_out() -> Self;
}

impl<T, E> TimesOut for Result<T, Error<E>> {
    fn timed_out() -> Self {
        Err(Error::Custom(COOKIE_REQUEST_TIMED_OUT.to_owned()))
    }
}

/// Set while a sign-out has not been confirmed by the server, until it is or the reader signs in
/// again. Shared by every tab and kept across reloads.
const REVOCATION_OWED: &str = "tessera.revocation_owed";

/// What the store says about an owed revocation.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owed {
    /// A sign-out is recorded and waits for the server; the record names that one sign-out.
    Recorded(String),
    /// No sign-out is waiting.
    Nothing,
    /// The store cannot be read, so it cannot show that none is waiting.
    Unknown,
}

/// Whether a sign-out is still owed its server-side revocation.
fn revocation_owed() -> Owed {
    owed_from(&platform::store_read(REVOCATION_OWED))
}

/// [`revocation_owed`] over a read of the record.
fn owed_from(read: &Result<Option<String>, ()>) -> Owed {
    match read {
        Ok(Some(record)) => Owed::Recorded(record.clone()),
        Ok(None) => Owed::Nothing,
        Err(()) => Owed::Unknown,
    }
}

/// Forgets an owed revocation, once a sign-in has started a new session (see [`cookie_sign_in`]);
/// there rather than on every token, which a refresh or a peer tab also sets.
fn forget_owed_revocation() {
    platform::store_remove(REVOCATION_OWED);
}

/// A record naming one sign-out, so a later reader can tell it from a sign-out recorded since,
/// and the session it ended, if the token named one.
fn new_owed_record(ended: Option<&str>) -> String {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!(
        "{:x}-{}-{sequence} {}",
        platform::tab_id(),
        platform::now_ms(),
        ended.unwrap_or_default()
    )
}

/// The session an owed `record` ended, if it names one.
fn record_session(record: &str) -> Option<&str> {
    record
        .split_once(' ')
        .map(|(_, sid)| sid)
        .filter(|sid| !sid.is_empty())
}

/// Whether a peer's `incoming` token is refused while the sign-out `owed` records waits: unless
/// it names a session that began after the one that ended, it may be the ended session's.
///
/// Decided from the token, not from the store: a sign-in in another tab forgets the record before
/// it broadcasts, but that removal can reach this tab after the broadcast does.
fn refused_while_owed(owed: Option<&str>, incoming: &str) -> bool {
    let Some(record) = owed else {
        return false;
    };
    match (record_session(record), jwt::session_id(incoming)) {
        (Some(ended), Some(new)) => !jwt::newer_session(&new, ended),
        _ => true,
    }
}

/// Whether `read` still holds `record`: not forgotten by a sign-in, nor replaced by another
/// sign-out.
fn still_owed(read: &Result<Option<String>, ()>, record: &str) -> bool {
    matches!(read, Ok(Some(held)) if held == record)
}

/// Forgets `record` once its revocation is confirmed, unless a newer sign-out replaced it.
fn forget_owed_record(record: &str) {
    if still_owed(&platform::store_read(REVOCATION_OWED), record) {
        forget_owed_revocation();
    }
}

/// Whether a sign-out's logout is still due, decided inside the cookie lock: not once a sign-in
/// that ran first forgot the record it `written`, since the cookie is now that sign-in's. A
/// record the store refused proves nothing either way, so the logout goes out.
fn logout_due(written: bool, read: &Result<Option<String>, ()>, record: &str) -> bool {
    !written || still_owed(read, record)
}

/// Whether a sign-in response started a session, and whether its token is bound to this
/// client's `DPoP` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Started {
    /// No session: an error, or a step still owed.
    No,
    /// A session whose token is bound.
    Bound,
    /// A session whose token is not bound (RFC 9449 §5): not adopted, and revoked.
    Unbound,
}

impl Started {
    /// A response that started a session announcing `token_type`.
    pub(crate) fn with(token_type: &str) -> Self {
        if tessera_client::is_bound_token_type(token_type) {
            Self::Bound
        } else {
            Self::Unbound
        }
    }
}

/// [`cookie_request`] for a sign-in: forgets an owed revocation once `issued` says the response
/// started a session, and revokes an unbound one, while the cookie lock is still held.
///
/// Both inside the lock because the cookie is only this response's until the lock is released.
/// Forgotten after it, a revocation retry queued behind it still found the record and revoked
/// the new session; revoked after it, through [`sign_out`], the logout carried whichever cookie
/// another tab's sign-in had set meanwhile.
pub(crate) fn cookie_sign_in<'a, R: TimesOut + 'a>(
    client: &Client,
    work: impl Future<Output = R> + 'a,
    issued: impl FnOnce(&R) -> Started + 'a,
) -> std::pin::Pin<Box<dyn Future<Output = R> + 'a>> {
    let client = client.clone();
    cookie_request(forgetting_on_sign_in(
        work,
        issued,
        forget_owed_revocation,
        move || async move {
            // Failing leaves a cookie whose refresh the client refuses for the same reason.
            let _unrevoked = client.logout().send().await;
        },
    ))
}

/// `work`'s result, after running `forget` if `issued` says it started a session, and `revoke`
/// if that session's token is unbound.
async fn forgetting_on_sign_in<R, F: Future<Output = ()>>(
    work: impl Future<Output = R>,
    issued: impl FnOnce(&R) -> Started,
    forget: impl FnOnce(),
    revoke: impl FnOnce() -> F,
) -> R {
    let result = work.await;
    let started = issued(&result);
    if started != Started::No {
        forget();
    }
    if started == Started::Unbound {
        revoke().await;
    }
    result
}

/// Signs the reader out: revokes the session on the server, then clears it here; whether it did.
///
/// On web the refresh cookie is `HttpOnly`, so only the server can remove it. Until it confirms,
/// the revocation stays owed: a reload must not adopt that cookie and restore the session the
/// reader ended, and it retries the revocation instead. Where the owed record cannot be stored
/// either, nothing would stop that reload, so the reader stays signed in and is told.
pub(crate) async fn sign_out(client: Client, session: Session) -> bool {
    let ended = session.token.peek().as_deref().and_then(jwt::session_id);
    let record = new_owed_record(ended.as_deref());
    platform::store_set(REVOCATION_OWED, &record);
    // Read back, not trusted: a refused write leaves a reload nothing to stand down on.
    let written = still_owed(&platform::store_read(REVOCATION_OWED), &record);
    let confirmed = cookie_request(async {
        if !logout_due(written, &platform::store_read(REVOCATION_OWED), &record) {
            return Ok(());
        }
        let sent = client.logout().send().await.map(|_| ());
        if sent.is_ok() {
            forget_owed_record(&record);
        }
        sent
    })
    .await
    .is_ok();
    // Read again: a sign-in that ran first in the cookie lock forgot the record while this waited.
    let recorded = still_owed(&platform::store_read(REVOCATION_OWED), &record);
    let ends = sign_out_ends(
        confirmed,
        recorded,
        platform::REFRESH_CREDENTIAL_OUTLIVES_CLEAR,
    );
    if ends {
        session.clear();
    }
    ends
}

/// Whether a sign-out may end the session here: once the server confirmed the revocation, or
/// once it is recorded as owed. Desktop needs neither, since clearing deletes the stored
/// credential a restart would adopt.
fn sign_out_ends(confirmed: bool, recorded: bool, cookie_outlives_clear: bool) -> bool {
    confirmed || recorded || !cookie_outlives_clear
}

/// What a refresh without a token, the boot adoption, does about an owed revocation.
#[derive(Debug, PartialEq, Eq)]
enum Adoption {
    /// Nothing owed, or a token is held: refresh as usual.
    Proceed,
    /// A sign-out it would undo is recorded: stand down and retry its revocation, named by
    /// its record.
    RetryRevocation(String),
    /// The store cannot be read: stand down, but revoke nothing, since no sign-out may be owed
    /// and a logout would end a session nobody ended.
    StandDown,
}

fn adoption(holds_token: bool, owed: Owed) -> Adoption {
    match (holds_token, owed) {
        (true, _) | (false, Owed::Nothing) => Adoption::Proceed,
        (false, Owed::Recorded(record)) => Adoption::RetryRevocation(record),
        (false, Owed::Unknown) => Adoption::StandDown,
    }
}

/// What `token` belongs to, for [`Refresher::session_key`]: its session id, or its account for a
/// token that names no session. The signer keys a sent token the same way, and a retry is
/// allowed only when the two agree.
pub(crate) fn session_key(token: &str) -> Option<String> {
    jwt::session_id(token).or_else(|| jwt::subject(token))
}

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
        match adoption(self.session.token.peek().is_some(), revocation_owed()) {
            Adoption::Proceed => {}
            Adoption::RetryRevocation(record) => {
                self.retry_revocation(record);
                return RefreshOutcome::SignedOut;
            }
            Adoption::StandDown => return RefreshOutcome::SignedOut,
        }
        attempt(
            self.session,
            async {
                if platform::tabs_supported() {
                    self.follow_peer().await
                } else {
                    None
                }
            },
            // Boxed: the native HTTP client's request future is large, and it would otherwise be
            // inlined into every future that awaits a refresh. The deadline covers the wait for
            // the lock as well: another tab's hung sign-in must not hold every caller here.
            |changes| {
                Box::pin(within_deadline(
                    cookie_exclusive(unless_moved(self.session, changes, || {
                        self.request_refresh()
                    })),
                    platform::sleep_ms(REFRESH_DEADLINE_MS),
                ))
            },
            || self.remaining_ms().is_some_and(|remaining| remaining > 0.0),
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

    /// Retries the revocation `record` names in the background, and forgets it once the server
    /// confirms.
    ///
    /// The record is checked again inside the cookie lock: a sign-in that ran first forgot it
    /// and wrote a new session's cookie, which this logout would otherwise revoke.
    fn retry_revocation(&self, record: String) {
        let base = self.base.read().clone();
        let signer = super::dpop::signer(self.session, None, None);
        dioxus::dioxus_core::spawn_forever(async move {
            let client = Client::new_with_client(&base, super::build_refresh_client(), signer);
            // A failure leaves the record owed, and the next boot retries.
            let _retried = cookie_request(async {
                if !still_owed(&platform::store_read(REVOCATION_OWED), &record) {
                    return Ok(());
                }
                let sent = client.logout().send().await.map(|_| ());
                if sent.is_ok() {
                    forget_owed_record(&record);
                }
                sent
            })
            .await;
        });
    }

    async fn request_refresh(&self) -> Answer {
        // Cookie-authenticated, so no bearer token; it still needs the absolute base URL, since
        // reqwest rejects a relative path outright.
        let base = self.base.read().clone();
        let client = Client::new_with_client(
            &base,
            super::build_refresh_client(),
            super::dpop::signer(self.session, None, None),
        );
        match client.refresh().send().await {
            Ok(response) => {
                let issued = response.into_inner();
                // RFC 9449 §5: an unbound token is a downgrade, and adopting it would leave a
                // bearer credential in memory. Retrying cannot bind it, so the session is over.
                if tessera_client::is_bound_token_type(&issued.token_type) {
                    Answer::Token(issued.access_token)
                } else {
                    Answer::Unauthorized
                }
            }
            // Only a genuine 401 means the session is gone (expired, rotated away or
            // reuse-revoked). Anything else leaves the cookie valid and is retried.
            Err(e) if e.status() == Some(reqwest::StatusCode::UNAUTHORIZED) => Answer::Unauthorized,
            Err(_) => Answer::Transient,
        }
    }
}

/// `request`'s answer, unless `session` moved since `changes` while this waited for the cookie
/// lock: another tab's refresh, a sign-in or a sign-out finished first, its answer stands, and
/// rotating again would only spend the cookie it just wrote.
async fn unless_moved<Req>(session: Session, changes: u64, request: impl FnOnce() -> Req) -> Answer
where
    Req: Future<Output = Answer>,
{
    if session.changes() == changes {
        request().await
    } else {
        Answer::Superseded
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
/// one, applying the answer only to the session that asked. `live` says whether the token held
/// now is still unexpired.
///
/// The change count is bound before any wait: a sign-in and sign-out during the tab election
/// must still stop this attempt from requesting, let alone installing, a token.
async fn attempt<Req>(
    session: Session,
    follow: impl Future<Output = Option<RefreshOutcome>>,
    request: impl FnOnce(u64) -> Req,
    live: impl Fn() -> bool,
) -> RefreshOutcome
where
    Req: Future<Output = Answer>,
{
    let changes = session.changes();
    if !may_refresh(session.token.peek().is_some(), changes) {
        return RefreshOutcome::SignedOut;
    }
    match follow.await {
        Some(RefreshOutcome::Fresh) | None if session.changes() != changes => {
            if session.token.peek().is_none() {
                return RefreshOutcome::SignedOut;
            }
            // A token a peer handed over before this tab slept can be expired by the time it
            // wakes; reporting it fresh sends the caller's request into a `401`.
            if live() {
                return RefreshOutcome::Fresh;
            }
        }
        Some(RefreshOutcome::Fresh) if live() => return RefreshOutcome::Fresh,
        Some(RefreshOutcome::Fresh) | None => {}
        Some(outcome) => return outcome,
    }
    // Settled against the session as it stands now, which an expired peer token moved.
    let changes = session.changes();
    let answer = request(changes).await;
    settle(session, changes, answer, live)
}

/// What the refresh endpoint answered.
enum Answer {
    Token(String),
    Unauthorized,
    Transient,
    /// Not asked: the session moved while the request waited for the cookie lock.
    Superseded,
}

/// Applies a refresh's `answer` to `session`, unless the session moved since `changes` was read.
/// `live` says whether the token held now is still unexpired.
fn settle(
    session: Session,
    changes: u64,
    answer: Answer,
    live: impl Fn() -> bool,
) -> RefreshOutcome {
    // Bound before acting: a token read guard held across the writes below panics with
    // `AlreadyBorrowed`.
    let meanwhile = resolve_meanwhile(session.changes() != changes, session.token.peek().is_some());
    match (answer, meanwhile) {
        (Answer::Token(token), Meanwhile::Unchanged) => {
            session.set_token(token);
            RefreshOutcome::Fresh
        }
        (Answer::Unauthorized, Meanwhile::Unchanged) => {
            session.clear();
            RefreshOutcome::SignedOut
        }
        // A sign-out while this was in flight, here or in another tab. Installing the answer
        // would sign the reader back in. Not cleared again: that sign-out already forgot the
        // session, the desktop jar refuses this refresh's late cookie, and a second clear could
        // delete the credential of a sign-in that has written its cookie but not yet its token.
        (_, Meanwhile::SignedOut) => RefreshOutcome::SignedOut,
        // A sign-in or a peer's token landed meanwhile and is newer than this answer, a failure
        // included: a late 401 must not end the session that replaced it. Fresh only while it is
        // live: a peer token can expire while the request waited, and `Fresh` would send it.
        (_, Meanwhile::Replaced) if live() => RefreshOutcome::Fresh,
        // `Superseded` is only produced once the session moved, and the count never goes back:
        // unreachable, and harmless as a retryable failure.
        (Answer::Transient | Answer::Superseded, Meanwhile::Unchanged)
        | (_, Meanwhile::Replaced) => RefreshOutcome::Transient,
    }
}

/// Applies a peer tab's sign-out of `sid`: recorded as exchanged so it is not echoed back, then
/// cleared, unless this tab holds a session newer than the one that ended; whether it applied.
///
/// Even without a token held: the clear marks the session changed, which is what stops a
/// boot-time adoption already in flight from installing its answer.
fn apply_peer_sign_out(
    session: Session,
    mut synced: Signal<Option<String>>,
    sid: Option<String>,
) -> bool {
    let held = session.token.peek().clone();
    let newer_held = match (held.as_deref().and_then(jwt::session_id), sid.as_deref()) {
        (Some(held_sid), Some(ended)) => jwt::newer_session(&held_sid, ended),
        _ => false,
    };
    if newer_held {
        // A late sign-out of a session this tab already moved past; its token stays. Should the
        // logout have revoked this newer session instead (all tabs share one cookie), the next
        // refresh answers `401` and signs this tab out.
        session.note_ended(sid);
        return false;
    }
    synced.set(None);
    session.clear_after_peer();
    session.note_ended(sid);
    true
}

impl Refresher for SessionRefresher {
    /// The session id, or the account for a token that names no session.
    fn session_key(&self) -> Option<String> {
        session_key(&self.session.token.peek().clone()?)
    }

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
    expires_at_ms > now_ms && after_sign_out && replaces_held(incoming, exp, current)
}

/// Whether `incoming`, expiring at `exp`, supersedes `current`: a different session only when it
/// began later, a renewal of the same session (or a token that names none) only when it
/// outlives the one held.
///
/// Sessions first: a late renewal of the session a sign-in replaced can expire after the new
/// session's token, and comparing expiries alone switched the tab back to the old account.
fn replaces_held(incoming: &str, exp: i64, current: Option<&str>) -> bool {
    let Some(current) = current else {
        return true;
    };
    match (jwt::session_id(incoming), jwt::session_id(current)) {
        (Some(new), Some(held)) if new != held => jwt::newer_session(&new, &held),
        _ => jwt::expires_at(current).is_none_or(|held| exp > held),
    }
}

/// Installs a peer tab's token into `session` if [`adoptable`] and not [`refused_while_owed`]
/// against the `owed` sign-out record, then runs `adopted`; whether it did.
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
    owed: Option<&str>,
    adopted: impl FnOnce(),
) -> bool {
    if refused_while_owed(owed, incoming) {
        return false;
    }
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
    /// The record of a sign-out, made here or in another tab, still owed its revocation.
    fn owed_sign_out(&self) -> Option<String>;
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

    fn owed_sign_out(&self) -> Option<String> {
        match revocation_owed() {
            Owed::Recorded(record) => Some(record),
            Owed::Nothing | Owed::Unknown => None,
        }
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
                effects.owed_sign_out().as_deref(),
                || {
                    effects.adopted(&access_token, expires_at_ms);
                    effects.answered(tab);
                },
            );
        }
        TabMessage::SignedOut { tab, sid } => {
            // An ignored sign-out answers nothing: a tab waiting to replace a refused token
            // would otherwise take the same token back as fresh.
            if apply_peer_sign_out(session, synced, sid) {
                effects.answered(tab);
            }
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
        let took = take_peer_token(session, synced, incoming, now + 1.0, now, None, || {
            answered += 1;
        });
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
        owed: std::cell::RefCell<Option<String>>,
    }

    impl PeerEffects for Recorded {
        fn claim(&self, _claim: tessera_client::Claim) {}
        fn adopted(&self, _token: &str, _expires_at_ms: f64) {
            self.adopted.set(self.adopted.get() + 1);
        }
        fn answered(&self, _tab: u64) {
            self.answered.set(self.answered.get() + 1);
        }
        fn owed_sign_out(&self) -> Option<String> {
            self.owed.borrow().clone()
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
                None,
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
            let installed = settle(
                session,
                session.changes(),
                Answer::Token(token(2_000)),
                || true,
            );
            assert_eq!(installed, RefreshOutcome::Fresh);
            assert_eq!(session.token.peek().clone(), Some(token(2_000)));

            let refused = settle(session, session.changes(), Answer::Unauthorized, || true);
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

            let outcome = settle(session, changes, Answer::Token(token(2_000)), || true);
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
                settle(session, changes, Answer::Unauthorized, || true),
                RefreshOutcome::Fresh
            );
            assert_eq!(
                settle(session, changes, Answer::Token(token(2_000)), || true),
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
                |_| {
                    requested.set(true);
                    async { Answer::Token(token(3_000)) }
                },
                || true,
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
            let failed = block_on(attempt(
                session,
                async { None },
                |_| async { Answer::Transient },
                || true,
            ));
            assert_eq!(failed, RefreshOutcome::Transient);
            let adopted = block_on(attempt(
                session,
                async { None },
                |_| async { Answer::Token(token(2_000)) },
                || true,
            ));
            assert_eq!(adopted, RefreshOutcome::Fresh);
            assert_eq!(session.token.peek().clone(), Some(token(2_000)));

            session.clear();
            let after_sign_out = block_on(attempt(
                session,
                async { None },
                |_| async { Answer::Token(token(3_000)) },
                || true,
            ));
            assert_eq!(after_sign_out, RefreshOutcome::SignedOut);
            assert_eq!(session.token.peek().clone(), None);
        });
    }

    /// The review caught it: a peer's token handed over before this tab slept was reported fresh
    /// though it had expired, and the caller's request went out into a `401`.
    #[test]
    fn an_expired_token_from_a_peer_is_refreshed_not_reported_fresh() {
        in_runtime(|| {
            let session = Session::new();
            session.set_token(token(1_000));
            let requested = std::cell::Cell::new(false);
            let outcome = block_on(attempt(
                session,
                async {
                    session.set_token(token(1_500));
                    Some(RefreshOutcome::Fresh)
                },
                |_| {
                    requested.set(true);
                    async { Answer::Token(token(3_000)) }
                },
                || false,
            ));
            assert!(requested.get(), "the expired peer token was taken as fresh");
            assert_eq!(outcome, RefreshOutcome::Fresh);
            assert_eq!(session.token.peek().clone(), Some(token(3_000)));
        });
    }

    /// The review caught it: a refresh answering after a sign-out cleared the session again,
    /// which on desktop could delete the credential a sign-in had just written.
    #[test]
    fn a_late_answer_after_a_sign_out_does_not_clear_again() {
        in_runtime(|| {
            let session = Session::new();
            session.set_token(token(1_000));
            let changes = session.changes();
            session.clear();
            let cleared = session.changes();
            assert_eq!(
                settle(session, changes, Answer::Unauthorized, || true),
                RefreshOutcome::SignedOut
            );
            assert_eq!(
                session.changes(),
                cleared,
                "the session was cleared a second time"
            );
        });
    }

    /// The review caught it: a peer's sign-out naming an older session cleared the newer
    /// session this tab had signed into since.
    #[test]
    fn a_sign_out_of_an_older_session_keeps_the_newer_one() {
        in_runtime(|| {
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            let held = session_token(NEWER, 3_000);
            session.set_token(held.clone());
            apply_peer_sign_out(session, synced, Some(ENDED.to_owned()));
            assert_eq!(session.token.peek().clone(), Some(held));

            apply_peer_sign_out(session, synced, Some(NEWER.to_owned()));
            assert_eq!(session.token.peek().clone(), None, "its own end clears it");
        });
    }

    /// The review caught it: a late renewal of the session a sign-in replaced expired after the
    /// new token, so comparing expiries switched the tab back to the old account.
    #[test]
    fn a_renewal_of_an_older_session_never_replaces_a_newer_one() {
        let now = 1_000.0;
        let held = session_token(NEWER, 2_000);
        assert!(
            !adoptable(
                &session_token(ENDED, 9_000),
                now + 1.0,
                Some(&held),
                None,
                now
            ),
            "an older session, however late it expires"
        );
        assert!(adoptable(
            &session_token(NEWER, 3_000),
            now + 1.0,
            Some(&held),
            None,
            now
        ));
        assert!(
            !adoptable(
                &session_token(NEWER, 1_500),
                now + 1.0,
                Some(&held),
                None,
                now
            ),
            "a stale renewal of the same session"
        );
    }

    /// The refresh re-checks the session once it holds the cookie lock: one that waited behind a
    /// sign-in would otherwise spend the cookie the sign-in had just written, and its answer is
    /// then settled without touching the newer token.
    #[test]
    fn a_refresh_that_waited_behind_a_sign_in_does_not_ask() {
        in_runtime(|| {
            let session = Session::new();
            session.set_token(token(1_000));
            let changes = session.changes();
            session.set_token(token(3_000));
            let requested = std::cell::Cell::new(false);
            let answer = block_on(super::unless_moved(session, changes, || {
                requested.set(true);
                async { Answer::Token(token(2_000)) }
            }));
            assert!(matches!(answer, Answer::Superseded));
            assert!(!requested.get(), "the refresh was sent after the sign-in");
            assert_eq!(
                settle(session, changes, answer, || true),
                RefreshOutcome::Fresh
            );
            assert_eq!(session.token.peek().clone(), Some(token(3_000)));

            let current = session.changes();
            let answer = block_on(super::unless_moved(session, current, || async {
                Answer::Transient
            }));
            assert!(
                matches!(answer, Answer::Transient),
                "an unmoved session asks"
            );
        });
    }

    /// The review caught it: a peer's sign-out of an older session, ignored because this tab
    /// holds a newer one, still answered a tab waiting on the refresh, which then retried the
    /// token the server had just refused.
    #[test]
    fn an_ignored_sign_out_answers_nothing() {
        in_runtime(|| {
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            session.set_token(session_token(NEWER, 3_000));
            let effects = Recorded::default();
            receive(
                TabMessage::SignedOut {
                    tab: 3,
                    sid: Some(ENDED.to_owned()),
                },
                session,
                synced,
                1_000.0,
                &effects,
            );
            assert_eq!(effects.answered.get(), 0);
            assert!(session.token.peek().is_some());
        });
    }

    /// The review caught it: a web sign-out whose revocation never reached the server left the
    /// `HttpOnly` refresh cookie behind, and a reload adopted it and restored the session.
    #[test]
    fn a_reload_does_not_adopt_while_a_sign_out_is_owed() {
        use super::{adoption, Adoption, Owed};
        assert_eq!(
            adoption(false, Owed::Recorded("a".to_owned())),
            Adoption::RetryRevocation("a".to_owned())
        );
        assert_eq!(
            adoption(false, Owed::Nothing),
            Adoption::Proceed,
            "an ordinary boot adopts"
        );
        assert_eq!(
            adoption(true, Owed::Recorded("a".to_owned())),
            Adoption::Proceed,
            "a held token refreshes; only the tokenless adoption stands down"
        );
    }

    /// The review caught it: with storage refusing the owed record and the server unreachable, a
    /// web sign-out still cleared the session, and a reload adopted the cookie and restored it.
    #[test]
    fn a_web_sign_out_with_nothing_to_stop_a_reload_keeps_the_session() {
        assert!(!super::sign_out_ends(false, false, true));
        assert!(
            super::sign_out_ends(false, true, true),
            "the record stops the reload"
        );
        assert!(
            super::sign_out_ends(true, false, true),
            "the server ended it"
        );
        assert!(
            super::sign_out_ends(false, false, false),
            "desktop: clearing deletes the credential itself"
        );
    }

    /// The review caught it: a sign-out recorded as owed, with the server unreachable, was
    /// adopted back by a reload whose storage read failed, since an unreadable store looked like
    /// one with no record in it.
    #[test]
    fn an_unreadable_store_counts_as_an_owed_sign_out() {
        use super::{adoption, owed_from, Adoption, Owed};
        assert_eq!(
            owed_from(&Err(())),
            Owed::Unknown,
            "the read failed at boot"
        );
        assert_eq!(
            owed_from(&Ok(Some("1".to_owned()))),
            Owed::Recorded("1".to_owned())
        );
        assert_eq!(owed_from(&Ok(None)), Owed::Nothing);
        assert_ne!(adoption(false, Owed::Unknown), Adoption::Proceed);
    }

    /// The review caught it: an ordinary reload with unreadable storage, and no sign-out ever
    /// made, sent a logout that revoked the very session the reader was still using.
    #[test]
    fn an_unreadable_store_with_no_sign_out_revokes_nothing() {
        use super::{adoption, Adoption, Owed};
        assert_eq!(adoption(false, Owed::Unknown), Adoption::StandDown);
    }

    /// The review caught it: a peer that had not yet seen an unconfirmed sign-out broadcast its
    /// token for the ended session, and a tab holding none installed it. A sign-in's token, a
    /// newer session, is still taken: the record's removal can reach this tab after the token.
    #[test]
    fn a_peer_token_for_the_owed_sign_out_is_refused() {
        in_runtime(|| {
            let now = 1_000.0;
            let session = Session::new();
            let synced = Signal::new(None::<String>);
            let effects = Recorded::default();
            *effects.owed.borrow_mut() = Some(format!("0-1-0 {ENDED}"));
            let message = |sid| TabMessage::Token {
                tab: 3,
                access_token: session_token(sid, 3_000),
                expires_at_ms: now + 1.0,
            };
            receive(message(ENDED), session, synced, now, &effects);
            assert_eq!((effects.adopted.get(), effects.answered.get()), (0, 0));
            assert_eq!(session.token.peek().clone(), None);

            receive(message(NEWER), session, synced, now, &effects);
            assert_eq!(
                effects.adopted.get(),
                1,
                "a sign-in's newer session is shared"
            );
        });
    }

    /// A record that names no session cannot tell the ended session from a new one: every peer
    /// token is refused while it waits.
    #[test]
    fn an_unnamed_owed_sign_out_refuses_every_peer_token() {
        use super::refused_while_owed;
        assert!(refused_while_owed(
            Some("0-1-0 "),
            &session_token(NEWER, 3_000)
        ));
        assert!(refused_while_owed(
            Some(&format!("0-1-0 {ENDED}")),
            &token(3_000)
        ));
        assert!(!refused_while_owed(None, &token(3_000)));
    }

    /// The review caught it: a sign-in forgot the owed record only after it released the cookie
    /// lock, so a revocation retry queued behind it still found the record and revoked the new
    /// session. The record is forgotten before the sign-in's result is handed back.
    #[test]
    fn a_sign_in_forgets_the_owed_record_before_it_returns() {
        let forgot = std::cell::Cell::new(false);
        let result = block_on(super::forgetting_on_sign_in(
            async { 7 },
            |_| super::Started::Bound,
            || forgot.set(true),
            || async { panic!("a bound session is kept") },
        ));
        assert_eq!(result, 7);
        assert!(forgot.get());

        let forgot = std::cell::Cell::new(false);
        block_on(super::forgetting_on_sign_in(
            async {},
            |()| super::Started::No,
            || forgot.set(true),
            || async { panic!("no session, nothing to revoke") },
        ));
        assert!(
            !forgot.get(),
            "a response that started no session keeps the record"
        );
    }

    /// An unbound sign-in is revoked before the cookie lock is released.
    ///
    /// The bug this pins: the unbound session was revoked by a detached [`super::sign_out`] after
    /// the lock, whose logout could carry the cookie another tab's sign-in had set meanwhile and
    /// revoke that session instead.
    #[test]
    fn an_unbound_sign_in_is_revoked_before_it_returns() {
        let forgot = std::cell::Cell::new(false);
        let revoked = std::cell::Cell::new(false);
        block_on(super::forgetting_on_sign_in(
            async {},
            |()| super::Started::Unbound,
            || forgot.set(true),
            || async { revoked.set(true) },
        ));
        assert!(forgot.get(), "the cookie is the new session's either way");
        assert!(revoked.get());
    }

    /// The review caught it: a sign-out queued behind another tab's sign-in still sent its
    /// logout, with the new session's cookie.
    #[test]
    fn a_sign_out_behind_a_sign_in_sends_no_logout() {
        use super::logout_due;
        assert!(logout_due(true, &Ok(Some("a".to_owned())), "a"));
        assert!(!logout_due(true, &Ok(None), "a"), "a sign-in forgot it");
        assert!(
            logout_due(false, &Ok(None), "a"),
            "the store refused the record"
        );
    }

    /// The review caught it: a peer token that replaced the session during a refresh was
    /// reported fresh after it had expired, and the caller sent it into a `401`.
    #[test]
    fn an_expired_replacement_is_not_reported_fresh() {
        in_runtime(|| {
            let session = Session::new();
            session.set_token(token(1_000));
            let changes = session.changes();
            session.set_token(token(3_000));
            assert_eq!(
                settle(session, changes, Answer::Unauthorized, || false),
                RefreshOutcome::Transient
            );
            assert_eq!(session.token.peek().clone(), Some(token(3_000)));
        });
    }

    /// The review caught it: a revocation retry queued behind a sign-in sent its logout with the
    /// new session's cookie, and a sign-out that waited behind one ended the session on a record
    /// read before the sign-in forgot it. Both now act only on the record they wrote or saw.
    #[test]
    fn only_the_same_owed_record_is_acted_on() {
        use super::still_owed;
        assert!(still_owed(&Ok(Some("a".to_owned())), "a"));
        assert!(!still_owed(&Ok(None), "a"), "a sign-in forgot it");
        assert!(
            !still_owed(&Ok(Some("b".to_owned())), "a"),
            "a newer sign-out replaced it"
        );
        assert!(!still_owed(&Err(()), "a"), "the store cannot show it");
    }
}
