//! The session flows, the epoch contract and the change feed against a real Postgres.
#![cfg(feature = "integration")]

mod support;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration as StdDuration;
use tessera_core::dpop::ReplayGuard as _;
use tessera_core::{
    Admission, AuditEvent, Ed25519Signer, EndReason, Health, Host, HostReason, Policy,
    RevocationCache, Rotation, SessionError, Sessions, Store, Subject, TokenKeys, TokenProfile,
    Verdict, generate_signing_key,
};
use tessera_pg::{FeedConfig, PgReplayGuard, PgStore, PgStoreError, run_feed};
use time::{Duration, OffsetDateTime};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    name: String,
}

impl tessera_core::VersionedClaims for Claims {
    const VERSION: u16 = 1;
}

struct ToyHost;

impl Host<PgStore> for ToyHost {
    type Subject = Reader;
    type Claims = Claims;
    type Refusal = ();

    fn load_claims(
        &self,
        _tx: &mut <PgStore as Store>::Tx,
        subject: &Reader,
    ) -> impl std::future::Future<Output = Result<Admission<Claims, ()>, PgStoreError>> + Send {
        std::future::ready(Ok(Admission::Admit(Claims {
            name: subject.0.clone(),
        })))
    }

    fn audit(&self, _event: AuditEvent) -> impl std::future::Future<Output = ()> + Send {
        std::future::ready(())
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
        cache_cap: 10_000,
    }
}

fn sessions(pool: &PgPool) -> Sessions<ToyHost, PgStore> {
    let keys = TokenKeys::signing(
        TokenProfile {
            issuer: "https://reader.example".to_owned(),
            audience: "tessera-test".to_owned(),
        },
        Arc::new(Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key")),
        Rotation::default(),
    )
    .expect("keys");
    Sessions::new(ToyHost, PgStore::new(pool.clone()), keys, policy())
}

fn reader() -> Reader {
    Reader(format!("reader-{}", Uuid::now_v7()))
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

async fn epoch(pool: &PgPool, subject: &str) -> i64 {
    sqlx::query_scalar("SELECT epoch FROM tessera.subject_epochs WHERE subject = $1")
        .bind(subject)
        .fetch_one(pool)
        .await
        .expect("epoch")
}

/// Waits until `check` holds, for up to five seconds.
async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..100 {
        if check() {
            return;
        }
        tokio::time::sleep(StdDuration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

fn feed(pool: &PgPool, cancel: &CancellationToken) -> Arc<RevocationCache> {
    let cache = Arc::new(RevocationCache::new(policy(), now()));
    let config = FeedConfig {
        heartbeat: StdDuration::from_millis(200),
        poll: StdDuration::from_secs(30),
        reconnect_delay: StdDuration::from_millis(100),
    };
    tokio::spawn(run_feed(
        pool.clone(),
        Arc::clone(&cache),
        policy(),
        config,
        cancel.clone(),
    ));
    cache
}

#[tokio::test]
async fn a_session_rotates_and_a_replayed_token_ends_it() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let subject = reader();
    let first = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let second = sessions
        .refresh(&first.refresh, None, now() + Duration::minutes(2))
        .await
        .expect("refresh");
    assert!(matches!(
        sessions
            .refresh(&first.refresh, None, now() + Duration::minutes(3))
            .await,
        Err(SessionError::ReuseDetected)
    ));
    assert!(matches!(
        sessions
            .refresh(&second.refresh, None, now() + Duration::minutes(3))
            .await,
        Err(SessionError::SessionEnded)
    ));
    let reason: Option<String> =
        sqlx::query_scalar("SELECT revoked_reason FROM tessera.sessions WHERE id = $1")
            .bind(first.session)
            .fetch_one(&pool)
            .await
            .expect("reason");
    assert_eq!(reason.as_deref(), Some("reuse_detected"));
}

/// The false theft alarm, against the real store: a token revoked by a logout is an ended
/// session, never reuse.
#[tokio::test]
async fn a_refresh_after_logout_is_an_ended_session() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let minted = sessions
        .start(&reader(), Some("jkt"), None, now())
        .await
        .expect("start");
    sessions
        .logout(&minted.refresh, now())
        .await
        .expect("logout");
    assert!(matches!(
        sessions.refresh(&minted.refresh, Some("jkt"), now()).await,
        Err(SessionError::SessionEnded)
    ));
}

/// The bypass the security review caught, against the real store: a raced rotation recovers
/// once; the same stale token again inside the window is reuse.
#[tokio::test]
async fn a_raced_rotation_recovers_once() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let first = sessions
        .start(&reader(), None, None, now())
        .await
        .expect("start");
    let at = now();
    sessions
        .refresh(&first.refresh, None, at)
        .await
        .expect("rotate");
    sessions
        .refresh(&first.refresh, None, at + Duration::seconds(2))
        .await
        .expect("recover");
    assert!(matches!(
        sessions
            .refresh(&first.refresh, None, at + Duration::seconds(4))
            .await,
        Err(SessionError::ReuseDetected)
    ));
}

#[tokio::test]
async fn ending_every_session_bumps_the_epoch_for_the_next_token() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let subject = reader();
    sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let store = sessions.store();
    let mut tx = store.begin().await.expect("begin");
    let ended = sessions
        .end_all(
            &mut tx,
            &subject,
            HostReason::from_static("password_reset").into(),
            now(),
        )
        .await
        .expect("end all");
    store.commit(tx).await.expect("commit");
    assert_eq!(ended.count(), 2);
    sessions.finish(ended).await;
    assert_eq!(epoch(&pool, &subject.0).await, 2);
    assert_eq!(
        sessions.list(&subject, now()).await.expect("list"),
        Vec::new()
    );
}

/// The ordering the whole cache rests on: a bump issued while a refresh holds the subject lock
/// waits for it, so the token that refresh mints is stale the moment the bump commits.
#[tokio::test]
async fn a_bump_waits_for_a_refresh_holding_the_subject_lock() {
    let pool = support::fresh_pool().await;
    let store = PgStore::new(pool.clone());
    let subject = reader().0;
    let mut holder = store.begin().await.expect("begin");
    assert_eq!(
        store
            .lock_subject(&mut holder, &subject)
            .await
            .expect("lock"),
        1
    );

    let bump = tokio::spawn({
        let pool = pool.clone();
        let subject = subject.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT tessera.bump_epoch($1, 'test')")
                .bind(subject)
                .fetch_one(&pool)
                .await
                .expect("bump")
        }
    });
    tokio::time::sleep(StdDuration::from_millis(300)).await;
    assert!(!bump.is_finished(), "the bump must wait for the lock");
    store.commit(holder).await.expect("commit");
    assert_eq!(bump.await.expect("join"), 2);
}

/// The host's contract: its own trigger calls `tessera.bump_epoch`, and every instance's cache
/// learns that tokens minted before are stale.
#[tokio::test]
async fn a_host_trigger_bump_reaches_every_instance() {
    let pool = support::fresh_pool().await;
    sqlx::raw_sql(
        "CREATE TABLE toy_users (id text PRIMARY KEY, role text NOT NULL); \
         CREATE FUNCTION toy_bump() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN PERFORM tessera.bump_epoch(NEW.id, 'role_changed'); RETURN NULL; END $$; \
         CREATE TRIGGER toy_role AFTER UPDATE OF role ON toy_users \
             FOR EACH ROW WHEN (OLD.role IS DISTINCT FROM NEW.role) EXECUTE FUNCTION toy_bump();",
    )
    .execute(&pool)
    .await
    .expect("toy schema");
    let cancel = CancellationToken::new();
    let (a, b) = (feed(&pool, &cancel), feed(&pool, &cancel));
    eventually("both caches to load", || {
        a.health() == Health::Healthy && b.health() == Health::Healthy
    })
    .await;

    let subject = reader();
    let sessions = sessions(&pool);
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    sqlx::query("INSERT INTO toy_users (id, role) VALUES ($1, 'reader')")
        .bind(&subject.0)
        .execute(&pool)
        .await
        .expect("insert");
    sqlx::query("UPDATE toy_users SET role = 'admin' WHERE id = $1")
        .bind(&subject.0)
        .execute(&pool)
        .await
        .expect("update");
    eventually("the bump to reach both instances", || {
        [&a, &b]
            .iter()
            .all(|cache| cache.verdict(&subject.0, minted.session, 1, now()) == Verdict::Stale)
    })
    .await;
    cancel.cancel();
}

#[tokio::test]
async fn an_ended_session_reaches_every_instance() {
    let pool = support::fresh_pool().await;
    let cancel = CancellationToken::new();
    let (a, b) = (feed(&pool, &cancel), feed(&pool, &cancel));
    eventually("both caches to load", || {
        a.health() == Health::Healthy && b.health() == Health::Healthy
    })
    .await;
    let sessions = sessions(&pool);
    let subject = reader();
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    sessions
        .logout(&minted.refresh, now())
        .await
        .expect("logout");
    eventually("the sign-out to reach both instances", || {
        [&a, &b].iter().all(|cache| {
            cache.verdict(&subject.0, minted.session, 1, now()) == Verdict::SessionEnded
        })
    })
    .await;
    cancel.cancel();
}

/// When the listener's connection dies the cache stops vouching, and after reconnecting it has
/// what changed meanwhile.
/// The review caught it: `PgListener::try_recv` dropped during its reconnect lost the
/// notification buffer, and the feed drops `recv` whenever a timer fires first. The listener now
/// runs in a task of its own; here `recv` is dropped over and over across a killed connection,
/// and a hint sent afterwards still arrives. The loss window itself cannot be forced from here.
#[tokio::test]
async fn a_subscription_dropped_mid_reconnect_still_delivers() {
    use tessera_feed::{ChangeSource as _, Message, Subscription as _};
    let pool = support::fresh_pool().await;
    let source = tessera_pg::PgChangeSource::new(pool.clone());
    let mut subscription = source.subscribe().await.expect("subscribes");
    let killed: Vec<bool> = sqlx::query_scalar(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity          WHERE datname = current_database() AND query LIKE 'LISTEN%'",
    )
    .fetch_all(&pool)
    .await
    .expect("terminate");
    assert!(
        killed.contains(&true),
        "the listener's backend was terminated"
    );
    for _ in 0..50 {
        let _dropped = tokio::time::timeout(StdDuration::from_millis(1), subscription.recv()).await;
    }
    source.heartbeat().await.expect("heartbeat");
    let heard = tokio::time::timeout(StdDuration::from_secs(10), async {
        loop {
            match subscription.recv().await.expect("receives") {
                Some(Message::Heard) => return,
                Some(Message::Hint(_)) | None => {}
            }
        }
    })
    .await;
    assert!(heard.is_ok(), "the heartbeat after the reconnect arrived");
}

#[tokio::test]
async fn a_killed_listener_degrades_the_cache_and_the_reload_catches_up() {
    let pool = support::fresh_pool().await;
    let cancel = CancellationToken::new();
    let cache = feed(&pool, &cancel);
    eventually("the cache to load", || cache.health() == Health::Healthy).await;

    let sessions = sessions(&pool);
    let subject = reader();
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let killed: Vec<bool> = sqlx::query_scalar(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = current_database() AND query LIKE 'LISTEN%'",
    )
    .fetch_all(&pool)
    .await
    .expect("terminate");
    assert!(!killed.is_empty(), "the listener's backend was found");
    sessions
        .logout(&minted.refresh, now())
        .await
        .expect("logout");

    eventually("the reload to see the sign-out", || {
        cache.health() == Health::Healthy
            && cache.verdict(&subject.0, minted.session, 1, now()) == Verdict::SessionEnded
    })
    .await;
    cancel.cancel();
}

#[tokio::test]
async fn a_forgotten_subject_loses_its_sessions_and_every_token() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let subject = reader();
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    sqlx::query("SELECT tessera.forget_subject($1)")
        .bind(&subject.0)
        .execute(&pool)
        .await
        .expect("forget");
    assert_eq!(epoch(&pool, &subject.0).await, i64::MAX);
    assert!(matches!(
        sessions.refresh(&minted.refresh, None, now()).await,
        Err(SessionError::NoSession)
    ));
}

/// The review caught it: `forget_subject` deleted the subject's sessions before locking its epoch
/// row, the reverse of every other path. Against a transaction that holds the epoch lock and then
/// ends a session, each waited on the other's lock and Postgres aborted one as a deadlock.
#[tokio::test]
async fn forgetting_a_subject_waits_for_a_session_ending_under_the_lock() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let store = PgStore::new(pool.clone());
    let subject = reader();
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let mut holder = store.begin().await.expect("begin");
    store
        .lock_subject(&mut holder, &subject.0)
        .await
        .expect("lock");

    let forget = tokio::spawn({
        let pool = pool.clone();
        let subject = subject.0.clone();
        async move {
            sqlx::query("SELECT tessera.forget_subject($1)")
                .bind(subject)
                .execute(&pool)
                .await
        }
    });
    // Only once Postgres reports the forget blocked is the deadlock's ordering actually set up.
    let mut blocked = false;
    for _ in 0..100 {
        blocked = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity              WHERE query LIKE '%forget_subject%' AND cardinality(pg_blocking_pids(pid)) > 0)",
        )
        .fetch_one(&pool)
        .await
        .expect("blocked");
        if blocked {
            break;
        }
        tokio::time::sleep(StdDuration::from_millis(50)).await;
    }
    assert!(blocked, "forgetting must wait for the lock");
    store
        .end_session(&mut holder, minted.session, &EndReason::Logout, now())
        .await
        .expect("end the session under the lock");
    store.commit(holder).await.expect("commit");
    let forgotten = tokio::time::timeout(StdDuration::from_secs(10), forget)
        .await
        .expect("forgetting finishes")
        .expect("join");
    assert!(forgotten.is_ok(), "no deadlock: {forgotten:?}");
    assert_eq!(epoch(&pool, &subject.0).await, i64::MAX);
}

/// The review caught it: the feed only noticed silence on a heartbeat tick, so with the tick
/// slower than the lag, notifications that stopped just after one left the cache reporting
/// itself healthy for the rest of the interval.
#[tokio::test]
async fn silence_between_heartbeats_degrades_the_cache_within_the_lag() {
    let pool = support::fresh_pool().await;
    let cancel = CancellationToken::new();
    let lagging = Policy {
        revocation_lag: Duration::seconds(1),
        ..policy()
    };
    let cache = Arc::new(RevocationCache::new(lagging, now()));
    let config = FeedConfig {
        heartbeat: StdDuration::from_secs(60),
        poll: StdDuration::from_secs(60),
        reconnect_delay: StdDuration::from_secs(60),
    };
    tokio::spawn(run_feed(
        pool.clone(),
        Arc::clone(&cache),
        lagging,
        config,
        cancel.clone(),
    ));
    eventually("the first load", || cache.health() == Health::Healthy).await;
    eventually("silence to degrade the cache", || {
        matches!(cache.health(), Health::Degraded { .. })
    })
    .await;
    cancel.cancel();
}

/// The review asked for both orders in which a raced pair of refresh responses can land. The
/// recovery's token arriving last keeps the session, past the grace window too. The revoked
/// token arriving last is refused quietly inside the window, leaving the session to the
/// recovery's token; outside it, it is a rotated-away token presented again, which is reuse.
#[tokio::test]
async fn a_raced_pair_of_responses_in_either_order() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let first = sessions
        .start(&reader(), None, None, now())
        .await
        .expect("start");
    let at = now();
    let rotated = sessions
        .refresh(&first.refresh, None, at)
        .await
        .expect("rotate");
    let recovered = sessions
        .refresh(&first.refresh, None, at + Duration::seconds(2))
        .await
        .expect("recover");

    assert!(matches!(
        sessions
            .refresh(&rotated.refresh, None, at + Duration::seconds(4))
            .await,
        Err(SessionError::SessionEnded)
    ));
    let kept = sessions
        .refresh(&recovered.refresh, None, at + Duration::minutes(25))
        .await
        .expect("the recovery's token survives the late one and the grace window");
    assert!(matches!(
        sessions
            .refresh(&rotated.refresh, None, at + Duration::minutes(26))
            .await,
        Err(SessionError::ReuseDetected)
    ));
    assert!(matches!(
        sessions
            .refresh(&kept.refresh, None, at + Duration::minutes(27))
            .await,
        Err(SessionError::SessionEnded)
    ));
}

/// A host role with nothing but `EXECUTE` can bump: the function runs as its owner.
#[tokio::test]
async fn a_role_with_only_execute_can_bump_an_epoch() {
    let pool = support::fresh_pool().await;
    let role = format!("tessera_host_{}", Uuid::now_v7().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE ROLE {role}; GRANT USAGE ON SCHEMA tessera TO {role}; \
         GRANT EXECUTE ON FUNCTION tessera.bump_epoch(text, text) TO {role};"
    )))
    .execute(&pool)
    .await
    .expect("role");
    let mut conn = pool.acquire().await.expect("connection");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("SET ROLE {role}")))
        .execute(&mut *conn)
        .await
        .expect("set role");
    let bumped: i64 = sqlx::query_scalar("SELECT tessera.bump_epoch('someone', 'test')")
        .fetch_one(&mut *conn)
        .await
        .expect("bump as the host role");
    assert_eq!(bumped, 2);
    sqlx::raw_sql("RESET ROLE")
        .execute(&mut *conn)
        .await
        .expect("reset");
}

/// The privilege gap the security review caught: functions are executable by `PUBLIC` unless
/// revoked, so any role able to connect could have ended every session of anyone.
#[tokio::test]
async fn a_role_without_a_grant_cannot_call_the_definer_functions() {
    let pool = support::fresh_pool().await;
    let role = format!("tessera_stranger_{}", Uuid::now_v7().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE ROLE {role}; GRANT USAGE ON SCHEMA tessera TO {role};"
    )))
    .execute(&pool)
    .await
    .expect("role");
    let mut conn = pool.acquire().await.expect("connection");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("SET ROLE {role}")))
        .execute(&mut *conn)
        .await
        .expect("set role");
    for call in [
        "SELECT tessera.forget_subject('someone')",
        "SELECT tessera.bump_epoch('someone', 'forged')",
    ] {
        let refused = sqlx::query(call).execute(&mut *conn).await;
        assert!(refused.is_err(), "{call} must be refused");
    }
    sqlx::raw_sql("RESET ROLE")
        .execute(&mut *conn)
        .await
        .expect("reset");
}

/// `pg_notify` needs no privilege: a forged notification must change no cache.
#[tokio::test]
async fn a_forged_notification_changes_nothing() {
    let pool = support::fresh_pool().await;
    let cancel = CancellationToken::new();
    let cache = feed(&pool, &cancel);
    eventually("the cache to load", || cache.health() == Health::Healthy).await;
    let sessions = sessions(&pool);
    let subject = reader();
    let minted = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let forged_session = format!(
        r#"{{"k":"session","id":"{}","t":{}}}"#,
        minted.session,
        now().unix_timestamp()
    );
    let forged_epoch = format!(
        r#"{{"k":"epoch","s":"{}","e":9000,"t":{}}}"#,
        subject.0,
        now().unix_timestamp()
    );
    for payload in [forged_session, forged_epoch] {
        sqlx::query("SELECT pg_notify('tessera_auth', $1)")
            .bind(payload)
            .execute(&pool)
            .await
            .expect("notify");
    }
    tokio::time::sleep(StdDuration::from_millis(500)).await;
    assert_eq!(
        cache.verdict(&subject.0, minted.session, 1, now()),
        Verdict::Current
    );
    cancel.cancel();
}

/// The review caught it: `tokio::time::interval` panics on a zero period, and both feed
/// durations are public fields.
#[tokio::test]
async fn a_zero_feed_interval_is_refused_instead_of_panicking() {
    let pool = support::fresh_pool().await;
    for (heartbeat, poll) in [
        (StdDuration::ZERO, StdDuration::from_secs(30)),
        (StdDuration::from_secs(2), StdDuration::ZERO),
    ] {
        let config = FeedConfig {
            heartbeat,
            poll,
            reconnect_delay: StdDuration::from_millis(100),
        };
        let cache = Arc::new(RevocationCache::new(policy(), now()));
        let refused = run_feed(
            pool.clone(),
            cache,
            policy(),
            config,
            CancellationToken::new(),
        )
        .await;
        assert!(matches!(
            refused,
            Err(tessera_pg::FeedError::ZeroInterval(_))
        ));
    }
}

#[tokio::test]
async fn a_proof_is_claimed_once_across_instances_and_pruned_after_expiry() {
    let pool = support::fresh_pool().await;
    let (a, b) = (
        PgReplayGuard::new(pool.clone()),
        PgReplayGuard::new(pool.clone()),
    );
    let key = tessera_core::dpop::replay_key("jkt", "jti-1");
    let expires = now() + Duration::minutes(4);
    assert!(a.claim(key, expires).await.expect("claim"));
    assert!(
        !b.claim(key, expires).await.expect("claim"),
        "another instance sees the claim"
    );
    assert_eq!(a.prune(now()).await.expect("prune"), 0);
    assert_eq!(a.prune(expires + Duration::SECOND).await.expect("prune"), 1);
}

/// Pruning deletes ended and expired sessions and dead tokens, and leaves a live session able to
/// refresh.
///
/// The bug this pins: nothing ever deleted an ended session or a rotated token, so both tables
/// grew without bound and kept every reader's sign-in history forever.
#[tokio::test]
async fn pruning_removes_what_has_ended_and_keeps_what_lives() {
    let pool = support::fresh_pool().await;
    let sessions = sessions(&pool);
    let subject = reader();
    let ended = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    let live = sessions
        .start(&subject, None, None, now())
        .await
        .expect("start");
    sessions
        .logout(&ended.refresh, now())
        .await
        .expect("logout");
    let live = sessions
        .refresh(&live.refresh, None, now())
        .await
        .expect("rotate");

    let store = PgStore::new(pool.clone());
    let (pruned_sessions, pruned_tokens) = store
        .prune(OffsetDateTime::now_utc() + Duration::seconds(1))
        .await
        .expect("prune");
    assert_eq!(
        pruned_sessions, 1,
        "the ended session goes, its token with it"
    );
    assert_eq!(
        pruned_tokens, 0,
        "the live session's rotated token stays: its replay is reuse"
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM tessera.sessions")
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(left, 1);
    let tokens: i64 = sqlx::query_scalar("SELECT count(*) FROM tessera.refresh_tokens")
        .fetch_one(&pool)
        .await
        .expect("count");
    assert_eq!(tokens, 2, "the live session's rotated and current tokens");
    sessions
        .refresh(&live.refresh, None, now())
        .await
        .expect("the live session still refreshes");
}

/// `spawn_maintenance` sweeps at once: an expired proof claim goes, a live one stays.
#[tokio::test]
async fn maintenance_prunes_expired_proof_claims_and_keeps_live_ones() {
    let pool = support::fresh_pool().await;
    let guard = PgReplayGuard::new(pool.clone());
    let at = OffsetDateTime::now_utc();
    assert!(
        guard
            .claim([1; 32], at - Duration::minutes(1))
            .await
            .expect("claim")
    );
    assert!(
        guard
            .claim([2; 32], at + Duration::minutes(5))
            .await
            .expect("claim")
    );
    let cancel = CancellationToken::new();
    tessera_pg::spawn_maintenance(pool.clone(), &policy(), Duration::days(30), cancel.clone());
    let mut remaining = 2;
    for _ in 0..100 {
        remaining = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tessera.dpop_jti")
            .fetch_one(&pool)
            .await
            .expect("count");
        if remaining == 1 {
            break;
        }
        tokio::time::sleep(StdDuration::from_millis(50)).await;
    }
    cancel.cancel();
    assert_eq!(remaining, 1, "the expired claim is pruned");
    assert!(
        !guard
            .claim([2; 32], at + Duration::minutes(5))
            .await
            .expect("claim"),
        "the live claim is kept"
    );
}
