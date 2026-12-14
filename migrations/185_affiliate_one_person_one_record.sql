-- 185 — affiliate attribution: ONE PERSON, ONE RECORD, ONE AFFILIATE PER SOFTWARE.
-- (David, 2026-12-14, bus 5600; split from Prime's t_0e8b7248 — FunnelSwift is Builds' half.)
--
-- The five rules, restated as this schema enforces them:
--   1. ONE PERSON, ONE RECORD   — one email = one lead (the affiliate-referred person).
--   2. CREDIT PER PRODUCT       — attribution lives on the (person, product) PAIR; first touch wins
--                                 per (person, product); an affiliate for app A takes no credit for B.
--   3. NO DUPLICATE AFFILIATES  — one email = one affiliate: one row, one code.
--   4. Attribution is stored on (person, product); the money event carries THAT product's affiliate.
--   5. Same refusal wording across apps (the money event's `already_attributed` status).
--
-- MEASURED BEFORE THIS FILE (live DB): affiliates 0 rows; leads 12 rows, 12 distinct emails, none with
-- source='affiliate'. Every index below is therefore creatable without backfilling a collision.

-- ── 1. Attribution lives on the (person, product) pair. First touch wins per (person, product). ──
-- The unique (lead_id, product_id) is the guarantee: a second affiliate's write for the same pair
-- is a no-op, so "a later affiliate never overwrites the first on the same product" and "an
-- affiliate for app A takes no credit for app B" are both structural, not gated. Rule 1 falls out of
-- the same table: the person is the lead, and a second product signup for the same email resolves to
-- the SAME lead (the money events already key leads by email), so one person holds one row per
-- product here — never a second person row.
CREATE TABLE IF NOT EXISTS affiliate_attributions (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    lead_id        uuid NOT NULL REFERENCES leads(id) ON DELETE CASCADE,
    product_id     uuid NOT NULL REFERENCES affiliate_products(id) ON DELETE CASCADE,
    affiliate_id   varchar(50) NOT NULL REFERENCES affiliates(id) ON DELETE CASCADE,
    first_touch_at timestamptz NOT NULL DEFAULT now(),
    created_at     timestamptz NOT NULL DEFAULT now(),
    -- RLS scope: the lead's own workspace, exactly like affiliate_commissions (migration 170 §1b).
    tenant_id      uuid NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_affiliate_attribution_person_product
    ON affiliate_attributions (lead_id, product_id);
CREATE INDEX IF NOT EXISTS idx_affiliate_attributions_tenant
    ON affiliate_attributions (tenant_id);
CREATE INDEX IF NOT EXISTS idx_affiliate_attributions_affiliate
    ON affiliate_attributions (affiliate_id);

ALTER TABLE affiliate_attributions ENABLE ROW LEVEL SECURITY;
ALTER TABLE affiliate_attributions FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON affiliate_attributions;
CREATE POLICY tenant_isolation ON affiliate_attributions
    USING (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    )
    WITH CHECK (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    );

-- ── 2. NO DUPLICATE AFFILIATES: one email = one affiliate (one row, one code). ──────────────────
-- `affiliates.email` had NO global uniqueness (only `uniq_affiliates_tenant`, one per workspace), so
-- the same email created in two tenants used to produce two affiliates with two codes. The expression
-- index on `lower(btrim(email))` is the ONE normalised key: same address, any case or padding, = one
-- affiliate. No column to maintain — the database computes the key on every insert/update.
CREATE UNIQUE INDEX IF NOT EXISTS uniq_affiliates_normalized_email
    ON affiliates (lower(btrim(email)));

-- ── 3. ONE PERSON, ONE RECORD is DELIBERATELY NOT a unique index on `leads`. ───────────────────
-- `leads` is the multi-purpose CRM table: web_to_lead and funnel captures legitimately store the same
-- address more than once (a repeat form submission, two contacts sharing an inbox), and source is set
-- to 'affiliate' by the affiliate's own form capture (web_to_lead_handler) as well as the lead bank
-- (ensure_affiliate_lead) — two different concepts sharing one value. A partial unique index on
-- (email) WHERE source='affiliate' would therefore 500 a legitimate repeat form capture. The one-person
-- guarantee lives where it is already enforced: `ensure_affiliate_lead` and the money events resolve a
-- lead by email (never mint a second row for the same address), and the (lead_id, product_id) unique
-- index above keeps every product of that one person on the one lead.
