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
