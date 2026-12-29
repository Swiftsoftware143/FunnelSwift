-- 202_kinetic_editor.sql — Kinetic Cards v2 editor additions (drafts, taps, visits, legal text).
--
-- Real table names: `kinetic_cards`, `leads`, `tenants` (the crate's own DDL said `accounts`;
-- FunnelSwift's account row is `tenants`). The two NEW tables below carry `tenant_id` so they
-- satisfy the fleet RLS gate (every tenant table needs ENABLE+FORCE RLS + `tenant_isolation`),
-- which is why they also get the policy here rather than in a follow-up migration.

-- Draft and Publish: autosave writes the draft; Publish copies it to content_v2.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS content_draft JSONB;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS draft_saved_at TIMESTAMPTZ;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS published_at TIMESTAMPTZ;

-- Tap counts per button or row (key = buttons.primary, contacts.2, links.0, socials, ...).
CREATE TABLE IF NOT EXISTS kinetic_card_taps (
    card_id   UUID        NOT NULL,
    tenant_id UUID        NOT NULL,
    tap_key   TEXT        NOT NULL,
    day       DATE        NOT NULL DEFAULT CURRENT_DATE,
    taps      BIGINT      NOT NULL DEFAULT 0,
    PRIMARY KEY (card_id, tap_key, day)
);
CREATE INDEX IF NOT EXISTS kinetic_card_taps_tenant_idx ON kinetic_card_taps (tenant_id);
ALTER TABLE public.kinetic_card_taps ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.kinetic_card_taps FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.kinetic_card_taps;
CREATE POLICY tenant_isolation ON public.kinetic_card_taps
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

-- Visits with their UTM tags (for source and campaign in the analytics home).
CREATE TABLE IF NOT EXISTS kinetic_card_visits (
    card_id      UUID        NOT NULL,
    tenant_id    UUID        NOT NULL,
    at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    utm_source   TEXT,
    utm_medium   TEXT,
    utm_campaign TEXT,
    utm_term     TEXT,
    utm_content  TEXT
);
CREATE INDEX IF NOT EXISTS kinetic_card_visits_card_at ON kinetic_card_visits (card_id, at);
CREATE INDEX IF NOT EXISTS kinetic_card_visits_tenant_idx ON kinetic_card_visits (tenant_id);
ALTER TABLE public.kinetic_card_visits ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.kinetic_card_visits FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.kinetic_card_visits;
CREATE POLICY tenant_isolation ON public.kinetic_card_visits
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

-- Leads keep the UTM tags they came with.
ALTER TABLE leads ADD COLUMN IF NOT EXISTS utm_source TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS utm_medium TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS utm_campaign TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS utm_term TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS utm_content TEXT;

-- Privacy Policy and Terms, written once per account and shown as pop-ups on every card.
ALTER TABLE tenants ADD COLUMN IF NOT EXISTS kinetic_privacy_text TEXT;
ALTER TABLE tenants ADD COLUMN IF NOT EXISTS kinetic_terms_text TEXT;

-- NOTE: the crate's own DDL also added a GLOBAL unique index on `lower(slug)`. FunnelSwift's
-- slug model is unique PER TENANT (`kinetic_cards_tenant_slug_key`), and live data already has
-- the same slug on more than one tenant (`david`, `services`), so that global index is
-- deliberately NOT added here — `set_slug` enforces per-tenant uniqueness instead.
