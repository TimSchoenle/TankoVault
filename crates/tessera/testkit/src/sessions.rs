//! The session flows, over any store: the cases `tessera-core` used to run over its private
//! in-memory store, now run by every backend.

use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use tessera_core::{
    AccessClaims, Admission, AuditEvent, Ed25519Signer, EndReason, Host, HostReason, Minted,
    Policy, Rotation, SessionError, Sessions, Standing, Store, Subject, TokenKeys, TokenProfile,
    Verified, generate_signing_key, verify,
};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// What the cases read back from a store `S` beyond the [`Store`] contract. Implemented by a
/// type local to each backend's tests.
pub trait Inspect<S>: Send + Sync {
    /// How many of `session`'s refresh tokens are live.
    fn live_tokens(&self, store: &S, session: Uuid) -> impl Future<Output = usize> + Send;

    /// Why `session` ended, if it has.
    fn end_reason(
        &self,
        store: &S,
        session: Uuid,
    ) -> impl Future<Output = Option<EndReason>> + Send;
}

/// The cases' subject: a reader named by its ref.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reader(pub String);

impl Subject for Reader {
    fn to_ref(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.0)
    }

    fn from_ref(subject_ref: &str) -> Option<Self> {
        Some(Self(subject_ref.to_owned()))
    }
}

/// The cases' host claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    /// The reader's name.
    pub name: String,
}

impl tessera_core::VersionedClaims for Claims {
    const VERSION: u16 = 1;
}

/// A host that admits everyone unless told to refuse, and records its audit trail.
#[derive(Default)]
pub struct TestHost {
    refused: Mutex<bool>,
    audit: Mutex<Vec<AuditEvent>>,
    ended_hooks: Mutex<u32>,
}

impl TestHost {
    /// Refuses every subject from now on.
    pub fn refuse(&self) {
        *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    /// How often [`Host::end_credentials`] ran.
    pub fn ended_hooks(&self) -> u32 {
        *self
            .ended_hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The audit trail so far.
    pub fn events(&self) -> Vec<AuditEvent> {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl<S: Store> Host<S> for TestHost {
    type Subject = Reader;
    type Claims = Claims;
    type Refusal = &'static str;

    fn load_claims(
        &self,
        _tx: &mut S::Tx,
        subject: &Reader,
    ) -> impl Future<Output = Result<Admission<Claims, &'static str>, S::Error>> + Send {
        let refused = *self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        std::future::ready(Ok(if refused {
            Admission::Refuse("suspended")
        } else {
            Admission::Admit(Claims {
                name: subject.0.clone(),
            })
        }))
    }

    fn audit(&self, event: AuditEvent) -> impl Future<Output = ()> + Send {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
        std::future::ready(())
    }

    fn end_credentials(
        &self,
        _tx: &mut S::Tx,
        _subject: &Reader,
    ) -> impl Future<Output = Result<(), S::Error>> + Send {
        *self
            .ended_hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
        std::future::ready(Ok(()))
    }
}

/// The policy every case runs under.
#[must_use]
pub fn policy() -> Policy {
    Policy {
        access_ttl: Duration::minutes(30),
        leeway: Duration::seconds(30),
        idle: Duration::days(30),
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 1_000,
    }
}

/// The cases' clock origin.
///
/// # Panics
/// Never: the timestamp is in range.
#[must_use]
pub fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
}

/// A second, freshly generated key set, for a key renewal.
///
/// # Panics
/// If a freshly generated key is refused, which would be a bug in `tessera-core`.
#[must_use]
pub fn renewed_keys() -> TokenKeys {
    let signer = Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("signer");
    TokenKeys::signing(
        TokenProfile {
            issuer: "https://reader.example".to_owned(),
            audience: "tessera-testkit".to_owned(),
        },
        Arc::new(signer),
        Rotation::default(),
    )
    .expect("keys")
}

/// The same signing key for the whole test binary, so a token minted by one case's session
/// system verifies in the same case.
///
/// # Panics
/// If a freshly generated key is refused, which would be a bug in `tessera-core`.
#[must_use]
pub fn keys() -> TokenKeys {
    static KEY: OnceLock<SecretSlice<u8>> = OnceLock::new();
    let der = KEY.get_or_init(generate_signing_key);
    let signer = Ed25519Signer::from_pkcs8_der(der).expect("signer");
    TokenKeys::signing(
        TokenProfile {
            issuer: "https://reader.example".to_owned(),
            audience: "tessera-testkit".to_owned(),
        },
        Arc::new(signer),
        Rotation::default(),
    )
    .expect("keys")
}

/// The session system the cases drive, over `store`.
pub fn sessions<S: Store>(store: S) -> Sessions<TestHost, S> {
    Sessions::new(TestHost::default(), store, keys(), policy())
}

/// The reader every case signs in.
#[must_use]
pub fn reader() -> Reader {
    Reader("reader-1".to_owned())
}

fn claims_of(minted: &Minted, now: OffsetDateTime) -> AccessClaims<Claims> {
    match verify::<Claims>(&keys(), minted.access.expose_secret(), Duration::ZERO, now) {
        Ok(Verified::Current(claims)) => claims,
        other => panic!("the minted token verifies as current: {other:?}"),
    }
}

/// Starting a session mints a token bound to it, carrying the host's claims.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_started_session_mints_a_bound_token_with_the_host_claims<S: Store, I: Inspect<S>>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), Some("jkt-a"), None, t0())
        .await
        .expect("start");
    let claims = claims_of(&minted, t0());
    assert_eq!(
        (claims.sub.as_str(), claims.sid, claims.uep),
        ("reader-1", minted.session, 1)
    );
    assert_eq!(claims.host.name, "reader-1");
    assert_eq!(claims.cnf.map(|c| c.jkt).as_deref(), Some("jkt-a"));
    assert!(matches!(
        sessions.host().events()[..],
        [AuditEvent::SessionStarted { .. }]
    ));
}

/// A rotated token presented again after the grace window is theft, and ends the session.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_refresh_rotates_and_the_old_token_replayed_later_is_reuse<
    S: Store,
    I: Inspect<S>,
>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let later = t0() + Duration::minutes(10);
    let second = sessions
        .refresh(&first.refresh, None, later)
        .await
        .expect("refresh");
    assert_eq!(second.session, first.session);

    let replay = later + Duration::minutes(5);
    assert!(matches!(
        sessions.refresh(&first.refresh, None, replay).await,
        Err(SessionError::ReuseDetected)
    ));
    // The session is over for both holders, the thief and the reader.
    assert!(matches!(
        sessions.refresh(&second.refresh, None, replay).await,
        Err(SessionError::SessionEnded)
    ));
    assert!(
        sessions
            .host()
            .events()
            .iter()
            .any(|e| matches!(e, AuditEvent::ReuseDetected { .. }))
    );
}

/// A client that never received its rotated token retries with the old one inside the grace
/// window and recovers to exactly one live token.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_raced_rotation_inside_the_grace_window_recovers_to_one_live_token<
    S: Store,
    I: Inspect<S>,
>(
    store: S,
    inspect: I,
) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let lost = sessions
        .refresh(&first.refresh, None, t0() + Duration::seconds(1))
        .await
        .expect("refresh");
    // The client never received `lost` and retries with the token it still holds.
    let retried = sessions
        .refresh(&first.refresh, None, t0() + Duration::seconds(5))
        .await
        .expect("recovered");
    assert_eq!(
        inspect.live_tokens(sessions.store(), first.session).await,
        1
    );
    // The successor the recovery revoked, delivered late, is refused without ending anything
    // inside the window: it mints nothing, and the session stays with the recovered token.
    assert!(matches!(
        sessions
            .refresh(&lost.refresh, None, t0() + Duration::seconds(6))
            .await,
        Err(SessionError::SessionEnded)
    ));
    assert!(
        sessions
            .list(&reader(), t0() + Duration::seconds(6))
            .await
            .expect("list")
            .iter()
            .any(|s| s.id == first.session)
    );
    assert_eq!(retried.session, first.session);
    // The same stale token presented once more inside the window is theft: its successor was
    // revoked by the recovery, so a thief cannot keep minting fresh tokens with it.
    assert!(matches!(
        sessions
            .refresh(&first.refresh, None, t0() + Duration::seconds(8))
            .await,
        Err(SessionError::ReuseDetected)
    ));
    assert!(
        sessions
            .host()
            .events()
            .iter()
            .any(|e| matches!(e, AuditEvent::RaceRecovered { .. }))
    );
}

/// The false theft alarm: after a sign-out (or an operator's revocation), the device still
/// holding the old cookie presented it and was reported as `token_reuse_detected`.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_refresh_after_logout_is_an_ended_session_not_theft<S: Store, I: Inspect<S>>(
    store: S,
    inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    sessions
        .logout(&minted.refresh, t0())
        .await
        .expect("logout");
    assert!(matches!(
        sessions
            .refresh(&minted.refresh, None, t0() + Duration::minutes(1))
            .await,
        Err(SessionError::SessionEnded)
    ));
    assert!(
        !sessions
            .host()
            .events()
            .iter()
            .any(|e| matches!(e, AuditEvent::ReuseDetected { .. }))
    );
    assert_eq!(
        inspect.end_reason(sessions.store(), minted.session).await,
        Some(EndReason::Logout)
    );
}

/// A stolen refresh cookie used without the session's key ends the session instead of
/// refreshing it.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_bound_session_refreshes_only_with_its_key<S: Store, I: Inspect<S>>(
    store: S,
    inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), Some("jkt-a"), None, t0())
        .await
        .expect("start");
    for wrong in [None, Some("jkt-thief")] {
        let fresh = sessions
            .start(&reader(), Some("jkt-a"), None, t0())
            .await
            .expect("start");
        assert!(matches!(
            sessions.refresh(&fresh.refresh, wrong, t0()).await,
            Err(SessionError::KeyMismatch)
        ));
        assert_eq!(
            inspect.end_reason(sessions.store(), fresh.session).await,
            Some(EndReason::DpopKeyMismatch)
        );
    }
    assert!(
        sessions
            .refresh(&minted.refresh, Some("jkt-a"), t0())
            .await
            .is_ok()
    );
}

/// A subject the host refuses can neither refresh nor start a session, and its session ends.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn a_refused_subject_cannot_refresh_and_its_session_ends<S: Store, I: Inspect<S>>(
    store: S,
    inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    sessions.host().refuse();
    assert!(matches!(
        sessions.refresh(&minted.refresh, None, t0()).await,
        Err(SessionError::Refused("suspended"))
    ));
    assert_eq!(
        inspect.end_reason(sessions.store(), minted.session).await,
        Some(EndReason::Refused)
    );
    assert!(matches!(
        sessions.start(&reader(), None, None, t0()).await,
        Err(SessionError::Refused("suspended"))
    ));
}

/// Ending every session bumps the epoch, so the next token carries the new one.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn ending_every_session_moves_the_epoch_for_the_next_token<S: Store, I: Inspect<S>>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let ended = sessions
        .end_all(&mut tx, &reader(), host_end("password_reset"), t0())
        .await
        .expect("end all");
    store.commit(tx).await.expect("commit");
    assert_eq!(ended.count(), 1);
    sessions.finish(ended).await;
    assert!(matches!(
        sessions.refresh(&minted.refresh, None, t0()).await,
        Err(SessionError::SessionEnded)
    ));
    let next = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    assert_eq!(claims_of(&next, t0()).uep, 2);
}

/// The idle and absolute limits bound both the refresh and the cookie's lifetime.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn lifetimes_bind_the_refresh_and_the_cookie<S: Store, I: Inspect<S>>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    assert_eq!(minted.refresh_max_age, Duration::days(30));

    let near_the_end = t0() + Duration::days(75);
    let mut current = minted;
    let mut at = t0();
    while at < near_the_end {
        at += Duration::days(20);
        current = sessions
            .refresh(&current.refresh, None, at)
            .await
            .expect("refresh");
    }
    assert_eq!(
        current.refresh_max_age,
        t0() + Duration::days(90) - at,
        "capped by the absolute limit"
    );
    assert!(matches!(
        sessions
            .refresh(&current.refresh, None, t0() + Duration::days(90))
            .await,
        Err(SessionError::AbsoluteExpired)
    ));

    let idle = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    assert!(matches!(
        sessions
            .refresh(&idle.refresh, None, t0() + Duration::days(31))
            .await,
        Err(SessionError::Expired | SessionError::IdleExpired)
    ));
}

/// The list shows live sessions newest first, and a session is ended only by its owner.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn the_session_list_shows_live_sessions_newest_first_and_ending_one_by_id<
    S: Store,
    I: Inspect<S>,
>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let second = sessions
        .start(&reader(), None, None, t0() + Duration::minutes(1))
        .await
        .expect("start");
    let listed = sessions.list(&reader(), t0()).await.expect("list");
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        [second.session, first.session]
    );

    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let other = Reader("someone-else".to_owned());
    let foreign = sessions
        .end_session(
            &mut tx,
            &other,
            first.session,
            host_end("user_revoked"),
            t0(),
        )
        .await
        .expect("end");
    assert_eq!(foreign.count(), 0, "a session is ended only by its owner");
    let own = sessions
        .end_session(
            &mut tx,
            &reader(),
            first.session,
            host_end("user_revoked"),
            t0(),
        )
        .await
        .expect("end");
    assert_eq!(own.sessions(), [first.session]);
    store.commit(tx).await.expect("commit");
    sessions.finish(foreign).await;
    sessions.finish(own).await;
    let listed = sessions.list(&reader(), t0()).await.expect("list");
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        [second.session]
    );
}

/// An unknown refresh token and a malformed subject are refused; logout is idempotent.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn an_unknown_token_and_an_invalid_subject_are_refused<S: Store, I: Inspect<S>>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    assert!(matches!(
        sessions
            .refresh(&SecretString::from("nope"), None, t0())
            .await,
        Err(SessionError::NoSession)
    ));
    assert!(matches!(
        sessions
            .start(&Reader(" padded".to_owned()), None, None, t0())
            .await,
        Err(SessionError::InvalidSubject)
    ));
    sessions
        .logout(&SecretString::from("nope"), t0())
        .await
        .expect("logout is idempotent");
}

/// The `Store` contract: a transaction dropped without committing must roll back. A store that
/// wrote through would let a failed host step half-end a reader's sessions.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn an_uncommitted_transaction_leaves_nothing_behind<S: Store, I: Inspect<S>>(
    store: S,
    inspect: I,
) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let _rolled_back = sessions
        .end_all(&mut tx, &reader(), host_end("admin_revoked"), t0())
        .await
        .expect("end all");
    drop(tx);
    assert_eq!(inspect.end_reason(store, minted.session).await, None);
    let refreshed = sessions
        .refresh(&minted.refresh, None, t0() + Duration::minutes(1))
        .await
        .expect("still live");
    assert_eq!(claims_of(&refreshed, t0() + Duration::minutes(1)).uep, 1);
}

/// A renewed key takes effect without a restart: tokens minted after `replace_keys` verify under
/// the new keys, and `keys()` hands the gate the same set.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn replaced_keys_sign_the_next_token<S: Store, I: Inspect<S>>(store: S, _inspect: I) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let renewed = renewed_keys();
    let renewed_kid = renewed.current().kid().to_owned();
    sessions.replace_keys(renewed);
    assert_eq!(sessions.keys().current().kid(), renewed_kid);
    let next = sessions
        .refresh(&first.refresh, None, t0() + Duration::minutes(1))
        .await
        .expect("refresh");
    assert!(matches!(
        verify::<serde_json::Value>(
            &sessions.keys(),
            next.access.expose_secret(),
            Duration::ZERO,
            t0() + Duration::minutes(1)
        ),
        Ok(Verified::Current(_))
    ));
}

/// Ending sessions in a host transaction runs the credential hook in that transaction, and owes
/// one audit per session to `finish`.
///
/// Sessions a host ended in its own transaction used to skip the host's hooks and audit unless
/// each call site repeated them by hand, and the copies drifted: some voided download tickets
/// but left step-up grants alive. Then `finish` skipped the hook when an `end_all` found no live
/// session, so a download ticket minted by an already-expired session survived the sign-out.
/// Then the hook ran in `finish`, after the commit, so a request dropped in between left the
/// tickets alive and a retry, finding nothing to end, never ran it again.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn ending_sessions_in_a_host_transaction_owes_one_hook_and_an_audit_per_session<
    S: Store,
    I: Inspect<S>,
>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let second = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let ended = sessions
        .end_all(&mut tx, &reader(), host_end("password_changed"), t0())
        .await
        .expect("end all");
    assert_eq!(
        sessions.host().ended_hooks(),
        1,
        "the hook runs in the transaction that ends the sessions"
    );
    store.commit(tx).await.expect("commit");
    let mut reported = ended.sessions().to_vec();
    reported.sort_unstable();
    let mut expected = vec![first.session, second.session];
    expected.sort_unstable();
    assert_eq!(reported, expected);
    assert!(
        sessions
            .host()
            .events()
            .iter()
            .all(|event| !matches!(event, AuditEvent::SessionEnded { .. })),
        "nothing is audited before finish"
    );

    sessions.finish(ended).await;
    assert_eq!(sessions.host().ended_hooks(), 1, "finish runs no hook");
    let mut audited: Vec<Uuid> = sessions
        .host()
        .events()
        .into_iter()
        .filter_map(|event| match event {
            AuditEvent::SessionEnded {
                session, reason, ..
            } if reason == host_end("password_changed") => Some(session),
            _ => None,
        })
        .collect();
    audited.sort_unstable();
    assert_eq!(audited, expected);

    let mut tx = store.begin().await.expect("begin");
    let nothing = sessions
        .end_all(&mut tx, &reader(), host_end("password_changed"), t0())
        .await
        .expect("end all");
    store.commit(tx).await.expect("commit");
    assert_eq!(nothing.count(), 0);
    sessions.finish(nothing).await;
    assert_eq!(
        sessions.host().ended_hooks(),
        2,
        "an end_all with nothing left still runs the hook"
    );

    let mut tx = store.begin().await.expect("begin");
    let unknown = sessions
        .end_session(
            &mut tx,
            &reader(),
            first.session,
            host_end("user_revoked"),
            t0(),
        )
        .await
        .expect("end session");
    store.commit(tx).await.expect("commit");
    sessions.finish(unknown).await;
    assert_eq!(
        sessions.host().ended_hooks(),
        2,
        "ending one session that has already ended runs no hook"
    );
}

/// A session whose refresh token has expired is no longer listed, though its row is still live;
/// its listed expiry is that token's.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn an_idle_session_is_not_listed<S: Store, I: Inspect<S>>(store: S, _inspect: I) {
    let sessions = sessions(store);
    let minted = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let idle = policy().idle;
    let listed = sessions
        .list(&reader(), t0() + idle - Duration::seconds(1))
        .await
        .expect("list");
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        [minted.session]
    );
    assert_eq!(listed[0].renewable_until, t0() + idle);
    assert_eq!(
        sessions.list(&reader(), t0() + idle).await.expect("list"),
        [] as [tessera_core::SessionInfo; 0]
    );
}

/// `confirm` settles a token as the cache would.
///
/// Current while its session lives and its epoch holds, stale once the subject moves on, ended
/// once its session does, and ended for a session that is someone else's, unknown, or past its
/// absolute limit.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn confirm_settles_a_token_as_the_cache_would<S: Store, I: Inspect<S>>(
    store: S,
    _inspect: I,
) {
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let epoch = claims_of(&first, t0()).uep;
    let confirm = |subject: Reader, session: Uuid, epoch: i64, now: OffsetDateTime| {
        let sessions = &sessions;
        async move {
            let store = sessions.store();
            let mut tx = store.begin().await.expect("begin");
            let standing = sessions
                .confirm(&mut tx, &subject, session, epoch, now)
                .await
                .expect("confirm");
            store.commit(tx).await.expect("commit");
            standing
        }
    };
    assert_eq!(
        confirm(reader(), first.session, epoch, t0()).await,
        Standing::Current
    );
    assert_eq!(
        confirm(
            Reader("someone-else".to_owned()),
            first.session,
            epoch,
            t0()
        )
        .await,
        Standing::SessionEnded,
        "a session confirms only for its owner"
    );
    assert_eq!(
        confirm(reader(), Uuid::now_v7(), epoch, t0()).await,
        Standing::SessionEnded
    );
    assert_eq!(
        confirm(reader(), first.session, epoch, t0() + policy().absolute).await,
        Standing::SessionEnded,
        "a session past its absolute limit has ended"
    );

    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let ended = sessions
        .end_all(&mut tx, &reader(), host_end("password_changed"), t0())
        .await
        .expect("end all");
    store.commit(tx).await.expect("commit");
    sessions.finish(ended).await;
    assert_eq!(
        confirm(reader(), first.session, epoch, t0()).await,
        Standing::SessionEnded
    );

    let second = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let current = claims_of(&second, t0()).uep;
    assert!(current > epoch, "ending every session moves the epoch");
    assert_eq!(
        confirm(reader(), second.session, epoch, t0()).await,
        Standing::Stale,
        "a token minted before the move is stale"
    );
    assert_eq!(
        confirm(reader(), second.session, current, t0()).await,
        Standing::Current
    );
}

/// An end reason the host names, as a host's own enum would convert into.
fn host_end(token: &'static str) -> EndReason {
    HostReason::from_static(token).into()
}

/// A backend's prune deletes an ended session and its tokens, and keeps a live one refreshing.
///
/// `prune` deletes what ended before the time it is given, answering (sessions, tokens) deleted;
/// it must act on the same data as `store`.
///
/// Not part of [`crate::session_suite!`]: pruning is each backend's own method, not a `Store`
/// operation.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn pruning_drops_ended_sessions_and_keeps_live_ones<S, I, P, F>(
    store: S,
    inspect: I,
    prune: P,
) where
    S: Store,
    I: Inspect<S>,
    P: FnOnce(OffsetDateTime) -> F,
    F: Future<Output = (u64, u64)>,
{
    let sessions = sessions(store);
    let ended = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let live = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    sessions.logout(&ended.refresh, t0()).await.expect("logout");

    let (pruned, _tokens) = prune(t0() + Duration::minutes(1)).await;
    assert_eq!(pruned, 1, "only the ended session goes");
    assert_eq!(
        inspect.end_reason(sessions.store(), ended.session).await,
        None,
        "the ended session is gone"
    );
    assert!(
        sessions
            .refresh(&ended.refresh, None, t0() + Duration::minutes(2))
            .await
            .is_err()
    );
    sessions
        .refresh(&live.refresh, None, t0() + Duration::minutes(2))
        .await
        .expect("the live session still refreshes");
}

/// A prune keeps a live session's rotated refresh token, so replaying it still ends the session.
///
/// The bug this pins: prune deleted refresh tokens by `revoked_at`, so a token rotated more than
/// the history ago was gone; its replay found no row and was refused, but the session it was
/// stolen from lived on, with no `ReuseDetected` audit.
///
/// # Panics
/// When the backend breaks the contract.
pub async fn pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session<S, I, P, F>(
    store: S,
    _inspect: I,
    prune: P,
) where
    S: Store,
    I: Inspect<S>,
    P: FnOnce(OffsetDateTime) -> F,
    F: Future<Output = (u64, u64)>,
{
    let sessions = sessions(store);
    let first = sessions
        .start(&reader(), None, None, t0())
        .await
        .expect("start");
    let second = sessions
        .refresh(&first.refresh, None, t0() + Duration::minutes(1))
        .await
        .expect("refresh");

    let swept = t0() + Duration::hours(2);
    let (pruned, tokens) = prune(swept).await;
    assert_eq!((pruned, tokens), (0, 0), "nothing of a live session goes");

    let replay = swept + Duration::minutes(1);
    assert!(matches!(
        sessions.refresh(&first.refresh, None, replay).await,
        Err(SessionError::ReuseDetected)
    ));
    assert!(matches!(
        sessions.refresh(&second.refresh, None, replay).await,
        Err(SessionError::SessionEnded)
    ));
    assert!(
        sessions
            .host()
            .events()
            .iter()
            .any(|e| matches!(e, AuditEvent::ReuseDetected { .. }))
    );
}
