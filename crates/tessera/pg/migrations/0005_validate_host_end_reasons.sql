-- Scans the rows 0004's check was added without. VALIDATE takes SHARE UPDATE EXCLUSIVE, which
-- leaves reads and writes running; it must stay a migration of its own to get that lock alone.
ALTER TABLE tessera.sessions VALIDATE CONSTRAINT sessions_revoked_reason_check;
