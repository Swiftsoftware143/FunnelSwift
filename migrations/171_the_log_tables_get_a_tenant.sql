-- 171 — the two LOG tables that migration 170 deliberately left out, now scoped (kanban: FunnelSwift
-- remaining tables; David 2026-12-09 "wait until FunnelSwift is completely committed and deployed").
--
-- MEASURED BEFORE THIS FILE (2026-12-09, live)
--   FunnelSwift had 83 of 96 public tables under FORCE RLS. The 13 outside were the GLOBAL ones
--   (plans, feature_limits, system_settings, site_settings, admin_settings, available_providers,
--   integration_provider_presets, affiliate_rate_bands, auth_lockouts, mobile_platform_interest,
--   _sqlx_migrations) — those carry no tenant column and are shared by design — PLUS two tables that
--   are NOT global at all:
--     email_send_log   1656 rows: to_email, subject, status, detail   — one customer's mail history
--     webhook_events      0 rows: event_type, payload                 — belongs to whoever sent it
--   Both were readable by any tenant-scoped query that forgot its predicate.
--
-- WHAT THIS FILE DOES
--   1. Gives each table a `tenant_id`, attributable at WRITE time.
--   2. Backfills what can be attributed with certainty (a recipient who is a user of exactly one
--      tenant). Anything unattributable stays NULL and is therefore SERVICE-ONLY: a row we cannot
--      prove belongs to a tenant must not be shown to one.
--   3. ENABLE + FORCE RLS with the same fail-closed arm as 170:
--        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
--        OR current_setting('app.service', true) = 'on'
--      Unset scope matches NOTHING (NULL = NULL is not true).

ALTER TABLE email_send_log ADD COLUMN IF NOT EXISTS tenant_id uuid;
CREATE INDEX IF NOT EXISTS email_send_log_tenant_created_idx
    ON email_send_log (tenant_id, created_at DESC);

-- Attribute the history we can prove. A recipient address that belongs to exactly one user row is
-- that user's tenant; an address shared by several tenants, or belonging to nobody (signup mail
-- before a tenant exists, platform mail to the operator) stays NULL on purpose.
UPDATE email_send_log l
   SET tenant_id = u.tenant_id
  FROM users u
 WHERE l.tenant_id IS NULL
   AND lower(btrim(u.email)) = lower(btrim(l.to_email))
   AND (SELECT count(DISTINCT u2.tenant_id) FROM users u2
         WHERE lower(btrim(u2.email)) = lower(btrim(l.to_email))) = 1;

ALTER TABLE email_send_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_send_log FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS email_send_log_tenant_isolation ON email_send_log;
CREATE POLICY email_send_log_tenant_isolation ON email_send_log
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

ALTER TABLE webhook_events ADD COLUMN IF NOT EXISTS tenant_id uuid;
CREATE INDEX IF NOT EXISTS webhook_events_tenant_created_idx
    ON webhook_events (tenant_id, created_at DESC);

ALTER TABLE webhook_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhook_events FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS webhook_events_tenant_isolation ON webhook_events;
CREATE POLICY webhook_events_tenant_isolation ON webhook_events
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

-- The runtime role needs DML on both (170 granted the tables that existed then).
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        EXECUTE 'GRANT SELECT, INSERT, UPDATE, DELETE ON email_send_log, webhook_events TO app_funnelswift';
    END IF;
END $$;
