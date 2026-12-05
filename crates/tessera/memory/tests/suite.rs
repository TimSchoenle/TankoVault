//! The shared backend behaviour, run against the in-memory store.

use tessera_core::EndReason;
use tessera_memory::{MemoryChangeSource, MemoryStore};
use tessera_testkit::{FeedFixture, Inspect};
use uuid::Uuid;

struct Inspector;

impl Inspect<MemoryStore> for Inspector {
    fn live_tokens(
        &self,
        store: &MemoryStore,
        session: Uuid,
    ) -> impl std::future::Future<Output = usize> + Send {
        std::future::ready(store.live_tokens(session))
    }

    fn end_reason(
        &self,
        store: &MemoryStore,
        session: Uuid,
    ) -> impl std::future::Future<Output = Option<EndReason>> + Send {
        std::future::ready(store.end_reason(session))
    }
}

struct Fixture(MemoryStore);

impl FeedFixture for Fixture {
    type Store = MemoryStore;
    type Source = MemoryChangeSource;

    fn store(&self) -> MemoryStore {
        self.0.clone()
    }

    fn source(&self) -> MemoryChangeSource {
        MemoryChangeSource::new(self.0.clone())
    }

    async fn bump(&self, subject: &str) -> i64 {
        use tessera_core::Store as _;
        let mut tx = self.0.begin().await.expect("begin");
        let epoch = self.0.bump_epoch(&mut tx, subject);
        self.0.commit(tx).await.expect("commit");
        epoch
    }
}

mod sessions {
    tessera_testkit::session_suite!(
        async { tessera_memory::MemoryStore::new() },
        super::Inspector
    );
}

mod replay {
    tessera_testkit::replay_suite!(async {
        tessera_memory::MemoryReplayGuard::new(tessera_memory::MemoryStore::new())
    });
}

mod feed {
    tessera_testkit::feed_suite!(async { super::Fixture(tessera_memory::MemoryStore::new()) });
}

#[tokio::test]
async fn pruning_drops_ended_sessions_and_keeps_live_ones() {
    let store = MemoryStore::new();
    let pruned = store.clone();
    tessera_testkit::sessions::pruning_drops_ended_sessions_and_keeps_live_ones(
        store,
        Inspector,
        |before| async move { pruned.prune(before).await },
    )
    .await;
}

#[tokio::test]
async fn pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session() {
    let store = MemoryStore::new();
    let pruned = store.clone();
    tessera_testkit::sessions::pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session(
        store,
        Inspector,
        |before| async move { pruned.prune(before).await },
    )
    .await;
}
