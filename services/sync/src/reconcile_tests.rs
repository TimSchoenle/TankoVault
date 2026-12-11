//! Tests reconciliation, driving [`crate::engine`] through its real entry points against a
//! migrated Postgres and a [`FakeProvider`]. Opt-in: gated behind `integration`, requires Docker.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use time::OffsetDateTime;

use secrecy::SecretString;
use tankovault_auth::Sealer;
use tankovault_config::MatchingConfig;
use tankovault_db::repo::catalog::{ScannedSeries, SeriesUpsert, ingest_series};
use tankovault_db::repo::providers::{self, NewProvider};
use tankovault_db::repo::{recsys, sync, tracking};
use tankovault_domain::MetadataPriority;
use tankovault_domain::{
    AccountStatus, AdapterKind, ContentType, Politeness, ProviderId, SeriesId, SeriesStatus,
    UserId, WatchStatus, normalize_title,
};
use tankovault_test_support::TestDb;

use crate::engine::SyncEngine;
use crate::mapping::ConflictPolicy;
use crate::provider::{
    ExternalProvider, OAuthTokens, RemoteEntry, RemoteMetadata, RemoteTag, Viewer,
};

/// The provider slug every test in this module links.
const SLUG: &str = "fake";

/// One recorded `save_entry` call: the only remote side effect the engine has.
#[derive(Debug, Clone, PartialEq)]
struct RemoteWrite {
    external_id: String,
    status: WatchStatus,
    progress: f64,
}

/// Shared, observable state behind [`FakeProvider`], so a test can inspect the remote writes
/// after the engine has consumed its `Box<dyn ExternalProvider>`.
#[derive(Default)]
struct FakeState {
    /// What `fetch_list` returns.
    list: Mutex<Vec<RemoteEntry>>,
    /// What `search` resolves any title to.
    search: Mutex<Option<String>>,
    /// Every `save_entry` call, in order.
    writes: Mutex<Vec<RemoteWrite>>,
    /// Whether the fake offers public metadata; off so reconciliation tests see no enrichment.
    public_api: std::sync::atomic::AtomicBool,
    /// What a public title search returns.
    public_title_hit: Mutex<Option<RemoteMetadata>>,
    /// What a public by-id lookup returns per id; an absent id is a failed lookup.
    public_by_id: Mutex<HashMap<String, Option<RemoteMetadata>>>,
}

impl FakeState {
    fn writes(&self) -> Vec<RemoteWrite> {
        self.writes.lock().expect("writes mutex").clone()
    }
}

/// A minimal [`ExternalProvider`] whose list, search result and recorded writes a test controls.
struct FakeProvider(Arc<FakeState>);

#[async_trait]
impl ExternalProvider for FakeProvider {
    fn slug(&self) -> &'static str {
        SLUG
    }
    fn display_name(&self) -> &'static str {
        "Fake"
    }
    fn authorize_url(&self) -> String {
        "https://fake.invalid/authorize".to_owned()
    }
    async fn exchange_code(&self, _code: &SecretString) -> anyhow::Result<OAuthTokens> {
        unreachable!("linking goes through the fixture, not an OAuth exchange")
    }
    async fn refresh(&self, _refresh_token: &SecretString) -> anyhow::Result<OAuthTokens> {
        unreachable!("the fixture stores a token that never expires")
    }
    async fn viewer(&self, _access_token: &SecretString) -> anyhow::Result<Viewer> {
        Ok(Viewer {
            id: "1".to_owned(),
            name: "fake-viewer".to_owned(),
        })
    }
    async fn fetch_list(
        &self,
        _access_token: &SecretString,
        _viewer: &Viewer,
    ) -> anyhow::Result<Vec<RemoteEntry>> {
        Ok(self.0.list.lock().expect("list mutex").clone())
    }
    async fn search(
        &self,
        _access_token: &SecretString,
        _title: &str,
    ) -> anyhow::Result<Option<String>> {
        Ok(self.0.search.lock().expect("search mutex").clone())
    }
    fn supports_public_metadata(&self) -> bool {
        self.0.public_api.load(std::sync::atomic::Ordering::Relaxed)
    }
    async fn fetch_public_metadata_by_title(
        &self,
        _title: &str,
    ) -> anyhow::Result<Option<RemoteMetadata>> {
        Ok(self.0.public_title_hit.lock().expect("title mutex").clone())
    }
    async fn fetch_public_metadata_by_id(
        &self,
        external_id: &str,
    ) -> anyhow::Result<Option<RemoteMetadata>> {
        self.0
            .public_by_id
            .lock()
            .expect("by-id mutex")
            .get(external_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("lookup of {external_id} failed"))
    }
    async fn save_entry(
        &self,
        _access_token: &SecretString,
        external_id: &str,
        status: WatchStatus,
        progress: f64,
    ) -> anyhow::Result<()> {
        self.0
            .writes
            .lock()
            .expect("writes mutex")
            .push(RemoteWrite {
                external_id: external_id.to_owned(),
                status,
                progress,
            });
        Ok(())
    }
}

/// A migrated database, a linked account, one local series and the engine under test.
struct Fixture {
    db: TestDb,
    engine: SyncEngine,
    remote: Arc<FakeState>,
    user: UserId,
    series: SeriesId,
    /// The local scraping provider, so a test can re-scrape the series the fixture ingested.
    provider: ProviderId,
}

/// The local series' canonical title. Remote entries reuse it verbatim so the title matcher
/// resolves them with an exact normalized match (similarity 1.0), keeping these tests about
/// merge semantics instead of matcher tuning.
const TITLE: &str = "Solo Leveling";

impl Fixture {
    async fn spawn() -> Self {
        let db = TestDb::spawn().await;
        let user = db.seed_user("reader", &[], AccountStatus::Active).await;

        let provider_id = providers::create(
            &db.pool,
            NewProvider {
                slug: "local-source".to_owned(),
                name: "Local Source".to_owned(),
                base_url: "https://local.invalid".to_owned(),
                adapter: AdapterKind::GenericConfig,
                config: serde_json::json!({}),
                politeness: Politeness::default(),
                preset_slug: None,
            },
        )
        .await
        .expect("create local provider")
        .id;

        let series = ingest_series(
            &db.pool,
            &ScannedSeries {
                provider_id,
                source_path: "/manga/solo-leveling".to_owned(),
                provider_title: Some(TITLE.to_owned()),
                meta: SeriesUpsert {
                    canonical_title: TITLE.to_owned(),
                    normalized_title: normalize_title(TITLE),
                    description: None,
                    cover_url: None,
                    content_type: ContentType::Unknown,
                    status: SeriesStatus::Unknown,
                    release_year: None,
                },
                alt_titles: Vec::new(),
                tags: Vec::new(),
                authors: Vec::new(),
                chapters: Vec::new(),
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
        .expect("ingest local series")
        .series_id;

        let remote = Arc::new(FakeState::default());
        let mut providers_map: HashMap<&'static str, Box<dyn ExternalProvider>> = HashMap::new();
        providers_map.insert(SLUG, Box::new(FakeProvider(remote.clone())));

        let engine = SyncEngine::new(
            db.pool.clone(),
            Sealer::new(&[7u8; 32]),
            ConflictPolicy::NewestWins,
            serde_json::from_value::<MetadataPriority>(serde_json::json!({}))
                .expect("default metadata priority"),
            // Empty: these tests assert what reconciliation writes, and a shipped blocklist term
            // appearing in a fixture would silently change that answer.
            tankovault_domain::TermBlocklist::default(),
            &MatchingConfig::default(),
            providers_map,
        );

        // Link the account by storing a sealed token directly: `link` would go through an OAuth
        // exchange the fake cannot perform, and every test needs the same never-expiring token.
        let sealed = Sealer::new(&[7u8; 32])
            .seal_string(&SecretString::from("access-token"))
            .expect("seal test token");
        sync::upsert_account(&db.pool, user, SLUG, &sealed, None, None)
            .await
            .expect("link fake account");

        Self {
            db,
            engine,
            remote,
            user,
            series,
            provider: provider_id,
        }
    }

    /// Re-scrapes the fixture's series from the local adapter, carrying `tags`.
    ///
    /// Same provider and source path, so this converges on the same canonical series
    /// instead of creating a second one.
    async fn rescrape_with_tags(&self, tags: Vec<String>) {
        ingest_series(
            &self.db.pool,
            &ScannedSeries {
                provider_id: self.provider,
                source_path: "/manga/solo-leveling".to_owned(),
                provider_title: Some(TITLE.to_owned()),
                meta: SeriesUpsert {
                    canonical_title: TITLE.to_owned(),
                    normalized_title: normalize_title(TITLE),
                    description: None,
                    cover_url: None,
                    content_type: ContentType::Unknown,
                    status: SeriesStatus::Unknown,
                    release_year: None,
                },
                alt_titles: Vec::new(),
                tags,
                authors: Vec::new(),
                chapters: Vec::new(),
                external_ids: Vec::new(),
                external_ids_seen_at: time::OffsetDateTime::now_utc(),
                content_hash: vec![2],
            },
            &MatchingConfig::default(),
            &MetadataPriority::default(),
            &tankovault_domain::TermBlocklist::default(),
            &tankovault_domain::AdultTagSet::defaults(),
        )
        .await
        .expect("re-scrape local series");
    }

    /// The fixture series' tag links and adaptation source, read through the feature
    /// extractor's own query instead of a hand-written one; this is the path the recommender
    /// uses, so it is the path worth asserting on.
    async fn recsys_facts(&self) -> (Vec<(String, f32)>, Option<String>) {
        let facts = recsys::list_series_facts(&self.db.pool, None, 10)
            .await
            .expect("read series facts")
            .into_iter()
            .find(|r| r.series_id == self.series)
            .expect("the fixture series has facts")
            .facts;
        (facts.tags, facts.source)
    }

    /// The appeal signals the prior is computed from, for the fixture series.
    async fn prior_inputs(&self) -> recsys::PriorInputs {
        recsys::prior_inputs_for(&self.db.pool, &[self.series], &[])
            .await
            .expect("read prior inputs")
            .pop()
            .expect("the fixture series has prior inputs")
    }

    /// Puts the series on the user's watchlist at `status` with whole-chapter `progress`.
    async fn local_state(&self, status: WatchStatus, progress: f64) {
        self.local_state_of(self.series, status, progress).await;
    }

    /// [`Self::local_state`] for any series, so a linked duplicate can be seeded too.
    async fn local_state_of(&self, series_id: SeriesId, status: WatchStatus, progress: f64) {
        tracking::watchlist_upsert(&self.db.pool, self.user, series_id, status, true)
            .await
            .expect("seed watchlist entry");
        tracking::progress_set(&self.db.pool, self.user, series_id, progress)
            .await
            .expect("seed local progress");
    }

    /// Ingests a second local series under its own source path, so the catalogue holds two rows
    /// that a single remote entry can be mapped to: the duplicate the linked-group work exists
    /// for. `title` is deliberately unlike [`TITLE`], so the matcher cannot attach the remote
    /// entry to it by score; only an explicit mapping links it.
    async fn duplicate_series(&self, title: &str) -> SeriesId {
        ingest_series(
            &self.db.pool,
            &ScannedSeries {
                provider_id: self.provider,
                source_path: format!("/manga/{}", normalize_title(title).replace(' ', "-")),
                provider_title: Some(title.to_owned()),
                meta: SeriesUpsert {
                    canonical_title: title.to_owned(),
                    normalized_title: normalize_title(title),
                    description: None,
                    cover_url: None,
                    content_type: ContentType::Unknown,
                    status: SeriesStatus::Unknown,
                    release_year: None,
                },
                alt_titles: Vec::new(),
                tags: Vec::new(),
                authors: Vec::new(),
                chapters: Vec::new(),
                external_ids: Vec::new(),
                external_ids_seen_at: time::OffsetDateTime::now_utc(),
                content_hash: vec![9],
            },
            &MatchingConfig::default(),
            &MetadataPriority::default(),
            &tankovault_domain::TermBlocklist::default(),
            &tankovault_domain::AdultTagSet::defaults(),
        )
        .await
        .expect("ingest duplicate local series")
        .series_id
    }

    /// Maps any series to `external_id`, the multi-series form of [`Self::map`].
    async fn map_series(&self, series_id: SeriesId, external_id: &str) {
        sync::upsert_mapping(
            &self.db.pool,
            series_id,
            SLUG,
            external_id,
            sync::MappingOrigin::Operator,
        )
        .await
        .expect("pre-map series");
    }

    async fn progress_of(&self, series_id: SeriesId) -> Option<f64> {
        tracking::progress_state(&self.db.pool, self.user, series_id)
            .await
            .expect("read local progress")
            .map(|(p, _)| p)
    }

    async fn status_of(&self, series_id: SeriesId) -> Option<WatchStatus> {
        tracking::watchlist_status_get(&self.db.pool, self.user, series_id)
            .await
            .expect("read local status")
    }

    async fn snapshot_of(&self, series_id: SeriesId) -> Option<(Option<f64>, Option<f64>)> {
        sync::get_snapshot(&self.db.pool, series_id, SLUG)
            .await
            .expect("read snapshot")
            .map(|s| (s.last_synced_local_progress, s.last_synced_remote_progress))
    }

    /// Records a common-ancestor snapshot, i.e. pretends a previous reconciliation agreed on
    /// these values. Requires the mapping row, which [`Self::map`] creates.
    async fn snapshot(&self, progress: f64, status: WatchStatus) {
        sync::record_snapshot(
            &self.db.pool,
            &sync::AgreedSnapshot {
                series_id: self.series,
                provider: SLUG,
                local_progress: progress,
                remote_progress: progress,
                local_status: status.as_str(),
                remote_status: status.as_str(),
            },
        )
        .await
        .expect("record snapshot");
    }

    /// Pre-maps the series to `external_id` so `resolve_series` short-circuits.
    async fn map(&self, external_id: &str) {
        sync::upsert_mapping(
            &self.db.pool,
            self.series,
            SLUG,
            external_id,
            sync::MappingOrigin::Operator,
        )
        .await
        .expect("pre-map series");
    }

    fn set_list(&self, entries: Vec<RemoteEntry>) {
        *self.remote.list.lock().expect("list mutex") = entries;
    }

    async fn local_progress(&self) -> Option<f64> {
        tracking::progress_state(&self.db.pool, self.user, self.series)
            .await
            .expect("read local progress")
            .map(|(p, _)| p)
    }

    async fn local_status(&self) -> Option<WatchStatus> {
        tracking::watchlist_status_get(&self.db.pool, self.user, self.series)
            .await
            .expect("read local status")
    }

    async fn stored_snapshot(&self) -> Option<(Option<f64>, Option<f64>)> {
        sync::get_snapshot(&self.db.pool, self.series, SLUG)
            .await
            .expect("read snapshot")
            .map(|s| (s.last_synced_local_progress, s.last_synced_remote_progress))
    }

    async fn pending_conflicts(&self) -> Vec<(String, String, String)> {
        sync::list_pending_conflicts(&self.db.pool, self.user)
            .await
            .expect("list conflicts")
            .into_iter()
            .map(|c| (c.field, c.local_value, c.remote_value))
            .collect()
    }
}

/// A remote entry for [`TITLE`], `updated_at` seconds after the epoch.
fn remote_entry(
    external_id: &str,
    status: WatchStatus,
    progress: f64,
    updated: i64,
) -> RemoteEntry {
    RemoteEntry {
        status,
        progress,
        updated_at: OffsetDateTime::from_unix_timestamp(updated).expect("valid timestamp"),
        metadata: RemoteMetadata {
            external_id: external_id.to_owned(),
            titles: vec![TITLE.to_owned()],
            ..RemoteMetadata::default()
        },
    }
}

/// Far enough in the past that any locally-written row (`updated_at = now()`) is newer, which is
/// what makes `NewestWins` deterministic without a clock seam.
const STALE: i64 = 1_600_000_000; // 2020-09-13

mod reconcile {
    use super::*;

    #[tokio::test]
    async fn excluded_series_touches_neither_side() {
        // Excluded series must not be read or written by either direction, so a divergence
        // that would otherwise conflict stays divergent.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 12.0).await;
        f.map("m1").await;
        tracking::set_sync_excluded(&f.db.pool, f.user, f.series, true)
            .await
            .expect("exclude from sync");
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 99.0, STALE)]);

        let report = f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(report.fetched, 1);
        assert_eq!(report.updated, 0, "no local write for an excluded series");
        assert!(
            f.remote.writes().is_empty(),
            "no remote write for an excluded series"
        );
        assert_eq!(f.local_progress().await, Some(12.0));
    }

    #[tokio::test]
    async fn series_absent_on_the_remote_is_created_from_local_state() {
        // A watchlist entry mapped to a remote id absent from the fetched list is created
        // there outright, local authoritative, seeding a snapshot for the next run.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Paused, 31.0).await;
        f.map("m1").await;
        f.set_list(Vec::new());

        let report = f.engine.push(SLUG, f.user, None).await.expect("push");

        assert_eq!(report.considered, 1);
        assert_eq!(report.pushed, 1);
        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Paused,
                progress: 31.0,
            }]
        );
        assert_eq!(f.stored_snapshot().await, Some((Some(31.0), Some(31.0))));
    }

    #[tokio::test]
    async fn unmapped_local_series_is_reported_not_pushed() {
        // No mapping and no remote search hit: the entry is counted `unmapped` instead of
        // silently pushed against a guessed id.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 4.0).await;
        f.set_list(Vec::new());
        *f.remote.search.lock().expect("search mutex") = None;

        let report = f.engine.push(SLUG, f.user, None).await.expect("push");

        assert_eq!(report.unmapped, 1);
        assert_eq!(f.remote.writes(), vec![]);
    }

    #[tokio::test]
    async fn only_the_remote_moved_so_the_local_row_is_pulled() {
        // Ancestor says both sides last agreed at 5. Only the remote advanced, so this is not a
        // conflict and the policy is irrelevant: `LocalWins` must still pull.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 9.0, STALE)]);

        let report = f
            .engine
            .pull(SLUG, f.user, Some(ConflictPolicy::LocalWins))
            .await
            .expect("pull");

        assert_eq!(report.updated, 1);
        assert_eq!(f.local_progress().await, Some(9.0));
        assert!(
            f.remote.writes().is_empty(),
            "a pull must not write to the remote"
        );
        assert_eq!(
            f.stored_snapshot().await,
            Some((Some(9.0), Some(9.0))),
            "the snapshot advances to the agreed value"
        );
    }

    #[tokio::test]
    async fn only_the_local_row_moved_so_one_remote_write_is_issued() {
        // The mirror case, with `RemoteWins`: only the local side changed, so it is not a
        // conflict and the local value is pushed regardless of policy. Exactly one remote write
        // must cover both fields.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 7.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 5.0, STALE)]);

        let report = f
            .engine
            .push(SLUG, f.user, Some(ConflictPolicy::RemoteWins))
            .await
            .expect("push");

        assert_eq!(report.pushed, 1);
        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Reading,
                progress: 7.0,
            }],
            "one write, carrying the local progress and the unchanged status"
        );
        assert_eq!(f.local_progress().await, Some(7.0), "local is untouched");
    }

    #[tokio::test]
    async fn ask_me_conflict_queues_and_leaves_the_ancestor_alone() {
        // Under `AskMe`, a genuine conflict must write to neither side and must not advance the
        // ancestor snapshot, or the next run sees "nothing changed" and the conflict is lost.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 7.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 9.0, STALE)]);

        let report = f
            .engine
            .pull(SLUG, f.user, Some(ConflictPolicy::AskMe))
            .await
            .expect("pull");

        assert_eq!(report.updated, 0);
        assert_eq!(f.remote.writes(), vec![]);
        assert_eq!(f.local_progress().await, Some(7.0));
        assert_eq!(
            f.pending_conflicts().await,
            vec![("progress".to_owned(), "7".to_owned(), "9".to_owned())]
        );
        assert_eq!(
            f.stored_snapshot().await,
            Some((Some(5.0), Some(5.0))),
            "the ancestor must stay at 5 so the conflict is re-detected next run"
        );
    }

    #[tokio::test]
    async fn newest_wins_pulls_when_the_remote_is_the_newer_side() {
        // A genuine conflict under the default policy. The local row was written by
        // `progress_set` just now, so a remote `updated_at` in the future is the only way to
        // make the remote the newer side without a clock seam.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 7.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        let future = OffsetDateTime::now_utc().unix_timestamp() + 3600;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 9.0, future)]);

        f.engine
            .pull(SLUG, f.user, Some(ConflictPolicy::NewestWins))
            .await
            .expect("pull");

        assert_eq!(f.local_progress().await, Some(9.0));
        assert_eq!(f.remote.writes(), vec![]);
    }

    #[tokio::test]
    async fn newest_wins_pushes_when_the_local_row_is_the_newer_side() {
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 7.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 9.0, STALE)]);

        f.engine
            .pull(SLUG, f.user, Some(ConflictPolicy::NewestWins))
            .await
            .expect("pull");

        assert_eq!(f.local_progress().await, Some(7.0));
        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Reading,
                progress: 7.0,
            }]
        );
    }

    #[tokio::test]
    async fn a_first_sync_imports_the_remote_status_without_counting_a_pull_twice() {
        // Imported entries must not also be reported as a pulled status change (double count).
        let f = Fixture::spawn().await;
        f.map("m1").await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Completed, 0.0, STALE)]);

        let report = f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(f.local_status().await, Some(WatchStatus::Completed));
        assert_eq!(
            report.updated, 0,
            "importing the status is not a progress or status pull"
        );
        assert!(f.remote.writes().is_empty(), "both sides already agree");
    }

    #[tokio::test]
    async fn two_remote_ids_resolving_to_one_series_reconcile_it_once() {
        // Two remote works matching one local series must reconcile it once, not replay the
        // merge against a second divergent value, which is what `handled_series` guards against.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 7.0).await;
        f.set_list(vec![
            remote_entry("dup-a", WatchStatus::Reading, 1.0, STALE),
            remote_entry("dup-b", WatchStatus::Reading, 2.0, STALE),
        ]);

        let report = f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(report.fetched, 2);
        assert_eq!(report.matched, 2, "both entries resolve to the same series");
        let writes = f.remote.writes();
        assert_eq!(writes.len(), 1, "the series is reconciled exactly once");
        assert_eq!(writes[0].progress, 7.0);
    }

    #[tokio::test]
    async fn converged_sides_write_nothing() {
        // Both sides already at the ancestor: a run must be a pure no-op. This is the common
        // case, and a regression here means every scheduled tick writes to the provider.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 5.0, STALE)]);

        let report = f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(report.updated, 0);
        assert_eq!(f.remote.writes(), vec![]);
        assert_eq!(f.pending_conflicts().await, vec![]);
    }

    #[tokio::test]
    async fn a_status_only_divergence_pulls_the_remote_status() {
        // Progress agrees; only the status moved on the remote. The status field merges
        // independently of progress, so this must pull the status and issue no remote write.
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Dropped, 5.0, STALE)]);

        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(f.local_status().await, Some(WatchStatus::Dropped));
        assert_eq!(f.remote.writes(), vec![]);
    }

    #[tokio::test]
    async fn an_unmatched_remote_entry_is_recorded_but_not_reconciled() {
        // A remote work with no confident local match is still persisted for the admin
        // console's review queue, and counted `unmatched` instead of dropped.
        let f = Fixture::spawn().await;
        let mut entry = remote_entry("m9", WatchStatus::Reading, 3.0, STALE);
        entry.metadata.titles = vec!["Something Entirely Unrelated".to_owned()];
        f.set_list(vec![entry]);

        let report = f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(report.unmatched, 1);
        assert_eq!(report.matched, 0);
        assert!(
            sync::get_remote_entry(&f.db.pool, f.user, SLUG, "m9")
                .await
                .expect("read remote entry")
                .is_some(),
            "the unmatched entry is kept for operator review"
        );
    }
}

/// The widened recommendation signals, from a fetched list entry to the queries the recommender
/// reads them back with.
mod signals {
    use super::*;

    /// A remote entry carrying every widened signal, on the fixture series' title.
    fn signal_rich_entry(external_id: &str) -> RemoteEntry {
        let mut entry = remote_entry(external_id, WatchStatus::Reading, 5.0, STALE);
        entry.metadata.tags = vec!["Action".to_owned()];
        entry.metadata.themes = vec![
            RemoteTag {
                name: "Regression".to_owned(),
                weight: 0.87,
            },
            RemoteTag {
                name: "Dungeon".to_owned(),
                weight: 0.6,
            },
        ];
        entry.metadata.is_adult = Some(true);
        entry.metadata.external_score = Some(84.0);
        entry.metadata.external_popularity = Some(250_000);
        entry.metadata.external_source = Some("web_novel".to_owned());
        entry
    }

    /// A ranked upstream tag must reach `series_tags.weight` as that rank, and a genre must
    /// reach it at full strength.
    ///
    /// The bug this pins: every column here existed and was read by the model for a whole phase
    /// while nothing wrote any of them, so the recommender's vocabulary silently stayed the ~20
    /// coarse genres and every tag weighed the same. A model reading a column no writer fills
    /// fails as "the recommendations are bland", which points at the ranker, not at the sweep.
    #[tokio::test]
    async fn a_ranked_tag_reaches_the_recommender_with_its_rank_as_the_weight() {
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.set_list(vec![signal_rich_entry("m1")]);

        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        let (mut tags, source) = f.recsys_facts().await;
        tags.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            tags,
            vec![
                ("action".to_owned(), 1.0),
                ("dungeon".to_owned(), 0.6),
                ("regression".to_owned(), 0.87),
            ]
        );
        assert_eq!(source.as_deref(), Some("web_novel"));
    }

    /// The adult flag and the appeal priors must reach the series row.
    ///
    /// The bug this pins: `series.is_adult` defaults to `false`, and an unwritten gate is an
    /// open one. This failing means adult series are visible to every reader (in browse,
    /// search and the shelf alike) as a silent failure with no error anywhere.
    ///
    /// Reads through `adult_gated`, the generated column the gate actually tests, instead of
    /// `is_adult` directly: this asserts that what `AniList` said reaches *the column the read
    /// paths consult*, which is the property that matters and the one a refactor could break
    /// while leaving `is_adult` correctly written.
    #[tokio::test]
    async fn the_adult_flag_and_appeal_signals_reach_the_series_row() {
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.set_list(vec![signal_rich_entry("m1")]);

        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        let inputs = f.prior_inputs().await;
        assert!(
            inputs.adult_gated,
            "the adult gate must not stay at its default"
        );
        assert_eq!(inputs.external_score, Some(84.0));
        assert_eq!(inputs.external_popularity, Some(250_000));
    }

    /// A later scrape must not flatten a rank the enrichment path already stored.
    ///
    /// The bug this pins: an adapter knows a tag's name and nothing else, so it writes weight
    /// 1.0. With a plain `DO UPDATE` the two writers alternate on every sweep: the weight flaps
    /// between 0.87 and 1.0, and because the feature digest moves with it, each flap re-embeds
    /// the series for a change that carries no new information.
    #[tokio::test]
    async fn a_later_scrape_does_not_flatten_an_enriched_tag_weight() {
        let f = Fixture::spawn().await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.set_list(vec![signal_rich_entry("m1")]);
        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        f.rescrape_with_tags(vec!["Regression".to_owned(), "Isekai".to_owned()])
            .await;

        let (tags, _) = f.recsys_facts().await;
        let weight_of = |slug: &str| {
            tags.iter()
                .find(|(s, _)| s == slug)
                .unwrap_or_else(|| panic!("{slug} is missing"))
                .1
        };
        assert_eq!(
            weight_of("regression"),
            0.87,
            "the scrape flattened the rank"
        );
        // A tag only the adapter knows is still added, at the only strength it can state.
        assert_eq!(weight_of("isekai"), 1.0);
    }
}

/// Two local series mapped to one remote entry: the *linked group*.
///
/// The remote keeps a single entry per work, so a value settled against it is settled for every
/// local series mapped to it. Before this module's subject existed, only one of them was ever
/// written: the remote-driven pass reconciled whichever series the mapping resolved to, and the
/// local-driven pass skipped the rest as an already-handled external id, so a duplicate kept a
/// stale frontier for as long as the mapping stood.
mod linked_entries {
    use super::*;

    /// A title the matcher cannot confuse with [`TITLE`], so the second series is linked only by
    /// the explicit mapping the test writes.
    const OTHER_TITLE: &str = "Beneath The Lantern Tide";

    /// Marking a chapter read pushes one number to a remote entry several local series share.
    /// Leaving the others behind showed the same chapter read on one copy and unread on the
    /// other, with nothing that would ever reconcile the difference.
    #[tokio::test]
    async fn a_targeted_push_carries_every_linked_series_with_it() {
        let f = Fixture::spawn().await;
        let dup = f.duplicate_series(OTHER_TITLE).await;
        f.local_state(WatchStatus::Reading, 100.0).await;
        f.local_state_of(dup, WatchStatus::Paused, 40.0).await;
        f.map("m1").await;
        f.map_series(dup, "m1").await;

        let outcomes = f.engine.push_series(f.user, f.series).await;

        assert!(outcomes.iter().all(|o| o.ok), "{outcomes:?}");
        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Reading,
                progress: 100.0,
            }]
        );
        assert_eq!(f.progress_of(dup).await, Some(100.0));
        assert_eq!(f.status_of(dup).await, Some(WatchStatus::Reading));
        assert_eq!(
            f.snapshot_of(dup).await,
            Some((Some(100.0), Some(100.0))),
            "the linked series' ancestor moves with it, or the next run re-decides it"
        );
    }

    /// A series the reader excluded from sync stays excluded when it is reached sideways, through
    /// a sibling's push, instead of head-on.
    #[tokio::test]
    async fn an_excluded_linked_series_is_still_not_written() {
        let f = Fixture::spawn().await;
        let dup = f.duplicate_series(OTHER_TITLE).await;
        f.local_state(WatchStatus::Reading, 100.0).await;
        f.local_state_of(dup, WatchStatus::Reading, 40.0).await;
        f.map("m1").await;
        f.map_series(dup, "m1").await;
        tracking::set_sync_excluded(&f.db.pool, f.user, dup, true)
            .await
            .expect("exclude the duplicate");

        f.engine.push_series(f.user, f.series).await;

        assert_eq!(f.progress_of(dup).await, Some(40.0));
    }

    /// A pull reaches the remote entry once. Every local series behind it has to adopt the value,
    /// not just the one the mapping happened to resolve to.
    #[tokio::test]
    async fn a_pull_reaches_every_linked_series() {
        let f = Fixture::spawn().await;
        let dup = f.duplicate_series(OTHER_TITLE).await;
        f.local_state(WatchStatus::Reading, 5.0).await;
        f.local_state_of(dup, WatchStatus::Reading, 5.0).await;
        f.map("m1").await;
        f.map_series(dup, "m1").await;
        f.snapshot(5.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 9.0, STALE)]);

        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(f.local_progress().await, Some(9.0));
        assert_eq!(f.progress_of(dup).await, Some(9.0));
    }

    /// The guard that makes mirroring safe at all: the group speaks with its highest frontier, so
    /// settling a value can never un-read chapters recorded against a member the remote entry did
    /// not resolve to. Without it, adding the mirror would have destroyed the very progress it
    /// exists to keep in step.
    #[tokio::test]
    async fn a_linked_series_ahead_of_the_remote_is_pushed_not_walked_back() {
        let f = Fixture::spawn().await;
        let dup = f.duplicate_series(OTHER_TITLE).await;
        f.local_state(WatchStatus::Reading, 100.0).await;
        f.local_state_of(dup, WatchStatus::Reading, 120.0).await;
        f.map("m1").await;
        f.map_series(dup, "m1").await;
        f.snapshot(100.0, WatchStatus::Reading).await;
        f.set_list(vec![remote_entry("m1", WatchStatus::Reading, 100.0, STALE)]);

        f.engine.pull(SLUG, f.user, None).await.expect("pull");

        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Reading,
                progress: 120.0,
            }],
            "the highest local frontier is what the group agrees on"
        );
        assert_eq!(f.local_progress().await, Some(120.0));
        assert_eq!(f.progress_of(dup).await, Some(120.0));
    }

    /// The local-driven pass walks the watchlist, so a group the remote does not have yet was
    /// reached once per member: each created the same entry from its own state, and the last
    /// one to run decided what the remote kept.
    #[tokio::test]
    async fn a_group_absent_from_the_remote_is_created_once() {
        let f = Fixture::spawn().await;
        let dup = f.duplicate_series(OTHER_TITLE).await;
        f.local_state(WatchStatus::Reading, 100.0).await;
        f.local_state_of(dup, WatchStatus::Reading, 40.0).await;
        f.map("m1").await;
        f.map_series(dup, "m1").await;
        f.set_list(Vec::new());

        let report = f.engine.push(SLUG, f.user, None).await.expect("push");

        assert_eq!(report.considered, 2);
        assert_eq!(report.pushed, 1, "one remote entry, one create");
        assert_eq!(
            f.remote.writes(),
            vec![RemoteWrite {
                external_id: "m1".to_owned(),
                status: WatchStatus::Reading,
                progress: 100.0,
            }]
        );
        assert_eq!(f.progress_of(dup).await, Some(100.0));
    }
}

/// Enrichment's trust in a title search, and the operator's re-verification of stored mappings.
mod verification {
    use super::*;

    /// A public record for `external_id` carrying `titles`.
    fn record(external_id: &str, titles: &[&str]) -> RemoteMetadata {
        RemoteMetadata {
            external_id: external_id.to_owned(),
            titles: titles.iter().map(|t| (*t).to_owned()).collect(),
            own_titles: titles.len(),
            description: Some(format!("description of {external_id}")),
            ..RemoteMetadata::default()
        }
    }

    impl Fixture {
        fn offer_public_api(&self) {
            self.remote
                .public_api
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }

        async fn description_of(&self, series_id: SeriesId) -> Option<String> {
            tankovault_db::repo::catalog::get_series(&self.db.pool, series_id)
                .await
                .expect("read series")
                .description
        }

        async fn mapping_of(&self, series_id: SeriesId) -> Option<String> {
            sync::mapping_external_for_series(&self.db.pool, series_id, SLUG)
                .await
                .expect("read mapping")
        }
    }

    /// A title search answers with its best-ranked record, and enrichment applied it unchecked:
    /// `AniList` ranks a light novel (150193) and its manga (150194) under one title, and other
    /// works sharing a word, so a series took another work's cover, description and mapping.
    #[tokio::test]
    async fn a_title_hit_naming_another_work_writes_nothing() {
        let f = Fixture::spawn().await;
        f.offer_public_api();
        *f.remote.public_title_hit.lock().expect("title mutex") =
            Some(record("150194", &["Solo Leveling: Ragnarok"]));

        let report = f.engine.enrich_all(10, 10).await.expect("enrich");

        assert_eq!((report.enriched, report.unresolved), (0, 1));
        assert_eq!(f.mapping_of(f.series).await, None);
        assert_eq!(f.description_of(f.series).await, None);
    }

    #[tokio::test]
    async fn a_title_hit_naming_the_series_is_applied() {
        let f = Fixture::spawn().await;
        f.offer_public_api();
        *f.remote.public_title_hit.lock().expect("title mutex") =
            Some(record("105398", &["Na Honjaman Level Up", TITLE]));

        let report = f.engine.enrich_all(10, 10).await.expect("enrich");

        assert_eq!(report.enriched, 1);
        assert_eq!(f.mapping_of(f.series).await.as_deref(), Some("105398"));
        assert_eq!(
            f.description_of(f.series).await.as_deref(),
            Some("description of 105398")
        );
    }

    /// A synonym is not identity. `AniList` lists franchise-wide names (`SAO`, a short form shared
    /// by every spin-off) as synonyms of each sibling, so a sibling's record whose synonym equals
    /// the series' title passed the check and the series took that sibling's metadata.
    #[tokio::test]
    async fn a_title_hit_naming_the_series_only_by_synonym_writes_nothing() {
        let f = Fixture::spawn().await;
        f.offer_public_api();
        let mut sibling = record("200000", &["Solo Leveling: Ragnarok", TITLE]);
        sibling.own_titles = 1;
        *f.remote.public_title_hit.lock().expect("title mutex") = Some(sibling);

        let report = f.engine.enrich_all(10, 10).await.expect("enrich");

        assert_eq!((report.enriched, report.unresolved), (0, 1));
        assert_eq!(f.mapping_of(f.series).await, None);
    }

    /// Mappings written before enrichment verified its hits: a dry run reports the ones that do
    /// not identify their series and changes nothing; a real run removes and blocks them, and
    /// leaves a mapping it could not look up alone.
    #[tokio::test]
    async fn reverification_refuses_novels_and_other_works_only() {
        let f = Fixture::spawn().await;
        f.offer_public_api();
        let other = f.duplicate_series("Tower of God").await;
        let novel = f.duplicate_series("The Beginning After the End").await;
        let unreachable = f.duplicate_series("Omniscient Reader").await;
        f.map_series(f.series, "1").await;
        f.map_series(other, "2").await;
        f.map_series(novel, "3").await;
        f.map_series(unreachable, "4").await;
        {
            let mut by_id = f.remote.public_by_id.lock().expect("by-id mutex");
            by_id.insert("1".to_owned(), Some(record("1", &[TITLE])));
            by_id.insert(
                "2".to_owned(),
                Some(record("2", &["Kami no Tou: Side Story"])),
            );
            by_id.insert("3".to_owned(), None);
        }

        assert!(f.engine.reverify_now(true, None).await.expect("dry run"));
        let dry = sync::reverify_state(&f.db.pool).await.expect("state");
        assert!(!dry.running && dry.dry_run && dry.error.is_none());
        assert_eq!(
            dry.counts,
            sync::ReverifyCounts {
                checked: 4,
                failed: 2,
                removed: 0,
                unreachable: 1,
            }
        );
        assert_eq!(dry.failures.as_array().map(Vec::len), Some(2));
        assert_eq!(f.mapping_of(other).await.as_deref(), Some("2"));

        assert!(
            f.engine
                .reverify_now(false, Some(f.user))
                .await
                .expect("run")
        );
        let run = sync::reverify_state(&f.db.pool).await.expect("state");
        assert_eq!((run.counts.failed, run.counts.removed), (2, 2));
        assert_eq!(f.mapping_of(f.series).await.as_deref(), Some("1"));
        assert_eq!(f.mapping_of(other).await, None);
        assert_eq!(f.mapping_of(novel).await, None);
        assert_eq!(f.mapping_of(unreachable).await.as_deref(), Some("4"));
        let blocked = sync::blocked_sync_matches(&f.db.pool, SLUG)
            .await
            .expect("blocks");
        assert_eq!(blocked.len(), 2);
    }

    /// One run at a time: two would spend the provider's rate budget on the same mappings.
    #[tokio::test]
    async fn a_second_run_is_refused_while_one_holds_the_claim() {
        let f = Fixture::spawn().await;
        assert!(
            sync::begin_reverify(&f.db.pool, true)
                .await
                .expect("claim")
                .is_some()
        );
        assert!(!f.engine.reverify_now(true, None).await.expect("refused"));
    }
}
