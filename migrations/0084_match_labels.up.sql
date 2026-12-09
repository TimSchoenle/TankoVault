-- Matching plan v2, WP8: an operator's queue decision is also a label for the eval set and for
-- fitting scorer v2. The evidence is copied from the pair's latest journal row at label time,
-- because the journal is pruned and the series behind it change.
CREATE TABLE match_labels (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  left_id     uuid NOT NULL,
  right_id    uuid NOT NULL,
  label       text NOT NULL CHECK (label IN ('same', 'different', 'unsure')),
  source      text NOT NULL CHECK (source IN ('queue_merge', 'queue_dismiss', 'operator')),
  decision_id uuid,
  verdict     text NOT NULL,
  reason      text NOT NULL,
  signals     text[] NOT NULL DEFAULT '{}',
  evidence    jsonb NOT NULL,
  policy      jsonb,
  -- Named `actor_id` so `repo_privacy.rs` enumerates the table and forces an export decision.
  actor_id    uuid REFERENCES users(id) ON DELETE SET NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT match_labels_order CHECK (left_id < right_id),
  -- The latest judgement of a pair replaces an earlier one.
  CONSTRAINT match_labels_pair UNIQUE (left_id, right_id)
);
CREATE INDEX match_labels_actor_idx ON match_labels (actor_id);
