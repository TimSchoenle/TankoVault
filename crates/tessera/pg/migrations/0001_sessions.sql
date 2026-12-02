-- Sessions and their rotating refresh tokens. A session is what a reader sees and revokes; its
-- id is stable across rotations. Refresh tokens are stored only as digests.

CREATE TABLE tessera.sessions (
    id                  uuid PRIMARY KEY,
    -- The host's subject ref. Byte comparison: the host's triggers and its code must spell a
    -- subject identically, and a locale-aware collation would make that slower, not safer.
    subject             text COLLATE "C" NOT NULL CHECK (length(subject) BETWEEN 1 AND 128),
    -- The DPoP key thumbprint the session is bound to; NULL for a bearer session.
    jkt                 text,
    device_browser      text,
    device_os           text,
    created_at          timestamptz NOT NULL,
    absolute_expires_at timestamptz NOT NULL,
    last_refreshed_at   timestamptz NOT NULL,
    revoked_at          timestamptz,
    revoked_reason      text CHECK (revoked_reason IN (
        'logout', 'user_revoked', 'admin_revoked', 'password_changed', 'password_reset',
        'email_changed', 'reuse_detected', 'refused', 'erasure', 'dpop_key_mismatch'
    )),
    CHECK ((revoked_at IS NULL) = (revoked_reason IS NULL))
);

CREATE INDEX sessions_live_by_subject ON tessera.sessions (subject) WHERE revoked_at IS NULL;
-- The change feed's reload reads the sessions ended within the marker window.
CREATE INDEX sessions_by_revoked_at ON tessera.sessions (revoked_at) WHERE revoked_at IS NOT NULL;

CREATE TABLE tessera.refresh_tokens (
    id          uuid PRIMARY KEY,
    session_id  uuid NOT NULL REFERENCES tessera.sessions (id) ON DELETE CASCADE,
    token_hash  text NOT NULL UNIQUE,
    expires_at  timestamptz NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    revoked_at  timestamptz,
    -- Set only by rotation. What separates a replayed rotated token (theft) from one revoked
    -- because its session ended (not theft).
    replaced_by uuid
);

CREATE INDEX refresh_tokens_live_by_session
    ON tessera.refresh_tokens (session_id) WHERE revoked_at IS NULL;
