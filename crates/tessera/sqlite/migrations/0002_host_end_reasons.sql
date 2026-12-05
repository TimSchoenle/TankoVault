-- no-transaction
-- A session's end reason is tessera's own or one the host names, so the column checks the
-- format both share instead of a fixed list. SQLite cannot alter a CHECK, so the table is rebuilt.
--
-- Foreign keys are off for the rebuild: with them on, dropping the old table cascades into
-- `tessera_refresh_tokens` and the rename rewrites that table's reference. `PRAGMA foreign_keys`
-- is a no-op inside a transaction, hence `no-transaction` and the explicit one below. The legacy
-- rename leaves a host's own triggers on other tables and views that name `tessera_sessions`
-- alone; the modern one refuses to rename while the old table is gone and they point nowhere.
--
-- Dropping the table drops every trigger and index *on* it, and this file can only recreate
-- tessera's own. So it refuses to run while a host's is there: drop it before the upgrade and
-- recreate it after. If anything fails, `tessera_sqlite::migrate` closes the connection, which
-- rolls the transaction back and discards the two pragmas instead of pooling them.
PRAGMA foreign_keys = OFF;
PRAGMA legacy_alter_table = ON;

BEGIN IMMEDIATE;

CREATE TEMP TABLE tessera_rebuild_guard (
    foreign_objects INTEGER NOT NULL
        CONSTRAINT a_host_trigger_or_index_on_tessera_sessions_must_be_dropped_before_this_upgrade
        CHECK (foreign_objects = 0)
);
INSERT INTO tessera_rebuild_guard
SELECT count(*) FROM sqlite_master
WHERE tbl_name = 'tessera_sessions'
    AND type IN ('trigger', 'index')
    AND name NOT IN (
        'tessera_sessions_ended',
        'tessera_sessions_live_by_subject',
        'tessera_sessions_by_revoked_stamp'
    )
    AND name NOT LIKE 'sqlite_autoindex_%';
DROP TABLE tessera_rebuild_guard;

DROP TABLE IF EXISTS tessera_sessions_rebuilt;

CREATE TABLE tessera_sessions_rebuilt (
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
    -- `^[a-z][a-z0-9_]{0,63}$`, which `EndReason` and `HostReason` enforce in Rust as well.
    -- `length` and `GLOB` stop at a NUL byte, so the byte length must match the character length.
    revoked_reason      TEXT CHECK (
        length(revoked_reason) BETWEEN 1 AND 64
        AND length(CAST(revoked_reason AS BLOB)) = length(revoked_reason)
        AND revoked_reason GLOB '[a-z]*'
        AND revoked_reason NOT GLOB '*[^a-z0-9_]*'
    ),
    CHECK ((revoked_at IS NULL) = (revoked_reason IS NULL)),
    CHECK ((revoked_at IS NULL) = (revoked_stamp IS NULL))
) STRICT;

INSERT INTO tessera_sessions_rebuilt (
    id, subject, jkt, device_browser, device_os, created_at, absolute_expires_at,
    last_refreshed_at, revoked_at, revoked_stamp, revoked_reason
)
SELECT
    id, subject, jkt, device_browser, device_os, created_at, absolute_expires_at,
    last_refreshed_at, revoked_at, revoked_stamp, revoked_reason
FROM tessera_sessions;

DROP TABLE tessera_sessions;

ALTER TABLE tessera_sessions_rebuilt RENAME TO tessera_sessions;

CREATE INDEX tessera_sessions_live_by_subject ON tessera_sessions (subject) WHERE revoked_at IS NULL;
-- The change source reads the sessions ended since a point in time.
CREATE INDEX tessera_sessions_by_revoked_stamp ON tessera_sessions (revoked_stamp) WHERE revoked_stamp IS NOT NULL;

CREATE TRIGGER tessera_sessions_ended AFTER UPDATE OF revoked_at ON tessera_sessions
WHEN OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL
BEGIN
    INSERT INTO tessera_changes (session) VALUES (NEW.id);
END;

COMMIT;

PRAGMA legacy_alter_table = OFF;
PRAGMA foreign_keys = ON;
