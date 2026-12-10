//! Owns `match_labels`: operator judgements of pairs, with the evidence they judged, exported in
//! the replay harness's labelled-row shape.

use sqlx::{PgExecutor, PgPool};
use tankovault_domain::{SeriesId, UserId};
use uuid::Uuid;

use crate::error::DbResult;

/// A human's judgement of a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchLabel {
    /// One work.
    Same,
    /// Two works.
    Different,
    /// Could not tell.
    Unsure,
}

impl MatchLabel {
    /// The stored slug.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Different => "different",
            Self::Unsure => "unsure",
        }
    }
}

/// Where a label came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelSource {
    /// An operator merged a queued pair.
    QueueMerge,
    /// An operator dismissed a queued pair.
    QueueDismiss,
    /// An operator labelled a pair without acting on it.
    Operator,
}

impl LabelSource {
    /// The stored slug.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QueueMerge => "queue_merge",
            Self::QueueDismiss => "queue_dismiss",
            Self::Operator => "operator",
        }
    }
}

/// Labels a pair with the evidence of its latest journalled decision.
///
/// Returns `false` when the journal holds no decision with evidence for the pair: a label with
/// nothing to replay is no use to the eval set.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn label_pair<'e, E: PgExecutor<'e>>(
    exec: E,
    pair: (SeriesId, SeriesId),
    label: MatchLabel,
    source: LabelSource,
    actor: Option<UserId>,
) -> DbResult<bool> {
    let (a, b) = (pair.0.as_uuid(), pair.1.as_uuid());
    let written = sqlx::query_scalar!(
        "WITH latest AS ( \
           SELECT id, left_id, right_id, verdict, reason, signals, evidence, policy \
           FROM merge_decisions \
           WHERE left_id = LEAST($1::uuid, $2::uuid) AND right_id = GREATEST($1::uuid, $2::uuid) \
             AND evidence ? 'left' \
           ORDER BY decided_at DESC LIMIT 1 \
         ), w AS ( \
           INSERT INTO match_labels (left_id, right_id, label, source, decision_id, verdict, \
                                     reason, signals, evidence, policy, actor_id) \
           SELECT left_id, right_id, $3, $4, id, verdict, reason, signals, evidence, policy, $5 \
           FROM latest \
           ON CONFLICT (left_id, right_id) DO UPDATE SET \
             label = EXCLUDED.label, source = EXCLUDED.source, \
             decision_id = EXCLUDED.decision_id, verdict = EXCLUDED.verdict, \
             reason = EXCLUDED.reason, signals = EXCLUDED.signals, \
             evidence = EXCLUDED.evidence, policy = EXCLUDED.policy, \
             actor_id = EXCLUDED.actor_id, created_at = now() \
           RETURNING 1 \
         ) \
         SELECT count(*) AS \"n!\" FROM w",
        a,
        b,
        label.as_str(),
        source.as_str(),
        actor.map(UserId::as_uuid),
    )
    .fetch_one(exec)
    .await?;
    Ok(written > 0)
}

/// Returns the pair a queue row names, resolved or not.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only; an unknown id is `Ok(None)`.
pub async fn merge_candidate_pair<'e, E: PgExecutor<'e>>(
    exec: E,
    id: Uuid,
) -> DbResult<Option<(SeriesId, SeriesId)>> {
    let row = sqlx::query!(
        "SELECT series_id, candidate_id FROM merge_candidates WHERE id = $1",
        id
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| {
        (
            SeriesId::from_uuid(r.series_id),
            SeriesId::from_uuid(r.candidate_id),
        )
    }))
}

/// Returns every label as one replay-harness row (`tankovault_matcher::replay::DecisionRow`),
/// oldest first, stratum `operator_<source>`.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn export_labels(pool: &PgPool) -> DbResult<Vec<serde_json::Value>> {
    let rows = sqlx::query_scalar!(
        "SELECT jsonb_build_object( \
           'id', coalesce(decision_id, id)::text, 'label', label, \
           'stratum', 'operator_' || source, 'verdict', verdict, 'reason', reason, \
           'signals', to_jsonb(signals), 'evidence', evidence, 'policy', policy) AS \"row!\" \
         FROM match_labels ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
