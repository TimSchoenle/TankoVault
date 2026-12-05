//! The behaviour every backend shares (`tessera-testkit`), against SQLite.

#![cfg(feature = "integration")]

mod support;

use sqlx::SqlitePool;
use std::time::Duration;
use tessera_core::{EndReason, Store as _};
use tessera_sqlite::{SqliteChangeSource, SqliteStore};
use tessera_testkit::{FeedFixture, Inspect};
use uuid::Uuid;

/// Well under the testkit policy's five-second revocation lag.
const POLL: Duration = Duration::from_millis(100);

struct Inspector;

impl Inspect<SqliteStore> for Inspector {
    async fn live_tokens(&self, store: &SqliteStore, session: Uuid) -> usize {
        let live: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tessera_refresh_tokens WHERE session_id = $1 AND revoked_at IS NULL",
        )
        .bind(session)
        .fetch_one(store.pool())
        .await
        .expect("count live tokens");
        usize::try_from(live).expect("a count")
    }

    async fn end_reason(&self, store: &SqliteStore, session: Uuid) -> Option<EndReason> {
        let reason: Option<String> =
            sqlx::query_scalar("SELECT revoked_reason FROM tessera_sessions WHERE id = $1")
                .bind(session)
                .fetch_optional(store.pool())
                .await
                .expect("read the session")
                .flatten();
        reason.and_then(|r| EndReason::parse(&r))
    }
}

struct Fixture(SqlitePool);

impl FeedFixture for Fixture {
    type Store = SqliteStore;
    type Source = SqliteChangeSource;

    fn store(&self) -> SqliteStore {
        SqliteStore::new(self.0.clone())
    }

    fn source(&self) -> SqliteChangeSource {
        SqliteChangeSource::new(self.0.clone(), POLL).expect("source")
    }

    async fn bump(&self, subject: &str) -> i64 {
        let store = self.store();
        let mut tx = store.begin().await.expect("begin");
        let epoch = store.bump_epoch(&mut tx, subject).await.expect("bump");
        store.commit(tx).await.expect("commit");
        epoch
    }
}

mod sessions {
    tessera_testkit::session_suite!(
        async { tessera_sqlite::SqliteStore::new(crate::support::fresh_pool().await) },
        super::Inspector
    );
}

mod replay {
    tessera_testkit::replay_suite!(async {
        tessera_sqlite::SqliteReplayGuard::new(crate::support::fresh_pool().await)
    });
}

mod feed {
    tessera_testkit::feed_suite!(async { super::Fixture(crate::support::fresh_pool().await) });
}

#[tokio::test]
async fn pruning_drops_ended_sessions_and_keeps_live_ones() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let pruned = store.clone();
    tessera_testkit::sessions::pruning_drops_ended_sessions_and_keeps_live_ones(
        store,
        Inspector,
        |before| async move { pruned.prune(before).await.expect("prune") },
    )
    .await;
}

#[tokio::test]
async fn pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session() {
    let store = SqliteStore::new(support::fresh_pool().await);
    let pruned = store.clone();
    tessera_testkit::sessions::pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session(
        store,
        Inspector,
        |before| async move { pruned.prune(before).await.expect("prune") },
    )
    .await;
}
