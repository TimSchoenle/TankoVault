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
const MAX_CONSTRAINTS_PER_PART_PAIR: usize = 64;

/// Most parts one split may create, so its cannot-link writes have a fixed budget.
pub const MAX_SPLIT_PARTS: usize = 64;

/// Cannot-link rows per insert statement.
const CONSTRAINT_BATCH: usize = 5_000;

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
    /// The operator's own words, kept in the decision's evidence.
    pub note: Option<&'a str>,
    /// Journal the proposal as `outcome = 'shadow'` and change nothing.
    pub shadow: bool,
}

/// What one split did, or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitOutcome {
    /// The journal row that records the split; only an applied split's row can be reverted.
    pub decision_id: Uuid,
    /// The series each leaving group became; empty for a shadow split.
    pub created: Vec<SeriesId>,
}

/// One part that left, as journalled.
///
/// Catalogue facts only: `evidence` is shown in the console, so reader rows are never journalled
/// here. A revert moves the part's live reader rows back instead.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SplitPart {
    series_id: Uuid,
    sources: Vec<Uuid>,
}

/// The journalled record of a split, stored in `merge_decisions.evidence`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SplitRecord {
    parent: Uuid,
    parts: Vec<SplitPart>,
    constraints: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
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
/// empty, names a source the series does not hold or one another group names, would leave the
/// series with no source, there are more than [`MAX_SPLIT_PARTS`] groups, or the run was
/// reverted. Otherwise [`DbError::Sqlx`].
pub async fn split_series(
    pool: &sqlx::PgPool,
    series: SeriesId,
    leaving: &[Vec<Uuid>],
    ctx: SplitContext<'_>,
) -> DbResult<SplitOutcome> {
    let mut tx = pool.begin().await?;
    if let Some(run) = ctx.run_id {
        // Shared with `mark_repair_run_reverted`'s lock: a split never lands in a reverted run.
        let reverted = sqlx::query_scalar!(
            "SELECT reverted_at IS NOT NULL AS \"reverted!\" FROM repair_runs WHERE id = $1 FOR SHARE",
            run
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DbError::NotFound)?;
        if reverted {
            return Err(DbError::Conflict(format!("repair run {run} was reverted")));
        }
    }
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
        note: ctx.note.map(str::to_owned),
    };
    if ctx.shadow {
        record.parts = leaving
            .iter()
            .map(|g| SplitPart {
                series_id: Uuid::nil(),
                sources: g.clone(),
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
    if leaving.len() > MAX_SPLIT_PARTS {
        return Err(DbError::Conflict(format!(
            "a split creates at most {MAX_SPLIT_PARTS} parts"
        )));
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
    // A group with no listing title takes the parent's. The adult flags are copied so a split
    // never ungates a part.
    sqlx::query!(
        "INSERT INTO series (id, canonical_title, normalized_title, content_type, is_adult, \
                             adult_inferred) \
         SELECT $1, \
                CASE WHEN COALESCE(ss.provider_title_normalized, '') = '' THEN p.canonical_title \
                     ELSE ss.provider_title END, \
                CASE WHEN COALESCE(ss.provider_title_normalized, '') = '' THEN p.normalized_title \
                     ELSE ss.provider_title_normalized END, \
                p.content_type, p.is_adult, p.adult_inferred \
           FROM series_sources ss JOIN series p ON p.id = $2 \
          WHERE ss.id = ANY($3) \
          ORDER BY (COALESCE(ss.provider_title_normalized, '') = ''), ss.chapter_count DESC, ss.id \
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

    move_readers(tx, parent, id, Some(group)).await?;
    Ok(SplitPart {
        series_id: id,
        sources: group.to_vec(),
    })
}

/// Moves reader rows from series `from` onto `to`.
///
/// With `pinned`, only readers whose watchlist entry pins one of those sources move, with their
/// progress. Without it every reader moves; where `to` already has a row, the more recently
/// updated watchlist entry and the further progress win.
async fn move_readers(
    tx: &mut Transaction<'_, Postgres>,
    from: Uuid,
    to: Uuid,
    pinned: Option<&[Uuid]>,
) -> DbResult<()> {
    let readers: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT user_id FROM watchlist_entries \
          WHERE series_id = $1 AND ($2::uuid[] IS NULL OR pinned_source_id = ANY($2))",
        from,
        pinned as Option<&[Uuid]>,
    )
    .fetch_all(&mut **tx)
    .await?;
    let progress_readers: Option<&[Uuid]> = pinned.map(|_| readers.as_slice());
    sqlx::query!(
        "INSERT INTO watchlist_entries \
            (user_id, series_id, status, notify, added_at, sync_excluded, updated_at, \
             pinned_source_id) \
         SELECT user_id, $2, status, notify, added_at, sync_excluded, updated_at, pinned_source_id \
           FROM watchlist_entries WHERE series_id = $1 AND user_id = ANY($3) \
         ON CONFLICT (user_id, series_id) DO UPDATE \
            SET status = EXCLUDED.status, notify = EXCLUDED.notify, \
                sync_excluded = EXCLUDED.sync_excluded, updated_at = EXCLUDED.updated_at, \
                pinned_source_id = EXCLUDED.pinned_source_id \
          WHERE EXCLUDED.updated_at > watchlist_entries.updated_at",
        from,
        to,
        &readers,
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "INSERT INTO read_progress \
            (user_id, series_id, last_read_whole_number, last_read_part_number, updated_at) \
         SELECT user_id, $2, last_read_whole_number, last_read_part_number, updated_at \
           FROM read_progress WHERE series_id = $1 AND ($3::uuid[] IS NULL OR user_id = ANY($3)) \
         ON CONFLICT (user_id, series_id) DO UPDATE \
            SET last_read_whole_number = EXCLUDED.last_read_whole_number, \
                last_read_part_number = EXCLUDED.last_read_part_number, \
                updated_at = EXCLUDED.updated_at \
          WHERE (EXCLUDED.last_read_whole_number, COALESCE(EXCLUDED.last_read_part_number, 0)) \
              > (read_progress.last_read_whole_number, COALESCE(read_progress.last_read_part_number, 0))",
        from,
        to,
        progress_readers,
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "DELETE FROM read_progress WHERE series_id = $1 AND ($2::uuid[] IS NULL OR user_id = ANY($2))",
        from,
        progress_readers,
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "DELETE FROM watchlist_entries WHERE series_id = $1 AND user_id = ANY($2)",
        from,
        &readers,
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
    let mut pairs: Vec<(Uuid, Uuid)> = Vec::new();
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            let mut part_pairs: Vec<(Uuid, Uuid)> = a
                .iter()
                .flat_map(|x| b.iter().map(move |y| ((*x).min(*y), (*x).max(*y))))
                .collect();
            part_pairs.sort_unstable();
            part_pairs.truncate(MAX_CONSTRAINTS_PER_PART_PAIR);
            pairs.extend(part_pairs);
        }
    }
    let reason = format!("split: {}", ctx.reason);
    let mut ids = Vec::new();
    for chunk in pairs.chunks(CONSTRAINT_BATCH) {
        let (lo, hi): (Vec<Uuid>, Vec<Uuid>) = chunk.iter().copied().unzip();
        ids.extend(
            sqlx::query_scalar!(
                "INSERT INTO match_constraints (kind, a_source_id, b_source_id, actor_id, reason) \
                 SELECT 'cannot', x, y, $3, $4 FROM unnest($1::uuid[], $2::uuid[]) AS t(x, y) \
                 ON CONFLICT (kind, a_source_id, b_source_id) DO NOTHING \
                 RETURNING id",
                &lo,
                &hi,
                ctx.actor.map(UserId::as_uuid),
                reason,
            )
            .fetch_all(&mut **tx)
            .await?,
        );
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
    // Every series involved, locked in id order before any source set is read: a source moved
    // onto a part takes a key-share lock on it, so nothing can join a part between this check
    // and its delete, which would cascade the newcomer away.
    let mut involved: Vec<Uuid> = record.parts.iter().map(|p| p.series_id).collect();
    involved.push(record.parent);
    involved.sort_unstable();
    let locked: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM series WHERE id = ANY($1) ORDER BY id FOR UPDATE",
        &involved
    )
    .fetch_all(&mut **tx)
    .await?;
    if !locked.contains(&record.parent) {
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
        if !locked.contains(&part.series_id) || held != expected {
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
        // The part's live rows, not the ones it had at split time: a reader who advanced or left
        // the part since must not be wound back.
        move_readers(tx, part.series_id, record.parent, None).await?;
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
        "SELECT id, COALESCE(provider_title_normalized, '') AS \"title!\", \
                chapter_count::bigint AS \"chapters!\" \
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
    // for a day, and each source counts a whole chapter once, at its first part.
    let timing = sqlx::query!(
        r#"WITH ch AS (
               SELECT c.series_source_id AS s, c.number_milli / 10000 AS n,
                      min(c.discovered_at) AS discovered_at,
                      min(min(c.discovered_at)) OVER (PARTITION BY c.series_source_id) AS first_seen
                 FROM chapters c JOIN series_sources ss ON ss.id = c.series_source_id
                WHERE ss.series_id = $1
                GROUP BY c.series_source_id, c.number_milli / 10000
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

/// Most splits the after-the-fact audit samples from one run.
pub const AUDIT_SAMPLE: i64 = 50;

/// Starts a repair run.
///
/// An applied run is admitted under a transaction-scoped advisory lock and inserts its own row
/// before releasing it, so two applied runs cannot both pass the gate. Shadow runs skip the gate.
///
/// # Errors
/// [`DbError::Conflict`] for an applied run while an earlier applied run is unreverted and still
/// unfinished, or holds a committed split and is unaudited or audited below
/// [`AUDIT_PRECISION_FLOOR`]. Otherwise [`DbError::Sqlx`].
pub async fn start_repair_run(
    pool: &sqlx::PgPool,
    shadow: bool,
    cap: i32,
    actor: Option<UserId>,
) -> DbResult<Uuid> {
    let mut tx = pool.begin().await?;
    if !shadow {
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('matching.repair_runs', 0))::text AS \"lock\""
        )
        .fetch_one(&mut *tx)
        .await?;
        // Splits commit one by one, so a run interrupted before `finish_repair_run` is judged by
        // its committed split decisions, not by its counter.
        let blocking = sqlx::query_scalar!(
            "SELECT r.id FROM repair_runs r \
              WHERE r.mode = 'apply' AND r.reverted_at IS NULL \
                AND (r.finished_at IS NULL \
                     OR (EXISTS (SELECT 1 FROM merge_decisions d \
                                  WHERE d.sweep_id = r.id AND d.outcome = 'split' \
                                    AND d.reverted_at IS NULL) \
                         AND (r.audited_at IS NULL \
                              OR (r.audit_sampled - r.audit_wrong)::float8 / r.audit_sampled < $1))) \
              ORDER BY r.started_at DESC LIMIT 1",
            AUDIT_PRECISION_FLOOR,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(run) = blocking {
            return Err(DbError::Conflict(format!(
                "repair run {run} is unfinished, unaudited or below the precision floor; \
                 audit or revert it first"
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
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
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
/// [`DbError::NotFound`] for an unknown run; [`DbError::Conflict`] when `wrong > sampled`,
/// `sampled == 0`, or `sampled` is below the run's split count capped at [`AUDIT_SAMPLE`].
/// Otherwise [`DbError::Sqlx`].
pub async fn record_repair_audit(
    pool: &sqlx::PgPool,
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
    let splits = sqlx::query_scalar!(
        "SELECT count(*) AS \"n!\" FROM merge_decisions \
          WHERE sweep_id = $1 AND trigger = 'repair_split' AND outcome IN ('split', 'shadow')",
        run,
    )
    .fetch_one(pool)
    .await?;
    let required = splits.min(AUDIT_SAMPLE);
    if i64::from(sampled) < required {
        return Err(DbError::Conflict(format!(
            "this run's audit must sample {required} split(s), not {sampled}"
        )));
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
    .execute(pool)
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

/// Marks a run reverted once every split in it has been; returns whether it was marked.
///
/// The run row is locked first, in its own statement, so the check below sees every split that
/// committed before the lock, and [`split_series`] cannot commit a split into the run afterwards.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn mark_repair_run_reverted(pool: &sqlx::PgPool, run: Uuid) -> DbResult<bool> {
    let mut tx = pool.begin().await?;
    sqlx::query!("SELECT id FROM repair_runs WHERE id = $1 FOR UPDATE", run)
        .fetch_optional(&mut *tx)
        .await?;
    let done = sqlx::query!(
        "UPDATE repair_runs SET reverted_at = now() WHERE id = $1 \
            AND NOT EXISTS (SELECT 1 FROM merge_decisions \
                             WHERE sweep_id = $1 AND outcome = 'split' AND reverted_at IS NULL)",
        run,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(done.rows_affected() > 0)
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

/// Series suspected for `kind`, most sources first, other than `skip` and those an applied,
/// unreverted split of the same kind has touched.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn split_candidates_by_kind<'e, E: PgExecutor<'e>>(
    exec: E,
    kind: SplitKind,
    skip: &[SeriesId],
    limit: i64,
) -> DbResult<Vec<SeriesId>> {
    let skip: Vec<Uuid> = skip.iter().map(|s| s.as_uuid()).collect();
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
             AND p.series_id <> ALL($3)
             -- Per kind: a language split leaves each language's plain and uncensored
             -- editions together, which the uncensored repair still has to separate.
             AND NOT EXISTS (SELECT 1 FROM merge_decisions sp
                              WHERE sp.trigger = 'repair_split' AND sp.outcome = 'split'
                                AND sp.reason = 'repair_' || $1 || '_split'
                                AND sp.left_id = p.series_id AND sp.reverted_at IS NULL)
           ORDER BY p.sources DESC, p.series_id
           LIMIT $2"#,
        kind,
        limit,
        &skip,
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
