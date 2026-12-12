//! The queries that pick recipients and targets leave out accounts being erased: the notifier's
//! watchers, the sync service's accounts, and the recommendation build's stale profiles.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use tankovault_db::repo::{recsys, sync, tracking};
use tankovault_domain::{AccountStatus, SeriesId, UserId};
use tankovault_test_support::TestDb;
use uuid::Uuid;

async fn freeze(db: &TestDb, user: UserId) {
    sqlx::query("UPDATE users SET status = 'erasing' WHERE id = $1")
        .bind(user.as_uuid())
        .execute(&db.pool)
        .await
        .expect("freeze");
}

async fn series(db: &TestDb) -> SeriesId {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO series (canonical_title, normalized_title) VALUES ('s', 's') RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .expect("series");
    SeriesId::from_uuid(id)
}

async fn watch(db: &TestDb, user: UserId, series: SeriesId) {
    sqlx::query("INSERT INTO watchlist_entries (user_id, series_id, notify) VALUES ($1, $2, true)")
        .bind(user.as_uuid())
        .bind(series.as_uuid())
        .execute(&db.pool)
        .await
        .expect("watch");
}

/// Pins the notifier announcing chapters to an account being erased, which writes rows the
/// erasure has to chase and mails an address it is about to forget.
#[tokio::test]
async fn the_notifier_skips_watchers_being_erased() {
    let db = TestDb::spawn().await;
    let s = series(&db).await;
    let leaving = db.seed_user("leaving", &[], AccountStatus::Active).await;
    let staying = db.seed_user("staying", &[], AccountStatus::Active).await;
    watch(&db, leaving, s).await;
    watch(&db, staying, s).await;
    freeze(&db, leaving).await;

    let watchers: Vec<UserId> =
        tracking::watchers_for_series(&db.pool, s, &db.restrictions().await)
            .await
            .expect("watchers")
            .into_iter()
            .map(|w| w.user_id)
            .collect();
    assert_eq!(watchers, vec![staying]);
}

/// Pins the sync service pushing to, or pulling from, the tracker of an account being erased.
#[tokio::test]
async fn the_sync_service_skips_accounts_being_erased() {
    let db = TestDb::spawn().await;
    let leaving = db.seed_user("leaving", &[], AccountStatus::Active).await;
    let staying = db.seed_user("staying", &[], AccountStatus::Active).await;
    for user in [leaving, staying] {
        sqlx::query(
            "INSERT INTO external_accounts (user_id, provider, access_token, auto_sync_enabled) \
             VALUES ($1, 'anilist', 'x', true)",
        )
        .bind(user.as_uuid())
        .execute(&db.pool)
        .await
        .expect("link");
    }
    freeze(&db, leaving).await;

    let due = sync::list_auto_sync_accounts(&db.pool, &db.restrictions().await)
        .await
        .expect("due");
    let due: Vec<_> = due.into_iter().map(|a| (a.user_id, a.provider)).collect();
    assert_eq!(due, vec![(staying, "anilist".to_owned())]);
    assert!(
        sync::get_account(&db.pool, leaving, "anilist")
            .await
            .expect("read")
            .is_none(),
        "an account being erased must read as unlinked"
    );
    assert!(
        sync::get_account(&db.pool, staying, "anilist")
            .await
            .expect("read")
            .is_some()
    );
}

/// Pins the recommendation build touching the profile of an account being erased.
#[tokio::test]
async fn the_recommendation_build_skips_profiles_being_erased() {
    let db = TestDb::spawn().await;
    let s = series(&db).await;
    let leaving = db.seed_user("leaving", &[], AccountStatus::Active).await;
    let staying = db.seed_user("staying", &[], AccountStatus::Active).await;
    for user in [leaving, staying] {
        watch(&db, user, s).await;
        sqlx::query("INSERT INTO user_taste_profile (user_id, stale) VALUES ($1, false)")
            .bind(user.as_uuid())
            .execute(&db.pool)
            .await
            .expect("profile");
    }
    freeze(&db, leaving).await;

    recsys::mark_profiles_stale_for_series(&db.pool, &[s])
        .await
        .expect("mark");
    let stale = |user: UserId| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT stale FROM user_taste_profile WHERE user_id = $1")
                .bind(user.as_uuid())
                .fetch_one(&pool)
                .await
                .expect("read")
        }
    };
    assert!(
        !stale(leaving).await,
        "the erasing account's profile was touched"
    );
    assert!(stale(staying).await);
}
