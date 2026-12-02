-- Moves live sessions into the session system's tables, keeping their ids (the old refresh-token
-- family ids, which access tokens already in circulation name in `sid`) and their refresh-token
-- digests, so nobody is signed out by the deploy. Ended families are not copied: nothing reads
-- them again. `public.refresh_tokens` stays until the old code is deleted.
--
-- Deploy without an older replica still serving: a session it starts, rotates or ends after this
-- runs is written to `public.refresh_tokens` only, and this copy never sees it.
--
-- A family is live while one of its tokens is unrevoked and unexpired. Its absolute lifetime
-- starts at its first token, but never ends sooner than a week after this migration, so the cap
-- the old system never had does not sign every long-lived session out at once.

INSERT INTO tessera.sessions
    (id, subject, created_at, absolute_expires_at, last_refreshed_at)
SELECT f.family_id,
       f.user_id::text,
       f.first_issued,
       greatest(f.first_issued + interval '90 days', now() + interval '7 days'),
       f.last_issued
  FROM (
        SELECT family_id, user_id,
               min(created_at) AS first_issued,
               max(created_at) AS last_issued
          FROM refresh_tokens
         GROUP BY family_id, user_id
        HAVING bool_or(revoked_at IS NULL AND expires_at > now())
       ) f
ON CONFLICT (id) DO NOTHING;

-- Rotated tokens come too, without a successor link: presenting one while its session lives is
-- then reuse, as it was before.
INSERT INTO tessera.refresh_tokens
    (id, session_id, token_hash, expires_at, created_at, revoked_at)
SELECT r.id, r.family_id, r.token_hash, r.expires_at, r.created_at, r.revoked_at
  FROM refresh_tokens r
  JOIN tessera.sessions s ON s.id = r.family_id
ON CONFLICT (id) DO NOTHING;
