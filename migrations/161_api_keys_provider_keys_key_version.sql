-- 161_api_keys_provider_keys_key_version.sql
--
-- Stage A4 (audit 2026-12-07): a version stamp on every key-bearing table, so a future rotation
-- can bump it and every reader can tell an old credential from a new one. This migration only
-- makes the column exist and be populated (DEFAULT 1); it implements no rotation
--
-- The no-semicolon rule applies to every comment above

ALTER TABLE api_keys ADD COLUMN IF NOT EXISTS key_version integer NOT NULL DEFAULT 1;

ALTER TABLE provider_keys ADD COLUMN IF NOT EXISTS key_version integer NOT NULL DEFAULT 1;
