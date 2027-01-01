-- 207_consent_check_log.sql — ConsentLayer shadow check log (kanban t_d6c7cf6b).
--
-- Every FunnelSwift email/SMS sender asks the shared consent service twice per message: once
-- before the message is queued and again immediately before it is handed to the provider. This
-- table is the workspace-visible record of those answers.
--
-- SHADOW ONLY: a missing permission (must_block false) is recorded here and the message still
-- goes out. A hard suppression (must_block true) stops the message, and a check that could not
-- be made (error/timeout) fails closed — nothing is sent. See src/consent_check.rs.
--
-- Additive only: one new table, ENABLE + FORCE RLS with the tenant_isolation policy the boot
-- gate (db::verify_rls_posture) requires. It carries tenant_id, so the workspace purge
-- (funnelswift_erase_tenant) removes its rows with the account.

CREATE TABLE IF NOT EXISTS public.consent_check_log (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL,
    point           text NOT NULL CHECK (point IN ('queue', 'send')),
    channel         text NOT NULL,
    purpose         text NOT NULL,
    identifier_kind text NOT NULL,
    identifier      text NOT NULL,
    template_type   text,
    campaign_ref    text,
    correlation_key text NOT NULL,
    outcome         text NOT NULL CHECK (outcome IN ('allowed', 'denied', 'error')),
    allowed         boolean NOT NULL,
    decision_id     uuid,
    code            text,
    reason          text,
    enforcement_mode text,
    must_block      boolean NOT NULL DEFAULT false,
    blocked         boolean NOT NULL DEFAULT false,
    error           text,
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_consent_check_log_tenant
    ON public.consent_check_log (tenant_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_consent_check_log_identifier
    ON public.consent_check_log (tenant_id, identifier, created_at DESC);

ALTER TABLE public.consent_check_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.consent_check_log FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.consent_check_log;
CREATE POLICY tenant_isolation ON public.consent_check_log
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON consent_check_log TO app_funnelswift;
    END IF;
END $$;
