DROP TRIGGER IF EXISTS users_keep_previous_verification ON users;
DROP FUNCTION IF EXISTS users_keep_previous_verification();
ALTER TABLE users DROP COLUMN IF EXISTS email_previously_verified_at;
