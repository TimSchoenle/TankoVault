-- A session's end reason is tessera's own or one the host names, so the column checks the format
-- both share instead of a fixed list. `EndReason` and `HostReason` enforce the same in Rust.
ALTER TABLE tessera.sessions
    DROP CONSTRAINT sessions_revoked_reason_check,
    ADD CONSTRAINT sessions_revoked_reason_check
        CHECK (revoked_reason ~ '^[a-z][a-z0-9_]{0,63}$');
