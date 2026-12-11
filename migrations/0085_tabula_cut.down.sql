-- One-way: the dropped engine data cannot be brought back, and tabula's schema stays with its
-- own migrator. Only the empty ledger table returns, so 0073's down still applies.
CREATE TABLE IF NOT EXISTS privacy_erasure_ledger (
    subject_hmac TEXT PRIMARY KEY CHECK (subject_hmac ~ '^[0-9a-f]{64}$'),
    erased_at    TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS privacy_erasure_ledger_erased_at_idx ON privacy_erasure_ledger (erased_at);

DROP TABLE IF EXISTS privacy_restriction_carryover;
