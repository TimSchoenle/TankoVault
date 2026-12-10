-- Matching plan v2, 2.8 and 2.9: a source's language, and whether its listing title identifies
-- the work. Both come from the provider's `config.matching`:
--   language            a BCP-47 primary subtag for a single-language site
--   language_from_path  the first path segment is the language (`/en/…`, `/zh-hant/…`)
--   identity            `path` for sites whose listing titles are generated, not authored
-- Unknown language (NULL) blocks nothing.
ALTER TABLE series_sources
  ADD COLUMN language text,
  ADD COLUMN title_identity boolean NOT NULL DEFAULT true;

CREATE FUNCTION source_language(cfg jsonb, path text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
  SELECT coalesce(
    CASE WHEN (cfg->'matching'->>'language_from_path')::boolean
         THEN substring(path FROM '^/([a-z]{2})(?:-[a-z]+)?/') END,
    cfg->'matching'->>'language')
$$;

CREATE FUNCTION source_title_identity(cfg jsonb) RETURNS boolean
LANGUAGE sql IMMUTABLE AS $$
  SELECT coalesce(cfg->'matching'->>'identity', 'title') <> 'path'
$$;

-- Whether a series' canonical title is a primary identity: it has no source, or a source whose
-- title identifies the work and either the title is not an AniList rename or a source lists it.
CREATE FUNCTION series_canonical_listed(sid uuid, title_source metadata_source, normalized text)
RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT NOT EXISTS (SELECT 1 FROM series_sources ss WHERE ss.series_id = sid)
      OR (EXISTS (SELECT 1 FROM series_sources ss WHERE ss.series_id = sid AND ss.title_identity)
          AND (title_source IS DISTINCT FROM 'anilist'
               OR EXISTS (SELECT 1 FROM series_sources ss WHERE ss.series_id = sid
                           AND replace(ss.provider_title_normalized, ' ', '')
                               = replace(normalized, ' ', '')
                           -- A phantom mirror listing is no evidence (see `prune_phantom_twins`).
                           AND NOT (ss.chapter_count = 0 AND ss.last_scanned_at IS NULL
                                    AND EXISTS (SELECT 1 FROM series_sources sib
                                                 WHERE sib.series_id = ss.series_id
                                                   AND sib.provider_id = ss.provider_id
                                                   AND sib.id <> ss.id
                                                   AND (sib.chapter_count > 0
                                                        OR sib.last_scanned_at IS NOT NULL))))))
$$;

CREATE FUNCTION series_sources_matching_defaults() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  cfg jsonb;
BEGIN
  -- FOR SHARE: a concurrent preset change waits for this insert, then its re-derive sees the row.
  SELECT config INTO cfg FROM providers WHERE id = NEW.provider_id FOR SHARE;
  NEW.language := source_language(cfg, NEW.source_path);
  NEW.title_identity := source_title_identity(cfg);
  RETURN NEW;
END
$$;
CREATE TRIGGER series_sources_matching_defaults
  BEFORE INSERT OR UPDATE OF provider_id, source_path ON series_sources
  FOR EACH ROW EXECUTE FUNCTION series_sources_matching_defaults();

-- A preset re-applied to a provider re-derives its sources.
CREATE FUNCTION providers_matching_changed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  UPDATE series_sources
     SET language = source_language(NEW.config, source_path),
         title_identity = source_title_identity(NEW.config)
   WHERE provider_id = NEW.id
     AND (language IS DISTINCT FROM source_language(NEW.config, source_path)
          OR title_identity IS DISTINCT FROM source_title_identity(NEW.config));
  RETURN NULL;
END
$$;
CREATE TRIGGER providers_matching_changed
  AFTER UPDATE OF config ON providers
  FOR EACH ROW WHEN (OLD.config->'matching' IS DISTINCT FROM NEW.config->'matching')
  EXECUTE FUNCTION providers_matching_changed();

UPDATE series_sources ss
   SET language = source_language(p.config, ss.source_path),
       title_identity = source_title_identity(p.config)
  FROM providers p
 WHERE p.id = ss.provider_id AND p.config ? 'matching';
