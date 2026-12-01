-- One row per erased account, so an erasure can be applied again after a backup restore brings
-- the account back. Holds a keyed digest of the user id, never the id: the table must not
-- identify the person whose erasure it records. The blob-store copy of this ledger is the one
-- that survives a restore; this table is its source and is reconciled into it.
CREATE TABLE privacy_erasure_ledger (
    subject_hmac TEXT PRIMARY KEY CHECK (subject_hmac ~ '^[0-9a-f]{64}$'),
    erased_at    TIMESTAMPTZ NOT NULL
);

CREATE INDEX privacy_erasure_ledger_erased_at_idx ON privacy_erasure_ledger (erased_at);
