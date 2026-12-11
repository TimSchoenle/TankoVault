//! Restriction of processing and objection (GDPR Art. 18 and 21): the operator's resolution,
//! the lift the subject is told about first, and every processing site that joins the record.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use serde_json::json;
use tabula_core::RestrictionStore as _;
use tabula_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_db::repo::gdpr::{self, RequestKind, RequestStatus};
use tankovault_db::repo::privacy::restrictions::{self, LiftOutcome, Resolution, ResolveOutcome};
use tankovault_db::repo::privacy::sections::{self, EraseSettings};
use tankovault_db::repo::{recsys, sync, tracking};
use tankovault_domain::{
    NotificationKind, ProcessingPurpose, ProviderId, SeriesId, UserId, WatchStatus,
};
use tankovault_test_support::{TestDb, seed};
use time::OffsetDateTime;

fn store(db: &TestDb) -> PgJobStore {
    PgJobStore::new(db.pool.clone(), PgStoreConfig::default())
}

/// A fresh operator per resolution, so one test can resolve several requests.
async fn operator(db: &TestDb) -> UserId {
    let name = format!("operator-{}", uuid::Uuid::new_v4().simple());
    seed::user(db, &name).create().await
}

/// A request of `kind` filed by `user`, resolved with `purposes`.
async fn resolve(
    db: &TestDb,
    user: UserId,
    kind: RequestKind,
    purposes: &[ProcessingPurpose],
) -> ResolveOutcome {
    let request = gdpr::create(&db.pool, user, kind, None)
        .await
        .expect("file request");
    let operator = operator(db).await;
    restrictions::resolve_with_restrictions(
        &store(db),
        &Resolution {
            request: request.id,
            operator,
            note: Some("done"),
            purposes,
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("resolve")
}

async fn request_status(db: &TestDb, user: UserId) -> RequestStatus {
    gdpr::list_for_user(&db.pool, user)
        .await
        .expect("requests")
        .first()
        .expect("one request")
        .status
}

async fn watch(db: &TestDb, user: UserId, series: SeriesId) {
    tracking::watchlist_set_status(&db.pool, user, series, WatchStatus::Reading)
        .await
        .expect("watch");
}

async fn a_series(db: &TestDb, provider: ProviderId, title: &str) -> SeriesId {
    seed::series(db, provider, title).create().await
}

/// Affinity, profile and shelf rows for `user`, as a rebuild would leave them.
async fn derive(db: &TestDb, user: UserId, series: SeriesId) {
    let now = OffsetDateTime::now_utc();
    recsys::replace_affinity(&db.pool, user, &[series], &[0.5], &[1.0], &[now])
        .await
        .expect("affinity");
    let built = recsys::write_profile(&db.pool, user, &[], &[], &[], &[], &[series], None)
        .await
        .expect("profile");
    recsys::write_shelf(&db.pool, user, &json!({"items": []}), built)
        .await
        .expect("shelf");
}

async fn derived_rows(db: &TestDb, user: UserId) -> i64 {
    sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM user_series_affinity WHERE user_id = $1) \
              + (SELECT count(*) FROM user_taste_profile WHERE user_id = $1) \
              + (SELECT count(*) FROM user_recommendations WHERE user_id = $1)",
    )
    .bind(user.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("count derived rows")
}

/// Pins Art. 21 against Art. 18(2): an objection to profiling deletes the recommendation data
/// derived from the subject's reading, which can be regenerated, while a restriction of the same
/// purpose keeps it and only stops its use.
#[tokio::test]
async fn an_objection_deletes_derived_data_and_a_restriction_keeps_it() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "restrict-derived").create().await;
    let series = a_series(&db, provider, "Read").await;
    let objecting = seed::user(&db, "objecting").create().await;
    let restricting = seed::user(&db, "restricting").create().await;
    for user in [objecting, restricting] {
        derive(&db, user, series).await;
        assert_eq!(derived_rows(&db, user).await, 3);
    }

    let objected = resolve(
        &db,
        objecting,
        RequestKind::Objection,
        &[ProcessingPurpose::RecsysProfiling],
    )
    .await;
    assert!(matches!(objected, ResolveOutcome::Resolved(ref ids) if ids.len() == 1));
    assert_eq!(
        derived_rows(&db, objecting).await,
        0,
        "the objection kept derived data"
    );

    let restricted = resolve(
        &db,
        restricting,
        RequestKind::Restriction,
        &[ProcessingPurpose::RecsysProfiling],
    )
    .await;
    assert!(matches!(restricted, ResolveOutcome::Resolved(_)));
    assert_eq!(
        derived_rows(&db, restricting).await,
        3,
        "the restriction deleted data"
    );
    for user in [objecting, restricting] {
        assert!(
            restrictions::is_restricted(&db.pool, user, ProcessingPurpose::RecsysProfiling)
                .await
                .expect("read")
        );
        assert_eq!(request_status(&db, user).await, RequestStatus::Completed);
    }
}

/// Pins the atomic resolution: when recording a restriction fails, the request must stay open
/// and no restriction may be in force, or the subject would be told "done" for processing that
/// never stopped. The fault is a trigger that refuses one purpose, the second of two.
#[tokio::test]
async fn the_resolution_and_its_restrictions_commit_together_or_not_at_all() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "atomic").create().await;
    db.execute(
        "CREATE FUNCTION refuse_push() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.purpose = 'notify.push' THEN RAISE EXCEPTION 'injected fault'; END IF; \
         RETURN NEW; END $$",
    )
    .await;
    db.execute(
        "CREATE TRIGGER refuse_push BEFORE INSERT ON tabula.processing_restrictions \
         FOR EACH ROW EXECUTE FUNCTION refuse_push()",
    )
    .await;
    let request = gdpr::create(&db.pool, user, RequestKind::Restriction, None)
        .await
        .expect("file");
    let operator = operator(&db).await;
    let failed = restrictions::resolve_with_restrictions(
        &store(&db),
        &Resolution {
            request: request.id,
            operator,
            note: None,
            purposes: &[
                ProcessingPurpose::NotifyInApp,
                ProcessingPurpose::NotifyPush,
            ],
        },
        OffsetDateTime::now_utc(),
    )
    .await;
    assert!(failed.is_err(), "the injected fault did not fire");
    assert_eq!(request_status(&db, user).await, RequestStatus::Pending);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM tabula.processing_restrictions")
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(rows, 0, "a restriction outlived the failed resolution");
}

/// Pins Art. 18(3): the subject's notification is written when the lift is announced, while
/// the restriction is still in force, and the lift takes effect only once it is due.
#[tokio::test]
async fn the_lift_notification_is_written_before_the_lift_takes_effect() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "lifted").create().await;
    let ResolveOutcome::Resolved(ids) = resolve(
        &db,
        user,
        RequestKind::Restriction,
        &[ProcessingPurpose::NotifyPush],
    )
    .await
    else {
        panic!("not resolved");
    };
    let due = OffsetDateTime::now_utc() + time::Duration::days(14);
    let store = store(&db);
    let LiftOutcome::Scheduled(scheduled) = restrictions::schedule_lift(
        &store,
        ids[0],
        "accuracy confirmed",
        due,
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("schedule") else {
        panic!("not scheduled");
    };
    assert_eq!(
        scheduled.lift_due_at.map(OffsetDateTime::unix_timestamp),
        Some(due.unix_timestamp())
    );

    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = $2 \
           AND payload->>'reason' = 'accuracy confirmed'",
    )
    .bind(user.as_uuid())
    .bind(NotificationKind::PrivacyRestrictionLift.as_str())
    .fetch_one(&db.pool)
    .await
    .expect("count notifications");
    assert_eq!(told, 1, "the subject was not told");
    assert!(
        restrictions::is_restricted(&db.pool, user, ProcessingPurpose::NotifyPush)
            .await
            .expect("read"),
        "the restriction stopped before the lift was due"
    );
    // A second announcement neither tells the subject twice nor moves the date.
    assert_eq!(
        restrictions::schedule_lift(&store, ids[0], "again", due, OffsetDateTime::now_utc())
            .await
            .expect("schedule"),
        LiftOutcome::NotFound
    );

    assert_eq!(
        store
            .lift_due(due - time::Duration::hours(1), 100)
            .await
            .expect("early")
            .len(),
        0
    );
    assert_eq!(store.lift_due(due, 100).await.expect("due").len(), 1);
    assert!(
        !restrictions::is_restricted(&db.pool, user, ProcessingPurpose::NotifyPush)
            .await
            .expect("read")
    );
}

/// Pins the notifier's two purposes as independent: the fan-out reads each from the restriction
/// copy, and restricting one must not flag the other, nor another reader.
#[tokio::test]
async fn the_notifier_reads_each_purpose_independently() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "restrict-notify").create().await;
    let series = a_series(&db, provider, "Watched").await;
    let in_app = seed::user(&db, "in-app").create().await;
    let push = seed::user(&db, "push").create().await;
    let free = seed::user(&db, "free").create().await;
    for user in [in_app, push, free] {
        watch(&db, user, series).await;
    }
    resolve(
        &db,
        in_app,
        RequestKind::Restriction,
        &[ProcessingPurpose::NotifyInApp],
    )
    .await;
    resolve(
        &db,
        push,
        RequestKind::Objection,
        &[ProcessingPurpose::NotifyPush],
    )
    .await;

    let watchers = tracking::watchers_for_series(&db.pool, series, &db.restrictions().await)
        .await
        .expect("watchers");
    let flags = |user: UserId| {
        let w = watchers
            .iter()
            .find(|w| w.user_id == user)
            .expect("a watcher");
        (w.in_app_restricted, w.push_restricted)
    };
    assert_eq!(flags(in_app), (true, false));
    assert_eq!(flags(push), (false, true));
    assert_eq!(flags(free), (false, false));
}

/// Pins the sync service's two directions as independent: the scheduled sweep reads both from
/// the restriction copy, and an account with both restricted is not reconciled at all.
#[tokio::test]
async fn the_sync_sweep_reads_each_direction_independently() {
    let db = TestDb::spawn().await;
    let mut users = Vec::new();
    for name in ["push-only", "pull-only", "both", "free"] {
        let user = seed::user(&db, name).create().await;
        sqlx::query(
            "INSERT INTO external_accounts (user_id, provider, access_token, auto_sync_enabled) \
             VALUES ($1, 'anilist', '\\x00', true)",
        )
        .bind(user.as_uuid())
        .execute(&db.pool)
        .await
        .expect("link");
        users.push(user);
    }
    let [push_restricted, pull_restricted, both, free] = users[..] else {
        panic!("four users");
    };
    resolve(
        &db,
        push_restricted,
        RequestKind::Restriction,
        &[ProcessingPurpose::SyncAnilistPush],
    )
    .await;
    resolve(
        &db,
        pull_restricted,
        RequestKind::Restriction,
        &[ProcessingPurpose::SyncAnilistPull],
    )
    .await;
    resolve(
        &db,
        both,
        RequestKind::Objection,
        &[
            ProcessingPurpose::SyncAnilistPush,
            ProcessingPurpose::SyncAnilistPull,
        ],
    )
    .await;

    let due = sync::list_auto_sync_accounts(&db.pool, &db.restrictions().await)
        .await
        .expect("due");
    let of = |user: UserId| {
        due.iter()
            .find(|a| a.user_id == user)
            .map(|a| (a.push_restricted, a.pull_restricted))
    };
    assert_eq!(of(push_restricted), Some((true, false)));
    assert_eq!(of(pull_restricted), Some((false, true)));
    assert_eq!(of(both), None, "nothing may be done for it");
    assert_eq!(of(free), Some((false, false)));
}

/// Pins the recommendation build: a reader who restricted profiling is not counted among a
/// series' watchers in the popularity prior, so their list no longer shapes it.
#[tokio::test]
async fn a_restricted_reader_is_absent_from_the_recommendation_build() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "restrict-prior").create().await;
    let series = a_series(&db, provider, "Popular").await;
    let restricted = seed::user(&db, "restricted").create().await;
    let counted = seed::user(&db, "counted").create().await;
    for user in [restricted, counted] {
        watch(&db, user, series).await;
    }
    let watchers = |inputs: Vec<recsys::PriorInputs>| inputs[0].watchers;
    let unprofiled =
        || restrictions::restricted_users(&db.pool, ProcessingPurpose::RecsysProfiling);
    let before = unprofiled().await.expect("restricted users");
    assert_eq!(
        watchers(
            recsys::prior_inputs_for(&db.pool, &[series], &before)
                .await
                .expect("inputs")
        ),
        2
    );
    resolve(
        &db,
        restricted,
        RequestKind::Restriction,
        &[ProcessingPurpose::RecsysProfiling],
    )
    .await;
    let after = unprofiled().await.expect("restricted users");
    assert_eq!(after, vec![restricted]);
    assert_eq!(
        watchers(
            recsys::prior_inputs_for(&db.pool, &[series], &after)
                .await
                .expect("inputs")
        ),
        1
    );
}

/// Pins failing closed: a restriction copy that never caught up must refuse the batch sites,
/// not answer "unrestricted" from an empty set and notify or sync a restricted reader.
#[tokio::test]
async fn a_stale_restriction_copy_stops_the_batch_sites() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "restrict-stale").create().await;
    let series = a_series(&db, provider, "Watched").await;
    let reader = seed::user(&db, "stale-reader").create().await;
    watch(&db, reader, series).await;
    sqlx::query(
        "INSERT INTO external_accounts (user_id, provider, access_token, auto_sync_enabled) \
         VALUES ($1, 'anilist', '\\x00', true)",
    )
    .bind(reader.as_uuid())
    .execute(&db.pool)
    .await
    .expect("link");

    let never_refreshed = tankovault_db::Restrictions::new(db.pool.clone());
    assert!(matches!(
        tracking::watchers_for_series(&db.pool, series, &never_refreshed).await,
        Err(tankovault_db::DbError::Restrictions(_))
    ));
    assert!(matches!(
        sync::list_auto_sync_accounts(&db.pool, &never_refreshed).await,
        Err(tankovault_db::DbError::Restrictions(_))
    ));
}

/// The section exports the subject's restrictions and its eraser removes them.
#[tokio::test]
async fn the_restrictions_section_exports_and_erases_them() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "exported").create().await;
    resolve(
        &db,
        user,
        RequestKind::Objection,
        &[ProcessingPurpose::RecsysProfiling],
    )
    .await;
    let doc = tankovault_db::repo::privacy::export_user_data(&db.pool, user)
        .await
        .expect("export");
    let rows = doc["processing_restrictions"]
        .as_array()
        .expect("a processing_restrictions section");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["purpose"], "recsys.profiling");
    assert_eq!(rows[0]["basis"], "objection");

    let history = restrictions::history(&store(&db), user)
        .await
        .expect("history");
    assert_eq!(history.len(), 1);

    let eraser = sections::erasers(
        &db.pool,
        EraseSettings {
            batch_rows: std::num::NonZeroU64::MIN,
            lock_timeout: std::time::Duration::from_secs(2),
        },
    )
    .into_iter()
    .find(|e| e.name() == sections::PROCESSING_RESTRICTIONS)
    .expect("the section has an eraser");
    let subject = tabula_core::SubjectRef::new(user.as_uuid().to_string()).expect("subject");
    let cx = tabula_core::EraseContext::new(
        &subject,
        OffsetDateTime::now_utc(),
        tabula_core::JobId::new(),
        1,
        tokio_util::sync::CancellationToken::new(),
    );
    assert!(!eraser.verify_erased(&cx).await.expect("verify"));
    let batch = tabula_core::Partition {
        bounds: serde_json::Value::Null,
        cost: 1,
    };
    while eraser.erase(&cx, &batch).await.expect("erase") > 0 {}
    assert!(eraser.verify_erased(&cx).await.expect("verify"));
    let left = restrictions::history(&store(&db), user)
        .await
        .expect("history");
    assert_eq!(left.len(), 0);
}

/// Seeds a restriction that 0085 carried over and the import has not drained yet.
async fn carry_over(db: &TestDb, user: UserId, purpose: ProcessingPurpose) {
    sqlx::query(
        "INSERT INTO privacy_restriction_carryover (subject_ref, purpose, basis, since) \
         VALUES ($1, $2, 'restriction', now())",
    )
    .bind(user.as_uuid().to_string())
    .bind(purpose.as_str())
    .execute(&db.pool)
    .await
    .expect("carry over");
}

/// Pins the cut-over gap: between migration 0085 and the import, a restriction lives only in the
/// holding table, and every batch site must honour it as if tabula held it, or processing the
/// subject stopped resumes until someone runs the import.
#[tokio::test]
async fn a_carried_over_restriction_holds_at_every_batch_site() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "carryover").create().await;
    let series = a_series(&db, provider, "Carried").await;
    let held = seed::user(&db, "held").create().await;
    let free = seed::user(&db, "free").create().await;
    for user in [held, free] {
        watch(&db, user, series).await;
        sqlx::query(
            "INSERT INTO external_accounts (user_id, provider, access_token, auto_sync_enabled) \
             VALUES ($1, 'anilist', '\\x00', true)",
        )
        .bind(user.as_uuid())
        .execute(&db.pool)
        .await
        .expect("link");
    }
    for purpose in [
        ProcessingPurpose::NotifyPush,
        ProcessingPurpose::SyncAnilistPush,
        ProcessingPurpose::RecsysProfiling,
    ] {
        carry_over(&db, held, purpose).await;
    }

    assert!(
        restrictions::is_restricted(&db.pool, held, ProcessingPurpose::NotifyPush)
            .await
            .expect("is restricted")
    );
    let copy = db.restrictions().await;
    assert!(
        copy.is_restricted(held, ProcessingPurpose::NotifyPush)
            .expect("a fresh copy")
    );
    let watchers = tracking::watchers_for_series(&db.pool, series, &copy)
        .await
        .expect("watchers");
    let flags = |user: UserId| {
        let w = watchers
            .iter()
            .find(|w| w.user_id == user)
            .expect("a watcher");
        (w.in_app_restricted, w.push_restricted)
    };
    assert_eq!(flags(held), (false, true));
    assert_eq!(flags(free), (false, false));

    let due = sync::list_auto_sync_accounts(&db.pool, &copy)
        .await
        .expect("due");
    let of = |user: UserId| {
        due.iter()
            .find(|a| a.user_id == user)
            .map(|a| (a.push_restricted, a.pull_restricted))
    };
    assert_eq!(of(held), Some((true, false)));
    assert_eq!(of(free), Some((false, false)));

    let unprofiled = restrictions::restricted_users(&db.pool, ProcessingPurpose::RecsysProfiling)
        .await
        .expect("restricted users");
    assert_eq!(unprofiled, vec![held]);
    let inputs = recsys::prior_inputs_for(&db.pool, &[series], &unprofiled)
        .await
        .expect("inputs");
    assert_eq!(inputs[0].watchers, 1, "the held reader is not counted");
}

/// Pins erasure against the holding table: a carried-over restriction names the subject, so the
/// restrictions section must delete it and must not verify while one is left.
#[tokio::test]
async fn erasure_removes_carried_over_restrictions() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "carried").create().await;
    let other = seed::user(&db, "bystander").create().await;
    carry_over(&db, user, ProcessingPurpose::NotifyPush).await;
    carry_over(&db, user, ProcessingPurpose::NotifyEmail).await;
    carry_over(&db, other, ProcessingPurpose::NotifyPush).await;

    let eraser = sections::erasers(
        &db.pool,
        EraseSettings {
            batch_rows: std::num::NonZeroU64::MIN,
            lock_timeout: std::time::Duration::from_secs(2),
        },
    )
    .into_iter()
    .find(|e| e.name() == sections::PROCESSING_RESTRICTIONS)
    .expect("the section has an eraser");
    let subject = tabula_core::SubjectRef::new(user.as_uuid().to_string()).expect("subject");
    let cx = tabula_core::EraseContext::new(
        &subject,
        OffsetDateTime::now_utc(),
        tabula_core::JobId::new(),
        1,
        tokio_util::sync::CancellationToken::new(),
    );
    assert!(!eraser.verify_erased(&cx).await.expect("verify"));
    let batch = tabula_core::Partition {
        bounds: serde_json::Value::Null,
        cost: 1,
    };
    while eraser.erase(&cx, &batch).await.expect("erase") > 0 {}
    assert!(eraser.verify_erased(&cx).await.expect("verify"));
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM privacy_restriction_carryover WHERE subject_ref = $1",
    )
    .bind(user.as_uuid().to_string())
    .fetch_one(&db.pool)
    .await
    .expect("count");
    assert_eq!(left, 0);
    assert!(
        restrictions::is_restricted(&db.pool, other, ProcessingPurpose::NotifyPush)
            .await
            .expect("is restricted"),
        "erasing one subject removed another subject's carried-over restriction"
    );
}

/// Pins the batch limit across both tables: with a carried-over row and a tabula row for the
/// subject, one batch of one row used to delete both and report two.
#[tokio::test]
async fn an_erasure_batch_never_exceeds_its_limit() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "both").create().await;
    resolve(
        &db,
        user,
        RequestKind::Objection,
        &[ProcessingPurpose::RecsysProfiling],
    )
    .await;
    carry_over(&db, user, ProcessingPurpose::NotifyPush).await;

    let eraser = sections::erasers(
        &db.pool,
        EraseSettings {
            batch_rows: std::num::NonZeroU64::MIN,
            lock_timeout: std::time::Duration::from_secs(2),
        },
    )
    .into_iter()
    .find(|e| e.name() == sections::PROCESSING_RESTRICTIONS)
    .expect("the section has an eraser");
    let subject = tabula_core::SubjectRef::new(user.as_uuid().to_string()).expect("subject");
    let cx = tabula_core::EraseContext::new(
        &subject,
        OffsetDateTime::now_utc(),
        tabula_core::JobId::new(),
        1,
        tokio_util::sync::CancellationToken::new(),
    );
    let batch = tabula_core::Partition {
        bounds: serde_json::Value::Null,
        cost: 1,
    };
    assert_eq!(eraser.erase(&cx, &batch).await.expect("erase"), 1);
    assert_eq!(eraser.erase(&cx, &batch).await.expect("erase"), 1);
    assert_eq!(eraser.erase(&cx, &batch).await.expect("erase"), 0);
    assert!(eraser.verify_erased(&cx).await.expect("verify"));
}

async fn carryover_rows(db: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM privacy_restriction_carryover")
        .fetch_one(&db.pool)
        .await
        .expect("count")
}

async fn tabula_rows(db: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM tabula.processing_restrictions")
        .fetch_one(&db.pool)
        .await
        .expect("count")
}

/// Pins the import's claim: two imports at once, or a rerun after upkeep lifted an imported
/// restriction, used to record a carried-over row a second time from a stale list.
#[tokio::test]
async fn the_carryover_import_records_each_row_once() {
    let db = TestDb::spawn().await;
    let users = [
        seed::user(&db, "first").create().await,
        seed::user(&db, "second").create().await,
        seed::user(&db, "third").create().await,
    ];
    for user in users {
        carry_over(&db, user, ProcessingPurpose::NotifyPush).await;
    }
    let (one, two) = (store(&db), store(&db));
    let (a, b) = tokio::join!(
        restrictions::import_carryover(&db.pool, &one),
        restrictions::import_carryover(&db.pool, &two),
    );
    let (a, b) = (a.expect("import"), b.expect("import"));
    assert_eq!(a.recorded + b.recorded, 3);
    assert_eq!(carryover_rows(&db).await, 0);
    assert_eq!(tabula_rows(&db).await, 3);

    let subject = tabula_core::SubjectRef::new(users[0].as_uuid().to_string()).expect("subject");
    let active = one.active_for(&subject).await.expect("active");
    let mut tx = one.begin().await.expect("begin");
    one.lift(&mut *tx, active[0].id, "lifted", OffsetDateTime::now_utc())
        .await
        .expect("lift")
        .expect("in force");
    one.commit(tx).await.expect("commit");

    let rerun = restrictions::import_carryover(&db.pool, &one)
        .await
        .expect("rerun");
    assert_eq!(rerun.recorded, 0);
    assert!(
        !restrictions::is_restricted(&db.pool, users[0], ProcessingPurpose::NotifyPush)
            .await
            .expect("is restricted"),
        "the rerun brought a lifted restriction back"
    );
}

/// Pins the import's atomicity: a row whose tabula write fails stays in the holding table, in
/// force, and leaves no tabula row behind.
#[tokio::test]
async fn a_failed_carryover_import_keeps_the_row() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "kept").create().await;
    carry_over(&db, user, ProcessingPurpose::NotifyPush).await;
    db.execute(
        "CREATE FUNCTION refuse_push() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'injected fault'; END $$",
    )
    .await;
    db.execute(
        "CREATE TRIGGER refuse_push BEFORE INSERT ON tabula.processing_restrictions \
         FOR EACH ROW EXECUTE FUNCTION refuse_push()",
    )
    .await;

    let failed = restrictions::import_carryover(&db.pool, &store(&db)).await;
    assert!(failed.is_err(), "the injected fault did not fire");
    assert_eq!(
        carryover_rows(&db).await,
        1,
        "the failed import consumed the row"
    );
    assert_eq!(tabula_rows(&db).await, 0);
    assert!(
        restrictions::is_restricted(&db.pool, user, ProcessingPurpose::NotifyPush)
            .await
            .expect("is restricted")
    );
}

/// Pins the import over a newer objection: `restrict` returned the objection already in force,
/// and the carried row's legacy lift was scheduled on it, so upkeep ended the objection when the
/// old lift fell due.
#[tokio::test]
async fn a_legacy_lift_never_lands_on_a_newer_objection() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "objector").create().await;
    let purpose = ProcessingPurpose::NotifyPush;
    sqlx::query(
        "INSERT INTO privacy_restriction_carryover \
             (subject_ref, purpose, basis, since, lift_due_at, lift_note) \
         VALUES ($1, $2, 'restriction', now() - interval '30 days', now() + interval '1 day', \
                 'accuracy verified')",
    )
    .bind(user.as_uuid().to_string())
    .bind(purpose.as_str())
    .execute(&db.pool)
    .await
    .expect("carry over");
    let store = store(&db);
    let subject = tabula_core::SubjectRef::new(user.as_uuid().to_string()).expect("subject");
    let objection = tabula_core::NewRestriction::new(
        subject.clone(),
        tabula_core::Purpose::new(purpose.as_str()).expect("purpose"),
        tabula_core::RestrictionBasis::Objection,
    );
    let mut tx = store.begin().await.expect("begin");
    let id = store
        .restrict(&mut *tx, &objection, OffsetDateTime::now_utc())
        .await
        .expect("restrict");
    store.commit(tx).await.expect("commit");

    let done = restrictions::import_carryover(&db.pool, &store)
        .await
        .expect("import");
    assert_eq!((done.recorded, done.scheduled), (1, 0));
    let kept = store
        .get(id)
        .await
        .expect("get")
        .expect("the objection exists");
    assert_eq!(kept.basis, tabula_core::RestrictionBasis::Objection);
    assert_eq!(
        kept.lift_due_at, None,
        "the legacy lift landed on the objection"
    );
    assert_eq!(carryover_rows(&db).await, 0);
}

/// Pins the copy losing a restriction mid-import: a refresh dropped the moved row from the
/// carry-over before the feed had it, and while an older transaction held the feed back, the
/// copy found the restriction in neither place and processing resumed.
#[tokio::test]
async fn an_imported_restriction_stays_in_force_while_the_feed_holds_it_back() {
    use sqlx::Connection as _;

    let db = TestDb::spawn().await;
    let user = seed::user(&db, "moving").create().await;
    let purpose = ProcessingPurpose::NotifyPush;
    carry_over(&db, user, purpose).await;
    let copy = db.restrictions().await;
    assert!(copy.is_restricted(user, purpose).expect("fresh"));

    // An open transaction with an id, older than the import, holds the import's change back.
    let mut holder = sqlx::PgConnection::connect_with(&db.pool.connect_options())
        .await
        .expect("connect");
    sqlx::query("BEGIN")
        .execute(&mut holder)
        .await
        .expect("begin");
    sqlx::query("SELECT txid_current()")
        .execute(&mut holder)
        .await
        .expect("take an id");

    let done = restrictions::import_carryover(&db.pool, &store(&db))
        .await
        .expect("import");
    assert_eq!(done.recorded, 1);
    assert_eq!(carryover_rows(&db).await, 0);
    copy.refresh().await.expect("refresh");
    assert!(
        copy.is_restricted(user, purpose).expect("still fresh"),
        "the restriction was in neither the feed nor the carry-over"
    );

    sqlx::query("COMMIT")
        .execute(&mut holder)
        .await
        .expect("commit");
    // A parallel test's transaction can hold the feed back too.
    for _ in 0..100 {
        copy.refresh().await.expect("refresh");
        if copy.synced() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(copy.synced(), "the feed did not catch up");
    assert!(copy.is_restricted(user, purpose).expect("fresh"));
}

/// Pins the notifier's wait on a stale copy: failing instead spent one of the event's four
/// deliveries per attempt, and a copy stale through all of them dropped the event.
#[tokio::test]
async fn waiting_on_a_stale_copy_returns_once_it_is_fresh() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "waiting").create().await;
    let copy = tankovault_db::Restrictions::new(db.pool.clone());
    assert!(
        copy.is_restricted(user, ProcessingPurpose::NotifyPush)
            .is_err()
    );
    tokio::time::timeout(std::time::Duration::from_secs(10), copy.until_synced())
        .await
        .expect("the copy caught up");
    assert!(copy.synced());
    assert!(
        !copy
            .is_restricted(user, ProcessingPurpose::NotifyPush)
            .expect("fresh")
    );
}
