-- Every session is bound to a DPoP key from here on (`docs/SESSION_REDESIGN.md` §12, step 11).
--
-- Run only once the optional rollout has lasted one idle window (30 days): by then every client
-- that refreshed at all has bound its session, and a session still unbound belongs to a client
-- that cannot prove a key and would be refused on its next request anyway.
--
-- Unbound sessions are ended and then deleted, so the rule can hold for every row. Ending them
-- first fires the session system's notification, so every instance's cache refuses their access
-- tokens at once instead of when they expire.
--
-- A CHECK, not `SET NOT NULL`: the column belongs to the session system, whose checked queries
-- read it as nullable for deployments that leave binding optional. Changing its type from here
-- would change theirs.

UPDATE tessera.sessions
   SET revoked_at = clock_timestamp(), revoked_reason = 'refused'
 WHERE jkt IS NULL AND revoked_at IS NULL;

DELETE FROM tessera.sessions WHERE jkt IS NULL;

ALTER TABLE tessera.sessions
    ADD CONSTRAINT tankovault_sessions_bound_to_a_key CHECK (jkt IS NOT NULL);
