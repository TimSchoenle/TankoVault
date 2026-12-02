-- The copied sessions stay: `public.refresh_tokens` still holds the originals, and deleting
-- sessions a newer release may have rotated since would sign their readers out.
SELECT 1;
