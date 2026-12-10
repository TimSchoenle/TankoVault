//! Series canonicalisation: the candidate queries and what the repository *persists* once the
//! policy has decided (`crates/db/src/repo/matching/`).
//!
//! # What is tested here
//!
//! The *decision* lives outside this crate: `crates/db` reads trigram candidates, asks a
//! [`Canonicaliser`](tankovault_domain::matching::Canonicaliser), and performs the answer, and
//! `crates/config/src/matching.rs` unit-tests the decision. The half that is all SQL, and so
//! needs a database, is tested here:
//!
//! - **What the scorer is given.** `find_candidates` decides which existing series are even
//!   *considered*, and supplies the similarity, the medium, the year, the tags and the authors
//!   every bonus in `tankovault_matcher` is computed from. A dropped `array_agg` subquery
//!   compiles, returns an empty array, and silently turns off the tag and author signals, so more
//!   duplicate series appear with nothing to point at.
//! - **What the repository writes.** The ambiguous band is the only outcome with a side effect
//!   beyond the series row: a `merge_candidates` row is the *only* record that two series might be
//!   one, and if it is not written the pair is silently split forever.
//! - **`merge_series`.** A statement per table that moves one series' entire footprint onto
//!   another, then deletes it. It touches user data (`watchlist_entries`, `read_progress`), and
//!   a dropped statement loses whatever that table held.
//!
//! # Where the thresholds come from
//!
//! `MatchingConfig` *is* the policy object, so the tests configure it instead of substituting a
//! stub, which makes the ambiguous band reachable without depending on the exact trigram
//! similarity Postgres computes. `high` and `low` bracket whatever score the real scorer
//! produces, so the tests assert the band's *outcome*, not the score, and survive a `pg_trgm`
//! version change.
//!
//! Opt-in: gated behind the `integration` feature because it requires Docker.
#![cfg(feature = "integration")]

use tankovault_config::MatchingConfig;
use tankovault_db::DbError;
use tankovault_db::repo::catalog::{
    ChapterUpsert, ScannedSeries, SeriesUpsert, ingest_series, list_series_titles,
    register_source_stub,
};
use tankovault_db::repo::matching::{
    MergeCandidateView, Reverted, dismiss_merge_candidate, find_candidates, find_candidates_multi,
    list_open_merge_candidates, merge_series, resolve_merged_series, resolve_merged_series_batch,
    revert_merge,
};
use tankovault_db::repo::sync;
use tankovault_db::repo::sync::MappingOrigin;
use tankovault_db::repo::tracking::{
    ReadProgress, progress_get_full, progress_mark_read, progress_set, watchlist_list,
    watchlist_upsert,
};
use tankovault_domain::{
    ContentType, MetadataPriority, ProviderId, SeriesId, SeriesStatus, UserId, WatchStatus,
    normalize_title,
};
use tankovault_test_support::{TestDb, seed};

// ---------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------

/// Every candidate row this suite asks about, so the assertions can name a title instead of a
/// similarity number that a `pg_trgm` upgrade could move.
struct Seed {
    title: &'static str,
    content_type: ContentType,
    release_year: Option<i32>,
    tags: &'static [&'static str],
    authors: &'static [&'static str],
    alt_titles: &'static [&'static str],
}

async fn ingest(db: &TestDb, provider_id: ProviderId, seed: &Seed, chapters: &[f64]) -> SeriesId {
    ingest_series(
        &db.pool,
        &ScannedSeries {
            provider_id,
            source_path: format!(
                "/s/{}-{}",
                normalize_title(seed.title).replace(' ', "-"),
                provider_id.as_uuid().simple()
            ),
            provider_title: Some(seed.title.to_owned()),
            meta: SeriesUpsert {
                canonical_title: seed.title.to_owned(),
                normalized_title: normalize_title(seed.title),
                description: None,
                cover_url: None,
                content_type: seed.content_type,
                status: SeriesStatus::Ongoing,
                release_year: seed.release_year,
            },
            alt_titles: seed
                .alt_titles
                .iter()
                .map(|t| ((*t).to_owned(), normalize_title(t)))
                .collect(),
            tags: seed.tags.iter().map(|t| (*t).to_owned()).collect(),
            authors: seed.authors.iter().map(|a| (*a).to_owned()).collect(),
            chapters: chapters
                .iter()
                .map(|n| ChapterUpsert {
                    number: *n,
                    title: None,
                    path: format!("/c/{n}"),
                    published_at: None,
                    access: tankovault_domain::ChapterAccess::Free,
                    unlocks_at: None,
                })
                .collect(),
            external_ids: Vec::new(),
            external_ids_seen_at: time::OffsetDateTime::now_utc(),
            content_hash: vec![1],
        },
        &MatchingConfig::default(),
        &MetadataPriority::default(),
        &tankovault_domain::TermBlocklist::default(),
        &tankovault_domain::AdultTagSet::defaults(),
    )
    .await
    .expect("ingest series")
    .series_id
}

/// A policy that puts every trigram candidate in the **ambiguous** band.
///
/// `high` above 1.0 is unreachable (the scorer clamps to `[0,1]`) and `low` at 0.0 admits
/// everything, so any candidate the `%` operator returns is ambiguous. That makes the band
/// reachable without asserting a similarity value, which is the part of this a `pg_trgm` change
/// could move.
fn always_ambiguous() -> MatchingConfig {
    MatchingConfig {
        high: 1.01,
        low: 0.0,
        ..MatchingConfig::default()
    }
}

/// A user holding progress on **both** series of a merge pair, which is the only shape where the
/// `ON CONFLICT DO UPDATE` arm of the read-progress merge runs at all.
///
/// `part` is marked read on the *absorbed* series, so it is reached through the real
/// [`progress_mark_read`] rule, not planted: the fixture must not produce a pair of frontiers no
/// write path can.
///
/// The two arguments are `(surviving series, its whole frontier)` and
/// `(absorbed series, its whole frontier, a part release read on it)`, grouped per series because
/// adjacent same-typed arguments transpose silently, and swapping the two sides is what this test
/// exists to detect.
async fn a_reader(
    db: &TestDb,
    name: &str,
    keep: (SeriesId, f64),
    drop: (SeriesId, f64, Option<f64>),
) -> UserId {
    let user = seed::user(db, name).create().await;
    progress_set(&db.pool, user, keep.0, keep.1)
        .await
        .expect("progress on the survivor");
    progress_set(&db.pool, user, drop.0, drop.1)
        .await
        .expect("progress on the absorbed series");
    if let Some(part) = drop.2 {
        progress_mark_read(&db.pool, user, drop.0, part)
            .await
            .expect("mark a part read");
    }
    user
}

/// Counts the merge candidates, resolved or not: `list_open_merge_candidates` filters, so telling
/// "not written" from "written and resolved" needs a count of everything.
async fn merge_candidate_count(db: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM merge_candidates")
        .fetch_one(&db.pool)
        .await
        .expect("count merge candidates")
}

// ---------------------------------------------------------------------------
// find_candidates: what the scorer is given
// ---------------------------------------------------------------------------

/// A candidate is found through its **alternative** titles as well as its canonical one, and the
/// similarity reported is the best across all of them.
///
/// The `GREATEST(similarity(canonical), MAX(similarity(alt)))` is the difference between matching a
/// series by its romaji title and not matching it at all. Losing the `series_titles` half
/// compiles, still returns rows, and makes every non-English spelling of a work a new series, the
/// duplicate-series problem canonicalisation exists to prevent.
#[tokio::test]
async fn a_candidate_is_found_through_its_alternative_titles() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "alpha").create().await;
    let solo = ingest(
        &db,
        provider,
        &Seed {
            title: "Solo Leveling",
            content_type: ContentType::Manhwa,
            release_year: Some(2018),
            tags: &["Action"],
            authors: &["Chugong"],
            alt_titles: &["Na Honjaman Level Up"],
        },
        &[1.0],
    )
    .await;

    // Nothing about the canonical title resembles the query; only the alternative does.
    let by_alt = find_candidates(&db.pool, &normalize_title("Na Honjaman Level Up"), 10)
        .await
        .expect("find candidates");
    let matched = by_alt
        .iter()
        .find(|c| c.series_id == solo)
        .expect("the alternative title must reach the series");
    assert!(
        matched.similarity > 0.9,
        "the similarity reported is the alternative title's, not the canonical title's: {}",
        matched.similarity
    );

    let by_canonical = find_candidates(&db.pool, &normalize_title("Solo Leveling"), 10)
        .await
        .expect("find candidates");
    assert!(by_canonical.iter().any(|c| c.series_id == solo));
}

/// Every candidate carries the medium, the year, the tags and the authors the scorer needs.
///
/// `tankovault_matcher` adds bonuses for an agreeing medium, tag overlap and a shared author
/// credit, and subtracts for disagreement. All four fields arrive through correlated subqueries
/// with `COALESCE(..., '{}')`, so dropping one yields an empty set, not an error, and silently
/// turns its signal off. `Candidate` is shared with `services/sync`, so a field lost here is lost
/// on both paths.
#[tokio::test]
async fn a_candidate_carries_every_signal_the_scorer_reads() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "alpha").create().await;
    let berserk = ingest(
        &db,
        provider,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: Some(1989),
            tags: &["Action", "Dark Fantasy"],
            authors: &["Kentaro Miura"],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;
    // A series with no tags, no authors and no year, so an empty vector proves "none recorded",
    // not "the subquery is broken".
    let bare = ingest(
        &db,
        provider,
        &Seed {
            title: "Berserker",
            content_type: ContentType::Unknown,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    let found = find_candidates(&db.pool, &normalize_title("Berserk"), 10)
        .await
        .expect("find candidates");

    let rich = found
        .iter()
        .find(|c| c.series_id == berserk)
        .expect("the enriched series");
    assert_eq!(rich.content_type, ContentType::Manga);
    assert_eq!(rich.release_year, Some(1989));
    let mut tags = rich.tags.clone();
    tags.sort();
    assert_eq!(tags, vec!["Action", "Dark Fantasy"]);
    assert_eq!(rich.authors, vec!["Kentaro Miura"]);
    assert_eq!(rich.normalized_title, "berserk");

    let bare = found
        .iter()
        .find(|c| c.series_id == bare)
        .expect("the bare series");
    assert_eq!(bare.content_type, ContentType::Unknown);
    assert_eq!(bare.release_year, None);
    assert!(
        bare.tags.is_empty() && bare.authors.is_empty(),
        "absent tags/authors must arrive as an empty vector, never as a failed decode"
    );
}

/// Candidates come back best-first and the limit keeps the best, not an arbitrary subset.
///
/// An ordering that falls through to another column makes `LIMIT` discard the *best* candidates
/// instead of the worst, so the true match can fall out of the set the policy sees, while the
/// query still compiles and returns candidates. The admin suggestion list's ordering is pinned in
/// `repo_sync_admin.rs`.
#[tokio::test]
async fn candidates_are_ordered_best_first_and_the_limit_keeps_the_best() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "alpha").create().await;
    // Deliberately descending in similarity to "solo leveling" and *ascending* in release year, so
    // an ordering that fell through to the year would produce the exact reverse.
    for (title, year) in [
        ("Solo Leveling", 2018),
        ("Solo Leveling Side Story", 2019),
        ("Solo Farming In The Tower", 2021),
    ] {
        ingest(
            &db,
            provider,
            &Seed {
                title,
                content_type: ContentType::Manhwa,
                release_year: Some(year),
                tags: &[],
                authors: &[],
                alt_titles: &[],
            },
            &[1.0],
        )
        .await;
    }

    let found = find_candidates(&db.pool, &normalize_title("Solo Leveling"), 10)
        .await
        .expect("find candidates");
    assert!(
        found.len() >= 2,
        "the corpus must produce several candidates"
    );
    for pair in found.windows(2) {
        assert!(
            pair[0].similarity >= pair[1].similarity,
            "candidates must be ordered by descending similarity, got {:?}",
            found.iter().map(|c| c.similarity).collect::<Vec<_>>()
        );
    }
    assert_eq!(found[0].normalized_title, "solo leveling");

    let capped = find_candidates(&db.pool, &normalize_title("Solo Leveling"), 1)
        .await
        .expect("find candidates");
    assert_eq!(capped.len(), 1);
    assert_eq!(
        capped[0].normalized_title, "solo leveling",
        "the limit must keep the best candidate, not the first row scanned"
    );
}

/// `find_candidates_multi` returns exactly what `find_candidates` would return per title, in the
/// caller's order, with a bucket for every requested title.
///
/// A differential test of two forms that must be interchangeable: the lateral join keeps `LIMIT`
/// **per title**, so a title with many weak candidates cannot crowd out another title's strong
/// one. If the `LIMIT` escaped the lateral, or the similarity expression drifted, an `AniList`
/// entry would attach on the single-title path and not the batched one, while both paths look
/// like they work.
///
/// The empty bucket matters too: `services/sync` iterates the returned pairs, so a title dropped
/// for having no candidates would silently shorten the title family being scored.
#[tokio::test]
async fn the_batched_candidate_lookup_agrees_with_the_single_title_form() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "alpha").create().await;
    for title in [
        "Solo Leveling",
        "Solo Leveling Side Story",
        "Berserk",
        "Berserker",
        "Vinland Saga",
    ] {
        ingest(
            &db,
            provider,
            &Seed {
                title,
                content_type: ContentType::Manga,
                release_year: None,
                tags: &["Action"],
                authors: &["Someone"],
                alt_titles: &[],
            },
            &[1.0],
        )
        .await;
    }

    let queries: Vec<String> = ["Solo Leveling", "Berserk", "Nothing Like This At All"]
        .iter()
        .map(|t| normalize_title(t))
        .collect();

    for limit in [1, 10] {
        let batched = find_candidates_multi(&db.pool, &queries, limit)
            .await
            .expect("batched lookup");
        assert_eq!(
            batched.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>(),
            queries,
            "every requested title keeps its bucket, in the caller's order (limit {limit})"
        );

        for (title, candidates) in &batched {
            let single = find_candidates(&db.pool, title, limit)
                .await
                .expect("single lookup");
            assert_eq!(
                candidates
                    .iter()
                    .map(|c| (c.series_id, c.similarity))
                    .collect::<Vec<_>>(),
                single
                    .iter()
                    .map(|c| (c.series_id, c.similarity))
                    .collect::<Vec<_>>(),
                "the two forms disagree for {title:?} at limit {limit}"
            );
        }

        let (_, none) = batched
            .iter()
            .find(|(t, _)| t == "nothing like this at all")
            .expect("the no-candidate title keeps its bucket");
        assert!(none.is_empty());
    }

    assert!(
        find_candidates_multi(&db.pool, &[], 10)
            .await
            .expect("empty batch")
            .is_empty(),
        "an empty title list must not reach the database"
    );
}

/// A repeated query title collapses into one bucket, pinned as written because the only caller
/// deduplicates first.
///
/// `UNNEST` scores a duplicated title twice and the bucketing takes the first match, so both sets
/// of rows land in the first bucket, which can then hold `2 × limit` candidates, and the second
/// stays empty. `services/sync`'s `series_for_entry` **deduplicates** the title family before
/// calling, since `AniList` routinely repeats romaji and english. Asserted so a second caller
/// cannot discover it by accident.
#[tokio::test]
async fn a_repeated_query_title_collapses_into_one_bucket() {
    let db = TestDb::spawn().await;
    let provider = seed::provider(&db, "alpha").create().await;
    ingest(
        &db,
        provider,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    let repeated = vec!["berserk".to_owned(), "berserk".to_owned()];
    let batched = find_candidates_multi(&db.pool, &repeated, 10)
        .await
        .expect("batched lookup");
    assert_eq!(batched.len(), 2, "one bucket per requested title, still");
    assert_eq!(
        batched[0].1.len(),
        2,
        "the duplicate's rows land in the first bucket"
    );
    assert!(
        batched[1].1.is_empty(),
        "callers must deduplicate; the second bucket is empty, not a copy"
    );
}

// ---------------------------------------------------------------------------
// resolve_canonical_series: what the repository persists
// ---------------------------------------------------------------------------

/// A high-confidence match attaches the new source to the existing series and writes **no** merge
/// candidate.
///
/// The negative half is the one worth having: if the `Attach` arm ever recorded a candidate too,
/// the operator review queue would fill with every ordinary re-scan and the genuine ambiguities
/// would be unfindable in it.
#[tokio::test]
async fn a_confident_match_attaches_and_queues_nothing() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let existing = ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: Some(1989),
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    // A second provider listing the same work, spelled differently but normalising the same way.
    register_source_stub(
        &db.pool,
        beta,
        "/manga/berserk",
        "BERSERK",
        &MatchingConfig::default(),
    )
    .await
    .expect("register stub");

    let series_count: i64 = sqlx::query_scalar("SELECT count(*) FROM series")
        .fetch_one(&db.pool)
        .await
        .expect("count series");
    assert_eq!(series_count, 1, "the two spellings are one series");
    let source_series: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT series_id FROM series_sources ORDER BY source_path")
            .fetch_all(&db.pool)
            .await
            .expect("read sources");
    assert!(source_series.iter().all(|id| *id == existing.as_uuid()));
    assert_eq!(merge_candidate_count(&db).await, 0);
}

/// The ambiguous band creates a **new** series *and* records the merge candidate, both in one
/// transaction.
///
/// The only outcome with a side effect beyond the series row, and the point of a middle band:
/// the repository cannot decide, so it keeps the data separate and hands the judgement to an
/// operator. Losing the `record_merge_candidate` call leaves the split silently permanent: two
/// series, no queue entry, and no error, since the series row is still created.
///
/// The recorded `score` and `reason` are asserted because they are what the console renders for the
/// operator to judge by; a candidate with no score is a coin flip.
#[tokio::test]
async fn the_ambiguous_band_creates_a_series_and_queues_the_pair() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let existing = ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: Some(1989),
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    register_source_stub(
        &db.pool,
        beta,
        "/manga/berserk-2",
        "Berserk",
        &always_ambiguous(),
    )
    .await
    .expect("register stub");

    let series_count: i64 = sqlx::query_scalar("SELECT count(*) FROM series")
        .fetch_one(&db.pool)
        .await
        .expect("count series");
    assert_eq!(series_count, 2, "an ambiguous match must not attach");

    let queued = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list merge candidates");
    assert_eq!(queued.len(), 1);
    let candidate = &queued[0];
    // The pair is stored in canonical id order, **not** creation order. Creation order records
    // only which side a scan reached second and makes `(A,B)` and `(B,A)` two rows for one pair,
    // defeating the unique index and an operator's dismissal. Which id survives a merge is
    // decided separately, from `suggested_keep`.
    assert_eq!(
        (
            candidate.series_id.min(candidate.candidate_id),
            candidate.series_id.max(candidate.candidate_id)
        ),
        (candidate.series_id, candidate.candidate_id),
        "the pair must be stored in canonical id order"
    );
    assert!(
        candidate.series_id == existing || candidate.candidate_id == existing,
        "the pre-existing series must be one side of the pair"
    );
    assert_eq!(candidate.series_title, "Berserk");
    assert_eq!(candidate.candidate_title, "Berserk");
    assert_eq!(candidate.reason.as_deref(), Some("ambiguous title match"));
    assert!(
        candidate.score > 0.0,
        "the operator judges by the score; {} is not a judgement",
        candidate.score
    );
    // The signals are what the console renders as badges and what the sweep re-judges by. A row
    // that records only a number is the state this queue was in for its whole life: 2 676 rows
    // all carrying the same "ambiguous title match" and nothing to distinguish them.
    assert!(
        !candidate.signals.is_empty(),
        "an ambiguous pair must record *why* it was ambiguous"
    );
    // Both counts come from `series_sources`, and `suggested_keep` has to be one of the two.
    assert!(
        candidate.suggested_keep == candidate.series_id
            || candidate.suggested_keep == candidate.candidate_id
    );
}

/// Nothing similar enough means a new series and no queue entry.
///
/// The `Create` arm is the common case, taken by every first source of a work, so its cost must be
/// zero. A merge candidate written here would make the queue grow with the catalogue.
#[tokio::test]
async fn an_unmatched_title_creates_a_series_and_queues_nothing() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    register_source_stub(
        &db.pool,
        alpha,
        "/manga/vinland-saga",
        "Vinland Saga",
        &MatchingConfig::default(),
    )
    .await
    .expect("register stub");

    let series_count: i64 = sqlx::query_scalar("SELECT count(*) FROM series")
        .fetch_one(&db.pool)
        .await
        .expect("count series");
    assert_eq!(series_count, 2);
    assert_eq!(merge_candidate_count(&db).await, 0);
}

// ---------------------------------------------------------------------------
// The operator review queue
// ---------------------------------------------------------------------------

/// The queue lists only unresolved candidates, **highest confidence first**, with both titles
/// resolved.
///
/// Three things, each failing quietly. `WHERE NOT mc.resolved` separates a work queue from a log;
/// without it an operator re-decides everything. Both `JOIN series` legs supply the titles the
/// console renders; an inner join is correct, since a candidate referencing a deleted series is
/// meaningless, but a dropped join makes rows *vanish* instead of erroring. And the ordering makes
/// the queue drainable.
///
/// The ordering is `score DESC, created_at DESC`. On a large catalogue the queue runs to
/// thousands of rows, and "newest first" would bury every certain duplicate behind whatever the
/// last scan observed. `created_at DESC` is the tie-break, so equally confident pairs arrive
/// newest first.
#[tokio::test]
async fn the_merge_queue_lists_only_unresolved_candidates_by_confidence() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let gamma = seed::provider(&db, "gamma").create().await;
    ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;

    // Two ambiguous registrations against it, in a known order.
    for (provider, path) in [(beta, "/b/berserk"), (gamma, "/g/berserk")] {
        register_source_stub(&db.pool, provider, path, "Berserk", &always_ambiguous())
            .await
            .expect("register stub");
    }
    sqlx::query(
        "UPDATE merge_candidates SET created_at = now() - (row_number * interval '1 day') \
         FROM (SELECT id, row_number() OVER (ORDER BY id) AS row_number FROM merge_candidates) o \
         WHERE merge_candidates.id = o.id",
    )
    .execute(&db.pool)
    .await
    .expect("spread the creation instants");

    let queued = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list");
    assert_eq!(queued.len(), 2);
    assert!(
        queued[0].score >= queued[1].score,
        "highest confidence first, or an operator drains the queue from the wrong end"
    );
    // Both pairs here score identically (the same title against the same series), so the
    // tie-break is what is actually being observed: newest first within a confidence level.
    assert!(queued[0].created_at >= queued[1].created_at);

    let limited = list_open_merge_candidates(&db.pool, 1, 0.0)
        .await
        .expect("list");
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].id, queued[0].id);

    // The confidence filter narrows the queue, not reorders it: an operator working a band should
    // not see a row below it.
    let unreachable = list_open_merge_candidates(&db.pool, 10, 1.01)
        .await
        .expect("list");
    assert!(
        unreachable.is_empty(),
        "no score can clear a threshold above the scorer's ceiling"
    );

    // Resolving one takes it out of the queue and leaves the other.
    let actor = seed::user(&db, "operator").create().await;
    assert!(
        dismiss_merge_candidate(&db.pool, queued[0].id, Some(actor))
            .await
            .expect("dismiss"),
        "dismissing an open candidate reports that it did something"
    );
    let remaining: Vec<_> = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list")
        .iter()
        .map(|c: &MergeCandidateView| c.id)
        .collect();
    assert_eq!(remaining, vec![queued[1].id]);
    assert_eq!(
        merge_candidate_count(&db).await,
        2,
        "resolving marks the row, it does not delete it — the decision is the audit trail"
    );
}

/// Dismissing a candidate is single-use, and the second attempt says so.
///
/// `AND NOT resolved` is what makes the boolean meaningful: without it the second call still
/// reports success and overwrites `resolved_by` and `resolved_at`, crediting the last operator to
/// click, not the one who decided. The handler maps `false` to a `404`, which also tells a
/// double-submitted console form from a live one.
#[tokio::test]
async fn dismissing_a_merge_candidate_is_single_use() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;
    register_source_stub(&db.pool, beta, "/b/berserk", "Berserk", &always_ambiguous())
        .await
        .expect("register stub");
    let candidate = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list")[0]
        .id;

    let first = seed::user(&db, "first").create().await;
    let second = seed::user(&db, "second").create().await;
    assert!(
        dismiss_merge_candidate(&db.pool, candidate, Some(first))
            .await
            .expect("dismiss")
    );
    assert!(
        !dismiss_merge_candidate(&db.pool, candidate, Some(second))
            .await
            .expect("dismiss again"),
        "a resolved candidate cannot be resolved again"
    );

    let resolved_by: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT resolved_by FROM merge_candidates WHERE id = $1")
            .bind(candidate)
            .fetch_one(&db.pool)
            .await
            .expect("read resolved_by");
    assert_eq!(
        resolved_by,
        Some(first.as_uuid()),
        "the operator who decided must stay recorded"
    );

    assert!(
        !dismiss_merge_candidate(&db.pool, uuid::Uuid::now_v7(), None)
            .await
            .expect("dismiss unknown"),
        "an unknown id is a false, not an error"
    );
}

// ---------------------------------------------------------------------------
// merge_series: the irreversible one
// ---------------------------------------------------------------------------

/// A merge moves the whole footprint of one series onto another and then deletes it.
///
/// A statement per table, and a dropped one silently loses whatever that table held, since the
/// merge still reports success and the series row is still gone. Two tables hold **user** data
/// (`watchlist_entries`, `read_progress`), which a user cannot re-create.
///
/// Every claim below is a table: sources re-parent, the merged canonical title survives as an
/// alternative title (so the merged spelling still *matches*, or the next scan re-creates the
/// series it just absorbed), tags and authors union, the watchlist entry moves, and the
/// external-sync mapping moves so the account does not silently stop syncing.
#[tokio::test]
async fn merging_moves_every_table_and_deletes_the_absorbed_series() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: Some(1989),
            tags: &["Action"],
            authors: &["Kentaro Miura"],
            alt_titles: &["Beruseruku"],
        },
        &[1.0, 2.0],
    )
    .await;
    let drop = ingest(
        &db,
        beta,
        &Seed {
            title: "Vinland Saga",
            content_type: ContentType::Manga,
            release_year: Some(2005),
            tags: &["Historical"],
            authors: &["Makoto Yukimura"],
            alt_titles: &["Vinrando Saga"],
        },
        &[1.0],
    )
    .await;
    assert_ne!(keep, drop);

    let user = seed::user(&db, "reader").create().await;
    watchlist_upsert(&db.pool, user, drop, WatchStatus::Reading, true)
        .await
        .expect("watchlist");
    sync::upsert_mapping(&db.pool, drop, "anilist", "12345", MappingOrigin::Operator)
        .await
        .expect("mapping");

    merge_series(&db.pool, keep, drop, Some(user), "merged")
        .await
        .expect("merge");

    // The absorbed series is gone and its source now hangs off the survivor.
    let series_ids: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM series")
        .fetch_all(&db.pool)
        .await
        .expect("read series");
    assert_eq!(series_ids, vec![keep.as_uuid()]);
    let source_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM series_sources WHERE series_id = $1")
            .bind(keep.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("count sources");
    assert_eq!(source_count, 2, "both providers' sources re-parented");

    // The absorbed canonical title and its alternatives survive as alternative titles, which is
    // what keeps the next scan of `beta` attaching here instead of re-creating the series.
    let mut titles = list_series_titles(&db.pool, keep).await.expect("titles");
    titles.sort();
    assert_eq!(
        titles,
        vec!["Beruseruku", "Vinland Saga", "Vinrando Saga"],
        "the merged work must remain findable by its own titles"
    );

    let mut tags: Vec<String> = sqlx::query_scalar(
        "SELECT t.name FROM series_tags st JOIN tags t ON t.id = st.tag_id WHERE st.series_id = $1",
    )
    .bind(keep.as_uuid())
    .fetch_all(&db.pool)
    .await
    .expect("read tags");
    tags.sort();
    assert_eq!(tags, vec!["Action", "Historical"]);

    let mut authors: Vec<String> = sqlx::query_scalar(
        "SELECT a.name FROM series_authors sa JOIN authors a ON a.id = sa.author_id \
         WHERE sa.series_id = $1",
    )
    .bind(keep.as_uuid())
    .fetch_all(&db.pool)
    .await
    .expect("read authors");
    authors.sort();
    assert_eq!(authors, vec!["Kentaro Miura", "Makoto Yukimura"]);

    let watched: Vec<SeriesId> = watchlist_list(&db.pool, user)
        .await
        .expect("watchlist")
        .iter()
        .map(|e| e.series_id)
        .collect();
    assert_eq!(
        watched,
        vec![keep],
        "a user must not lose a series from their watchlist to an operator merge"
    );

    assert_eq!(
        sync::mapping_series_for_external(&db.pool, "anilist", "12345")
            .await
            .expect("mapping"),
        Some(keep),
        "the external mapping must follow, or the account silently stops syncing this work"
    );
}

/// A merge keeps the **furthest** read position when a user tracked both series, and drops a part
/// frontier the merged whole frontier has overtaken.
///
/// `ON CONFLICT DO UPDATE … GREATEST(...)` is all that stops an operator merge from losing reading
/// progress, and the direction is not symmetric: taking the *absorbed* row's value
/// unconditionally, or letting the insert lose to the existing row, both look right when only one
/// side has progress. Four users cover the four shapes: behind on the survivor, ahead on the
/// survivor, present on one side only, and a part frontier to reconcile.
///
/// The bug the last shape pins: a part-frontier `CASE` reading `whole >= floor(part) **AND**
/// part = 0` clears the frontier only when there is none, so merging whole `6` with part `4.5`
/// produces `(6, 4.5)`, which §A.1 (`floor(part) >= whole`) forbids. `covers` reads it correctly,
/// so nothing visible breaks, but a read model trusting the invariant would report "you are ahead
/// on 4.5". Every write path applies the same `floor(part) <= whole` rule.
#[tokio::test]
async fn merging_keeps_the_furthest_read_position() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0, 2.0, 3.0, 4.5, 6.0],
    )
    .await;
    let drop = ingest(
        &db,
        beta,
        &Seed {
            title: "Vinland Saga",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0, 2.0, 3.0, 4.5, 6.0],
    )
    .await;

    // Behind on the survivor, ahead on the series being absorbed.
    let behind = a_reader(&db, "behind", (keep, 1.0), (drop, 3.0, None)).await;
    // Ahead on the survivor, behind on the absorbed one: the other direction.
    let ahead = a_reader(&db, "ahead", (keep, 3.0), (drop, 1.0, None)).await;
    // Progress only on the absorbed series: the plain insert path.
    let only_absorbed = seed::user(&db, "onlyabsorbed").create().await;
    progress_set(&db.pool, only_absorbed, drop, 2.0)
        .await
        .expect("progress");
    // A part frontier on the absorbed series that stays ahead of the merged whole frontier: it is
    // genuine reading and must survive.
    let part_survives = a_reader(&db, "partsurvives", (keep, 3.0), (drop, 1.0, Some(4.5))).await;
    // The same shape, but the survivor's whole frontier *overtakes* the part. `(6, 4.5)`
    // is the §A.1 violation an `AND part = 0` guard cannot avoid.
    let part_is_stale = a_reader(&db, "partisstale", (keep, 6.0), (drop, 1.0, Some(4.5))).await;

    merge_series(&db.pool, keep, drop, None, "merged")
        .await
        .expect("merge");

    for (user, expected, why) in [
        (
            behind,
            (3.0, None),
            "the absorbed series' further position wins",
        ),
        (
            ahead,
            (3.0, None),
            "the survivor's further position is kept",
        ),
        (
            only_absorbed,
            (2.0, None),
            "progress with nothing to merge against",
        ),
        (
            part_survives,
            (3.0, Some(4.5)),
            "a part still ahead of the merged whole frontier is genuine reading",
        ),
        (
            part_is_stale,
            (6.0, None),
            "floor(4.5) <= 6, so the part frontier is stale and §A.1 requires it cleared",
        ),
    ] {
        let progress: ReadProgress = progress_get_full(&db.pool, user, keep)
            .await
            .expect("read progress")
            .expect("a progress row");
        assert_eq!(
            (
                progress.last_read_whole_number,
                progress.last_read_part_number
            ),
            expected,
            "{why}"
        );
        // Whatever the frontiers are, they must satisfy §A.1, the property a read model is
        // entitled to trust.
        if let Some(part) = progress.last_read_part_number {
            assert!(
                part.floor() > progress.last_read_whole_number,
                "§A.1: floor({part}) must be ahead of the whole frontier {} ({why})",
                progress.last_read_whole_number
            );
        }
        // And every chapter either side reads the same as `covers` says.
        assert!(
            progress.covers(1.0),
            "chapter 1 is read in every case ({why})"
        );
    }
}

/// A merge leaves no candidate naming the vanishing series, and refuses the two inputs that cannot
/// mean anything.
///
/// The property is "no orphan is left in the queue", and the mechanism is not the statement it
/// looks like: both of `merge_candidates`' series columns are `ON DELETE CASCADE`, so
/// `DELETE FROM series` **deletes** the rows, and the `UPDATE merge_candidates SET resolved = true`
/// ahead of it is belt-and-braces. `list_open_merge_candidates` inner-joins both sides, so a
/// surviving row pointing at a deleted series would *disappear from the queue* while staying open,
/// impossible to dismiss. Asserting the property, not the statement, keeps this true if the FK is
/// loosened.
///
/// A candidate naming only the *surviving* series is untouched: it is still a real question.
///
/// Merging a series into itself would run every union statement against one row and then delete it,
/// so the guard stops a mis-click from erasing a series outright. It is a `Conflict`, not a silent
/// no-op, so the console can say why.
#[expect(
    clippy::too_many_lines,
    reason = "one merge scenario asserted from several angles against a single seeded graph; \
              splitting it would re-seed a different graph per fragment and stop the \
              candidate-resolution and self-merge guards being observed on the same rows"
)]
#[tokio::test]
async fn merging_resolves_the_related_candidates_and_refuses_impossible_inputs() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(
        &db,
        alpha,
        &Seed {
            title: "Berserk",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;
    register_source_stub(&db.pool, beta, "/b/berserk", "Berserk", &always_ambiguous())
        .await
        .expect("register stub");
    let candidate = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list")[0]
        .clone();
    // The pair is stored in canonical id order, so which column holds the newly-created series
    // is an accident of the uuids. Whichever one is not the survivor is the one being absorbed.
    let drop = if candidate.series_id == keep {
        candidate.candidate_id
    } else {
        candidate.series_id
    };

    // A third series, so one candidate names only the survivor and must be left alone.
    let unrelated = ingest(
        &db,
        alpha,
        &Seed {
            title: "Vinland Saga",
            content_type: ContentType::Manga,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &[],
        },
        &[1.0],
    )
    .await;
    sqlx::query(
        "INSERT INTO merge_candidates (id, series_id, candidate_id, score, reason) \
         VALUES (gen_random_uuid(), $1, $2, 0.7, 'unrelated pair')",
    )
    .bind(keep.as_uuid())
    .bind(unrelated.as_uuid())
    .execute(&db.pool)
    .await
    .expect("seed an unrelated candidate");

    let actor = seed::user(&db, "operator").create().await;
    merge_series(&db.pool, keep, drop, Some(actor), "merged")
        .await
        .expect("merge");

    let open = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list");
    assert_eq!(
        open.len(),
        1,
        "the pair naming the survivor only is still a real question"
    );
    assert_eq!(open[0].candidate_id, unrelated);
    let orphans: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM merge_candidates mc \
         WHERE NOT EXISTS (SELECT 1 FROM series s WHERE s.id = mc.series_id) \
            OR NOT EXISTS (SELECT 1 FROM series s WHERE s.id = mc.candidate_id)",
    )
    .fetch_one(&db.pool)
    .await
    .expect("count orphans");
    assert_eq!(
        orphans, 0,
        "no candidate may name a series that no longer exists"
    );
    assert!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM merge_candidates WHERE id = $1")
            .bind(candidate.id)
            .fetch_one(&db.pool)
            .await
            .expect("count the merged pair's candidate")
            == 0,
        "the cascade removes it; the resolve UPDATE ahead of the DELETE is belt-and-braces"
    );

    let into_itself = merge_series(&db.pool, keep, keep, None, "merged").await;
    assert!(
        matches!(into_itself, Err(DbError::Conflict(_))),
        "{into_itself:?}"
    );
    let unknown = merge_series(&db.pool, keep, SeriesId::new(), None, "merged").await;
    assert!(matches!(unknown, Err(DbError::NotFound)), "{unknown:?}");
    // The refusals must be refusals, not partial work.
    let mut series_ids: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM series")
        .fetch_all(&db.pool)
        .await
        .expect("read series");
    series_ids.sort();
    let mut expected = vec![keep.as_uuid(), unrelated.as_uuid()];
    expected.sort();
    assert_eq!(series_ids, expected);
}

// ---------------------------------------------------------------------------
// The queue as a set of pairs, and the standing duplicate sweep
// ---------------------------------------------------------------------------

/// A `Seed` with nothing but a title, for the tests that only care about the title key.
const fn plain(title: &'static str) -> Seed {
    Seed {
        title,
        content_type: ContentType::Unknown,
        release_year: None,
        tags: &[],
        authors: &[],
        alt_titles: &[],
    }
}

/// Recording the same pair twice refreshes one row instead of adding a second, and does so in
/// either argument order.
///
/// The bug: a bare `INSERT` fails two ways at once. The same ambiguity observed twice inserts two
/// rows, so a queue of N rows is not N pairs, and `(A,B)` and `(B,A)` are two rows for one pair,
/// so nothing keyed on the pair (a unique index, a dismissal, the sweep's "have I seen this?"
/// check) can be relied on.
#[tokio::test]
async fn recording_a_pair_twice_refreshes_one_row_in_either_order() {
    use tankovault_db::repo::matching::{QueueOutcome, record_merge_candidate};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;

    assert_eq!(
        record_merge_candidate(&db.pool, a, b, 0.7, &["near_identical"], "first")
            .await
            .expect("record"),
        QueueOutcome::Added,
        "a new pair lengthens the queue"
    );
    assert_eq!(
        record_merge_candidate(&db.pool, b, a, 0.9, &["compact_identity"], "second")
            .await
            .expect("re-record reversed"),
        QueueOutcome::Refreshed,
        "the same pair the other way round is the same pair, re-scored rather than added"
    );
    assert_eq!(
        merge_candidate_count(&db).await,
        1,
        "one pair is one row, whichever order it arrives in"
    );

    let queued = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list");
    assert_eq!(queued.len(), 1);
    assert!((queued[0].score - 0.9).abs() < 1e-6, "{}", queued[0].score);
    assert_eq!(queued[0].signals, vec!["compact_identity".to_owned()]);
    assert_eq!(queued[0].reason.as_deref(), Some("second"));
}

/// **An operator's dismissal survives the next scan.**
///
/// The bug: dismissing marks the row resolved, but a later `record_merge_candidate` for the same
/// pair inserts a *fresh open row*, silently discarding "these are two different works" and
/// bringing the pair back every scan. The pair key and the upsert's `NOT resolved` guard make the
/// judgement durable; without either, the queue holds an open row again.
#[tokio::test]
async fn a_dismissed_pair_is_not_resurrected_by_a_later_observation() {
    use tankovault_db::repo::matching::{QueueOutcome, record_merge_candidate};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    record_merge_candidate(&db.pool, a, b, 0.7, &[], "seen")
        .await
        .expect("record");

    let operator = seed::user(&db, "operator").create().await;
    let id = list_open_merge_candidates(&db.pool, 10, 0.0)
        .await
        .expect("list")[0]
        .id;
    assert!(
        dismiss_merge_candidate(&db.pool, id, Some(operator))
            .await
            .expect("dismiss")
    );

    assert_eq!(
        record_merge_candidate(&db.pool, a, b, 0.95, &["compact_identity"], "seen again")
            .await
            .expect("re-record after dismissal"),
        QueueOutcome::Unchanged,
        "re-observing a dismissed pair must report that it changed nothing"
    );
    assert!(
        list_open_merge_candidates(&db.pool, 10, 0.0)
            .await
            .expect("list")
            .is_empty(),
        "a dismissed pair must stay dismissed"
    );
    assert_eq!(merge_candidate_count(&db).await, 1);
}

/// A series row that already exists, with no canonicalisation involved.
///
/// The sweep's subject is rows the matcher *did not* connect, and the matcher connects the obvious
/// cases at ingest, so building a duplicate through `ingest_series` produces none. This is what
/// the sweep meets: rows written under older normalisation, and rows that become recognisable
/// only once enrichment fills them in.
async fn insert_series_directly(db: &TestDb, title: &str) -> SeriesId {
    let id = SeriesId::new();
    sqlx::query("INSERT INTO series (id, canonical_title, normalized_title) VALUES ($1, $2, $3)")
        .bind(id.as_uuid())
        .bind(title)
        .bind(normalize_title(title))
        .execute(&db.pool)
        .await
        .expect("insert a series row directly");
    id
}

/// The standing sweep finds duplicates the create-time matcher never queued, and stops offering
/// pairs an operator has resolved.
///
/// `find_duplicate_pairs` blocks on the whitespace-insensitive title key. `Spy X Family` and
/// `Spyxfamily` have a trigram similarity of 0.5 and share no token, so without the compact rule
/// nothing at ingest connects them, and such duplicates sit in the catalogue without reaching the
/// review queue. The second row is inserted directly, since the matcher would attach it at
/// ingest, and the sweep handles rows written before it did.
#[tokio::test]
async fn the_duplicate_sweep_blocks_on_the_compact_title_key() {
    use tankovault_db::repo::matching::{find_duplicate_pairs, suppress_pair};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let spaced = ingest(&db, alpha, &plain("Spy X Family"), &[1.0]).await;
    let squashed = insert_series_directly(&db, "Spyxfamily").await;
    // An unrelated series, to prove the blocking predicate is an equality and not "everything".
    ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;

    assert_ne!(spaced, squashed);
    assert_eq!(merge_candidate_count(&db).await, 0, "nothing queued them");

    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    let expected = (spaced.min(squashed), spaced.max(squashed));
    assert_eq!(pairs, vec![expected], "exactly the one colliding pair");

    // An operator's decision removes it from the shortlist permanently. Without this the sweep
    // re-proposes every pair a human has already judged, every hour, forever.
    let operator = seed::user(&db, "operator").create().await;
    suppress_pair(&db.pool, squashed, spaced, Some(operator))
        .await
        .expect("suppress");
    assert!(
        find_duplicate_pairs(&db.pool, 50)
            .await
            .expect("pairs")
            .is_empty(),
        "a resolved pair must not be re-proposed"
    );
}

/// An alternative title on either side is enough to block a pair together.
///
/// The same work listed under its romaji name on one provider and its english name on another is
/// the commonest cross-provider duplicate there is, and the canonical titles share nothing.
#[tokio::test]
async fn the_duplicate_sweep_blocks_on_alternative_titles_too() {
    use tankovault_db::repo::matching::find_duplicate_pairs;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let english = ingest(
        &db,
        alpha,
        &Seed {
            title: "Solo Leveling",
            content_type: ContentType::Unknown,
            release_year: None,
            tags: &[],
            authors: &[],
            alt_titles: &["Na Honjaman Level Up"],
        },
        &[1.0],
    )
    .await;
    // Inserted directly: the alias rule attaches this at ingest, and the sweep's subject is rows
    // written before it did.
    let romaji = insert_series_directly(&db, "Na Honjaman Level Up").await;

    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert!(
        pairs.contains(&(english.min(romaji), english.max(romaji))),
        "a canonical title matching another series' synonym must be shortlisted, got {pairs:?}"
    );
}

/// Attaches an alternative title to a series that already exists.
async fn add_alt_title(db: &TestDb, series_id: SeriesId, title: &str) {
    sqlx::query("INSERT INTO series_titles (series_id, title, normalized) VALUES ($1, $2, $3)")
        .bind(series_id.as_uuid())
        .bind(title)
        .bind(normalize_title(title))
        .execute(&db.pool)
        .await
        .expect("insert an alternative title directly");
}

/// **A title key held by thousands of series does not make the shortlist quadratic.**
///
/// The bug: an adapter scraping a summary block's *labels* into `series_titles` makes thousands
/// of series answer to an alternative title such as `Status`. Blocking is an equality, which
/// bounds nothing: each such key is `n·(n-1)/2` pairs, pushing a byte-identical duplicate
/// millions of places down a list the sweep reads a few hundred of, where it is unreachable while
/// looking like a scoring problem.
#[tokio::test]
async fn an_over_shared_title_key_is_not_a_blocking_key() {
    use tankovault_db::repo::matching::find_duplicate_pairs;

    let db = TestDb::spawn().await;
    // Above MAX_KEY_FANOUT (16). Every canonical title is unique, so the clique can only come
    // from the shared alias.
    let clique: Vec<SeriesId> = {
        let mut ids = Vec::new();
        for i in 0..20 {
            let id = insert_series_directly(&db, &format!("Unrelated Work {i}")).await;
            add_alt_title(&db, id, "Status").await;
            ids.push(id);
        }
        ids
    };

    // A real duplicate hiding inside the clique: two of its members also share a title that
    // nothing else answers to.
    add_alt_title(&db, clique[3], "Kimi No Na Wa").await;
    add_alt_title(&db, clique[17], "Kimi No Na Wa").await;
    let genuine = (clique[3].min(clique[17]), clique[3].max(clique[17]));

    let pairs = find_duplicate_pairs(&db.pool, 500).await.expect("pairs");
    assert_eq!(
        pairs,
        vec![genuine],
        "only the selective key may block; `Status` would contribute 190 pairs here"
    );
}

/// **An over-shared alias key does not pull unrelated sources onto one series.**
///
/// The bug: with no fan-out ceiling on the create-time `series_titles` lookup, and an exact alias
/// hit read as identity, a junk key attracts a source, the attach files *that* source's aliases
/// under the same series, and the net widens with every attach, until one series holds hundreds of
/// sources of unrelated works. The sweep's blocking step refuses such keys
/// (`an_over_shared_title_key_is_not_a_blocking_key`); this is the same ceiling one stage earlier,
/// where the damage is done.
#[tokio::test]
async fn an_over_shared_alias_is_not_a_candidate_key() {
    use tankovault_db::repo::matching::find_candidates;

    let db = TestDb::spawn().await;
    // Above MAX_KEY_FANOUT (16), and the shape the comma-shredder produced: a sentence fragment
    // that dozens of unrelated works ended up answering to.
    for i in 0..20 {
        let id = insert_series_directly(&db, &format!("Unrelated Work {i}")).await;
        add_alt_title(&db, id, "A Prince").await;
    }
    let selective = insert_series_directly(&db, "The Silent Concubine").await;
    add_alt_title(&db, selective, "Silent Lover").await;

    let junk = find_candidates(&db.pool, &normalize_title("A Prince"), 50)
        .await
        .expect("candidate lookup");
    assert!(
        junk.is_empty(),
        "a key 20 series answer to identifies none of them, got {:?}",
        junk.iter().map(|c| &c.normalized_title).collect::<Vec<_>>()
    );

    let selective_hits = find_candidates(&db.pool, &normalize_title("Silent Lover"), 50)
        .await
        .expect("candidate lookup");
    assert!(
        selective_hits.iter().any(|c| c.series_id == selective),
        "the ceiling must not cost a key only one series holds, got {:?}",
        selective_hits
            .iter()
            .map(|c| &c.normalized_title)
            .collect::<Vec<_>>()
    );
}

/// **The new-pair shortlist does not re-offer the same prefix on every run.**
///
/// The bug: ordered by `(lo, hi)` with a `LIMIT` and excluding only pairs an operator *resolved*,
/// a pair queued for review stays open, comes back in the same prefix on the next run, and
/// displaces whatever sits behind it. The prefix never turns over, so anything past the budget
/// is unreachable however obvious a duplicate.
#[tokio::test]
async fn the_shortlist_does_not_re_offer_a_pair_it_has_already_recorded() {
    use tankovault_db::repo::matching::{
        QueueOutcome, find_duplicate_pairs, open_merge_pairs, record_merge_candidate,
    };

    let db = TestDb::spawn().await;
    let spaced = insert_series_directly(&db, "Spy X Family").await;
    let squashed = insert_series_directly(&db, "Spyxfamily").await;
    let pair = (spaced.min(squashed), spaced.max(squashed));

    assert_eq!(
        find_duplicate_pairs(&db.pool, 50).await.expect("pairs"),
        vec![pair]
    );

    assert_eq!(
        record_merge_candidate(&db.pool, spaced, squashed, 0.8, &["near_identical"], "test")
            .await
            .expect("queue"),
        QueueOutcome::Added,
    );
    assert!(
        find_duplicate_pairs(&db.pool, 50)
            .await
            .expect("pairs")
            .is_empty(),
        "an open pair is the requeue path's business, not the new-pair shortlist's"
    );
    assert_eq!(
        open_merge_pairs(&db.pool, 50).await.expect("open"),
        vec![pair],
        "and the requeue path must be the one still holding it"
    );
}

/// A scorer's `distinct` verdict keeps the pair out of the new-pair shortlist, stays revisitable,
/// and never overwrites an operator's dismissal.
///
/// The bug: a verdict that deletes the row, so a later sweep can reconsider the pair, is
/// invisible to `find_duplicate_pairs`, which re-offers the pair at once and, with the `LIMIT`,
/// stalls the shortlist. The three properties must hold together, and a naive "just record it"
/// breaks the last.
#[tokio::test]
async fn a_distinct_verdict_is_durable_revisitable_and_yields_to_an_operator() {
    use tankovault_db::repo::matching::{
        QueueOutcome, distinct_merge_pairs, find_duplicate_pairs, open_merge_pairs,
        record_distinct_pair, record_merge_candidate, suppress_pair,
    };

    let db = TestDb::spawn().await;
    let a = insert_series_directly(&db, "Kingdom of the Wind").await;
    let b = insert_series_directly(&db, "Kingdomofthewind").await;
    let pair = (a.min(b), a.max(b));

    // Nothing was open, so nothing was withdrawn.
    assert!(
        !record_distinct_pair(&db.pool, a, b, 0.4, &["near_identical"])
            .await
            .expect("record distinct"),
    );
    assert!(
        find_duplicate_pairs(&db.pool, 50)
            .await
            .expect("pairs")
            .is_empty(),
        "durable: the shortlist must not re-offer a pair it has already judged"
    );
    assert!(
        open_merge_pairs(&db.pool, 50)
            .await
            .expect("open")
            .is_empty(),
        "and it must not reach an operator, who has nothing to decide"
    );
    assert_eq!(
        distinct_merge_pairs(&db.pool, 50).await.expect("recheck"),
        vec![pair],
        "revisitable: the recheck rotation is where it lives now"
    );

    // Enrichment changes the evidence and the pair becomes reviewable again.
    assert_eq!(
        record_merge_candidate(&db.pool, a, b, 0.8, &["compact_identity"], "sweep")
            .await
            .expect("requeue"),
        QueueOutcome::Reopened,
        "a scorer-distinct row must be reopenable, and reported as lengthening the queue"
    );
    assert_eq!(
        open_merge_pairs(&db.pool, 50).await.expect("open"),
        vec![pair]
    );

    // An operator decides. That verdict outranks every later re-score.
    let operator = seed::user(&db, "operator").create().await;
    suppress_pair(&db.pool, a, b, Some(operator))
        .await
        .expect("dismiss");
    record_distinct_pair(&db.pool, a, b, 0.4, &["near_identical"])
        .await
        .expect("re-judge");
    assert!(
        record_merge_candidate(&db.pool, a, b, 0.9, &["compact_identity"], "sweep")
            .await
            .is_ok_and(|outcome| outcome == QueueOutcome::Unchanged),
        "a dismissal must survive both a re-judgement and a re-queue"
    );
    let outcome: String = sqlx::query_scalar("SELECT outcome FROM merge_candidates")
        .fetch_one(&db.pool)
        .await
        .expect("outcome");
    assert_eq!(outcome, "dismissed");
}

/// **A merge keeps the user data in four tables.**
///
/// The bug: `series_sync_overrides`, `sync_history`, `sync_remote_entries` and
/// `notification_dedup` all reference `series`, so leaving them unmoved lets the final
/// `DELETE FROM series` cascade them away. A user's per-series tracker exclusions and visible
/// sync history vanish, every remote entry matched to the absorbed series comes back *unmatched*
/// (the FK is `ON DELETE SET NULL`), and the lost notification suppression re-notifies every
/// watcher for chapters already announced. The sweep merges automatically, so this would happen
/// constantly.
#[tokio::test]
async fn a_merge_carries_the_sync_and_notification_state_across() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let keep = ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    let drop = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    let user = seed::user(&db, "reader").create().await;

    sqlx::query(
        "INSERT INTO series_sync_overrides (user_id, series_id, provider, excluded) \
         VALUES ($1, $2, 'anilist', true)",
    )
    .bind(user.as_uuid())
    .bind(drop.as_uuid())
    .execute(&db.pool)
    .await
    .expect("seed an exclusion");
    sqlx::query(
        "INSERT INTO sync_history (user_id, series_id, provider, action, detail) \
         VALUES ($1, $2, 'anilist', 'push', '{}'::jsonb)",
    )
    .bind(user.as_uuid())
    .bind(drop.as_uuid())
    .execute(&db.pool)
    .await
    .expect("seed history");
    sqlx::query(
        "INSERT INTO sync_remote_entries \
            (user_id, provider, external_id, title, status, updated_at, series_id) \
         VALUES ($1, 'anilist', 'ext-1', 'Vinland Saga', 'current', now(), $2)",
    )
    .bind(user.as_uuid())
    .bind(drop.as_uuid())
    .execute(&db.pool)
    .await
    .expect("seed a remote entry");
    sqlx::query(
        "INSERT INTO notification_dedup (user_id, series_id, chapter_number) VALUES ($1, $2, 12)",
    )
    .bind(user.as_uuid())
    .bind(drop.as_uuid())
    .execute(&db.pool)
    .await
    .expect("seed dedup");

    merge_series(&db.pool, keep, drop, Some(user), "merged")
        .await
        .expect("merge");

    let excluded: Option<bool> = sqlx::query_scalar(
        "SELECT excluded FROM series_sync_overrides WHERE user_id = $1 AND series_id = $2",
    )
    .bind(user.as_uuid())
    .bind(keep.as_uuid())
    .fetch_optional(&db.pool)
    .await
    .expect("read the exclusion");
    assert_eq!(
        excluded,
        Some(true),
        "a user's decision not to sync a series must survive the catalogue merging it"
    );

    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_history WHERE series_id = $1")
        .bind(keep.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("count history");
    assert_eq!(
        history, 1,
        "the user-visible sync log must move, not vanish"
    );

    let mapped: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT series_id FROM sync_remote_entries WHERE external_id = 'ext-1'")
            .fetch_one(&db.pool)
            .await
            .expect("read the remote entry");
    assert_eq!(
        mapped,
        Some(keep.as_uuid()),
        "an already-matched remote entry must be re-pointed, not orphaned back to unmatched"
    );

    let dedup: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notification_dedup WHERE series_id = $1")
            .bind(keep.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("count dedup");
    assert_eq!(
        dedup, 1,
        "notification suppression must move, or the merge re-announces old chapters"
    );
}

/// `tv_normalize_title`, the SQL twin the 0023 migration backfills with, must agree with
/// `tankovault_domain::normalize_title`, the authority.
///
/// The migration cannot call the Rust function and stored keys cannot wait for a re-scan, so the
/// twin exists; this keeps it a twin, not a diverging second implementation. Every case below is
/// a rule both must implement identically.
#[tokio::test]
async fn the_sql_normalizer_agrees_with_the_rust_one() {
    let db = TestDb::spawn().await;
    let corpus = [
        // The reported failure: an apostrophe joins a word, in every spelling.
        "Sorry but I\u{2019}m not Yuri",
        "Sorry But Im Not Yuri",
        "The Witch's Tears Become Poison",
        "God-Tier Extra\u{2019}s Ultimate Guide",
        // Combining marks and dotted capital I.
        "\u{0130}stanbul",
        "Be\u{0301}rserk",
        "B\u{e9}rserk",
        // Full-width forms, as a Japanese input method emits them.
        "\u{ff33}\u{ff30}\u{ff39}\u{d7}\u{ff26}\u{ff21}\u{ff2d}\u{ff29}\u{ff2c}\u{ff39}",
        "\u{ff36}\u{ff2f}\u{ff2c}\u{ff0e}\u{ff11}\u{ff12}",
        // Multi-letter folds, an ampersand, and the noise-word fallback.
        "Stra\u{df}e",
        "Strasse",
        "\u{c6}on",
        "Ao & Haru",
        "Tom&Jerry",
        "Solo Leveling Manhwa",
        "Berserk (Official Scan)",
        "Manga",
        "   ",
        "Re:Zero  -  Starting Life!",
        // Scripts the catch-all arm must keep verbatim.
        "\u{30ef}\u{30f3}\u{30d4}\u{30fc}\u{30b9}",
        "\u{b098} \u{d63c}\u{c790}\u{b9cc} \u{b808}\u{bca8}\u{c5c5}",
        "\u{14c}oku",
    ];
    for title in corpus {
        let sql: String = sqlx::query_scalar("SELECT tv_normalize_title($1)")
            .bind(title)
            .fetch_one(&db.pool)
            .await
            .expect("call tv_normalize_title");
        assert_eq!(
            sql,
            normalize_title(title),
            "SQL and Rust normalizers disagree on {title:?}"
        );
    }
}

/// Rebuilding the keys is the authoritative repair, and it is safe to run twice.
///
/// The normalized title is written once, at creation, so a change to the normalization rules
/// leaves the whole catalogue on the old keys until this runs. The second run asserting zero
/// updates makes it an operator-safe button, not a one-shot migration.
#[tokio::test]
async fn rebuilding_the_keys_is_idempotent_and_repairs_a_stale_key() {
    use tankovault_db::repo::matching::rebuild_normalized_keys;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let series = ingest(&db, alpha, &plain("Sorry but I\u{2019}m not Yuri"), &[1.0]).await;

    // Simulate a row written under the previous rules, where an apostrophe was a separator.
    sqlx::query("UPDATE series SET normalized_title = 'sorry but i m not yuri' WHERE id = $1")
        .bind(series.as_uuid())
        .execute(&db.pool)
        .await
        .expect("stale the key");

    let first = rebuild_normalized_keys(&db.pool, normalize_title)
        .await
        .expect("rebuild");
    assert_eq!(first.series_updated, 1, "{first:?}");

    let key: String = sqlx::query_scalar("SELECT normalized_title FROM series WHERE id = $1")
        .bind(series.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("read the key");
    assert_eq!(key, "sorry but im not yuri");

    let second = rebuild_normalized_keys(&db.pool, normalize_title)
        .await
        .expect("rebuild again");
    assert_eq!(second.series_updated, 0, "a second pass must write nothing");
    assert_eq!(second.titles_updated, 0);
    assert_eq!(second.series_scanned, first.series_scanned);
}

/// A rewritten alternative title keeps its origin. The rewrite is an insert and a delete, and
/// the insert once left `origin` to its `'adapter'` default, so every `AniList` or merge title
/// whose key changed lost the provenance a cleanup targets it by.
#[tokio::test]
async fn rebuilding_the_keys_keeps_an_alternative_titles_origin() {
    use tankovault_db::repo::matching::rebuild_normalized_keys;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let series = ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    sqlx::query(
        "INSERT INTO series_titles (series_id, title, normalized, origin) \
         VALUES ($1, 'Kenpuu Denki', 'a key from older rules', 'anilist')",
    )
    .bind(series.as_uuid())
    .execute(&db.pool)
    .await
    .expect("stale anilist title");

    let report = rebuild_normalized_keys(&db.pool, normalize_title)
        .await
        .expect("rebuild");
    assert_eq!(report.titles_updated, 1, "{report:?}");

    let origin: String = sqlx::query_scalar(
        "SELECT origin FROM series_titles WHERE series_id = $1 AND normalized = $2",
    )
    .bind(series.as_uuid())
    .bind(normalize_title("Kenpuu Denki"))
    .fetch_one(&db.pool)
    .await
    .expect("the rewritten title");
    assert_eq!(origin, "anilist");
}

// ---------------------------------------------------------------------------
// Merges: the alias map, and the guard on `merge_series` itself
// ---------------------------------------------------------------------------

/// Three distinct works, so a merge in these tests is never also a *match*: the point under test
/// is what the merge moves, not what the canonicaliser would decide.
const BERSERK: Seed = Seed {
    title: "Berserk",
    content_type: ContentType::Manga,
    release_year: Some(1989),
    tags: &["Action"],
    authors: &["Kentaro Miura"],
    alt_titles: &[],
};
const VINLAND: Seed = Seed {
    title: "Vinland Saga",
    content_type: ContentType::Manga,
    release_year: Some(2005),
    tags: &["Historical"],
    authors: &["Makoto Yukimura"],
    alt_titles: &[],
};
const MONSTER: Seed = Seed {
    title: "Monster",
    content_type: ContentType::Manga,
    release_year: Some(1994),
    tags: &["Psychological"],
    authors: &["Naoki Urasawa"],
    alt_titles: &[],
};

/// What [`merge_series`] does with one column that points at a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handling {
    /// Re-pointed, unioned or resolved onto the survivor inside the merge transaction.
    Folded,
    /// Deliberately allowed to vanish with the absorbed row. The string is *why*, a reason
    /// somebody has to write down, which is the point of the distinction.
    Cascades(&'static str),
}

/// Every column that points at `series(id)`, and what the merge does with it.
///
/// This is the hand-maintained half of
/// [`every_column_pointing_at_a_series_is_folded_or_deliberately_cascaded`]; the schema is the
/// other half. Adding a table with a `series_id` and nothing else makes that test fail until
/// somebody decides which of these two this row is.
const SERIES_REFERENCES: &[(&str, &str, Handling)] = &[
    ("series_titles", "series_id", Handling::Folded),
    ("series_tags", "series_id", Handling::Folded),
    ("series_authors", "series_id", Handling::Folded),
    ("series_sources", "series_id", Handling::Folded),
    ("watchlist_entries", "series_id", Handling::Folded),
    ("read_progress", "series_id", Handling::Folded),
    ("notification_dedup", "series_id", Handling::Folded),
    ("sync_mappings", "series_id", Handling::Folded),
    ("sync_remote_entries", "series_id", Handling::Folded),
    ("series_sync_overrides", "series_id", Handling::Folded),
    ("sync_conflicts", "series_id", Handling::Folded),
    ("sync_history", "series_id", Handling::Folded),
    ("merge_candidates", "series_id", Handling::Folded),
    ("merge_candidates", "candidate_id", Handling::Folded),
    ("series_merges", "survivor_id", Handling::Folded),
    // The recommendation model. Every one of these is *derived*, reproduced by a rebuild from
    // `series` and its link tables, so losing the absorbed series' rows is the mechanism: the
    // cascade makes a merged series unreachable from the index in the transaction that deletes
    // it, not at the next build.
    //
    // What is *not* automatic is the survivor, which absorbed the loser's tags and authors and
    // therefore needs re-embedding. `merge_series` queues it; see `rec_repair_queue` below.
    (
        "series_features",
        "series_id",
        Handling::Cascades(
            "derived from the series' tags, authors and scalars; the survivor is queued for re-extraction",
        ),
    ),
    (
        "series_embedding",
        "series_id",
        Handling::Cascades(
            "derived from series_features; the cascade is what makes a merged series unreachable from the ANN index immediately",
        ),
    ),
    (
        "series_prior",
        "series_id",
        Handling::Cascades(
            "derived appeal signals, recomputed for the whole catalogue by every build",
        ),
    ),
    (
        "series_cooccurrence",
        "series_id",
        Handling::Cascades(
            "derived from reader lists; re-aggregated wholesale. Re-pointing would violate the series_id <> other_id CHECK for a (loser, survivor) pair and double-count support for every pair both shared",
        ),
    ),
    (
        "series_cooccurrence",
        "other_id",
        Handling::Cascades("the other half of the same pair; see series_cooccurrence.series_id"),
    ),
    ("rec_repair_queue", "series_id", Handling::Folded),
    (
        "series_browse",
        "series_id",
        Handling::Cascades(
            "a projection of the series row itself; the merge's source and tag moves fire the triggers that recompute the survivor's row, and the absorbed series' row goes with it",
        ),
    ),
    (
        "watchlist_unread",
        "series_id",
        Handling::Cascades(
            "derived per watchlist entry and cascades with it; the merge's own watchlist, progress and source moves fire the triggers that recompute the survivor's rows",
        ),
    ),
    // The reader model. Affinity is derived from the watchlist and read progress, both folded a
    // few statements earlier, so re-pointing it by hand would let the derived rows diverge from
    // their source. `merge_series` marks the affected profiles stale, and they are recomputed
    // from the folded truth.
    (
        "user_series_affinity",
        "series_id",
        Handling::Cascades(
            "derived from watchlist_entries and read_progress, which are folded; affected taste profiles are marked stale and recomputed",
        ),
    ),
    // The one table here that holds a *decision*, not a derivation.
    ("recommendation_feedback", "series_id", Handling::Folded),
    // The decision journals. `sync_decisions.series_id` is `ON DELETE SET NULL`, not a cascade,
    // since a journal a deletion can erase is not one, but the merge re-points it anyway: a record
    // detached from its series survives and stops being findable.
    ("sync_decisions", "series_id", Handling::Folded),
    ("sync_match_blocks", "series_id", Handling::Folded),
];

/// `user_taste_profile.seeds` is a `uuid[]`, invisible to the enumeration above: no foreign key,
/// and not named like a series id.
///
/// A deliberate blind spot: the array is a *cache* of the top of the affinity ordering,
/// `merge_series` marks every affected profile stale, and a stale profile is rebuilt before it is
/// next read, so a dangling id never reaches a reader.
///
/// Recorded so the next array of series ids gets the same decision on purpose. An array *not*
/// rebuilt on staleness would need a real answer, which is why the item model's neighbours are
/// not arrays (`docs/RECOMMENDATIONS.md` §5.2).
const _ARRAY_COLUMNS_ARE_NOT_ENUMERATED: () = ();

/// **The guard on `merge_series`.**
///
/// `merge_series` is one long transaction that hand-folds every table holding a `series_id` and
/// then deletes the absorbed row. Nothing in the type system relates that list to the schema, so
/// a new table silently loses its rows on the next merge, since a cascade and a deliberate
/// decision produce identical output. The duplicate sweep merges without an operator, so that
/// would happen constantly.
///
/// The test enumerates the schema two ways, every foreign key onto `series(id)` and every column
/// *named* like a series id (which catches a table that forgot the key), and requires each to be
/// classified. It asserts that somebody thought about it, not behaviour.
#[tokio::test]
async fn every_column_pointing_at_a_series_is_folded_or_deliberately_cascaded() {
    let db = TestDb::spawn().await;

    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT c.conrelid::regclass::text, a.attname \
           FROM pg_constraint c \
           JOIN unnest(c.conkey) AS k(attnum) ON true \
           JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.attnum \
          WHERE c.contype = 'f' AND c.confrelid = 'series'::regclass \
         UNION \
         SELECT table_name, column_name \
           FROM information_schema.columns \
          WHERE table_schema = 'public' AND column_name LIKE '%series_id%'",
    )
    .fetch_all(&db.pool)
    .await
    .expect("enumerate the columns that point at a series");

    let classified: std::collections::BTreeSet<(&str, &str)> = SERIES_REFERENCES
        .iter()
        .map(|(table, column, _)| (*table, *column))
        .collect();
    let live: std::collections::BTreeSet<(String, String)> = rows.into_iter().collect();

    let unclassified: Vec<&(String, String)> = live
        .iter()
        .filter(|(table, column)| !classified.contains(&(table.as_str(), column.as_str())))
        .collect();
    assert!(
        unclassified.is_empty(),
        "these columns point at a series and nothing says what a merge does with them: \
         {unclassified:?}\n\
         Add each to `SERIES_REFERENCES` as `Handling::Folded` — and fold it in `merge_series` \
         — or as `Handling::Cascades(reason)` if losing the rows with the absorbed series is \
         genuinely correct. See docs/RECOMMENDATIONS.md §9.4."
    );

    let stale: Vec<(&str, &str)> = SERIES_REFERENCES
        .iter()
        .map(|(table, column, _)| (*table, *column))
        .filter(|(table, column)| !live.contains(&((*table).to_owned(), (*column).to_owned())))
        .collect();
    assert!(
        stale.is_empty(),
        "`SERIES_REFERENCES` classifies columns the schema no longer has: {stale:?}. \
         Delete the rows; a classification that matches nothing hides the next real one."
    );

    // `series_merges.merged_id` is deliberately in neither list: it names a deleted row, the
    // purpose of the table, so it can carry no foreign key. Asserted, since a migration "fixing"
    // the missing key would make every merge fail on its own forwarding record.
    let merged_id_has_fk: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_constraint c \
                          JOIN unnest(c.conkey) AS k(attnum) ON true \
                          JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.attnum \
                         WHERE c.contype = 'f' AND c.conrelid = 'series_merges'::regclass \
                           AND a.attname = 'merged_id')",
    )
    .fetch_one(&db.pool)
    .await
    .expect("inspect series_merges");
    assert!(
        !merged_id_has_fk,
        "`series_merges.merged_id` must NOT reference `series(id)`: it names the row the merge \
         just deleted, so a foreign key there makes every merge fail."
    );
}

/// A merge records where the series went.
///
/// Without a forwarding record in `series_merges`, every merged id is a hard 404 for bookmarks,
/// shared links, external references and any client holding a stale id, and the duplicate sweep
/// merges continuously.
#[tokio::test]
async fn a_merge_records_where_the_series_went() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    merge_series(&db.pool, keep, drop, None, "merged")
        .await
        .expect("merge");

    assert_eq!(
        resolve_merged_series(&db.pool, drop)
            .await
            .expect("resolve"),
        Some(keep),
        "the absorbed id must forward to the survivor"
    );
    assert_eq!(
        resolve_merged_series(&db.pool, keep)
            .await
            .expect("resolve"),
        None,
        "a live series has no forwarding address"
    );
}

/// **Path compression: the alias map stays one hop deep.**
///
/// Merge B into C after A was already merged into B, and A must resolve straight to C. If
/// `merge_series` only inserted its own row, A would still point at B, an id that no longer
/// exists, and resolution would need a recursive walk that is slower and can spin on a cycle. The
/// compression is one `UPDATE`; this test says it happened.
#[tokio::test]
async fn merging_a_survivor_repoints_the_aliases_that_pointed_at_it() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let gamma = seed::provider(&db, "gamma").create().await;

    let a = ingest(&db, alpha, &VINLAND, &[1.0]).await;
    let b = ingest(&db, beta, &BERSERK, &[1.0]).await;
    let c = ingest(&db, gamma, &MONSTER, &[1.0]).await;

    merge_series(&db.pool, b, a, None, "merged")
        .await
        .expect("merge a into b");
    merge_series(&db.pool, c, b, None, "merged")
        .await
        .expect("merge b into c");

    assert_eq!(
        resolve_merged_series(&db.pool, a).await.expect("resolve a"),
        Some(c),
        "A was merged into B and B into C, so A must resolve directly to C in one hop"
    );
    assert_eq!(
        resolve_merged_series(&db.pool, b).await.expect("resolve b"),
        Some(c)
    );

    // The batch form is what the request path uses, and it must agree with the single lookup.
    let mut batch = resolve_merged_series_batch(&db.pool, &[a, b, c])
        .await
        .expect("batch resolve");
    batch.sort_by_key(|(from, _)| from.as_uuid());
    let mut expected = vec![(a, c), (b, c)];
    expected.sort_by_key(|(from, _)| from.as_uuid());
    assert_eq!(
        batch, expected,
        "the batch form must resolve exactly the ids that moved, and no others"
    );
}

// ---------------------------------------------------------------------------
// The undo journal: a merge that can be taken back
// ---------------------------------------------------------------------------

/// A merge and its revert leave the database byte-identical to how it started.
///
/// The assertion the undo journal exists for, made by *comparing the database to itself*, not a
/// list of tables: a per-table assertion goes stale when someone adds a table, the failure
/// `every_column_pointing_at_a_series_is_folded_or_deliberately_cascaded` catches on the forward
/// path. Here the risk runs backwards, a table the merge folds and the revert does not restore,
/// and only the whole-content check cannot rot.
///
/// The fixture is chosen so every shape of change in the journal is exercised at once:
///
/// - a row only the **absorbed** series had (a second reader's watchlist entry, its own source),
/// - a row only the **survivor** had (the first reader's watchlist entry),
/// - a row **both** had at the same key, where the merge overwrote the survivor's value with
///   `GREATEST` (the first reader's progress, 5.0 against 9.0), the one case a
///   `RETURNING`-based journal cannot reconstruct,
/// - and a title present on both sides, so the union insert has something to skip and the revert
///   has something it must *not* delete.
#[tokio::test]
async fn a_merge_and_its_revert_leave_the_database_exactly_as_it_was() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0, 2.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    let reader = seed::user(&db, "reader").create().await;
    let other = seed::user(&db, "other").create().await;

    // Both sides, same reader, different frontiers: the merge keeps the further one, so the
    // survivor's row is *overwritten*, not created.
    watchlist_upsert(&db.pool, reader, keep, WatchStatus::Reading, true)
        .await
        .expect("survivor watchlist");
    progress_set(&db.pool, reader, keep, 5.0)
        .await
        .expect("survivor progress");
    progress_set(&db.pool, reader, drop, 9.0)
        .await
        .expect("absorbed progress");
    // A row only the absorbed series has, so the revert has something to move back off the
    // survivor entirely, not merely restore.
    watchlist_upsert(&db.pool, other, drop, WatchStatus::Completed, false)
        .await
        .expect("absorbed watchlist");
    sync::upsert_mapping(&db.pool, drop, "anilist", "12345", MappingOrigin::Operator)
        .await
        .expect("mapping");
    // A title the survivor already answers to, so the union insert skips it and the revert must
    // not take it away.
    sqlx::query(
        "INSERT INTO series_titles (series_id, title, normalized) \
         VALUES ($1, $2, $3), ($4, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(keep.as_uuid())
    .bind("Shared Alias")
    .bind(normalize_title("Shared Alias"))
    .bind(drop.as_uuid())
    .execute(&db.pool)
    .await
    .expect("shared alias");

    let before = snapshot(&db).await;

    let undo = merge_series(&db.pool, keep, drop, Some(reader), "auto_merged")
        .await
        .expect("merge");

    // Sanity: the merge really did something, or the comparison below proves nothing.
    let after_merge = snapshot(&db).await;
    assert_ne!(before, after_merge, "the merge must have changed something");
    assert!(
        undo.row_count() > 0,
        "the journal must carry the rows it will put back"
    );

    revert_merge(&db.pool, &undo).await.expect("revert");

    let after_revert = snapshot(&db).await;
    for (table, rows) in &before {
        assert_eq!(
            after_revert.get(table),
            Some(rows),
            "`{table}` differs after a merge and its revert"
        );
    }
    assert_eq!(before, after_revert, "the revert must restore everything");
}

/// **A merge keeps the trusted origin of a tracker id both sides carry, and a revert undoes it.**
///
/// The survivor's `unknown` mapping won the conflict over the absorbed side's `operator` mapping
/// for the same `AniList` id, and the trusted row was deleted with the absorbed series, so the
/// merged series stopped counting as id-verified.
#[tokio::test]
async fn a_merge_keeps_a_trusted_origin_for_the_same_tracker_id() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;
    sync::upsert_mapping(&db.pool, keep, "anilist", "12345", MappingOrigin::Unknown)
        .await
        .expect("survivor mapping");
    sync::upsert_mapping(&db.pool, drop, "anilist", "12345", MappingOrigin::Operator)
        .await
        .expect("absorbed mapping");
    let before = snapshot(&db).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let origin: String = sqlx::query_scalar(
        "SELECT origin FROM sync_mappings WHERE series_id = $1 AND provider = 'anilist'",
    )
    .bind(keep.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("origin");
    assert_eq!(origin, "operator");

    revert_merge(&db.pool, &undo).await.expect("revert");
    assert_eq!(
        before,
        snapshot(&db).await,
        "the revert must restore the origin"
    );
}

/// The absorbed series comes back under its **original id**, not a new one.
///
/// Every bookmark, external mapping and shared link names an id. A revert that re-created the
/// series under a fresh id would restore the data and break exactly the references the merge
/// broke, the harm the feature exists to undo.
#[tokio::test]
async fn a_revert_restores_the_original_id_and_removes_the_forwarding_address() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    assert_eq!(
        resolve_merged_series(&db.pool, drop)
            .await
            .expect("resolve"),
        Some(keep),
        "sanity: the merge left a forwarding address"
    );

    revert_merge(&db.pool, &undo).await.expect("revert");

    let live: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM series WHERE id = $1)")
        .bind(drop.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("check the restored series");
    assert!(
        live,
        "the absorbed series must exist again under its own id"
    );
    assert_eq!(
        resolve_merged_series(&db.pool, drop)
            .await
            .expect("resolve"),
        None,
        "a restored series must not still forward to the survivor"
    );
}

/// Reverting twice is refused, not half-applied.
///
/// The journal re-inserts rows and re-points ids, so it is not idempotent: applied to a restored
/// database it would fail partway on a primary key. Refusing on the live id makes that a clean
/// 409.
#[tokio::test]
async fn a_second_revert_is_refused() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    revert_merge(&db.pool, &undo).await.expect("first revert");

    let again = revert_merge(&db.pool, &undo).await;
    assert!(
        matches!(again, Err(DbError::Conflict(_))),
        "a second revert must be a conflict, not a partial re-application: {again:?}"
    );
}

/// Every row of every table a revert is expected to restore, as text, keyed by table.
///
/// Read through `to_jsonb` so the comparison is over *values*, not a hand-written column list,
/// the reason the journal itself round-trips through the composite type.
/// Sorted inside each table so two equal sets compare equal regardless of physical row order,
/// which changes freely when a row is deleted and re-inserted.
///
/// # What this deliberately does not cover
///
/// The `Handling::Cascades` tables are the recommender's *derived* rows: the merge lets them go
/// with the absorbed series and the revert re-queues both series for a rebuild, since
/// re-deriving is the only way to be sure they agree with the restored truth. Asserting they came
/// back would assert the wrong thing.
///
/// `rec_repair_queue` is excluded for the opposite reason: it is a work queue, not state. The
/// merge enqueues the survivor and the revert enqueues both, and neither can un-request a rebuild
/// that has already been asked for.
async fn snapshot(db: &TestDb) -> std::collections::BTreeMap<String, Vec<String>> {
    // Derived from `SERIES_REFERENCES`, not listed again, so a table classified as folded
    // there is compared here without this function changing. Plus the series row itself and the
    // forwarding map, which that list does not name.
    let mut tables: std::collections::BTreeSet<&str> = SERIES_REFERENCES
        .iter()
        .filter(|(table, _, handling)| {
            matches!(handling, Handling::Folded) && *table != "rec_repair_queue"
        })
        .map(|(table, _, _)| *table)
        .collect();
    tables.insert("series");
    tables.insert("series_merges");

    let mut out = std::collections::BTreeMap::new();
    for table in tables {
        // `AssertSqlSafe` because the interpolated name is a `&'static str` from
        // `SERIES_REFERENCES`, not anything a caller supplies.
        let mut rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(t)::text FROM {table} t"
        )))
        .fetch_all(&db.pool)
        .await
        .unwrap_or_else(|e| panic!("snapshot {table}: {e}"));
        rows.sort_unstable();
        out.insert(table.to_owned(), rows);
    }
    out
}

// ---------------------------------------------------------------------------
// The sweep's batched writes
// ---------------------------------------------------------------------------

/// Canonical key for a pair, so an assertion does not depend on argument order.
fn pair_key(a: SeriesId, b: SeriesId) -> (SeriesId, SeriesId) {
    (a.min(b), a.max(b))
}

/// **Each pair in a batched queue write must be judged against its own prior state.**
///
/// The sweep writes a run's review verdicts in one statement, and its `prior` CTE reads
/// `merge_candidates` in the same statement as the upsert that changes it. That is only correct
/// because a data-modifying CTE sees the snapshot taken at statement start; read after the write
/// instead, or join against the upsert's `RETURNING`, and every pair in the batch comes back
/// `refreshed`, the one outcome reporting that the queue did not grow. The console's queue
/// arithmetic (`queued + reopened - withdrawn`) is computed from these.
#[tokio::test]
async fn a_batched_queue_write_judges_each_pair_against_its_own_prior_state() {
    use tankovault_db::repo::matching::{
        NewMergeCandidate, QueueOutcome, record_distinct_pair, record_merge_candidate,
        record_merge_candidates, suppress_pair,
    };

    let db = TestDb::spawn().await;
    let operator = seed::user(&db, "operator").create().await;

    // One pair in each of the four states the upsert distinguishes.
    let mut pairs = Vec::new();
    for name in ["Fresh", "Open", "Judged", "Dismissed"] {
        let a = insert_series_directly(&db, &format!("{name} Work")).await;
        let b = insert_series_directly(&db, &format!("{name}work")).await;
        pairs.push((a, b));
    }
    let (fresh, open, judged, dismissed) = (pairs[0], pairs[1], pairs[2], pairs[3]);

    record_merge_candidate(&db.pool, open.0, open.1, 0.7, &[], "already open")
        .await
        .expect("seed an open row");
    record_distinct_pair(&db.pool, judged.0, judged.1, 0.3, &[])
        .await
        .expect("seed a scorer-distinct row");
    suppress_pair(&db.pool, dismissed.0, dismissed.1, Some(operator))
        .await
        .expect("seed an operator dismissal");

    let signals = ["compact_identity"];
    let batch: Vec<NewMergeCandidate<'_>> = pairs
        .iter()
        .map(|pair| NewMergeCandidate {
            pair: *pair,
            score: 0.9,
            signals: &signals,
            reason: "duplicate sweep",
        })
        .collect();
    let outcomes: std::collections::HashMap<_, _> = record_merge_candidates(&db.pool, &batch)
        .await
        .expect("batched queue write")
        .into_iter()
        .map(|(a, b, outcome)| (pair_key(a, b), outcome))
        .collect();

    assert_eq!(outcomes.len(), 4, "one row out per row in: {outcomes:?}");
    assert_eq!(
        outcomes.get(&pair_key(fresh.0, fresh.1)),
        Some(&QueueOutcome::Added),
    );
    assert_eq!(
        outcomes.get(&pair_key(open.0, open.1)),
        Some(&QueueOutcome::Refreshed),
        "an open row is re-scored in place and does not lengthen the queue",
    );
    assert_eq!(
        outcomes.get(&pair_key(judged.0, judged.1)),
        Some(&QueueOutcome::Reopened),
        "a scorer-distinct row comes back, and that does lengthen the queue",
    );
    assert_eq!(
        outcomes.get(&pair_key(dismissed.0, dismissed.1)),
        Some(&QueueOutcome::Unchanged),
        "an operator's dismissal survives a batch exactly as it survives a single write",
    );

    // And the dismissal is still dismissed, not merely reported as untouched.
    let outcome: String = sqlx::query_scalar(
        "SELECT outcome FROM merge_candidates WHERE series_id = $1 AND candidate_id = $2",
    )
    .bind(dismissed.0.min(dismissed.1).as_uuid())
    .bind(dismissed.0.max(dismissed.1).as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("the dismissed row");
    assert_eq!(outcome, "dismissed");
}

/// **A batched write must survive a series merged away while the batch was being judged.**
///
/// Both id columns are `REFERENCES series(id)`, and the sweep judges a whole shortlist against
/// facts loaded up front before writing the verdicts in one statement, so a series absorbed
/// meanwhile, by the sweep's own merge or an operator, leaves a verdict naming a deleted row. The
/// bug: Postgres rejects the whole statement (`insert or update on table "merge_candidates"
/// violates foreign key constraint "merge_candidates_candidate_id_fkey"`), failing the sweep and
/// losing every other verdict in the batch.
#[tokio::test]
async fn a_batched_write_drops_a_pair_whose_series_has_been_merged_away() {
    use tankovault_db::repo::matching::{
        DistinctVerdict, NewMergeCandidate, record_distinct_pairs, record_merge_candidates,
    };

    let db = TestDb::spawn().await;
    let survivor = insert_series_directly(&db, "Survivor Work").await;
    let live = insert_series_directly(&db, "Live Work").await;
    let absorbed = insert_series_directly(&db, "Absorbed Work").await;

    // What the sweep does to itself: the shortlist was judged, then one of its series stopped
    // existing.
    merge_series(&db.pool, survivor, absorbed, None, "auto_merged")
        .await
        .expect("absorb one side of a judged pair");

    let signals = ["compact_identity"];
    let queued = record_merge_candidates(
        &db.pool,
        &[
            NewMergeCandidate {
                pair: (live, absorbed),
                score: 0.9,
                signals: &signals,
                reason: "duplicate sweep",
            },
            NewMergeCandidate {
                pair: (survivor, live),
                score: 0.8,
                signals: &signals,
                reason: "duplicate sweep",
            },
        ],
    )
    .await
    .expect("the vanished pair must not fail the batch");
    assert_eq!(
        queued
            .iter()
            .map(|(a, b, _)| pair_key(*a, *b))
            .collect::<Vec<_>>(),
        vec![pair_key(survivor, live)],
        "the pair naming a series that no longer exists is dropped, the rest is written",
    );

    let judged = record_distinct_pairs(
        &db.pool,
        &[
            DistinctVerdict {
                pair: (live, absorbed),
                score: 0.2,
                signals: &signals,
            },
            DistinctVerdict {
                pair: (survivor, live),
                score: 0.1,
                signals: &signals,
            },
        ],
    )
    .await
    .expect("the distinct batch carries the same guard");
    assert_eq!(
        judged.iter().map(|(pair, _)| *pair).collect::<Vec<_>>(),
        vec![pair_key(survivor, live)],
    );
}

/// **A batched distinct verdict must report, per pair, whether it closed an open row.**
///
/// `withdrawn` is how a sweep reports the review queue shrinking and it is derived from this flag
/// alone. The batch has the same statement-snapshot hazard as the review batch, plus one of its
/// own: an operator's `dismissed` must not be written over, and an unconditional upsert would
/// quietly re-judge every pair a human had already decided.
#[tokio::test]
async fn a_batched_distinct_verdict_reports_what_it_closed_and_spares_a_dismissal() {
    use tankovault_db::repo::matching::{
        DistinctVerdict, distinct_merge_pairs, record_distinct_pairs, record_merge_candidate,
        suppress_pair,
    };

    let db = TestDb::spawn().await;
    let operator = seed::user(&db, "operator").create().await;

    let mut pairs = Vec::new();
    for name in ["Unseen", "Queued", "Settled"] {
        let a = insert_series_directly(&db, &format!("{name} Title")).await;
        let b = insert_series_directly(&db, &format!("{name}title")).await;
        pairs.push((a, b));
    }
    let (unseen, queued, settled) = (pairs[0], pairs[1], pairs[2]);

    record_merge_candidate(&db.pool, queued.0, queued.1, 0.8, &[], "open for review")
        .await
        .expect("seed an open row");
    suppress_pair(&db.pool, settled.0, settled.1, Some(operator))
        .await
        .expect("seed an operator dismissal");

    let signals = ["near_identical"];
    let batch: Vec<DistinctVerdict<'_>> = pairs
        .iter()
        .map(|pair| DistinctVerdict {
            pair: *pair,
            score: 0.2,
            signals: &signals,
        })
        .collect();
    let closed: std::collections::HashMap<_, _> = record_distinct_pairs(&db.pool, &batch)
        .await
        .expect("batched distinct write")
        .into_iter()
        .map(|((a, b), was_open)| (pair_key(a, b), was_open))
        .collect();

    assert_eq!(closed.len(), 3, "one row out per row in: {closed:?}");
    assert_eq!(
        closed.get(&pair_key(unseen.0, unseen.1)),
        Some(&false),
        "nothing was open, so nothing was withdrawn",
    );
    assert_eq!(
        closed.get(&pair_key(queued.0, queued.1)),
        Some(&true),
        "this one closed an open row, which is what `withdrawn` counts",
    );
    assert_eq!(
        closed.get(&pair_key(settled.0, settled.1)),
        Some(&false),
        "a dismissal was already resolved, so it closed nothing",
    );

    // The dismissal keeps its outcome and stays out of the recheck rotation; the two the scorer
    // judged are in it.
    let outcome: String = sqlx::query_scalar(
        "SELECT outcome FROM merge_candidates WHERE series_id = $1 AND candidate_id = $2",
    )
    .bind(settled.0.min(settled.1).as_uuid())
    .bind(settled.0.max(settled.1).as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("the dismissed row");
    assert_eq!(outcome, "dismissed");

    let recheck = distinct_merge_pairs(&db.pool, 50).await.expect("recheck");
    assert_eq!(
        recheck.len(),
        2,
        "only the scorer's verdicts rotate: {recheck:?}"
    );
    assert!(!recheck.contains(&pair_key(settled.0, settled.1)));
}

/// **Flagging a merge that was never reverted must not fail on the absorbed series.**
///
/// Flagging suppresses the pair by writing a dismissed `merge_candidates` row, whose two id
/// columns are foreign keys into `series`. After an unreverted merge one of the pair no longer
/// exists, so the bug is the flag failing with
/// `violates foreign key constraint "merge_candidates_candidate_id_fkey"`. Suppressing nothing is
/// correct: the sweep shortlists live series only, so a pair that cannot recur needs no
/// suppression.
#[tokio::test]
async fn flagging_an_unreverted_merge_records_the_flag_without_the_absorbed_series() {
    use tankovault_db::repo::matching::{
        MergeDecisionFilter, NewMergeDecision, flag_merge_decision, list_merge_decisions,
        record_merge_decisions,
    };

    let db = TestDb::spawn().await;
    let operator = seed::user(&db, "operator").create().await;
    let survivor = insert_series_directly(&db, "Vinland Saga").await;
    let absorbed = insert_series_directly(&db, "Vinlandsaga").await;

    let empty = serde_json::json!({});
    let ids = record_merge_decisions(
        &db.pool,
        &[NewMergeDecision {
            sweep_id: None,
            trigger: "sweep_new",
            actor: None,
            pair: (survivor, absorbed),
            titles: ("Vinland Saga", "Vinlandsaga"),
            verdict: "auto",
            reason: "compact_identity",
            blocked_by: &[],
            outcome: "merged",
            survivor_id: Some(survivor),
            absorbed_id: Some(absorbed),
            score: 1.0,
            base_score: 0.9,
            signals: &["compact_identity"],
            terms: &empty,
            evidence: &empty,
            policy: &empty,
            undo: None,
        }],
    )
    .await
    .expect("journal the merge");

    merge_series(&db.pool, survivor, absorbed, None, "auto_merged")
        .await
        .expect("the merge the decision records");

    assert!(
        flag_merge_decision(&db.pool, ids[0], Some(operator), "wrong pair")
            .await
            .expect("flagging must not fail on the series the merge deleted"),
    );

    let rows = list_merge_decisions(&db.pool, &MergeDecisionFilter::default(), 10, 0)
        .await
        .expect("read the journal");
    assert!(
        rows.first().is_some_and(|row| row.flagged_at.is_some()),
        "the flag itself is what the operator asked for and it must be recorded",
    );
}

/// **The decision journal's batch insert must round-trip its arrays and its documents.**
///
/// A run's review and distinct decisions travel as one `jsonb` document, unpacked by
/// `jsonb_to_recordset` against an explicit column list, two of them `text[]` and three `jsonb`.
/// A wrong type there yields NULL or an empty array instead of failing, so `signals`,
/// `blocked_by` and the itemised score would arrive empty, and they are what an operator reads to
/// decide whether an automatic merge was justified.
#[tokio::test]
async fn the_decision_journal_batch_round_trips_arrays_and_documents() {
    use tankovault_db::repo::matching::{
        MergeDecisionFilter, NewMergeDecision, list_merge_decisions, record_merge_decisions,
    };

    let db = TestDb::spawn().await;
    let left = insert_series_directly(&db, "Spy X Family").await;
    let right = insert_series_directly(&db, "Spyxfamily").await;
    let low = insert_series_directly(&db, "Vinland Saga").await;
    let high = insert_series_directly(&db, "Vinlandsaga").await;

    let sweep_id = uuid::Uuid::now_v7();
    let terms = serde_json::json!([{ "rule": "base_similarity", "delta": 0.5, "detail": null }]);
    let evidence = serde_json::json!({ "trigram_similarity": 0.42 });
    let policy = serde_json::json!({ "auto_merge": 0.95 });

    let decisions = vec![
        NewMergeDecision {
            sweep_id: Some(sweep_id),
            trigger: "sweep_new",
            actor: None,
            pair: (left, right),
            titles: ("Spy X Family", "Spyxfamily"),
            verdict: "review",
            reason: "below_auto_merge_threshold",
            blocked_by: &["author_conflict", "year_conflict"],
            outcome: "queued",
            survivor_id: None,
            absorbed_id: None,
            score: 0.87,
            base_score: 0.5,
            signals: &["compact_identity", "shared_author"],
            terms: &terms,
            evidence: &evidence,
            policy: &policy,
            undo: None,
        },
        NewMergeDecision {
            sweep_id: Some(sweep_id),
            trigger: "sweep_recheck",
            actor: None,
            // Deliberately the higher id first: the writer puts the pair in canonical order, and
            // each title has to travel with its own id when it does.
            pair: (low.max(high), low.min(high)),
            titles: ("higher", "lower"),
            verdict: "distinct",
            reason: "no_structural_identity",
            blocked_by: &[],
            outcome: "withdrawn",
            survivor_id: None,
            absorbed_id: None,
            score: 0.1,
            base_score: 0.1,
            signals: &[],
            terms: &terms,
            evidence: &evidence,
            policy: &policy,
            undo: None,
        },
    ];

    let ids = record_merge_decisions(&db.pool, &decisions)
        .await
        .expect("batched journal write");
    assert_eq!(ids.len(), 2, "one id per decision, in order");

    let rows = list_merge_decisions(&db.pool, &MergeDecisionFilter::default(), 10, 0)
        .await
        .expect("read the journal");
    assert_eq!(rows.len(), 2);

    let queued = rows
        .iter()
        .find(|r| r.outcome == "queued")
        .expect("the review decision");
    assert_eq!(queued.sweep_id, Some(sweep_id));
    assert_eq!(queued.trigger, "sweep_new");
    assert_eq!(
        queued.signals,
        vec!["compact_identity".to_owned(), "shared_author".to_owned()],
        "an empty signal list is the silent failure this pins",
    );
    assert_eq!(
        queued.blocked_by,
        vec!["author_conflict".to_owned(), "year_conflict".to_owned()],
    );
    assert_eq!(queued.terms, terms);
    assert_eq!(queued.evidence, evidence);
    assert_eq!(queued.policy, policy);
    assert!(
        (queued.score - 0.87).abs() < 1e-6,
        "score: {}",
        queued.score
    );
    assert_eq!(queued.left_id, left.min(right));
    assert_eq!(queued.right_id, left.max(right));

    // The pair handed over higher-id-first is stored lower-id-first, and the titles followed.
    let withdrawn = rows
        .iter()
        .find(|r| r.outcome == "withdrawn")
        .expect("the distinct decision");
    assert_eq!(withdrawn.left_id, low.min(high));
    assert_eq!(withdrawn.right_id, low.max(high));
    assert_eq!(
        withdrawn.left_title, "lower",
        "the lower id's title must be the one stored against it",
    );
    assert_eq!(withdrawn.right_title, "higher");
    assert_eq!(withdrawn.signals, Vec::<String>::new());
    assert_eq!(withdrawn.blocked_by, Vec::<String>::new());
}

/// **A batch must refuse two entries naming one pair instead of sending them to the database.**
///
/// `ON CONFLICT DO UPDATE` cannot touch the same row twice in one statement, and Postgres raises
/// a cardinality violation, so the bug is a whole sweep's queue write failing on a driver error,
/// taking the run's counts with it. Rejecting it in the caller names the problem.
#[tokio::test]
async fn a_batch_refuses_the_same_pair_twice() {
    use tankovault_db::repo::matching::{NewMergeCandidate, record_merge_candidates};

    let db = TestDb::spawn().await;
    let a = insert_series_directly(&db, "Berserk").await;
    let b = insert_series_directly(&db, "Berserk!").await;

    let signals: [&str; 0] = [];
    // The same pair written both ways round: canonical ordering makes them one row.
    let batch = [
        NewMergeCandidate {
            pair: (a, b),
            score: 0.9,
            signals: &signals,
            reason: "first",
        },
        NewMergeCandidate {
            pair: (b, a),
            score: 0.8,
            signals: &signals,
            reason: "second",
        },
    ];

    assert!(
        matches!(
            record_merge_candidates(&db.pool, &batch).await,
            Err(DbError::Conflict(_))
        ),
        "a duplicated pair is a caller error, not a driver error",
    );
}

/// **Reading the journal must survive a decision that carries an undo journal.**
///
/// The bug: sizing each segment with `jsonb_array_length(e.v)`, guarded by
/// `jsonb_typeof(e.v) = 'array'` in the same `WHERE`. Postgres orders one qual's clauses by cost
/// and can plan the guard *behind* the call it guards, so the statement dies with
/// `cannot get array length of a non-array` on the journal's `version`, and every console page
/// holding a merged decision 500s. Every other test here journals `undo: None`, the one shape the
/// broken expression can read.
#[tokio::test]
async fn the_journal_lists_a_decision_that_carries_an_undo() {
    use tankovault_db::repo::matching::{
        MergeDecisionFilter, NewMergeDecision, list_merge_decisions, record_merge_decisions,
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let reader = seed::user(&db, "reader").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0, 2.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    // Rows the merge moves, so the journal carries segments of more than one size.
    watchlist_upsert(&db.pool, reader, drop, WatchStatus::Reading, true)
        .await
        .expect("absorbed watchlist");
    progress_set(&db.pool, reader, drop, 1.0)
        .await
        .expect("absorbed progress");

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    assert!(undo.row_count() > 0, "sanity: the journal carries rows");

    let empty = serde_json::json!({});
    record_merge_decisions(
        &db.pool,
        &[NewMergeDecision {
            sweep_id: None,
            trigger: "sweep_new",
            actor: None,
            pair: (keep, drop),
            titles: (BERSERK.title, VINLAND.title),
            verdict: "auto",
            reason: "compact_identity",
            blocked_by: &[],
            outcome: "merged",
            survivor_id: Some(keep),
            absorbed_id: Some(drop),
            score: 1.0,
            base_score: 0.9,
            signals: &["compact_identity"],
            terms: &empty,
            evidence: &empty,
            policy: &empty,
            undo: Some(&undo),
        }],
    )
    .await
    .expect("journal the merge");

    let rows = list_merge_decisions(&db.pool, &MergeDecisionFilter::default(), 10, 0)
        .await
        .expect("a journal page holding an undo must be readable");
    let row = rows.first().expect("the merge decision");
    assert!(row.revertible, "an unspent journal is revertible");
    assert!(
        row.undo_rows >= i64::try_from(undo.row_count()).expect("row count fits"),
        "undo_rows counts every array segment: {} < {}",
        row.undo_rows,
        undo.row_count(),
    );
    assert_eq!(
        row.undo_breakdown.iter().map(|s| s.rows).sum::<i64>(),
        row.undo_rows,
        "the itemisation must account for the total it is itemising",
    );
    assert!(
        row.undo_breakdown.iter().all(|s| s.rows > 0),
        "empty segments are dropped rather than listed at zero",
    );
    assert!(
        row.undo_breakdown
            .windows(2)
            .all(|w| w[0].rows >= w[1].rows),
        "largest segment first",
    );

    // The same page read through the filter the console opens on.
    let revertible = list_merge_decisions(
        &db.pool,
        &MergeDecisionFilter {
            revertible_only: true,
            ..MergeDecisionFilter::default()
        },
        10,
        0,
    )
    .await
    .expect("the revertible filter is the console's default view");
    assert_eq!(revertible.len(), 1);
}

// ---------------------------------------------------------------------------
// Reverting: the half that is not the merge's inverse
// ---------------------------------------------------------------------------

/// A source filed under a series it does not belong to, carrying `titled` as its provider title.
///
/// Ingested through the real path so it carries real chapters, then re-parented: the shape an
/// alias over-attach leaves behind, which no journal records.
///
/// `seed` must be a title nothing else in the fixture matches, which the assertion below keeps
/// true: seeded with the *shared* title, the canonicaliser attaches it to one of the pair, and
/// this helper re-parents and deletes a series under the test.
async fn plant_stray(
    db: &TestDb,
    provider_id: ProviderId,
    seed: &Seed,
    chapters: &[f64],
    titled: &str,
    onto: SeriesId,
) {
    let own = ingest(db, provider_id, seed, chapters).await;
    assert_ne!(
        own, onto,
        "the stray must start life as a series of its own"
    );
    sqlx::query(
        "UPDATE series_sources SET series_id = $1, provider_title = $2 WHERE series_id = $3",
    )
    .bind(onto.as_uuid())
    .bind(titled)
    .bind(own.as_uuid())
    .execute(&db.pool)
    .await
    .expect("re-parent the stray source");
    sqlx::query("DELETE FROM series WHERE id = $1")
        .bind(own.as_uuid())
        .execute(&db.pool)
        .await
        .expect("drop the emptied row");
}

/// Journal one merge as the sweep would, and hand back the decision id a revert names.
async fn journal_merge(
    db: &TestDb,
    pair: (SeriesId, SeriesId),
    undo: &tankovault_db::repo::matching::MergeUndo,
) -> uuid::Uuid {
    use tankovault_db::repo::matching::{NewMergeDecision, record_merge_decisions};
    let empty = serde_json::json!({});
    let ids = record_merge_decisions(
        &db.pool,
        &[NewMergeDecision {
            sweep_id: None,
            trigger: "sweep_new",
            actor: None,
            pair,
            titles: ("left", "right"),
            verdict: "auto",
            reason: "structural_identity_above_threshold",
            blocked_by: &[],
            outcome: "merged",
            survivor_id: Some(pair.0),
            absorbed_id: Some(pair.1),
            score: 1.0,
            base_score: 0.75,
            signals: &["alias_identity"],
            terms: &empty,
            evidence: &empty,
            policy: &empty,
            undo: Some(undo),
        }],
    )
    .await
    .expect("journal the merge");
    *ids.first().expect("one decision id")
}

/// How many chapters a series reaches through its sources.
async fn chapter_count(db: &TestDb, series_id: SeriesId) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM chapters c JOIN series_sources ss ON ss.id = c.series_source_id \
          WHERE ss.series_id = $1",
    )
    .bind(series_id.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("count chapters")
}

/// **An unmerge must take back the sources the shared name attracted, not only the merge's rows.**
///
/// The reported case: an operator unmerges a pair and the wrong chapters are still on the page.
/// The merge moved nothing, since an earlier over-attach had hollowed out the absorbed row, so
/// the exact inverse is a no-op over chapters, which hang off `series_sources`, not `series`. The
/// survivor answers to the other work's name and holds the sources that name pulled in, and an
/// inverse-only revert leaves both in place. Suppressing the pair binds only the duplicate sweep,
/// while the create-time attach path reads `series_titles`.
#[tokio::test]
async fn an_unmerge_returns_the_sources_the_shared_name_attracted() {
    use tankovault_db::repo::matching::revert_merge_decision;

    // The name both rows answer to: the absorbed one because it is that work, the survivor
    // because absorbing a source files the source's own titles under it.
    const GHOST: &str = "Star Armor Soul General";
    const KEEP: Seed = Seed {
        title: "Berserk",
        content_type: ContentType::Manhua,
        release_year: Some(2023),
        tags: &["Action"],
        authors: &["Joooker"],
        alt_titles: &[GHOST],
    };
    const DROP: Seed = Seed {
        title: "Vinland Saga",
        content_type: ContentType::Manhua,
        release_year: Some(2021),
        tags: &["Action"],
        authors: &["Joooker"],
        alt_titles: &[GHOST],
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let gamma = seed::provider(&db, "gamma").create().await;

    let keep = ingest(&db, alpha, &KEEP, &[1.0, 2.0]).await;
    let drop = ingest(&db, beta, &DROP, &[1.0]).await;
    plant_stray(&db, gamma, &MONSTER, &[1.0, 2.0, 3.0], GHOST, keep).await;

    assert_eq!(
        chapter_count(&db, keep).await,
        5,
        "sanity: the survivor holds its own two chapters and the stray's three",
    );

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;

    let Reverted::Merge(_, cleaned) =
        revert_merge_decision(&db.pool, decision, None, "different works")
            .await
            .expect("revert")
    else {
        panic!("a merge decision reverts as a merge")
    };

    assert_eq!(
        cleaned.sources_returned, 1,
        "the stray source is the one the shared name attracted",
    );
    assert_eq!(
        cleaned.chapters_returned, 3,
        "its chapters travel with it, and are what the operator was complaining about",
    );
    assert_eq!(
        chapter_count(&db, keep).await,
        2,
        "the survivor keeps only its own chapters",
    );
    assert_eq!(
        chapter_count(&db, drop).await,
        4,
        "the restored series gets its own chapter back plus the stray's three",
    );
}

/// **An unmerge must not leave a reader pinned to a source it moved to the other series.**
///
/// The disentangle step re-parents sources by title without looking at `watchlist_entries`, so
/// a survivor's reader pinned to one of them (by hand, or by the phantom-twin prune) ended up
/// following the restored series' chapters from the survivor's watchlist entry.
#[tokio::test]
async fn an_unmerge_clears_pins_on_the_sources_it_returns() {
    use tankovault_db::repo::matching::revert_merge_decision;

    const GHOST: &str = "Star Armor Soul General";
    const KEEP: Seed = Seed {
        title: "Berserk",
        content_type: ContentType::Manhua,
        release_year: Some(2023),
        tags: &["Action"],
        authors: &["Joooker"],
        alt_titles: &[GHOST],
    };
    const DROP: Seed = Seed {
        title: "Vinland Saga",
        content_type: ContentType::Manhua,
        release_year: Some(2021),
        tags: &["Action"],
        authors: &["Joooker"],
        alt_titles: &[GHOST],
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let gamma = seed::provider(&db, "gamma").create().await;
    let keep = ingest(&db, alpha, &KEEP, &[1.0]).await;
    let drop = ingest(&db, beta, &DROP, &[1.0]).await;
    plant_stray(&db, gamma, &MONSTER, &[1.0], GHOST, keep).await;
    let stray: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM series_sources WHERE series_id = $1 AND provider_id = $2",
    )
    .bind(keep.as_uuid())
    .bind(gamma.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("stray source");
    let reader = seed::user(&db, "reader").create().await;
    sqlx::query(
        "INSERT INTO watchlist_entries (user_id, series_id, notify, pinned_source_id) \
         VALUES ($1, $2, true, $3)",
    )
    .bind(reader.as_uuid())
    .bind(keep.as_uuid())
    .bind(stray)
    .execute(&db.pool)
    .await
    .expect("pinned watchlist entry");

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;
    let Reverted::Merge(_, cleaned) =
        revert_merge_decision(&db.pool, decision, None, "different works")
            .await
            .expect("revert")
    else {
        panic!("a merge decision reverts as a merge")
    };
    assert_eq!(cleaned.sources_returned, 1, "sanity: the stray moved");

    let pin: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT pinned_source_id FROM watchlist_entries WHERE user_id = $1 AND series_id = $2",
    )
    .bind(reader.as_uuid())
    .bind(keep.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("entry");
    assert_eq!(
        pin, None,
        "the pin must not follow the source to the restored series"
    );
}

/// **An unmerge must take the shared name off the survivor, or the next scan re-attaches.**
///
/// Suppressing the pair stops only the *duplicate sweep* re-proposing it. `find_candidates`, the
/// create-time path a scan runs through, searches `series_titles` and ignores
/// `merge_candidates`, so a shared alias left on the survivor re-files the same source under it on
/// the next scan. The restored series keeps its own copy, as the row the revert vindicated.
#[tokio::test]
async fn an_unmerge_takes_the_shared_name_off_the_survivor_only() {
    use tankovault_db::repo::matching::revert_merge_decision;

    const SHARED: &str = "Star Armor Soul General";
    const KEEP: Seed = Seed {
        title: "Berserk",
        content_type: ContentType::Manga,
        release_year: Some(1989),
        tags: &["Action"],
        authors: &["Kentaro Miura"],
        alt_titles: &[SHARED],
    };
    const DROP: Seed = Seed {
        title: "Vinland Saga",
        content_type: ContentType::Manga,
        release_year: Some(2005),
        tags: &["Historical"],
        authors: &["Makoto Yukimura"],
        alt_titles: &[SHARED],
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &KEEP, &[1.0]).await;
    let drop = ingest(&db, beta, &DROP, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;

    let Reverted::Merge(_, cleaned) =
        revert_merge_decision(&db.pool, decision, None, "different works")
            .await
            .expect("revert")
    else {
        panic!("a merge decision reverts as a merge")
    };

    assert_eq!(cleaned.titles_removed, 1, "the shared alias, and only it");
    let survivor_titles = list_series_titles(&db.pool, keep).await.expect("titles");
    assert!(
        !survivor_titles.iter().any(|t| t == SHARED),
        "the survivor must stop answering to the other work's name: {survivor_titles:?}",
    );
    let restored_titles = list_series_titles(&db.pool, drop).await.expect("titles");
    assert!(
        restored_titles.iter().any(|t| t == SHARED),
        "the restored series keeps its own name: {restored_titles:?}",
    );

    // The scan path is the one this is protecting, so ask it directly.
    let candidates = find_candidates(&db.pool, &normalize_title(SHARED), 10)
        .await
        .expect("candidates");
    assert!(
        !candidates.iter().any(|c| c.series_id == keep),
        "a scan of the shared name must no longer reach the survivor",
    );
}

/// **A revert must never strip a series of its own canonical title.**
///
/// Two rows colliding on a canonical title are a same-name case, not alias contamination, and the
/// rule that removes shared names would otherwise take the survivor's own, leaving a live series
/// answering to nothing and unreachable by any later scan. The sources named after it stay too,
/// indistinguishable from the survivor's own by the only evidence this step uses.
#[tokio::test]
async fn an_unmerge_never_takes_the_survivors_own_title() {
    use tankovault_db::repo::matching::revert_merge_decision;

    const KEEP: Seed = Seed {
        title: "Berserk",
        content_type: ContentType::Manga,
        release_year: Some(1989),
        tags: &["Action"],
        authors: &["Kentaro Miura"],
        alt_titles: &[],
    };
    // The absorbed row answers to the survivor's canonical title as an alternative of its own.
    const DROP: Seed = Seed {
        title: "Vinland Saga",
        content_type: ContentType::Manga,
        release_year: Some(2005),
        tags: &["Historical"],
        authors: &["Makoto Yukimura"],
        alt_titles: &[KEEP.title],
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &KEEP, &[1.0, 2.0]).await;
    let drop = ingest(&db, beta, &DROP, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;

    let Reverted::Merge(_, cleaned) =
        revert_merge_decision(&db.pool, decision, None, "different works")
            .await
            .expect("revert")
    else {
        panic!("a merge decision reverts as a merge")
    };

    assert!(
        cleaned.is_empty(),
        "the only shared name is the survivor's own, which is never taken: {cleaned:?}",
    );
    let normalized: String =
        sqlx::query_scalar("SELECT normalized_title FROM series WHERE id = $1")
            .bind(keep.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("the survivor still has its key");
    assert_eq!(normalized, normalize_title(KEEP.title));
    assert_eq!(
        chapter_count(&db, keep).await,
        2,
        "and keeps the sources named after it",
    );
}

/// **A pair that shares no name is disentangled by doing nothing at all.**
///
/// The common case, and the one that must stay a pure inverse: two rows merged on their canonical
/// titles agreeing have no alias to take back, and a revert that removed or moved anything here
/// would be destroying rows on no evidence.
#[tokio::test]
async fn an_unmerge_of_an_unrelated_pair_changes_nothing_extra() {
    use tankovault_db::repo::matching::revert_merge_decision;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0, 2.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;

    let Reverted::Merge(_, cleaned) = revert_merge_decision(&db.pool, decision, None, "precaution")
        .await
        .expect("revert")
    else {
        panic!("a merge decision reverts as a merge")
    };

    assert!(
        cleaned.is_empty(),
        "nothing shared, nothing taken: {cleaned:?}"
    );
    assert_eq!(chapter_count(&db, keep).await, 2);
    assert_eq!(chapter_count(&db, drop).await, 1);
}

/// **A failed revert must leave the decision unreverted, not half-applied.**
///
/// The bug: stamping after a committed revert lets a failure between them leave a restored
/// catalogue with the decision still marked revertible, and the retry dies on the live absorbed
/// id with no way forward but SQL. One transaction makes the retry work; this pins the
/// observable half, that a second revert is refused and the first one's stamp is there.
#[tokio::test]
async fn an_unmerge_is_stamped_and_refuses_a_second() {
    use tankovault_db::repo::matching::{
        MergeDecisionFilter, list_merge_decisions, revert_merge_decision,
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let keep = ingest(&db, alpha, &BERSERK, &[1.0]).await;
    let drop = ingest(&db, beta, &VINLAND, &[1.0]).await;

    let undo = merge_series(&db.pool, keep, drop, None, "auto_merged")
        .await
        .expect("merge");
    let decision = journal_merge(&db, (keep, drop), &undo).await;

    revert_merge_decision(&db.pool, decision, None, "different works")
        .await
        .expect("first revert");
    let again = revert_merge_decision(&db.pool, decision, None, "again").await;
    assert!(
        matches!(again, Err(DbError::Conflict(_))),
        "a second revert must be a clean conflict: {again:?}",
    );

    let rows = list_merge_decisions(&db.pool, &MergeDecisionFilter::default(), 10, 0)
        .await
        .expect("journal");
    let row = rows.first().expect("the decision");
    assert!(row.reverted_at.is_some(), "the revert is stamped");
    assert!(!row.revertible, "and is no longer offered");
}

/// **Every merge must be reachable, not just the newest page of them.**
///
/// The bug: applying the lenses and search to one fetched page makes older merges unreachable,
/// and a "why merged" link naming one opens a different merge. The filters run in the statement,
/// a decision resolves by id, and paging is stable over a sweep batch sharing one `decided_at`.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "every filter asserted against one seeded batch; the tied timestamp is the fixture"
)]
async fn the_merge_journal_filters_searches_pages_and_resolves_by_id_in_the_statement() {
    use tankovault_db::repo::matching::{
        MergeDecisionFilter, NewMergeDecision, get_merge_decision, list_merge_decisions,
        record_merge_decisions,
    };

    let db = TestDb::spawn().await;
    let pct = insert_series_directly(&db, "100% Club").await;
    let pct_alias = insert_series_directly(&db, "100 Percent Club").await;
    let blue = insert_series_directly(&db, "Blue Lock").await;
    let blue_alias = insert_series_directly(&db, "Bluelock").await;
    let thousand = insert_series_directly(&db, "1000 Club").await;
    let thousand_alias = insert_series_directly(&db, "Thousand Club").await;

    let empty = serde_json::json!({});
    let merged = |trigger, pair, titles| NewMergeDecision {
        sweep_id: None,
        trigger,
        actor: None,
        pair,
        titles,
        verdict: "auto",
        reason: "compact_identity",
        blocked_by: &[],
        outcome: "merged",
        survivor_id: Some(pair.0),
        absorbed_id: Some(pair.1),
        score: 1.0,
        base_score: 0.9,
        signals: &[],
        terms: &empty,
        evidence: &empty,
        policy: &empty,
        undo: None,
    };
    // One batch, one transaction, so all three share a `decided_at`.
    let ids = record_merge_decisions(
        &db.pool,
        &[
            merged(
                "sweep_new",
                (pct, pct_alias),
                ("100% Club", "100 Percent Club"),
            ),
            merged("operator", (blue, blue_alias), ("Blue Lock", "Bluelock")),
            merged(
                "sweep_recheck",
                (thousand, thousand_alias),
                ("1000 Club", "Thousand Club"),
            ),
        ],
    )
    .await
    .expect("journal the merges");
    sqlx::query("UPDATE merge_decisions SET reverted_at = now(), undo = '{}' WHERE id = $1")
        .bind(ids[2])
        .execute(&db.pool)
        .await
        .expect("mark one reverted");

    let list = |filter: MergeDecisionFilter, limit, offset| {
        let pool = db.pool.clone();
        async move {
            list_merge_decisions(&pool, &filter, limit, offset)
                .await
                .expect("read the journal")
                .into_iter()
                .map(|row| row.id)
                .collect::<Vec<_>>()
        }
    };
    let search = |text: &str| MergeDecisionFilter {
        search: Some(text.to_owned()),
        ..MergeDecisionFilter::default()
    };

    let mut paged = Vec::new();
    for offset in 0..3 {
        paged.extend(list(MergeDecisionFilter::default(), 1, offset).await);
    }
    paged.sort_unstable();
    let mut all = ids.clone();
    all.sort_unstable();
    assert_eq!(
        paged, all,
        "one-row pages over a tied timestamp visit every row once"
    );

    assert_eq!(
        list(search("100%"), 10, 0).await,
        vec![ids[0]],
        "`%` is literal"
    );
    assert!(
        list(search("10_0"), 10, 0).await.is_empty(),
        "`_` is literal, not a one-character wildcard",
    );
    assert_eq!(list(search("  bluelock "), 10, 0).await, vec![ids[1]]);
    assert_eq!(
        list(search(&thousand_alias.as_uuid().to_string()), 10, 0).await,
        vec![ids[2]],
        "an absorbed series id finds the merge that absorbed it",
    );
    assert_eq!(list(search(&ids[1].to_string()), 10, 0).await, vec![ids[1]]);
    assert_eq!(
        list(search("   "), 10, 0).await.len(),
        3,
        "blank is no filter"
    );

    let operator = MergeDecisionFilter {
        trigger: Some("operator".to_owned()),
        ..MergeDecisionFilter::default()
    };
    assert_eq!(list(operator, 10, 0).await, vec![ids[1]]);
    let reverted = MergeDecisionFilter {
        reverted_only: true,
        ..MergeDecisionFilter::default()
    };
    assert_eq!(list(reverted, 10, 0).await, vec![ids[2]]);

    let one = get_merge_decision(&db.pool, ids[0]).await.expect("by id");
    assert_eq!(one.id, ids[0]);
    assert!([one.left_title, one.right_title].contains(&"100% Club".to_owned()));
    assert!(matches!(
        get_merge_decision(&db.pool, uuid::Uuid::now_v7()).await,
        Err(DbError::NotFound)
    ));
}

/// Sets an `AniList` mapping on a series directly.
async fn map_anilist(db: &TestDb, series_id: SeriesId, external_id: &str) {
    sqlx::query(
        "INSERT INTO sync_mappings (series_id, provider, external_id) VALUES ($1, 'anilist', $2)",
    )
    .bind(series_id.as_uuid())
    .bind(external_id)
    .execute(&db.pool)
    .await
    .expect("map to anilist");
}

/// **A sourceless copy pairs with its sourced twin, however many copies the title has.**
///
/// Production held 23,500 series with no source, 22,696 of them with a sourced series of the same
/// title, in `AniList` clusters of 17–256 copies (`docs/MATCHING_OVERHAUL.md` §2). Those clusters
/// are above `MAX_KEY_FANOUT`, so the ordinary shortlist refused them and they never merged. The
/// twin shortlist ignores the cap, takes one twin per orphan (the most-sourced), and still refuses
/// a pair whose `AniList` ids disagree.
#[tokio::test]
async fn every_orphan_copy_pairs_with_its_sourced_twin() {
    use tankovault_db::repo::matching::find_orphan_twins;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let twin = ingest(&db, alpha, &plain("Skeleton Soldier"), &[1.0]).await;
    seed::series(&db, beta, "Skeleton Soldier")
        .source_path("/beta/skeleton-soldier")
        .ingest()
        .await;

    let mut copies = Vec::new();
    for _ in 0..20 {
        copies.push(insert_series_directly(&db, "Skeleton Soldier").await);
    }
    let contradicted = insert_series_directly(&db, "Skeleton Soldier").await;
    map_anilist(&db, twin, "100").await;
    map_anilist(&db, contradicted, "200").await;
    // A sourceless series with a different title has no twin.
    insert_series_directly(&db, "Unrelated Work").await;

    let pairs = find_orphan_twins(&db.pool, 100).await.expect("twins");
    assert_eq!(pairs.len(), copies.len(), "{pairs:?}");
    for (orphan, survivor) in &pairs {
        assert!(copies.contains(orphan), "{orphan} is not one of the copies");
        assert_eq!(*survivor, twin, "every copy lands on the one sourced twin");
    }
    assert!(
        !pairs.iter().any(|(orphan, _)| *orphan == contradicted),
        "a copy whose AniList id disagrees is not a twin"
    );
}

/// Only a sourceless series nothing refers to is deleted.
///
/// The orphans left once their twins are merged are kept if a reader watches them or a tracker
/// maps them, because deleting the series would cascade that away; the rest go.
#[tokio::test]
async fn only_an_unreferenced_orphan_is_deleted() {
    use tankovault_db::repo::catalog::maintenance::delete_unreferenced_orphans;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let sourced = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    let bare = insert_series_directly(&db, "Bare Orphan").await;
    let mapped = insert_series_directly(&db, "Mapped Orphan").await;
    map_anilist(&db, mapped, "300").await;
    let watched = insert_series_directly(&db, "Watched Orphan").await;
    let reader = seed::user(&db, "reader").create().await;
    watchlist_upsert(&db.pool, reader, watched, WatchStatus::Reading, true)
        .await
        .expect("watch");
    // A sourceless merge survivor: deleting it would cascade away the row that forwards the
    // merged id, so links to the absorbed series would stop resolving.
    let survivor = insert_series_directly(&db, "Survivor Orphan").await;
    sqlx::query("INSERT INTO series_merges (merged_id, survivor_id) VALUES ($1, $2)")
        .bind(uuid::Uuid::now_v7())
        .bind(survivor.as_uuid())
        .execute(&db.pool)
        .await
        .expect("forwarding row");

    assert_eq!(
        delete_unreferenced_orphans(&db.pool, 100)
            .await
            .expect("delete"),
        1
    );
    assert_eq!(
        delete_unreferenced_orphans(&db.pool, 100)
            .await
            .expect("again"),
        0
    );

    let left: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT id FROM series")
        .fetch_all(&db.pool)
        .await
        .expect("list");
    assert!(!left.contains(&bare.as_uuid()));
    for kept in [sourced, mapped, watched, survivor] {
        assert!(left.contains(&kept.as_uuid()), "{kept} must survive");
    }
}

/// The sweep shortlists a series whose canonical title is another series' *listing* title, and
/// the pair facts carry the listing titles and `AniList` ids the matcher reads.
///
/// Without the listing branch a mirror-created duplicate of an `AniList`-renamed series meets it
/// only through an alias; without the facts the sweep cannot read the listing title as the
/// primary identity it is.
#[tokio::test]
async fn the_sweep_blocks_on_listing_titles_and_loads_them() {
    use tankovault_db::repo::matching::{find_duplicate_pairs, series_match_facts};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let renamed = ingest(&db, alpha, &plain("Legend of Star General"), &[1.0]).await;
    sqlx::query("UPDATE series SET canonical_title = $2, normalized_title = $3 WHERE id = $1")
        .bind(renamed.as_uuid())
        .bind("Xing Jiang Chuanqi")
        .bind(normalize_title("Xing Jiang Chuanqi"))
        .execute(&db.pool)
        .await
        .expect("rename");
    map_anilist(&db, renamed, "4242").await;
    let mirror = insert_series_directly(&db, "Legend of Star General").await;

    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert!(
        pairs.contains(&(renamed.min(mirror), renamed.max(mirror))),
        "{pairs:?}"
    );

    let facts = series_match_facts(&db.pool, &[renamed])
        .await
        .expect("facts");
    assert_eq!(
        facts[0].source_titles,
        vec!["legend of star general".to_owned()]
    );
    assert_eq!(facts[0].anilist_id.as_deref(), Some("4242"));
}

/// Re-stamps `series`' chapter discoveries: chapters 1–10 at the epoch as one bulk import,
/// chapter `n` above that `n` days later plus `lag_hours`.
async fn stamp_discoveries(db: &TestDb, series: SeriesId, lag_hours: i32) {
    sqlx::query(
        "UPDATE chapters c SET discovered_at = CASE \
             WHEN c.number_milli / 10000 <= 10 THEN timestamptz '2026-01-01 00:00Z' \
             ELSE timestamptz '2026-01-01 00:00Z' \
                  + make_interval(days => c.number_milli / 10000, hours => $2) END \
           FROM series_sources ss \
          WHERE ss.id = c.series_source_id AND ss.series_id = $1",
    )
    .bind(series.as_uuid())
    .bind(lag_hours)
    .execute(&db.pool)
    .await
    .expect("stamp discoveries");
}

/// Two sources of one ongoing work see each new chapter within hours of each other, and two works
/// sharing chapter numbers do not; a back catalogue imported in bulk says neither.
///
/// The sweep reads this to corroborate an alias hit or veto a merge, so a query counting
/// bulk-imported chapters would agree on every pair scanned the same day.
#[tokio::test]
async fn live_timing_agrees_conflicts_or_says_nothing() {
    use tankovault_db::repo::matching::live_timing;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let chapters: Vec<f64> = (1..=15).map(f64::from).collect();
    let work = ingest(&db, alpha, &plain("Live Work"), &chapters).await;
    let mirror = ingest(&db, beta, &plain("Live Work Mirror"), &chapters).await;
    let other = ingest(&db, beta, &plain("Other Work"), &chapters).await;
    let bulk = ingest(&db, beta, &plain("Bulk Work"), &[1.0, 2.0, 3.0, 4.0, 5.0]).await;
    stamp_discoveries(&db, work, 0).await;
    stamp_discoveries(&db, mirror, 3).await;
    stamp_discoveries(&db, other, 24 * 30).await;
    stamp_discoveries(&db, bulk, 0).await;

    let agree = live_timing(&db.pool, work, mirror).await.expect("agree");
    assert_eq!(agree.shared_live_chapters, 5);
    assert_eq!(agree.median_gap_hours, Some(3.0));

    let conflict = live_timing(&db.pool, work, other).await.expect("conflict");
    assert_eq!(conflict.median_gap_hours, Some(f64::from(24 * 30)));

    let none = live_timing(&db.pool, work, bulk).await.expect("bulk");
    assert_eq!(none.median_gap_hours, None);
}

/// Reverting a merge whose survivor was itself merged away later is refused until the later
/// merge is reverted, and then leaves nothing of the absorbed series behind.
///
/// The revert addresses the rows the merge added to the survivor by the survivor's id, which is
/// gone once B is merged into C. The bug: reverting A→B first fails on a foreign key halfway
/// through, a server error naming neither the cause nor the merge to revert first, and the names
/// A brought sit on C where no statement keyed on B reaches them.
#[tokio::test]
async fn a_merge_into_a_since_merged_survivor_reverts_only_after_the_later_merge() {
    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let gamma = seed::provider(&db, "gamma").create().await;
    let a = ingest(&db, alpha, &VINLAND, &[1.0]).await;
    let b = ingest(&db, beta, &BERSERK, &[1.0]).await;
    let c = ingest(&db, gamma, &MONSTER, &[1.0]).await;

    let a_into_b = merge_series(&db.pool, b, a, None, "auto_merged")
        .await
        .expect("merge a into b");
    let b_into_c = merge_series(&db.pool, c, b, None, "auto_merged")
        .await
        .expect("merge b into c");

    let refused = revert_merge(&db.pool, &a_into_b).await;
    assert!(
        matches!(refused, Err(DbError::Conflict(_))),
        "a revert into a merged-away survivor must be refused, got {refused:?}"
    );

    revert_merge(&db.pool, &b_into_c)
        .await
        .expect("revert b from c");
    revert_merge(&db.pool, &a_into_b)
        .await
        .expect("revert a from b");

    let source_owners: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT series_id FROM series_sources ORDER BY source_path")
            .fetch_all(&db.pool)
            .await
            .expect("sources");
    assert_eq!(source_owners.len(), 3);
    for series in [a, b, c] {
        assert!(
            source_owners.contains(&series.as_uuid()),
            "{series} must own its source again"
        );
    }
    for survivor in [b, c] {
        let titles = list_series_titles(&db.pool, survivor)
            .await
            .expect("titles");
        assert!(
            !titles.iter().any(|t| t == VINLAND.title),
            "{survivor} still carries the absorbed title: {titles:?}"
        );
    }
    assert_eq!(
        resolve_merged_series(&db.pool, a).await.expect("resolve"),
        None
    );
}

/// **Two series mapped to one tracker id are shortlisted however many series share their title.**
///
/// Production held identical canonical titles on 20–40 series that the sweep never compared
/// (`bai jian jiaozhu daren` on 36): mirror listings renamed to one `AniList` romaji title pushed
/// the key past `MAX_KEY_FANOUT`, which dropped it whole. Matching plan v2, D12.
#[tokio::test]
async fn series_sharing_a_tracker_id_pair_past_the_fan_out_cap() {
    use tankovault_db::repo::matching::find_duplicate_pairs;

    let db = TestDb::spawn().await;
    let mut ids = Vec::new();
    for _ in 0..20 {
        ids.push(insert_series_directly(&db, "Bai Jian Jiaozhu Daren").await);
    }
    map_anilist(&db, ids[2], "171234").await;
    map_anilist(&db, ids[11], "171234").await;
    map_anilist(&db, ids[5], "999999").await;

    let pairs = find_duplicate_pairs(&db.pool, 500).await.expect("pairs");
    assert_eq!(
        pairs,
        vec![(ids[2].min(ids[11]), ids[2].max(ids[11]))],
        "only the id-sharing pair; the over-shared title alone still blocks nothing"
    );
}

/// **A mirror's phantom slug is no evidence and is pruned beside its live twin.**
///
/// kunmanga and kunmangaonline each held `…/sheng-qishii` (217 chapters, scanned) and
/// `…/sheng-qishi` (0 chapters, never scanned) under one series. The dead slug's listing title
/// still acted as an identity key for the whole series. Matching plan v2, traced SSS case.
#[tokio::test]
async fn a_phantom_source_is_no_evidence_and_is_pruned_beside_its_live_twin() {
    use tankovault_db::repo::catalog::maintenance::prune_phantom_twins;
    use tankovault_db::repo::matching::{find_duplicate_pairs, series_match_facts};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let live = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0, 2.0]).await;
    let live_path: String =
        sqlx::query_scalar("SELECT source_path FROM series_sources WHERE series_id = $1")
            .bind(live.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("live path");
    let phantom_path = format!("{live_path}x");
    let doubled_path = format!("{live_path}xx");
    sqlx::query("UPDATE series_sources SET source_path = $2 WHERE series_id = $1")
        .bind(live.as_uuid())
        .bind(&doubled_path)
        .execute(&db.pool)
        .await
        .expect("double the live slug");
    sqlx::query(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) VALUES ($1, $2, $3, 'Hunter Guild', 'hunter guild')",
    )
    .bind(live.as_uuid())
    .bind(alpha.as_uuid())
    .bind(&phantom_path)
    .execute(&db.pool)
    .await
    .expect("insert the phantom");
    let other = insert_series_directly(&db, "Hunter Guild").await;

    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert!(
        !pairs.contains(&(live.min(other), live.max(other))),
        "a phantom's listing title must not block: {pairs:?}"
    );
    let facts = series_match_facts(&db.pool, &[live]).await.expect("facts");
    assert_eq!(facts[0].source_titles, vec!["sheng qishi".to_owned()]);

    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 1);
    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 0);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM series_sources WHERE series_id = $1")
        .bind(live.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(left, 1, "the live twin stays");
}

/// **Pruning a phantom keeps the cannot-link it carried.**
///
/// A migrated dismissal records at most 64 source pairs, so a series' only recorded edge could
/// start at a phantom; deleting the phantom cascaded the judgement away although both works kept
/// their live sources. Review of matching plan v2, PR2.
#[tokio::test]
async fn pruning_a_phantom_keeps_the_cannot_link_it_carried() {
    use tankovault_db::repo::catalog::maintenance::prune_phantom_twins;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let live = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0, 2.0]).await;
    let other = ingest(&db, beta, &plain("Hunter Guild"), &[1.0]).await;
    let (live_source, live_path): (uuid::Uuid, String) =
        sqlx::query_as("SELECT id, source_path FROM series_sources WHERE series_id = $1")
            .bind(live.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("live source");
    sqlx::query("UPDATE series_sources SET source_path = $2 WHERE id = $1")
        .bind(live_source)
        .bind(format!("{live_path}xx"))
        .execute(&db.pool)
        .await
        .expect("double the live slug");
    let phantom: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) VALUES ($1, $2, $3, 'Sheng Qishi', 'sheng qishi') \
         RETURNING id",
    )
    .bind(live.as_uuid())
    .bind(alpha.as_uuid())
    .bind(format!("{live_path}x"))
    .fetch_one(&db.pool)
    .await
    .expect("insert the phantom");
    let other_source: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM series_sources WHERE series_id = $1")
            .bind(other.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("other source");
    sqlx::query(
        "INSERT INTO match_constraints (kind, a_source_id, b_source_id, reason) \
         VALUES ('cannot', least($1::uuid, $2::uuid), greatest($1::uuid, $2::uuid), 'test')",
    )
    .bind(phantom)
    .bind(other_source)
    .execute(&db.pool)
    .await
    .expect("constraint on the phantom");

    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 1);
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM match_constraints WHERE kind = 'cannot' \
            AND a_source_id = least($1::uuid, $2::uuid) AND b_source_id = greatest($1::uuid, $2::uuid)",
    )
    .bind(live_source)
    .bind(other_source)
    .fetch_one(&db.pool)
    .await
    .expect("count");
    assert_eq!(kept, 1, "the judgement moves to the live twin");
}

/// **The four lookups that read listing titles agree on which sources are evidence.**
///
/// The phantom predicate is copied into `find_candidates`, `find_candidates_multi`,
/// `find_duplicate_pairs` and `series_match_facts`. A copy that lost it would let a dead mirror
/// slug act as identity on one path only. A lone stub and a scanned empty source stay evidence.
#[tokio::test]
async fn every_listing_lookup_drops_the_same_phantoms() {
    use tankovault_db::repo::matching::{find_duplicate_pairs, series_match_facts};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let live = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0]).await;
    let insert = |series: SeriesId, path: String, title: &'static str, scanned: bool| {
        let pool = db.pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
                 provider_title_normalized, last_scanned_at) \
                 VALUES ($1, $2, $3, $4, lower($4), CASE WHEN $5 THEN now() END)",
            )
            .bind(series.as_uuid())
            .bind(alpha.as_uuid())
            .bind(path)
            .bind(title)
            .bind(scanned)
            .execute(&pool)
            .await
            .expect("insert source");
        }
    };
    insert(live, "/phantom-a".into(), "Hunter Guild", false).await;
    let stub = insert_series_directly(&db, "Lone Stub").await;
    insert(stub, "/stub".into(), "Iron Archive", false).await;
    insert(live, "/scanned".into(), "Glass Harbor", true).await;

    for (query, expect_live, expect_stub) in [
        ("hunter guild", false, false),
        ("iron archive", false, true),
        ("glass harbor", true, false),
    ] {
        let single = find_candidates(&db.pool, query, 10).await.expect("single");
        let batched = find_candidates_multi(&db.pool, &[query.to_owned()], 10)
            .await
            .expect("batched");
        let ids = |cs: &[tankovault_domain::matching::Candidate]| {
            cs.iter()
                .filter(|c| c.similarity >= 0.99)
                .map(|c| c.series_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&single), ids(&batched[0].1), "{query}");
        assert_eq!(ids(&single).contains(&live), expect_live, "{query}");
        assert_eq!(ids(&single).contains(&stub), expect_stub, "{query}");
        for c in single.iter().chain(&batched[0].1) {
            assert!(
                !c.source_titles.contains(&"hunter guild".to_owned()),
                "{query}"
            );
        }
    }
    let facts = series_match_facts(&db.pool, &[live, stub])
        .await
        .expect("facts");
    let titles: Vec<&Vec<String>> = facts.iter().map(|f| &f.source_titles).collect();
    assert!(
        titles
            .iter()
            .all(|t| !t.contains(&"hunter guild".to_owned()))
    );
    assert!(
        titles
            .iter()
            .any(|t| t.contains(&"iron archive".to_owned()))
    );
    assert!(
        titles
            .iter()
            .any(|t| t.contains(&"glass harbor".to_owned()))
    );
    let other = insert_series_directly(&db, "Hunter Guild").await;
    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert!(!pairs.contains(&(live.min(other), live.max(other))));
}

/// **Pruning a phantom must not break the revert of the merge that moved it.**
///
/// A merge saves the absorbed series' sources in its undo journal. Pruning one of them as a
/// phantom left the revert unable to move it back or restore a pin to it, and the whole revert
/// rolled back every time it was retried.
#[tokio::test]
async fn a_phantom_named_by_an_unreverted_merge_is_not_pruned() {
    use tankovault_db::repo::catalog::maintenance::prune_phantom_twins;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let live = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0]).await;
    let live_path: String =
        sqlx::query_scalar("SELECT source_path FROM series_sources WHERE series_id = $1")
            .bind(live.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("live path");
    let phantom: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) VALUES ($1, $2, $3, 'Sheng Qishi', 'sheng qishi') RETURNING id",
    )
    .bind(live.as_uuid())
    .bind(alpha.as_uuid())
    .bind(format!("{live_path}x"))
    .fetch_one(&db.pool)
    .await
    .expect("insert the phantom");
    sqlx::query("UPDATE series_sources SET source_path = $2 WHERE series_id = $1 AND id <> $3")
        .bind(live.as_uuid())
        .bind(format!("{live_path}xx"))
        .bind(phantom)
        .execute(&db.pool)
        .await
        .expect("double the live slug");
    let (a, b) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    sqlx::query(
        "INSERT INTO merge_decisions (id, trigger, left_id, right_id, left_title, right_title, verdict, \
         reason, outcome, survivor_id, absorbed_id, score, base_score, undo) \
         VALUES (gen_random_uuid(), 'sweep', $1, $2, 'a', 'b', 'auto', 'test', 'merged', $1, $2, 1, 1, $3)",
    )
    .bind(a.min(b))
    .bind(a.max(b))
    .bind(serde_json::json!({ "moved_sources": [phantom] }))
    .execute(&db.pool)
    .await
    .expect("journal");

    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 0);
}

/// A live source and its phantom twin (the live slug with its last letter doubled).
async fn seed_phantom_twin(db: &TestDb) -> (SeriesId, uuid::Uuid, uuid::Uuid) {
    let alpha = seed::provider(db, "alpha").create().await;
    let series = ingest(db, alpha, &plain("Sheng Qishi"), &[1.0]).await;
    let (live, path): (uuid::Uuid, String) =
        sqlx::query_as("SELECT id, source_path FROM series_sources WHERE series_id = $1")
            .bind(series.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("live source");
    sqlx::query("UPDATE series_sources SET source_path = $2 WHERE id = $1")
        .bind(live)
        .bind(format!("{path}xx"))
        .execute(&db.pool)
        .await
        .expect("double the live slug");
    let phantom: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) VALUES ($1, $2, $3, 'Sheng Qishi', 'sheng qishi') RETURNING id",
    )
    .bind(series.as_uuid())
    .bind(alpha.as_uuid())
    .bind(format!("{path}x"))
    .fetch_one(&db.pool)
    .await
    .expect("insert the phantom");
    (series, live, phantom)
}

/// **A live twin that an unreverted merge moved in is no replacement for a phantom.**
///
/// Pruning the survivor's own phantom re-pinned its readers to the twin the merge brought in;
/// reverting the merge took that twin back to the other series and left the pin pointing there.
#[tokio::test]
async fn a_journal_held_live_twin_does_not_replace_a_phantom() {
    use tankovault_db::repo::catalog::maintenance::prune_phantom_twins;

    let db = TestDb::spawn().await;
    let (_, live, _) = seed_phantom_twin(&db).await;
    let (a, b) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    sqlx::query(
        "INSERT INTO merge_decisions (id, trigger, left_id, right_id, left_title, right_title, verdict, \
         reason, outcome, survivor_id, absorbed_id, score, base_score, undo) \
         VALUES (gen_random_uuid(), 'sweep', $1, $2, 'a', 'b', 'auto', 'test', 'merged', $1, $2, 1, 1, $3)",
    )
    .bind(a.min(b))
    .bind(a.max(b))
    .bind(serde_json::json!({ "moved_sources": [live] }))
    .execute(&db.pool)
    .await
    .expect("journal");

    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 0);
}

/// **A merge whose journal is not written yet still protects the sources it moved.**
///
/// The sweep commits a merge and then writes its undo journal. A prune in between saw no journal,
/// deleted a moved phantom, and the journal then named a source that no longer existed, so the
/// revert failed its foreign key every time.
#[tokio::test]
async fn a_fresh_merge_survivor_keeps_its_phantoms_until_the_journal_can_land() {
    use tankovault_db::repo::catalog::maintenance::prune_phantom_twins;

    let db = TestDb::spawn().await;
    let (series, _, _) = seed_phantom_twin(&db).await;
    sqlx::query("INSERT INTO series_merges (merged_id, survivor_id) VALUES ($1, $2)")
        .bind(uuid::Uuid::now_v7())
        .bind(series.as_uuid())
        .execute(&db.pool)
        .await
        .expect("forwarding row");
    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 0);

    sqlx::query("UPDATE series_merges SET merged_at = now() - interval '2 hours'")
        .execute(&db.pool)
        .await
        .expect("age the merge");
    assert_eq!(prune_phantom_twins(&db.pool, 10).await.expect("prune"), 1);
}

/// **The key rebuild purges junk aliases stored before the filter knew them.**
///
/// `updating` sat on 165 series and the scraped language label `한국어韓國語` on 139; both were
/// evidence wherever no fan-out cap applied. Matching plan v2, D10.
#[tokio::test]
async fn the_key_rebuild_purges_junk_aliases() {
    use tankovault_db::repo::matching::rebuild_normalized_keys;

    let db = TestDb::spawn().await;
    let series = insert_series_directly(&db, "Overgeared").await;
    for alias in ["Updating", "한국어韓國語", "Temppal"] {
        add_alt_title(&db, series, alias).await;
    }
    let report = rebuild_normalized_keys(&db.pool, normalize_title)
        .await
        .expect("rebuild");
    assert_eq!(report.titles_purged, 2);
    let titles = list_series_titles(&db.pool, series).await.expect("titles");
    assert_eq!(titles, vec!["Temppal".to_owned()]);
}

/// **An operator's "different works" survives a merge of either side.**
///
/// A dismissal was keyed on the two series ids, so merging one side into a third series cascaded
/// it away and the sweep could merge the survivor with the series an operator had ruled out.
/// Matching plan v2, F8.
#[tokio::test]
async fn a_dismissal_outlives_a_merge_of_either_side() {
    use tankovault_db::repo::matching::{cannot_linked_pairs, suppress_pair};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Monster"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Pluto"), &[1.0]).await;
    let c = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    let actor = seed::user(&db, "operator").create().await;

    suppress_pair(&db.pool, a, b, Some(actor))
        .await
        .expect("suppress");
    assert_eq!(
        cannot_linked_pairs(&db.pool, &[(a, b), (a, c)])
            .await
            .expect("constraints"),
        vec![(a, b)]
    );

    merge_series(&db.pool, c, b, Some(actor), "merged")
        .await
        .expect("merge");
    assert_eq!(
        cannot_linked_pairs(&db.pool, &[(c, a)])
            .await
            .expect("constraints"),
        vec![(c, a)],
        "the constraint follows b's source into c"
    );
}

/// **Rolling back migration 0078 keeps the cannot-links made since.**
///
/// The down script dropped `match_constraints`; after a merge the legacy dismissal had already
/// cascaded away, so the rollback silently erased the operator's judgement.
#[tokio::test]
async fn rolling_back_0078_keeps_cannot_links_as_dismissals() {
    use tankovault_db::repo::matching::suppress_pair;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Monster"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Pluto"), &[1.0]).await;
    let c = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    suppress_pair(&db.pool, a, b, None).await.expect("suppress");
    merge_series(&db.pool, c, b, None, "merged")
        .await
        .expect("merge");
    // Later migrations may depend on 0078; this suite runs against the stack's top schema, so
    // only the statements that touch the constraint table are replayed.
    let down = include_str!("../../../migrations/0078_matching_provenance.down.sql");
    let start = down.find("-- Fold every cannot-link").expect("fold step");
    let end = down
        .find("DROP TABLE IF EXISTS match_constraints;")
        .expect("drop");
    sqlx::raw_sql(&down[start..end])
        .execute(&db.pool)
        .await
        .expect("fold back");
    let dismissed: Vec<(uuid::Uuid, uuid::Uuid)> = sqlx::query_as(
        "SELECT series_id, candidate_id FROM merge_candidates WHERE outcome = 'dismissed'",
    )
    .fetch_all(&db.pool)
    .await
    .expect("dismissals");
    let (lo, hi) = (a.as_uuid().min(c.as_uuid()), a.as_uuid().max(c.as_uuid()));
    assert!(dismissed.contains(&(lo, hi)), "{dismissed:?}");
}

/// **A merge rechecks cannot-links against where the sources are now.**
///
/// The sweep loaded the constraint set once per pass. Merging A into B moved A's constrained
/// source onto B, and the pass then merged B with C, the series an operator had ruled out for A.
#[tokio::test]
async fn a_guarded_merge_sees_a_constraint_an_earlier_merge_moved() {
    use tankovault_db::repo::matching::{
        merge_series_unless_constrained, operator_merge, suppress_pair,
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Monster"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Pluto"), &[1.0]).await;
    let c = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    suppress_pair(&db.pool, a, c, None).await.expect("suppress");
    let empty = serde_json::json!({});
    let decision = sweep_merge_decision((b, c), &empty);

    merge_series(&db.pool, b, a, None, "merged")
        .await
        .expect("merge a into b");
    assert!(
        merge_series_unless_constrained(&db.pool, b, c, None, "auto_merged", decision)
            .await
            .expect("guarded")
            .is_none(),
        "b now holds a's constrained source"
    );
    assert!(matches!(
        operator_merge(&db.pool, b, c, None, false).await,
        Err(DbError::Conflict(_))
    ));
    assert!(
        operator_merge(&db.pool, b, c, None, true)
            .await
            .expect("forced")
    );
}

/// A sweep merge's journal row, before the merge supplies its undo.
fn sweep_merge_decision(
    pair: (SeriesId, SeriesId),
    empty: &serde_json::Value,
) -> tankovault_db::repo::matching::NewMergeDecision<'_> {
    tankovault_db::repo::matching::NewMergeDecision {
        sweep_id: None,
        trigger: "sweep_new",
        actor: None,
        pair,
        titles: ("", ""),
        verdict: "auto",
        reason: "compact_identity",
        blocked_by: &[],
        outcome: "merged",
        survivor_id: Some(pair.0),
        absorbed_id: Some(pair.1),
        score: 1.0,
        base_score: 0.9,
        signals: &[],
        terms: empty,
        evidence: empty,
        policy: empty,
        undo: None,
    }
}

/// **A sweep merge commits only with its undo row.**
///
/// The sweep committed the merge, then journalled it in a separate best-effort write that only
/// logged a failure, so a failed write left a committed automatic merge that nothing could revert.
#[tokio::test]
async fn a_sweep_merge_and_its_undo_row_commit_together() {
    use tankovault_db::repo::matching::{merge_series_journalled, merge_series_unless_constrained};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Monster"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Pluto"), &[1.0]).await;
    let c = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    let empty = serde_json::json!({});
    let undo_rows = |id: SeriesId| {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM merge_decisions WHERE absorbed_id = $1 AND undo IS NOT NULL",
        )
        .bind(id.as_uuid())
        .fetch_one(&db.pool)
    };
    let exists = |id: SeriesId| {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM series WHERE id = $1)")
            .bind(id.as_uuid())
            .fetch_one(&db.pool)
    };

    // A row naming one series twice is refused, which stands in for any journal failure.
    let broken = sweep_merge_decision((a, a), &empty);
    assert!(
        merge_series_unless_constrained(&db.pool, a, b, None, "auto_merged", broken)
            .await
            .is_err()
    );
    assert!(exists(b).await.expect("exists"), "the merge rolled back");
    let broken = sweep_merge_decision((a, a), &empty);
    assert!(
        merge_series_journalled(&db.pool, a, c, None, "auto_merged", broken)
            .await
            .is_err()
    );
    assert!(exists(c).await.expect("exists"), "the merge rolled back");

    merge_series_unless_constrained(
        &db.pool,
        a,
        b,
        None,
        "auto_merged",
        sweep_merge_decision((a, b), &empty),
    )
    .await
    .expect("merge")
    .expect("unconstrained");
    merge_series_journalled(
        &db.pool,
        a,
        c,
        None,
        "auto_merged",
        sweep_merge_decision((a, c), &empty),
    )
    .await
    .expect("merge");
    assert_eq!(undo_rows(b).await.expect("count"), 1);
    assert_eq!(undo_rows(c).await.expect("count"), 1);
}

/// **A merge's journal row is stamped after the merge lock, not when its transaction began.**
///
/// Merges journal inside their own transaction after waiting on the constraint lock. The column
/// default stamped the transaction start, so a merge that began first but committed after a
/// dependent one sorted before it, and `revert_order` reverted them in the wrong order.
#[tokio::test]
async fn a_merge_journal_row_is_stamped_after_the_constraint_lock() {
    use tankovault_db::repo::matching::{merge_series_unless_constrained, suppress_pair};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let a = ingest(&db, alpha, &plain("Monster"), &[1.0]).await;
    let b = ingest(&db, alpha, &plain("Pluto"), &[1.0]).await;
    let c = ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    let empty = serde_json::json!({});

    // Holds the constraint lock so the merge below waits on it, as behind a concurrent merge.
    let mut holder = db.pool.begin().await.expect("begin holder");
    suppress_pair(&mut *holder, b, c, None)
        .await
        .expect("take the lock");
    let merge = tokio::spawn({
        let pool = db.pool.clone();
        async move {
            let decision = sweep_merge_decision((a, b), &empty);
            merge_series_unless_constrained(&pool, a, b, None, "auto_merged", decision)
                .await
                .expect("merge")
                .expect("unconstrained");
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let released: time::OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *holder)
        .await
        .expect("clock");
    holder.commit().await.expect("release");
    merge.await.expect("merge task");

    let decided: time::OffsetDateTime =
        sqlx::query_scalar("SELECT decided_at FROM merge_decisions WHERE absorbed_id = $1")
            .bind(b.as_uuid())
            .fetch_one(&db.pool)
            .await
            .expect("decided_at");
    assert!(decided > released, "{decided} is not after {released}");
}

/// **An ingest attach and a console merge leave a journal row.**
///
/// Neither was journalled, so a wrong attach or operator merge could be neither listed nor
/// reverted beside the sweep's own merges. Matching plan v2, F9.
#[tokio::test]
async fn attaches_and_operator_merges_are_journalled() {
    use tankovault_db::repo::matching::operator_merge;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let existing = ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    register_source_stub(
        &db.pool,
        beta,
        "/manga/berserk",
        "BERSERK",
        &MatchingConfig::default(),
    )
    .await
    .expect("register stub");
    let attached: (String, String, uuid::Uuid) = sqlx::query_as(
        "SELECT trigger, outcome, survivor_id FROM merge_decisions WHERE trigger = 'ingest_attach'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("attach row");
    assert_eq!(
        attached,
        (
            "ingest_attach".to_owned(),
            "attached".to_owned(),
            existing.as_uuid()
        )
    );

    let other = ingest(&db, alpha, &plain("Vagabond"), &[1.0]).await;
    let actor = seed::user(&db, "operator").create().await;
    let crossed = operator_merge(&db.pool, existing, other, Some(actor), false)
        .await
        .expect("merge");
    assert!(!crossed);
    let merged: (String, String, bool) = sqlx::query_as(
        "SELECT reason, left_title || '|' || right_title, undo IS NOT NULL \
           FROM merge_decisions WHERE trigger = 'operator'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("operator row");
    assert_eq!(merged.0, "operator_merge");
    assert!(merged.1.contains("Berserk") && merged.1.contains("Vagabond"));
    assert!(merged.2, "an operator merge carries its undo");
}

/// A hub with one stray source merged in, returning the hub and the stray's source id.
async fn hub_with_a_stray(db: &TestDb, suffix: &str) -> (SeriesId, uuid::Uuid) {
    let alpha = seed::provider(db, &format!("alpha{suffix}")).create().await;
    let beta = seed::provider(db, &format!("beta{suffix}")).create().await;
    let (hub_title, stray_title) = match suffix {
        "a" => ("Sheng Qishi a", "Hunter Guild a"),
        "b" => ("Sheng Qishi b", "Hunter Guild b"),
        "t" => ("Sheng Qishi t", "Hunter Guild t"),
        _ => ("Sheng Qishi x", "Hunter Guild x"),
    };
    let hub = ingest(db, alpha, &plain(hub_title), &[1.0]).await;
    let stray = ingest(db, beta, &plain(stray_title), &[1.0]).await;
    merge_series(&db.pool, hub, stray, None, "merged")
        .await
        .expect("merge the stray in");
    let source: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM series_sources WHERE series_id = $1 AND provider_title LIKE 'Hunter Guild%'",
    )
    .bind(hub.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("stray source");
    (hub, source)
}

/// **A split journals no reader, and its revert keeps reading done since.**
///
/// The split journalled pinned readers' rows in `evidence`, which the console shows, and the
/// revert put those stale rows back, winding back a reader who had read on.
#[tokio::test]
async fn a_split_journals_no_reader_and_its_revert_keeps_later_progress() {
    use tankovault_db::repo::matching::{SplitContext, revert_merge_decision, split_series};

    let db = TestDb::spawn().await;
    let (hub, source) = hub_with_a_stray(&db, "x").await;
    let reader = seed::user(&db, "pinned").create().await;
    watchlist_upsert(&db.pool, reader, hub, WatchStatus::Reading, true)
        .await
        .expect("watch");
    sqlx::query("UPDATE watchlist_entries SET pinned_source_id = $1 WHERE user_id = $2")
        .bind(source)
        .bind(reader.as_uuid())
        .execute(&db.pool)
        .await
        .expect("pin");
    progress_set(&db.pool, reader, hub, 1.0)
        .await
        .expect("progress");
    let outcome = split_series(
        &db.pool,
        hub,
        &[vec![source]],
        SplitContext {
            run_id: None,
            actor: None,
            reason: "test",
            note: None,
            shadow: false,
        },
    )
    .await
    .expect("split");
    let evidence: serde_json::Value =
        sqlx::query_scalar("SELECT evidence FROM merge_decisions WHERE id = $1")
            .bind(outcome.decision_id)
            .fetch_one(&db.pool)
            .await
            .expect("evidence");
    assert!(
        !evidence.to_string().contains(&reader.as_uuid().to_string()),
        "{evidence}"
    );
    progress_set(&db.pool, reader, outcome.created[0], 2.0)
        .await
        .expect("read on");
    revert_merge_decision(&db.pool, outcome.decision_id, None, "test")
        .await
        .expect("revert");
    let progress: ReadProgress = progress_get_full(&db.pool, reader, hub)
        .await
        .expect("progress")
        .expect("kept");
    assert!(
        (progress.last_read_whole_number - 2.0).abs() < f64::EPSILON,
        "{progress:?}"
    );
}

/// **A split moves sources and pinned readers off a series, and its revert puts both back.**
///
/// Sources an unjournalled attach or a pre-journal merge filed under a hub could not be undone at
/// all: no merge row held them. Matching plan v2, traced case point 5.
#[tokio::test]
async fn a_split_moves_pinned_readers_and_reverts_exactly() {
    use tankovault_db::repo::matching::{
        SplitContext, cannot_linked_pairs, revert_merge_decision, split_series,
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let hub = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0, 2.0]).await;
    let stray = ingest(&db, beta, &plain("Hunter Guild"), &[1.0]).await;
    merge_series(&db.pool, hub, stray, None, "merged")
        .await
        .expect("merge the stray in");
    let stray_source: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM series_sources WHERE series_id = $1 AND provider_title = 'Hunter Guild'",
    )
    .bind(hub.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("stray source");
    let reader = seed::user(&db, "pinned").create().await;
    watchlist_upsert(&db.pool, reader, hub, WatchStatus::Reading, true)
        .await
        .expect("watch");
    sqlx::query("UPDATE watchlist_entries SET pinned_source_id = $1 WHERE user_id = $2")
        .bind(stray_source)
        .bind(reader.as_uuid())
        .execute(&db.pool)
        .await
        .expect("pin");
    progress_set(&db.pool, reader, hub, 1.0)
        .await
        .expect("progress");
    let other = seed::user(&db, "unpinned").create().await;
    watchlist_upsert(&db.pool, other, hub, WatchStatus::Reading, true)
        .await
        .expect("watch");

    let ctx = SplitContext {
        run_id: None,
        actor: None,
        reason: "test",
        note: None,
        shadow: false,
    };
    let outcome = split_series(&db.pool, hub, &[vec![stray_source]], ctx)
        .await
        .expect("split");
    let part = outcome.created[0];
    let watched_by = |series: SeriesId| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, uuid::Uuid>(
                "SELECT user_id FROM watchlist_entries WHERE series_id = $1 ORDER BY user_id",
            )
            .bind(series.as_uuid())
            .fetch_all(&pool)
            .await
            .expect("watchers")
        }
    };
    assert_eq!(watched_by(part).await, vec![reader.as_uuid()]);
    assert_eq!(watched_by(hub).await, vec![other.as_uuid()]);
    assert_eq!(
        cannot_linked_pairs(&db.pool, &[(hub, part)])
            .await
            .expect("constraints"),
        vec![(hub, part)],
        "the sweep must not merge the parts back"
    );
    let empty = split_series(&db.pool, hub, &[vec![uuid::Uuid::now_v7()]], ctx).await;
    assert!(matches!(empty, Err(DbError::Conflict(_))), "{empty:?}");

    let Reverted::Split(back) = revert_merge_decision(&db.pool, outcome.decision_id, None, "test")
        .await
        .expect("revert")
    else {
        panic!("a split decision reverts as a split")
    };
    assert_eq!(back.sources_returned, 1);
    let mut both = vec![reader.as_uuid(), other.as_uuid()];
    both.sort_unstable();
    assert_eq!(watched_by(hub).await, both);
    let part_left: i64 = sqlx::query_scalar("SELECT count(*) FROM series WHERE id = $1")
        .bind(part.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(part_left, 0, "the created part is deleted");
    let constraints: i64 = sqlx::query_scalar("SELECT count(*) FROM match_constraints")
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(constraints, 0, "the split's cannot-links go with it");
}

/// **An applied repair run is blocked until the previous one is audited at 99 %.**
///
/// Owner guardrail 2026-12-09: runs are capped, audited on a 50-row sample, and a run below 99 %
/// stops the campaign. Review of PR3: an interrupted run (splits committed, never finished) passed
/// the gate on its zero counter, and a one-row audit of a 50-split run counted as 100 %.
#[tokio::test]
async fn an_unaudited_repair_run_blocks_the_next() {
    use tankovault_db::repo::matching::{
        SplitContext, finish_repair_run, record_repair_audit, split_series, start_repair_run,
    };

    let db = TestDb::spawn().await;
    let first = start_repair_run(&db.pool, false, 50, None)
        .await
        .expect("first run");
    assert!(
        matches!(
            start_repair_run(&db.pool, false, 50, None).await,
            Err(DbError::Conflict(_))
        ),
        "an unfinished applied run holds the slot"
    );
    let mut sources = Vec::new();
    for k in ["a", "b"] {
        let (hub, source) = hub_with_a_stray(&db, k).await;
        split_series(
            &db.pool,
            hub,
            &[vec![source]],
            SplitContext {
                run_id: Some(first),
                actor: None,
                reason: "test",
                note: None,
                shadow: false,
            },
        )
        .await
        .expect("split");
        sources.push(source);
    }
    // Interrupted: the splits committed, the counter was never written.
    finish_repair_run(&db.pool, first, 0).await.expect("finish");
    assert!(matches!(
        start_repair_run(&db.pool, false, 50, None).await,
        Err(DbError::Conflict(_))
    ));
    start_repair_run(&db.pool, true, 50, None)
        .await
        .expect("a shadow run is never blocked");
    assert!(
        matches!(
            record_repair_audit(&db.pool, first, 1, 0, None).await,
            Err(DbError::Conflict(_))
        ),
        "a two-split run needs both sampled"
    );
    assert!(
        !record_repair_audit(&db.pool, first, 2, 1, None)
            .await
            .expect("audit")
    );
    assert!(matches!(
        start_repair_run(&db.pool, false, 50, None).await,
        Err(DbError::Conflict(_))
    ));
    assert!(
        record_repair_audit(&db.pool, first, 2, 0, None)
            .await
            .expect("audit")
    );
    start_repair_run(&db.pool, false, 50, None)
        .await
        .expect("cleared");
}

/// **No split commits into a reverted run.**
///
/// `--revert-run` read the run's splits and marked it reverted while the apply loop could still
/// commit another split under the same run, which then stayed applied under a closed run.
#[tokio::test]
async fn a_reverted_run_takes_no_more_splits() {
    use tankovault_db::repo::matching::{
        SplitContext, mark_repair_run_reverted, split_series, start_repair_run,
    };

    let db = TestDb::spawn().await;
    let run = start_repair_run(&db.pool, false, 50, None)
        .await
        .expect("run");
    assert!(mark_repair_run_reverted(&db.pool, run).await.expect("mark"));
    let (hub, source) = hub_with_a_stray(&db, "x").await;
    let late = split_series(
        &db.pool,
        hub,
        &[vec![source]],
        SplitContext {
            run_id: Some(run),
            actor: None,
            reason: "test",
            note: None,
            shadow: false,
        },
    )
    .await;
    assert!(matches!(late, Err(DbError::Conflict(_))), "{late:?}");
}

/// **A group with no listing title becomes a part named after the parent.**
///
/// The part copied the listing's NULL title into the series' required title columns, so an
/// operator's split failed with a database error that its dry run had accepted.
#[tokio::test]
async fn a_titleless_group_splits_under_the_parents_name() {
    use tankovault_db::repo::matching::{SplitContext, split_series};

    let db = TestDb::spawn().await;
    let (hub, source) = hub_with_a_stray(&db, "t").await;
    sqlx::query(
        "UPDATE series_sources SET provider_title = NULL, provider_title_normalized = NULL \
          WHERE id = $1",
    )
    .bind(source)
    .execute(&db.pool)
    .await
    .expect("drop the title");
    let outcome = split_series(
        &db.pool,
        hub,
        &[vec![source]],
        SplitContext {
            run_id: None,
            actor: None,
            reason: "test",
            note: Some("wrong work"),
            shadow: false,
        },
    )
    .await
    .expect("split");
    let (title, note): (String, Option<String>) = sqlx::query_as(
        "SELECT s.canonical_title, d.evidence ->> 'note' FROM series s, merge_decisions d \
          WHERE s.id = $1 AND d.id = $2",
    )
    .bind(outcome.created[0].as_uuid())
    .bind(outcome.decision_id)
    .fetch_one(&db.pool)
    .await
    .expect("part");
    assert_eq!(title, "Sheng Qishi t");
    assert_eq!(
        note.as_deref(),
        Some("wrong work"),
        "the operator's reason is journalled"
    );
}

/// **Both live-timing queries count a whole chapter once per source, and agree.**
///
/// Parts `10.1`/`10.2` on one source and `10.3`/`10.4` on another joined as four live rows for
/// one chapter, enough on their own to call two unrelated works simultaneous. `live_timing` and
/// the partitioner's pairwise copy share the predicate.
#[tokio::test]
async fn live_timing_counts_whole_chapters_once_in_both_queries() {
    use tankovault_db::repo::matching::{live_timing, partition_facts};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let left = ingest(&db, alpha, &plain("Left Work"), &[1.0, 10.1, 10.2]).await;
    let right = ingest(&db, beta, &plain("Right Work"), &[1.0, 10.3, 10.4]).await;
    // Chapter 1 is back catalogue; the parts arrive ten days later, two hours apart.
    for (series, offset) in [(left, "0 hours"), (right, "2 hours")] {
        sqlx::query(
            "UPDATE chapters c SET discovered_at = CASE WHEN c.number_milli < 20000 \
                    THEN now() - interval '10 days' ELSE now() + $2::interval END \
               FROM series_sources ss WHERE ss.id = c.series_source_id AND ss.series_id = $1",
        )
        .bind(series.as_uuid())
        .bind(offset)
        .execute(&db.pool)
        .await
        .expect("date the chapters");
    }
    let between = live_timing(&db.pool, left, right).await.expect("timing");
    assert_eq!(between.median_gap_hours, None, "{between:?}");
    merge_series(&db.pool, left, right, None, "merged")
        .await
        .expect("merge");
    let facts = partition_facts(&db.pool, left)
        .await
        .expect("facts")
        .expect("under the cap");
    assert!(facts.timing.is_empty(), "{:?}", facts.timing);
}

/// A hub survivor is a split candidate until an applied split touches it, and its partition facts
/// carry every source and the canonical title as an anchor.
#[tokio::test]
async fn hub_survivors_are_split_candidates_once() {
    use tankovault_db::repo::matching::{
        SplitContext, partition_facts, split_candidates, split_series,
    };

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let hub = ingest(&db, alpha, &plain("Sheng Qishi"), &[1.0]).await;
    let stray = ingest(&db, beta, &plain("Hunter Guild"), &[1.0]).await;
    let undo = merge_series(&db.pool, hub, stray, None, "merged")
        .await
        .expect("merge");
    journal_merge(&db, (hub, stray), &undo).await;

    assert_eq!(
        split_candidates(&db.pool, 1, 10).await.expect("candidates"),
        vec![hub]
    );
    let facts = partition_facts(&db.pool, hub)
        .await
        .expect("facts")
        .expect("under the source cap");
    assert_eq!(facts.sources.len(), 2);
    assert!(facts.anchors.contains(&"sheng qishi".to_owned()));

    let stray_source = facts
        .sources
        .iter()
        .find(|(_, title, _)| title == "hunter guild")
        .map(|(id, ..)| *id)
        .expect("stray source");
    let ctx = SplitContext {
        run_id: None,
        actor: None,
        reason: "test",
        note: None,
        shadow: true,
    };
    split_series(&db.pool, hub, &[vec![stray_source]], ctx)
        .await
        .expect("shadow split");
    assert_eq!(
        split_candidates(&db.pool, 1, 10).await.expect("candidates"),
        vec![hub],
        "a shadow split changes nothing"
    );
    split_series(
        &db.pool,
        hub,
        &[vec![stray_source]],
        SplitContext {
            shadow: false,
            ..ctx
        },
    )
    .await
    .expect("split");
    assert_eq!(
        split_candidates(&db.pool, 1, 10).await.expect("candidates"),
        Vec::<SeriesId>::new()
    );
}

/// Each deterministic repair finds the series it fixes, and reads the key it splits on.
///
/// Series already holding sources in two languages, an uncensored listing beside the plain one,
/// or two generated-title galleries of one provider predate the blocks that now keep them apart,
/// so nothing but a repair run separates them. Matching plan v2, section 4 step 4 and 2.8/2.9.
#[tokio::test]
async fn deterministic_repairs_find_the_series_they_fix() {
    use tankovault_db::repo::matching::{SplitKind, keyed_sources, split_candidates_by_kind};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let hub = ingest(&db, alpha, &plain("Tower of God"), &[1.0]).await;
    let marked = ingest(&db, alpha, &plain("Tower of God Uncensored"), &[1.0]).await;
    let other = ingest(&db, beta, &plain("Kami no Tou"), &[1.0]).await;
    let candidates = |kind| {
        let pool = db.pool.clone();
        async move {
            split_candidates_by_kind(&pool, kind, &[], 10)
                .await
                .expect("candidates")
        }
    };
    assert_eq!(
        candidates(SplitKind::Uncensored).await,
        Vec::<SeriesId>::new()
    );

    sqlx::query("UPDATE series_sources SET series_id = $1 WHERE series_id = ANY($2)")
        .bind(hub.as_uuid())
        .bind(vec![marked.as_uuid(), other.as_uuid()])
        .execute(&db.pool)
        .await
        .expect("contaminate");
    assert_eq!(candidates(SplitKind::Uncensored).await, vec![hub]);
    assert_eq!(
        split_candidates_by_kind(&db.pool, SplitKind::Uncensored, &[hub], 10)
            .await
            .expect("candidates"),
        Vec::<SeriesId>::new(),
        "a candidate this run already read is not handed back",
    );
    assert_eq!(
        candidates(SplitKind::Language).await,
        Vec::<SeriesId>::new()
    );
    assert_eq!(candidates(SplitKind::Gallery).await, Vec::<SeriesId>::new());

    sqlx::query(
        "UPDATE series_sources SET language = CASE WHEN provider_id = $1 THEN 'en' ELSE 'ja' END, \
                title_identity = provider_id <> $1",
    )
    .bind(alpha.as_uuid())
    .execute(&db.pool)
    .await
    .expect("keys");
    assert_eq!(candidates(SplitKind::Language).await, vec![hub]);
    assert_eq!(candidates(SplitKind::Gallery).await, vec![hub]);

    let sources = keyed_sources(&db.pool, hub)
        .await
        .expect("sources")
        .expect("under the cap");
    assert_eq!(sources.len(), 3);
    let galleries = sources.iter().filter(|s| !s.title_identity).count();
    assert_eq!(galleries, 2);
    assert!(sources.iter().any(|s| s.language.as_deref() == Some("ja")));
    assert!(sources.iter().any(|s| s.title == "tower of god uncensored"));

    // An applied split of another kind leaves the uncensored repair still to do.
    sqlx::query(
        "INSERT INTO merge_decisions (id, trigger, left_id, right_id, left_title, right_title, \
         verdict, reason, outcome, score, base_score) \
         VALUES (gen_random_uuid(), 'repair_split', $1, $1, 't', 't', 'distinct', \
         'repair_language_split', 'split', 0, 0)",
    )
    .bind(hub.as_uuid())
    .execute(&db.pool)
    .await
    .expect("language split decision");
    assert_eq!(candidates(SplitKind::Uncensored).await, vec![hub]);
    assert_eq!(
        candidates(SplitKind::Language).await,
        Vec::<SeriesId>::new()
    );
}

/// **Language editions never merge, and generated gallery titles are no identity.**
///
/// Owner decisions 2026-12-09: one series per language, and saymanhwa's numbered galleries share
/// one generated title on 40 series, so its path, not its title, identifies a gallery. Matching
/// plan v2, 2.8 and 2.9.
#[tokio::test]
async fn language_editions_and_generated_titles_do_not_merge_on_title() {
    use tankovault_db::repo::matching::series_match_facts;

    let db = TestDb::spawn().await;
    let config = MatchingConfig::default();
    let toons = seed::provider(&db, "toons")
        .config(serde_json::json!({ "matching": { "language_from_path": true } }))
        .create()
        .await;
    for path in [
        "/en/action/tower-of-god/list",
        "/fr/action/tower-of-god/list",
    ] {
        register_source_stub(&db.pool, toons, path, "Tower of God", &config)
            .await
            .expect("register");
    }
    let editions: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT series_id FROM series_sources WHERE provider_id = $1 ORDER BY language",
    )
    .bind(toons.as_uuid())
    .fetch_all(&db.pool)
    .await
    .expect("editions");
    assert_ne!(
        editions[0], editions[1],
        "the French edition must not attach"
    );
    let (en, fr) = (
        SeriesId::from_uuid(editions[0]),
        SeriesId::from_uuid(editions[1]),
    );
    let facts = series_match_facts(&db.pool, &[en]).await.expect("facts");
    assert_eq!(facts[0].languages, vec!["en".to_owned()]);
    let refused = merge_series(&db.pool, en, fr, None, "merged").await;
    assert!(matches!(refused, Err(DbError::Conflict(_))), "{refused:?}");

    let galleries = seed::provider(&db, "galleries")
        .config(serde_json::json!({ "matching": { "identity": "path" } }))
        .create()
        .await;
    for path in ["/g/1759", "/g/1760"] {
        register_source_stub(
            &db.pool,
            galleries,
            path,
            "Chinese 3D Adult Images",
            &config,
        )
        .await
        .expect("register");
    }
    let parts: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT DISTINCT series_id FROM series_sources WHERE provider_id = $1")
            .bind(galleries.as_uuid())
            .fetch_all(&db.pool)
            .await
            .expect("galleries");
    assert_eq!(
        parts.len(),
        2,
        "a generated title must not attach a gallery"
    );
    let facts = series_match_facts(&db.pool, &[SeriesId::from_uuid(parts[0])])
        .await
        .expect("facts");
    assert!(!facts[0].canonical_listed);
    assert_eq!(facts[0].source_titles, Vec::<String>::new());
}

/// **A catalogue page registers language editions and galleries apart, as single stubs do.**
///
/// A page is resolved entry by entry but its sources were written after the loop, so the French
/// entry saw the English series with no source, hence no language, and attached to it; and a
/// gallery attached by its generated title before the policy was checked.
#[tokio::test]
async fn a_bulk_page_keeps_language_editions_and_galleries_apart() {
    use tankovault_db::repo::catalog::register_source_stubs;

    let db = TestDb::spawn().await;
    let config = MatchingConfig::default();
    let toons = seed::provider(&db, "toons")
        .config(serde_json::json!({ "matching": { "language_from_path": true } }))
        .create()
        .await;
    let galleries = seed::provider(&db, "galleries")
        .config(serde_json::json!({ "matching": { "identity": "path" } }))
        .create()
        .await;
    for (provider, entries) in [
        (
            toons,
            vec![
                ("/en/action/tower-of-god/list", "Tower of God"),
                ("/fr/action/tower-of-god/list", "Tower of God"),
            ],
        ),
        (
            galleries,
            vec![
                ("/g/1759", "Chinese 3D Adult Images"),
                ("/g/1760", "Chinese 3D Adult Images"),
            ],
        ),
    ] {
        assert_eq!(
            register_source_stubs(&db.pool, provider, &entries, &config)
                .await
                .expect("register"),
            2
        );
        let series: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT series_id) FROM series_sources WHERE provider_id = $1",
        )
        .bind(provider.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("series");
        assert_eq!(series, 2, "{entries:?} must land on two series");
    }
}

/// A provider that reads the language from the first path segment.
async fn language_provider(db: &TestDb, name: &str) -> ProviderId {
    seed::provider(db, name)
        .config(serde_json::json!({ "matching": { "language_from_path": true } }))
        .create()
        .await
}

/// The series a registered source path landed on.
async fn series_of_path(db: &TestDb, path: &str) -> uuid::Uuid {
    sqlx::query_scalar("SELECT series_id FROM series_sources WHERE source_path = $1")
        .bind(path)
        .fetch_one(&db.pool)
        .await
        .expect("registered source")
}

/// Waits until another session of this test's database is waiting on a lock.
///
/// Panics after ten seconds: the operation under test never blocked, so it ran without the lock.
async fn wait_until_a_backend_blocks(db: &TestDb) {
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
              WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&db.pool)
        .await
        .expect("pg_stat_activity");
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the operation under test never waited for the series lock");
}

/// **A third English listing attaches to the English edition, not to a new series.**
///
/// With English and French editions on file, both entered the attach decision as equal title
/// matches, so the decision was ambiguous and the English listing became a third series and a
/// review row instead of joining its own edition.
#[tokio::test]
async fn an_english_listing_joins_the_english_edition_beside_a_french_one() {
    let db = TestDb::spawn().await;
    let config = MatchingConfig::default();
    let toons = language_provider(&db, "toons").await;
    let mirror = language_provider(&db, "mirror").await;
    for path in [
        "/en/action/tower-of-god/list",
        "/fr/action/tower-of-god/list",
    ] {
        register_source_stub(&db.pool, toons, path, "Tower of God", &config)
            .await
            .expect("register edition");
    }
    register_source_stub(
        &db.pool,
        mirror,
        "/en/tower-of-god",
        "Tower of God",
        &config,
    )
    .await
    .expect("register mirror");

    let english = series_of_path(&db, "/en/action/tower-of-god/list").await;
    assert_ne!(
        english,
        series_of_path(&db, "/fr/action/tower-of-god/list").await
    );
    assert_eq!(series_of_path(&db, "/en/tower-of-god").await, english);
}

/// **A registration waits for a concurrent one before judging the series' language.**
///
/// The language check and the attach ran without a lock on the series, so an English and a French
/// registration against a series with no known language both passed and both attached, leaving
/// one series with two language editions.
#[tokio::test]
async fn concurrent_registrations_cannot_attach_two_languages_to_one_series() {
    let db = TestDb::spawn().await;
    let toons = language_provider(&db, "toons").await;
    let series = insert_series_directly(&db, "Tower of God").await;

    // Stands in for the English registration: holds the series lock until its source commits.
    let mut english = db.pool.begin().await.expect("begin");
    sqlx::query("SELECT 1 FROM series WHERE id = $1 FOR UPDATE")
        .bind(series.as_uuid())
        .execute(&mut *english)
        .await
        .expect("lock the series");
    let pool = db.pool.clone();
    let french = tokio::spawn(async move {
        register_source_stub(
            &pool,
            toons,
            "/fr/action/tower-of-god/list",
            "Tower of God",
            &MatchingConfig::default(),
        )
        .await
    });
    wait_until_a_backend_blocks(&db).await;
    sqlx::query(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) \
         VALUES ($1, $2, '/en/action/tower-of-god/list', 'Tower of God', 'tower of god')",
    )
    .bind(series.as_uuid())
    .bind(toons.as_uuid())
    .execute(&mut *english)
    .await
    .expect("attach the English source");
    english.commit().await.expect("commit");

    french.await.expect("join").expect("register");
    assert_ne!(
        series_of_path(&db, "/fr/action/tower-of-god/list").await,
        series.as_uuid()
    );
}

/// **A merge waits for a concurrent change to its survivor before comparing languages.**
///
/// The language check ran before either series was locked, so two merges into one survivor that
/// had no known language could each pass, one bringing English and one French.
#[tokio::test]
async fn concurrent_merges_cannot_bring_two_languages_into_one_survivor() {
    let db = TestDb::spawn().await;
    let toons = language_provider(&db, "toons").await;
    let survivor = insert_series_directly(&db, "Tower of God").await;
    let french = insert_series_directly(&db, "Tower of God").await;
    let attach = |series: SeriesId, path: &'static str| {
        sqlx::query(
            "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
             provider_title_normalized) VALUES ($1, $2, $3, 'Tower of God', 'tower of god')",
        )
        .bind(series.as_uuid())
        .bind(toons.as_uuid())
        .bind(path)
    };
    attach(french, "/fr/action/tower-of-god/list")
        .execute(&db.pool)
        .await
        .expect("French source");

    // Stands in for the other merge: holds the survivor until its English source has moved in.
    let mut other = db.pool.begin().await.expect("begin");
    sqlx::query("SELECT 1 FROM series WHERE id = $1 FOR UPDATE")
        .bind(survivor.as_uuid())
        .execute(&mut *other)
        .await
        .expect("lock the survivor");
    let pool = db.pool.clone();
    let merge =
        tokio::spawn(async move { merge_series(&pool, survivor, french, None, "merged").await });
    wait_until_a_backend_blocks(&db).await;
    attach(survivor, "/en/action/tower-of-god/list")
        .execute(&mut *other)
        .await
        .expect("English source");
    other.commit().await.expect("commit");

    assert!(
        matches!(merge.await.expect("join"), Err(DbError::Conflict(_))),
        "the French series must not merge into an English survivor"
    );
}

/// **Flagging an ingest attach succeeds once and stores the flag.**
///
/// An attach journals the series against itself; the flag was committed before `suppress_pair`
/// rejected the equal ids, so the first click answered 409 and a retry reported "already flagged".
#[tokio::test]
async fn flagging_an_ingest_attach_succeeds() {
    use tankovault_db::repo::matching::flag_merge_decision;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    register_source_stub(
        &db.pool,
        beta,
        "/manga/berserk",
        "BERSERK",
        &MatchingConfig::default(),
    )
    .await
    .expect("register stub");
    let id: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM merge_decisions WHERE trigger = 'ingest_attach'")
            .fetch_one(&db.pool)
            .await
            .expect("attach row");
    assert!(
        flag_merge_decision(&db.pool, id, None, "wrong work")
            .await
            .expect("flag")
    );
    assert!(
        !flag_merge_decision(&db.pool, id, None, "wrong work")
            .await
            .expect("second flag")
    );
}

/// **A batch registration journals only the attach that was filed.**
///
/// A page listing `/same` as both "Berserk" and "Vagabond" journalled an attach to each series,
/// but the insert keeps one row per path, so one journal row described an attach that never
/// happened.
#[tokio::test]
async fn a_batch_registration_journals_only_the_filed_attach() {
    use tankovault_db::repo::catalog::register_source_stubs;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    ingest(&db, alpha, &plain("Berserk"), &[1.0]).await;
    ingest(&db, alpha, &plain("Vagabond"), &[1.0]).await;
    register_source_stubs(
        &db.pool,
        beta,
        &[("/same", "Berserk"), ("/same", "Vagabond")],
        &MatchingConfig::default(),
    )
    .await
    .expect("register");
    let journalled: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT survivor_id FROM merge_decisions WHERE trigger = 'ingest_attach'",
    )
    .fetch_all(&db.pool)
    .await
    .expect("attach rows");
    let filed: uuid::Uuid = sqlx::query_scalar(
        "SELECT series_id FROM series_sources WHERE provider_id = $1 AND source_path = '/same'",
    )
    .bind(beta.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("filed source");
    assert_eq!(journalled, vec![filed]);
}

/// **The three lookups agree on whether a tracker-written canonical is listed.**
///
/// `canonical_listed` is computed in `find_candidates`, `find_candidates_multi`,
/// `series_match_facts` and `series_identity_titles`. A phantom source whose listing equals the `AniList` canonical made that
/// canonical a primary identity on any copy that forgot the phantom rule.
#[tokio::test]
async fn every_lookup_agrees_on_canonical_listed() {
    use tankovault_db::repo::matching::series_match_facts;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let renamed = ingest(&db, alpha, &plain("Actual Work"), &[1.0]).await;
    let listed = ingest(&db, alpha, &plain("Wrong Work Two"), &[1.0]).await;
    for (series, title) in [(renamed, "Wrong Work"), (listed, "Wrong Work Two")] {
        sqlx::query(
            "UPDATE series SET canonical_title = $2, normalized_title = lower($2), \
             title_source = 'anilist' WHERE id = $1",
        )
        .bind(series.as_uuid())
        .bind(title)
        .execute(&db.pool)
        .await
        .expect("rename");
    }
    sqlx::query(
        "INSERT INTO series_sources (series_id, provider_id, source_path, provider_title, \
         provider_title_normalized) VALUES ($1, $2, '/phantom', 'Wrong Work', 'wrong work')",
    )
    .bind(renamed.as_uuid())
    .bind(alpha.as_uuid())
    .execute(&db.pool)
    .await
    .expect("phantom");

    let facts = series_match_facts(&db.pool, &[renamed, listed])
        .await
        .expect("facts");
    for (series, expected) in [(renamed, false), (listed, true)] {
        let fact = facts.iter().find(|f| f.series_id == series).expect("fact");
        assert_eq!(fact.canonical_listed, expected, "facts {series:?}");
        let query = if expected {
            "wrong work two"
        } else {
            "wrong work"
        };
        let single = find_candidates(&db.pool, query, 10).await.expect("single");
        let batched = find_candidates_multi(&db.pool, &[query.to_owned()], 10)
            .await
            .expect("batched");
        for cs in [&single, &batched[0].1] {
            let c = cs
                .iter()
                .find(|c| c.series_id == series)
                .expect("candidate");
            assert_eq!(c.canonical_listed, expected, "candidates {query}");
        }
        let identity = tankovault_db::repo::catalog::series_identity_titles(&db.pool, series)
            .await
            .expect("identity")
            .expect("series");
        assert_eq!(identity.canonical_listed, expected, "identity {series:?}");
    }
}

/// Tracker ids a provider publishes block a pair with no title in common, and a rescan that no
/// longer lists them takes them back. Before WP4 they were parsed nowhere, so two listings of
/// one work under unrelated titles never met; and a full scan fetched before a fast scan committed
/// could write its older ids back over the newer ones. Matching plan v2, WP4.
#[tokio::test]
async fn a_published_tracker_id_pairs_series_with_no_title_in_common() {
    use tankovault_db::repo::catalog::replace_source_external_ids;
    use tankovault_db::repo::matching::{find_duplicate_pairs, series_match_facts};
    use tankovault_domain::{ExternalIdKind, SeriesSourceId};

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let english = ingest(&db, alpha, &plain("Solo Leveling"), &[1.0]).await;
    let romaji = ingest(&db, beta, &plain("Na Honjaman Level Up"), &[1.0]).await;
    assert_eq!(
        find_duplicate_pairs(&db.pool, 50).await.expect("pairs"),
        Vec::new()
    );

    let source_of = |series: SeriesId| {
        let pool = db.pool.clone();
        async move {
            let id: uuid::Uuid =
                sqlx::query_scalar("SELECT id FROM series_sources WHERE series_id = $1")
                    .bind(series.as_uuid())
                    .fetch_one(&pool)
                    .await
                    .expect("source");
            SeriesSourceId::from_uuid(id)
        }
    };
    let ids = vec![(ExternalIdKind::AniList, "42".to_owned())];
    let fetched = time::OffsetDateTime::now_utc();
    for series in [english, romaji] {
        assert!(
            replace_source_external_ids(&db.pool, source_of(series).await, &ids, fetched)
                .await
                .expect("ids")
        );
    }
    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert_eq!(pairs, vec![(english.min(romaji), english.max(romaji))]);
    let facts = series_match_facts(&db.pool, &[english])
        .await
        .expect("facts");
    assert_eq!(facts[0].source_ids, vec!["anilist:42".to_owned()]);

    let later = fetched + time::Duration::seconds(1);
    assert!(
        replace_source_external_ids(&db.pool, source_of(romaji).await, &[], later)
            .await
            .expect("cleared")
    );
    // A slower scan that fetched before the clearing one must not bring the id back.
    assert!(
        !replace_source_external_ids(&db.pool, source_of(romaji).await, &ids, fetched)
            .await
            .expect("stale")
    );
    assert_eq!(
        find_duplicate_pairs(&db.pool, 50).await.expect("pairs"),
        Vec::new(),
        "an id the provider stopped listing is not evidence"
    );
}

/// The SQL `title_folded` behind the blocking indexes and the Rust `folded_key` the scorer reads
/// must agree byte for byte; a drift silently stops pairs from blocking. Matching plan v2, WP5.
#[tokio::test]
async fn title_folded_matches_its_rust_twin() {
    use tankovault_domain::title_keys::folded_key;

    let db = TestDb::spawn().await;
    let corpus: Vec<String> = [
        "the beginning after the end",
        "beginning after the end",
        "kimi wo wo aishiteru",
        "wo",
        "the",
        "a",
        "an apple",
        "shoujo koukou",
        "ooo uuu ouou",
        "tower of god 2",
        "나 혼자만 레벨업",
        "sss급",
        "re zero the",
        "",
    ]
    .iter()
    .map(|t| (*t).to_owned())
    .chain(
        [
            "Solo Leveling",
            "Ōoku",
            "The World After the Fall",
            "Wo Wo Wo",
        ]
        .iter()
        .map(|t| normalize_title(t)),
    )
    .collect();
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT k, title_folded(k) FROM unnest($1::text[]) AS k")
            .bind(&corpus)
            .fetch_all(&db.pool)
            .await
            .expect("fold");
    for (key, folded) in rows {
        assert_eq!(folded, folded_key(&key), "folding {key:?}");
    }
}

/// Two romanisations of one title (`Shoujo`/`Shojo`) share no compact key, so the sweep never
/// paired them. Matching plan v2, WP5.
#[tokio::test]
async fn the_duplicate_sweep_blocks_on_the_folded_title_key() {
    use tankovault_db::repo::matching::find_duplicate_pairs;

    let db = TestDb::spawn().await;
    let alpha = seed::provider(&db, "alpha").create().await;
    let beta = seed::provider(&db, "beta").create().await;
    let long = ingest(&db, alpha, &plain("Koukou no Shoujo"), &[1.0]).await;
    let short = ingest(&db, beta, &plain("Koko no Shojo"), &[1.0]).await;
    ingest(&db, alpha, &plain("Vinland Saga"), &[1.0]).await;
    assert_ne!(long, short);
    let pairs = find_duplicate_pairs(&db.pool, 50).await.expect("pairs");
    assert_eq!(pairs, vec![(long.min(short), long.max(short))]);
}

/// A pair judged again replaces its shadow row instead of adding one, so the diff counts current
/// disagreements; and a merged-away side still reads back, untitled. Matching plan v2, WP9.
#[tokio::test]
async fn shadow_verdicts_keep_one_row_per_pair_and_survive_a_merge() {
    use tankovault_db::repo::matching::{
        ShadowCell, ShadowVerdict, record_shadow_verdicts, shadow_diff, shadow_sample,
    };

    let db = TestDb::spawn().await;
    let a = insert_series_directly(&db, "Koukou no Shoujo").await;
    let b = insert_series_directly(&db, "Koko no Shojo").await;
    let row = |v2: &'static str| ShadowVerdict {
        pair: (b, a),
        model_version: "test",
        v1: ("distinct", "below_review_floor"),
        v2: (v2, "v2_score_review"),
        v2_score: 5.0,
        comparison: serde_json::json!({ "title": "folded" }),
    };
    record_shadow_verdicts(&db.pool, &[row("review")])
        .await
        .expect("first");
    record_shadow_verdicts(&db.pool, &[row("auto")])
        .await
        .expect("second");
    assert_eq!(
        shadow_diff(&db.pool, "test").await.expect("diff"),
        vec![ShadowCell {
            v1: "distinct".into(),
            v2: "auto".into(),
            pairs: 1
        }]
    );

    merge_series(&db.pool, a, b, None, "merged")
        .await
        .expect("merge");
    let sample = shadow_sample(&db.pool, "test", ("distinct", "auto"), 10)
        .await
        .expect("sample");
    assert_eq!(sample.len(), 1);
    assert_eq!(
        sample[0].pair,
        (a.as_uuid().min(b.as_uuid()), a.as_uuid().max(b.as_uuid()))
    );
    assert!(sample[0].titles.0.is_none() || sample[0].titles.1.is_none());
}

/// An operator's queue decision becomes a labelled row with the evidence the sweep judged, and
/// a later judgement of the pair replaces the earlier one. Before WP8 the 7 operator decisions in
/// production were recorded nowhere the eval set could read. Matching plan v2, WP8.
#[tokio::test]
async fn a_queue_decision_is_exported_as_a_labelled_row() {
    use tankovault_db::repo::matching::{
        LabelSource, MatchLabel, NewMergeDecision, export_labels, label_pair,
        record_merge_decisions,
    };

    let db = TestDb::spawn().await;
    let left = insert_series_directly(&db, "Koukou no Shoujo").await;
    let right = insert_series_directly(&db, "Koko no Shojo").await;
    let pair = (left.min(right), left.max(right));
    assert!(
        !label_pair(
            &db.pool,
            pair,
            MatchLabel::Same,
            LabelSource::Operator,
            None
        )
        .await
        .expect("label"),
        "nothing journalled, nothing to label"
    );

    let evidence = serde_json::json!({
        "trigram_similarity": 0.5,
        "left": { "normalized_title": "koukou no shoujo" },
        "right": { "normalized_title": "koko no shojo" },
    });
    let empty = serde_json::json!([]);
    record_merge_decisions(
        &db.pool,
        &[NewMergeDecision {
            sweep_id: None,
            trigger: "sweep_new",
            actor: None,
            pair,
            titles: ("Koukou no Shoujo", "Koko no Shojo"),
            verdict: "review",
            reason: "no_structural_identity",
            blocked_by: &[],
            outcome: "queued",
            survivor_id: None,
            absorbed_id: None,
            score: 0.7,
            base_score: 0.5,
            signals: &["near_identical"],
            terms: &empty,
            evidence: &evidence,
            policy: &serde_json::json!({}),
            undo: None,
        }],
    )
    .await
    .expect("journal");

    for label in [MatchLabel::Different, MatchLabel::Same] {
        assert!(
            label_pair(
                &db.pool,
                (pair.1, pair.0),
                label,
                LabelSource::QueueDismiss,
                None
            )
            .await
            .expect("label")
        );
    }
    let rows = export_labels(&db.pool).await.expect("export");
    assert_eq!(rows.len(), 1, "one row per pair");
    assert_eq!(rows[0]["label"], "same");
    assert_eq!(rows[0]["stratum"], "operator_queue_dismiss");
    assert_eq!(rows[0]["evidence"], evidence);

    // The merge route labels only after `operator_merge` succeeds, so the label must still find
    // the sweep's evidence once the operator's own decision (which carries none) is journalled.
    tankovault_db::repo::matching::operator_merge(&db.pool, left, right, None, false)
        .await
        .expect("merge");
    assert!(
        label_pair(
            &db.pool,
            pair,
            MatchLabel::Same,
            LabelSource::QueueMerge,
            None
        )
        .await
        .expect("label after merge")
    );
    let rows = export_labels(&db.pool).await.expect("export");
    assert_eq!(rows[0]["stratum"], "operator_queue_merge");
    assert_eq!(
        rows[0]["evidence"], evidence,
        "the merge must not shadow the evidence"
    );
}

/// **A reader watching both sides of a pair counts once.**
///
/// The impact order counted watchlist entries, so one reader on both series outranked two
/// readers on one. Review of PR 852.
#[tokio::test]
async fn impact_order_counts_a_reader_on_both_sides_once() {
    use tankovault_db::repo::matching::{
        QueueOrder, list_open_merge_candidates_by, record_merge_candidate,
    };

    let db = TestDb::spawn().await;
    let a = insert_series_directly(&db, "Alpha Saga").await;
    let b = insert_series_directly(&db, "Alpha Saga Novel").await;
    let reader = seed::user(&db, "both").create().await;
    for s in [a, b] {
        watchlist_upsert(&db.pool, reader, s, WatchStatus::Reading, true)
            .await
            .expect("watch");
    }
    record_merge_candidate(&db.pool, a, b, 0.7, &[], "test")
        .await
        .expect("queue");
    let rows = list_open_merge_candidates_by(&db.pool, 10, 0.0, QueueOrder::Impact)
        .await
        .expect("list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].watchers, 1);
}

/// **A pair rejudged into agreement leaves the shadow diff.**
///
/// Agreements were never written, so a pair that disagreed once and then agreed kept its old row,
/// and `shadow_diff` reported a disagreement that no longer held.
#[tokio::test]
async fn an_agreeing_rejudgement_removes_the_shadow_row() {
    use tankovault_db::repo::matching::{ShadowVerdict, record_shadow_verdicts, shadow_diff};

    let db = TestDb::spawn().await;
    let a = insert_series_directly(&db, "Koukou no Shoujo").await;
    let b = insert_series_directly(&db, "Koko no Shojo").await;
    let row = |v2: &'static str| ShadowVerdict {
        pair: (a, b),
        model_version: "test",
        v1: ("review", "near_identical"),
        v2: (v2, "v2_score_review"),
        v2_score: 5.0,
        comparison: serde_json::json!({ "title": "folded" }),
    };
    record_shadow_verdicts(&db.pool, &[row("distinct")])
        .await
        .expect("disagreement");
    assert_eq!(shadow_diff(&db.pool, "test").await.expect("diff").len(), 1);
    record_shadow_verdicts(&db.pool, &[row("review")])
        .await
        .expect("agreement");
    assert_eq!(
        shadow_diff(&db.pool, "test").await.expect("diff"),
        Vec::<tankovault_db::repo::matching::ShadowCell>::new()
    );
}
