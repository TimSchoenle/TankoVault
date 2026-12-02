//! Owns this app's `DPoP` proof key (RFC 9449) and the signer the generated client carries.
//!
//! A key is created by the first sign-in call and deleted at sign-out; while one exists every
//! request carries a fresh proof. A token the server bound to the key (`cnf.jkt`) is sent as
//! `DPoP <token>`, any other as `Bearer`, so a server that ignores proofs sees what it saw
//! before. A bound token with no key to prove it is key loss, and signs the reader out: the
//! session can no longer be used, whatever happened to the key.

use crate::platform::{self, DpopKey};
use crate::state::{jwt, Session};
use futures_util::future::{select, Either};
use futures_util::lock::Mutex;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, DATE};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use tankovault_api_client::hooks::{
    RequestSigner, SignError, SignFuture, SignRequest, SignedHeaders, Signer, DPOP_NONCE,
};
use tessera_client::{KeyError, ProofSigner as _, ProofState};

/// Operations that mint a session: the proof sent with them is what the server binds it to, so
/// they create a key when there is none. They present no access token, so their proofs carry no
/// `ath`; neither does `refresh`, which is cookie-authenticated.
const SIGN_IN: [&str; 4] = ["login", "register", "mfa_verify", "passkey_login_finish"];
const TOKENLESS: &str = "refresh";

thread_local! {
    // One per process (or tab), like the key it holds; read by the signer of every client and by
    // `Session::clear`, which knows nothing about the API handle.
    static PROOFS: Rc<Proofs> = Rc::new(Proofs::default());
}

/// The process's proof key and the nonce and clock state its proofs depend on.
#[derive(Default)]
struct Proofs {
    state: ProofState,
    slot: RefCell<Slot>,
    /// Set by a sign-out until the stored key is deleted; see [`Proofs::flush_delete`].
    delete_pending: Cell<bool>,
    /// Bumped by every forget, so a load or create that awaited across one discards its result.
    generation: Cell<u64>,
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

impl Proofs {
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
            let generation = self.generation.get();
            let loaded = within_deadline(platform::dpop_key_load()).await??;
            // A sign-out while this awaited: its key is being deleted, so keep the cleared slot.
            if self.generation.get() != generation {
                return Ok(None);
            }
            self.install(loaded);
        }
        if create && matches!(*self.slot.borrow(), Slot::Absent) {
            let generation = self.generation.get();
            let created = within_deadline(platform::dpop_key_create()).await??;
            if self.generation.get() != generation {
                return Ok(None);
            }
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
            let _deleted = within_deadline(platform::dpop_key_delete()).await;
        }
    }
}

/// How long a key-store operation may take before the request goes out without it. `IndexedDB`
/// has been seen to never settle; every call, sign-in included, would wait on it.
const KEY_STORE_DEADLINE_MS: u32 = 3_000;

async fn within_deadline<T>(operation: impl Future<Output = T>) -> Result<T, KeyError> {
    let operation = pin!(operation);
    let deadline = pin!(platform::sleep_ms(KEY_STORE_DEADLINE_MS));
    match select(operation, deadline).await {
        Either::Left((output, _)) => Ok(output),
        Either::Right(((), _)) => Err(KeyError::Storage),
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

/// `error` is why no key was available, `None` when there simply is none.
fn on_missing(error: Option<KeyError>, bound: bool) -> Missing {
    let gone = matches!(error, None | Some(KeyError::Lost | KeyError::Malformed));
    match (gone, bound) {
        (true, true) => Missing::Lost,
        (false, true) => Missing::Fail,
        (true, false) if error.is_some() => Missing::Discard,
        (_, false) => Missing::Unsigned,
    }
}

/// The `Authorization` value for a token: `DPoP` for one bound to a key, else the client's
/// default `Bearer` stands.
fn authorization(bound: bool, token: Option<&str>) -> Option<String> {
    token.filter(|_| bound).map(|token| format!("DPoP {token}"))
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

/// The signer for a client that presents `token` (or none) on behalf of `session`.
pub(crate) fn signer(session: Session, token: Option<&str>) -> Signer {
    Signer::new(Rc::new(SessionSigner {
        session,
        token: token.map(str::to_owned),
        proofs: PROOFS.with(Rc::clone),
    }))
}

struct SessionSigner {
    session: Session,
    token: Option<String>,
    proofs: Rc<Proofs>,
}

impl RequestSigner for SessionSigner {
    fn sign<'a>(&'a self, request: SignRequest<'a>) -> SignFuture<'a> {
        Box::pin(self.sign_request(request))
    }

    fn observe(&self, headers: &HeaderMap) {
        // Only a response carrying a nonce is known fresh from the server; a cached one's
        // `Date` can be minutes old and would drag the clock offset back.
        if let Some(nonce) = header_text(headers, &DPOP_NONCE) {
            self.proofs
                .state
                .observe(Some(nonce), header_text(headers, &DATE), now_s());
        }
    }
}

impl SessionSigner {
    async fn sign_request(&self, request: SignRequest<'_>) -> Result<SignedHeaders, SignError> {
        let sign_in = SIGN_IN.contains(&request.operation_id);
        let token = (!sign_in && request.operation_id != TOKENLESS)
            .then_some(self.token.as_deref())
            .flatten();
        let bound_to = token.and_then(jwt::bound_thumbprint);
        let bound = bound_to.is_some();
        let key = match self.proofs.key(sign_in, bound_to.as_deref()).await {
            Ok(Some(key)) => key,
            Ok(None) => return self.without_key(None, bound),
            Err(error) => return self.without_key(Some(error), bound),
        };
        let proof = match self
            .proofs
            .state
            .sign(&*key, request.method.as_str(), request.htu, token, now_s())
            .await
        {
            Ok(proof) => proof,
            Err(error) => return self.without_key(Some(error), bound),
        };
        let header = |value: String| {
            let mut value = HeaderValue::from_str(&value)
                .map_err(|_| SignError("unencodable header".to_owned()))?;
            value.set_sensitive(true);
            Ok(value)
        };
        Ok(SignedHeaders {
            authorization: authorization(bound, token).map(header).transpose()?,
            proof: Some(header(proof)?),
        })
    }

    fn without_key(
        &self,
        error: Option<KeyError>,
        bound: bool,
    ) -> Result<SignedHeaders, SignError> {
        match on_missing(error, bound) {
            Missing::Unsigned => Ok(SignedHeaders::default()),
            Missing::Discard => {
                forget_key();
                Ok(SignedHeaders::default())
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
        assert_eq!(on_missing(None, true), Missing::Lost);
        assert_eq!(on_missing(Some(KeyError::Lost), true), Missing::Lost);
        assert_eq!(on_missing(Some(KeyError::Malformed), true), Missing::Lost);
        assert_eq!(on_missing(Some(KeyError::Storage), true), Missing::Fail);
        assert_eq!(on_missing(Some(KeyError::Random), true), Missing::Fail);
        assert_eq!(on_missing(Some(KeyError::Unsupported), true), Missing::Fail);
    }

    /// Against a server that ignores proofs nothing is bound, and nothing may stop a request.
    #[test]
    fn an_unbound_request_always_goes_out() {
        assert_eq!(on_missing(None, false), Missing::Unsigned);
        assert_eq!(
            on_missing(Some(KeyError::Storage), false),
            Missing::Unsigned
        );
        assert_eq!(on_missing(Some(KeyError::Lost), false), Missing::Discard);
    }

    /// A bound token sent as `Bearer` is refused, and so is an unbound one sent as `DPoP`.
    #[test]
    fn the_scheme_follows_the_binding() {
        assert_eq!(authorization(true, Some("t")).as_deref(), Some("DPoP t"));
        assert_eq!(
            authorization(false, Some("t")),
            None,
            "the default Bearer stands"
        );
        assert_eq!(authorization(true, None), None);
    }
}
