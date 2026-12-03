-- The deleted unbound sessions do not come back; their readers sign in again.
ALTER TABLE tessera.sessions DROP CONSTRAINT tankovault_sessions_bound_to_a_key;
