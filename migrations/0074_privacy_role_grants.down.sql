-- Leaves the role and its grants in place: dropping the function does not revoke them, and the
-- role itself was never created by a migration.
DROP FUNCTION IF EXISTS tankovault_grant_privacy_role();
