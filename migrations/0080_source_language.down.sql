DROP TRIGGER IF EXISTS providers_matching_changed ON providers;
DROP FUNCTION IF EXISTS providers_matching_changed();
DROP TRIGGER IF EXISTS series_sources_matching_defaults ON series_sources;
DROP FUNCTION IF EXISTS series_sources_matching_defaults();
DROP FUNCTION IF EXISTS source_title_identity(jsonb);
DROP FUNCTION IF EXISTS series_canonical_listed(uuid, metadata_source, text);
DROP FUNCTION IF EXISTS source_language(jsonb, text);
ALTER TABLE series_sources DROP COLUMN IF EXISTS title_identity, DROP COLUMN IF EXISTS language;
