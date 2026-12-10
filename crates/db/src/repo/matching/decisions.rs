//! The merge decision journal: what the duplicate sweep decided about a pair, why, and, for a
//! decision that merged something, how to take it back.

use serde_json::Value as Json;
use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{DbError, DbResult};
use crate::repo::matching::disentangle::{Disentangled, disentangle};
use crate::repo::matching::split::{RevertedSplit, revert_split_in};
use crate::repo::matching::undo::{MergeUndo, revert_merge_in};
use tankovault_domain::{SeriesId, UserId};

/// A decision to record. Borrowed throughout: every field comes from a value the caller already
/// holds, and a sweep records one of these per pair it acted on.
#[derive(Debug)]
pub struct NewMergeDecision<'a> {
    /// Groups every decision of one sweep run; `None` for an operator's console merge.
    pub sweep_id: Option<Uuid>,
    /// `sweep_new` | `sweep_requeue` | `sweep_recheck` | `sweep_twin` | `operator` |
    /// `ingest_attach` | `repair_split`.
    pub trigger: &'a str,
    /// The operator behind an `operator` trigger, `None` for a sweep.
    pub actor: Option<UserId>,
    /// The pair in any order; [`record_merge_decisions`] puts it in canonical order.
    pub pair: (SeriesId, SeriesId),
    /// Both canonical titles, in the same order as `pair`, so the row still reads
    /// after one of the two series stops existing.
    pub titles: (&'a str, &'a str),
    /// `auto` | `review` | `distinct`, from `tankovault_matcher::Adjudication`.
    pub verdict: &'a str,
    /// The stable slug of the rule that produced the verdict.
    pub reason: &'a str,
    /// Guards that fired. Non-empty on a `review` means the pair cleared the score
    /// and identity bar and was held back anyway.
    pub blocked_by: &'a [&'a str],
    /// What was actually done, which is not always the verdict.
    pub outcome: &'a str,
    /// The series that survived, `None` for anything but a merge.
    pub survivor_id: Option<SeriesId>,
    /// The series that stopped existing, `None` for anything but a merge.
    pub absorbed_id: Option<SeriesId>,
    /// The final similarity in `[0,1]`, after every term in `terms`.
    pub score: f32,
    /// The similarity the score started from, before any bonus or penalty.
    pub base_score: f32,
    /// Stable slugs for the scoring rules that fired.
    pub signals: &'a [&'a str],
    /// `[{rule, delta, detail}]`, from `tankovault_matcher::Explanation::terms`.
    pub terms: &'a Json,
    /// Both sides' facts, which titles matched, and how the survivor was chosen.
    pub evidence: &'a Json,
    /// The thresholds and guards in force when the decision was taken.
    pub policy: &'a Json,
    /// The undo journal, for a decision that merged something. `None` means the decision
    /// cannot be reverted, which is correct for every outcome but `merged`.
    pub undo: Option<&'a MergeUndo>,
}

/// Records a batch of decisions in one statement, returning their ids in the order given.
///
/// A run judges thousands of pairs, and one statement per decision would cost more round trips
/// than the scoring. The payload travels as one `jsonb` document, not twenty-one parallel arrays,
/// because four columns are `jsonb` and two `text[]`, which `UNNEST` cannot carry without a
/// jagged-array workaround.
///
/// # Errors
/// [`DbError::Conflict`] when a decision names one series twice, which the table's check
/// constraint would reject as a driver error. [`DbError::Sqlx`] otherwise, including a failure to
/// serialise an undo journal.
pub async fn record_merge_decisions<'e, E: PgExecutor<'e>>(
    exec: E,
    decisions: &[NewMergeDecision<'_>],
) -> DbResult<Vec<Uuid>> {
    if decisions.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids = Vec::with_capacity(decisions.len());
    let mut rows = Vec::with_capacity(decisions.len());
    for decision in decisions {
        let id = Uuid::now_v7();
        rows.push(decision_row(id, decision)?);
        ids.push(id);
    }

    // The column definition list is what types the document; the `INSERT` column list is what
    // sqlx checks against the table, so a column renamed out from under this still fails to
    // compile.
    sqlx::query!(
        "INSERT INTO merge_decisions \
            (id, sweep_id, trigger, actor_id, left_id, right_id, left_title, right_title, \
             verdict, reason, blocked_by, outcome, survivor_id, absorbed_id, \
             score, base_score, signals, terms, evidence, policy, undo) \
         SELECT d.id, d.sweep_id, d.trigger, d.actor_id, d.left_id, d.right_id, \
                d.left_title, d.right_title, d.verdict, d.reason, d.blocked_by, d.outcome, \
                d.survivor_id, d.absorbed_id, d.score, d.base_score, d.signals, \
                d.terms, d.evidence, d.policy, d.undo \
           FROM jsonb_to_recordset($1::jsonb) AS d( \
                id uuid, sweep_id uuid, trigger text, actor_id uuid, \
                left_id uuid, right_id uuid, left_title text, right_title text, \
                verdict text, reason text, blocked_by text[], outcome text, \
                survivor_id uuid, absorbed_id uuid, score real, base_score real, \
                signals text[], terms jsonb, evidence jsonb, policy jsonb, undo jsonb)",
        Json::Array(rows),
    )
    .execute(exec)
    .await?;
    Ok(ids)
}

/// Journals an operator's console merge, with its undo, so it can be read and reverted beside the
/// sweep's (matching plan v2, F9).
///
/// The verdict is `review`: an operator merge resolves a pair the matcher left to a human, and the
/// matcher's own reading of a pair it never adjudicated is not recorded as one. `forced` marks a
/// merge an operator pushed through a cannot-link constraint.
///
/// # Errors
/// [`DbError::Sqlx`] only, including a failure to serialise the undo journal.
pub async fn journal_operator_merge(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    undo: &MergeUndo,
    actor: Option<UserId>,
    forced: bool,
) -> DbResult<Uuid> {
    let survivor_title = sqlx::query_scalar!(
        "SELECT canonical_title FROM series WHERE id = $1",
        undo.survivor_id,
    )
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or_default();
    let absorbed_title = undo
        .series
        .get("canonical_title")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let survivor = SeriesId::from_uuid(undo.survivor_id);
    let absorbed = SeriesId::from_uuid(undo.absorbed_id);
    let empty = Json::Array(Vec::new());
    let evidence = serde_json::json!({ "forced": forced });
    let policy = Json::Object(serde_json::Map::new());
    let ids = record_merge_decisions(
        &mut **tx,
        &[NewMergeDecision {
            sweep_id: None,
            trigger: "operator",
            actor,
            pair: (survivor, absorbed),
            titles: (&survivor_title, absorbed_title),
            verdict: "review",
            reason: if forced {
                "operator_forced_merge"
            } else {
                "operator_merge"
            },
            blocked_by: if forced { &["cannot_link"] } else { &[] },
            outcome: "merged",
            survivor_id: Some(survivor),
            absorbed_id: Some(absorbed),
            score: 0.0,
            base_score: 0.0,
            signals: &[],
            terms: &empty,
            evidence: &evidence,
            policy: &policy,
            undo: Some(undo),
        }],
    )
    .await?;
    Ok(ids.into_iter().next().unwrap_or_default())
}

/// Of `pairs`, those whose most recent journal row is already a `deferred` one.
///
/// The sweep journals a deferral only for a pair outside this set. Without the check the merge
/// ceiling journalled the same pair on every run until it let the pair through, which is how the
/// table reached 1.8 million rows that each repeated the one before.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn pairs_already_deferred<'e, E: PgExecutor<'e>>(
    exec: E,
    pairs: &[(SeriesId, SeriesId)],
) -> DbResult<Vec<(SeriesId, SeriesId)>> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let (los, his): (Vec<Uuid>, Vec<Uuid>) = pairs
        .iter()
        .map(|&(a, b)| (a.min(b).as_uuid(), a.max(b).as_uuid()))
        .unzip();
    let rows = sqlx::query!(
        "SELECT p.lo AS \"lo!\", p.hi AS \"hi!\" \
           FROM UNNEST($1::uuid[], $2::uuid[]) AS p(lo, hi) \
          WHERE (SELECT md.outcome FROM merge_decisions md \
                  WHERE md.left_id = p.lo AND md.right_id = p.hi \
                  ORDER BY md.decided_at DESC LIMIT 1) = 'deferred'",
        &los,
        &his,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (SeriesId::from_uuid(r.lo), SeriesId::from_uuid(r.hi)))
        .collect())
}

/// Deletes up to `batch` `deferred` journal rows older than `retention_days`, returning how many.
///
/// Only `deferred`: a deferral records that the run's merge ceiling was spent, which is worth
/// nothing once the pair has been decided or re-deferred. Every other outcome is an undo journal
/// or part of the replay corpus and is never deleted here.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn purge_deferred_decisions<'e, E: PgExecutor<'e>>(
    exec: E,
    retention_days: u32,
    batch: i64,
) -> DbResult<u64> {
    let done = sqlx::query!(
        "DELETE FROM merge_decisions WHERE id IN ( \
           SELECT id FROM merge_decisions \
            WHERE outcome = 'deferred' \
              AND decided_at < now() - make_interval(days => $1) \
            LIMIT $2)",
        i32::try_from(retention_days).unwrap_or(i32::MAX),
        batch,
    )
    .execute(exec)
    .await?;
    Ok(done.rows_affected())
}

/// Returns one decision as the row the batch insert reads back out of its `jsonb` payload.
fn decision_row(id: Uuid, decision: &NewMergeDecision<'_>) -> DbResult<Json> {
    let (a, b) = decision.pair;
    // An attach or a split concerns one series and is the only decision allowed to name it twice
    // (`merge_decisions_pair_order`).
    if a == b && !matches!(decision.trigger, "ingest_attach" | "repair_split") {
        return Err(DbError::Conflict(
            "cannot record a merge decision about one series".to_owned(),
        ));
    }
    // Canonical order, with the titles travelling with their ids, not their argument position,
    // so a swapped pair keeps the right title on each side.
    let ((left, left_title), (right, right_title)) = if a <= b {
        ((a, decision.titles.0), (b, decision.titles.1))
    } else {
        ((b, decision.titles.1), (a, decision.titles.0))
    };

    let undo = decision
        .undo
        .map(serde_json::to_value)
        .transpose()
        .map_err(|e| DbError::Conflict(format!("undo journal is not serialisable: {e}")))?;

    Ok(serde_json::json!({
        "id": id,
        "sweep_id": decision.sweep_id,
        "trigger": decision.trigger,
        "actor_id": decision.actor.map(UserId::as_uuid),
        "left_id": left.as_uuid(),
        "right_id": right.as_uuid(),
        "left_title": left_title,
        "right_title": right_title,
        "verdict": decision.verdict,
        "reason": decision.reason,
        "blocked_by": decision.blocked_by,
        "outcome": decision.outcome,
        "survivor_id": decision.survivor_id.map(SeriesId::as_uuid),
        "absorbed_id": decision.absorbed_id.map(SeriesId::as_uuid),
        "score": decision.score,
        "base_score": decision.base_score,
        "signals": decision.signals,
        "terms": decision.terms,
        "evidence": decision.evidence,
        "policy": decision.policy,
        "undo": undo,
    }))
}

/// One segment of an undo journal: a table the revert would write to, and how many rows.
///
/// The key is the journal's own field name (`watchlist`, `moved_sources`, …), not a display
/// string, so the console can name a segment a later journal version adds without a release.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UndoSegment {
    /// The journal key, which is the table the rows belong to.
    pub kind: String,
    /// How many rows that key holds.
    pub rows: i64,
}

/// One decision as the console renders it.
///
/// The undo journal is absent: it carries every row of the absorbed series, the table's largest
/// column by an order of magnitude, and no list view needs it. `undo_rows` says how much a revert
/// would put back and `undo_breakdown` itemises it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MergeDecisionRow {
    /// The journal row, which is what a revert or a flag names.
    pub id: Uuid,
    /// When the verdict was taken.
    #[serde(with = "time::serde::rfc3339")]
    pub decided_at: OffsetDateTime,
    /// Groups every decision of one sweep run, `None` for a console merge.
    pub sweep_id: Option<Uuid>,
    /// What produced the decision: a sweep pass, or an operator.
    pub trigger: String,
    /// The operator behind an `operator` trigger, `None` for a sweep.
    pub actor: Option<Uuid>,
    /// One side of the pair, in the canonical order the insert imposed.
    pub left_id: SeriesId,
    /// The other side.
    pub right_id: SeriesId,
    /// Left title as it read then, kept even after that series is absorbed.
    pub left_title: String,
    /// Right title as it read then.
    pub right_title: String,
    /// What the scorer concluded: `auto`, `review` or `distinct`.
    pub verdict: String,
    /// The stable slug of the rule that produced that verdict.
    pub reason: String,
    /// Guards that fired.
    pub blocked_by: Vec<String>,
    /// What was actually done, which is not always the verdict.
    pub outcome: String,
    /// The series that survived, `None` for anything but a merge.
    pub survivor_id: Option<SeriesId>,
    /// The series that stopped existing, `None` for anything but a merge.
    pub absorbed_id: Option<SeriesId>,
    /// The final similarity in `[0,1]`.
    pub score: f32,
    /// The similarity it started from, before any bonus or penalty.
    pub base_score: f32,
    /// Stable slugs for the scoring rules that fired.
    pub signals: Vec<String>,
    /// Every term the scorer applied, in order.
    pub terms: Json,
    /// Both sides' facts, which titles matched, and how the survivor was chosen.
    pub evidence: Json,
    /// The thresholds and guards in force when the decision was taken.
    pub policy: Json,
    /// Whether this decision still has an unspent undo journal.
    pub revertible: bool,
    /// How many rows a revert would restore or move back.
    pub undo_rows: i64,
    /// Those rows itemised by journal key, largest segment first, empty segments dropped.
    pub undo_breakdown: Vec<UndoSegment>,
    /// When the merge was undone, `None` while it stands.
    #[serde(with = "time::serde::rfc3339::option")]
    pub reverted_at: Option<OffsetDateTime>,
    /// Who undid it.
    pub reverted_by: Option<Uuid>,
    /// What they gave as the reason.
    pub revert_reason: Option<String>,
    /// When an operator marked it wrong, `None` if nobody has.
    #[serde(with = "time::serde::rfc3339::option")]
    pub flagged_at: Option<OffsetDateTime>,
    /// Who marked it.
    pub flagged_by: Option<Uuid>,
    /// What they gave as the reason.
    pub flag_reason: Option<String>,
}

/// How the console narrows the journal.
#[derive(Debug, Default, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent filters that combine freely; each is one `NOT $n OR ...` clause"
)]
pub struct MergeDecisionFilter {
    /// Restrict to one outcome (`merged`, `queued`, `deferred`, …).
    pub outcome: Option<String>,
    /// Only decisions naming this series on either side. Survives the merge: an absorbed id is
    /// still on the row that absorbed it, which is the one an operator goes looking for.
    pub series_id: Option<SeriesId>,
    /// Only merges that can still be undone.
    pub revertible_only: bool,
    /// Only decisions an operator has flagged wrong.
    pub flagged_only: bool,
    /// Only decisions a guard held back: the near misses.
    pub blocked_only: bool,
    /// Only merges that have been undone.
    pub reverted_only: bool,
    /// Restrict to one trigger (`operator`, `sweep_new`, …).
    pub trigger: Option<String>,
    /// Free text: a series or decision id matches exactly on any of the three ids, anything else
    /// is a case-insensitive substring of either title. Blank is no filter.
    pub search: Option<String>,
}

/// Returns the two shapes a search term takes in the statement: an exact id, or an escaped `ILIKE`
/// pattern. At most one is set.
fn search_terms(search: Option<&str>) -> (Option<Uuid>, Option<String>) {
    let Some(term) = search.map(str::trim).filter(|t| !t.is_empty()) else {
        return (None, None);
    };
    if let Ok(id) = Uuid::parse_str(term) {
        return (Some(id), None);
    }
    // Backslash is Postgres' default `LIKE` escape, so the statement needs no `ESCAPE` clause.
    (None, Some(crate::repo::like::contains_pattern(term)))
}

/// One row of the projection above, before the domain newtypes are put back on.
///
/// At module level, since `query_as!` needs a named struct and the conversion back is long
/// enough to be its own item.
struct Row {
    id: Uuid,
    decided_at: OffsetDateTime,
    sweep_id: Option<Uuid>,
    trigger: String,
    actor: Option<Uuid>,
    left_id: Uuid,
    right_id: Uuid,
    left_title: String,
    right_title: String,
    verdict: String,
    reason: String,
    blocked_by: Vec<String>,
    outcome: String,
    survivor_id: Option<Uuid>,
    absorbed_id: Option<Uuid>,
    score: f32,
    base_score: f32,
    signals: Vec<String>,
    terms: Json,
    evidence: Json,
    policy: Json,
    revertible: bool,
    undo_rows: i64,
    undo_breakdown: Json,
    reverted_at: Option<OffsetDateTime>,
    reverted_by: Option<Uuid>,
    revert_reason: Option<String>,
    flagged_at: Option<OffsetDateTime>,
    flagged_by: Option<Uuid>,
    flag_reason: Option<String>,
}

impl From<Row> for MergeDecisionRow {
    fn from(r: Row) -> Self {
        Self {
            id: r.id,
            decided_at: r.decided_at,
            sweep_id: r.sweep_id,
            trigger: r.trigger,
            actor: r.actor,
            left_id: SeriesId::from_uuid(r.left_id),
            right_id: SeriesId::from_uuid(r.right_id),
            left_title: r.left_title,
            right_title: r.right_title,
            verdict: r.verdict,
            reason: r.reason,
            blocked_by: r.blocked_by,
            outcome: r.outcome,
            survivor_id: r.survivor_id.map(SeriesId::from_uuid),
            absorbed_id: r.absorbed_id.map(SeriesId::from_uuid),
            score: r.score,
            base_score: r.base_score,
            signals: r.signals,
            terms: r.terms,
            evidence: r.evidence,
            policy: r.policy,
            revertible: r.revertible,
            undo_rows: r.undo_rows,
            // The statement above builds the aggregate, so a shape it cannot parse is a bug in
            // this file, not bad data; an empty itemisation degrades to the total the row
            // carries.
            undo_breakdown: serde_json::from_value(r.undo_breakdown).unwrap_or_default(),
            reverted_at: r.reverted_at,
            reverted_by: r.reverted_by,
            revert_reason: r.revert_reason,
            flagged_at: r.flagged_at,
            flagged_by: r.flagged_by,
            flag_reason: r.flag_reason,
        }
    }
}

/// Returns a page of the journal, newest first.
///
/// # Errors
/// [`DbError::Sqlx`] only; no match is an empty `Vec`.
pub async fn list_merge_decisions<'e, E: PgExecutor<'e>>(
    exec: E,
    filter: &MergeDecisionFilter,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<MergeDecisionRow>> {
    select_merge_decisions(exec, filter, None, limit, offset).await
}

/// Returns the one statement behind both reads, so the list row and the single row cannot drift
/// apart.
///
/// `d.id` breaks `decided_at` ties: a sweep stamps its whole batch with one timestamp, and offset
/// paging over a tied order repeats some rows and skips others.
async fn select_merge_decisions<'e, E: PgExecutor<'e>>(
    exec: E,
    filter: &MergeDecisionFilter,
    only_id: Option<Uuid>,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<MergeDecisionRow>> {
    let (search_id, search_like) = search_terms(filter.search.as_deref());
    // `undo_rows` is counted in the database, so `undo` never ships to the caller.
    //
    // The segment sizes go through a `CASE`, not a `WHERE jsonb_typeof(...) = 'array'` guard:
    // Postgres orders the clauses of one qual by cost, so a guard beside
    // `jsonb_array_length(e.v) > 0` can run after it and fail with `cannot get array length of
    // a non-array`. Nothing reorders around a `CASE`. Both aggregates read one lateral, so the
    // wide `undo` column is detoasted once per row.
    let rows = sqlx::query_as!(
        Row,
        "SELECT d.id, d.decided_at, d.sweep_id, d.trigger, d.actor_id AS actor, \
                d.left_id, d.right_id, d.left_title, d.right_title, \
                d.verdict, d.reason, d.blocked_by, d.outcome, d.survivor_id, d.absorbed_id, \
                d.score, d.base_score, d.signals, d.terms, d.evidence, d.policy, \
                (d.undo IS NOT NULL AND d.reverted_at IS NULL) AS \"revertible!\", \
                u.undo_rows AS \"undo_rows!\", u.undo_breakdown AS \"undo_breakdown!\", \
                d.reverted_at, d.reverted_by, d.revert_reason, \
                d.flagged_at, d.flagged_by, d.flag_reason \
           FROM merge_decisions d \
           CROSS JOIN LATERAL ( \
             SELECT COALESCE(sum(s.rows), 0)::bigint AS undo_rows, \
                    COALESCE(jsonb_agg( \
                               jsonb_build_object('kind', s.kind, 'rows', s.rows) \
                               ORDER BY s.rows DESC, s.kind \
                             ) FILTER (WHERE s.rows > 0), '[]'::jsonb) AS undo_breakdown \
               FROM ( \
                 SELECT e.k AS kind, \
                        CASE WHEN jsonb_typeof(e.v) = 'array' \
                             THEN jsonb_array_length(e.v) ELSE 0 END AS rows \
                   FROM jsonb_each(COALESCE(d.undo, '{}'::jsonb)) AS e(k, v) \
               ) AS s \
           ) AS u \
          WHERE ($3::text IS NULL OR d.outcome = $3) \
            AND ($4::uuid IS NULL OR d.left_id = $4 OR d.right_id = $4) \
            AND (NOT $5::boolean OR (d.undo IS NOT NULL AND d.reverted_at IS NULL)) \
            AND (NOT $6::boolean OR d.flagged_at IS NOT NULL) \
            AND (NOT $7::boolean OR cardinality(d.blocked_by) > 0) \
            AND (NOT $8::boolean OR d.reverted_at IS NOT NULL) \
            AND ($9::text IS NULL OR d.trigger = $9) \
            AND ($10::uuid IS NULL OR d.id = $10 OR d.left_id = $10 OR d.right_id = $10) \
            AND ($11::text IS NULL OR d.left_title ILIKE $11 OR d.right_title ILIKE $11) \
            AND ($12::uuid IS NULL OR d.id = $12) \
          ORDER BY d.decided_at DESC, d.id DESC \
          LIMIT $1 OFFSET $2",
        limit,
        offset,
        filter.outcome.as_deref(),
        filter.series_id.map(SeriesId::as_uuid),
        filter.revertible_only,
        filter.flagged_only,
        filter.blocked_only,
        filter.reverted_only,
        filter.trigger.as_deref(),
        search_id,
        search_like,
        only_id,
    )
    .fetch_all(exec)
    .await?;

    Ok(rows.into_iter().map(MergeDecisionRow::from).collect())
}

/// Returns one decision by id, in the same projection as [`list_merge_decisions`].
///
/// # Errors
/// [`DbError::NotFound`] when no such decision exists; otherwise [`DbError::Sqlx`].
pub async fn get_merge_decision<'e, E: PgExecutor<'e>>(
    exec: E,
    id: Uuid,
) -> DbResult<MergeDecisionRow> {
    select_merge_decisions(exec, &MergeDecisionFilter::default(), Some(id), 1, 0)
        .await?
        .pop()
        .ok_or(DbError::NotFound)
}

/// Whether one decision of a batch revert can be attempted, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevertReadiness {
    /// Merged or split, not yet reverted, and journalled with what undoes it.
    Ready,
    /// Already reverted.
    Reverted,
    /// Merged nothing, so there is nothing to undo.
    NothingToUndo,
}

/// Returns the decisions among `ids` that exist, newest first, with whether each can be reverted.
///
/// Newest first because a merge's survivor may have been absorbed by a later merge, and the
/// later one has to be reverted before the earlier can be.
///
/// Unknown ids are absent from the result.
///
/// # Errors
/// [`DbError::Sqlx`] only.
pub async fn revert_order<'e, E: PgExecutor<'e>>(
    exec: E,
    ids: &[Uuid],
) -> DbResult<Vec<(Uuid, RevertReadiness)>> {
    let rows = sqlx::query!(
        r#"SELECT id, reverted_at IS NOT NULL AS "reverted!",
                  (undo IS NOT NULL OR outcome = 'split') AS "has_undo!"
             FROM merge_decisions
            WHERE id = ANY($1)
            ORDER BY decided_at DESC, id DESC"#,
        ids,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let readiness = if r.reverted {
                RevertReadiness::Reverted
            } else if r.has_undo {
                RevertReadiness::Ready
            } else {
                RevertReadiness::NothingToUndo
            };
            (r.id, readiness)
        })
        .collect())
}

/// Undoes the merge a decision performed, suppresses the pair, and takes back what made the two
/// look like one.
///
/// Reverting alone changes nothing about why the two were merged, so three things happen
/// together:
///
/// 1. [`revert_merge`](super::revert_merge)'s statements move back exactly what the merge moved.
/// 2. [`suppress_pair`](super::suppress_pair) records the durable dismissal that the console's
///    "not a duplicate" button writes and every sweep shortlist excludes. Without it the next
///    sweep merges the pair again.
/// 3. The `disentangle` module takes the names the two rows share off the survivor and returns
///    the sources those names attracted. Suppression binds only the sweep; the create-time
///    attach path consults `series_titles` alone, so a shared alias left in place re-attaches
///    what the operator separated.
///
/// All four writes, the journal stamp included, run in one transaction. A stamp written after
/// a committed revert could fail and leave an unreverted decision row whose retry fails on the
/// live absorbed id.
///
/// # Errors
/// [`DbError::NotFound`] when no such decision exists. [`DbError::Conflict`] when it carries no
/// undo journal, has been reverted, its absorbed id is live again, or its survivor has been
/// merged away; see [`revert_merge`](super::revert_merge). Otherwise [`DbError::Sqlx`].
pub async fn revert_merge_decision(
    pool: &sqlx::PgPool,
    id: Uuid,
    actor: Option<UserId>,
    reason: &str,
) -> DbResult<Reverted> {
    let row = sqlx::query!(
        "SELECT undo, reverted_at, left_id, right_id, outcome, evidence \
           FROM merge_decisions WHERE id = $1",
        id,
    )
    .fetch_optional(pool)
    .await?
    .ok_or(DbError::NotFound)?;

    if row.reverted_at.is_some() {
        return Err(DbError::Conflict(
            "this merge decision has already been reverted".to_owned(),
        ));
    }
    if row.outcome == "split" {
        let mut tx = pool.begin().await?;
        let split = revert_split_in(&mut tx, row.evidence).await?;
        stamp_reverted(&mut tx, id, actor, reason).await?;
        tx.commit().await?;
        return Ok(Reverted::Split(split));
    }
    let undo: MergeUndo = row
        .undo
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| DbError::Conflict(format!("undo journal is unreadable: {e}")))?
        .ok_or_else(|| {
            DbError::Conflict(
                "this decision merged nothing, so there is nothing to undo".to_owned(),
            )
        })?;

    let survivor = SeriesId::from_uuid(undo.survivor_id);
    let restored = SeriesId::from_uuid(undo.absorbed_id);

    let mut tx = pool.begin().await?;
    revert_merge_in(&mut tx, &undo).await?;
    // After the revert, which is what puts the restored row's titles back for it to read.
    let cleaned = disentangle(&mut tx, survivor, restored).await?;

    stamp_reverted(&mut tx, id, actor, reason).await?;

    super::suppress_pair(
        &mut *tx,
        SeriesId::from_uuid(row.left_id),
        SeriesId::from_uuid(row.right_id),
        actor,
    )
    .await?;
    tx.commit().await?;

    Ok(Reverted::Merge(Box::new(undo), cleaned))
}

/// What reverting one decision put back.
#[derive(Debug)]
pub enum Reverted {
    /// A merge: the restored series and what disentangling took off the survivor.
    Merge(Box<MergeUndo>, Disentangled),
    /// A split: the parts went back onto their parent.
    Split(RevertedSplit),
}

async fn stamp_reverted(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
    actor: Option<UserId>,
    reason: &str,
) -> DbResult<()> {
    sqlx::query!(
        "UPDATE merge_decisions \
            SET reverted_at = now(), reverted_by = $2, revert_reason = $3 \
          WHERE id = $1",
        id,
        actor.map(UserId::as_uuid),
        reason,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Marks a decision wrong, with the operator's reason, and suppresses the pair.
///
/// Independent of the revert: a correct merge can be worth undoing as a precaution and a wrong
/// one not worth the disruption, and the flag is tuning evidence either way. The suppression is
/// attempted either way, but [`suppress_pair`](super::suppress_pair) writes a row only when both
/// series exist: for a merge still in force the absorbed series is gone and nothing is written,
/// and [`revert_merge_decision`] writes the suppression once it restores the series.
///
/// Returns whether this call was the one that flagged it.
///
/// # Errors
/// [`DbError::NotFound`] when no such decision exists; otherwise [`DbError::Sqlx`].
pub async fn flag_merge_decision(
    pool: &sqlx::PgPool,
    id: Uuid,
    actor: Option<UserId>,
    reason: &str,
) -> DbResult<bool> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query!(
        "UPDATE merge_decisions \
            SET flagged_at = now(), flagged_by = $2, flag_reason = $3 \
          WHERE id = $1 AND flagged_at IS NULL \
          RETURNING left_id, right_id",
        id,
        actor.map(UserId::as_uuid),
        reason,
    )
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        // Either unknown or already flagged; distinguish so a double click is not a 404.
        let exists = sqlx::query_scalar!(
            "SELECT count(*) AS \"count!\" FROM merge_decisions WHERE id = $1",
            id,
        )
        .fetch_one(&mut *tx)
        .await?;
        return if exists > 0 {
            Ok(false)
        } else {
            Err(DbError::NotFound)
        };
    };

    // An ingest attach journals the series against itself: nothing to keep apart.
    if row.left_id != row.right_id {
        super::suppress_pair(
            &mut *tx,
            SeriesId::from_uuid(row.left_id),
            SeriesId::from_uuid(row.right_id),
            actor,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}
