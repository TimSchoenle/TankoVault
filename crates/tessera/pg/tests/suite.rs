//! The behaviour every backend shares (`tessera-testkit`), against a real Postgres.

#![cfg(feature = "integration")]

mod support;

use sqlx::PgPool;
use tessera_core::EndReason;
use tessera_pg::{PgChangeSource, PgStore};
use tessera_testkit::{FeedFixture, Inspect};
use uuid::Uuid;

struct Inspector;

impl Inspect<PgStore> for Inspector {
    async fn live_tokens(&self, store: &PgStore, session: Uuid) -> usize {
        let live: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tessera.refresh_tokens WHERE session_id = $1 AND revoked_at IS NULL",
        )
        .bind(session)
        .fetch_one(store.pool())
        .await
        .expect("count live tokens");
        usize::try_from(live).expect("a count")
    }

    async fn end_reason(&self, store: &PgStore, session: Uuid) -> Option<EndReason> {
        let reason: Option<String> =
            sqlx::query_scalar("SELECT revoked_reason FROM tessera.sessions WHERE id = $1")
                .bind(session)
                .fetch_optional(store.pool())
                .await
                .expect("read the session")
                .flatten();
        reason.and_then(|r| EndReason::parse(&r))
    }
}

struct Fixture(PgPool);

impl FeedFixture for Fixture {
    type Store = PgStore;
    type Source = PgChangeSource;

    fn store(&self) -> PgStore {
        PgStore::new(self.0.clone())
    }

    fn source(&self) -> PgChangeSource {
        PgChangeSource::new(self.0.clone())
    }

    async fn bump(&self, subject: &str) -> i64 {
        sqlx::query_scalar("SELECT tessera.bump_epoch($1, 'admin_revoked')")
            .bind(subject)
            .fetch_one(&self.0)
            .await
            .expect("bump")
    }
}

mod sessions {
    tessera_testkit::session_suite!(
        async { tessera_pg::PgStore::new(crate::support::fresh_pool().await) },
        super::Inspector
    );
}

mod replay {
    tessera_testkit::replay_suite!(async {
        tessera_pg::PgReplayGuard::new(crate::support::fresh_pool().await)
    });
}

mod feed {
    tessera_testkit::feed_suite!(async { super::Fixture(crate::support::fresh_pool().await) });
}

#[tokio::test]
async fn pruning_drops_ended_sessions_and_keeps_live_ones() {
    let store = PgStore::new(support::fresh_pool().await);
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
    let store = PgStore::new(support::fresh_pool().await);
    let pruned = store.clone();
    tessera_testkit::sessions::pruning_keeps_a_rotated_token_so_its_replay_still_ends_the_session(
        store,
        Inspector,
        |before| async move { pruned.prune(before).await.expect("prune") },
    )
    .await;
}
