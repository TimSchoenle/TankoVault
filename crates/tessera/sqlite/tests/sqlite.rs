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
                    tessera_core::EndReason::Logout,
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
            tessera_core::EndReason::Logout,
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
