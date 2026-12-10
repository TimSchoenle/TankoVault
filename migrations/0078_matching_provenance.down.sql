DELETE FROM merge_decisions WHERE outcome IN ('attached', 'split', 'shadow') OR left_id >= right_id;
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_outcome_check;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_outcome_check
  CHECK (outcome IN ('merged', 'queued', 'requeued', 'reopened', 'withdrawn',
                     'distinct', 'deferred', 'unchanged'));
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_pair_order;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_pair_order CHECK (left_id < right_id);
-- Fold every cannot-link between two live series back into a legacy dismissal, so a judgement
-- made after deploy survives the rollback. A cannot-link whose sources now share a series has no
-- legacy form; it was already contradicted by a merge the old model would have kept.
INSERT INTO merge_candidates
  (id, series_id, candidate_id, score, reason, resolved, outcome, resolved_by, resolved_at)
SELECT gen_random_uuid(), lo, hi, 0, 'operator marked distinct', true, 'dismissed', actor_id, created_at
FROM (
  SELECT DISTINCT ON (least(a.series_id, b.series_id), greatest(a.series_id, b.series_id))
         least(a.series_id, b.series_id) AS lo, greatest(a.series_id, b.series_id) AS hi,
         c.actor_id, c.created_at
  FROM match_constraints c
  JOIN series_sources a ON a.id = c.a_source_id
  JOIN series_sources b ON b.id = c.b_source_id
  WHERE c.kind = 'cannot' AND a.series_id <> b.series_id
  ORDER BY least(a.series_id, b.series_id), greatest(a.series_id, b.series_id), c.created_at
) f
ON CONFLICT (series_id, candidate_id) DO UPDATE
  SET resolved = true, outcome = 'dismissed', updated_at = now();
DROP TABLE IF EXISTS match_constraints;
ALTER TABLE sync_mappings DROP CONSTRAINT IF EXISTS sync_mappings_origin_check;
ALTER TABLE sync_mappings DROP COLUMN IF EXISTS origin;
