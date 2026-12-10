-- A reverted split has no undo journal; an empty one satisfies the narrower check without making
-- it revertible again, so a later update to the row (a flag) still passes.
UPDATE merge_decisions SET undo = '{}'::jsonb
 WHERE outcome = 'split' AND reverted_at IS NOT NULL AND undo IS NULL;
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_revert_needs_undo;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_revert_needs_undo
  CHECK (reverted_at IS NULL OR undo IS NOT NULL) NOT VALID;
DROP TABLE IF EXISTS repair_runs;
