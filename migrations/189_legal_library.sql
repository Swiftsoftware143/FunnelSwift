-- 189 — per-account Legal Library (David fleet standard 2026-12-15, bus seq 6104).
--
-- Store once / inherit / per-item override. FunnelSwift's "account" is a TENANT (workspace):
-- each tenant stores its campaign rules, privacy policy, terms of service, affiliate disclosure,
-- GDPR notice and cookie consent ONCE. A surface (kinetic card / bio link / micro page / funnel /
-- email) inherits the account default and may carry a per-item override; editing the default
-- updates every item still pointing at it. No copy of an account default is ever written into an
-- item row.
--
-- TWO-LEVEL (David 2026-12-15): the ADMIN sets the account default (user_id IS NULL); a USER can
-- customise their own text in their own Library (user_id = that user) which overrides the account
-- default for surfaces they own, falling back to the default when not customised.
--
-- Resolution order (ONE resolver, every consumer calls it at runtime):
--   item override -> user override -> account default -> pre-populated sample -> empty.
--
-- doc_key is a free text key (not an enum) so a new doc kind needs no schema migration. FunnelSwift
-- kinds: campaign_rules, privacy_policy, terms_of_service, affiliate_disclosure, gdpr_notice,
-- cookie_consent. (reward_terms is IncentiveSwift-only — not this app.)
--
-- Tenant-scoped table: carries tenant_id so migration 170's RLS posture gate admits it and the
-- tenant-erasure purge (funnelswift_erase_tenant) deletes its rows with the account. No FK on
-- tenant_id/user_id on purpose: the other tenant tables key RLS on a bare tenant_id column, and
-- the purge deletes rows by tenant_id directly. ENABLE+FORCE RLS + the tenant_isolation policy are
-- asserted here so the boot gate (verify_rls_posture) stays green.

CREATE TABLE IF NOT EXISTS public.legal_documents (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid NOT NULL,                -- the account (workspace)
    user_id    uuid,                         -- NULL = account default; non-NULL = a user's personal override
    doc_key    text NOT NULL,
    title      text NOT NULL,
    body       text NOT NULL DEFAULT '',
    ack_line   text,
    version    integer NOT NULL DEFAULT 1,
    updated_by uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- One account default per (tenant, doc_key); one user override per (tenant, doc_key, user).
CREATE UNIQUE INDEX IF NOT EXISTS legal_documents_account_doc_key
    ON public.legal_documents (tenant_id, doc_key) WHERE user_id IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS legal_documents_user_doc_key
    ON public.legal_documents (tenant_id, doc_key, user_id) WHERE user_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_legal_documents_tenant
    ON public.legal_documents (tenant_id, created_at DESC);

COMMENT ON TABLE public.legal_documents IS
    'Per-tenant legal library (fleet standard 2026-12-15). Keyed by (tenant_id, doc_key) for the '
    'account default (user_id IS NULL) and (tenant_id, doc_key, user_id) for a user override. '
    'Surfaces inherit the default and may carry a per-item override; nothing copies the default.';

-- Item-level overrides: a surface (kinetic card / funnel / email template) may override the account
-- default per doc_key. NULL = inherit. Stored as a JSON object {doc_key: override_body}.
ALTER TABLE public.kinetic_cards   ADD COLUMN IF NOT EXISTS legal_overrides jsonb;
ALTER TABLE public.funnels         ADD COLUMN IF NOT EXISTS legal_overrides jsonb;
ALTER TABLE public.email_templates ADD COLUMN IF NOT EXISTS legal_overrides jsonb;

-- RLS: match migration 170 so the boot gate stays green and the table is tenant-isolated.
ALTER TABLE public.legal_documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.legal_documents FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.legal_documents;
CREATE POLICY tenant_isolation ON public.legal_documents
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');
