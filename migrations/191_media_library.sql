-- 191 — account MEDIA library → Cloudflare R2 (David 2026-12-16, bus seq 6361/6366).
--
-- The MEDIA tab in the console Library. Every asset the account uploads is stored in Cloudflare R2
-- (the bucket is the DEFAULT store; Postgres keeps METADATA only, never the bytes, never a local
-- file). The row carries the R2 object key (`r2_key`), the kind and mime, and the size for the
-- console list — the pixels themselves live in the bucket and are served by a signed URL the app
-- mints at read time (or a public URL when R2_PUBLIC_BASE/R2_PUBLIC_DEV is configured).
--
-- Account-level and SHARED: one row per asset, keyed by tenant, referenced by items by id (never
-- copied per item). `tenant_id` is the account (workspace), matching the other tenant tables.
--
-- Tenant-scoped table: ENABLE+FORCE RLS + the tenant_isolation policy are asserted here so the
-- boot gate (db::verify_rls_posture) stays green, and the tenant-erasure purge deletes its rows
-- with the account.

CREATE TABLE IF NOT EXISTS public.media_assets (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid NOT NULL,                -- the account (workspace)
    kind       text NOT NULL CHECK (kind IN ('image', 'video')),
    mime       text NOT NULL CHECK (mime IN ('image/png','image/jpeg','image/webp','image/gif','video/mp4','video/webm')),
    filename   text,
    r2_key     text NOT NULL,                -- <app>/<account_id>/<asset_uuid>.<ext> — the bucket object key
    byte_size  bigint NOT NULL DEFAULT 0,    -- metadata only (the console shows it without fetching)
    width      integer,
    height     integer,
    created_by uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- One index for the console list: newest first within a tenant, filtered by kind.
CREATE INDEX IF NOT EXISTS ix_media_assets_tenant_kind
    ON public.media_assets (tenant_id, kind, created_at DESC);

COMMENT ON TABLE public.media_assets IS
    'Account media library (2026-12-16). Bytes live in Cloudflare R2 (r2_key); Postgres keeps '
    'metadata only. Account-level and shared — items reference an asset by id, never copy it.';

-- RLS: match migration 170/189 so the boot gate stays green and the table is tenant-isolated.
ALTER TABLE public.media_assets ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.media_assets FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.media_assets;
CREATE POLICY tenant_isolation ON public.media_assets
    FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');
