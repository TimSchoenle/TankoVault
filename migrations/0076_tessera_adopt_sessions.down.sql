-- The previous release reads `public.refresh_tokens` again. Every legacy token whose session the
-- session system ended (a sign-out, a password reset, a revocation) or which it rotated away is
-- revoked there too, or rolling back would bring an ended session back to life. Sessions still
-- live keep their legacy tokens; sessions started since this migration have none, and their
-- readers sign in again.
UPDATE refresh_tokens r
   SET revoked_at = now()
 WHERE r.revoked_at IS NULL
   AND (EXISTS (SELECT 1 FROM tessera.sessions s
                 WHERE s.id = r.family_id AND s.revoked_at IS NOT NULL)
        OR EXISTS (SELECT 1 FROM tessera.refresh_tokens t
                    WHERE t.id = r.id AND t.revoked_at IS NOT NULL));

-- The copied sessions stay: a newer release may still be serving them.
