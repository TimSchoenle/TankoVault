//! The shared backend behaviour, run against the in-memory store.

use tessera_core::EndReason;
use tessera_memory::{MemoryChangeSource, MemoryStore};
use tessera_testkit::{FeedFixture, Inspect};
use uuid::Uuid;

struct Inspector;

impl Inspect<MemoryStore> for Inspector {
    async fn live_tokens(&self, store: &MemoryStore, session: Uuid) -> usize {
        store.live_tokens(session).await
    }

    async fn end_reason(&self, store: &MemoryStore, session: Uuid) -> Option<EndReason> {
        store.end_reason(session).await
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
