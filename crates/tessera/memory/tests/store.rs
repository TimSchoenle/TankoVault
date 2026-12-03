//! What the in-memory store promises beyond the shared cases.

use std::time::Duration;
use tessera_core::Store as _;
use tessera_memory::MemoryStore;

/// The bug this pins: `tessera-core`'s test store copied the data at `begin` and wrote it back
/// at `commit`, so two transactions open at once each committed their own copy and the later one
/// silently undid the earlier one's writes. A supported store must run them one after the other.
#[tokio::test]
async fn a_second_transaction_waits_for_the_first_and_sees_its_writes() {
    let store = MemoryStore::new();
    let mut first = store.begin().await.expect("begin");
    store.bump_epoch(&mut first, "reader-1");

    let waiting = {
        let store = store.clone();
        tokio::spawn(async move {
            let mut second = store.begin().await.expect("begin");
            let epoch = store.bump_epoch(&mut second, "reader-1");
            store.commit(second).await.expect("commit");
            epoch
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !waiting.is_finished(),
        "the second transaction ran beside the first"
    );
    store.commit(first).await.expect("commit");
    assert_eq!(waiting.await.expect("join"), 3, "both bumps count");
}

/// The review caught it: the change source and the replay guard read through the lock a
/// transaction holds for its whole life, so a transaction held across slow host I/O stalled
/// every confirmation past the lag and degraded the cache, and queued every proof claim.
#[tokio::test]
async fn reads_and_claims_do_not_wait_for_an_open_transaction() {
    use tessera_core::dpop::ReplayGuard as _;
    use tessera_feed::ChangeSource as _;

    let store = MemoryStore::new();
    let _open = store.begin().await.expect("begin");
    let source = tessera_memory::MemoryChangeSource::new(store.clone());
    let guard = tessera_memory::MemoryReplayGuard::new(store.clone());
    let reads = async {
        source
            .changes_since(time::OffsetDateTime::UNIX_EPOCH)
            .await
            .expect("read");
        guard
            .claim([1; 32], time::OffsetDateTime::now_utc())
            .await
            .expect("claim")
    };
    assert!(
        tokio::time::timeout(Duration::from_millis(200), reads)
            .await
            .expect("waited for the transaction")
    );
}

/// The review caught it: nothing in the app calls `prune`, so the replay guard kept every claim
/// for the life of the process. Expired claims now go as new ones arrive.
#[tokio::test]
async fn expired_claims_are_swept_without_prune() {
    use tessera_core::dpop::ReplayGuard as _;

    let store = MemoryStore::new();
    let guard = tessera_memory::MemoryReplayGuard::new(store);
    let lapsed = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
    for i in 0..5_000_u32 {
        let mut key = [0_u8; 32];
        key[..4].copy_from_slice(&i.to_le_bytes());
        assert!(guard.claim(key, lapsed).await.expect("claim"));
    }
    assert!(
        guard.prune(time::OffsetDateTime::now_utc()) < 2_048,
        "the expired claims were kept until prune"
    );
}

/// The security review caught it: the sweep ran whenever the map held 1,023 claims, and a
/// replayed proof does not grow the map, so replays at that size made every claim a full pass
/// over the map. The sweep now waits for the map to double past what the last one left.
#[tokio::test]
async fn replays_at_a_sweep_boundary_do_not_sweep_every_time() {
    use tessera_core::dpop::ReplayGuard as _;

    let guard = tessera_memory::MemoryReplayGuard::new(MemoryStore::new());
    let lapsed = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
    for i in 0..1_023_u32 {
        let mut key = [0_u8; 32];
        key[..4].copy_from_slice(&i.to_le_bytes());
        assert!(guard.claim(key, lapsed).await.expect("claim"));
    }
    // A sweep here would drop all 1,023 lapsed claims, and the replay would then be admitted.
    for _ in 0..3 {
        assert!(!guard.claim([0; 32], lapsed).await.expect("claim"));
    }
    assert_eq!(
        guard.prune(time::OffsetDateTime::now_utc()),
        1_023,
        "a replay swept the map"
    );
}
