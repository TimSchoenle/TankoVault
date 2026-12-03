-- Subject epochs: a token minted below its subject's epoch is stale. Bumped by the host's own
-- triggers through `tessera.bump_epoch`, and announced on the `tessera_auth` channel so every
-- API instance's cache learns of it without reading this table per request.

CREATE TABLE tessera.subject_epochs (
    subject   text COLLATE "C" PRIMARY KEY CHECK (length(subject) BETWEEN 1 AND 128),
    epoch     bigint NOT NULL DEFAULT 1,
    bumped_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX subject_epochs_by_bumped_at ON tessera.subject_epochs (bumped_at);

-- The host's contract: call this, in the transaction that changes anything a token's claims
-- depend on. Timestamps come from `clock_timestamp()`, not `now()` (the transaction's start): a
-- bump that waited for the subject lock must not record a time earlier than tokens minted while
-- it waited, or its marker would lapse before they expire. SECURITY DEFINER so a host role needs only EXECUTE, not write access to this schema.
-- The notification is delivered on commit, never on rollback.
CREATE FUNCTION tessera.bump_epoch(p_subject text, p_reason text) RETURNS bigint
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = tessera, pg_temp AS $$
DECLARE
    v_epoch bigint;
BEGIN
    INSERT INTO tessera.subject_epochs AS e (subject, epoch, bumped_at)
        VALUES (p_subject, 2, clock_timestamp())
        -- Saturates at the tombstone `forget_subject` writes: a host deleting a subject also
        -- cascades into rows whose triggers bump it, and an overflow there would abort the delete.
        ON CONFLICT (subject) DO UPDATE
            SET epoch = CASE WHEN e.epoch = 9223372036854775807 THEN e.epoch ELSE e.epoch + 1 END,
                bumped_at = clock_timestamp()
        RETURNING e.epoch INTO v_epoch;
    PERFORM pg_notify('tessera_auth', json_build_object(
        'k', 'epoch', 's', p_subject, 'e', v_epoch, 'r', p_reason,
        't', extract(epoch FROM clock_timestamp())
    )::text);
    RETURN v_epoch;
END $$;

-- For a subject the host deletes: its sessions go, and its epoch becomes unreachable, so any
-- token it still holds is stale everywhere.
CREATE FUNCTION tessera.forget_subject(p_subject text) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = tessera, pg_temp AS $$
BEGIN
    -- The epoch row first, as every path that also changes sessions takes it: the reverse order
    -- deadlocks against a session being ended for the same subject.
    INSERT INTO tessera.subject_epochs AS e (subject, epoch, bumped_at)
        VALUES (p_subject, 9223372036854775807, clock_timestamp())
        ON CONFLICT (subject) DO UPDATE
            SET epoch = 9223372036854775807, bumped_at = clock_timestamp();
    DELETE FROM tessera.sessions WHERE subject = p_subject;
    PERFORM pg_notify('tessera_auth', json_build_object(
        'k', 'gone', 's', p_subject, 't', extract(epoch FROM clock_timestamp())
    )::text);
END $$;

-- Takes the subject's epoch row lock, as a refresh does, for a host that is about to change its
-- sessions: the lock order is host rows, then this row, then sessions and tokens. Returns the
-- current epoch.
CREATE FUNCTION tessera.lock_subject(p_subject text) RETURNS bigint
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = tessera, pg_temp AS $$
DECLARE
    v_epoch bigint;
BEGIN
    INSERT INTO tessera.subject_epochs (subject) VALUES (p_subject) ON CONFLICT DO NOTHING;
    SELECT epoch INTO v_epoch FROM tessera.subject_epochs WHERE subject = p_subject
        FOR NO KEY UPDATE;
    RETURN v_epoch;
END $$;

-- Ends every live session of a subject and makes its outstanding access tokens stale, in the
-- caller's transaction: for a password change or reset, an operator's sign-out, an erasure.
-- Returns how many sessions ended.
CREATE FUNCTION tessera.end_subject_sessions(p_subject text, p_reason text) RETURNS bigint
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = tessera, pg_temp AS $$
DECLARE
    v_ended bigint;
BEGIN
    -- The epoch row first, as every path that also changes sessions takes it: bumping it after
    -- the session rows deadlocks against a refresh holding it while it touches a session.
    PERFORM tessera.bump_epoch(p_subject, p_reason);
    WITH ended AS (
        UPDATE tessera.sessions SET revoked_at = clock_timestamp(), revoked_reason = p_reason
         WHERE subject = p_subject AND revoked_at IS NULL
        RETURNING id
    ), revoked AS (
        UPDATE tessera.refresh_tokens SET revoked_at = clock_timestamp()
         WHERE session_id IN (SELECT id FROM ended) AND revoked_at IS NULL
    )
    SELECT count(*) INTO v_ended FROM ended;
    RETURN v_ended;
END $$;

CREATE FUNCTION tessera.announce_session_ended() RETURNS trigger
    LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('tessera_auth', json_build_object(
        'k', 'session', 'id', NEW.id, 't', extract(epoch FROM NEW.revoked_at)
    )::text);
    RETURN NULL;
END $$;

CREATE TRIGGER sessions_announce_ended
    AFTER UPDATE OF revoked_at ON tessera.sessions
    FOR EACH ROW
    WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
    EXECUTE FUNCTION tessera.announce_session_ended();

-- Functions are executable by PUBLIC unless revoked, and these two run as their owner: any role
-- able to connect could otherwise end every session of anyone (`forget_subject`) or make their
-- tokens stale. The host grants EXECUTE to its own roles, `bump_epoch` and `forget_subject`
-- separately, after running these migrations.
REVOKE ALL ON FUNCTION tessera.bump_epoch(text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION tessera.forget_subject(text) FROM PUBLIC;
REVOKE ALL ON FUNCTION tessera.lock_subject(text) FROM PUBLIC;
REVOKE ALL ON FUNCTION tessera.end_subject_sessions(text, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION tessera.announce_session_ended() FROM PUBLIC;
ALTER DEFAULT PRIVILEGES IN SCHEMA tessera REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC;
