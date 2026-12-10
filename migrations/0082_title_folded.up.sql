-- Matching plan v2, WP5: a romanisation-folded blocking key. The SQL twin of
-- `tankovault_domain::title_keys::folded_key`; `repo_matching`'s parity test holds the two to the
-- same output, so change both or neither.
CREATE FUNCTION title_folded(normalized text) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
  SELECT CASE
    WHEN normalized ~ '[^a-z0-9 ]' THEN replace(normalized, ' ', '')
    ELSE replace(replace(replace(replace(
           regexp_replace(
             regexp_replace(
               regexp_replace(btrim(regexp_replace(normalized, ' +', ' ', 'g')),
                              '^(the|an|a) (?=\S)', ''),
               '(?<=\S) the$', ''),
             '(^| )wo(?= |$)', '\1o', 'g'),
           ' ', ''), 'ou', 'o'), 'oo', 'o'), 'uu', 'u')
  END
$$;

-- Expression indexes, not stored columns: no table rewrite, and every write path stays as it is.
CREATE INDEX IF NOT EXISTS series_folded_title_idx ON series (title_folded(normalized_title));
CREATE INDEX IF NOT EXISTS series_titles_folded_idx ON series_titles (title_folded(normalized));
CREATE INDEX IF NOT EXISTS series_sources_folded_idx ON series_sources (title_folded(provider_title_normalized))
  WHERE title_identity;
