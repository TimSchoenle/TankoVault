-- The clean cut from the in-tree engine to tabula: its `dsr` schema and the host's erasure ledger
-- are dropped with everything in them, and nothing is carried over. tabula's migrator creates the
-- `tabula` schema after this one, and its own erasure ledger replaces this table. The engine's
-- blob store objects under `jobs/` and `ledger/` are deleted by the operator (docs/OPERATIONS.md).
-- An account mid-erasure is frozen until its job finalises; dropping the job would leave it frozen
-- for good with nothing to finish it, so the cut waits until no erasure is outstanding.
DO $guard$
BEGIN
  IF EXISTS (SELECT 1 FROM users WHERE status = 'erasing') THEN
    RAISE EXCEPTION 'accounts are mid-erasure: drain the privacy worker before the tabula cut-over'
      USING HINT = 'docs/OPERATIONS.md, "Cutting over to tabula"';
  END IF;
END
$guard$;

-- The restrictions and objections in force cross the cut here, not through a file an operator
-- must remember to write first. Until `xtask privacy import-restrictions` records a row in tabula
-- and deletes it, every processing site treats it as in force (Art. 18/21), so a forgotten import
-- fails closed.
CREATE TABLE privacy_restriction_carryover (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    subject_ref TEXT NOT NULL,
    purpose     TEXT NOT NULL,
    basis       TEXT NOT NULL,
    since       TIMESTAMPTZ NOT NULL,
    lift_due_at TIMESTAMPTZ,
    lift_note   TEXT,
    external_ref TEXT
);
CREATE INDEX privacy_restriction_carryover_subject_idx
    ON privacy_restriction_carryover (subject_ref, purpose);

DO $copy$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'dsr') THEN
    EXECUTE 'INSERT INTO privacy_restriction_carryover
               (subject_ref, purpose, basis, since, lift_due_at, lift_note, external_ref)
             SELECT subject_ref, purpose, basis, since, lift_due_at, lift_note, external_ref
             FROM dsr.processing_restrictions WHERE lifted_at IS NULL ORDER BY since, id';
  END IF;
END
$copy$;

DROP SCHEMA IF EXISTS dsr CASCADE;
DROP TABLE IF EXISTS privacy_erasure_ledger;

-- The engine's schema is now `tabula`, and the ledger lives there.
CREATE OR REPLACE FUNCTION tankovault_grant_privacy_role() RETURNS boolean
LANGUAGE plpgsql AS $fn$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tankovault_privacy') THEN
    RETURN false;
  END IF;

  REVOKE ALL ON ALL TABLES IN SCHEMA public FROM tankovault_privacy;
  REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM tankovault_privacy;

  -- Read and erased by a section: the export reads them, the erase batches delete from them.
  GRANT SELECT, DELETE ON
    auth_throttle,
    email_verification_tokens,
    external_accounts,
    mfa_challenges,
    notification_dedup,
    notifications,
    oauth_link_states,
    password_reset_tokens,
    read_progress,
    recommendation_feedback,
    refresh_tokens,
    series_sync_overrides,
    step_up_grants,
    sync_conflicts,
    sync_decisions,
    sync_history,
    sync_remote_entries,
    user_permissions,
    user_provider_early_access,
    user_provider_priority,
    user_recommendations,
    user_recovery_codes,
    user_series_affinity,
    user_taste_profile,
    user_totp,
    user_webauthn_credentials,
    watchlist_entries,
    watchlist_import_pending,
    watchlist_unread,
    webauthn_ceremonies
  TO tankovault_privacy;

  -- Restrictions not yet imported into tabula: an erasure deletes the subject's rows.
  GRANT SELECT, DELETE ON privacy_restriction_carryover TO tankovault_privacy;
  -- Read by a section, kept after erasure with the reference nulled by the foreign key.
  GRANT SELECT ON audit_log, gdpr_requests TO tankovault_privacy;
  -- Joined by the source-preference and early-access sections.
  GRANT SELECT ON providers TO tankovault_privacy;
  -- The profile section's scrub; the finalize locks the row and deletes the account.
  GRANT SELECT, UPDATE, DELETE ON users TO tankovault_privacy;
  -- The finalize closes the subject's open requests.
  GRANT UPDATE ON gdpr_requests TO tankovault_privacy;
  GRANT INSERT ON audit_log, notifications TO tankovault_privacy;
  -- Triggers fired by the erase batches run with the caller's rights: deleting watchlist and
  -- progress rows marks the taste profile stale and refreshes the unread projection, which
  -- reads the reader's sources and chapters.
  GRANT UPDATE ON user_taste_profile TO tankovault_privacy;
  GRANT INSERT, UPDATE ON watchlist_unread TO tankovault_privacy;
  GRANT SELECT ON series_sources, chapters TO tankovault_privacy;

  -- The engine's schema is the privacy service's own.
  IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'tabula') THEN
    GRANT USAGE ON SCHEMA tabula TO tankovault_privacy;
    GRANT ALL ON ALL TABLES IN SCHEMA tabula TO tankovault_privacy;
    GRANT ALL ON ALL SEQUENCES IN SCHEMA tabula TO tankovault_privacy;
  END IF;
  -- The session system's functions: the erasure freeze ends the subject's sessions, the erase
  -- batches delete grants and factors, the finalize deletes the account, and the triggers those
  -- fire call them.
  IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'tessera') THEN
    GRANT USAGE ON SCHEMA tessera TO tankovault_privacy;
    GRANT EXECUTE ON FUNCTION tessera.bump_epoch(text, text) TO tankovault_privacy;
    GRANT EXECUTE ON FUNCTION tessera.forget_subject(text) TO tankovault_privacy;
    GRANT EXECUTE ON FUNCTION tessera.end_subject_sessions(text, text) TO tankovault_privacy;
    GRANT EXECUTE ON FUNCTION tessera.lock_subject(text) TO tankovault_privacy;
    -- The sign-in sessions section exports them.
    GRANT SELECT ON tessera.sessions, tessera.refresh_tokens TO tankovault_privacy;
  END IF;
  RETURN true;
END
$fn$;

SELECT tankovault_grant_privacy_role();
