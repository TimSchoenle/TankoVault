-- Set when a confirmed address is replaced. `email_verified_at` is cleared then, and on its own
-- would make an established account look like a sign-up nobody ever confirmed, which registration
-- deletes to free the username.
ALTER TABLE users ADD COLUMN email_previously_verified_at timestamptz;

-- A trigger, so a replica still running the previous release cannot clear one without the other.
CREATE FUNCTION users_keep_previous_verification() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.email_previously_verified_at :=
    COALESCE(OLD.email_previously_verified_at, OLD.email_verified_at);
  RETURN NEW;
END
$$;

CREATE TRIGGER users_keep_previous_verification
  BEFORE UPDATE OF email_verified_at ON users
  FOR EACH ROW
  WHEN (OLD.email_verified_at IS NOT NULL AND NEW.email_verified_at IS NULL)
  EXECUTE FUNCTION users_keep_previous_verification();

-- Accounts already between addresses: a sign-up awaiting its first confirmation has none of these.
UPDATE users u SET email_previously_verified_at = now()
WHERE u.email_verified_at IS NULL
  AND (u.last_login_at IS NOT NULL
       OR EXISTS (SELECT 1 FROM refresh_tokens r WHERE r.user_id = u.id)
       OR EXISTS (SELECT 1 FROM email_verification_tokens t
                  WHERE t.user_id = u.id AND t.used_at IS NOT NULL));
