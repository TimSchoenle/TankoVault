//! Admin Sync console read models and run state: each read-model test asserts that dropping
//! the scoping predicate it names fails only that test.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use tankovault_db::repo::sync::{
    self, FetchedRemoteEntry, NewConflict, admin_list_accounts, admin_list_mappings,
    admin_list_mappings_for_series, admin_list_unmapped, admin_list_unmatched_remote,
    get_remote_entry, mark_remote_entry_matched, suggest_series_candidates,
};
use tankovault_domain::{AccountStatus, SeriesId, UserId, normalize_title};
use tankovault_test_support::{TestDb, seed};
use time::OffsetDateTime;
use time::ext::NumericalDuration as _;

// Fixture

/// One canonical series with `sources` distinct providers, for `source_count` ordering.
async fn a_series(db: &TestDb, title: &str, sources: usize, alt_titles: &[&str]) -> SeriesId {
    let mut series_id = None;
    for n in 0..sources {
        let provider = seed::provider(
            db,
            &format!("{}-{n}", normalize_title(title).replace(' ', "")),
        )
        .create()
        .await;
        // Same title on every source, so canonicalisation attaches them to one series.
        series_id = Some(
            seed::series(db, provider, title)
                .source_path(format!("/s/{n}"))
                .alt_titles(alt_titles)
                .release_year(2000)
                .create()
                .await,
        );
    }
    series_id.expect("at least one source")
}

/// Links `user` to `provider`. The token bytes are opaque here, since nothing in these read
/// models decrypts them.
async fn link(db: &TestDb, user: UserId, provider: &str) {
    sync::upsert_account(&db.pool, user, provider, b"token", None, None)
        .await
        .expect("link account");
}

fn a_remote_entry(
    external_id: &str,
    title: &str,
    series_id: Option<SeriesId>,
) -> FetchedRemoteEntry {
    FetchedRemoteEntry {
        external_id: external_id.to_owned(),
        title: title.to_owned(),
        status: "reading".to_owned(),
        progress: 12.0,
        content_type: "manga".to_owned(),
        start_year: Some(1989),
        updated_at: OffsetDateTime::UNIX_EPOCH,
        series_id,
    }
}

// Linked accounts

/// Failing accounts sort first, then most-recently-synced, then never-synced (`NULLS LAST`).
#[tokio::test]
async fn admin_list_accounts_surfaces_failures_first_then_recency() {
    let db = TestDb::spawn().await;
    let alice = db.seed_user("alice", &[], AccountStatus::Active).await;
    let bob = db.seed_user("bob", &[], AccountStatus::Active).await;
    let now = OffsetDateTime::now_utc();

    link(&db, alice, "anilist").await;
    link(&db, alice, "mal").await;
    link(&db, bob, "anilist").await;
    link(&db, bob, "mal").await;

    sync::mark_synced(
        &db.pool,
        alice,
        "anilist",
        Some("alice-remote"),
        now - 1.days(),
    )
    .await
    .expect("mark synced");
    sync::mark_synced(&db.pool, bob, "anilist", None, now)
        .await
        .expect("mark synced");
    // Synced longest ago *and* failing: the error must outrank the recency.
    sync::mark_synced(&db.pool, bob, "mal", None, now - 10.days())
        .await
        .expect("mark synced");
    sync::record_sync_error(&db.pool, bob, "mal", "token expired")
        .await
        .expect("record error");
    // alice/mal is never synced: `last_synced_at` stays NULL and it sorts last.

    let rows = admin_list_accounts(&db.pool, 10).await.expect("list");
    assert_eq!(
        rows.iter()
            .map(|r| (r.username.as_str(), r.provider.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("bob", "mal"),
            ("bob", "anilist"),
            ("alice", "anilist"),
            ("alice", "mal"),
        ]
    );
    assert_eq!(rows[0].last_error.as_deref(), Some("token expired"));
    assert_eq!(rows[2].external_username.as_deref(), Some("alice-remote"));
    assert!(rows[3].last_synced_at.is_none());

    // The limit truncates the head of that order, not an arbitrary slice of it.
    let capped = admin_list_accounts(&db.pool, 2).await.expect("list capped");
    assert_eq!(capped.len(), 2);
    assert_eq!(capped[0].provider, "mal");
}

/// The bug this pins: the conflict count joined on `user_id` alone, so a user with two linked
/// providers had each provider's row claim the other's pending conflicts.
#[tokio::test]
async fn pending_conflicts_is_scoped_to_the_account_not_the_user() {
    let db = TestDb::spawn().await;
    let alice = db.seed_user("alice", &[], AccountStatus::Active).await;
    let berserk = a_series(&db, "Berserk", 1, &[]).await;
    let vinland = a_series(&db, "Vinland Saga", 1, &[]).await;

    link(&db, alice, "anilist").await;
    link(&db, alice, "mal").await;

    for (series, provider, field) in [
        (berserk, "anilist", "progress"),
        (vinland, "anilist", "progress"),
        (berserk, "mal", "status"),
    ] {
        sync::insert_conflict(
            &db.pool,
            &NewConflict {
                user_id: alice,
                series_id: series,
                provider,
                field,
                local_value: "10",
                remote_value: "12",
            },
        )
        .await
        .expect("insert conflict");
    }

    // A resolved conflict is not pending and must leave the badge alone.
    sync::insert_conflict(
        &db.pool,
        &NewConflict {
            user_id: alice,
            series_id: vinland,
            provider: "anilist",
            field: "status",
            local_value: "reading",
            remote_value: "completed",
        },
    )
    .await
    .expect("insert conflict");
    let pending = sync::list_pending_conflicts(&db.pool, alice)
        .await
        .expect("list pending");
    let resolvable = pending
        .iter()
        .find(|c| c.field == "status" && c.provider == "anilist")
        .expect("the status conflict is pending");
    assert!(
        sync::resolve_conflict(&db.pool, alice, resolvable.id, "local")
            .await
            .expect("resolve")
    );

    let rows = admin_list_accounts(&db.pool, 10).await.expect("list");
    let count_for = |provider: &str| {
        rows.iter()
            .find(|r| r.provider == provider)
            .map(|r| r.pending_conflicts)
            .expect("account row")
    };
    assert_eq!(count_for("anilist"), 2, "two pending, one resolved");
    assert_eq!(count_for("mal"), 1, "mal must not inherit anilist's queue");

    // The user-wide count is a different question and still answers 3.
    assert_eq!(
        sync::count_pending_conflicts(&db.pool, alice)
            .await
            .expect("user-wide count"),
        3
    );
}

/// The policy columns are read straight through, so the console cannot show a stale default
/// after a user changes their settings.
#[tokio::test]
async fn admin_list_accounts_reports_the_users_current_sync_policy() {
    let db = TestDb::spawn().await;
    let alice = db.seed_user("alice", &[], AccountStatus::Active).await;
    link(&db, alice, "anilist").await;

    // Defaults: auto-sync on, conflicts resolved by whichever side moved last.
    let before = admin_list_accounts(&db.pool, 10).await.expect("list");
    assert!(before[0].auto_sync_enabled);
    assert_eq!(before[0].conflict_policy, "newest_wins");

    sync::update_account_settings(&db.pool, alice, "anilist", Some(false), Some("ask_me"))
        .await
        .expect("update settings");

    let after = admin_list_accounts(&db.pool, 10).await.expect("list");
    assert!(!after[0].auto_sync_enabled);
    assert_eq!(after[0].conflict_policy, "ask_me");
}

// Mappings

/// The global view joins canonical titles ordered by recency; the per-series view returns
/// every provider for one series, ordered by provider.
#[tokio::test]
async fn the_two_mapping_views_answer_their_own_questions() {
    let db = TestDb::spawn().await;
    let berserk = a_series(&db, "Berserk", 1, &[]).await;
    let vinland = a_series(&db, "Vinland Saga", 1, &[]).await;

    sync::upsert_mapping(
        &db.pool,
        berserk,
        "mal",
        "b-mal",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("map");
    sync::upsert_mapping(
        &db.pool,
        berserk,
        "anilist",
        "b-anilist",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("map");
    sync::upsert_mapping(
        &db.pool,
        vinland,
        "anilist",
        "v-anilist",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("map");

    let global = admin_list_mappings(&db.pool, 10).await.expect("mappings");
    assert_eq!(
        global
            .iter()
            .map(|m| (m.series_title.as_str(), m.external_id.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("Vinland Saga", "v-anilist"),
            ("Berserk", "b-anilist"),
            ("Berserk", "b-mal"),
        ],
        "most recently written first"
    );

    let for_series = admin_list_mappings_for_series(&db.pool, berserk)
        .await
        .expect("per-series mappings");
    assert_eq!(
        for_series
            .iter()
            .map(|m| (m.provider.as_str(), m.external_id.as_str()))
            .collect::<Vec<_>>(),
        vec![("anilist", "b-anilist"), ("mal", "b-mal")],
        "one row per provider, ordered by provider"
    );
    assert!(for_series.iter().all(|m| m.series_id == berserk.as_uuid()));

    // Re-mapping replaces in place and bumps the row to the head of the global list.
    sync::upsert_mapping(
        &db.pool,
        berserk,
        "mal",
        "b-mal-2",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("remap");
    let after = admin_list_mappings(&db.pool, 10).await.expect("mappings");
    assert_eq!(after.len(), 3, "a re-map replaces rather than appends");
    assert_eq!(after[0].external_id, "b-mal-2");
}

// The assign queue

/// A series missing a mapping for this provider is queued even if mapped elsewhere, richest
/// first. Without the provider term in `NOT EXISTS`, mapping one provider would clear the
/// queue for all of them.
#[tokio::test]
async fn the_assign_queue_is_per_provider_and_richest_first() {
    let db = TestDb::spawn().await;
    let berserk = a_series(&db, "Berserk", 3, &[]).await;
    let vinland = a_series(&db, "Vinland Saga", 1, &[]).await;
    let _frieren = a_series(&db, "Frieren", 1, &[]).await;

    sync::upsert_mapping(
        &db.pool,
        berserk,
        "mal",
        "b-mal",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("map");
    sync::upsert_mapping(
        &db.pool,
        vinland,
        "anilist",
        "v-anilist",
        sync::MappingOrigin::Operator,
    )
    .await
    .expect("map");

    let anilist = admin_list_unmapped(&db.pool, "anilist", None, 10)
        .await
        .expect("queue");
    assert_eq!(
        anilist
            .iter()
            .map(|r| (r.series_title.as_str(), r.source_count))
            .collect::<Vec<_>>(),
        vec![("Berserk", 3), ("Frieren", 1)],
        "Berserk is mapped at mal, which says nothing about anilist"
    );

    let mal = admin_list_unmapped(&db.pool, "mal", None, 10)
        .await
        .expect("queue");
    assert_eq!(
        mal.iter()
            .map(|r| r.series_title.as_str())
            .collect::<Vec<_>>(),
        vec!["Frieren", "Vinland Saga"],
        "equal source counts fall back to title order"
    );
}

/// The guard `format!("%{q}%").len() > 2` looks like a 3-character minimum but, since `%%`
/// already adds two, it really means "non-empty after trim". Pinned so a refactor doesn't
/// "fix" the off-by-two.
#[tokio::test]
async fn the_assign_queues_search_ignores_only_a_blank_query() {
    let db = TestDb::spawn().await;
    a_series(&db, "Berserk", 1, &[]).await;
    a_series(&db, "Vinland Saga", 1, &[]).await;

    let matched = |q: Option<&str>| {
        let pool = db.pool.clone();
        let q = q.map(str::to_owned);
        async move {
            admin_list_unmapped(&pool, "anilist", q.as_deref(), 10)
                .await
                .expect("queue")
                .into_iter()
                .map(|r| r.series_title)
                .collect::<Vec<_>>()
        }
    };

    assert_eq!(matched(Some("vinland")).await, vec!["Vinland Saga"]);
    // Case-insensitive, and a substring, not a prefix.
    assert_eq!(matched(Some("SAGA")).await, vec!["Vinland Saga"]);
    // One character is still a filter.
    assert_eq!(matched(Some("k")).await, vec!["Berserk"]);
    // Blank and whitespace-only are not.
    for blank in ["", "   "] {
        assert_eq!(matched(Some(blank)).await.len(), 2, "query={blank:?}");
    }
    assert_eq!(matched(None).await.len(), 2);
}

// Unmatched remote entries

/// Shows entries with no series for one provider, alphabetically; assigning one removes it.
/// The user join must not attribute one user's library to another.
#[tokio::test]
async fn the_unmatched_queue_shows_only_unassigned_entries_for_one_provider() {
    let db = TestDb::spawn().await;
    let alice = db.seed_user("alice", &[], AccountStatus::Active).await;
    let bob = db.seed_user("bob", &[], AccountStatus::Active).await;
    let berserk = a_series(&db, "Berserk", 1, &[]).await;

    sync::upsert_remote_entries(
        &db.pool,
        alice,
        "anilist",
        &[
            a_remote_entry("30002", "Vinland Saga", None),
            a_remote_entry("30001", "Berserk", Some(berserk)),
            a_remote_entry("30003", "Frieren", None),
        ],
    )
    .await
    .expect("seed entries");
    sync::upsert_remote_entries(
        &db.pool,
        alice,
        "mal",
        &[a_remote_entry("m-1", "Oyasumi Punpun", None)],
    )
    .await
    .expect("seed entries");
    sync::upsert_remote_entries(
        &db.pool,
        bob,
        "anilist",
        &[a_remote_entry("30004", "Chainsaw Man", None)],
    )
    .await
    .expect("seed entries");

    let queue = admin_list_unmatched_remote(&db.pool, "anilist", None, 10)
        .await
        .expect("queue");
    assert_eq!(
        queue
            .iter()
            .map(|r| (r.username.as_str(), r.title.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("bob", "Chainsaw Man"),
            ("alice", "Frieren"),
            ("alice", "Vinland Saga"),
        ],
        "alphabetical by title; the matched Berserk entry and mal's entry are excluded"
    );
    assert!(
        (queue[1].progress - 12.0).abs() < f64::EPSILON,
        "the snapshot's progress travels with it, got {}",
        queue[1].progress
    );
    assert_eq!(queue[1].start_year, Some(1989));

    // Narrowing works from the remote side too.
    let narrowed = admin_list_unmatched_remote(&db.pool, "anilist", Some("saga"), 10)
        .await
        .expect("queue");
    assert_eq!(narrowed.len(), 1);
    assert_eq!(narrowed[0].title, "Vinland Saga");

    // Assigning is what takes an entry out of the queue.
    mark_remote_entry_matched(&db.pool, alice, "anilist", "30003", berserk)
        .await
        .expect("assign");
    let after = admin_list_unmatched_remote(&db.pool, "anilist", None, 10)
        .await
        .expect("queue");
    assert_eq!(
        after.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        vec!["Chainsaw Man", "Vinland Saga"]
    );
}

/// Two users can hold the same `external_id` at one provider. Without `user_id` in the
/// predicate, `get_remote_entry` returns an arbitrary row and `mark_remote_entry_matched`
/// assigns every user's copy at once.
#[tokio::test]
async fn the_single_entry_reads_and_writes_are_scoped_to_one_user() {
    let db = TestDb::spawn().await;
    let alice = db.seed_user("alice", &[], AccountStatus::Active).await;
    let bob = db.seed_user("bob", &[], AccountStatus::Active).await;
    let berserk = a_series(&db, "Berserk", 1, &[]).await;

    let mut alices = a_remote_entry("30001", "Berserk", None);
    alices.progress = 42.0;
    let mut bobs = a_remote_entry("30001", "Berserk", None);
    bobs.progress = 7.0;
    sync::upsert_remote_entries(&db.pool, alice, "anilist", &[alices])
        .await
        .expect("seed");
    sync::upsert_remote_entries(&db.pool, bob, "anilist", &[bobs])
        .await
        .expect("seed");

    let got = get_remote_entry(&db.pool, alice, "anilist", "30001")
        .await
        .expect("read")
        .expect("alice's entry");
    assert!(
        (got.progress - 42.0).abs() < f64::EPSILON,
        "alice's snapshot, not bob's, got {}",
        got.progress
    );
    assert!(
        get_remote_entry(&db.pool, alice, "mal", "30001")
            .await
            .expect("read")
            .is_none(),
        "the provider is part of the key"
    );

    mark_remote_entry_matched(&db.pool, alice, "anilist", "30001", berserk)
        .await
        .expect("assign");
    let still_queued = admin_list_unmatched_remote(&db.pool, "anilist", None, 10)
        .await
        .expect("queue");
    assert_eq!(
        still_queued
            .iter()
            .map(|r| r.username.as_str())
            .collect::<Vec<_>>(),
        vec!["bob"],
        "assigning alice's entry must not assign bob's"
    );
}

// Candidate suggestions

/// Best-similarity first; an alternative title counts as a match. `ORDER BY 7` is positional, so
/// a column inserted before it would silently re-sort by the wrong thing; this asserts sequence,
/// not just membership.
#[tokio::test]
async fn suggestions_rank_by_the_best_similarity_across_every_title() {
    let db = TestDb::spawn().await;
    a_series(&db, "Solo Leveling", 1, &[]).await;
    a_series(&db, "Solo Camping", 1, &[]).await;
    // Nothing like the query on its canonical title; reachable only through the alias.
    a_series(&db, "Chainsaw Man", 1, &["Solo Leveling Ragnarok"]).await;
    a_series(&db, "Berserk", 1, &[]).await;

    let hits = suggest_series_candidates(&db.pool, &normalize_title("Solo Leveling"), 10)
        .await
        .expect("suggest");
    let titles = hits.iter().map(|c| c.title.as_str()).collect::<Vec<_>>();

    assert_eq!(titles[0], "Solo Leveling", "an exact match ranks first");
    assert!(
        titles.contains(&"Chainsaw Man"),
        "a series matched only by an alternative title must still be suggested, got {titles:?}"
    );
    assert!(
        !titles.contains(&"Berserk"),
        "an unrelated title must not be suggested, got {titles:?}"
    );
    assert!(
        hits.windows(2).all(|w| w[0].similarity >= w[1].similarity),
        "suggestions must be ordered by similarity, got {:?}",
        hits.iter()
            .map(|c| (c.title.as_str(), c.similarity))
            .collect::<Vec<_>>()
    );

    let exact = &hits[0];
    assert!(exact.similarity > 0.99);
    assert_eq!(exact.content_type, "manga");
    assert_eq!(exact.release_year, Some(2000));
    assert_eq!(
        exact.source_count, 1,
        "the display fields travel with the score"
    );

    // The limit truncates the ranking, not an arbitrary slice of it.
    let capped = suggest_series_candidates(&db.pool, &normalize_title("Solo Leveling"), 1)
        .await
        .expect("suggest capped");
    assert_eq!(capped.len(), 1);
    assert_eq!(capped[0].title, "Solo Leveling");
}

/// A run whose claim was retaken writes nothing. Before the run token, a stalled run that
/// woke up after its claim expired overwrote its successor's counters, removed mappings its
/// successor (perhaps a dry run) was meant to keep, and its finish released the successor's
/// claim so a third run could start beside it.
#[tokio::test]
async fn a_superseded_run_cannot_write_over_its_successor() {
    let db = TestDb::spawn().await;
    let superseded = sync::begin_reverify(&db.pool, true)
        .await
        .expect("claim")
        .expect("free");
    sqlx::query(
        "UPDATE mapping_reverify_state SET heartbeat_at = now() - interval '1 hour' WHERE id",
    )
    .execute(&db.pool)
    .await
    .expect("age the claim");
    let current = sync::begin_reverify(&db.pool, false)
        .await
        .expect("claim")
        .expect("the abandoned claim is retaken");
    assert_ne!(superseded, current);

    let counts = sync::ReverifyCounts {
        checked: 99,
        ..sync::ReverifyCounts::default()
    };
    assert!(
        !sync::record_reverify_progress(&db.pool, superseded, counts)
            .await
            .expect("progress")
    );
    assert!(
        !sync::finish_reverify(&db.pool, superseded, counts, &serde_json::json!([]), None)
            .await
            .expect("finish")
    );
    assert!(
        !sync::block_sync_match_for_reverify(
            &db.pool,
            superseded,
            "anilist",
            "1",
            SeriesId::from_uuid(uuid::Uuid::now_v7()),
            None,
            "stale run",
        )
        .await
        .expect("block"),
        "a superseded run must not remove a mapping"
    );
    let blocks: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_match_blocks")
        .fetch_one(&db.pool)
        .await
        .expect("count blocks");
    assert_eq!(blocks, 0);
    // Nor promote one: a stale run stamping `enrichment_verified` made it matching evidence.
    let series = a_series(&db, "Monster", 1, &[]).await;
    sync::upsert_mapping(
        &db.pool,
        series,
        "anilist",
        "7",
        sync::MappingOrigin::Unknown,
    )
    .await
    .expect("mapping");
    assert!(
        !sync::stamp_mapping_verified(&db.pool, superseded, series, "anilist", "7")
            .await
            .expect("stamp")
    );
    let origin: String =
        sqlx::query_scalar("SELECT origin FROM sync_mappings WHERE series_id = $1")
            .bind(series.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("origin");
    assert_eq!(origin, "unknown");

    let state = sync::reverify_state(&db.pool).await.expect("state");
    assert!(state.running, "the successor still holds the claim");
    assert!(!state.dry_run);
    assert_eq!(state.counts.checked, 0);
    assert!(
        sync::finish_reverify(&db.pool, current, counts, &serde_json::json!([]), None)
            .await
            .expect("finish")
    );
}
