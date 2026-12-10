-- Matching plan v2, WP3: who asserted a tracker mapping, durable source-level cannot-links, and a
-- journal that can record ingest attaches and repair splits.

-- Only verified, adapter and operator mappings count as agreement between two series. Existing
-- rows stay `unknown` until mapping re-verification stamps the ones it confirms. A differing id
-- still holds a pair whatever its origin, so an unknown origin can only cost a merge, never cause
-- one.
ALTER TABLE sync_mappings
  ADD COLUMN origin text NOT NULL DEFAULT 'unknown',
  ADD CONSTRAINT sync_mappings_origin_check
    CHECK (origin IN ('unknown', 'enrichment_verified', 'adapter_link', 'user_resolver',
                      'push_search', 'operator'));

-- A dismissal keyed on two series ids cascades away when either is merged, after which the
-- sweep can merge the survivor with the other side. Keyed on sources instead, the judgement
-- survives merges, reverts and splits.
CREATE TABLE match_constraints (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  kind        text NOT NULL CHECK (kind IN ('cannot', 'must')),
  a_source_id uuid NOT NULL REFERENCES series_sources(id) ON DELETE CASCADE,
  b_source_id uuid NOT NULL REFERENCES series_sources(id) ON DELETE CASCADE,
  -- Named `actor_id` so `repo_privacy.rs` enumerates the table and forces an export decision.
  actor_id    uuid REFERENCES users(id) ON DELETE SET NULL,
  reason      text NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT match_constraints_order CHECK (a_source_id < b_source_id),
  -- Led by `a_source_id` so a source delete finds its rows by index.
  CONSTRAINT match_constraints_unique UNIQUE (a_source_id, b_source_id, kind)
);
CREATE INDEX match_constraints_b_idx ON match_constraints (b_source_id);
CREATE INDEX match_constraints_actor_idx ON match_constraints (actor_id) WHERE actor_id IS NOT NULL;

-- Every existing dismissal becomes source-level cannot-links, at most 64 per series pair. A pair
-- with a sourceless side keeps only its legacy row.
INSERT INTO match_constraints (kind, a_source_id, b_source_id, actor_id, reason, created_at)
SELECT 'cannot', lo, hi, resolved_by, 'migrated dismissal', coalesce(resolved_at, now())
FROM (
  SELECT least(x.id, y.id) AS lo, greatest(x.id, y.id) AS hi, mc.resolved_by, mc.resolved_at,
         row_number() OVER (PARTITION BY mc.id ORDER BY x.id, y.id) AS n
  FROM merge_candidates mc
  JOIN series_sources x ON x.series_id = mc.series_id
  JOIN series_sources y ON y.series_id = mc.candidate_id
  WHERE mc.outcome = 'dismissed'
) c
WHERE n <= 64
ON CONFLICT (kind, a_source_id, b_source_id) DO NOTHING;

-- An ingest attach has one series and one source, so its row names the series on both sides.
-- `split` and `shadow` are written by the split primitive and the shadow mode that follow.
-- `NOT VALID`: each new check only widens the one it replaces, so every existing row already
-- satisfies it and a validating scan of the journal under this lock would prove nothing.
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_pair_order;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_pair_order
  CHECK (left_id < right_id OR (left_id = right_id AND trigger IN ('ingest_attach', 'repair_split')))
  NOT VALID;
ALTER TABLE merge_decisions DROP CONSTRAINT merge_decisions_outcome_check;
ALTER TABLE merge_decisions ADD CONSTRAINT merge_decisions_outcome_check
  CHECK (outcome IN ('merged', 'queued', 'requeued', 'reopened', 'withdrawn',
                     'distinct', 'deferred', 'unchanged', 'attached', 'split', 'shadow'))
  NOT VALID;
