//! The session flows over the in-memory store.

use super::memory::MemoryStore;
use super::*;
use crate::test_executor::block_on;
use crate::token::{Verified, verify};
use secrecy::ExposeSecret as _;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::{Mutex, PoisonError};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Reader(String);

impl Subject for Reader {
    fn to_ref(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.0)
    }

    fn from_ref(subject_ref: &str) -> Option<Self> {
        Some(Self(subject_ref.to_owned()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Claims {
    name: String,
}

#[derive(Default)]
struct TestHost {
    refused: Mutex<bool>,
    audit: Mutex<Vec<AuditEvent>>,
    ended: Mutex<u32>,
}

impl Host<MemoryStore> for TestHost {
    type Subject = Reader;
    type Claims = Claims;
    type Refusal = &'static str;

    fn load_claims(
        &self,
        _tx: &mut <MemoryStore as Store>::Tx,
        subject: &Reader,
    ) -> impl std::future::Future<
        Output = std::result::Result<
            Admission<Claims, &'static str>,
            <MemoryStore as Store>::Error,
        >,
    > + Send {
        let refused = *self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        std::future::ready(Ok(if refused {
            Admission::Refuse("suspended")
        } else {
            Admission::Admit(Claims {
                name: subject.0.clone(),
            })
        }))
    }

    fn audit(&self, event: AuditEvent) -> impl std::future::Future<Output = ()> + Send {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
        std::future::ready(())
    }

    fn sessions_ended(&self, _subject: &Reader) -> impl std::future::Future<Output = ()> + Send {
        *self.ended.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        std::future::ready(())
    }
}

impl TestHost {
    fn events(&self) -> Vec<AuditEvent> {
        self.audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn policy() -> Policy {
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

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
}

fn keys() -> TokenKeys {
    crate::token_keys::tests::keys_from_seed(9)
}

fn sessions() -> Sessions<TestHost, MemoryStore> {
    Sessions::new(
        TestHost::default(),
        MemoryStore::default(),
        keys(),
        policy(),
    )
}

fn reader() -> Reader {
    Reader("reader-1".to_owned())
}

fn claims_of(minted: &Minted, now: OffsetDateTime) -> crate::token::AccessClaims<Claims> {
    match verify::<Claims>(&keys(), minted.access.expose_secret(), Duration::ZERO, now) {
        Ok(Verified::Current(claims)) => claims,
        other => panic!("the minted token verifies as current: {other:?}"),
    }
}

#[test]
fn a_started_session_mints_a_bound_token_with_the_host_claims() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), Some("jkt-a"), None, t0())).expect("start");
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

#[test]
fn a_refresh_rotates_and_the_old_token_replayed_later_is_reuse() {
    let sessions = sessions();
    let first = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    let later = t0() + Duration::minutes(10);
    let second = block_on(sessions.refresh(&first.refresh, None, later)).expect("refresh");
    assert_eq!(second.session, first.session);

    let replay = later + Duration::minutes(5);
    assert!(matches!(
        block_on(sessions.refresh(&first.refresh, None, replay)),
        Err(SessionError::ReuseDetected)
    ));
    // The session is over for both holders, the thief and the reader.
    assert!(matches!(
        block_on(sessions.refresh(&second.refresh, None, replay)),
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

#[test]
fn a_raced_rotation_inside_the_grace_window_recovers_to_one_live_token() {
    let sessions = sessions();
    let first = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    let lost = block_on(sessions.refresh(&first.refresh, None, t0() + Duration::seconds(1)))
        .expect("refresh");
    // The client never received `lost` and retries with the token it still holds.
    let retried = block_on(sessions.refresh(&first.refresh, None, t0() + Duration::seconds(5)))
        .expect("recovered");
    let state = sessions.store().snapshot();
    let live: Vec<_> = state
        .tokens
        .iter()
        .filter(|t| t.revoked_at.is_none())
        .collect();
    assert_eq!(live.len(), 1);
    // The successor the recovery revoked, delivered late, is refused without ending anything
    // inside the window: it mints nothing, and the session stays with the recovered token.
    assert!(matches!(
        block_on(sessions.refresh(&lost.refresh, None, t0() + Duration::seconds(6))),
        Err(SessionError::SessionEnded)
    ));
    assert!(
        block_on(sessions.list(&reader(), t0() + Duration::seconds(6)))
            .expect("list")
            .iter()
            .any(|s| s.id == first.session)
    );
    assert_eq!(retried.session, first.session);
    // The same stale token presented once more inside the window is theft: its successor was
    // revoked by the recovery, so a thief cannot keep minting fresh tokens with it.
    assert!(matches!(
        block_on(sessions.refresh(&first.refresh, None, t0() + Duration::seconds(8))),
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
#[test]
fn a_refresh_after_logout_is_an_ended_session_not_theft() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    block_on(sessions.logout(&minted.refresh, t0())).expect("logout");
    assert!(matches!(
        block_on(sessions.refresh(&minted.refresh, None, t0() + Duration::minutes(1))),
        Err(SessionError::SessionEnded)
    ));
    assert!(
        !sessions
            .host()
            .events()
            .iter()
            .any(|e| matches!(e, AuditEvent::ReuseDetected { .. }))
    );
    let state = sessions.store().snapshot();
    assert_eq!(
        state.sessions[&minted.session].reason,
        Some(EndReason::Logout)
    );
}

/// A stolen refresh cookie used without the session's key ends the session instead of
/// refreshing it.
#[test]
fn a_bound_session_refreshes_only_with_its_key() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), Some("jkt-a"), None, t0())).expect("start");
    for wrong in [None, Some("jkt-thief")] {
        let fresh = block_on(sessions.start(&reader(), Some("jkt-a"), None, t0())).expect("start");
        assert!(matches!(
            block_on(sessions.refresh(&fresh.refresh, wrong, t0())),
            Err(SessionError::KeyMismatch)
        ));
        let state = sessions.store().snapshot();
        assert_eq!(
            state.sessions[&fresh.session].reason,
            Some(EndReason::DpopKeyMismatch)
        );
    }
    assert!(block_on(sessions.refresh(&minted.refresh, Some("jkt-a"), t0())).is_ok());
}

#[test]
fn a_refused_subject_cannot_refresh_and_its_session_ends() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    *sessions
        .host()
        .refused
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = true;
    assert!(matches!(
        block_on(sessions.refresh(&minted.refresh, None, t0())),
        Err(SessionError::Refused("suspended"))
    ));
    let state = sessions.store().snapshot();
    assert_eq!(
        state.sessions[&minted.session].reason,
        Some(EndReason::Refused)
    );
    assert!(matches!(
        block_on(sessions.start(&reader(), None, None, t0())),
        Err(SessionError::Refused("suspended"))
    ));
}

#[test]
fn ending_every_session_moves_the_epoch_for_the_next_token() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    let store = sessions.store();
    let mut tx = block_on(store.begin()).expect("begin");
    let ended = block_on(sessions.end_all(&mut tx, &reader(), EndReason::PasswordReset, t0()))
        .expect("end all");
    block_on(store.commit(tx)).expect("commit");
    assert_eq!(ended, 1);
    assert!(matches!(
        block_on(sessions.refresh(&minted.refresh, None, t0())),
        Err(SessionError::SessionEnded)
    ));
    let next = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    assert_eq!(claims_of(&next, t0()).uep, 2);
}

#[test]
fn lifetimes_bind_the_refresh_and_the_cookie() {
    let sessions = sessions();
    let minted = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    assert_eq!(minted.refresh_max_age, Duration::days(30));

    let near_the_end = t0() + Duration::days(75);
    let mut current = minted;
    let mut at = t0();
    while at < near_the_end {
        at += Duration::days(20);
        current = block_on(sessions.refresh(&current.refresh, None, at)).expect("refresh");
    }
    assert_eq!(
        current.refresh_max_age,
        t0() + Duration::days(90) - at,
        "capped by the absolute limit"
    );
    assert!(matches!(
        block_on(sessions.refresh(&current.refresh, None, t0() + Duration::days(90))),
        Err(SessionError::AbsoluteExpired)
    ));

    let idle = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    assert!(matches!(
        block_on(sessions.refresh(&idle.refresh, None, t0() + Duration::days(31))),
        Err(SessionError::Expired | SessionError::IdleExpired)
    ));
}

#[test]
fn the_session_list_shows_live_sessions_newest_first_and_ending_one_by_id() {
    let sessions = sessions();
    let first = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    let second = block_on(sessions.start(&reader(), None, None, t0() + Duration::minutes(1)))
        .expect("start");
    let listed = block_on(sessions.list(&reader(), t0())).expect("list");
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        [second.session, first.session]
    );

    let store = sessions.store();
    let mut tx = block_on(store.begin()).expect("begin");
    let other = Reader("someone-else".to_owned());
    assert!(
        !block_on(sessions.end_session(
            &mut tx,
            &other,
            first.session,
            EndReason::UserRevoked,
            t0()
        ))
        .expect("end"),
        "a session is ended only by its owner"
    );
    assert!(
        block_on(sessions.end_session(
            &mut tx,
            &reader(),
            first.session,
            EndReason::UserRevoked,
            t0()
        ))
        .expect("end")
    );
    block_on(store.commit(tx)).expect("commit");
    let listed = block_on(sessions.list(&reader(), t0())).expect("list");
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        [second.session]
    );
}

#[test]
fn an_unknown_token_and_an_invalid_subject_are_refused() {
    let sessions = sessions();
    assert!(matches!(
        block_on(sessions.refresh(&SecretString::from("nope"), None, t0())),
        Err(SessionError::NoSession)
    ));
    assert!(matches!(
        block_on(sessions.start(&Reader(" padded".to_owned()), None, None, t0())),
        Err(SessionError::InvalidSubject)
    ));
    block_on(sessions.logout(&SecretString::from("nope"), t0())).expect("logout is idempotent");
}

/// A renewed key takes effect without a restart: tokens minted after `replace_keys` verify under
/// the new keys, and `keys()` hands the gate the same set.
#[test]
fn replaced_keys_sign_the_next_token() {
    let sessions = sessions();
    let first = block_on(sessions.start(&reader(), None, None, t0())).expect("start");
    let renewed = crate::token_keys::tests::keys_from_seed(42);
    let renewed_kid = renewed.current().kid().to_owned();
    sessions.replace_keys(renewed);
    assert_eq!(sessions.keys().current().kid(), renewed_kid);
    let next = block_on(sessions.refresh(&first.refresh, None, t0() + Duration::minutes(1)))
        .expect("refresh");
    assert!(matches!(
        crate::verify::<serde_json::Value>(
            &sessions.keys(),
            next.access.expose_secret(),
            Duration::ZERO,
            t0() + Duration::minutes(1)
        ),
        Ok(crate::Verified::Current(_))
    ));
}
