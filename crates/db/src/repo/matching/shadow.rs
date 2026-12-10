//! Owns `shadow_verdicts`: scorer v2's verdict beside v1's while the sweep runs in shadow mode,
//! and the diff report read from it.

use sqlx::{PgExecutor, PgPool};
use tankovault_domain::SeriesId;
use uuid::Uuid;

use crate::error::DbResult;

/// One pair where the two scorers were compared.
#[derive(Debug, Clone)]
pub struct ShadowVerdict<'a> {
    /// The pair, in either order; stored lower id first.
    pub pair: (SeriesId, SeriesId),
    /// The v2 weights that produced the verdict.
    pub model_version: &'a str,
    /// v1's verdict slug and reason.
    pub v1: (&'a str, &'a str),
    /// v2's verdict slug and reason.
    pub v2: (&'a str, &'a str),
    /// v2's summed weights.
    pub v2_score: f32,
    /// v2's comparison vector, as `{feature: level}`.
    pub comparison: serde_json::Value,
}

/// Records a batch of comparisons in one statement: a disagreement upserts its pair's row, and an
/// agreement deletes it, so a pair rejudged into agreement leaves the diff.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn record_shadow_verdicts<'e, E: PgExecutor<'e>>(
    exec: E,
    rows: &[ShadowVerdict<'_>],
) -> DbResult<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut lo = Vec::with_capacity(rows.len());
    let mut hi = Vec::with_capacity(rows.len());
    let (mut version, mut v1, mut v1_reason, mut v2, mut v2_reason, mut score, mut cmp) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    for r in rows {
        let (a, b) = (r.pair.0.as_uuid(), r.pair.1.as_uuid());
        lo.push(a.min(b));
        hi.push(a.max(b));
        version.push(r.model_version);
        v1.push(r.v1.0);
        v1_reason.push(r.v1.1);
        v2.push(r.v2.0);
        v2_reason.push(r.v2.1);
        score.push(r.v2_score);
        cmp.push(r.comparison.clone());
    }
    sqlx::query!(
        "WITH r AS ( \
           SELECT * FROM unnest($1::uuid[], $2::uuid[], $3::text[], $4::text[], $5::text[], \
                                $6::text[], $7::text[], $8::real[], $9::jsonb[]) \
                    AS t(lo, hi, ver, v1, v1_reason, v2, v2_reason, score, cmp) \
         ), agreed AS ( \
           DELETE FROM shadow_verdicts sv USING r \
            WHERE r.v1 = r.v2 AND sv.left_id = r.lo AND sv.right_id = r.hi \
              AND sv.model_version = r.ver \
         ) \
         INSERT INTO shadow_verdicts (left_id, right_id, model_version, v1_verdict, v1_reason, \
                                      v2_verdict, v2_reason, v2_score, comparison) \
         SELECT lo, hi, ver, v1, v1_reason, v2, v2_reason, score, cmp FROM r WHERE v1 <> v2 \
         ON CONFLICT (left_id, right_id, model_version) DO UPDATE SET \
           v1_verdict = EXCLUDED.v1_verdict, v1_reason = EXCLUDED.v1_reason, \
           v2_verdict = EXCLUDED.v2_verdict, v2_reason = EXCLUDED.v2_reason, \
           v2_score = EXCLUDED.v2_score, comparison = EXCLUDED.comparison, judged_at = now()",
        &lo,
        &hi,
        &version as &[&str],
        &v1 as &[&str],
        &v1_reason as &[&str],
        &v2 as &[&str],
        &v2_reason as &[&str],
        &score,
        &cmp,
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// One cell of the shadow diff: how many pairs v1 and v2 put in these two verdicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowCell {
    /// v1's verdict slug.
    pub v1: String,
    /// v2's verdict slug.
    pub v2: String,
    /// Pairs in the cell.
    pub pairs: i64,
}

/// Returns the v1-by-v2 verdict matrix for a model version, largest cell first.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn shadow_diff(pool: &PgPool, model_version: &str) -> DbResult<Vec<ShadowCell>> {
    let rows = sqlx::query!(
        "SELECT v1_verdict, v2_verdict, count(*) AS \"pairs!\" FROM shadow_verdicts \
         WHERE model_version = $1 GROUP BY 1, 2 ORDER BY 3 DESC, 1, 2",
        model_version,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ShadowCell {
            v1: r.v1_verdict,
            v2: r.v2_verdict,
            pairs: r.pairs,
        })
        .collect())
}

/// One disagreeing pair, for labelling.
#[derive(Debug, Clone)]
pub struct ShadowSample {
    /// The pair, lower id first.
    pub pair: (Uuid, Uuid),
    /// Both canonical titles, when the series still exist.
    pub titles: (Option<String>, Option<String>),
    /// v1's reason.
    pub v1_reason: String,
    /// v2's reason and score.
    pub v2: (String, f32),
    /// v2's comparison vector.
    pub comparison: serde_json::Value,
}

/// Returns up to `limit` random pairs from one cell of the diff.
///
/// # Errors
/// [`crate::DbError::Sqlx`] only.
pub async fn shadow_sample(
    pool: &PgPool,
    model_version: &str,
    cell: (&str, &str),
    limit: i64,
) -> DbResult<Vec<ShadowSample>> {
    let rows = sqlx::query!(
        "SELECT v.left_id, v.right_id, l.canonical_title AS \"left_title?\", \
                r.canonical_title AS \"right_title?\", v.v1_reason, v.v2_reason, v.v2_score, \
                v.comparison \
         FROM shadow_verdicts v \
         LEFT JOIN series l ON l.id = v.left_id LEFT JOIN series r ON r.id = v.right_id \
         WHERE v.model_version = $1 AND v.v1_verdict = $2 AND v.v2_verdict = $3 \
         ORDER BY random() LIMIT $4",
        model_version,
        cell.0,
        cell.1,
        limit,
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ShadowSample {
            pair: (r.left_id, r.right_id),
            titles: (r.left_title, r.right_title),
            v1_reason: r.v1_reason,
            v2: (r.v2_reason, r.v2_score),
            comparison: r.comparison,
        })
        .collect())
}
