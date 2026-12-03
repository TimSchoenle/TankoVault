//! Owns the client session state (`docs/ARCHITECTURE.md` §17.4).
//!
//! The access token lives only in memory (never `localStorage`, so it does not survive in
//! storage an injected script could read later), and is re-adopted from the httpOnly refresh
//! cookie on boot. Tabs of the same browser share it over a same-origin `BroadcastChannel`
//! (`crate::api::use_tab_sync`); a script running on the origin could read it there, but such a
//! script can already mint one through the refresh endpoint, so the channel adds no exposure. That holds on
//! both builds; what differs is only where the *refresh* cookie is kept between runs, which is
//! the browser's own store on web and the OS credential store on desktop
//! (`crate::api::session_store`).
//!
//! The session carries **identity only**. What the reader is allowed to do lives in
//! [`capabilities`], fetched from the server, not decoded from the token: the backend
//! authorizes per capability and a grant can be revoked at any moment, neither of which a claim
//! baked into a 15-minute token can represent. See [`jwt`] for what is still read out of the
//! token (a display name) and why doing so unverified is safe.

pub(crate) mod account_wall;
pub(crate) mod branding;
pub(crate) mod capabilities;
pub(crate) mod jwt;
pub(crate) mod legal;
pub(crate) mod prefs;
pub(crate) mod source_order;
pub(crate) mod step_up;

use dioxus::prelude::*;

/// App-wide session, provided via context at the router root. Every field is a `Signal`,
/// which is `Copy`, so the whole struct is `Copy` and event handlers can capture it freely.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Session {
    /// In-memory access token; `None` when signed out.
    ///
    /// Reading it subscribes to every renewal. A resource that only needs to know *who* is
    /// signed in goes through [`Self::is_authenticated`] or [`Self::token_value`] instead.
    pub(crate) token: Signal<Option<String>>,
    /// Who the token speaks for: `Some(sub)` while signed in, `None` otherwise.
    ///
    /// A memo, so it notifies only when the account changes (sign-in, sign-out, a different
    /// reader), and **not** when the token is merely renewed. Resources subscribed to the raw
    /// token would refetch the whole visible screen on every silent refresh (~14 minutes); on Home
    /// that is five heavy statements per reader, in step.
    identity: Memo<Option<String>>,
    /// The live display name. Seeded from the token on sign-in, but overridable so a profile
    /// rename shows everywhere *instantly*, without waiting for a new token.
    pub(crate) name: Signal<Option<String>>,
    /// Whether the boot-time silent refresh has settled. Guards the sign-in flash: until
    /// this flips, "signed out" only means "we haven't looked yet".
    pub(crate) ready: Signal<bool>,
    /// Counts sign-ins, renewals and sign-outs. A refresh captures it before its request and
    /// discards its answer if it moved: a sign-out that lands mid-refresh stays a sign-out, even
    /// one that arrives while no token is held yet, which comparing tokens cannot see.
    changes: CopyValue<u64>,
    /// The session this tab last saw end, so a peer's renewal of it that arrives late is not
    /// taken for a new sign-in.
    ended: CopyValue<Option<Ended>>,
}

/// A session this tab saw end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ended {
    /// Its token's `sid`, when it carried one.
    pub(crate) sid: Option<String>,
}

impl Session {
    /// Creates the signals. Call once inside a component (the router root).
    pub(crate) fn new() -> Self {
        let token: Signal<Option<String>> = Signal::new(None);
        Self {
            token,
            identity: Memo::new(move || {
                token
                    .read()
                    .as_deref()
                    .map(|t| jwt::subject(t).unwrap_or_default())
            }),
            name: Signal::new(None),
            ready: Signal::new(false),
            changes: CopyValue::new(0),
            ended: CopyValue::new(None),
        }
    }

    /// Whether someone is signed in. Subscribes to the account, not to token renewals.
    pub(crate) fn is_authenticated(&self) -> bool {
        self.identity.read().is_some()
    }

    /// The token to send with a request, subscribing the caller to the account only.
    ///
    /// The value is the current token, renewals included; what is *not* tracked is the renewal
    /// itself, so a resource built on this refetches when the reader changes and not every time
    /// the silent refresh lands.
    pub(crate) fn token_value(&self) -> Option<String> {
        let _account = self.identity.read();
        self.token.peek().clone()
    }

    /// Whether the boot-time silent refresh has settled, so an absent token is an *answer*,
    /// not "we have not looked yet".
    pub(crate) fn is_settled(&self) -> bool {
        *self.ready.read()
    }

    /// The signed-in user's display name: a local override (set right after a profile
    /// rename) if present, else the token's claim. Purely cosmetic: the server is
    /// authoritative.
    pub(crate) fn username(&self) -> Option<String> {
        if let Some(name) = self.name.read().clone() {
            return Some(name);
        }
        self.token.read().as_deref().and_then(jwt::username)
    }

    /// Overrides the display name shown across the UI, e.g. once a profile PATCH succeeds.
    /// Blank names are ignored so a stale token claim keeps showing instead of nothing.
    pub(crate) fn set_display_name(self, name: impl Into<String>) {
        let name = name.into();
        let mut current = self.name;
        current.set((!name.trim().is_empty()).then_some(name));
    }

    /// Records a freshly-minted access token, seeding the display name from it. A fresh token is
    /// authoritative, so it replaces any earlier local override.
    pub(crate) fn set_token(self, token: String) {
        let name = jwt::username(&token);
        let (mut name_sig, mut token_sig, mut changes) = (self.name, self.token, self.changes);
        name_sig.set(name);
        token_sig.set(Some(token));
        *changes.write() += 1;
        // A held token supersedes whatever ended before it; the next end is recorded afresh.
        let mut ended = self.ended;
        ended.set(None);
    }

    /// Clears the session (sign out).
    ///
    /// Also deletes the `DPoP` proof key and, on desktop, forgets the refresh credential in the
    /// OS credential store. That belongs here instead of at the call sites because this is what
    /// "the session is over" means in this app: a sign-out, a `401` from refresh, a deleted
    /// account and a re-pointed server all arrive through it, and a credential left behind by any
    /// one of them would sign the reader back in on the next start.
    pub(crate) fn clear(self) {
        self.end();
        crate::api::forget_session();
    }

    /// Clears the session because another tab signed out. That tab deletes the shared proof key;
    /// this one only drops its copy, so a late message cannot delete the key of a newer sign-in.
    pub(crate) fn clear_after_peer(self) {
        self.end();
        crate::api::drop_proof_key();
    }

    fn end(self) {
        let (mut token, mut name, mut changes) = (self.token, self.name, self.changes);
        // Only when a token was held: clearing an already signed-out tab must not forget which
        // session it saw end.
        let held = token.peek().clone();
        if let Some(held) = held {
            self.note_ended(jwt::session_id(&held));
        }
        token.set(None);
        name.set(None);
        *changes.write() += 1;
    }

    /// Records that the session `sid` ended, never lowering the bar a peer's token has to clear:
    /// an unnamed end raises it past every session until this tab holds a token again, and a
    /// named end only ever moves it to a newer session.
    pub(crate) fn note_ended(self, sid: Option<String>) {
        let known = self.ended.peek().clone();
        let replace = match (&known, &sid) {
            (None, _) | (Some(Ended { sid: Some(_) }), None) => true,
            (Some(Ended { sid: Some(old) }), Some(new)) => jwt::newer_session(new, old),
            (Some(Ended { sid: None }), _) => false,
        };
        if replace {
            let mut ended = self.ended;
            ended.set(Some(Ended { sid }));
        }
    }

    /// The session this tab last saw end; see the field.
    pub(crate) fn ended(&self) -> Option<Ended> {
        self.ended.peek().clone()
    }

    /// The change count; see the field.
    pub(crate) fn changes(&self) -> u64 {
        *self.changes.peek()
    }

    pub(crate) fn mark_ready(self) {
        let mut ready = self.ready;
        ready.set(true);
    }

    /// Milliseconds until the current token's `exp`, or `None` when signed out or the token
    /// won't decode. Drives the refresh schedule: a client-side hint only; the server remains
    /// the authority on expiry.
    ///
    /// Untracked: it is read inside every [`crate::api::Api::call`], and subscribing there would
    /// refetch each calling screen on every renewal, which [`Self::token_value`] exists to avoid.
    pub(crate) fn expires_in_ms(&self) -> Option<f64> {
        Some(self.expires_at_ms()? - crate::platform::now_ms())
    }

    /// The current token's `exp` in epoch milliseconds, read without subscribing.
    fn expires_at_ms(&self) -> Option<f64> {
        let token = self.token.peek().clone()?;
        let exp = jwt::expires_at(&token)?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a unix-second timestamp; the precision f64 loses there is far below the \
                      minute-scale granularity this scheduling hint is used at"
        )]
        Some(exp as f64 * 1000.0)
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// The session for any descendant component.
pub(crate) fn use_session() -> Session {
    use_context::<Session>()
}

#[cfg(test)]
mod tests {
    use super::Session;
    use base64::Engine as _;
    use dioxus::dioxus_core::{NoOpMutations, ReactiveContext, ScopeId, VirtualDom};
    use dioxus::prelude::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    fn token(sub: &str, exp: i64) -> String {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(format!(r#"{{"sub":"{sub}","exp":{exp}}}"#));
        format!("header.{payload}.signature")
    }

    /// A token renewal for the same account must not re-run what the account keys.
    ///
    /// The bug this pins: every `use_resource` built its client from the raw token signal, so the
    /// silent refresh every ~14 minutes restarted every resource on screen at once. Home is five
    /// statements recomputing the reader's unread state over the whole watchlist, and production
    /// logged them in a burst on exactly that cadence, 6–30 s each. Sign-in, sign-out and a change
    /// of account must still re-run it.
    #[test]
    fn a_renewal_does_not_rerun_what_the_signed_in_account_keys() {
        let mut dom = VirtualDom::new(|| rsx! {});
        dom.rebuild(&mut NoOpMutations);
        dom.in_scope(ScopeId::APP, || {
            let session = Session::new();
            let runs = Arc::new(AtomicU32::new(0));
            let context = ReactiveContext::new_with_callback(
                {
                    let runs = Arc::clone(&runs);
                    move || {
                        runs.fetch_add(1, Ordering::Relaxed);
                    }
                },
                ScopeId::APP,
                std::panic::Location::caller(),
            );
            let subscribe = || {
                context.reset_and_run_in(|| {
                    let _ = session.token_value();
                    let _ = session.is_authenticated();
                });
            };
            subscribe();

            // Each step forces the identity memo to settle before counting, which is what the
            // runtime would do on its next turn.
            let step = |next: Option<String>| {
                match next {
                    Some(t) => session.set_token(t),
                    None => session.clear(),
                }
                let _ = session.identity.peek();
                let _ = session.is_authenticated();
                let fired = runs.swap(0, Ordering::Relaxed);
                subscribe();
                fired
            };

            assert!(step(Some(token("reader", 1_000))) > 0, "signing in");
            assert_eq!(step(Some(token("reader", 2_000))), 0, "a renewal");
            assert_eq!(step(Some(token("reader", 3_000))), 0, "another renewal");
            assert!(
                step(Some(token("someone-else", 4_000))) > 0,
                "a change of account"
            );
            assert!(step(None) > 0, "signing out");
        });
    }

    /// `expires_in_ms` is read inside every `Api::call`, which runs in its screen's reactive
    /// scope; a tracked read there would refetch every such screen on each silent refresh.
    #[test]
    fn reading_the_expiry_subscribes_to_nothing() {
        let mut dom = VirtualDom::new(|| rsx! {});
        dom.rebuild(&mut NoOpMutations);
        dom.in_scope(ScopeId::APP, || {
            let session = Session::new();
            session.set_token(token("reader", 1_000));
            let runs = Arc::new(AtomicU32::new(0));
            let context = ReactiveContext::new_with_callback(
                {
                    let runs = Arc::clone(&runs);
                    move || {
                        runs.fetch_add(1, Ordering::Relaxed);
                    }
                },
                ScopeId::APP,
                std::panic::Location::caller(),
            );
            // `expires_at_ms` is the read inside `expires_in_ms`; the clock half needs a browser.
            context.reset_and_run_in(|| {
                let _ = session.expires_at_ms();
            });
            session.set_token(token("reader", 2_000));
            session.clear();
            assert_eq!(runs.load(Ordering::Relaxed), 0);
        });
    }
}
