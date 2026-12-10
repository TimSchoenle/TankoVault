ALTER TABLE series_sources DROP COLUMN IF EXISTS external_ids_seen_at;
DROP TABLE IF EXISTS source_external_ids;
