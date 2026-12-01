-- Postgres has no `ALTER TYPE ... DROP VALUE`. Removing the label means rebuilding the enum and
-- the `users.status` column, which would break any account still being erased. Let those
-- erasures finish first; this file leaves the label in place rather than destroy data.
SELECT 1;
