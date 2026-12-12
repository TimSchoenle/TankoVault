//! Owns the recommendation model builder (`docs/RECOMMENDATIONS.md` §6).
//!
//! Runs here instead of in the worker because a build is a *singleton* over the whole
//! catalogue, and this is the service that already holds the leader lock and already runs one
//! standing catalogue-wide job (the duplicate sweep). Putting it behind the same lock reuses the
//! mutual exclusion instead of inventing a second one.
//!
//! Nothing in the pipeline is resident in proportion to the catalogue. Extraction and projection
//! stream in batches; the vocabulary pass aggregates in the database; the one structure that
//! scales with anything is the covariance matrix, and that scales with the *vocabulary*
//! (`cap * cap` f64, ~32 MB at the default) instead of with the number of series.

use std::collections::HashMap;

use tankovault_db::PgPool;
use tankovault_db::repo::recsys;
use tankovault_domain::{SeriesId, Tunable};
use tankovault_recsys::{Basis, GramAccumulator};
use tankovault_service::TunableSet;
use tracing::Instrument as _;

/// How much work one build may do, and how the index is shaped.
///
/// The split is §8.1's: [`Self::batch`] and [`Self::incremental_max`] change what the *server*
/// consumes and come from configuration; everything else changes what a *reader* is shown and
/// comes from the tuning registry.
#[derive(Debug, Clone, Copy)]
pub struct BuildBudget {
    /// Series per streamed batch. The only knob on peak memory in the streaming stages.
    pub batch: i64,
    /// Ceiling on a single incremental run, so a catalogue that grew by a million overnight
    /// does not turn the hourly pass into an all-day one.
    pub incremental_max: i64,
    /// Features that may shape the dense space: the covariance matrix's side.
    pub dense_input_cap: i64,
    /// The HNSW index's `m`, clamped to pgvector's 2..=100 at index creation.
    pub hnsw_m: i32,
    /// The HNSW index's `ef_construction`, clamped to 4..=1000. Baked into the built index, so
    /// a change takes effect at the next full build and not before.
    pub hnsw_ef_construction: i32,
    /// Directions the projection solves for. Capped at the width `series_embedding` is declared
    /// with; a narrower basis is zero-padded into the column, which costs nothing in a cosine.
    pub embedding_dims: usize,
}

/// Everything a build reads out of the tuning registry, resolved once per run.
///
/// Read at the top of a build instead of per stage, so one run is built entirely under one set
/// of values: a refresh landing between the projection and the priors would otherwise produce a
/// generation that is internally inconsistent and impossible to reason about afterwards.
#[derive(Debug, Clone, Copy)]
pub struct BuildTuning {
    /// The work and shape limits, two of which came from configuration instead of the
    /// registry.
    pub budget: BuildBudget,
    /// The appeal prior's blend for this run.
    pub prior: PriorWeights,
    /// Descriptive features a series needs before the model will recommend it.
    pub min_features: i64,
}

impl BuildTuning {
    /// Resolves the operator's tuning, taking the two configuration-side limits from `budget`.
    #[must_use]
    pub fn read(set: &TunableSet, batch: i64, incremental_max: i64) -> Self {
        Self {
            budget: BuildBudget {
                batch,
                incremental_max,
                dense_input_cap: i64::try_from(tankovault_recsys::DENSE_INPUT_CAP)
                    .unwrap_or(i64::MAX),
                hnsw_m: set.get_i32(Tunable::BuildHnswM),
                hnsw_ef_construction: set.get_i32(Tunable::BuildHnswEfConstruction),
                embedding_dims: set
                    .get_usize(Tunable::BuildEmbeddingDims)
                    .min(tankovault_recsys::EMBEDDING_DIMS),
            },
            prior: PriorWeights {
                watchers: set.get_f32(Tunable::PriorWeightWatchers),
                external_score: set.get_f32(Tunable::PriorWeightExternalScore),
                source_count: set.get_f32(Tunable::PriorWeightSourceCount),
                velocity: set.get_f32(Tunable::PriorWeightVelocity),
                watcher_confidence_k: set.get_f32(Tunable::PriorWatcherConfidenceK),
            },
            min_features: set.get_i64(Tunable::BuildMinFeatures),
        }
    }

    /// The compiled defaults, for callers with no snapshot to hand.
    #[must_use]
    pub fn defaults(batch: i64, incremental_max: i64) -> Self {
        Self::read(&TunableSet::defaults(), batch, incremental_max)
    }
}

/// How the appeal prior blends its signals.
#[derive(Debug, Clone, Copy)]
pub struct PriorWeights {
    /// Weight on how many readers watch the series, damped by
    /// [`Self::watcher_confidence_k`].
    pub watchers: f32,
    /// Weight on the rating an external tracker publishes. Zero for a series nothing enriched.
    pub external_score: f32,
    /// Weight on how many providers carry the series, which stands in for how widely it is
    /// distributed.
    pub source_count: f32,
    /// Weight on recent release activity. Reserved: the builder has no velocity input yet and
    /// writes zero, so raising this changes nothing until that signal lands.
    pub velocity: f32,
    /// Watcher count at which the watcher term reaches half its weight.
    pub watcher_confidence_k: f32,
}

/// What a build did.
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildReport {
    /// The generation every row this run wrote carries.
    pub generation: i32,
    /// Series embedded in this run. For an incremental pass that is the changed set, not the
    /// catalogue.
    pub series_built: i64,
    /// Distinct features the run's vocabulary held.
    pub vocabulary: i64,
    /// Directions the projection actually solved for, which is at most
    /// [`BuildBudget::embedding_dims`] and lower when the vocabulary could not support it.
    pub dense_dims: i64,
}

/// How long a claim survives without a heartbeat before another run may break it.
///
/// Sized against [`HEARTBEAT_INTERVAL`] instead of against how long a build takes: the
/// heartbeat says the process holding the claim is alive, so the only question this answers is
/// how many beats may be lost before the holder is presumed dead. Ten: long enough that a
/// database hiccup does not hand a live build's claim away mid-run, short enough that a killed
/// one stops being the schedule's problem within minutes instead of forever.
const BUILD_LEASE_SECS: f64 = 300.0;

/// How often a running build stamps its lease.
const HEARTBEAT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs one build to completion.
///
/// Returns `Some(BuildReport)` when this call took the claim and every stage completed, and
/// `None` when another *live* build already holds the claim: the correct response to which is to
/// do nothing, not to wait: the other build is doing this one's work.
///
/// This awaits the whole build, so it belongs on a background loop. A request handler must use
/// [`build_detached`] instead; see its documentation for what awaiting one inside a handler did.
///
/// # Errors
/// Returns an error on a database failure, on an incremental build with no stored projection
/// basis, or when the basis solver task panics. Whatever a failed run had already written stays
/// written and is coherent: every stage is idempotent and writes under a generation, so the next
/// run redoes it.
pub async fn build(
    pool: &PgPool,
    tuning: BuildTuning,
    full: bool,
) -> anyhow::Result<Option<BuildReport>> {
    let Some(claim) = recsys::start_build(pool, full, BUILD_LEASE_SECS).await? else {
        tracing::debug!("recsys build already in progress; skipping");
        return Ok(None);
    };
    run_claimed(pool.clone(), tuning, full, claim)
        .await
        .map(Some)
}

/// Claims the build and runs it on a detached task, returning the generation claimed.
///
/// The claim is taken *before* returning, so the answer to "did this start a build?" is the
/// truth, not an optimistic guess; everything after it happens on a task of its own.
///
/// **A build must never be awaited inside a request handler.** The control plane's
/// `TimeoutLayer` drops the handler future at 30 seconds, mid-extraction and before the code
/// that releases the claim. The claim is then held by nothing at all, every scheduled run
/// declines to start, and the console shows a full rebuild frozen at its first stage. The lease
/// in `start_build` is the other half of this guard.
///
/// # Errors
/// Returns an error on a database failure while claiming. Failures *within* the build are logged by
/// the spawned task and recorded on `rec_build_state`, which is where the console reads them from.
pub async fn build_detached(
    pool: &PgPool,
    tuning: BuildTuning,
    full: bool,
) -> anyhow::Result<Option<i32>> {
    let Some(claim) = recsys::start_build(pool, full, BUILD_LEASE_SECS).await? else {
        tracing::debug!("recsys build already in progress; skipping");
        return Ok(None);
    };

    let pool = pool.clone();
    // Detached but kept in the trace, and named the same as the scheduled build.
    tokio::spawn(tankovault_service::in_current_trace(
        async move {
            match run_claimed(pool, tuning, full, claim).await {
                Ok(report) => tracing::info!(
                    full,
                    generation = report.generation,
                    series = report.series_built,
                    vocabulary = report.vocabulary,
                    dims = report.dense_dims,
                    "recommendation model build (on demand) complete"
                ),
                Err(error) => tracing::warn!(
                    full,
                    generation = claim.generation,
                    error = %error,
                    "recommendation model build (on demand) failed"
                ),
            }
        }
        .instrument(tracing::info_span!(
            "recsys_build",
            "sentry.op" = "cron",
            kind = if full { "full" } else { "incremental" }
        )),
    ));
    Ok(Some(claim.generation))
}

/// Runs every stage under a claim already taken, and releases it however that ends.
///
/// The claim is released *only* here. A build that returned early on an error without finishing
/// would leave the claim held until its lease expired.
async fn run_claimed(
    pool: PgPool,
    tuning: BuildTuning,
    full: bool,
    claim: recsys::BuildClaim,
) -> anyhow::Result<BuildReport> {
    // Bound to a name, not to `_`: the guard has to live to the end of this function, and `let _`
    // would drop it (and so stop the heartbeat) on this very line.
    let _heartbeat = Heartbeat::spawn(pool.clone(), claim);

    let outcome = run_stages(&pool, tuning, full, claim).await;
    match &outcome {
        Ok(report) => {
            recsys::finish_build(
                &pool,
                claim,
                i32::try_from(report.series_built).unwrap_or(i32::MAX),
                i32::try_from(report.vocabulary).unwrap_or(i32::MAX),
                i32::try_from(report.dense_dims).unwrap_or(i32::MAX),
                None,
            )
            .await?;
        }
        Err(error) => {
            recsys::finish_build(&pool, claim, 0, 0, 0, Some(&error.to_string())).await?;
        }
    }
    outcome
}

/// Stamps a claim's lease until dropped.
///
/// On a timer instead of alongside the progress writes: `full:basis` and `full:index` are
/// single statements that can run for minutes with nothing to report, and a heartbeat carried by
/// progress would expire during them and hand the claim to a second build.
struct Heartbeat(tokio::task::JoinHandle<()>);

impl Heartbeat {
    fn spawn(pool: PgPool, claim: recsys::BuildClaim) -> Self {
        Self(tokio::spawn(async move {
            let mut ticker = tokio::time::interval(HEARTBEAT_INTERVAL);
            loop {
                ticker.tick().await;
                if let Err(error) = recsys::touch_build(&pool, claim).await {
                    // Not fatal here: the lease expiring is the correct outcome if this replica
                    // really has lost the database, and the build's own next query will say so.
                    tracing::warn!(error = %error, "recsys build heartbeat failed");
                }
            }
        }))
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn run_stages(
    pool: &PgPool,
    tuning: BuildTuning,
    full: bool,
    claim: recsys::BuildClaim,
) -> anyhow::Result<BuildReport> {
    let budget = tuning.budget;
    let mut report = BuildReport {
        generation: claim.generation,
        ..BuildReport::default()
    };

    if full {
        // Read once, up front: every full stage walks either the catalogue or the subset of it
        // that has features, so this is the denominator the console draws its progress bar
        // against. Display only: a failed read would cost a bar, not a build.
        let catalogue = recsys::read_model_coverage(pool).await?.series_total;

        stage(pool, claim, "full:features", 0, catalogue).await?;
        report.series_built = extract_all(pool, budget, claim, catalogue).await?;

        stage(pool, claim, "full:vocabulary", 0, 0).await?;
        report.vocabulary = vocabulary_pass(pool, budget.dense_input_cap).await?;

        stage(pool, claim, "full:basis", 0, 0).await?;
        let vocabulary = dense_map(pool).await?;
        let basis = solve_basis(pool, budget, &vocabulary).await?;
        persist_basis(pool, &basis).await?;
        report.dense_dims = i64::try_from(basis.width()).unwrap_or(i64::MAX);

        stage(pool, claim, "full:embedding", 0, report.series_built).await?;
        project_all(
            pool,
            budget,
            claim,
            &basis,
            &vocabulary,
            report.series_built,
        )
        .await?;

        stage(pool, claim, "full:index", 0, 0).await?;
        recsys::create_embedding_index(pool, budget.hnsw_m, budget.hnsw_ef_construction).await?;

        stage(pool, claim, "full:priors", 0, catalogue).await?;
        prior_pass(pool, tuning, claim, None, catalogue).await?;

        recsys::delete_stale_generations(pool, claim.generation).await?;
    } else {
        // No basis means no full build has ever run, so there is no space to project into.
        // Refusing is correct: projecting with a basis solved from a partial catalogue would
        // produce vectors that are not comparable with the stored ones, and the index would keep
        // answering with neighbours that are silently meaningless.
        let Some(basis) = load_basis(pool).await? else {
            anyhow::bail!("no projection basis yet: run a full build before an incremental one");
        };
        let vocabulary = dense_map(pool).await?;
        report.dense_dims = i64::try_from(basis.width()).unwrap_or(i64::MAX);
        report.vocabulary = i64::try_from(vocabulary.len()).unwrap_or(i64::MAX);

        let touched = incremental_targets(pool, budget).await?;
        report.series_built = i64::try_from(touched.len()).unwrap_or(i64::MAX);
        // The work list is only knowable after it is claimed, which is why the incremental run
        // publishes its denominator here instead of at `start_build`.
        stage(pool, claim, "incremental", 0, report.series_built).await?;
        if !touched.is_empty() {
            extract_and_project(
                pool,
                budget,
                claim.generation,
                &touched,
                &basis,
                &vocabulary,
            )
            .await?;
            // A taste profile stores feature *ids*, so re-extracting a series leaves every
            // reader who tracks it holding weights for features it may no longer carry.
            // Nothing else notices: `ensure_profile` rebuilds only on `stale`, and the
            // watchlist and progress writes that set it are untouched by a build.
            //
            // **After the write, never before.** A reader who rebuilt in the gap would rebuild
            // from the vectors this pass is replacing and clear the flag on the way out,
            // leaving a stale profile marked fresh until they next touch their watchlist.
            //
            // Incremental only. A full build re-extracts the whole catalogue, so the same call
            // there would mark every profile stale on every run (a rebuild and a discarded
            // shelf for every reader), whether or not anything they track actually moved.
            recsys::mark_profiles_stale_for_series(pool, &touched).await?;
            prior_pass(pool, tuning, claim, Some(&touched), report.series_built).await?;
        }
        // Cheap and idempotent: a deployment whose index build was interrupted gets it back on
        // the next incremental pass instead of waiting for the next full one.
        recsys::create_embedding_index(pool, budget.hnsw_m, budget.hnsw_ef_construction).await?;
    }

    Ok(report)
}

/// Publishes the stage a build has reached, with what it is counting and what towards.
///
/// The two counts are `i64` here and `i32` in the column; a catalogue past two billion series
/// saturates the display instead of failing the build over a progress figure.
async fn stage(
    pool: &PgPool,
    claim: recsys::BuildClaim,
    name: &str,
    done: i64,
    total: i64,
) -> anyhow::Result<()> {
    recsys::update_build_stage(
        pool,
        claim,
        name,
        i32::try_from(done).unwrap_or(i32::MAX),
        i32::try_from(total).unwrap_or(i32::MAX),
    )
    .await?;
    Ok(())
}

/// Extracts features for the whole catalogue, one keyset page at a time.
async fn extract_all(
    pool: &PgPool,
    budget: BuildBudget,
    claim: recsys::BuildClaim,
    total: i64,
) -> anyhow::Result<i64> {
    let mut cursor: Option<SeriesId> = None;
    let mut built = 0_i64;
    let mut since_report = 0_i64;
    loop {
        let page = recsys::list_series_facts(pool, cursor, budget.batch).await?;
        let Some(last) = page.last() else { break };
        cursor = Some(last.series_id);

        let stored = extract_batch(pool, &page, claim.generation).await?;
        let n = i64::try_from(stored.len()).unwrap_or(0);
        built += n;
        since_report += n;
        // Counted since the last report instead of tested with `built % (batch * 20) == 0`: a
        // single short page (one the query filtered, one at the end of a catalogue an
        // incremental walk resumes past) knocks the running total off every future multiple,
        // and the stage then reports nothing at all for the rest of the run.
        if since_report >= budget.batch * 20 {
            since_report = 0;
            stage(pool, claim, "full:features", built, total).await?;
        }
    }
    Ok(built)
}

/// Interns one page's features and stores its vectors. Returns the vectors as written.
async fn extract_batch(
    pool: &PgPool,
    page: &[recsys::SeriesFactsRow],
    generation: i32,
) -> anyhow::Result<Vec<(SeriesId, Vec<i32>, Vec<f32>)>> {
    let extracted: Vec<(SeriesId, Vec<(tankovault_recsys::FeatureKey, f32)>)> = page
        .iter()
        .map(|row| (row.series_id, tankovault_recsys::extract(&row.facts)))
        .collect();

    // One intern call per page, not per series: the vocabulary converges fast, so after the
    // first few pages almost every key already exists and this is a single indexed upsert.
    let mut keys: Vec<tankovault_recsys::FeatureKey> = extracted
        .iter()
        .flat_map(|(_, features)| features.iter().map(|(key, _)| key.clone()))
        .collect();
    keys.sort();
    keys.dedup();
    let interned = recsys::intern_features(pool, &keys).await?;
    let id_of: HashMap<tankovault_recsys::FeatureKey, i32> =
        interned.into_iter().map(|f| (f.key, f.id)).collect();

    let mut ids = Vec::with_capacity(extracted.len());
    let mut feature_ids = Vec::with_capacity(extracted.len());
    let mut weights = Vec::with_capacity(extracted.len());
    let mut digests = Vec::with_capacity(extracted.len());
    let mut written = Vec::with_capacity(extracted.len());

    for (series_id, features) in &extracted {
        // Sorted by *id*, because every reader merges two vectors on that assumption.
        let mut pairs: Vec<(i32, f32)> = features
            .iter()
            .filter_map(|(key, weight)| Some((*id_of.get(key)?, *weight)))
            .collect();
        pairs.sort_by_key(|(id, _)| *id);

        let digest = tankovault_recsys::digest(features);
        ids.push(*series_id);
        feature_ids.push(pairs.iter().map(|(id, _)| *id).collect::<Vec<_>>());
        weights.push(pairs.iter().map(|(_, w)| *w).collect::<Vec<_>>());
        digests.push(digest);
        written.push((
            *series_id,
            pairs.iter().map(|(id, _)| *id).collect(),
            pairs.iter().map(|(_, w)| *w).collect(),
        ));
    }

    recsys::write_series_features(pool, &ids, &feature_ids, &weights, &digests, generation).await?;
    Ok(written)
}

/// Counts the vocabulary, writes idf, and assigns the projection's input positions.
async fn vocabulary_pass(pool: &PgPool, cap: i64) -> anyhow::Result<i64> {
    let total = recsys::total_feature_documents(pool).await?;
    let counts = recsys::count_feature_documents(pool).await?;

    let ids: Vec<i32> = counts.iter().map(|(id, _)| *id).collect();
    let doc_counts: Vec<i32> = counts
        .iter()
        .map(|(_, n)| i32::try_from(*n).unwrap_or(i32::MAX))
        .collect();
    let weights: Vec<f32> = counts
        .iter()
        .map(|(_, n)| tankovault_recsys::idf(*n, total))
        .collect();
    recsys::set_feature_stats(pool, &ids, &doc_counts, &weights).await?;

    // Must run before the basis is solved: `dense_index` is what pins the basis' column order.
    let mut conn = pool.acquire().await?;
    recsys::set_dense_indices(&mut conn, cap).await?;
    Ok(i64::try_from(ids.len()).unwrap_or(i64::MAX))
}

/// `feature_id -> (input position, idf)`.
type DenseMap = HashMap<i32, (usize, f32)>;

async fn dense_map(pool: &PgPool) -> anyhow::Result<DenseMap> {
    let vocabulary = recsys::dense_vocabulary(pool).await?;
    Ok(vocabulary
        .into_iter()
        .filter_map(|(id, index, idf)| Some((id, (usize::try_from(index).ok()?, idf))))
        .collect())
}

/// Turns a stored term-weight vector into the idf-weighted, normalised dense row the projection
/// consumes. Features with no input position (authors, and anything past the cap) are absent
/// by construction.
fn dense_row(feature_ids: &[i32], weights: &[f32], vocabulary: &DenseMap) -> Vec<(usize, f32)> {
    let mut row: Vec<(usize, f32)> = feature_ids
        .iter()
        .zip(weights)
        .filter_map(|(id, weight)| {
            let (index, idf) = vocabulary.get(id)?;
            Some((*index, weight * idf))
        })
        .collect();
    let mut only_weights: Vec<f32> = row.iter().map(|(_, w)| *w).collect();
    tankovault_recsys::normalise(&mut only_weights);
    for (entry, weight) in row.iter_mut().zip(only_weights) {
        entry.1 = weight;
    }
    row
}

/// Projects a row and widens it to the width `series_embedding` is declared with.
///
/// The basis can be narrower than the column. Orthogonal iteration cannot produce more than
/// `dim` orthonormal directions, so a catalogue whose *vocabulary* is smaller than
/// [`tankovault_recsys::EMBEDDING_DIMS`] (a new deployment, a small self-hosted instance, or any
/// fixture) yields a basis of that smaller width, and `halfvec(128)` rejects a shorter vector
/// outright.
///
/// Padding with zeros is exact, not a fudge: the missing directions carry no variance, so
/// a zero contributes nothing to any cosine. Truncation is the impossible branch (`k` is capped
/// at `EMBEDDING_DIMS` when the basis is solved) and is written out anyway so a future change to
/// that cap cannot silently write vectors the column will not take.
fn embed(basis: &Basis, row: &[(usize, f32)]) -> Vec<f32> {
    let mut vector = basis.project(row);
    vector.resize(tankovault_recsys::EMBEDDING_DIMS, 0.0);
    vector
}

/// Streams the catalogue into a covariance matrix and reduces it to a projection.
async fn solve_basis(
    pool: &PgPool,
    budget: BuildBudget,
    vocabulary: &DenseMap,
) -> anyhow::Result<Basis> {
    let dim = vocabulary
        .values()
        .map(|(index, _)| *index + 1)
        .max()
        .unwrap_or(1);
    let mut gram = GramAccumulator::new(dim);

    let mut cursor: Option<SeriesId> = None;
    loop {
        let page = recsys::read_features(pool, cursor, budget.batch).await?;
        let Some((last, _, _)) = page.last() else {
            break;
        };
        cursor = Some(*last);
        for (_, feature_ids, weights) in &page {
            gram.push(&dense_row(feature_ids, weights, vocabulary));
        }
    }

    // Solving is pure CPU over a matrix that is already in memory; `spawn_blocking` keeps it off
    // the runtime that also serves this service's HTTP surface and drives its scheduler loops.
    let dims = budget
        .embedding_dims
        .clamp(1, tankovault_recsys::EMBEDDING_DIMS);
    let iterations = tankovault_recsys::BASIS_ITERATIONS;
    let basis = tokio::task::spawn_blocking(move || gram.basis(dims, iterations, 0x7461_6E6B))
        .await
        .map_err(|e| anyhow::anyhow!("basis solver panicked: {e}"))?;
    Ok(basis)
}

async fn persist_basis(pool: &PgPool, basis: &Basis) -> anyhow::Result<()> {
    let bytes: Vec<u8> = basis
        .as_columns()
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    recsys::write_basis(
        pool,
        &bytes,
        i32::try_from(basis.dim()).unwrap_or(i32::MAX),
        i32::try_from(basis.width()).unwrap_or(i32::MAX),
    )
    .await?;
    Ok(())
}

async fn load_basis(pool: &PgPool) -> anyhow::Result<Option<Basis>> {
    let Some((bytes, input_dim, dims)) = recsys::read_basis(pool).await? else {
        return Ok(None);
    };
    let columns: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect();
    let dim = usize::try_from(input_dim).unwrap_or(0);
    let width = usize::try_from(dims).unwrap_or(0);
    // A basis of the wrong shape is refused, not reshaped: it would project into a space
    // the stored vectors do not live in, and every neighbour it produced would be nonsense.
    Ok(Basis::from_columns(dim, width, columns))
}

/// Projects every stored vector and writes the embeddings.
async fn project_all(
    pool: &PgPool,
    budget: BuildBudget,
    claim: recsys::BuildClaim,
    basis: &Basis,
    vocabulary: &DenseMap,
    total: i64,
) -> anyhow::Result<()> {
    let mut cursor: Option<SeriesId> = None;
    let mut done = 0_i64;
    let mut since_report = 0_i64;
    loop {
        let page = recsys::read_features(pool, cursor, budget.batch).await?;
        let Some((last, _, _)) = page.last() else {
            break;
        };
        cursor = Some(*last);

        let ids: Vec<SeriesId> = page.iter().map(|(id, _, _)| *id).collect();
        let vectors: Vec<Vec<f32>> = page
            .iter()
            .map(|(_, feature_ids, weights)| {
                embed(basis, &dense_row(feature_ids, weights, vocabulary))
            })
            .collect();
        recsys::write_embeddings(pool, &ids, &vectors, claim.generation).await?;
        let n = i64::try_from(ids.len()).unwrap_or(0);
        done += n;
        since_report += n;
        // Every 20 pages, matching `extract_all`: often enough that a long projection visibly
        // moves, rare enough that the progress write is noise beside the batch it reports.
        if since_report >= budget.batch * 20 {
            since_report = 0;
            stage(pool, claim, "full:embedding", done, total).await?;
        }
    }
    Ok(())
}

/// The incremental work list: the repair queue first, then anything the live generation has not
/// reached.
async fn incremental_targets(pool: &PgPool, budget: BuildBudget) -> anyhow::Result<Vec<SeriesId>> {
    let mut targets = recsys::claim_repair_batch(pool, budget.incremental_max).await?;
    let claimed = i64::try_from(targets.len()).unwrap_or(i64::MAX);
    let remaining = budget.incremental_max.saturating_sub(claimed);
    if remaining > 0 {
        let state = recsys::read_build_state(pool).await?;
        let outdated = recsys::list_stale_series(pool, state.generation, remaining).await?;
        targets.extend(outdated);
    }
    targets.sort_by_key(|id| id.as_uuid());
    targets.dedup();
    Ok(targets)
}

/// Re-extracts and re-embeds a named set, fusing the two passes.
///
/// The full path cannot do this (the covariance matrix has to see everything before a basis
/// exists), but the incremental path projects with a basis that is already fixed, so the vectors
/// never have to be read back.
async fn extract_and_project(
    pool: &PgPool,
    budget: BuildBudget,
    generation: i32,
    targets: &[SeriesId],
    basis: &Basis,
    vocabulary: &DenseMap,
) -> anyhow::Result<()> {
    for chunk in targets.chunks(usize::try_from(budget.batch).unwrap_or(256)) {
        let facts = read_facts_of(pool, chunk).await?;
        let written = extract_batch(pool, &facts, generation).await?;

        let ids: Vec<SeriesId> = written.iter().map(|(id, _, _)| *id).collect();
        let vectors: Vec<Vec<f32>> = written
            .iter()
            .map(|(_, feature_ids, weights)| {
                embed(basis, &dense_row(feature_ids, weights, vocabulary))
            })
            .collect();
        recsys::write_embeddings(pool, &ids, &vectors, generation).await?;
    }
    Ok(())
}

/// Facts for a named set, read through the same paged query the full build uses.
///
/// One page per contiguous run instead of a bespoke `= ANY` query: the ids are sorted, the page
/// size is the batch size, and reusing the query keeps a single definition of "what a series is"
/// and a second one would be the place the two paths quietly disagree.
async fn read_facts_of(
    pool: &PgPool,
    ids: &[SeriesId],
) -> anyhow::Result<Vec<recsys::SeriesFactsRow>> {
    let wanted: std::collections::HashSet<uuid::Uuid> =
        ids.iter().copied().map(SeriesId::as_uuid).collect();
    let mut out = Vec::with_capacity(ids.len());
    let Some(first) = ids.first() else {
        return Ok(out);
    };
    // `after` is exclusive, so start just below the lowest wanted id.
    let mut cursor = predecessor_of(*first);
    while out.len() < ids.len() {
        let page =
            recsys::list_series_facts(pool, cursor, i64::try_from(ids.len()).unwrap_or(i64::MAX))
                .await?;
        let Some(last) = page.last() else { break };
        cursor = Some(last.series_id);
        let before = out.len();
        out.extend(
            page.into_iter()
                .filter(|row| wanted.contains(&row.series_id.as_uuid())),
        );
        if out.len() == before {
            // A whole page with nothing wanted in it means the remaining targets were deleted
            // between being queued and being read: a merge, most likely. Nothing to repair.
            break;
        }
    }
    Ok(out)
}

/// The id immediately below `id`, so a keyset walk starting there includes `id` itself.
fn predecessor_of(id: SeriesId) -> Option<SeriesId> {
    let value = id.as_uuid().as_u128();
    value
        .checked_sub(1)
        .map(|previous| SeriesId::from_uuid(uuid::Uuid::from_u128(previous)))
}

/// Recomputes appeal priors, for the whole catalogue or for a named subset.
async fn prior_pass(
    pool: &PgPool,
    tuning: BuildTuning,
    claim: recsys::BuildClaim,
    subset: Option<&[SeriesId]>,
    total: i64,
) -> anyhow::Result<()> {
    let wanted: Option<std::collections::HashSet<uuid::Uuid>> =
        subset.map(|ids| ids.iter().copied().map(SeriesId::as_uuid).collect());

    // Read once for the whole pass: a restriction recorded mid-pass applies from the next one.
    let unprofiled = tankovault_db::repo::privacy::restrictions::restricted_users(
        pool,
        tankovault_domain::ProcessingPurpose::RecsysProfiling,
    )
    .await?;

    let mut cursor: Option<SeriesId> = None;
    let mut walked = 0_i64;
    let mut since_report = 0_i64;
    loop {
        let ids = recsys::page_series_ids(pool, cursor, tuning.budget.batch).await?;
        let Some(last) = ids.last() else { break };
        cursor = Some(*last);
        let n = i64::try_from(ids.len()).unwrap_or(0);
        walked += n;
        since_report += n;
        // Only the full path reports here: the incremental one filters this same walk down to a
        // claimed subset, so pages walked is not what its bar is counting.
        if wanted.is_none() && since_report >= tuning.budget.batch * 20 {
            since_report = 0;
            stage(pool, claim, "full:priors", walked, total).await?;
        }

        let page = recsys::prior_inputs_for(pool, &ids, &unprofiled).await?;
        let rows: Vec<&recsys::PriorInputs> = page
            .iter()
            .filter(|row| {
                wanted
                    .as_ref()
                    .is_none_or(|set| set.contains(&row.series_id.as_uuid()))
            })
            .collect();
        if rows.is_empty() {
            continue;
        }

        let ids: Vec<SeriesId> = rows.iter().map(|r| r.series_id).collect();
        let priors: Vec<f32> = rows.iter().map(|r| prior_of(r, &tuning.prior)).collect();
        let watchers: Vec<i32> = rows
            .iter()
            .map(|r| i32::try_from(r.watchers).unwrap_or(i32::MAX))
            .collect();
        let velocities: Vec<f32> = vec![0.0; rows.len()];
        let recommendable: Vec<bool> = rows
            .iter()
            .map(|r| is_recommendable(r, tuning.min_features))
            .collect();

        recsys::write_priors(
            pool,
            &ids,
            &priors,
            &watchers,
            &velocities,
            &recommendable,
            claim.generation,
        )
        .await?;
    }
    Ok(())
}

/// Whether a series may be recommended at all.
///
/// A series nothing links to and nothing describes cannot be recommended usefully and should not
/// occupy a slot. This flag is the model's opinion about usefulness, and only that.
///
/// The adult gate is deliberately **not** applied here. Every retrieval path joins
/// `series_prior.recommendable`, so a series the build refuses is unreachable by any read-time
/// filter however permissive, which would make the reader's opt-in and the `include_adult`
/// parameter dead in the same stroke: an opted-in reader would still get nothing, silently.
/// Content belongs to the reader's filter, usefulness to this one. See `crates/db/src/repo/
/// recsys/prior.rs::PriorInputs::adult_gated`.
/// The metadata bar counts *descriptive* features (tags and authors), not all of them. Status,
/// decade and length come from columns every series has, so a bar counting those would admit a
/// completely unenriched series on the strength of three facts that distinguish it from nothing.
/// `min_features` is the operator's, but the floor of one is not: at zero this admits every
/// series in the catalogue, including those nothing describes at all.
fn is_recommendable(inputs: &recsys::PriorInputs, min_features: i64) -> bool {
    inputs.has_active_source
        && inputs.chapters > 0
        && inputs.descriptive_features >= min_features.max(1)
}

/// Blends the appeal signals into `[0, 1]`.
///
/// The watcher term is confidence-scaled by the catalogue's own scale instead of trusted
/// outright: on a new deployment `watchers` is a handful of arbitrary early watchlists, and
/// letting it dominate would rank the catalogue by the first three people to sign up. The
/// remaining terms need no users at all.
fn prior_of(inputs: &recsys::PriorInputs, weights: &PriorWeights) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "counts are small and feed a saturating curve, not an exact computation"
    )]
    let saturate = |value: i64, knee: f32| -> f32 {
        let value = value.max(0) as f32;
        value / (value + knee.max(f32::EPSILON))
    };
    // Rating and audience size ride on the one external-score weight instead of two: both are
    // the same tracker's opinion of the same series, and a second knob whose only distinguishing
    // property is which column it came from is a knob nobody can set meaningfully. Averaged
    // where both exist, so a series with only one of them is not penalised for the gap.
    let score = inputs
        .external_score
        .map(|value| (value / 100.0).clamp(0.0, 1.0));
    let popularity = inputs
        .external_popularity
        .map(|value| saturate(i64::from(value), 20_000.0));
    let external = match (score, popularity) {
        (Some(a), Some(b)) => f32::midpoint(a, b),
        (Some(only), None) | (None, Some(only)) => only,
        (None, None) => 0.0,
    };

    // Velocity has no input yet (the builder writes zero into `series_prior.velocity`), so the
    // weight is threaded through and contributes nothing until that signal lands.
    let blended = weights.watchers * saturate(inputs.watchers, weights.watcher_confidence_k)
        + weights.external_score * external
        + weights.source_count * saturate(inputs.sources, 3.0)
        + weights.velocity * 0.0;
    blended.clamp(0.0, 1.0)
}
