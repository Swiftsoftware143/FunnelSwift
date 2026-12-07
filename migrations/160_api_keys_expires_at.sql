-- 160_api_keys_expires_at.sql
--
-- Stage A3 (audit 2026-12-07): API keys had no expiry, so a revealed credential lived until a
-- human revoked it. `expires_at` gives a key a shelf life. NULL means NEVER EXPIRES, which is
-- exactly what every existing row means, so this is additive and backfills nothing
--
-- The no-semicolon rule applies to every comment above

ALTER TABLE api_keys ADD COLUMN IF NOT EXISTS expires_at timestamptz;
