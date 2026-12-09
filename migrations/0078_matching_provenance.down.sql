DELETE FROM merge_decisions WHERE outcome IN ('attached', 'split', 'shadow') OR left_id >= right_id;
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_outcome_check;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_outcome_check
  CHECK (outcome IN ('merged', 'queued', 'requeued', 'reopened', 'withdrawn',
                     'distinct', 'deferred', 'unchanged'));
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_pair_order;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_pair_order CHECK (left_id < right_id);
DROP TABLE IF EXISTS match_constraints;
ALTER TABLE sync_mappings DROP CONSTRAINT IF EXISTS sync_mappings_origin_check;
ALTER TABLE sync_mappings DROP COLUMN IF EXISTS origin;
