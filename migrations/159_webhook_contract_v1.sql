-- 159_webhook_contract_v1.sql
--
-- Fleet outbound integration contract v1 for the CUSTOMER-facing webhook (kanban t_42b44773).
-- The customer webhook is the only outbound integration a paying customer builds against us, and
-- it was the highest revenue-facing non-conformance: the wrong signature header, a body shape no
-- other app sends, three retries in about three minutes, and a signing secret in the clear.
--
-- This migration carries the three durable state changes the contract needs:
--   * `event_id` on every delivery row, the idempotency key of ONE business event. It is minted
--     when the row is enqueued and the stored body carries it, so every retry re-sends the same
--     id instead of inventing a new event.
--   * `last_error` per attempt, the sentence the console shows for a failed event.
--   * the signing secret is stored app-encrypted (`enc:v1:` through the app's ONE credential
--     choke point, src/security/provider_key_crypto.rs) and `secret_key_version` records which
--     key generation sealed it. The CHECK below is the regression guard: a future writer that
--     forgets to encrypt FAILS CLOSED at the database instead of silently storing a plaintext
--     secret. It is NOT VALID first and then VALIDATED because the live table holds zero
--     secrets (measured 2026-12-07), and the binary seals any legacy plaintext row BEFORE it
--     runs migrations (src/webhooks.rs::seal_legacy_secrets), so the validation cannot abort a
--     boot on a row this release did not expect.
--
-- Retry ladder (5 attempts, every send from the sweeper and never the request path):
--   1m -> 5m -> 30m -> 2h -> 6h. `max_attempts` becomes 5 for new rows.
--
-- The no-semicolon rule applies to every comment above: the migration runner and the deploy
-- staging path split files on the statement separator, so a comment must never contain one.

ALTER TABLE webhook_delivery_log ADD COLUMN IF NOT EXISTS event_id UUID;

ALTER TABLE webhook_delivery_log ADD COLUMN IF NOT EXISTS last_error TEXT;

-- Rows written before this release are one row per delivery and already delivered exactly one
-- event, so their own id is the honest event id for them.
UPDATE webhook_delivery_log SET event_id = id WHERE event_id IS NULL;

ALTER TABLE webhook_delivery_log ALTER COLUMN event_id SET NOT NULL;

ALTER TABLE webhook_delivery_log ALTER COLUMN max_attempts SET DEFAULT 5;

CREATE INDEX IF NOT EXISTS idx_webhook_delivery_log_event_id ON webhook_delivery_log(event_id);

ALTER TABLE webhooks ADD COLUMN IF NOT EXISTS secret_key_version INTEGER;

ALTER TABLE webhooks DROP CONSTRAINT IF EXISTS webhooks_secret_encrypted;

ALTER TABLE webhooks ADD CONSTRAINT webhooks_secret_encrypted CHECK (secret IS NULL OR secret = '' OR secret LIKE 'enc:v1:%') NOT VALID;

ALTER TABLE webhooks VALIDATE CONSTRAINT webhooks_secret_encrypted;
