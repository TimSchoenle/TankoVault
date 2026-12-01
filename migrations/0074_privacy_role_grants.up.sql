-- The privacy service's own role, `tankovault_privacy`: what it may touch, and nothing else.
--
-- The role is created outside migrations (deploy/postgres/initdb, or by the operator), because its
-- password must not live in the schema history. This function grants it the exact set
-- `tankovault_db::repo::privacy::sections::role_grants()` derives from the section registry, and
-- `services/privacy/tests/role.rs` fails when the two differ. It revokes everything first, so a
-- grant a later version drops is really gone. `bootstrap migrate` calls it again after the
-- engine's migrations, which run after this one and create the `dsr` tables.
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

  -- Read by a section, kept after erasure with the reference nulled by the foreign key.
  GRANT SELECT ON audit_log, gdpr_requests TO tankovault_privacy;
  -- Joined by the source-preference and early-access sections.
  GRANT SELECT ON providers TO tankovault_privacy;
  -- The profile section's scrub; the finalize locks the row and deletes the account.
  GRANT SELECT, UPDATE, DELETE ON users TO tankovault_privacy;
  -- The finalize closes the subject's open requests.
  GRANT UPDATE ON gdpr_requests TO tankovault_privacy;
  -- The finalize records the erasure; the reconciler sweeps expired entries.
  GRANT SELECT, INSERT, DELETE ON privacy_erasure_ledger TO tankovault_privacy;
  GRANT INSERT ON audit_log, notifications TO tankovault_privacy;
  -- Triggers fired by the erase batches run with the caller's rights: deleting watchlist and
  -- progress rows marks the taste profile stale and refreshes the unread projection, which
  -- reads the reader's sources and chapters.
  GRANT UPDATE ON user_taste_profile TO tankovault_privacy;
  GRANT INSERT, UPDATE ON watchlist_unread TO tankovault_privacy;
  GRANT SELECT ON series_sources, chapters TO tankovault_privacy;

  -- The engine's schema is the privacy service's own.
  IF EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'dsr') THEN
    GRANT USAGE ON SCHEMA dsr TO tankovault_privacy;
    GRANT ALL ON ALL TABLES IN SCHEMA dsr TO tankovault_privacy;
    GRANT ALL ON ALL SEQUENCES IN SCHEMA dsr TO tankovault_privacy;
  END IF;
  RETURN true;
END
$fn$;

SELECT tankovault_grant_privacy_role();
