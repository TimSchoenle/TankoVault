-- Matching plan v2, WP4: tracker ids a provider publishes for one of its series. Keyed on the
-- source, so the evidence moves with the source through merges, reverts and splits.
CREATE TABLE source_external_ids (
  series_source_id uuid NOT NULL REFERENCES series_sources(id) ON DELETE CASCADE,
  kind             text NOT NULL CHECK (kind IN ('anilist', 'mal', 'mangaupdates', 'kitsu')),
  external_id      text NOT NULL CHECK (external_id <> '' AND length(external_id) <= 32),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (series_source_id, kind)
);
-- Blocking: every other source naming the same id.
CREATE INDEX source_external_ids_id_idx ON source_external_ids (kind, external_id);
-- When the snapshot those rows came from was fetched: an older scan never replaces a newer one.
ALTER TABLE series_sources ADD COLUMN external_ids_seen_at timestamptz;
