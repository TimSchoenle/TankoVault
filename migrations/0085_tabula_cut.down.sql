-- Refuses while carried-over restrictions wait for the import: the dsr rows they came from are
-- gone, so dropping the table would end restrictions still in force.
DO $$
BEGIN
    IF to_regclass('public.privacy_restriction_carryover') IS NOT NULL
       AND EXISTS (SELECT 1 FROM privacy_restriction_carryover) THEN
        RAISE EXCEPTION 'privacy_restriction_carryover still holds restrictions: run `xtask privacy import-restrictions` before reverting 0085';
    END IF;
END
$$;

-- One-way: the dropped engine data cannot be brought back, and tabula's schema stays with its
-- own migrator. Only the empty ledger table returns, so 0073's down still applies.
CREATE TABLE IF NOT EXISTS privacy_erasure_ledger (
    subject_hmac TEXT PRIMARY KEY CHECK (subject_hmac ~ '^[0-9a-f]{64}$'),
    erased_at    TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS privacy_erasure_ledger_erased_at_idx ON privacy_erasure_ledger (erased_at);

DROP TABLE IF EXISTS privacy_restriction_carryover;
