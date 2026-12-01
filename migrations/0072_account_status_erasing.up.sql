-- An account an erasure has frozen: it may not sign in or act, and the erasure job is removing
-- its data. Never returns to `active`; the account row goes when the job finalises.
--
-- Alone in its file: Postgres refuses a new enum label used in the transaction that added it,
-- and sqlx runs each migration file inside one, so nothing here may use the value.
ALTER TYPE account_status ADD VALUE IF NOT EXISTS 'erasing';
