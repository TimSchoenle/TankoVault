//! The lock `bootstrap migrate` holds around every migrator (`crates/db/src/pool.rs`).

#![cfg(feature = "integration")]

use std::time::Duration;
use tankovault_test_support::TestDb;

/// A session waiting for the migration lock does not stall a `CREATE INDEX CONCURRENTLY`.
///
/// The bug this pins: every pod's initContainer ran `bootstrap migrate` at once, and the waiters
/// queued in sqlx's blocking `pg_advisory_lock`, each holding a snapshot. The holder's
/// `CREATE INDEX CONCURRENTLY` (tabula's `jobs_due_idx`, `processing_restrictions_changed_idx`)
/// waits for older snapshots, so Postgres reported a deadlock and aborted one side. When it
/// aborted the build, the invalid index stayed behind with its migration unapplied, and every
/// later run failed on "relation … already exists", leaving the release stuck in Init forever.
#[tokio::test]
async fn a_waiting_migrator_does_not_hold_up_a_concurrent_index_build() {
    let db = TestDb::spawn().await;
    db.execute("CREATE TABLE migration_lock_probe (id integer)")
        .await;

    let holder = tankovault_db::lock_migrations(&db.pool)
        .await
        .expect("take the migration lock");
    let waiter = tokio::spawn({
        let pool = db.pool.clone();
        async move { tankovault_db::lock_migrations(&pool).await }
    });
    // Long enough for the waiter to have found the lock taken at least once.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !waiter.is_finished(),
        "the lock is held; the waiter must still be waiting"
    );

    let build = tokio::time::timeout(
        Duration::from_secs(15),
        sqlx::raw_sql(
            "CREATE INDEX CONCURRENTLY migration_lock_probe_idx ON migration_lock_probe (id)",
        )
        .execute(&db.pool),
    )
    .await;
    assert!(
        build.is_ok(),
        "the index build waited on the session queued for the migration lock"
    );
    build.unwrap().expect("build the index");
    assert!(
        !waiter.is_finished(),
        "the waiter must not take a lock still held"
    );

    holder.release().await.expect("release the migration lock");
    let next = tokio::time::timeout(Duration::from_secs(10), waiter)
        .await
        .expect("the waiter takes the lock once it is released")
        .expect("the waiter task does not panic")
        .expect("take the migration lock");
    next.release().await.expect("release the migration lock");
}
