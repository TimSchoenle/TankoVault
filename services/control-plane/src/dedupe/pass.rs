//! Owns one pass over the shortlist: read each pair, adjudicate it, act on the verdict, and queue
//! the rest.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use tankovault_contracts::admin::MergeSweepView;
use tankovault_db::PgPool;
use tankovault_db::repo::matching::{
    self, DistinctVerdict, DuplicatePair, NewMergeCandidate, NewMergeDecision, QueueOutcome,
    SeriesMatchFacts, ShadowVerdict,
};
use tankovault_domain::matching::{LiveTiming, MergeVerdict};
use tankovault_domain::{SeriesId, UserId};
use tankovault_matcher::cluster;
use tankovault_matcher::v2::{self, VerdictV2, adjudicate_v2};
use tankovault_matcher::{
    Adjudication, PairReading, PairSide, ScorerModel, Thresholds, adjudicate, apply_live_timing,
    read_pair, wants_live_timing,
};
use uuid::Uuid;

use super::{
    journal::{JournalContext, journal, journal_payloads, policy_json, review_reason},
    judgement::{Action, Judged, Trigger},
    run::{SweepBudget, SweepScope},
};

/// Runs one pass of a sweep.
///
/// # Three phases, and why the merges are not in the last one
///
/// Judging is cheap and writing is not: a run judges thousands of pairs, and two statements on each
/// would make round trips (not scoring, and not the shortlist query) the cost of a sweep. The
/// review and distinct verdicts and their journal rows are therefore buffered and written once
/// each.
///
/// Merges stay inline in the judging phase, for two independent reasons. They mutate the
/// catalogue, so every later pair naming an absorbed series or its survivor has stale facts and
/// must be skipped; and a merge's journal row is the only one carrying an undo record, so it is
/// written in the merge's own transaction, never batched or best-effort.
///
/// # Errors
///
/// Returns an error on a database failure; merges already committed stay committed (idempotent,
/// safe to re-run).
pub(super) async fn sweep_once(
    pool: &PgPool,
    policy: Thresholds,
    budget: SweepBudget,
    scope: SweepScope,
    actor: Option<UserId>,
    refused: &mut HashSet<DuplicatePair>,
) -> anyhow::Result<(MergeSweepView, Vec<DuplicatePair>)> {
    let (pairs, triggers) = shortlist(pool, budget, scope).await?;
    if pairs.is_empty() {
        return Ok((MergeSweepView::default(), Vec::new()));
    }

    let pass = Pass {
        pool,
        thresholds: policy,
        budget,
        triggers,
        ctx: JournalContext {
            // One id for the whole run, so a bad sweep can be read, and reverted, as a unit.
            sweep_id: Uuid::now_v7(),
            actor,
            policy: policy_json(policy),
        },
        // Batched reads for the whole shortlist. `pair_similarities` is per-pair, not
        // per-series; omitting it would re-score a trigram-matched row lower on no new evidence.
        facts: load_facts(pool, &pairs).await?,
        similarity: matching::pair_similarities(pool, &pairs)
            .await?
            .into_iter()
            .collect(),
        cannot: matching::cannot_linked_pairs(pool, &pairs)
            .await?
            .into_iter()
            .collect(),
        refused: Mutex::new(std::mem::take(refused)),
    };

    let mut report = MergeSweepView::default();
    let mut shadows = Vec::new();
    let judged = pass.judge(&pairs, &mut report, &mut shadows).await;
    *refused = std::mem::take(
        &mut *pass
            .refused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    // Before the error propagates: a merge earlier in the pass is committed, and its comparison
    // cannot be taken again once one side is gone.
    record_shadows(pool, &shadows).await;
    let judged = judged?;
    let writes = flush_queue_writes(pool, &judged, &mut report).await?;
    let repeat_deferrals = repeat_deferrals(pool, &judged).await;

    let payloads = journal_payloads(&judged, &writes, &repeat_deferrals);
    let decisions: Vec<NewMergeDecision<'_>> = payloads
        .iter()
        .map(|(judged, payload)| judged.journal(&pass.ctx, payload, None))
        .collect();
    journal(pool, &decisions).await;

    Ok((report, pairs))
}

/// One pair as scored before any merge of the pass.
type Scored<'f> = (
    DuplicatePair,
    &'f SeriesMatchFacts,
    &'f SeriesMatchFacts,
    f32,
    PairReading,
    Adjudication,
    Option<LiveTiming>,
    Option<ScoredV2>,
);

/// Which `pairs` (with whether this pass's clustering split them) stay apart, counting the
/// refusals of earlier passes; records this pass's into `refused`.
pub(super) fn kept_apart(
    pairs: &[(DuplicatePair, bool)],
    refused: &mut HashSet<DuplicatePair>,
) -> Vec<bool> {
    let out = pairs
        .iter()
        .map(|&(pair, apart)| apart || refused.contains(&refusal_key(pair)))
        .collect();
    refused.extend(
        pairs
            .iter()
            .filter(|(_, apart)| *apart)
            .map(|&(p, _)| refusal_key(p)),
    );
    out
}

/// Moves `absorbed`'s refusals onto `survivor`, which now answers for both.
pub(super) fn carry_refusals(
    refused: &mut HashSet<DuplicatePair>,
    absorbed: SeriesId,
    survivor: SeriesId,
) {
    let carried: Vec<DuplicatePair> = refused
        .iter()
        .filter_map(|&(a, b)| {
            let other = if a == absorbed {
                b
            } else if b == absorbed {
                a
            } else {
                return None;
            };
            (other != survivor).then(|| refusal_key((survivor, other)))
        })
        .collect();
    refused.extend(carried);
}

fn refusal_key((a, b): DuplicatePair) -> DuplicatePair {
    (a.min(b), a.max(b))
}

/// A pair both scorers judged, for `shadow_verdicts`; an agreement clears the pair's row.
struct Shadow {
    pair: DuplicatePair,
    v1: (&'static str, &'static str),
    v2: VerdictV2,
}

/// Writes the pass's comparisons. Best-effort: the shadow record must not fail the sweep.
async fn record_shadows(pool: &PgPool, shadows: &[Shadow]) {
    let rows: Vec<ShadowVerdict<'_>> = shadows
        .iter()
        .map(|s| ShadowVerdict {
            pair: s.pair,
            model_version: v2::MODEL_VERSION,
            v1: s.v1,
            v2: (s.v2.adjudication.verdict.as_str(), s.v2.adjudication.reason),
            v2_score: s.v2.score,
            comparison: serde_json::Value::Object(
                s.v2.comparison
                    .iter()
                    .map(|(f, l)| {
                        (
                            format!("{f:?}").to_lowercase(),
                            format!("{l:?}").to_lowercase().into(),
                        )
                    })
                    .collect(),
            ),
        })
        .collect();
    if let Err(e) = matching::record_shadow_verdicts(pool, &rows).await {
        tracing::warn!(error = %e, rows = rows.len(), "could not record shadow verdicts");
    }
}

/// A v2 verdict with the reading and live timing it was decided on.
type ScoredV2 = (VerdictV2, PairReading, Option<LiveTiming>);

/// v1's reading, verdict and live timing, and v2's when the model computes it.
pub(super) type Verdicts = (
    PairReading,
    Adjudication,
    Option<LiveTiming>,
    Option<ScoredV2>,
);

/// A pair scored before live timing, with which scorer would turn on it.
///
/// Each scorer sees timing only when it asked for it, so shadow mode acts on exactly the v1
/// verdict that v1 mode would; v2 asking for timing must not change v1's verdict.
pub(super) struct Prepared {
    base: PairReading,
    verdict: Adjudication,
    v2: Option<VerdictV2>,
    v1_wants: bool,
    v2_wants: bool,
}

/// Whether live timing could change a v2 verdict: a review, or an automatic merge that rests on
/// the score, which a timing conflict (-6) drops below `T_AUTO`. A shared trusted id merges
/// whatever the timing says.
fn v2_wants_timing(v: &VerdictV2) -> bool {
    match v.adjudication.verdict {
        MergeVerdict::Review => true,
        MergeVerdict::Auto => v.adjudication.reason != "strong_id_agreement",
        MergeVerdict::Distinct => false,
    }
}

impl Prepared {
    pub(super) fn new(
        left: &SeriesMatchFacts,
        right: &SeriesMatchFacts,
        trigram: f32,
        thresholds: Thresholds,
    ) -> Self {
        let base = best_reading(left, right, trigram);
        let verdict = adjudicate(base.assessment, thresholds);
        let v2 = (thresholds.model != ScorerModel::V1)
            .then(|| adjudicate_v2(side(left), side(right), &base));
        let v1_wants = wants_live_timing(&base, &verdict);
        let v2_wants = v2.as_ref().is_some_and(v2_wants_timing);
        Self {
            base,
            verdict,
            v2,
            v1_wants,
            v2_wants,
        }
    }

    /// Whether live timing could change a verdict: v1's own rule, or a v2 review or score-based
    /// merge.
    pub(super) fn wants_timing(&self) -> bool {
        self.v1_wants || self.v2_wants
    }

    /// Folds `timing` into the reading of each scorer that asked for it, and re-adjudicates.
    pub(super) fn finish(
        self,
        left: &SeriesMatchFacts,
        right: &SeriesMatchFacts,
        thresholds: Thresholds,
        timing: Option<LiveTiming>,
    ) -> Verdicts {
        let timed = |t: LiveTiming| {
            let mut reading = self.base.clone();
            apply_live_timing(&mut reading, t);
            reading
        };
        let v2 = self.v2.map(|v2| match timing.filter(|_| self.v2_wants) {
            Some(t) => {
                let reading = timed(t);
                let judged = adjudicate_v2(side(left), side(right), &reading);
                (judged, reading, Some(t))
            }
            None => (v2, self.base.clone(), None),
        });
        match timing.filter(|_| self.v1_wants) {
            Some(t) => {
                let reading = timed(t);
                let verdict = adjudicate(reading.assessment, thresholds);
                (reading, verdict, Some(t), v2)
            }
            None => (self.base, self.verdict, None, v2),
        }
    }
}

/// Everything one pass needs that does not change while it runs.
struct Pass<'a> {
    pool: &'a PgPool,
    thresholds: Thresholds,
    budget: SweepBudget,
    triggers: HashMap<DuplicatePair, Trigger>,
    ctx: JournalContext,
    facts: HashMap<SeriesId, SeriesMatchFacts>,
    similarity: HashMap<DuplicatePair, f32>,
    /// Pairs an operator said are different works, whatever the scorer now reads.
    cannot: HashSet<DuplicatePair>,
    /// Pairs cluster resolution kept apart earlier in this run. A later pass sees a merged
    /// survivor and only the one edge left, so it would otherwise re-admit what the full group
    /// refused.
    refused: Mutex<HashSet<DuplicatePair>>,
}

impl Pass<'_> {
    /// Scores every shortlisted pair, and performs the merges as they are decided.
    ///
    /// # Errors
    ///
    /// A failed merge. Everything else this pass decides is written by the caller, in batches.
    async fn judge(
        &self,
        pairs: &[DuplicatePair],
        report: &mut MergeSweepView,
        shadows: &mut Vec<Shadow>,
    ) -> anyhow::Result<Vec<Judged<'_>>> {
        let mut absorbed: HashSet<SeriesId> = HashSet::new();
        // Absorbed series and their survivors, whose languages, sources and titles changed.
        let mut stale: HashSet<SeriesId> = HashSet::new();
        let mut judged: Vec<Judged<'_>> = Vec::with_capacity(pairs.len());

        let scored = self.score_all(pairs).await?;

        for (pair, left, right, trigram, reading, verdict, live_timing, v2) in scored {
            let (a, b) = pair;
            // Facts loaded for an already-merged series are stale; skip it for the rest of the
            // pass. `sweep` runs another instead of leaving the chain for the next tick.
            if stale.contains(&a) || stale.contains(&b) {
                report.chains_deferred += 1;
                continue;
            }
            let (reading, mut verdict, live_timing) =
                self.choose(pair, (reading, verdict, live_timing, v2), shadows);
            if self.cannot.contains(&pair) {
                verdict = Adjudication {
                    verdict: MergeVerdict::Distinct,
                    reason: "cannot_link",
                    blocked_by: vec!["cannot_link"],
                };
            }
            let signals = reading.assessment.signals.labels();
            let merge = matches!(verdict.verdict, MergeVerdict::Auto)
                && report.auto_merged < self.budget.max_auto_merges;

            // Survivor keeps more of the catalogue. The absorbed id stops existing, breaking any
            // bookmark, notification or tracker mapping naming it directly.
            let (keep, drop) = if left.weight() >= right.weight() {
                (left, right)
            } else {
                (right, left)
            };
            let merged = if merge {
                let entry = self.judgement(
                    pair,
                    left,
                    right,
                    trigram,
                    reading.clone(),
                    live_timing,
                    verdict.clone(),
                    signals.clone(),
                    None,
                    Action::Merged { keep, drop },
                );
                let merged = self.merge(&entry, keep, drop).await?;
                if !merged {
                    verdict = Adjudication {
                        verdict: MergeVerdict::Distinct,
                        reason: "cannot_link",
                        blocked_by: vec!["cannot_link"],
                    };
                }
                merged.then_some(entry)
            } else {
                None
            };

            let (action, reason) = match (verdict.verdict, merged) {
                (MergeVerdict::Auto, None) => (Action::Deferred, None),
                (MergeVerdict::Auto, Some(entry)) => {
                    carry_refusals(
                        &mut self
                            .refused
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                        drop.series_id,
                        keep.series_id,
                    );
                    absorbed.insert(drop.series_id);
                    stale.extend([drop.series_id, keep.series_id]);
                    report.auto_merged += 1;
                    judged.push(entry);
                    continue;
                }
                (MergeVerdict::Review, _) => (Action::Review, Some(review_reason(&verdict))),
                (MergeVerdict::Distinct, _) => (Action::Distinct, None),
            };

            judged.push(self.judgement(
                pair,
                left,
                right,
                trigram,
                reading,
                live_timing,
                verdict,
                signals,
                reason,
                action,
            ));
        }

        report.chains_deferred += retract_absorbed(&mut judged, &absorbed);
        count_judgements(&judged, report);
        Ok(judged)
    }

    /// Scores every pair before any merge, so cluster resolution sees the whole batch.
    async fn score_all(&self, pairs: &[DuplicatePair]) -> anyhow::Result<Vec<Scored<'_>>> {
        let mut scored = Vec::with_capacity(pairs.len());
        for &pair in pairs {
            let (Some(left), Some(right)) = (self.facts.get(&pair.0), self.facts.get(&pair.1))
            else {
                continue;
            };
            let trigram = self.similarity.get(&pair).copied().unwrap_or_default();
            let (reading, verdict, live_timing, v2) = self.verdicts(left, right, trigram).await?;
            scored.push((
                pair,
                left,
                right,
                trigram,
                reading,
                verdict,
                live_timing,
                v2,
            ));
        }
        self.resolve_clusters(&mut scored);
        Ok(scored)
    }

    /// Downgrades v2 merges that cluster resolution refuses to review (`cluster_linkage`).
    ///
    /// Runs on v2's verdicts whatever the model, so shadow mode records what v2 would do.
    fn resolve_clusters(&self, scored: &mut [Scored<'_>]) {
        let refused = self
            .refused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut index: HashMap<SeriesId, usize> = HashMap::new();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for (pair, left, right, _, _, _, _, v2) in scored.iter() {
            let Some((v2, _, _)) = v2 else { continue };
            let mut node = |facts: &SeriesMatchFacts| {
                *index.entry(facts.series_id).or_insert_with(|| {
                    nodes.push(cluster::Node::of(side(facts)));
                    nodes.len() - 1
                })
            };
            let (a, b) = (node(left), node(right));
            let strong = v2.adjudication.reason == "strong_id_agreement";
            edges.push(cluster::Edge {
                a,
                b,
                score: if strong {
                    v2.score.max(v2::T_AUTO)
                } else {
                    v2.score
                },
                // An earlier pass's refusal binds the graph, not only the pair's own verdict, so
                // no other edge can pull the two into one cluster.
                blocked: !v2.adjudication.blocked_by.is_empty()
                    || self.cannot.contains(pair)
                    || refused.contains(&refusal_key(*pair)),
            });
        }
        if edges.is_empty() {
            return;
        }
        let labels = cluster::resolve_groups(&nodes, &edges, v2::T_AUTO, v2::T_REVIEW);
        let pairs: Vec<(DuplicatePair, bool)> = scored
            .iter()
            .filter(|s| s.7.is_some())
            .map(|(_, left, right, ..)| {
                let apart = labels[index[&left.series_id]] != labels[index[&right.series_id]];
                ((left.series_id, right.series_id), apart)
            })
            .collect();
        let apart = {
            let mut refused = self
                .refused
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            kept_apart(&pairs, &mut refused)
        };
        let v2s = scored.iter_mut().filter_map(|s| s.7.as_mut());
        for ((v2, _, _), apart) in v2s.zip(apart) {
            if apart && v2.adjudication.verdict == MergeVerdict::Auto {
                v2.adjudication = Adjudication {
                    verdict: MergeVerdict::Review,
                    reason: "cluster_linkage",
                    blocked_by: vec!["cluster_linkage"],
                };
            }
        }
    }

    /// Reads and adjudicates one pair under v1, and under v2 unless the model is v1, reading
    /// live timing only when [`Prepared::wants_timing`] says a verdict could turn on it.
    async fn verdicts(
        &self,
        left: &SeriesMatchFacts,
        right: &SeriesMatchFacts,
        trigram: f32,
    ) -> anyhow::Result<Verdicts> {
        let prepared = Prepared::new(left, right, trigram, self.thresholds);
        let timing = if prepared.wants_timing() {
            Some(matching::live_timing(self.pool, left.series_id, right.series_id).await?)
        } else {
            None
        };
        Ok(prepared.finish(left, right, self.thresholds, timing))
    }

    /// Records the comparison in `shadows` and returns the reading, verdict and timing the model
    /// acts on.
    fn choose(
        &self,
        pair: DuplicatePair,
        (reading, verdict, timing, v2): Verdicts,
        shadows: &mut Vec<Shadow>,
    ) -> (PairReading, Adjudication, Option<LiveTiming>) {
        let Some((v2, v2_reading, v2_timing)) = v2 else {
            return (reading, verdict, timing);
        };
        shadows.push(Shadow {
            pair,
            v1: (verdict.verdict.as_str(), verdict.reason),
            v2: v2.clone(),
        });
        if self.thresholds.model == ScorerModel::V2 {
            (v2_reading, v2.adjudication, v2_timing)
        } else {
            (reading, verdict, timing)
        }
    }

    /// Merges `drop` into `keep` as `entry` decided, and journals it with its undo in the same transaction,
    /// returning `false` when a cannot-link refused it.
    ///
    /// The undo row is the only thing standing between a wrong automatic merge and an
    /// unrecoverable one, so a journal failure fails the merge instead of being logged past.
    async fn merge(
        &self,
        entry: &Judged<'_>,
        keep: &SeriesMatchFacts,
        drop: &SeriesMatchFacts,
    ) -> anyhow::Result<bool> {
        let payload = entry.payload("merged");
        // Rechecks the cannot-links against current source ownership: an earlier merge in this
        // pass can have moved a constrained source onto one of these series.
        let Some(undo) = matching::merge_series_unless_constrained(
            self.pool,
            keep.series_id,
            drop.series_id,
            self.ctx.actor,
            "auto_merged",
            entry.journal(&self.ctx, &payload, None),
        )
        .await?
        else {
            return Ok(false);
        };
        // Info-level with both titles and signals: this is a destructive, human-free action, so
        // the log line must be enough to audit the decision after the fact even for an operator
        // who never opens the console.
        tracing::info!(
            keep = %keep.series_id,
            keep_title = %keep.canonical_title,
            dropped = %drop.series_id,
            dropped_title = %drop.canonical_title,
            score = entry.reading.assessment.score,
            reason = entry.verdict.reason,
            signals = ?entry.signals,
            matched_title = %entry.reading.matched_candidate_title,
            undo_rows = undo.row_count(),
            "auto-merged duplicate series"
        );
        Ok(true)
    }

    /// Assemble one judgement, stamping it with the shortlist it came from.
    #[expect(
        clippy::too_many_arguments,
        reason = "the fields of `Judged`, which exists precisely so the action taken and the \
                  record of that action are read out of one value. Grouping them into a second \
                  struct to pass them here would be that struct twice"
    )]
    fn judgement<'f>(
        &self,
        pair: DuplicatePair,
        left: &'f SeriesMatchFacts,
        right: &'f SeriesMatchFacts,
        trigram: f32,
        reading: PairReading,
        live_timing: Option<LiveTiming>,
        verdict: Adjudication,
        signals: Vec<&'static str>,
        reason: Option<String>,
        action: Action<'f>,
    ) -> Judged<'f> {
        Judged {
            pair,
            trigger: self.triggers.get(&pair).copied().unwrap_or(Trigger::New),
            left,
            right,
            trigram,
            reading,
            live_timing,
            verdict,
            signals,
            reason,
            action,
        }
    }
}

/// Drops the judgements this pass invalidated by merging one of their series away, returning how
/// many: a chain deferral, exactly like a pair the judging loop skipped after the merge.
///
/// That loop can only skip pairs it has **not yet reached**. A pair judged *before* the merge kept
/// a verdict naming a series the merge then deleted, and those verdicts are written in one batch
/// after the loop against two columns that are foreign keys into `series`: the row was rejected,
/// the whole statement with it, and the sweep failed with
/// `merge_candidates_candidate_id_fkey`. Any future rework that moves the merges out of the
/// judging loop, or the queue writes into it, has to keep this ordering fact answered somewhere.
///
/// Merges themselves are exempt: their pair names the absorbed series by definition, and their
/// journal row is already written and carries no foreign key.
pub(super) fn retract_absorbed(judged: &mut Vec<Judged<'_>>, absorbed: &HashSet<SeriesId>) -> i64 {
    if absorbed.is_empty() {
        return 0;
    }
    let mut retracted = 0_i64;
    judged.retain(|entry| {
        let stale = !matches!(entry.action, Action::Merged { .. })
            && (absorbed.contains(&entry.pair.0) || absorbed.contains(&entry.pair.1));
        retracted += i64::from(stale);
        !stale
    });
    retracted
}

/// Folds what the pass decided into its report.
///
/// Counted after [`retract_absorbed`], not as each pair is judged: a judgement the pass went on to
/// invalidate was not one it examined to a conclusion, and counting it there would leave
/// `pairs_examined` and `blocked` describing verdicts nothing acted on. `auto_merged` is counted
/// in the loop instead, because the merge budget is spent against it as it goes.
fn count_judgements(judged: &[Judged<'_>], report: &mut MergeSweepView) {
    for entry in judged {
        report.pairs_examined += 1;
        if !entry.verdict.blocked_by.is_empty() {
            report.blocked += 1;
        }
        if matches!(entry.action, Action::Deferred) {
            report.deferred += 1;
        }
    }
}

/// The pairs this sweep will judge, and which shortlist each came from.
///
/// Three disjoint sources, because each needs its own budget: pairs never judged before, pairs
/// an operator has yet to decide, and pairs the scorer judged apart on evidence that enrichment
/// has since changed. `find_duplicate_pairs` excludes everything the other two return, which is
/// what stops the shortlist re-offering a fixed prefix every run.
pub(super) async fn shortlist(
    pool: &PgPool,
    budget: SweepBudget,
    scope: SweepScope,
) -> anyhow::Result<(Vec<DuplicatePair>, HashMap<DuplicatePair, Trigger>)> {
    let discovered = match scope {
        SweepScope::Full => matching::find_duplicate_pairs(pool, budget.pairs).await?,
        SweepScope::Rotation => Vec::new(),
    };
    let mut triggers: HashMap<DuplicatePair, Trigger> = HashMap::new();
    for (pairs, trigger) in [
        (discovered, Trigger::New),
        (
            matching::open_merge_pairs(pool, budget.requeue).await?,
            Trigger::Requeue,
        ),
        (
            matching::distinct_merge_pairs(pool, budget.recheck).await?,
            Trigger::Recheck,
        ),
    ] {
        for pair in pairs {
            triggers.entry(pair).or_insert(trigger);
        }
    }
    let mut pairs: Vec<DuplicatePair> = triggers.keys().copied().collect();
    pairs.sort_unstable();
    Ok((pairs, triggers))
}

/// What the batched queue upserts did, keyed by pair.
pub(super) enum QueueWrite {
    Reviewed(QueueOutcome),
    /// Whether the pair had an open row that this verdict closed.
    Judged {
        was_open: bool,
    },
}

/// Writes the review and distinct verdicts, one statement each, and counts them into `report`.
async fn flush_queue_writes(
    pool: &PgPool,
    judged: &[Judged<'_>],
    report: &mut MergeSweepView,
) -> anyhow::Result<HashMap<DuplicatePair, QueueWrite>> {
    let reviews: Vec<NewMergeCandidate<'_>> = judged
        .iter()
        .filter(|j| matches!(j.action, Action::Review))
        .map(|j| NewMergeCandidate {
            pair: j.pair,
            score: j.reading.assessment.score,
            signals: &j.signals,
            // Every `Action::Review` is built with its sentence in the same expression.
            reason: j.reason.as_deref().unwrap_or_default(),
        })
        .collect();
    let distinct: Vec<DistinctVerdict<'_>> = judged
        .iter()
        .filter(|j| matches!(j.action, Action::Distinct))
        .map(|j| DistinctVerdict {
            pair: j.pair,
            score: j.reading.assessment.score,
            signals: &j.signals,
        })
        .collect();

    let mut writes = HashMap::with_capacity(reviews.len() + distinct.len());
    for (a, b, outcome) in matching::record_merge_candidates(pool, &reviews).await? {
        match outcome {
            QueueOutcome::Added => report.queued += 1,
            QueueOutcome::Refreshed => report.requeued += 1,
            QueueOutcome::Reopened => report.reopened += 1,
            QueueOutcome::Unchanged => {}
        }
        writes.insert((a, b), QueueWrite::Reviewed(outcome));
    }
    for (pair, was_open) in matching::record_distinct_pairs(pool, &distinct).await? {
        if was_open {
            report.withdrawn += 1;
        } else {
            report.distinct += 1;
        }
        writes.insert(pair, QueueWrite::Judged { was_open });
    }
    Ok(writes)
}

/// The deferred pairs of this pass whose latest journal row is already a deferral.
///
/// Best-effort like [`journal`]: a failed lookup journals every deferral, which is the old
/// behaviour, instead of failing a pass whose merges are already committed.
pub(super) async fn repeat_deferrals(
    pool: &PgPool,
    judged: &[Judged<'_>],
) -> HashSet<DuplicatePair> {
    let deferred: Vec<DuplicatePair> = judged
        .iter()
        .filter(|j| matches!(j.action, Action::Deferred))
        .map(|j| j.pair)
        .collect();
    match matching::pairs_already_deferred(pool, &deferred).await {
        Ok(pairs) => pairs.into_iter().collect(),
        Err(e) => {
            tracing::warn!(error = %e, "could not read prior deferrals; journalling them all");
            HashSet::new()
        }
    }
}

/// Loads [`SeriesMatchFacts`] for every series named by `pairs`, keyed by id.
pub(super) async fn load_facts(
    pool: &PgPool,
    pairs: &[DuplicatePair],
) -> anyhow::Result<HashMap<SeriesId, SeriesMatchFacts>> {
    let mut ids: Vec<SeriesId> = pairs.iter().flat_map(|(a, b)| [*a, *b]).collect();
    ids.sort_unstable();
    ids.dedup();

    let mut out = HashMap::with_capacity(ids.len());
    // Chunked so a large shortlist does not build one enormous array parameter.
    for chunk in ids.chunks(500) {
        for facts in matching::series_match_facts(pool, chunk).await? {
            out.insert(facts.series_id, facts);
        }
    }
    Ok(out)
}

/// One side of a pair, as the matcher reads it.
pub(super) fn side(facts: &SeriesMatchFacts) -> PairSide<'_> {
    PairSide {
        series_id: facts.series_id,
        normalized_title: &facts.normalized_title,
        alt_normalized_titles: &facts.alt_normalized_titles,
        source_titles: &facts.source_titles,
        anilist_id: facts.anilist_id.as_deref(),
        anilist_trusted: facts.anilist_trusted,
        source_ids: &facts.source_ids,
        canonical_listed: facts.canonical_listed,
        content_type: facts.content_type,
        release_year: facts.release_year,
        tags: &facts.tags,
        authors: &facts.authors,
        languages: &facts.languages,
    }
}

/// The pair's winning reading; see [`tankovault_matcher::read_pair`].
pub(super) fn best_reading(
    left: &SeriesMatchFacts,
    right: &SeriesMatchFacts,
    trigram: f32,
) -> PairReading {
    read_pair(side(left), side(right), trigram)
}

#[cfg(test)]
mod refusal_tests {
    use tankovault_config::MatchingConfig;
    use tankovault_matcher::ScorerModel;

    use super::*;
    use crate::dedupe::tests::facts;

    fn pass(pool: &PgPool, refused: HashSet<DuplicatePair>) -> Pass<'_> {
        let thresholds = Thresholds {
            model: ScorerModel::V2,
            ..MatchingConfig::default().thresholds()
        };
        Pass {
            pool,
            thresholds,
            budget: SweepBudget {
                pairs: 0,
                requeue: 0,
                recheck: 0,
                max_auto_merges: i64::MAX,
            },
            triggers: HashMap::new(),
            ctx: JournalContext {
                sweep_id: Uuid::now_v7(),
                actor: None,
                policy: serde_json::Value::Null,
            },
            facts: HashMap::new(),
            similarity: HashMap::new(),
            cannot: HashSet::new(),
            refused: Mutex::new(refused),
        }
    }

    /// A pair scored as v2 `Auto` at `score`, whatever the titles would have read.
    fn auto<'f>(
        pass: &Pass<'_>,
        left: &'f SeriesMatchFacts,
        right: &'f SeriesMatchFacts,
        score: f32,
    ) -> Scored<'f> {
        let (reading, verdict, timing, v2) = Prepared::new(left, right, 1.0, pass.thresholds)
            .finish(left, right, pass.thresholds, None);
        let (mut v2, v2_reading, v2_timing) = v2.expect("v2 runs under the v2 model");
        v2.score = score;
        v2.adjudication = Adjudication {
            verdict: if score >= v2::T_AUTO {
                MergeVerdict::Auto
            } else {
                MergeVerdict::Review
            },
            reason: "test",
            blocked_by: Vec::new(),
        };
        (
            (left.series_id, right.series_id),
            left,
            right,
            1.0,
            reading,
            verdict,
            timing,
            Some((v2, v2_reading, v2_timing)),
        )
    }

    fn v2_verdicts(scored: &[Scored<'_>]) -> Vec<MergeVerdict> {
        scored
            .iter()
            .map(|s| s.7.as_ref().expect("v2").0.adjudication.verdict)
            .collect()
    }

    /// **A refusal survives a later pass and a merge that changes the refused group's survivor.**
    ///
    /// Pass one kept A out of the B/C group by its mean link. B then merged into D, a series the
    /// first shortlist never held, and D survived. The next pass saw D~A alone at 9.5, which
    /// cleared `T_AUTO`, and a strong path through E, so A merged into the group the first pass
    /// had refused.
    #[tokio::test]
    async fn a_refusal_holds_across_passes_and_a_changed_survivor() {
        let pool = PgPool::connect_lazy("postgres://unused@localhost/unused").expect("lazy pool");
        let [sa, sb, sc, sd, se] = ["A", "B", "C", "D", "E"].map(|t| facts(t, &[], 1, 10));

        let first = pass(&pool, HashSet::new());
        let mut scored = vec![
            auto(&first, &sb, &sc, 12.5),
            auto(&first, &sb, &sa, 9.5),
            auto(&first, &sc, &sa, 3.0),
        ];
        first.resolve_clusters(&mut scored);
        assert_eq!(
            v2_verdicts(&scored),
            vec![
                MergeVerdict::Auto,
                MergeVerdict::Review,
                MergeVerdict::Review
            ],
            "sanity: the first pass refuses A",
        );
        let mut refused = first.refused.into_inner().expect("lock");
        carry_refusals(&mut refused, sb.series_id, sd.series_id);

        let second = pass(&pool, refused);
        let mut scored = vec![
            auto(&second, &sd, &sa, 9.5),
            auto(&second, &sd, &se, 12.0),
            auto(&second, &se, &sa, 12.0),
        ];
        second.resolve_clusters(&mut scored);
        let verdicts = v2_verdicts(&scored);
        assert_eq!(
            verdicts[0],
            MergeVerdict::Review,
            "the carried refusal holds: {verdicts:?}"
        );
        assert!(
            verdicts[1] != MergeVerdict::Auto || verdicts[2] != MergeVerdict::Auto,
            "no path through E may put A beside D: {verdicts:?}",
        );
    }
}
