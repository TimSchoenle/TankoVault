//! What the SQLite store promises beyond the shared cases.

#![cfg(feature = "integration")]

mod support;

use std::time::Duration;
use tessera_core::Store as _;
use tessera_sqlite::SqliteStore;

async fn epoch(store: &SqliteStore, subject: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT epoch FROM tessera_subject_epochs WHERE subject = $1")
        .bind(subject)
        .fetch_optional(store.pool())
        .await
        .expect("read the epoch")
}

/// A bump from another connection waits for a transaction that has locked the subject, so a
/// token minted under it is current or stale the moment the bump commits.
#[tokio::test]
async fn a_bump_waits_for_a_transaction_holding_the_subject_lock() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let mut holder = store.begin().await.expect("begin");
    assert_eq!(
        store
            .lock_subject(&mut holder, "reader-1")
            .await
            .expect("lock"),
        1
    );

    let bump = {
        let store = store.clone();
        tokio::spawn(async move {
            let mut tx = store.begin().await.expect("begin");
            let epoch = store.bump_epoch(&mut tx, "reader-1").await.expect("bump");
            store.commit(tx).await.expect("commit");
            epoch
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !bump.is_finished(),
        "the bump ran beside the transaction holding the lock"
    );
    store.commit(holder).await.expect("commit");
    assert_eq!(bump.await.expect("join"), 2);
}

/// Why every transaction begins `IMMEDIATE`: a refresh reads the token before it writes. Begun
/// deferred, two refreshes both read, the first commits its write, and the second's write then
/// fails at once with `SQLITE_BUSY_SNAPSHOT` (no busy timeout applies to it): a raced refresh
/// errors instead of waiting its turn. Begun `IMMEDIATE`, the second waits at `BEGIN`.
#[tokio::test]
async fn transactions_that_read_before_they_write_wait_their_turn_instead_of_failing() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let sessions = tessera_testkit::sessions::sessions(store.clone());
    let now = tessera_testkit::sessions::t0();
    let reader = tessera_testkit::sessions::reader();
    let first = sessions
        .start(&reader, None, None, now)
        .await
        .expect("start");
    let second = sessions
        .start(&reader, None, None, now)
        .await
        .expect("start");

    let mut holder = store.begin().await.expect("begin");
    assert!(
        store
            .session(&mut holder, first.session)
            .await
            .expect("read")
            .is_some()
    );
    let other = {
        let store = store.clone();
        tokio::spawn(async move {
            let mut tx = store.begin().await?;
            store.session(&mut tx, second.session).await?;
            store
                .end_session(
                    &mut tx,
                    second.session,
                    &tessera_core::EndReason::Logout,
                    now,
                )
                .await?;
            store.commit(tx).await
        })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !other.is_finished(),
        "the second transaction did not wait for the first"
    );
    store
        .end_session(
            &mut holder,
            first.session,
            &tessera_core::EndReason::Logout,
            now,
        )
        .await
        .expect("the first transaction's write");
    store.commit(holder).await.expect("commit");
    other
        .await
        .expect("join")
        .expect("the second transaction, after waiting");
}

/// The host's contract, from its own trigger: inserting into `tessera_epoch_bumps` bumps the
/// subject in the host's transaction, from 1 to 2 for a subject never seen.
#[tokio::test]
async fn a_host_trigger_bumps_the_epoch_through_the_view() {
    let store = SqliteStore::new(support::fresh_pool().await);
    for statement in [
        "CREATE TABLE users (id TEXT PRIMARY KEY, role TEXT NOT NULL)",
        "CREATE TRIGGER users_role_changed AFTER UPDATE OF role ON users \
         BEGIN INSERT INTO tessera_epoch_bumps (subject) VALUES (NEW.id); END",
        "INSERT INTO users (id, role) VALUES ('reader-1', 'reader')",
    ] {
        sqlx::query(statement)
            .execute(store.pool())
            .await
            .expect(statement);
    }
    assert_eq!(epoch(&store, "reader-1").await, None);
    for expected in [2, 3] {
        sqlx::query("UPDATE users SET role = role || '+' WHERE id = 'reader-1'")
            .execute(store.pool())
            .await
            .expect("change the role");
        assert_eq!(epoch(&store, "reader-1").await, Some(expected));
    }
}

/// A forgotten subject loses its sessions, and its epoch becomes unreachable.
#[tokio::test]
async fn a_forgotten_subject_loses_its_sessions_and_every_token() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let sessions = tessera_testkit::sessions::sessions(store.clone());
    let now = tessera_testkit::sessions::t0();
    let minted = sessions
        .start(&tessera_testkit::sessions::reader(), None, None, now)
        .await
        .expect("start");
    let mut tx = store.begin().await.expect("begin");
    store
        .forget_subject(&mut tx, "reader-1")
        .await
        .expect("forget");
    store.commit(tx).await.expect("commit");
    assert_eq!(epoch(&store, "reader-1").await, Some(i64::MAX));
    assert!(matches!(
        sessions.refresh(&minted.refresh, None, now).await,
        Err(tessera_core::SessionError::NoSession)
    ));
}

/// The review caught it: the poller's cursor ran on the database's clock while an ended session
/// was stamped with the caller's `now`, so an end written with a clock behind the database's
/// fell behind the cursor and reached no follower until the next full re-read. The feed now
/// follows a stamp the database writes.
#[tokio::test]
async fn an_end_stamped_by_a_slow_clock_still_reaches_the_follower() {
    use std::sync::Arc;
    use tessera_core::{Health, RevocationCache, Verdict};
    use tessera_feed::{FeedConfig, run_feed};
    use time::OffsetDateTime;

    let pool = support::fresh_pool().await;
    let store = SqliteStore::new(pool.clone());
    let policy = tessera_testkit::sessions::policy();
    let cache = Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc()));
    let cancel = tokio_util::sync::CancellationToken::new();
    tokio::spawn(run_feed(
        tessera_sqlite::SqliteChangeSource::new(pool, Duration::from_millis(100)).expect("source"),
        Arc::clone(&cache),
        policy,
        // Hints only: a re-read an hour away cannot be what delivers it.
        FeedConfig {
            heartbeat: Duration::from_millis(100),
            poll: Duration::from_secs(3600),
            reconnect_delay: Duration::from_millis(100),
        },
        cancel.clone(),
    ));
    let sessions = tessera_testkit::sessions::sessions(store);
    let slow = OffsetDateTime::now_utc() - time::Duration::minutes(10);
    let minted = sessions
        .start(&tessera_testkit::sessions::reader(), None, None, slow)
        .await
        .expect("start");
    for _ in 0..100 {
        if cache.health() == Health::Healthy {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    sessions
        .logout(&minted.refresh, slow)
        .await
        .expect("logout");
    let mut seen = false;
    for _ in 0..150 {
        if cache.verdict("reader-1", minted.session, 1, OffsetDateTime::now_utc())
            == Verdict::SessionEnded
        {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cancel.cancel();
    assert!(seen, "the end never reached the follower");
}

/// The review caught it: the poller slept inside `recv`, which the feed drops whenever its
/// heartbeat fires first, so with a poll slower than the heartbeat no read ever finished and the
/// cache went `Stalled` every lag, forever.
#[tokio::test]
async fn a_poll_slower_than_the_heartbeat_keeps_the_cache_healthy() {
    use std::sync::Arc;
    use tessera_core::{Health, RevocationCache};
    use tessera_feed::{FeedConfig, run_feed};
    use time::OffsetDateTime;

    let pool = support::fresh_pool().await;
    let mut policy = tessera_testkit::sessions::policy();
    policy.revocation_lag = time::Duration::seconds(1);
    let cache = Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc()));
    let cancel = tokio_util::sync::CancellationToken::new();
    tokio::spawn(run_feed(
        tessera_sqlite::SqliteChangeSource::new(pool, Duration::from_millis(300)).expect("source"),
        Arc::clone(&cache),
        policy,
        FeedConfig {
            heartbeat: Duration::from_millis(100),
            poll: Duration::from_secs(3600),
            // Long, so a degrade would still be visible when the cache is looked at.
            reconnect_delay: Duration::from_secs(3600),
        },
        cancel.clone(),
    ));
    tokio::time::sleep(Duration::from_millis(500)).await;
    for _ in 0..12 {
        assert_eq!(cache.health(), Health::Healthy, "the poller went silent");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    cancel.cancel();
}

#[tokio::test]
async fn a_zero_poll_interval_is_refused() {
    let pool = support::fresh_pool().await;
    assert!(tessera_sqlite::SqliteChangeSource::new(pool, Duration::ZERO).is_err());
}

/// A host trigger that bumps a subject the same transaction forgot used to overflow the epoch
/// (a REAL the `STRICT` table refuses), failing the host's statement. It now stays at the maximum.
#[tokio::test]
async fn bumping_a_forgotten_subject_keeps_it_at_the_maximum() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let mut tx = store.begin().await.expect("begin");
    store
        .forget_subject(&mut tx, "reader-1")
        .await
        .expect("forget");
    assert_eq!(
        store.bump_epoch(&mut tx, "reader-1").await.expect("bump"),
        i64::MAX
    );
    store.commit(tx).await.expect("commit");
}

/// The end-reason migration rebuilds `tessera_sessions`. Done with foreign keys on, dropping the
/// old table cascaded into `tessera_refresh_tokens` and signed every reader out, and the rename
/// pointed the tokens' reference at a table that no longer existed.
#[tokio::test]
async fn upgrading_to_host_end_reasons_keeps_every_session_and_refresh_token() {
    let path = std::env::temp_dir().join(format!(
        "tessera-upgrade-{}.db",
        uuid::Uuid::new_v4().simple()
    ));
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(tessera_sqlite::connect_options(path))
        .await
        .expect("open");
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(tessera_sqlite::HISTORY_TABLE);
    before.migrations = std::borrow::Cow::Owned(before.migrations[..1].to_vec());
    before.run(&pool).await.expect("migrate to 0001");

    let store = SqliteStore::new(pool.clone());
    let sessions = tessera_testkit::sessions::sessions(store.clone());
    let now = tessera_testkit::sessions::t0();
    let reader = tessera_testkit::sessions::reader();
    let live = sessions
        .start(&reader, None, None, now)
        .await
        .expect("start");
    let ended = sessions
        .start(&reader, None, None, now)
        .await
        .expect("start");
    let mut tx = store.begin().await.expect("begin");
    store
        .end_session(
            &mut tx,
            ended.session,
            &tessera_core::EndReason::Logout,
            now,
        )
        .await
        .expect("end");
    store.commit(tx).await.expect("commit");
    let count = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .expect("count")
        }
    };
    let tokens = count("SELECT count(*) FROM tessera_refresh_tokens").await;
    assert_eq!(tokens, 2);

    tessera_sqlite::migrate(&pool).await.expect("migrate");

    assert_eq!(count("SELECT count(*) FROM tessera_sessions").await, 2);
    assert_eq!(
        count("SELECT count(*) FROM tessera_refresh_tokens").await,
        tokens
    );
    assert_eq!(
        count("SELECT count(*) FROM pragma_foreign_key_check").await,
        0
    );
    let reference: String = sqlx::query_scalar(
        "SELECT \"table\" FROM pragma_foreign_key_list('tessera_refresh_tokens')",
    )
    .fetch_one(&pool)
    .await
    .expect("reference");
    assert_eq!(reference, "tessera_sessions");

    let host =
        tessera_core::EndReason::Host(tessera_core::HostReason::from_static("erased_by_operator"));
    let mut tx = store.begin().await.expect("begin");
    assert!(
        store
            .end_session(&mut tx, live.session, &host, now)
            .await
            .expect("end")
    );
    store.commit(tx).await.expect("commit");
    let stored: String =
        sqlx::query_scalar("SELECT revoked_reason FROM tessera_sessions WHERE id = $1")
            .bind(live.session)
            .fetch_one(&pool)
            .await
            .expect("reason");
    assert_eq!(tessera_core::EndReason::parse(&stored), Some(host));
    assert_eq!(
        count("SELECT count(*) FROM tessera_changes WHERE session IS NOT NULL").await,
        2,
        "the rebuilt table still announces its ends"
    );
}

/// `spawn_maintenance` sweeps at once: an expired proof claim goes, a live one stays.
#[tokio::test]
async fn maintenance_prunes_expired_proof_claims_and_keeps_live_ones() {
    use tessera_core::dpop::ReplayGuard as _;
    let pool = support::fresh_pool().await;
    let guard = tessera_sqlite::SqliteReplayGuard::new(pool.clone());
    let now = time::OffsetDateTime::now_utc();
    assert!(
        guard
            .claim([1; 32], now - time::Duration::minutes(1))
            .await
            .expect("claim")
    );
    assert!(
        guard
            .claim([2; 32], now + time::Duration::minutes(5))
            .await
            .expect("claim")
    );
    let source = tessera_sqlite::SqliteChangeSource::new(pool.clone(), Duration::from_millis(50))
        .expect("source");
    let cancel = tokio_util::sync::CancellationToken::new();
    tessera_sqlite::spawn_maintenance(
        pool.clone(),
        source,
        &tessera_testkit::sessions::policy(),
        time::Duration::days(30),
        cancel.clone(),
    );
    let remaining = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tessera_dpop_jti")
            .fetch_one(&pool)
            .await
            .expect("count")
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        while remaining().await != 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the expired claim is pruned");
    cancel.cancel();
    assert!(
        !guard
            .claim([2; 32], now + time::Duration::minutes(5))
            .await
            .expect("claim"),
        "the live claim is kept"
    );
}
/// A host trigger on `tessera_sessions` makes the end-reason upgrade fail, and the failure leaves
/// the host's pool usable.
///
/// The bugs this pins: the rebuild dropped a host's trigger on the table without a word, and a
/// failed run returned its connection to the pool with foreign keys off and the rebuild's
/// transaction still open.
#[tokio::test]
async fn upgrading_refuses_to_drop_a_host_trigger_and_pools_no_broken_connection() {
    let path = std::env::temp_dir().join(format!(
        "tessera-upgrade-{}.db",
        uuid::Uuid::new_v4().simple()
    ));
    // One connection, so a connection the migration handed back would be the next one used.
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(tessera_sqlite::connect_options(path))
        .await
        .expect("open");
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(tessera_sqlite::HISTORY_TABLE);
    before.migrations = std::borrow::Cow::Owned(before.migrations[..1].to_vec());
    before.run(&pool).await.expect("migrate to 0001");
    sqlx::query("CREATE TABLE host_audit (session BLOB)")
        .execute(&pool)
        .await
        .expect("host table");
    sqlx::query(
        "CREATE TRIGGER host_session_audit AFTER UPDATE ON tessera_sessions \
         BEGIN INSERT INTO host_audit VALUES (NEW.id); END",
    )
    .execute(&pool)
    .await
    .expect("host trigger");

    let refused = tessera_sqlite::migrate(&pool).await;
    assert!(
        refused.is_err(),
        "the upgrade must not drop the host's trigger"
    );

    let flag = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .expect("pragma")
        }
    };
    assert_eq!(flag("PRAGMA foreign_keys").await, 1);
    assert_eq!(flag("PRAGMA legacy_alter_table").await, 0);
    assert_eq!(
        flag("SELECT count(*) FROM sqlite_master WHERE name = 'host_session_audit'").await,
        1,
        "the rebuild was rolled back"
    );
}

/// A reason with a NUL byte is refused by the column, as `EndReason::parse` refuses it.
///
/// The bug this pins: `length` and `GLOB` stop at the first NUL, so `a\0BAD` passed the check and
/// stored a reason the library could not read back.
#[tokio::test]
async fn a_reason_with_a_nul_byte_is_refused() {
    let path =
        std::env::temp_dir().join(format!("tessera-nul-{}.db", uuid::Uuid::new_v4().simple()));
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(tessera_sqlite::connect_options(path))
        .await
        .expect("open");
    tessera_sqlite::migrate(&pool).await.expect("migrate");
    let store = SqliteStore::new(pool.clone());
    let sessions = tessera_testkit::sessions::sessions(store);
    let started = sessions
        .start(
            &tessera_testkit::sessions::reader(),
            None,
            None,
            tessera_testkit::sessions::t0(),
        )
        .await
        .expect("start");
    let end = |reason: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "UPDATE tessera_sessions SET revoked_at = 1, revoked_stamp = 1, \
                 revoked_reason = $1 WHERE id = $2",
            )
            .bind(reason)
            .bind(started.session)
            .execute(&pool)
            .await
        }
    };
    assert!(end("a\0BAD").await.is_err(), "a NUL byte is refused");
    end("a_bad")
        .await
        .expect("the same statement with a valid reason");
}
