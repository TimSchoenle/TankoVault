-- Tokens carry their authorization claims (permissions, account status, second factor, adult
-- visibility, display name), so every change to one of those must make the subject's outstanding
-- tokens stale. These triggers call `tessera.bump_epoch` in the transaction making the change,
-- whoever makes it: the API, the privacy service's erase batches, or an operator's SQL. The
-- subject ref is `users.id::text`, the spelling `UserId::to_ref` must match byte for byte.
--
-- The `tessera` schema is migrated before this one (`bootstrap migrate`, the test harness).

CREATE FUNCTION tankovault_bump_epoch_account() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  PERFORM tessera.bump_epoch(NEW.id::text, 'account_changed');
  RETURN NULL;
END $$;

-- Not `last_login_at`, `email_verified_at`, `password_hash` or `notification_prefs`: no claim
-- reads them, and bumping on every sign-in would make every other session refresh.
CREATE TRIGGER users_bump_epoch
  AFTER UPDATE ON users
  FOR EACH ROW
  WHEN (OLD.status IS DISTINCT FROM NEW.status
     OR OLD.adult_opt_in IS DISTINCT FROM NEW.adult_opt_in
     OR OLD.age_attested_at IS DISTINCT FROM NEW.age_attested_at
     OR OLD.username IS DISTINCT FROM NEW.username)
  EXECUTE FUNCTION tankovault_bump_epoch_account();

CREATE FUNCTION tankovault_forget_account() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  PERFORM tessera.forget_subject(OLD.id::text);
  RETURN NULL;
END $$;

CREATE TRIGGER users_forget_sessions
  AFTER DELETE ON users
  FOR EACH ROW
  EXECUTE FUNCTION tankovault_forget_account();

-- Statement-level over the transition tables: one bump per user per statement, so the privacy
-- service's batch deletes and a permission replace stay one call per account.
CREATE FUNCTION tankovault_bump_epoch_inserted() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  affected uuid;
BEGIN
  FOR affected IN SELECT DISTINCT user_id FROM inserted LOOP
    PERFORM tessera.bump_epoch(affected::text, TG_ARGV[0]);
  END LOOP;
  RETURN NULL;
END $$;

CREATE FUNCTION tankovault_bump_epoch_deleted() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  affected uuid;
BEGIN
  FOR affected IN SELECT DISTINCT user_id FROM deleted LOOP
    PERFORM tessera.bump_epoch(affected::text, TG_ARGV[0]);
  END LOOP;
  RETURN NULL;
END $$;

CREATE TRIGGER user_permissions_granted
  AFTER INSERT ON user_permissions
  REFERENCING NEW TABLE AS inserted
  FOR EACH STATEMENT
  EXECUTE FUNCTION tankovault_bump_epoch_inserted('permissions_changed');

CREATE TRIGGER user_permissions_revoked
  AFTER DELETE ON user_permissions
  REFERENCING OLD TABLE AS deleted
  FOR EACH STATEMENT
  EXECUTE FUNCTION tankovault_bump_epoch_deleted('permissions_changed');

CREATE FUNCTION tankovault_bump_epoch_factor() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    PERFORM tessera.bump_epoch(OLD.user_id::text, 'factor_changed');
  ELSE
    PERFORM tessera.bump_epoch(NEW.user_id::text, 'factor_changed');
  END IF;
  RETURN NULL;
END $$;

-- An authenticator app counts once confirmed; an unconfirmed enrolment is no factor, and the
-- replay guard's `last_step` updates change nothing a claim reads.
CREATE TRIGGER user_totp_confirmed
  AFTER UPDATE OF confirmed_at ON user_totp
  FOR EACH ROW
  WHEN (OLD.confirmed_at IS DISTINCT FROM NEW.confirmed_at)
  EXECUTE FUNCTION tankovault_bump_epoch_factor();

CREATE TRIGGER user_totp_removed
  AFTER DELETE ON user_totp
  FOR EACH ROW
  WHEN (OLD.confirmed_at IS NOT NULL)
  EXECUTE FUNCTION tankovault_bump_epoch_factor();

-- Security keys only: a passkey signs in but is not a second factor, and label or last-used
-- updates change nothing a claim reads.
CREATE TRIGGER user_security_key_added
  AFTER INSERT ON user_webauthn_credentials
  FOR EACH ROW
  WHEN (NEW.purpose = 'security_key')
  EXECUTE FUNCTION tankovault_bump_epoch_factor();

CREATE TRIGGER user_security_key_removed
  AFTER DELETE ON user_webauthn_credentials
  FOR EACH ROW
  WHEN (OLD.purpose = 'security_key')
  EXECUTE FUNCTION tankovault_bump_epoch_factor();

CREATE TRIGGER user_security_key_repurposed
  AFTER UPDATE OF purpose ON user_webauthn_credentials
  FOR EACH ROW
  WHEN (OLD.purpose IS DISTINCT FROM NEW.purpose)
  EXECUTE FUNCTION tankovault_bump_epoch_factor();

-- The privacy service fires these triggers from its erase batches and its finalize.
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
