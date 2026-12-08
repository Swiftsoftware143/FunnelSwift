-- 165 — AFFILIATE PAYOUTS VIA STRIPE CONNECT (kanban t_bf3ee1c2, David 2026-12-07)
--
-- David's instruction: keep the account that COLLECTS plan payments separate from the account that
-- PAYS affiliates, and automate the payout side with Stripe Connect.
--
-- WHY CONNECT: a merchant account cannot pay people. Connect is the payout rail — each affiliate
-- onboards once (identity + tax), the balance sits on the platform, and a transfer moves money to
-- their own account with the transfer id stored. It also produces the year-end forms that manual
-- payouts leave on the operator.
--
-- WHAT THIS MIGRATION ADDS
--   1. `provider_keys.kind` — a credential now SAYS what money it can move. `collection` (a processor
--      that takes money from customers), `payout` (a rail that sends money to affiliates),
--      `integration` (everything else). Two CHECKs make the separation structural, not a convention:
--        * a payout credential can never be one of the collection processors;
--        * the Connect provider can only ever be stored as a payout credential.
--      The collection credential (`provider='stripe'|'nmi'|'epi'`) is therefore unusable for paying,
--      and the payout credential (`provider='stripe_connect'`) is unusable for charging, by schema.
--   2. `available_providers.stripe_connect` — the catalogue row the Integration Center renders, so the
--      platform key is entered through the app's own sealed-credential path, never a chat or a file.
--   3. `affiliate_connect_accounts` — one row per affiliate: the connected account id and the state
--      Stripe reports (pending / active / restricted, what is still due, why it is blocked).
--   4. `affiliate_payouts` gains the fields a real transfer needs: provider, period, transfer_id,
--      external_ref, currency, last_error, the connected account it was sent to, and a reversal ref.
--      The ledger stays the source of truth; a row is APPENDED and ADVANCED, never rewritten.
--   5. A partial unique index makes a retry in the same period a NO-OP at the database level, so a
--      double-pressed run can never pay an affiliate twice. A failed or reversed row does not occupy
--      the period: it can be legitimately retried.
--
-- Deliberately out of scope: charging, card data, the collection processor, and any automatic payout
-- BEFORE the operator flips the switch (the setting ships OFF).
--
-- Idempotent on purpose: applied by the sqlx ledger or by hand, the state is the same.

-- ── 1. provider_keys.kind ───────────────────────────────────────────────────────────────────────
ALTER TABLE provider_keys
    ADD COLUMN IF NOT EXISTS kind varchar(16) NOT NULL DEFAULT 'integration';

-- Rows written before this column existed: the payment-processor slots are COLLECTION credentials.
UPDATE provider_keys
   SET kind = 'collection'
 WHERE provider IN ('stripe', 'nmi', 'epi')
   AND kind = 'integration';

ALTER TABLE provider_keys DROP CONSTRAINT IF EXISTS provider_keys_kind_valid;
ALTER TABLE provider_keys
    ADD CONSTRAINT provider_keys_kind_valid
    CHECK (kind IN ('integration', 'collection', 'payout'));

-- The separation David asked for, enforced by the schema:
--   * a PAYOUT credential is never one of the collection processors;
--   * the Connect provider is never stored as anything but a payout credential.
ALTER TABLE provider_keys DROP CONSTRAINT IF EXISTS provider_keys_payout_never_collection;
ALTER TABLE provider_keys
    ADD CONSTRAINT provider_keys_payout_never_collection
    CHECK (NOT (kind = 'payout' AND provider IN ('stripe', 'nmi', 'epi')));

ALTER TABLE provider_keys DROP CONSTRAINT IF EXISTS provider_keys_connect_is_payout;
ALTER TABLE provider_keys
    ADD CONSTRAINT provider_keys_connect_is_payout
    CHECK (provider <> 'stripe_connect' OR kind = 'payout');

-- ── 2. the catalogue row the Integration Center renders ────────────────────────────────────────
INSERT INTO available_providers (key, name, description, requires_base_url, requires_metadata, icon, coming_soon, credential_note)
VALUES (
    'stripe_connect',
    'Stripe Connect (affiliate payouts)',
    'Your platform''s Connect secret key. FunnelSwift uses it ONLY to create affiliate payout accounts and send transfers — it can never charge a card, and your collection processor key can never pay anyone. Enter it once here; it is sealed at rest and read back masked.',
    false,
    '[]'::jsonb,
    'stripe',
    false,
    NULL
)
ON CONFLICT (key) DO UPDATE
   SET name        = EXCLUDED.name,
       description = EXCLUDED.description,
       coming_soon = false,
       credential_note = NULL;

-- ── 3. one connected account per affiliate ─────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS affiliate_connect_accounts (
    id                          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid REFERENCES tenants(id) ON DELETE CASCADE,
    affiliate_user_id           uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider                    varchar(32) NOT NULL DEFAULT 'stripe_connect',
    connected_account_id        text NOT NULL,
    -- pending = created, onboarding not finished; active = Stripe says payouts_enabled;
    -- restricted = Stripe is holding money (something is still due, or it disabled payouts).
    onboarding_status           varchar(16) NOT NULL DEFAULT 'pending',
    payouts_enabled             boolean NOT NULL DEFAULT false,
    details_submitted           boolean NOT NULL DEFAULT false,
    requirements_due            jsonb NOT NULL DEFAULT '[]'::jsonb,
    requirements_disabled_reason text,
    last_synced_at              timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT affiliate_connect_accounts_status_valid
        CHECK (onboarding_status IN ('pending', 'active', 'restricted'))
);

CREATE UNIQUE INDEX IF NOT EXISTS affiliate_connect_accounts_user_uniq
    ON affiliate_connect_accounts (provider, affiliate_user_id);

CREATE UNIQUE INDEX IF NOT EXISTS affiliate_connect_accounts_account_uniq
    ON affiliate_connect_accounts (provider, connected_account_id);

-- ── 4. the ledger gains what a real transfer needs ─────────────────────────────────────────────
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS provider              varchar(32);
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS period                varchar(7);
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS transfer_id           text;
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS external_ref          text;
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS reversal_ref          text;
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS currency              varchar(3) NOT NULL DEFAULT 'usd';
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS last_error            text;
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS connected_account_id  text;
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS created_at            timestamptz NOT NULL DEFAULT now();
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS updated_at            timestamptz NOT NULL DEFAULT now();

-- Legacy rows are manual / pending / paid; the Connect rail adds four states.
ALTER TABLE affiliate_payouts DROP CONSTRAINT IF EXISTS affiliate_payouts_status_valid;
ALTER TABLE affiliate_payouts
    ADD CONSTRAINT affiliate_payouts_status_valid
    CHECK (status IN ('pending', 'queued', 'paid', 'failed', 'reversed'));

-- ── 5. a retry in the same period is a NO-OP ───────────────────────────────────────────────────
-- Occupied by a row that is queued or paid. A `failed` row leaves the period free (retry is the
-- point); a `reversed` row frees it too, because the money came back and is owed again.
CREATE UNIQUE INDEX IF NOT EXISTS affiliate_payouts_connect_period_uniq
    ON affiliate_payouts (affiliate_user_id, period)
    WHERE provider = 'stripe_connect' AND status IN ('queued', 'paid');

CREATE INDEX IF NOT EXISTS idx_affiliate_payouts_provider_period
    ON affiliate_payouts (provider, period, status);
