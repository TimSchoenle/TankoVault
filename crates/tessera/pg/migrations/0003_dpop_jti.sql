-- DPoP proofs claimed by state-changing requests, shared by every instance so a write cannot be
-- replayed on another one. UNLOGGED: entries live minutes, and losing them in a crash only
-- reopens a window the nonce already bounds.
CREATE UNLOGGED TABLE tessera.dpop_jti (
    key        bytea PRIMARY KEY,
    expires_at timestamptz NOT NULL
);

CREATE INDEX dpop_jti_by_expiry ON tessera.dpop_jti (expires_at);
