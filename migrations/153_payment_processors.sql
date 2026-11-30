-- 153 — THREE PAYMENT PROCESSOR SLOTS + ONE ACTIVE PER WORKSPACE (kanban t_a1329c01)
--
-- Rollout of the CoreSwift pattern (t_4241f51d) into FunnelSwift. The owner is choosing a processor
-- (Stripe direct, NMI, or Electronic Payments / EPI) and may drop the old hosted-link vendor
-- entirely, so the choice becomes a SETTING: each workspace may hold all three slots, exactly one of
-- them is active for checkout, and switching is one request — never a deploy.
--
-- Storage follows the app's existing BYOK convention: the primary credential is
-- `provider_keys.api_key` and a provider's companion credentials live one-per-value in
-- `provider_keys.secrets`. Both are sealed at rest by `security::provider_key_crypto`
-- (`enc:v1:` + pgp_sym under PROVIDER_KEY_ENC_SECRET), so the column holds ciphertext only and a
-- read returns masks. `provider_keys_api_key_encrypted` (migration 050) already enforces the
-- primary column; the companions are sealed by code, not by a CHECK, because the map may hold a
-- value written before the seal existed.
--
-- Rules it enforces:
--   * `active_provider` is one of the three names or empty ("not chosen"), enforced by a CHECK;
--   * a webhook delivery is recorded once per (tenant, provider, replay key) — Stripe/EPI replay on
--     the event id, NMI on its signed nonce (its scheme signs a nonce, not a clock, so the replay
--     guard IS its staleness check);
--   * a workspace that already holds an active Stripe row in the legacy `payment_providers` table
--     keeps Stripe active, so today's behaviour is unchanged on deploy day.
--
-- Deliberately out of scope: prices, charging, subscriptions. This migration makes the processor a
-- setting and adds evidence storage for signed deliveries.
--
-- Idempotent on purpose: applied by the sqlx ledger or by hand, the state is the same.

ALTER TABLE provider_keys
    ADD COLUMN IF NOT EXISTS secrets jsonb NOT NULL DEFAULT '{}'::jsonb;

CREATE TABLE IF NOT EXISTS payment_processor_settings (
    tenant_id       uuid PRIMARY KEY REFERENCES tenants(id) ON DELETE CASCADE,
    active_provider varchar(16) NOT NULL DEFAULT '',
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT payment_processor_settings_active_valid
        CHECK (active_provider IN ('', 'stripe', 'nmi', 'epi'))
);

-- The evidence store for signed deliveries on the processor slots' own receivers. It is a SEPARATE
-- table from `payment_webhook_events` on purpose: that one carries the legacy plan-purchase Stripe
-- arm's own contract (`status` / `processed_at` / `http_status` / `error_message`, NOT NULL on
-- event_id and event_type) and its rows are read by the upgrade path. Mixing two purposes in one
-- row shape is how a status written by one receiver hides a delivery the other refused.
CREATE TABLE IF NOT EXISTS payment_processor_webhook_events (
    id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    provider           varchar(16) NOT NULL,
    event_id           text,
    event_type         text,
    signature_verified boolean NOT NULL DEFAULT false,
    -- The provider's own replay handle: Stripe/EPI event id, NMI's signed nonce.
    replay_key         text,
    payload            jsonb NOT NULL DEFAULT '{}'::jsonb,
    received_at        timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS payment_processor_webhook_events_replay_uniq
    ON payment_processor_webhook_events (tenant_id, provider, replay_key)
    WHERE replay_key IS NOT NULL;

CREATE INDEX IF NOT EXISTS payment_processor_webhook_events_recent
    ON payment_processor_webhook_events (tenant_id, provider, received_at DESC);

-- Keep today's behaviour: a workspace whose legacy Stripe row is active keeps Stripe as the chosen
-- processor, so a live installation never starts refusing a sale it accepted yesterday. On this
-- install `payment_providers` holds zero rows, so this seeds nothing — it exists for a restore.
INSERT INTO payment_processor_settings (tenant_id, active_provider)
SELECT DISTINCT tenant_id, 'stripe'
  FROM payment_providers
 WHERE provider_type = 'stripe' AND is_active = true
ON CONFLICT (tenant_id) DO NOTHING;
