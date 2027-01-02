-- 208 — per-workspace ConsentLayer credentials written by the provisioning job (kanban t_4859e894).
--
-- The env map `CONSENT_LAYER_TENANTS` is read once per process and cannot change while the
-- container runs, so a workspace created AFTER the map was written fell back to the SYSTEM tenant
-- credential until someone edited the env file and redeployed. This table is the map the app can
-- see without a restart: the out-of-band provisioning job
-- (`/opt/swift/bin/fs-consent-tenant-provision.py`, cron every 5 minutes) creates the workspace's
-- consent tenant `funnelswift:<workspace uuid>`, stages the 8 channels in shadow, mints a
-- system_integration credential and writes ONE row here with the token SEALED by the app's own
-- envelope (`secret_box::seal`, tenant-scoped to the workspace).
--
-- `credential_for(pool, tenant_id)` in src/consent_check.rs reads the env map first and this
-- table second; a workspace in neither still uses the SYSTEM tenant credential with a WARN naming
-- the workspace (the window before provisioning) and never another workspace's credential.
--
-- TENANT SCOPING: `tenant_id` (== the workspace's tenant id), the SAME `tenant_isolation` policy as
-- every other tenant-scoped table (the boot gate `db::verify_rls_posture` requires ENABLE + FORCE).
-- The account-erasure function sweeps any table that carries a `tenant_id` column, and the FK
-- cascades on a workspace delete.

CREATE TABLE IF NOT EXISTS public.consent_layer_tenants (
    tenant_id          UUID PRIMARY KEY REFERENCES public.tenants(id) ON DELETE CASCADE,
    consent_tenant_id  TEXT NOT NULL,
    credential_id      TEXT NOT NULL,
    token_enc          TEXT NOT NULL,
    key_version        SMALLINT NOT NULL DEFAULT 1,
    status             TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'revoked')),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

COMMENT ON TABLE public.consent_layer_tenants IS
    'One row per FunnelSwift workspace: its ConsentLayer consent tenant + system_integration '
    'credential (token sealed at rest with secret_box). Written by fs-consent-tenant-provision.py; '
    'read by consent_check::credential_for for workspaces the env map CONSENT_LAYER_TENANTS lacks.';

ALTER TABLE public.consent_layer_tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.consent_layer_tenants FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.consent_layer_tenants;
CREATE POLICY tenant_isolation ON public.consent_layer_tenants
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON public.consent_layer_tenants TO app_funnelswift;
    END IF;
END
$$;
