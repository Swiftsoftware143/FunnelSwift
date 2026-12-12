-- 182_gdpr.sql — the "built-in GDPR" (kanban t_7addc695, 2026-12-12).
--
-- Four pieces of EVIDENCE infrastructure a GDPR promise needs but this app did not yet record,
-- plus the retention default and the SQL the retention worker runs:
--
--   1. `consent_records`    — every marketing consent captured on a card or mini page, recording
--                             WHAT was accepted (the exact wording shown, plus its sha256 so a
--                             wording change creates a new version instead of rewriting history),
--                             WHEN, and the page/visitor context. A consent that cannot be produced
--                             later is not a defence — the record is the feature.
--   2. `person_erasures`    — a receipt for per-person erasure: what was deleted and what was
--                             retained (invoices, support threads), so the business can prove it
--                             honoured a subject's request.
--   3. `retention_runs`     — the retention worker's audit trail (one row per applied run), so
--                             "we delete stale leads after N months" is a promise with receipts.
--   4. `funnelswift_retention_census/apply` — the "no activity for N months" rule in ONE place.
--
-- `admin_settings.lead_retention_months` is the documented default (24). The worker reads it, the
-- admin panel shows it, and an operator can change it — a retention number nobody can see is not
-- a promise, it is a liability.

-- ── 1. Consent records (marketing consent + its withdrawal) ──────────────────────────────────────
CREATE TABLE IF NOT EXISTS consent_records (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id      uuid NOT NULL,
    subject        text NOT NULL,             -- the person's email (the data subject)
    purpose        text NOT NULL,             -- 'marketing' (the class of processing consented to)
    wording        text NOT NULL,             -- the EXACT sentence the visitor was shown
    wording_sha256 text NOT NULL,             -- so a wording change creates a new version
    decision       text NOT NULL,             -- 'accepted' | 'withdrawn'
    context        text NOT NULL DEFAULT '',  -- page kind + slug, e.g. 'card:my-card'
    ip_hash        text,                      -- HMAC, never the raw address
    user_agent     text,
    created_at     timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_consent_records_subject
    ON consent_records (tenant_id, subject, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_consent_records_tenant
    ON consent_records (tenant_id, created_at DESC);

ALTER TABLE consent_records ENABLE ROW LEVEL SECURITY;
ALTER TABLE consent_records FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON consent_records;
CREATE POLICY tenant_isolation ON consent_records
    USING (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    )
    WITH CHECK (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    );

-- ── 2. Per-person erasure receipt ───────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS person_erasures (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid NOT NULL,
    subject      text NOT NULL,               -- the email that was erased
    subject_hash text NOT NULL,               -- sha256(email) for correlating without re-showing it
    rows_deleted bigint NOT NULL DEFAULT 0,
    retained     jsonb NOT NULL DEFAULT '{}'::jsonb,  -- what was KEPT and why (invoices, support)
    created_at   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_person_erasures_tenant
    ON person_erasures (tenant_id, created_at DESC);

ALTER TABLE person_erasures ENABLE ROW LEVEL SECURITY;
ALTER TABLE person_erasures FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON person_erasures;
CREATE POLICY tenant_isolation ON person_erasures
    USING (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    )
    WITH CHECK (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    );

-- ── 3. Retention worker audit trail ──────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS retention_runs (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    months           integer NOT NULL,
    leads_deleted    bigint NOT NULL DEFAULT 0,
    tenants_affected integer NOT NULL DEFAULT 0,
    started_at       timestamptz NOT NULL DEFAULT now(),
    finished_at      timestamptz
);

-- ── 4. The retention rule, in one place ──────────────────────────────────────────────────────────
-- "No activity" = the lead has not been updated in N months AND has no lead_event in N months.
-- Deletion cascades to any table that declared `REFERENCES leads(id) ON DELETE CASCADE`; lead_events
-- has no FK, so it is deleted explicitly here.

CREATE OR REPLACE FUNCTION funnelswift_retention_census(p_months integer)
RETURNS TABLE(tenant_id uuid, lead_id uuid, email text, updated_at timestamptz)
LANGUAGE sql STABLE AS $$
    SELECT l.tenant_id, l.id, l.email, l.updated_at
      FROM leads l
     WHERE l.updated_at < (now() - make_interval(months => GREATEST(p_months, 1)))
       AND NOT EXISTS (
           SELECT 1 FROM lead_events le
            WHERE le.lead_id = l.id
              AND le.created_at >= (now() - make_interval(months => GREATEST(p_months, 1)))
       )
$$;

CREATE OR REPLACE FUNCTION funnelswift_retention_apply(p_months integer)
RETURNS jsonb
LANGUAGE plpgsql AS $$
DECLARE
    deleted  bigint;
    tenants  integer;
BEGIN
    WITH doomed AS (
        SELECT l.id, l.tenant_id FROM leads l
         WHERE l.updated_at < (now() - make_interval(months => GREATEST(p_months, 1)))
           AND NOT EXISTS (
               SELECT 1 FROM lead_events le
                WHERE le.lead_id = l.id
                  AND le.created_at >= (now() - make_interval(months => GREATEST(p_months, 1)))
           )
    ),
    del_events AS (
        DELETE FROM lead_events le USING doomed d WHERE le.lead_id = d.id
    ),
    del_leads AS (
        DELETE FROM leads l USING doomed d WHERE l.id = d.id RETURNING l.id, l.tenant_id
    )
    SELECT count(*), count(DISTINCT tenant_id) INTO deleted, tenants FROM del_leads;

    RETURN jsonb_build_object(
        'status', 'run',
        'months', GREATEST(p_months, 1),
        'leads_deleted', deleted,
        'tenants_affected', tenants
    );
END;
$$;

-- ── 5. The documented retention default, visible in the admin panel ─────────────────────────────
INSERT INTO admin_settings (key, value, description)
VALUES ('lead_retention_months', '24'::jsonb,
        'Leads with no activity are deleted after this many months (run by the retention worker).')
ON CONFLICT (key) DO NOTHING;
