-- The tessera session tables, prefixed `tessera_` because SQLite has no schemas. Times are
-- microseconds since the Unix epoch, UTC: integers compare exactly, which text timestamps do only
-- while every writer formats them identically.

CREATE TABLE tessera_sessions (
    id                  BLOB PRIMARY KEY,
    -- The host's subject ref, compared byte for byte (SQLite's default BINARY collation).
    subject             TEXT NOT NULL CHECK (length(subject) BETWEEN 1 AND 128),
    -- The DPoP key thumbprint the session is bound to; NULL for a bearer session.
    jkt                 TEXT,
    device_browser      TEXT,
    device_os           TEXT,
    created_at          INTEGER NOT NULL,
    absolute_expires_at INTEGER NOT NULL,
    last_refreshed_at   INTEGER NOT NULL,
    revoked_at          INTEGER,
    -- When the end was written, by the database's clock. The change source follows this, not
    -- `revoked_at`, which is the caller's clock: a cursor kept on one clock and compared with
    -- the other can skip a change.
    revoked_stamp       INTEGER,
    revoked_reason      TEXT CHECK (revoked_reason IN (
        'logout', 'user_revoked', 'admin_revoked', 'password_changed', 'password_reset',
        'email_changed', 'reuse_detected', 'refused', 'erasure', 'dpop_key_mismatch'
    )),
    CHECK ((revoked_at IS NULL) = (revoked_reason IS NULL)),
    CHECK ((revoked_at IS NULL) = (revoked_stamp IS NULL))
) STRICT;

CREATE INDEX tessera_sessions_live_by_subject ON tessera_sessions (subject) WHERE revoked_at IS NULL;
-- The change source reads the sessions ended since a point in time.
CREATE INDEX tessera_sessions_by_revoked_stamp ON tessera_sessions (revoked_stamp) WHERE revoked_stamp IS NOT NULL;

CREATE TABLE tessera_refresh_tokens (
    id          BLOB PRIMARY KEY,
    session_id  BLOB NOT NULL REFERENCES tessera_sessions (id) ON DELETE CASCADE,
    token_hash  TEXT NOT NULL UNIQUE,
    expires_at  INTEGER NOT NULL,
    revoked_at  INTEGER,
    -- Set only by rotation: what separates a replayed rotated token (theft) from one revoked
    -- because its session ended (not theft).
    replaced_by BLOB
) STRICT;

CREATE INDEX tessera_refresh_tokens_live_by_session
    ON tessera_refresh_tokens (session_id) WHERE revoked_at IS NULL;

-- Subject epochs: a token minted below its subject's epoch is stale.
CREATE TABLE tessera_subject_epochs (
    subject   TEXT PRIMARY KEY CHECK (length(subject) BETWEEN 1 AND 128),
    epoch     INTEGER NOT NULL DEFAULT 1,
    bumped_at INTEGER NOT NULL
) STRICT;

CREATE INDEX tessera_subject_epochs_by_bumped_at ON tessera_subject_epochs (bumped_at);

-- The host's contract: insert a subject here, in the transaction that changes anything its
-- tokens' claims depend on, typically from the host's own triggers. Two plain statements rather
-- than an upsert, which SQLite does not run inside a trigger body in every version.
CREATE VIEW tessera_epoch_bumps (subject) AS SELECT subject FROM tessera_subject_epochs;

CREATE TRIGGER tessera_epoch_bumps_insert INSTEAD OF INSERT ON tessera_epoch_bumps
BEGIN
    INSERT OR IGNORE INTO tessera_subject_epochs (subject, epoch, bumped_at)
        VALUES (NEW.subject, 1, CAST(unixepoch('subsec') * 1000000 AS INTEGER));
    -- A forgotten subject's epoch stays at the maximum instead of overflowing.
    UPDATE tessera_subject_epochs
        SET epoch = CASE WHEN epoch = 9223372036854775807 THEN epoch ELSE epoch + 1 END,
            bumped_at = CAST(unixepoch('subsec') * 1000000 AS INTEGER)
        WHERE subject = NEW.subject;
END;

-- Every change the change source must announce, in the order the database wrote it. Writers
-- hold SQLite's single write lock from their first write to their commit, so `seq` order is
-- commit order and a poller's cursor is a number, not a time a clock could step back from.
-- Filled by triggers, so a host's own statements are announced too.
CREATE TABLE tessera_changes (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    subject    TEXT,
    session    BLOB,
    stamped_at INTEGER NOT NULL DEFAULT (CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
    CHECK ((subject IS NULL) <> (session IS NULL))
) STRICT;

CREATE INDEX tessera_changes_by_stamped_at ON tessera_changes (stamped_at);

-- A first lock inserts epoch 1, which announces nothing; a bump or a forget inserts higher.
CREATE TRIGGER tessera_subject_epochs_inserted AFTER INSERT ON tessera_subject_epochs
WHEN NEW.epoch > 1
BEGIN
    INSERT INTO tessera_changes (subject) VALUES (NEW.subject);
END;

CREATE TRIGGER tessera_subject_epochs_bumped AFTER UPDATE OF epoch ON tessera_subject_epochs
BEGIN
    INSERT INTO tessera_changes (subject) VALUES (NEW.subject);
END;

CREATE TRIGGER tessera_sessions_ended AFTER UPDATE OF revoked_at ON tessera_sessions
WHEN OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL
BEGIN
    INSERT INTO tessera_changes (session) VALUES (NEW.id);
END;

-- DPoP proofs claimed by state-changing requests.
CREATE TABLE tessera_dpop_jti (
    key        BLOB PRIMARY KEY,
    expires_at INTEGER NOT NULL
) STRICT;

CREATE INDEX tessera_dpop_jti_by_expiry ON tessera_dpop_jti (expires_at);
