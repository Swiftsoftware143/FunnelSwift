-- 205_landing_pages.sql — landing-page templates (audit gap 3.10) and prospect demo sites (4.7).
--
-- A landing page IS a funnel: the `funnels` row keeps the link, the pause switch, the gates, the
-- reward and the view count, and `landing_pages` adds the blocks. Nothing about an existing funnel
-- changes; one without a `landing_pages` row renders exactly as before.
--
-- Additive only: three new tables, no column or table is changed. Each is ENABLE + FORCE RLS with
-- a policy, which the boot gate (`db::verify_rls_posture`) requires, and each carries `tenant_id`,
-- so the workspace purge (`funnelswift_erase_tenant`) removes its rows with the account.

CREATE TABLE IF NOT EXISTS public.landing_pages (
    funnel_id     uuid PRIMARY KEY REFERENCES public.funnels(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL,
    draft         jsonb NOT NULL,              -- what the editor shows
    live          jsonb,                       -- what visitors see; NULL = not published
    -- true when blocks were added to a funnel that already had a simple page: until it is
    -- published, and again after an unpublish, visitors keep getting that simple page.
    had_simple_page boolean NOT NULL DEFAULT false,
    published_at  timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_landing_pages_tenant ON public.landing_pages (tenant_id);

CREATE TABLE IF NOT EXISTS public.page_templates (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid,                        -- NULL = the platform library, shared with everyone
    starter_key   text UNIQUE,                 -- set on the built-in starters only
    name          text NOT NULL,
    description   text NOT NULL DEFAULT '',
    business_type text NOT NULL DEFAULT 'general',
    doc           jsonb NOT NULL,
    is_published  boolean NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT page_templates_starter_is_platform CHECK (starter_key IS NULL OR tenant_id IS NULL)
);
CREATE INDEX IF NOT EXISTS idx_page_templates_scope ON public.page_templates (tenant_id, business_type);

CREATE TABLE IF NOT EXISTS public.demo_sites (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL,             -- the admin workspace that made it
    token           text NOT NULL UNIQUE,      -- the private link
    external_ref    text,                      -- the caller's own id for the prospect
    business        text NOT NULL,
    template_id     uuid,
    template_name   text NOT NULL DEFAULT '',
    doc             jsonb NOT NULL,
    expires_at      timestamptz NOT NULL,
    views           bigint NOT NULL DEFAULT 0,
    first_viewed_at timestamptz,
    last_viewed_at  timestamptz,
    live_tenant_id  uuid,                      -- set by "Make this live"
    live_funnel_id  uuid,
    live_at         timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_demo_sites_tenant ON public.demo_sites (tenant_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_demo_sites_ref ON public.demo_sites (tenant_id, external_ref);

DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['landing_pages', 'demo_sites'] LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation ON public.%I', t);
        EXECUTE format(
            'CREATE POLICY tenant_isolation ON public.%I FOR ALL
               USING (tenant_id = nullif(current_setting(''app.tenant_id'', true), '''')::uuid
                      OR current_setting(''app.service'', true) = ''on'')
               WITH CHECK (tenant_id = nullif(current_setting(''app.tenant_id'', true), '''')::uuid
                      OR current_setting(''app.service'', true) = ''on'')', t);
    END LOOP;
END $$;

-- The library: a workspace reads its own templates and the published platform ones, and can write
-- only its own. A platform row (tenant_id NULL) is written in the service scope, which only the
-- platform admin and the boot seed run in.
ALTER TABLE public.page_templates ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.page_templates FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON public.page_templates;
DROP POLICY IF EXISTS library_read ON public.page_templates;
CREATE POLICY tenant_isolation ON public.page_templates FOR ALL
    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');
CREATE POLICY library_read ON public.page_templates FOR SELECT
    USING (tenant_id IS NULL AND is_published
           AND nullif(current_setting('app.tenant_id', true), '') IS NOT NULL);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON landing_pages, page_templates, demo_sites TO app_funnelswift;
    END IF;
END $$;
