//! Splits one series into several by source, journalled and revertible, and the capped repair
//! runs that apply such splits automatically (matching plan v2, section 4 step 4).

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sqlx::{PgExecutor, Postgres, Transaction};
use tankovault_domain::{SeriesId, UserId};
use uuid::Uuid;

use super::decisions::{NewMergeDecision, record_merge_decisions};
use crate::error::{DbError, DbResult};

/// Most source-level cannot-links written between two parts of one split.
const MAX_CONSTRAINTS_PER_PART_PAIR: i64 = 64;

/// Most sources a series may hold for [`partition_facts`] to read it; the pairwise timing query is
/// quadratic in it.
pub const MAX_PARTITION_SOURCES: i64 = 400;

/// Who asked for a split, and under which run.
#[derive(Debug, Clone, Copy)]
pub struct SplitContext<'a> {
    /// The repair run, `None` for an operator's split.
    pub run_id: Option<Uuid>,
    /// The operator, `None` for a repair run.
    pub actor: Option<UserId>,
    /// The stable slug journalled as the decision's `reason`.
    pub reason: &'a str,
    /// Journal the proposal as `outcome = 'shadow'` and change nothing.
    pub shadow: bool,
}

/// What one split did, or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitOutcome {
    /// The journal row that records the split.
    pub decision_id: Uuid,
    /// The series each leaving group became; empty for a shadow split.
    pub created: Vec<SeriesId>,
}

/// One part that left, as journalled: everything a revert needs to put it back.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SplitPart {
    series_id: Uuid,
    sources: Vec<Uuid>,
    /// Watchlist rows that moved with a pinned source, as they were on the parent.
    watchlist: Json,
    /// Read progress of the same readers, as it was on the parent.
    progress: Json,
}

/// The journalled record of a split, stored in `merge_decisions.evidence`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SplitRecord {
    parent: Uuid,
    parts: Vec<SplitPart>,
    constraints: Vec<Uuid>,
}

/// Splits `series` by moving each group of `leaving` source ids onto a series of its own.
///
/// A reader whose watchlist entry pins a leaving source follows it, with their read progress;
/// every other reader stays. Source-level cannot-links are written between every two parts, so
/// the sweep cannot merge them back. Aliases stay on the parent: nothing records which source
/// filed them yet.
///
/// # Errors
/// [`DbError::NotFound`] when the series does not exist. [`DbError::Conflict`] when a group is
/// empty, names a source the series does not hold or one another group names, or would leave the
/// series with no source. Otherwise [`DbError::Sqlx`].
pub async fn split_series(
    pool: &sqlx::PgPool,
    series: SeriesId,
    leaving: &[Vec<Uuid>],
    ctx: SplitContext<'_>,
) -> DbResult<SplitOutcome> {
    let mut tx = pool.begin().await?;
    let parent = series.as_uuid();
    let title = sqlx::query_scalar!(
        "SELECT canonical_title FROM series WHERE id = $1 FOR UPDATE",
        parent
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(DbError::NotFound)?;
    let held: Vec<Uuid> =
        sqlx::query_scalar!("SELECT id FROM series_sources WHERE series_id = $1", parent)
            .fetch_all(&mut *tx)
            .await?;
    check_partition(&held, leaving)?;

    let mut record = SplitRecord {
        parent,
        parts: Vec::with_capacity(leaving.len()),
        constraints: Vec::new(),
    };
    if ctx.shadow {
        record.parts = leaving
            .iter()
            .map(|g| SplitPart {
                series_id: Uuid::nil(),
                sources: g.clone(),
                watchlist: Json::Array(Vec::new()),
                progress: Json::Array(Vec::new()),
            })
            .collect();
    } else {
        for group in leaving {
            record.parts.push(move_part(&mut tx, parent, group).await?);
        }
        record.constraints = write_constraints(&mut tx, &held, leaving, ctx).await?;
    }

    let evidence = serde_json::to_value(&record)
        .map_err(|e| DbError::Conflict(format!("split record is unserialisable: {e}")))?;
    let empty = Json::Array(Vec::new());
    let policy = Json::Object(serde_json::Map::new());
    let ids = record_merge_decisions(
        &mut *tx,
        &[NewMergeDecision {
            sweep_id: ctx.run_id,
            trigger: "repair_split",
            actor: ctx.actor,
            pair: (series, series),
            titles: (&title, &title),
            verdict: "distinct",
            reason: ctx.reason,
            blocked_by: &[],
            outcome: if ctx.shadow { "shadow" } else { "split" },
            survivor_id: None,
            absorbed_id: None,
            score: 0.0,
            base_score: 0.0,
            signals: &[],
            terms: &empty,
            evidence: &evidence,
            policy: &policy,
            undo: None,
        }],
    )
    .await?;
    tx.commit().await?;
    Ok(SplitOutcome {
        decision_id: ids.into_iter().next().unwrap_or_default(),
        created: if ctx.shadow {
            Vec::new()
        } else {
            record
                .parts
                .iter()
                .map(|p| SeriesId::from_uuid(p.series_id))
                .collect()
        },
    })
}

fn check_partition(held: &[Uuid], leaving: &[Vec<Uuid>]) -> DbResult<()> {
    let mut seen = std::collections::HashSet::new();
    for group in leaving {
        if group.is_empty() {
            return Err(DbError::Conflict("a split part names no source".to_owned()));
        }
        for id in group {
            if !held.contains(id) {
                return Err(DbError::Conflict(format!(
                    "source {id} is not filed under this series"
                )));
            }
            if !seen.insert(*id) {
                return Err(DbError::Conflict(format!(
                    "source {id} is named by two parts"
                )));
            }
        }
    }
    if leaving.is_empty() || seen.len() >= held.len() {
        return Err(DbError::Conflict(
            "a split must move some sources and leave at least one".to_owned(),
        ));
    }
    Ok(())
}

/// Creates the series one group becomes and moves the group, and its pinned readers, onto it.
async fn move_part(
    tx: &mut Transaction<'_, Postgres>,
    parent: Uuid,
    group: &[Uuid],
) -> DbResult<SplitPart> {
    let id = Uuid::now_v7();
    // Named after the group's best-stocked listing; enrichment renames it if it maps to a tracker.
    // The adult flags are copied so a split never ungates a part.
    sqlx::query!(
        "INSERT INTO series (id, canonical_title, normalized_title, content_type, is_adult, \
                             adult_inferred) \
         SELECT $1, ss.provider_title, ss.provider_title_normalized, p.content_type, p.is_adult, \
                p.adult_inferred \
           FROM series_sources ss JOIN series p ON p.id = $2 \
          WHERE ss.id = ANY($3) \
          ORDER BY (ss.provider_title_normalized = '') , ss.chapter_count DESC, ss.id \
          LIMIT 1",
        id,
        parent,
        group,
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "UPDATE series_sources SET series_id = $1 WHERE id = ANY($2)",
        id,
        group
    )
    .execute(&mut **tx)
    .await?;

    let watchlist: Vec<Json> = sqlx::query_scalar!(
        "DELETE FROM watchlist_entries \
          WHERE series_id = $1 AND pinned_source_id = ANY($2) \
          RETURNING to_jsonb(watchlist_entries) AS \"row!\"",
        parent,
        group,
    )
    .fetch_all(&mut **tx)
    .await?;
    let readers: Vec<Uuid> = watchlist
        .iter()
        .filter_map(|w| w.get("user_id")?.as_str()?.parse().ok())
        .collect();
    let progress: Vec<Json> = sqlx::query_scalar!(
        "DELETE FROM read_progress WHERE series_id = $1 AND user_id = ANY($2) \
          RETURNING to_jsonb(read_progress) AS \"row!\"",
        parent,
        &readers,
    )
    .fetch_all(&mut **tx)
    .await?;
    let (watchlist, progress) = (Json::Array(watchlist), Json::Array(progress));
    restore_reader_rows(tx, id, &watchlist, &progress).await?;
    Ok(SplitPart {
        series_id: id,
        sources: group.to_vec(),
        watchlist,
        progress,
    })
}

/// Inserts journalled watchlist and progress rows under `series`, skipping readers who already
/// have one there.
async fn restore_reader_rows(
    tx: &mut Transaction<'_, Postgres>,
    series: Uuid,
    watchlist: &Json,
    progress: &Json,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO watchlist_entries \
            (user_id, series_id, status, notify, added_at, sync_excluded, updated_at, \
             pinned_source_id) \
         SELECT w.user_id, $1, w.status, w.notify, w.added_at, w.sync_excluded, w.updated_at, \
                w.pinned_source_id \
           FROM jsonb_populate_recordset(NULL::watchlist_entries, $2::jsonb) w \
         ON CONFLICT (user_id, series_id) DO NOTHING",
        series,
        watchlist,
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "INSERT INTO read_progress \
            (user_id, series_id, last_read_whole_number, last_read_part_number, updated_at) \
         SELECT r.user_id, $1, r.last_read_whole_number, r.last_read_part_number, r.updated_at \
           FROM jsonb_populate_recordset(NULL::read_progress, $2::jsonb) r \
         ON CONFLICT (user_id, series_id) DO NOTHING",
        series,
        progress,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Writes cannot-links between every two parts (the parent's remainder included).
async fn write_constraints(
    tx: &mut Transaction<'_, Postgres>,
    held: &[Uuid],
    leaving: &[Vec<Uuid>],
    ctx: SplitContext<'_>,
) -> DbResult<Vec<Uuid>> {
    let moved: Vec<Uuid> = leaving.iter().flatten().copied().collect();
    let remainder: Vec<Uuid> = held
        .iter()
        .filter(|s| !moved.contains(s))
        .copied()
        .collect();
    let mut parts: Vec<&[Uuid]> = vec![&remainder];
    parts.extend(leaving.iter().map(Vec::as_slice));
    let mut ids = Vec::new();
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            ids.extend(
                sqlx::query_scalar!(
                    "INSERT INTO match_constraints (kind, a_source_id, b_source_id, actor_id, reason) \
                     SELECT 'cannot', least(x, y), greatest(x, y), $3, $4 \
                       FROM unnest($1::uuid[]) x CROSS JOIN unnest($2::uuid[]) y \
                      ORDER BY x, y LIMIT $5 \
                     ON CONFLICT (kind, a_source_id, b_source_id) DO NOTHING \
                     RETURNING id",
                    *a,
                    *b,
                    ctx.actor.map(UserId::as_uuid),
                    format!("split: {}", ctx.reason),
                    MAX_CONSTRAINTS_PER_PART_PAIR,
                )
                .fetch_all(&mut **tx)
                .await?,
            );
        }
    }
    Ok(ids)
}

/// Puts back what a split moved, inside the caller's transaction.
///
/// # Errors
/// [`DbError::Conflict`] when the record is unreadable, the parent or a created part no longer
/// exists, or a created part holds a source the split did not move there (a later attach or merge
/// touched it). Otherwise [`DbError::Sqlx`].
pub(super) async fn revert_split_in(
    tx: &mut Transaction<'_, Postgres>,
    evidence: Json,
) -> DbResult<RevertedSplit> {
    let record: SplitRecord = serde_json::from_value(evidence)
        .map_err(|e| DbError::Conflict(format!("split record is unreadable: {e}")))?;
    let parent_exists = sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM series WHERE id = $1) AS \"e!\"",
        record.parent
    )
    .fetch_one(&mut **tx)
    .await?;
    if !parent_exists {
        return Err(DbError::Conflict(
            "the split series has since been merged away".to_owned(),
        ));
    }
    let mut sources_returned = 0;
    for part in &record.parts {
        let mut held: Vec<Uuid> = sqlx::query_scalar!(
            "SELECT id FROM series_sources WHERE series_id = $1 ORDER BY id",
            part.series_id
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut expected = part.sources.clone();
        expected.sort_unstable();
        held.sort_unstable();
        let exists = sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM series WHERE id = $1) AS \"e!\"",
            part.series_id
        )
        .fetch_one(&mut **tx)
        .await?;
        if !exists || held != expected {
            return Err(DbError::Conflict(format!(
                "part {} was changed after the split",
                part.series_id
            )));
        }
        sqlx::query!(
            "UPDATE series_sources SET series_id = $1 WHERE id = ANY($2)",
            record.parent,
            &part.sources,
        )
        .execute(&mut **tx)
        .await?;
        restore_reader_rows(tx, record.parent, &part.watchlist, &part.progress).await?;
        sqlx::query!("DELETE FROM series WHERE id = $1", part.series_id)
            .execute(&mut **tx)
            .await?;
        sources_returned += part.sources.len();
    }
    sqlx::query!(
        "DELETE FROM match_constraints WHERE id = ANY($1)",
        &record.constraints
    )
    .execute(&mut **tx)
    .await?;
    Ok(RevertedSplit {
        parent: SeriesId::from_uuid(record.parent),
        sources_returned: i64::try_from(sources_returned).unwrap_or(i64::MAX),
    })
}

/// What reverting a split put back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevertedSplit {
    /// The series the parts went back onto.
    pub parent: SeriesId,
    /// Sources moved back onto it.
    pub sources_returned: i64,
}

/// What the partitioner reads about one series: sources, anchor titles and live timing.
#[derive(Debug, Clone, Default)]
pub struct PartitionFacts {
    /// `(source id, normalized listing title, chapter count)`.
    pub sources: Vec<(Uuid, String, i64)>,
    /// The canonical title and the tracker's titles.
    pub anchors: Vec<String>,
    /// `(source, source, median live gap in hours)` for pairs with at least three live chapters.
    pub timing: Vec<(Uuid, Uuid, f64)>,
}

/// Reads [`PartitionFacts`] for `series`; `None` when it holds more than
/// [`MAX_PARTITION_SOURCES`] sources.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn partition_facts(
    pool: &sqlx::PgPool,
    series: SeriesId,
) -> DbResult<Option<PartitionFacts>> {
    let id = series.as_uuid();
    let sources = sqlx::query!(
        "SELECT id, provider_title_normalized AS \"title!\", chapter_count::bigint AS \"chapters!\" \
           FROM series_sources WHERE series_id = $1 ORDER BY id",
        id
    )
    .fetch_all(pool)
    .await?;
    if i64::try_from(sources.len()).unwrap_or(i64::MAX) > MAX_PARTITION_SOURCES {
        return Ok(None);
    }
    let anchors = sqlx::query_scalar!(
        "SELECT normalized_title AS \"t!\" FROM series WHERE id = $1 \
         UNION SELECT normalized FROM series_titles WHERE series_id = $1 AND origin = 'anilist'",
        id
    )
    .fetch_all(pool)
    .await?;
    // The pairwise form of `live_timing`: a chapter is live once both sources had been scanning
    // for a day.
    let timing = sqlx::query!(
        r#"WITH ch AS (
               SELECT c.series_source_id AS s, c.number_milli / 10000 AS n, c.discovered_at,
                      min(c.discovered_at) OVER (PARTITION BY c.series_source_id) AS first_seen
                 FROM chapters c JOIN series_sources ss ON ss.id = c.series_source_id
                WHERE ss.series_id = $1
           )
           SELECT l.s AS "a!", r.s AS "b!",
                  percentile_cont(0.5) WITHIN GROUP (
                      ORDER BY abs(extract(epoch FROM l.discovered_at - r.discovered_at)) / 3600
                  ) AS "gap!"
             FROM ch l JOIN ch r ON r.n = l.n AND r.s > l.s
            WHERE l.discovered_at > greatest(l.first_seen, r.first_seen) + interval '1 day'
              AND r.discovered_at > greatest(l.first_seen, r.first_seen) + interval '1 day'
            GROUP BY l.s, r.s
           HAVING count(*) >= 3"#,
        id
    )
    .fetch_all(pool)
    .await?;
    Ok(Some(PartitionFacts {
        sources: sources
            .into_iter()
            .map(|s| (s.id, s.title, s.chapters))
            .collect(),
        anchors,
        timing: timing.into_iter().map(|t| (t.a, t.b, t.gap)).collect(),
    }))
}

/// Series worth partitioning, most distinct merged title pairs first: survivors of at least
/// `min_pairs` distinct unreverted merges that no applied, unreverted split has touched yet.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn split_candidates<'e, E: PgExecutor<'e>>(
    exec: E,
    min_pairs: i64,
    limit: i64,
) -> DbResult<Vec<SeriesId>> {
    let ids = sqlx::query_scalar!(
        "SELECT md.survivor_id AS \"id!\" \
           FROM merge_decisions md JOIN series s ON s.id = md.survivor_id \
          WHERE md.outcome = 'merged' AND md.reverted_at IS NULL \
            AND NOT EXISTS (SELECT 1 FROM merge_decisions sp \
                             WHERE sp.trigger = 'repair_split' AND sp.outcome = 'split' \
                               AND sp.left_id = md.survivor_id AND sp.reverted_at IS NULL) \
          GROUP BY md.survivor_id \
         HAVING count(DISTINCT md.left_title || '|' || md.right_title) >= $1 \
          ORDER BY count(DISTINCT md.left_title || '|' || md.right_title) DESC, md.survivor_id \
          LIMIT $2",
        min_pairs,
        limit,
    )
    .fetch_all(exec)
    .await?;
    Ok(ids.into_iter().map(SeriesId::from_uuid).collect())
}

/// Lowest sample precision an applied run must be audited at before the next applied run.
pub const AUDIT_PRECISION_FLOOR: f64 = 0.99;

/// Starts a repair run.
///
/// # Errors
/// [`DbError::Conflict`] for an applied run while an earlier applied run is unreverted and either
/// unaudited or audited below [`AUDIT_PRECISION_FLOOR`]. Otherwise [`DbError::Sqlx`].
pub async fn start_repair_run(
    pool: &sqlx::PgPool,
    shadow: bool,
    cap: i32,
    actor: Option<UserId>,
) -> DbResult<Uuid> {
    if !shadow {
        let blocking = sqlx::query_scalar!(
            "SELECT id FROM repair_runs \
              WHERE mode = 'apply' AND reverted_at IS NULL AND series_split > 0 \
                AND (audited_at IS NULL \
                     OR (audit_sampled - audit_wrong)::float8 / audit_sampled < $1) \
              ORDER BY started_at DESC LIMIT 1",
            AUDIT_PRECISION_FLOOR,
        )
        .fetch_optional(pool)
        .await?;
        if let Some(run) = blocking {
            return Err(DbError::Conflict(format!(
                "repair run {run} is unaudited or below the precision floor; audit or revert it first"
            )));
        }
    }
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO repair_runs (id, mode, series_cap, actor_id) VALUES ($1, $2, $3, $4)",
        id,
        if shadow { "shadow" } else { "apply" },
        cap,
        actor.map(UserId::as_uuid),
    )
    .execute(pool)
    .await?;
    Ok(id)
}

/// Records how many series a run split.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn finish_repair_run<'e, E: PgExecutor<'e>>(
    exec: E,
    run: Uuid,
    series_split: i32,
) -> DbResult<()> {
    sqlx::query!(
        "UPDATE repair_runs SET finished_at = now(), series_split = $2 WHERE id = $1",
        run,
        series_split,
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Returns up to `n` of a run's split decisions, in a random order, for the sample audit.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn audit_sample<'e, E: PgExecutor<'e>>(
    exec: E,
    run: Uuid,
    n: i64,
) -> DbResult<Vec<(Uuid, Json)>> {
    let rows = sqlx::query!(
        "SELECT id, evidence FROM merge_decisions \
          WHERE sweep_id = $1 AND trigger = 'repair_split' AND outcome IN ('split', 'shadow') \
          ORDER BY random() LIMIT $2",
        run,
        n,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows.into_iter().map(|r| (r.id, r.evidence)).collect())
}

/// Records a run's sample audit and returns whether it cleared [`AUDIT_PRECISION_FLOOR`].
///
/// # Errors
/// [`DbError::NotFound`] for an unknown run; [`DbError::Conflict`] when `wrong > sampled` or
/// `sampled == 0`. Otherwise [`DbError::Sqlx`].
pub async fn record_repair_audit<'e, E: PgExecutor<'e>>(
    exec: E,
    run: Uuid,
    sampled: i32,
    wrong: i32,
    actor: Option<UserId>,
) -> DbResult<bool> {
    if sampled <= 0 || wrong < 0 || wrong > sampled {
        return Err(DbError::Conflict(
            "an audit needs 0 <= wrong <= sampled and sampled > 0".to_owned(),
        ));
    }
    let done = sqlx::query!(
        "UPDATE repair_runs SET audit_sampled = $2, audit_wrong = $3, audited_at = now(), \
                actor_id = coalesce($4, actor_id) \
          WHERE id = $1",
        run,
        sampled,
        wrong,
        actor.map(UserId::as_uuid),
    )
    .execute(exec)
    .await?;
    if done.rows_affected() == 0 {
        return Err(DbError::NotFound);
    }
    Ok(f64::from(sampled - wrong) / f64::from(sampled) >= AUDIT_PRECISION_FLOOR)
}

/// A run's unreverted split decisions, newest first, for reverting the run.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn run_split_decisions<'e, E: PgExecutor<'e>>(exec: E, run: Uuid) -> DbResult<Vec<Uuid>> {
    Ok(sqlx::query_scalar!(
        "SELECT id FROM merge_decisions \
          WHERE sweep_id = $1 AND outcome = 'split' AND reverted_at IS NULL \
          ORDER BY decided_at DESC, id DESC",
        run,
    )
    .fetch_all(exec)
    .await?)
}

/// Marks a run reverted once every split in it has been.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn mark_repair_run_reverted<'e, E: PgExecutor<'e>>(exec: E, run: Uuid) -> DbResult<()> {
    sqlx::query!(
        "UPDATE repair_runs SET reverted_at = now() WHERE id = $1 \
            AND NOT EXISTS (SELECT 1 FROM merge_decisions \
                             WHERE sweep_id = $1 AND outcome = 'split' AND reverted_at IS NULL)",
        run,
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Which deterministic repair a run performs; each selects its own suspects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitKind {
    /// Sources in two or more known languages.
    Language,
    /// Uncensored listings alongside plain ones.
    Uncensored,
    /// Two or more generated-title galleries of one provider.
    Gallery,
}

/// One source as the deterministic repairs read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedSource {
    /// The source.
    pub id: Uuid,
    /// Its provider.
    pub provider_id: Uuid,
    /// Normalized listing title; empty when the provider gave none.
    pub title: String,
    /// Chapters it carries.
    pub chapters: i64,
    /// Known language.
    pub language: Option<String>,
    /// Whether its listing title identifies the work (`false` for path-identity providers).
    pub title_identity: bool,
}

/// Series suspected for `kind`, most sources first, that no applied, unreverted split has touched.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn split_candidates_by_kind<'e, E: PgExecutor<'e>>(
    exec: E,
    kind: SplitKind,
    limit: i64,
) -> DbResult<Vec<SeriesId>> {
    let kind = match kind {
        SplitKind::Language => "language",
        SplitKind::Uncensored => "uncensored",
        SplitKind::Gallery => "gallery",
    };
    let ids = sqlx::query_scalar!(
        r#"WITH per_series AS (
              SELECT ss.series_id,
                     count(*) AS sources,
                     count(DISTINCT ss.language) AS languages,
                     bool_or(ss.provider_title_normalized ~ '\muncensored\M') AS marked,
                     bool_or(NOT coalesce(ss.provider_title_normalized ~ '\muncensored\M', false))
                         AS plain
                FROM series_sources ss
               GROUP BY ss.series_id
          ),
          galleries AS (
              SELECT DISTINCT series_id FROM series_sources
               WHERE NOT title_identity
               GROUP BY series_id, provider_id HAVING count(*) > 1
          )
          SELECT p.series_id AS "id!" FROM per_series p
           WHERE CASE $1::text
                     WHEN 'language' THEN p.languages > 1
                     WHEN 'uncensored' THEN p.marked AND p.plain
                     ELSE p.series_id IN (SELECT series_id FROM galleries)
                 END
             AND NOT EXISTS (SELECT 1 FROM merge_decisions sp
                              WHERE sp.trigger = 'repair_split' AND sp.outcome = 'split'
                                AND sp.left_id = p.series_id AND sp.reverted_at IS NULL)
           ORDER BY p.sources DESC, p.series_id
           LIMIT $2"#,
        kind,
        limit,
    )
    .fetch_all(exec)
    .await?;
    Ok(ids.into_iter().map(SeriesId::from_uuid).collect())
}

/// The sources of `series` with what the deterministic repairs key on; `None` over
/// [`MAX_PARTITION_SOURCES`].
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn keyed_sources<'e, E: PgExecutor<'e>>(
    exec: E,
    series: SeriesId,
) -> DbResult<Option<Vec<KeyedSource>>> {
    let rows = sqlx::query!(
        "SELECT id, provider_id, coalesce(provider_title_normalized, '') AS \"title!\", \
                chapter_count::bigint AS \"chapters!\", language, title_identity \
           FROM series_sources WHERE series_id = $1 ORDER BY id",
        series.as_uuid()
    )
    .fetch_all(exec)
    .await?;
    if i64::try_from(rows.len()).unwrap_or(i64::MAX) > MAX_PARTITION_SOURCES {
        return Ok(None);
    }
    Ok(Some(
        rows.into_iter()
            .map(|r| KeyedSource {
                id: r.id,
                provider_id: r.provider_id,
                title: r.title,
                chapters: r.chapters,
                language: r.language,
                title_identity: r.title_identity,
            })
            .collect(),
    ))
}
