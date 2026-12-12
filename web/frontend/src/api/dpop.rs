//! Owns this app's `DPoP` proof key (RFC 9449) and the signer the generated client carries.
//!
//! A key is created by the first sign-in call and deleted at sign-out; while one exists every
//! request carries a fresh proof. A token the server bound to the key (`cnf.jkt`) is sent as
//! `DPoP <token>`, any other as `Bearer`, so a server that ignores proofs sees what it saw
//! before. A bound token with no key to prove it is key loss, and signs the reader out: the
//! session can no longer be used, whatever happened to the key.

use super::auth::{session_key, SessionRefresher};
use crate::platform::{self, DpopKey};
use crate::state::{jwt, Session};
use dioxus::prelude::ReadableExt as _;
use futures_util::future::{select, Either};
use futures_util::lock::Mutex;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, DATE, WWW_AUTHENTICATE};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use tankovault_api_client::hooks::{
    RenewFuture, RequestSigner, SignError, SignFuture, SignRequest, SignedHeaders, Signer,
    DPOP_NONCE,
};
use tessera_client::{Generation, Keeper, KeyError, ProofSigner as _, ProofState, Renewed};

/// Operations that mint a session: the proof sent with them is what the server binds it to, so
/// they create a key when there is none. They present no access token, so their proofs carry no
/// `ath`; neither does `refresh`, which is cookie-authenticated.
const SIGN_IN: [&str; 4] = ["login", "register", "mfa_verify", "passkey_login_finish"];
const TOKENLESS: &str = "refresh";

thread_local! {
    // One per process (or tab), like the key it holds; read by the signer of every client and by
    // `Session::clear`, which knows nothing about the API handle.
    static PROOFS: Rc<Proofs> = Rc::new(Proofs::new(PlatformStore));
}

/// Where the key is kept and what time it is: the platform's in the app, a script in tests.
trait KeyStore {
    fn load(&self) -> impl Future<Output = Result<Option<DpopKey>, KeyError>>;
    fn create(&self) -> impl Future<Output = Result<DpopKey, KeyError>>;
    fn delete(&self) -> impl Future<Output = ()>;
    fn now_ms(&self) -> f64;
    fn sleep_ms(&self, ms: u32) -> impl Future<Output = ()>;
}

/// The platform's key store: `IndexedDB` on web, the credential store (or CNG) on desktop.
struct PlatformStore;

impl KeyStore for PlatformStore {
    fn load(&self) -> impl Future<Output = Result<Option<DpopKey>, KeyError>> {
        platform::dpop_key_load()
    }

    fn create(&self) -> impl Future<Output = Result<DpopKey, KeyError>> {
        platform::dpop_key_create()
    }

    fn delete(&self) -> impl Future<Output = ()> {
        platform::dpop_key_delete()
    }

    fn now_ms(&self) -> f64 {
        platform::now_ms()
    }

    fn sleep_ms(&self, ms: u32) -> impl Future<Output = ()> {
        platform::sleep_ms(ms)
    }
}

/// The process's proof key and the nonce and clock state its proofs depend on.
struct Proofs<S = PlatformStore> {
    store: S,
    state: ProofState,
    slot: RefCell<Slot>,
    /// Set by a sign-out until the stored key is deleted; see [`Proofs::flush_delete`].
    delete_pending: Cell<bool>,
    /// Bumped by every forget, so a load or create that awaited across one discards its result.
    generation: Cell<u64>,
    /// Leaves a failed store alone for a while.
    cooldown: Cooldown,
    /// Serialises loading, creating and deleting the stored key: two first requests racing
    /// would otherwise create two keys, and only one of them would be stored.
    lock: Mutex<()>,
}

#[derive(Default)]
enum Slot {
    /// Not looked for yet.
    #[default]
    Unloaded,
    /// Looked for, and there is none.
    Absent,
    /// Loaded or created, with its thumbprint.
    Ready { key: Rc<DpopKey>, jkt: String },
}

impl<S: KeyStore + 'static> Proofs<S> {
    fn new(store: S) -> Self {
        Self {
            store,
            state: ProofState::default(),
            slot: RefCell::default(),
            delete_pending: Cell::default(),
            generation: Cell::default(),
            cooldown: Cooldown::default(),
            lock: Mutex::new(()),
        }
    }

    /// The key to sign with: loaded on first use and whenever none is held (another tab may
    /// have created one since), reloaded when the token is bound to another key, created for a
    /// sign-in when there is none.
    async fn key(
        &self,
        create: bool,
        bound_to: Option<&str>,
    ) -> Result<Option<Rc<DpopKey>>, KeyError> {
        let _guard = self.lock.lock().await;
        self.flush_delete().await;
        let held = match &*self.slot.borrow() {
            Slot::Unloaded | Slot::Absent => None,
            Slot::Ready { jkt, .. } => Some(jkt.clone()),
        };
        if needs_load(held.as_deref(), bound_to) {
            self.cooldown.available(self.store.now_ms())?;
            let generation = self.generation.get();
            let outcome = self.within_deadline(self.store.load()).await;
            let loaded = settle(
                self.generation.get() != generation,
                self.cooldown.note(outcome, self.store.now_ms()),
            )?;
            self.install(loaded);
        }
        // No cooldown check here: `Absent` means the load above just passed one, under this lock.
        if create && matches!(*self.slot.borrow(), Slot::Absent) {
            let generation = self.generation.get();
            let outcome = self.within_deadline(self.store.create()).await;
            let created = settle(
                self.generation.get() != generation,
                self.cooldown.note(outcome, self.store.now_ms()),
            )?;
            self.install(Some(created));
        }
        Ok(match &*self.slot.borrow() {
            Slot::Ready { key, .. } => Some(Rc::clone(key)),
            Slot::Unloaded | Slot::Absent => None,
        })
    }

    fn install(&self, key: Option<DpopKey>) {
        let next = match key {
            Some(key) => {
                let jkt = key.public_jwk().thumbprint();
                Slot::Ready {
                    key: Rc::new(key),
                    jkt,
                }
            }
            None => Slot::Absent,
        };
        let changed = match (&*self.slot.borrow(), &next) {
            (Slot::Ready { jkt: old, .. }, Slot::Ready { jkt: new, .. }) => old != new,
            _ => true,
        };
        if changed {
            // Nonces are bound to the key they were issued for.
            self.state.reset();
        }
        *self.slot.borrow_mut() = next;
    }

    /// Forgets the key in memory; with `delete`, also the stored one.
    fn forget(self: &Rc<Self>, delete: bool) {
        self.generation.set(self.generation.get() + 1);
        self.state.reset();
        *self.slot.borrow_mut() = if delete { Slot::Absent } else { Slot::Unloaded };
        if !delete {
            return;
        }
        self.delete_pending.set(true);
        let proofs = Rc::clone(self);
        dioxus::dioxus_core::spawn_forever(async move {
            let _guard = proofs.lock.lock().await;
            proofs.flush_delete().await;
        });
    }

    /// Deletes the stored key if a sign-out asked for it. Runs under the lock before any load or
    /// create, so a sign-in right after a sign-out never has its new key deleted by the old one.
    async fn flush_delete(&self) {
        if self.delete_pending.replace(false) {
            // A hung store must not hold every request behind the lock; the next sign-in
            // replaces the key regardless.
            let _deleted = self.within_deadline(self.store.delete()).await;
        }
    }

    async fn within_deadline<T>(&self, operation: impl Future<Output = T>) -> Result<T, KeyError> {
        let operation = pin!(operation);
        let deadline = pin!(self.store.sleep_ms(KEY_STORE_DEADLINE_MS));
        match select(operation, deadline).await {
            Either::Left((output, _)) => Ok(output),
            Either::Right(((), _)) => Err(KeyError::Storage),
        }
    }
}

/// How long a key-store operation may take before the request goes out without it. `IndexedDB`
/// has been seen to never settle; every call, sign-in included, would wait on it.
const KEY_STORE_DEADLINE_MS: u32 = 3_000;

/// How long a store that failed is left alone.
const STORE_COOLDOWN_MS: f64 = 30_000.0;

/// When a store that failed may be asked again: a hung store would otherwise hold each request
/// behind the lock for a full deadline, one after another.
#[derive(Default)]
struct Cooldown {
    until: Cell<f64>,
}

impl Cooldown {
    /// [`KeyError::Storage`] while a recent failure's cooldown runs at `now` (epoch ms).
    fn available(&self, now: f64) -> Result<(), KeyError> {
        if now < self.until.get() {
            Err(KeyError::Storage)
        } else {
            Ok(())
        }
    }

    /// Passes `outcome` on, starting the cooldown at `now` when the store failed or timed out.
    fn note<T>(
        &self,
        outcome: Result<Result<T, KeyError>, KeyError>,
        now: f64,
    ) -> Result<T, KeyError> {
        let outcome = outcome.and_then(|inner| inner);
        if matches!(outcome, Err(KeyError::Storage)) {
            self.until.set(now + STORE_COOLDOWN_MS);
        }
        outcome
    }
}

/// A store call's outcome, unless a sign-out (here or in another tab) overtook it: then the
/// stored key may already be another session's, and whatever the call returned, a key or an
/// error, must not be read as this session's. The request fails instead of taking the key-loss
/// path, which would sign out and delete that key.
fn settle<T>(overtaken: bool, outcome: Result<T, KeyError>) -> Result<T, KeyError> {
    if overtaken {
        Err(KeyError::Storage)
    } else {
        outcome
    }
}

/// Whether the store must be read: when no key is held, or the token is bound to another one.
fn needs_load(held: Option<&str>, bound_to: Option<&str>) -> bool {
    match (held, bound_to) {
        (None, _) => true,
        (Some(held), Some(bound)) => held != bound,
        (Some(_), None) => false,
    }
}

/// What a request does when it has no key to sign with.
#[derive(Debug, PartialEq, Eq)]
enum Missing {
    /// Go out unsigned, as before `DPoP`.
    Unsigned,
    /// Go out unsigned and delete the unusable stored key, so the next sign-in makes a new one.
    Discard,
    /// Fail this request only: the key may be fine, the store just did not answer.
    Fail,
    /// The session is bound to a key that is gone: sign out.
    Lost,
}

/// `error` is why no key was available, `None` when there simply is none. A refresh carries no
/// token, so it never looks bound, yet a bound session's refresh without its proof ends the
/// session: a refresh whose store did not answer fails instead of going out unsigned.
fn on_missing(error: Option<KeyError>, bound: bool, refresh: bool) -> Missing {
    if refresh && error == Some(KeyError::Storage) {
        return Missing::Fail;
    }
    let gone = matches!(error, None | Some(KeyError::Lost | KeyError::Malformed));
    match (gone, bound) {
        (true, true) => Missing::Lost,
        (false, true) => Missing::Fail,
        (true, false) if error.is_some() => Missing::Discard,
        (_, false) => Missing::Unsigned,
    }
}

/// The `Authorization` value for a token: `DPoP` for one bound to a key, else `Bearer`.
///
/// Always set, not left to the client's default header: that holds the token the client was
/// built with, and a retry after [`RequestSigner::renew`] must carry the renewed one.
fn authorization(bound: bool, token: Option<&str>) -> Option<String> {
    let scheme = if bound { "DPoP" } else { "Bearer" };
    token.map(|token| format!("{scheme} {token}"))
}

/// Ends this tab's key with the session it was bound to: called from [`Session::clear`].
pub(crate) fn forget_key() {
    PROOFS.with(|proofs| proofs.forget(true));
}

/// Drops the in-memory key after another tab signed out: that tab deletes the stored one, and
/// deleting it here as well could delete a key it already created for its next sign-in.
pub(crate) fn drop_key() {
    PROOFS.with(|proofs| proofs.forget(false));
}

/// The signer for a client that presents `token` (or none) on behalf of `session`, renewing a
/// stale token through `keeper`. The refresh's own clients pass no keeper: they carry no token.
pub(crate) fn signer(
    session: Session,
    token: Option<&str>,
    keeper: Option<Rc<Keeper<SessionRefresher>>>,
) -> Signer {
    let seen = keeper.as_ref().map(|keeper| keeper.generation());
    Signer::new(Rc::new(SessionSigner {
        session,
        token: RefCell::new(token.map(str::to_owned)),
        renewal: keeper
            .zip(seen)
            .map(|(keeper, seen)| (keeper, Cell::new(seen))),
        proofs: PROOFS.with(Rc::clone),
    }))
}

struct SessionSigner {
    session: Session,
    /// The token presented; replaced by a renewal.
    token: RefCell<Option<String>>,
    /// The keeper, and its generation when `token` was taken: a refresh since then has already
    /// replaced the token a refusal names, so renewing joins it instead of refreshing again.
    renewal: Option<(Rc<Keeper<SessionRefresher>>, Cell<Generation>)>,
    proofs: Rc<Proofs>,
}

impl RequestSigner for SessionSigner {
    fn sign<'a>(&'a self, request: SignRequest<'a>) -> SignFuture<'a> {
        Box::pin(self.sign_request(request))
    }

    fn observe(&self, headers: &HeaderMap) {
        if fresh_from_the_server(headers) {
            self.proofs.state.observe(
                header_text(headers, &DPOP_NONCE),
                header_text(headers, &DATE),
                now_s(),
            );
        }
    }

    fn renew(&self) -> RenewFuture<'_> {
        Box::pin(self.renew_token())
    }
}

impl SessionSigner {
    /// Renews the refused token through the keeper, which allows a retry only for the session
    /// that sent it, then takes the session's token for the retry.
    async fn renew_token(&self) -> bool {
        let (Some((keeper, seen)), Some(sent)) = (&self.renewal, self.token.borrow().clone())
        else {
            return false;
        };
        let sent_as = session_key(&sent);
        if keeper.renew_refused(seen.get(), sent_as.as_deref()).await != Renewed::Retry {
            return false;
        }
        let Some(renewed) = self
            .session
            .token
            .peek()
            .clone()
            .filter(|token| *token != sent)
        else {
            return false;
        };
        seen.set(keeper.generation());
        *self.token.borrow_mut() = Some(renewed);
        true
    }

    async fn sign_request(&self, request: SignRequest<'_>) -> Result<SignedHeaders, SignError> {
        let sign_in = SIGN_IN.contains(&request.operation_id);
        let held = self.token.borrow().clone();
        let token = (!sign_in && request.operation_id != TOKENLESS)
            .then_some(held.as_deref())
            .flatten();
        let bound_to = token.and_then(jwt::bound_thumbprint);
        let bound = bound_to.is_some();
        let refresh = request.operation_id == TOKENLESS;
        let key = match self.proofs.key(sign_in, bound_to.as_deref()).await {
            Ok(Some(key)) => key,
            Ok(None) => return self.without_key(None, bound, refresh, token),
            Err(error) => return self.without_key(Some(error), bound, refresh, token),
        };
        let proof = match self
            .proofs
            .state
            .sign(&*key, request.method.as_str(), request.htu, token, now_s())
            .await
        {
            Ok(proof) => proof,
            Err(error) => return self.without_key(Some(error), bound, refresh, token),
        };
        Ok(SignedHeaders {
            authorization: authorization(bound, token)
                .as_deref()
                .map(header)
                .transpose()?,
            proof: Some(header(&proof)?),
        })
    }

    fn without_key(
        &self,
        error: Option<KeyError>,
        bound: bool,
        refresh: bool,
        token: Option<&str>,
    ) -> Result<SignedHeaders, SignError> {
        let unsigned = || {
            Ok(SignedHeaders {
                authorization: authorization(bound, token)
                    .as_deref()
                    .map(header)
                    .transpose()?,
                proof: None,
            })
        };
        match on_missing(error, bound, refresh) {
            Missing::Unsigned => unsigned(),
            Missing::Discard => {
                forget_key();
                unsigned()
            }
            Missing::Fail => Err(SignError("the proof key store did not answer".to_owned())),
            Missing::Lost => Err(self.key_lost()),
        }
    }

    /// Signs the reader out: a bound token is unusable without its key.
    fn key_lost(&self) -> SignError {
        self.session.clear();
        SignError("the proof key is gone".to_owned())
    }
}

/// A credential header value, marked sensitive so `Debug` output redacts it.
fn header(value: &str) -> Result<HeaderValue, SignError> {
    let mut value =
        HeaderValue::from_str(value).map_err(|_| SignError("unencodable header".to_owned()))?;
    value.set_sensitive(true);
    Ok(value)
}

/// Whether a response's `Date` is the server's clock now: one carrying a nonce, or a `DPoP`
/// refusal of the proof (which carries none, and is the answer to a clock that drifted). A cached
/// response's `Date` can be minutes old and would drag the clock offset back.
fn fresh_from_the_server(headers: &HeaderMap) -> bool {
    headers.contains_key(&DPOP_NONCE)
        || headers
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .any(refuses_the_proof)
}

// Only a `DPoP` challenge answers our proof; tessera's classifier also accepts `Bearer`, whose
// `Date` may come from a proxy or another realm and must not move the clock offset.
fn refuses_the_proof(challenge: &str) -> bool {
    let Some((scheme, params)) = challenge.trim_start().split_once(char::is_whitespace) else {
        return false;
    };
    scheme.eq_ignore_ascii_case("DPoP")
        && params.split(',').any(|param| {
            param.split_once('=').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("error")
                    && value.trim().trim_matches('"') == "invalid_dpop_proof"
            })
        })
}

fn header_text<'h>(headers: &'h HeaderMap, name: &HeaderName) -> Option<&'h str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn now_s() -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "epoch seconds fit an i64 for the next 292 billion years"
    )]
    let seconds = (platform::now_ms() / 1_000.0).floor() as i64;
    seconds
}

#[cfg(test)]
mod tests {
    use super::{authorization, needs_load, on_missing, Missing};
    use tessera_client::KeyError;

    /// The review's blocking case: a tab that signed out itself held "no key" and never looked
    /// again, so after another tab signed in with a new key this tab refreshed without a proof,
    /// the server refused the bound cookie, and every tab was signed out.
    #[test]
    fn the_store_is_read_whenever_no_key_is_held_or_the_binding_moved() {
        assert!(
            needs_load(None, None),
            "a refresh with no key held looks again"
        );
        assert!(needs_load(None, Some("k2")));
        assert!(needs_load(Some("k1"), Some("k2")), "another tab's new key");
        assert!(!needs_load(Some("k1"), Some("k1")));
        assert!(!needs_load(Some("k1"), None));
    }

    /// A transient store failure used to count as key loss: one tab signed every tab out and
    /// deleted a good key. Only a key that is really gone ends a bound session.
    #[test]
    fn only_a_key_that_is_gone_ends_a_bound_session() {
        assert_eq!(on_missing(None, true, false), Missing::Lost);
        assert_eq!(on_missing(Some(KeyError::Lost), true, false), Missing::Lost);
        assert_eq!(
            on_missing(Some(KeyError::Malformed), true, false),
            Missing::Lost
        );
        assert_eq!(
            on_missing(Some(KeyError::Storage), true, false),
            Missing::Fail
        );
        assert_eq!(
            on_missing(Some(KeyError::Random), true, false),
            Missing::Fail
        );
        assert_eq!(
            on_missing(Some(KeyError::Unsupported), true, false),
            Missing::Fail
        );
    }

    /// Against a server that ignores proofs nothing is bound, and nothing may stop a request.
    #[test]
    fn an_unbound_request_always_goes_out() {
        assert_eq!(on_missing(None, false, false), Missing::Unsigned);
        assert_eq!(
            on_missing(Some(KeyError::Storage), false, false),
            Missing::Unsigned
        );
        assert_eq!(
            on_missing(Some(KeyError::Lost), false, false),
            Missing::Discard
        );
    }

    /// The review caught it: a refresh carries no token, so it never looked bound, and a store
    /// timeout sent it out unsigned; for a bound session the server then ended the session as key
    /// mismatch. A refresh whose store did not answer now fails, which the client retries.
    #[test]
    fn a_refresh_whose_store_did_not_answer_fails_instead_of_going_out_unsigned() {
        assert_eq!(
            on_missing(Some(KeyError::Storage), false, true),
            Missing::Fail
        );
        assert_eq!(on_missing(None, false, true), Missing::Unsigned);
        assert_eq!(
            on_missing(Some(KeyError::Unsupported), false, true),
            Missing::Unsigned
        );
    }

    /// The review caught it: the server refuses a proof whose `iat` drifted with
    /// `invalid_dpop_proof` and no nonce, and the clock was resynced only from responses with a
    /// nonce, so the retry repeated the same drift and failed too.
    #[test]
    fn a_proof_refusal_counts_as_the_servers_clock() {
        use reqwest::header::{HeaderValue, WWW_AUTHENTICATE};
        let mut refused = reqwest::header::HeaderMap::new();
        refused.insert(
            WWW_AUTHENTICATE,
            HeaderValue::from_static(r#"DPoP error="invalid_dpop_proof", algs="ES256""#),
        );
        assert!(super::fresh_from_the_server(&refused));
        assert!(!super::fresh_from_the_server(
            &reqwest::header::HeaderMap::new()
        ));
        for unrelated in [
            r#"Bearer error="invalid_dpop_proof""#,
            r#"DPoP error="invalid_token", error_description="not invalid_dpop_proof""#,
            r#"Basic realm="invalid_dpop_proof""#,
        ] {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(WWW_AUTHENTICATE, HeaderValue::from_static(unrelated));
            assert!(!super::fresh_from_the_server(&headers), "{unrelated}");
        }
    }

    /// The review caught it: a store that hung made every request wait a full deadline behind the
    /// lock, one after another. After a failure the store is skipped until the cooldown ends,
    /// then asked again.
    #[test]
    fn a_failed_store_is_skipped_until_its_cooldown_ends() {
        let cooldown = super::Cooldown::default();
        assert_eq!(cooldown.available(0.0), Ok(()));
        let timed_out: Result<Result<(), KeyError>, KeyError> = Err(KeyError::Storage);
        assert_eq!(cooldown.note(timed_out, 1_000.0), Err(KeyError::Storage));
        assert_eq!(
            cooldown.available(1_001.0),
            Err(KeyError::Storage),
            "queued requests skip it"
        );
        assert_eq!(
            cooldown.available(1_000.0 + super::STORE_COOLDOWN_MS),
            Ok(()),
            "asked again once the cooldown ends"
        );
        assert_eq!(
            cooldown.note(Ok(Ok(7)), 50_000.0),
            Ok(7),
            "a success starts nothing"
        );
        assert_eq!(cooldown.available(50_001.0), Ok(()));
    }

    /// The review caught it: the sign-out check ran only after a successful load, so an error
    /// from a load a peer's sign-out overtook (a malformed or gone key) still took the key-loss
    /// path and deleted the new session's key. Any outcome a sign-out overtook now fails.
    #[test]
    fn an_overtaken_load_fails_whatever_it_returned() {
        for outcome in [Ok(1), Err(KeyError::Malformed), Err(KeyError::Lost)] {
            assert_eq!(super::settle(true, outcome), Err(KeyError::Storage));
        }
        assert_eq!(
            super::settle::<i32>(false, Err(KeyError::Malformed)),
            Err(KeyError::Malformed)
        );
        assert_eq!(super::settle(false, Ok(1)), Ok(1));
    }

    /// A bound token sent as `Bearer` is refused, and so is an unbound one sent as `DPoP`.
    #[test]
    fn the_scheme_follows_the_binding() {
        assert_eq!(authorization(true, Some("t")).as_deref(), Some("DPoP t"));
        assert_eq!(
            authorization(false, Some("t")).as_deref(),
            Some("Bearer t"),
            "set explicitly, so a renewed token replaces the client's default header"
        );
        assert_eq!(authorization(true, None), None);
    }

    fn claims(json: &str) -> String {
        use base64::Engine as _;
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
        format!("header.{payload}.signature")
    }

    /// The keeper compares the sent token's key with its own after a renewal, and allows a retry
    /// only when they agree: a renewal into another session must not replay the refused call, so
    /// the key is the session, and two sessions of one account are told apart.
    #[test]
    fn a_sent_token_is_keyed_by_its_session() {
        let key = |json| super::session_key(&claims(json));
        assert_eq!(
            key(r#"{"sub":"a","sid":"s1","exp":1}"#),
            key(r#"{"sub":"a","sid":"s1","exp":2}"#)
        );
        assert_ne!(
            key(r#"{"sub":"a","sid":"s1","exp":1}"#),
            key(r#"{"sub":"a","sid":"s2","exp":1}"#)
        );
        assert_eq!(key(r#"{"sub":"a","exp":1}"#).as_deref(), Some("a"));
        assert_eq!(super::session_key("not-a-jwt"), None);
    }

    /// A store whose load hangs or answers on request, whose create always fails, and whose
    /// deadline passes on request, counting what it was asked, on a set clock.
    #[derive(Default)]
    struct ScriptedStore {
        now: std::cell::Cell<f64>,
        hanging: std::cell::Cell<bool>,
        deadline_passed: std::cell::Cell<bool>,
        loads: std::cell::Cell<u32>,
        creates: std::cell::Cell<u32>,
    }

    impl super::KeyStore for std::rc::Rc<ScriptedStore> {
        fn load(
            &self,
        ) -> impl std::future::Future<Output = Result<Option<super::DpopKey>, KeyError>> {
            self.loads.set(self.loads.get() + 1);
            let store = std::rc::Rc::clone(self);
            std::future::poll_fn(move |_| {
                if store.hanging.get() {
                    std::task::Poll::Pending
                } else {
                    std::task::Poll::Ready(Ok(None))
                }
            })
        }

        fn create(&self) -> impl std::future::Future<Output = Result<super::DpopKey, KeyError>> {
            self.creates.set(self.creates.get() + 1);
            std::future::ready(Err(KeyError::Storage))
        }

        fn delete(&self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }

        fn now_ms(&self) -> f64 {
            self.now.get()
        }

        fn sleep_ms(&self, _ms: u32) -> impl std::future::Future<Output = ()> {
            let store = std::rc::Rc::clone(self);
            std::future::poll_fn(move |_| {
                if store.deadline_passed.get() {
                    std::task::Poll::Ready(())
                } else {
                    std::task::Poll::Pending
                }
            })
        }
    }

    /// The review caught it: a store that hung made every request wait a full deadline behind
    /// the lock, one after another. Through `Proofs::key` itself: requests queued behind a hung
    /// load fail at once when its deadline passes, without asking the store; a failed create
    /// starts the cooldown too; and once it ends the store is asked again.
    #[test]
    fn requests_after_a_store_failure_wait_out_the_cooldown_then_retry() {
        use futures_util::FutureExt as _;
        let store = std::rc::Rc::new(ScriptedStore::default());
        let proofs = super::Proofs::new(std::rc::Rc::clone(&store));
        let held = |result: Result<Option<_>, KeyError>| result.map(|k| k.is_some());

        store.hanging.set(true);
        {
            let mut queued = std::pin::pin!(futures_util::future::join3(
                proofs.key(false, None),
                proofs.key(false, None),
                proofs.key(true, None),
            ));
            assert!(
                queued.as_mut().now_or_never().is_none(),
                "the first request holds the lock on the hung load"
            );
            assert_eq!(store.loads.get(), 1);
            store.now.set(f64::from(super::KEY_STORE_DEADLINE_MS));
            store.deadline_passed.set(true);
            let (first, request, sign_in) = queued
                .as_mut()
                .now_or_never()
                .expect("the deadline ends the wait");
            assert_eq!(held(first), Err(KeyError::Storage));
            assert_eq!(held(request), Err(KeyError::Storage), "a queued request");
            assert_eq!(held(sign_in), Err(KeyError::Storage), "a queued sign-in");
        }
        assert_eq!(
            (store.loads.get(), store.creates.get()),
            (1, 0),
            "the queued requests left the store alone"
        );

        let key = |create: bool| held(proofs.key(create, None).now_or_never().expect("ready"));
        store.hanging.set(false);
        store.deadline_passed.set(false);
        let mut now = f64::from(super::KEY_STORE_DEADLINE_MS) + super::STORE_COOLDOWN_MS;
        store.now.set(now);
        assert_eq!(
            key(true),
            Err(KeyError::Storage),
            "loads, then the create fails"
        );
        assert_eq!((store.loads.get(), store.creates.get()), (2, 1));
        store.now.set(now + 1.0);
        assert_eq!(
            key(true),
            Err(KeyError::Storage),
            "the failed create's cooldown"
        );
        assert_eq!((store.loads.get(), store.creates.get()), (2, 1));

        now += super::STORE_COOLDOWN_MS;
        store.now.set(now);
        assert_eq!(key(false), Ok(false), "asked again once the cooldown ended");
        assert_eq!(store.loads.get(), 3);
    }
}
