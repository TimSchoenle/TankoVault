ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_revert_needs_undo;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_revert_needs_undo
  CHECK (reverted_at IS NULL OR undo IS NOT NULL) NOT VALID;
DROP TABLE IF EXISTS repair_runs;
