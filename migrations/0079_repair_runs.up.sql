-- Matching plan v2, section 4 step 4: automatic hub splits run in capped, audited batches. A
-- run's splits are the `merge_decisions` rows whose `sweep_id` is the run's id.
CREATE TABLE repair_runs (
  id            uuid PRIMARY KEY,
  -- `shadow` writes the proposed splits as `outcome = 'shadow'` journal rows and changes nothing.
  mode          text NOT NULL CHECK (mode IN ('shadow', 'apply')),
  series_cap    integer NOT NULL CHECK (series_cap > 0),
  started_at    timestamptz NOT NULL DEFAULT now(),
  finished_at   timestamptz,
  series_split  integer NOT NULL DEFAULT 0,
  -- The after-the-fact sample audit. An applied run that is unaudited, or audited below the
  -- precision floor, blocks the next applied run.
  audit_sampled integer,
  audit_wrong   integer,
  audited_at    timestamptz,
  -- Named `actor_id` so `repo_privacy.rs` enumerates the table and forces an export decision.
  actor_id      uuid REFERENCES users(id) ON DELETE SET NULL,
  reverted_at   timestamptz,
  CONSTRAINT repair_runs_audit CHECK (audit_wrong IS NULL OR audit_wrong BETWEEN 0 AND audit_sampled)
);
CREATE INDEX repair_runs_actor_idx ON repair_runs (actor_id) WHERE actor_id IS NOT NULL;

-- A split is reverted from the record in its `evidence`, not from an undo journal.
-- `NOT VALID`: the check only widens the one it replaces, so every existing row satisfies it.
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_revert_needs_undo;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_revert_needs_undo
  CHECK (reverted_at IS NULL OR undo IS NOT NULL OR outcome = 'split') NOT VALID;
