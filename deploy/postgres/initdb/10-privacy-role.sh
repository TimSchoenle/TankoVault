#!/bin/sh
# Creates the `privacy` service's own login role, `tankovault_privacy`, which holds only the
# grants `tankovault_grant_privacy_role()` gives it (migration 0062). Run by the Postgres image on
# a fresh volume; on an existing one, run it by hand (docs/OPERATIONS.md, "The privacy service's
# database role"). Safe to run again: it creates the role once and resets its password.
set -eu

# Refused rather than defaulted: an empty or published password would be a login to subject data.
: "${TANKOVAULT_PRIVACY_DB_PASSWORD:?set it in deploy/local.env, see deploy/local.env.example}"

# The password is passed as a psql variable and quoted by `format('%L')`, never spliced into
# the script's text. `\gexec` runs the statement `format` built.
psql -v ON_ERROR_STOP=1 \
    --username "${POSTGRES_USER:-postgres}" \
    --dbname "${POSTGRES_DB:-postgres}" \
    -v privacy_password="$TANKOVAULT_PRIVACY_DB_PASSWORD" <<'SQL'
SELECT 'CREATE ROLE tankovault_privacy LOGIN'
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tankovault_privacy') \gexec
SELECT format('ALTER ROLE tankovault_privacy LOGIN PASSWORD %L', :'privacy_password') \gexec
-- Grants need the schema, which `migrate` creates afterwards and grants then; on a database
-- that is already migrated, grant now.
SELECT 'SELECT tankovault_grant_privacy_role()'
WHERE EXISTS (SELECT 1 FROM pg_proc WHERE proname = 'tankovault_grant_privacy_role') \gexec
SQL
