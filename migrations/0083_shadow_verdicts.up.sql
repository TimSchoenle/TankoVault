-- Matching plan v2, WP9: what scorer v2 would have decided, recorded beside v1's verdict while
-- `matching.model = shadow`. One row per pair and model version, rewritten each time the sweep
-- judges the pair again, so the diff report reads the current disagreement, not its history.
CREATE TABLE shadow_verdicts (
  left_id        uuid NOT NULL,
  right_id       uuid NOT NULL,
  model_version  text NOT NULL,
  v1_verdict     text NOT NULL CHECK (v1_verdict IN ('auto', 'review', 'distinct')),
  v1_reason      text NOT NULL,
  v2_verdict     text NOT NULL CHECK (v2_verdict IN ('auto', 'review', 'distinct')),
  v2_reason      text NOT NULL,
  v2_score       real NOT NULL,
  comparison     jsonb NOT NULL,
  judged_at      timestamptz NOT NULL DEFAULT now(),
  -- No foreign keys: a merge deletes one side, and the row is the record of what was decided
  -- about it.
  CONSTRAINT shadow_verdicts_order CHECK (left_id < right_id),
  PRIMARY KEY (left_id, right_id, model_version)
);
CREATE INDEX shadow_verdicts_cell_idx ON shadow_verdicts (model_version, v1_verdict, v2_verdict);
