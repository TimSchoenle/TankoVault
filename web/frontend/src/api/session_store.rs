//! Owns the desktop build's cookie jar, and the OS credential store behind it.
//!
//! The refresh credential is an `HttpOnly` cookie. On web the browser owns the jar and there is
//! nothing to decide; a native `reqwest` has no cookie store at all unless asked, and a jar that
//! only lives in memory ends the reader's session every time they close the app.
//!
//! **Why the OS credential store and not a file.** The property the web build gets for free is
//! that the refresh cookie is encrypted at rest, scoped to the user's login, and unreachable from
//! script. `settings.json` offers none of that: it is plain text readable by every process
//! running as the reader, so a long-lived bearer credential in it would be strictly worse than
//! signing out on exit. The Credential Manager, the Secret Service and the Keychain each offer
//! exactly the missing guarantee, so that is where this writes and nowhere else. Where the store
//! is unavailable (a headless Linux session with no Secret Service provider) every call is a
//! silent no-op and the session ends with the app, not lands in a file.
//!
//! **The access token is still memory-only, on both builds.** It is minted from the refresh
//! credential in seconds and persisting it would widen the window a stolen copy is useful for,
//! for nothing.
//!
//! Every credential here (the `Set-Cookie` lines, the proof key's scalar) is a `SecretString`:
//! redacted in `Debug`, zeroized when dropped, and read only through `expose_secret`. The one
//! place they are written out in the clear is the document handed to the credential store.

use cookie::Cookie;
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::HeaderValue;
use secrecy::{ExposeSecret as _, SecretString};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use tessera_keys::StoredRef;

/// The credential-store account the session document is filed under, beside the service name in
/// `crate::platform`. One account, not one per server: the app talks to a single server at a
/// time (`platform::server_origin`), and a second entry would be a credential for a server the
/// reader has moved off and cannot see.
const CREDENTIAL_ACCOUNT: &str = "session";

/// What is written to the credential store.
///
/// The `Set-Cookie` lines are kept **verbatim**, keyed by cookie name, not reduced to the
/// token they carry. The name and `Path` this server issues depend on its own `cookie_secure`
/// setting (`__Host-refresh_token` at `/` when it is on, an unprefixed name at `/v1/auth` when
/// it is not), and a frontend that hard-coded either would be mirroring a constant it has no
/// compile-time relationship with. Replaying the line the server sent needs to know none of that.
#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
struct StoredSession {
    /// Serialised origin of the server these came from, so a document left behind by a server
    /// the reader has since re-pointed away from is discarded instead of replayed.
    origin: String,
    /// `Set-Cookie` lines by cookie name. Empty means "signed out", and is never written: the
    /// entry is deleted instead.
    #[serde(serialize_with = "expose_map")]
    cookies: BTreeMap<String, SecretString>,
    /// The `DPoP` proof key the session is bound to. Kept in this document so key and cookie are
    /// written together, cleared together and dropped together on a server switch: a cookie
    /// without its key is a session the server refuses as key loss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dpop: Option<StoredKey>,
}

/// A proof key as stored. `kind` names the backend, so a later one (a hardware key, which
/// stores a handle instead) can tell its entries from this one's.
#[derive(serde::Serialize, serde::Deserialize, Debug)]
struct StoredKey {
    kind: String,
    /// The software key's scalar, base64url.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "expose_option"
    )]
    secret: Option<SecretString>,
    /// A hardware or OS key's name in its store; not a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handle: Option<String>,
}

impl StoredKey {
    fn to_ref(&self) -> StoredRef {
        StoredRef {
            kind: self.kind.clone(),
            secret: self.secret.clone(),
            handle: self.handle.clone(),
        }
    }
}

/// Deletes a key that lives outside this document (a Windows CNG key) along with its entry, so
/// a session's end leaves no key behind in the TPM. Logged, not returned: the session is over.
fn delete_native(key: Option<StoredKey>) {
    let Some(key) = key else {
        return;
    };
    if let Err(error) = tessera_keys::NativeKey::delete(&key.to_ref()) {
        tracing::warn!(%error, kind = key.kind, "the proof key could not be deleted");
    }
}

/// Writes a secret in the clear: only for the document the credential store keeps.
#[expect(
    clippy::ref_option,
    reason = "serde's `serialize_with` hands the field over as `&Option<T>`"
)]
fn expose_option<S: serde::Serializer>(
    secret: &Option<SecretString>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match secret {
        Some(secret) => serializer.serialize_some(secret.expose_secret()),
        None => serializer.serialize_none(),
    }
}

/// [`expose_option`] for each value of a map.
fn expose_map<S: serde::Serializer>(
    map: &BTreeMap<String, SecretString>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(map.iter().map(|(name, line)| (name, line.expose_secret())))
}

impl StoredSession {
    /// Folds one response's `Set-Cookie` lines into this document, reporting whether it changed.
    ///
    /// Pure, and separate from the credential store for that reason: rotation, removal and the
    /// server switch are the three cases that decide whether a reader stays signed in, and they
    /// are asserted below, not reasoned about.
    fn record(&mut self, origin: &str, lines: &[&str]) -> bool {
        if lines.is_empty() {
            return false;
        }
        // A response from a different server than the one on file: its cookies are the whole
        // session now, and the previous server's are not ours to keep.
        let mut changed = self.origin != origin;
        if changed {
            self.cookies.clear();
            // A key recorded while nothing was on file belongs to the sign-in this response
            // answers; only another server's key goes with its cookies.
            if !self.origin.is_empty() {
                self.dpop = None;
            }
            origin.clone_into(&mut self.origin);
        }
        for line in lines {
            let Ok(cookie) = Cookie::parse(*line) else {
                continue;
            };
            let name = cookie.name().to_owned();
            changed |= if is_removal(&cookie) {
                self.cookies.remove(&name).is_some()
            } else {
                self.cookies
                    .insert(name, SecretString::from(*line))
                    .is_none_or(|previous| previous.expose_secret() != *line)
            };
        }
        changed
    }
}

/// Whether this `Set-Cookie` clears the cookie instead of setting it.
///
/// The two forms this server uses: an empty value (its logout removal cookie) and a non-positive
/// `Max-Age`. An `Expires` in the past would be a third, but recognising it needs a clock and
/// nothing issues one: a stale line replayed into the jar is dropped there on the same test.
fn is_removal(cookie: &Cookie<'_>) -> bool {
    cookie.value().is_empty() || cookie.max_age().is_some_and(|age| !age.is_positive())
}

/// A `reqwest` cookie jar that mirrors the session cookie into the OS credential store.
///
/// The mirroring hangs off [`CookieStore::set_cookies`] deliberately. That is the one point every
/// response carrying a `Set-Cookie` passes through, so sign-in, the fifteen-minute rotation, the
/// passkey and email-verification paths and logout are all covered without a call at any of them,
/// and a route added later is covered without anyone remembering this file exists.
pub(crate) struct SessionJar {
    jar: Jar,
    stored: Mutex<StoredSession>,
    /// Moves on every write and every [`Self::forget`], and is held for the length of each, so a
    /// refresh's check and its write are one step; see [`RefreshJar`].
    generation: Mutex<u64>,
}

impl SessionJar {
    /// Builds the jar, replaying the stored session into it if one is on file for the server this
    /// app is currently pointed at.
    ///
    /// Blocking, and it has to be. This runs from `provide_api` during the first render, which is
    /// strictly before the boot-time silent refresh in [`crate::components::Shell`] fires: that
    /// ordering is the whole reason the refresh finds a cookie to present. Deferring the read to
    /// keep the first frame prompt would race it, and losing that race signs the reader out on a
    /// start where they should have stayed in. The cost is that a locked keyring's unlock prompt
    /// holds the window until it is answered.
    fn restore() -> Self {
        let jar = Jar::default();
        let current = normalised_origin(&crate::platform::origin());
        let stored = match read_document() {
            Some(stored) if Some(&stored.origin) == current.as_ref() => stored,
            // On file, but for another server. Delete, not keep: it is a live credential
            // for a host this install no longer talks to, and nothing will ever come back for it.
            Some(_) => {
                crate::platform::credential_delete(CREDENTIAL_ACCOUNT);
                StoredSession::default()
            }
            None => StoredSession::default(),
        };
        if let Ok(url) = reqwest::Url::parse(&stored.origin) {
            for line in stored.cookies.values() {
                jar.add_cookie_str(line.expose_secret(), &url);
            }
        }
        Self {
            jar,
            stored: Mutex::new(stored),
            generation: Mutex::new(0),
        }
    }

    /// Forgets the persisted session, for when the app has concluded there is no longer one:
    /// a `401` from refresh, a sign-out, a deleted account, a re-pointed server.
    ///
    /// Only the persisted half: the in-memory jar keeps whatever it holds, which is either
    /// already cleared by the server's removal cookie or a dead token the next sign-in overwrites
    /// under the same name.
    pub(crate) fn forget(&self) {
        guarded(&self.generation, None, || {
            if let Ok(mut stored) = self.stored.lock() {
                delete_native(std::mem::take(&mut *stored).dpop);
            }
            crate::platform::credential_delete(CREDENTIAL_ACCOUNT);
        });
    }

    /// Applies `Set-Cookie` headers to the jar and the credential store.
    fn write(&self, headers: &[&HeaderValue], url: &reqwest::Url) {
        self.jar.set_cookies(&mut headers.iter().copied(), url);
        let lines: Vec<&str> = headers.iter().filter_map(|h| h.to_str().ok()).collect();
        self.persist(&lines, url);
    }

    /// Folds `lines` into the stored document and writes it out if it moved.
    fn persist(&self, lines: &[&str], url: &reqwest::Url) {
        let Ok(mut stored) = self.stored.lock() else {
            return;
        };
        if !stored.record(&url.origin().ascii_serialization(), lines) {
            return;
        }
        if stored.cookies.is_empty() {
            crate::platform::credential_delete(CREDENTIAL_ACCOUNT);
        } else {
            write_document(&stored);
        }
    }

    /// Where the session's proof key is, if one is on file.
    pub(crate) fn dpop_key(&self) -> Option<StoredRef> {
        let stored = self.stored.lock().ok()?;
        stored.dpop.as_ref().map(StoredKey::to_ref)
    }

    /// Records a new proof key. Written out with the cookie: before sign-in has set one there is
    /// no session for the key to outlive the process with.
    pub(crate) fn set_dpop_key(&self, key: StoredRef) {
        let Ok(mut stored) = self.stored.lock() else {
            return;
        };
        stored.dpop = Some(StoredKey {
            kind: key.kind,
            secret: key.secret,
            handle: key.handle,
        });
        if !stored.cookies.is_empty() {
            write_document(&stored);
        }
    }

    /// Forgets the proof key, keeping whatever cookie is on file.
    pub(crate) fn forget_dpop(&self) {
        let Ok(mut stored) = self.stored.lock() else {
            return;
        };
        let key = stored.dpop.take();
        if key.is_some() && !stored.cookies.is_empty() {
            write_document(&stored);
        }
        delete_native(key);
    }
}

// `reqwest::Url` instead of `url::Url` throughout: it is the same type re-exported, and naming
// it this way keeps `url` out of this crate's direct dependencies for one signature.
impl CookieStore for SessionJar {
    fn set_cookies(
        &self,
        cookie_headers: &mut dyn Iterator<Item = &HeaderValue>,
        url: &reqwest::Url,
    ) {
        // Collected because the iterator is single-pass and both the jar and the credential store
        // need it. Non-UTF-8 headers are dropped here only: the jar still receives them, since
        // what it can parse is its own business.
        let headers: Vec<&HeaderValue> = cookie_headers.collect();
        guarded(&self.generation, None, || self.write(&headers, url));
    }

    fn cookies(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        self.jar.cookies(url)
    }
}

/// The shared jar as a refresh sees it: its `Set-Cookie` lands only if nothing else wrote the
/// jar, or forgot the session, since the refresh started.
pub(crate) struct RefreshJar {
    jar: Arc<SessionJar>,
    seen: u64,
}

impl RefreshJar {
    /// The shared jar, as of now.
    pub(crate) fn now() -> Self {
        let jar = session_jar();
        // A poisoned lock reads as a generation no write will match: the refresh's cookie is
        // dropped, which costs a sign-in at worst and never restores a superseded session.
        let seen = jar
            .generation
            .lock()
            .map_or(u64::MAX, |generation| *generation);
        Self { jar, seen }
    }
}

impl CookieStore for RefreshJar {
    fn set_cookies(
        &self,
        cookie_headers: &mut dyn Iterator<Item = &HeaderValue>,
        url: &reqwest::Url,
    ) {
        let headers: Vec<&HeaderValue> = cookie_headers.collect();
        guarded(&self.jar.generation, Some(self.seen), || {
            self.jar.write(&headers, url);
        });
    }

    fn cookies(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        self.jar.cookies(url)
    }
}

/// Runs `write` holding `generation`, after moving it on; with `expected`, only if it still
/// reads that. Whether `write` ran.
///
/// The lock is held across `write`, not just the check: otherwise a sign-in's cookie could land
/// between a refresh's check and its write, and the refresh would overwrite it.
fn guarded(generation: &Mutex<u64>, expected: Option<u64>, write: impl FnOnce()) -> bool {
    let Ok(mut current) = generation.lock() else {
        return false;
    };
    if expected.is_some_and(|seen| seen != *current) {
        return false;
    }
    *current = current.wrapping_add(1);
    write();
    true
}

/// The process's one jar, shared by every client `super::build_http_client` makes.
///
/// **Shared, not per-client, and that is the whole point.** `build_http_client` runs again every
/// time the access token changes (which is every fifteen minutes, by design), and a jar owned by
/// the client would be discarded with it, taking the refresh cookie the *next* refresh depends
/// on. The session would then end at the first expiry after sign-in.
pub(crate) fn session_jar() -> Arc<SessionJar> {
    static JAR: OnceLock<Arc<SessionJar>> = OnceLock::new();
    Arc::clone(JAR.get_or_init(|| Arc::new(SessionJar::restore())))
}

/// Writes `stored` to the credential store. The serialised document holds every credential in
/// the clear, so it is wrapped at once and dropped (zeroized) as soon as the store has it.
fn write_document(stored: &StoredSession) {
    if let Ok(document) = serde_json::to_string(stored).map(SecretString::from) {
        crate::platform::credential_set(CREDENTIAL_ACCOUNT, document.expose_secret());
    }
}

/// The stored document, if the credential store has one that still parses.
fn read_document() -> Option<StoredSession> {
    let document = SecretString::from(crate::platform::credential_get(CREDENTIAL_ACCOUNT)?);
    serde_json::from_str(document.expose_secret()).ok()
}

/// `origin` as a URL origin, or `None` when it is empty or unparseable: first run, or a settings
/// file that has been edited into nonsense.
///
/// Compared in this form instead of as the reader typed it: `https://tanko.example:443` and
/// `https://tanko.example` are the same server, and a string comparison would throw the
/// credential away on the next start for a port number.
fn normalised_origin(origin: &str) -> Option<String> {
    reqwest::Url::parse(origin)
        .ok()
        .map(|url| url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::{guarded, StoredKey, StoredSession};
    use secrecy::ExposeSecret as _;
    use secrecy::SecretString;
    use std::sync::Mutex;

    /// The review caught it: a refresh superseded by a sign-in still wrote its `Set-Cookie`,
    /// replacing the newer session's refresh cookie with the old one; and with the check and the
    /// write as two steps, a sign-in could still land between them.
    #[test]
    fn a_refresh_writes_only_if_nothing_wrote_since_it_started() {
        let generation = Mutex::new(4);
        assert!(guarded(&generation, Some(4), || {
            assert!(
                generation.try_lock().is_err(),
                "the write runs holding the generation"
            );
        }));
        assert!(
            !guarded(&generation, Some(4), || panic!(
                "a stale refresh must not write"
            )),
            "a sign-in or sign-out wrote the jar"
        );
        assert!(guarded(&generation, None, || {}), "an ordinary write");
        assert!(!guarded(&generation, Some(5), || {}));
        assert!(guarded(&generation, Some(6), || {}));
    }

    const ORIGIN: &str = "https://tanko.example";
    const SET: &str = "__Host-refresh_token=first; HttpOnly; Secure; SameSite=Strict; Path=/; \
                       Max-Age=2592000";
    const ROTATED: &str = "__Host-refresh_token=second; HttpOnly; Secure; SameSite=Strict; \
                           Path=/; Max-Age=2592000";
    const REMOVAL: &str = "__Host-refresh_token=; HttpOnly; Secure; SameSite=Strict; Path=/";

    #[test]
    fn a_set_cookie_is_recorded_verbatim_under_its_name() {
        let mut stored = StoredSession::default();
        assert!(stored.record(ORIGIN, &[SET]));
        assert_eq!(stored.origin, ORIGIN);
        assert_eq!(stored.cookies["__Host-refresh_token"].expose_secret(), SET);
    }

    /// Rotation is the case that decides whether the reader is still signed in tomorrow: the
    /// server hands out a new refresh token every fifteen minutes and revokes the one it
    /// replaced, so a document that kept the *first* line would persist a token that is already
    /// dead and 401 on the next start.
    #[test]
    fn a_rotated_cookie_replaces_the_one_it_supersedes() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(stored.record(ORIGIN, &[ROTATED]));
        assert_eq!(stored.cookies.len(), 1);
        assert_eq!(
            stored.cookies["__Host-refresh_token"].expose_secret(),
            ROTATED
        );
    }

    /// Re-recording the same line must not report a change, or every response would rewrite the
    /// credential store.
    #[test]
    fn an_unchanged_cookie_reports_no_change() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(!stored.record(ORIGIN, &[SET]));
    }

    /// Logout clears the cookie by setting it empty instead of by any header naming a deletion.
    /// Read as an ordinary value that would leave the revoked token on file, and the next start
    /// would replay a credential the reader explicitly signed out of.
    #[test]
    fn a_removal_cookie_drops_the_stored_line() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(stored.record(ORIGIN, &[REMOVAL]));
        assert!(stored.cookies.is_empty(), "an empty value clears the entry");
    }

    #[test]
    fn a_non_positive_max_age_also_drops_it() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(stored.record(ORIGIN, &["__Host-refresh_token=stale; Path=/; Max-Age=0"]));
        assert!(stored.cookies.is_empty());
    }

    /// Re-pointing the app at another server must not leave the previous one's credential in a
    /// document that now claims to describe the new one: the next start would replay it against
    /// the wrong host.
    #[test]
    fn a_response_from_another_origin_replaces_the_whole_document() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(stored.record("https://other.example", &[ROTATED]));
        assert_eq!(stored.origin, "https://other.example");
        assert_eq!(stored.cookies.len(), 1);
        assert_eq!(
            stored.cookies["__Host-refresh_token"].expose_secret(),
            ROTATED
        );
    }

    fn with_key() -> StoredSession {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        stored.dpop = Some(StoredKey {
            kind: "software".to_owned(),
            secret: Some(SecretString::from("scalar")),
            handle: None,
        });
        stored
    }

    /// The refresh is bound to the proof key: a rotation that dropped the key would leave a
    /// cookie the server refuses as key loss on the next start, signing the reader out.
    #[test]
    fn a_rotation_keeps_the_proof_key() {
        let mut stored = with_key();
        assert!(stored.record(ORIGIN, &[ROTATED]));
        assert!(stored.dpop.is_some());
    }

    /// The previous server's key is as much a credential for it as its cookie.
    #[test]
    fn a_server_switch_drops_the_proof_key() {
        let mut stored = with_key();
        assert!(stored.record("https://other.example", &[ROTATED]));
        assert!(stored.dpop.is_none());
    }

    /// The bug this pins: the key is made just before the sign-in request, while nothing is on
    /// file, and the sign-in's own `Set-Cookie` looked like a switch from the empty origin to the
    /// server, which dropped the key. The session was then bound to a key the next start did not
    /// have, and the server ended it as key loss.
    #[test]
    fn a_key_made_before_the_first_cookie_survives_the_sign_in() {
        let mut stored = StoredSession {
            dpop: with_key().dpop,
            ..StoredSession::default()
        };
        assert!(stored.record(ORIGIN, &[SET]));
        assert!(stored.dpop.is_some());
    }

    /// Documents written before proof keys existed still restore their session.
    #[test]
    fn a_document_without_a_key_still_parses_and_round_trips() {
        let old: StoredSession =
            serde_json::from_str(r#"{"origin":"https://tanko.example","cookies":{}}"#)
                .expect("parses");
        assert!(old.dpop.is_none());
        let written = serde_json::to_string(&with_key()).expect("serialises");
        let read: StoredSession = serde_json::from_str(&written).expect("parses");
        assert_eq!(
            read.dpop
                .and_then(|key| key.secret)
                .map(|secret| secret.expose_secret().to_owned()),
            Some("scalar".to_owned())
        );
    }

    /// Most responses carry no `Set-Cookie` at all; they must not be mistaken for a server
    /// switch and wipe the session.
    #[test]
    fn a_response_with_no_set_cookie_changes_nothing() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        assert!(!stored.record("https://other.example", &[]));
        assert_eq!(stored.origin, ORIGIN);
        assert_eq!(stored.cookies.len(), 1);
    }

    /// Rule 9: the refresh cookie and the proof key's scalar sat in this document as plain
    /// `String`s, which nothing redacted or zeroized. As secrets they print as redacted, and the
    /// stored form is still exactly what a document written before this change holds, so an
    /// installed app keeps its session across the upgrade.
    #[test]
    fn credentials_are_redacted_in_memory_and_stored_unchanged() {
        let written = serde_json::to_string(&with_key()).expect("serialises");
        assert!(!format!("{:?}", with_key()).contains("scalar"));
        assert!(!format!("{:?}", with_key()).contains("first"));
        let before = format!(
            r#"{{"origin":"{ORIGIN}","cookies":{{"__Host-refresh_token":{}}},"dpop":{{"kind":"software","secret":"scalar"}}}}"#,
            serde_json::to_string(SET).expect("a JSON string")
        );
        assert_eq!(written, before);
        let read: StoredSession = serde_json::from_str(&before).expect("parses");
        assert_eq!(read.cookies["__Host-refresh_token"].expose_secret(), SET);
    }

    /// A Windows CNG key is stored by its name, which is not a secret, with no scalar; a
    /// document of either shape reads back to the same entry.
    #[test]
    fn a_hardware_key_is_stored_by_handle() {
        let mut stored = StoredSession::default();
        stored.record(ORIGIN, &[SET]);
        stored.dpop = Some(StoredKey {
            kind: "windows-tpm".to_owned(),
            secret: None,
            handle: Some("app-dpop-1".to_owned()),
        });
        let written = serde_json::to_string(&stored).expect("serialises");
        assert!(written.contains(r#""dpop":{"kind":"windows-tpm","handle":"app-dpop-1"}"#));
        let read: StoredSession = serde_json::from_str(&written).expect("parses");
        let key = read.dpop.expect("the key");
        assert_eq!(
            (key.kind.as_str(), key.handle.as_deref()),
            ("windows-tpm", Some("app-dpop-1"))
        );
        assert!(key.secret.is_none());
    }
}
