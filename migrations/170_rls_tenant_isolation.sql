-- 170 — tenant isolation at the DATABASE level: a NON-OWNER app role + ENABLE/FORCE ROW LEVEL
-- SECURITY on every tenant table (ARCHITECTURE.md D4 / rule 7; kanban t_d7a3b27f).
--
-- MEASURED BEFORE THIS FILE (2026-12-09)
--   The container connected as `swift` — rolsuper = true, rolbypassrls = true — and all 95 public
--   tables had relrowsecurity = false. Every tenant boundary was a `WHERE tenant_id = $1` in Rust:
--   one forgotten predicate away from a breach.
--
-- WHY THE ROLE SPLIT SHIPS WITH THIS FILE
--   FORCE binds the table OWNER but not a superuser, and a role that owns a table is exempt from
--   that table's policy unless FORCE is set. The runtime role must therefore own NOTHING and carry
--   no BYPASSRLS. `scripts/arch/provision-app-role.sh` creates `app_funnelswift` (LOGIN,
--   NOSUPERUSER, NOBYPASSRLS, NOCREATEDB, NOCREATEROLE, owns no table) and grants it DML.
--   `DATABASE_URL` points the app at that role; `MIGRATION_DATABASE_URL` keeps the owning role for
--   `sqlx::migrate!` and nothing else.
--
-- HOW A QUERY IS SCOPED
--   `src/db.rs` sets, on EVERY connection checkout, one of two session variables:
--     app.tenant_id = '<uuid>'  — an authenticated tenant request: only that tenant's rows exist
--     app.service   = 'on'      — system work (boot backfills, background workers, the public and
--                                 internal routers, the MCP door, the platform-admin surface)
--   Neither set matches NOTHING: the policy fails CLOSED. There is no "unset means everything" arm.
--   `nullif(current_setting('app.tenant_id', true), '')::uuid` is NULL when the GUC is unset or
--   empty, and `tenant_id = NULL` is NULL — not true — so the row is invisible.
--
-- THE TWO SHARED-READ ARMS (both READ-ONLY by construction — see below)
--   1. SYSTEM TENANT. This app stores the fleet's shared catalogue under tenant
--      `00000000-0000-0000-0000-000000000001` ("System"): the 9 platform tags (including the
--      Qualified/Sold temperature tags), the Status tag group, the affiliate product catalogue.
--      Customer flows read them (`/api/v1/tags`, the affiliate promotable-product list), so those
--      four tables get a `FOR SELECT` policy that also admits the System tenant's rows. `FOR SELECT`
--      contributes no WITH CHECK, so a tenant still cannot write, update or delete a System row.
--   2. GLOBAL DEFAULTS. `email_templates` ships 4 default templates and `product_categories` ships
--      the 8 fleet product categories — all with a NULL tenant. A `FOR SELECT USING (tenant_id IS
--      NULL)` arm keeps them readable; INSERT/UPDATE/DELETE still require the caller's own tenant.
--      Being permissive policies, they OR with `tenant_isolation` for the commands they apply to.
--
-- PLATFORM-LEVEL TABLES THAT DELIBERATELY STAY UN-SCOPED (no tenant_id, no tenant owner):
--   plans, feature_limits, admin_settings, system_settings, site_settings, available_providers,
--   integration_provider_presets, affiliate_rate_bands, auth_lockouts, mobile_platform_interest,
--   email_send_log, webhook_events, product_categories(see above), _sqlx_migrations.
--   Each is either the price/feature catalogue, a fleet-wide setting, or an operational log written
--   with no tenant in hand; none has a customer-facing read that names a tenant, and the app role
--   still holds DML on them.
--
-- `tenants` itself is scoped by its PRIMARY KEY: a tenant session sees its own row only.
--
-- IDEMPOTENT. Re-running drops and recreates the same policies and re-asserts the flags. It never
-- rewrites a customer row except the NULL-tenant backfills from a parent it already references.

-- ── 0. the write-arm instrument ────────────────────────────────────────────────────────────────
-- Two columns that matter and nothing else. The cross-tenant acceptance
-- (scripts/arch/cross-tenant-rls-test.sh) proves the WRITE arm here, never in a customer table.
CREATE TABLE IF NOT EXISTS rls_probes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL,
    note text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now()
);

COMMENT ON TABLE rls_probes IS
    'Probe table for the cross-tenant RLS acceptance (scripts/arch/cross-tenant-rls-test.sh). Carries NO customer data; every row is created and removed by that test.';

-- ── 1. tenant_id on the tenant-owned tables that were missing it, backfilled from the parent ────
-- Child tables whose tenant is already implied by a parent row. Backfill, then NOT NULL: with RLS
-- enforced, a NULL tenant would be a row no tenant can ever see (invisible to its owner), so a
-- missing writer is a bug this file refuses to hide.

-- 1a. account_erasures — the audit row for a purge, keyed by the workspace it erased.
ALTER TABLE account_erasures ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE account_erasures SET tenant_id = tenant_ref WHERE tenant_id IS NULL;
ALTER TABLE account_erasures ALTER COLUMN tenant_id SET NOT NULL;

-- 1b. affiliate_commissions — the workspace is the lead's workspace.
ALTER TABLE affiliate_commissions ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE affiliate_commissions ac
   SET tenant_id = l.tenant_id
  FROM leads l
 WHERE l.id = ac.lead_id AND ac.tenant_id IS NULL;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM affiliate_commissions WHERE tenant_id IS NULL) THEN
        RAISE EXCEPTION '170: % affiliate_commissions row(s) name no reachable lead — cannot scope them',
            (SELECT count(*) FROM affiliate_commissions WHERE tenant_id IS NULL);
    END IF;
END$$;
ALTER TABLE affiliate_commissions ALTER COLUMN tenant_id SET NOT NULL;

-- 1c. affiliate_links — the workspace is the affiliate's workspace (affiliate_id is varchar).
ALTER TABLE affiliate_links ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE affiliate_links al
   SET tenant_id = a.tenant_id
  FROM affiliates a
 WHERE a.id::text = al.affiliate_id AND al.tenant_id IS NULL;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM affiliate_links WHERE tenant_id IS NULL) THEN
        RAISE EXCEPTION '170: % affiliate_links row(s) name no reachable affiliate',
            (SELECT count(*) FROM affiliate_links WHERE tenant_id IS NULL);
    END IF;
END$$;
ALTER TABLE affiliate_links ALTER COLUMN tenant_id SET NOT NULL;

-- 1d. affiliate_payouts — the workspace is the affiliate USER's workspace (the FK is to `users`,
--     not `affiliate_users`).
ALTER TABLE affiliate_payouts ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE affiliate_payouts p
   SET tenant_id = u.tenant_id
  FROM users u
 WHERE u.id = p.affiliate_user_id AND p.tenant_id IS NULL;
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM affiliate_payouts WHERE tenant_id IS NULL) THEN
        RAISE EXCEPTION '170: % affiliate_payouts row(s) name no reachable user',
            (SELECT count(*) FROM affiliate_payouts WHERE tenant_id IS NULL);
    END IF;
END$$;
ALTER TABLE affiliate_payouts ALTER COLUMN tenant_id SET NOT NULL;

-- 1e. contact_tags — a tag binding on a contact. Empty today; the writer sets the tenant.
ALTER TABLE contact_tags ADD COLUMN IF NOT EXISTS tenant_id uuid;
ALTER TABLE contact_tags ALTER COLUMN tenant_id SET NOT NULL;   -- only legal while the table is empty
                                                                 -- (see the guard below if it ever fills)

-- 1f. email_changes — an email-change request belongs to the requesting user's workspace.
ALTER TABLE email_changes ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE email_changes e SET tenant_id = u.tenant_id FROM users u
 WHERE u.id = e.user_id AND e.tenant_id IS NULL;
ALTER TABLE email_changes ALTER COLUMN tenant_id DROP NOT NULL;  -- legacy rows with a dead user keep NULL
 DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM email_changes WHERE tenant_id IS NULL) THEN
        RAISE NOTICE '170: % email_changes row(s) have no live user — left NULL (invisible to tenants, visible to service)',
            (SELECT count(*) FROM email_changes WHERE tenant_id IS NULL);
    END IF;
END$$;

-- 1g. kinetic_buttons / kinetic_sources — the workspace is the card's workspace.
ALTER TABLE kinetic_buttons ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE kinetic_buttons b SET tenant_id = c.tenant_id FROM kinetic_cards c
 WHERE c.id = b.card_id AND b.tenant_id IS NULL;
ALTER TABLE kinetic_buttons ALTER COLUMN tenant_id SET NOT NULL;

ALTER TABLE kinetic_sources ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE kinetic_sources s SET tenant_id = c.tenant_id FROM kinetic_cards c
 WHERE c.id = s.card_id AND s.tenant_id IS NULL;
ALTER TABLE kinetic_sources ALTER COLUMN tenant_id SET NOT NULL;

-- 1h. linkedin_auths — retired surface, but user-scoped if ever resurrected.
ALTER TABLE linkedin_auths ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE linkedin_auths l SET tenant_id = u.tenant_id FROM users u
 WHERE u.id = l.user_id AND l.tenant_id IS NULL;
ALTER TABLE linkedin_auths ALTER COLUMN tenant_id DROP NOT NULL;  -- rows with a dead user keep NULL
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM linkedin_auths WHERE tenant_id IS NULL) THEN
        RAISE NOTICE '170: % linkedin_auths row(s) have no live user — left NULL', 
            (SELECT count(*) FROM linkedin_auths WHERE tenant_id IS NULL);
    END IF;
END$$;

-- 1i. password_resets — a reset token belongs to the user's workspace. Security state that must
-- never be readable across tenants.
ALTER TABLE password_resets ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE password_resets p SET tenant_id = u.tenant_id FROM users u
 WHERE u.id = p.user_id AND p.tenant_id IS NULL;
ALTER TABLE password_resets ALTER COLUMN tenant_id DROP NOT NULL;  -- expired rows for deleted users keep NULL
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM password_resets WHERE tenant_id IS NULL) THEN
        RAISE NOTICE '170: % password_resets row(s) have no live user — left NULL',
            (SELECT count(*) FROM password_resets WHERE tenant_id IS NULL);
    END IF;
END$$;

-- 1j. private_email_message_labels — the workspace is the message's workspace.
ALTER TABLE private_email_message_labels ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE private_email_message_labels l SET tenant_id = m.tenant_id FROM private_email_messages m
 WHERE m.id = l.message_id AND l.tenant_id IS NULL;
ALTER TABLE private_email_message_labels ALTER COLUMN tenant_id SET NOT NULL;

-- 1k. referral_tracking — the row is about the referred workspace.
ALTER TABLE referral_tracking ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE referral_tracking SET tenant_id = referred_tenant_id WHERE tenant_id IS NULL;
ALTER TABLE referral_tracking ALTER COLUMN tenant_id DROP NOT NULL;  -- a code with no resolved tenant keeps NULL
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM referral_tracking WHERE tenant_id IS NULL) THEN
        RAISE NOTICE '170: % referral_tracking row(s) resolved to no tenant — left NULL',
            (SELECT count(*) FROM referral_tracking WHERE tenant_id IS NULL);
    END IF;
END$$;

-- 1l. user_avatars — the profile picture belongs to the user's workspace.
ALTER TABLE user_avatars ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE user_avatars a SET tenant_id = u.tenant_id FROM users u
 WHERE u.id = a.user_id AND a.tenant_id IS NULL;
ALTER TABLE user_avatars ALTER COLUMN tenant_id DROP NOT NULL;  -- rows with a dead user keep NULL
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM user_avatars WHERE tenant_id IS NULL) THEN
        RAISE NOTICE '170: % user_avatars row(s) have no live user — left NULL',
            (SELECT count(*) FROM user_avatars WHERE tenant_id IS NULL);
    END IF;
END$$;

-- 1m. email_templates — the 4 shipped defaults are GLOBAL (aid NULL); a workspace may also have its
-- own rows. Nullable on purpose: NULL means "default every workspace may read".
ALTER TABLE email_templates ADD COLUMN IF NOT EXISTS tenant_id uuid;
UPDATE email_templates SET tenant_id = aid WHERE aid IS NOT NULL AND tenant_id IS NULL;

-- ── 2. ENABLE + FORCE RLS and the one policy, on every table that carries tenant_id ─────────────
DO $$
DECLARE
    t text;
    n int := 0;
BEGIN
    FOR t IN
        SELECT c.relname
          FROM pg_class c
          JOIN pg_namespace ns ON ns.oid = c.relnamespace
         WHERE ns.nspname = 'public'
           AND c.relkind = 'r'
           AND c.relname <> '_sqlx_migrations'
           AND EXISTS (
                 SELECT 1 FROM information_schema.columns ic
                  WHERE ic.table_schema = 'public'
                    AND ic.table_name = c.relname
                    AND ic.column_name = 'tenant_id')
         ORDER BY c.relname
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation ON public.%I', t);
        EXECUTE format(
            $fmt$CREATE POLICY tenant_isolation ON public.%I
                    FOR ALL
                    USING (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
                           OR current_setting('app.service', true) = 'on')
                    WITH CHECK (tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
                           OR current_setting('app.service', true) = 'on')$fmt$, t);
        n := n + 1;
    END LOOP;
    RAISE NOTICE 'rls: % tenant table(s) now ENABLE + FORCE with the tenant_isolation policy', n;
END
$$;

-- ── 3a. `tenants` itself is scoped by its primary key (no tenant_id column of its own) ─────────
ALTER TABLE tenants ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenants FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON tenants;
CREATE POLICY tenant_isolation ON tenants
    FOR ALL
    USING (id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on')
    WITH CHECK (id = nullif(current_setting('app.tenant_id', true), '')::uuid
           OR current_setting('app.service', true) = 'on');

-- ── 3b. the READ-ONLY shared arms (see the header) ─────────────────────────────────────────────
-- Both arms fire ONLY inside a declared scope (a tenant id or the service flag). A connection with
-- neither — the fail-closed arm the acceptance asserts — matches nothing, global defaults included.
DO $$
DECLARE
    t text;
    scoped text := $q$(coalesce(current_setting('app.tenant_id', true), '') <> ''
                        OR current_setting('app.service', true) = 'on')$q$;
BEGIN
    FOREACH t IN ARRAY ARRAY['tags', 'tag_groups', 'tag_rules', 'affiliate_products']
    LOOP
        EXECUTE format('DROP POLICY IF EXISTS system_catalogue_read ON public.%I', t);
        EXECUTE format(
            $fmt$CREATE POLICY system_catalogue_read ON public.%I
                    FOR SELECT
                    USING (tenant_id = '00000000-0000-0000-0000-000000000001'::uuid AND %s)$fmt$,
            t, scoped);
    END LOOP;

    FOREACH t IN ARRAY ARRAY['email_templates', 'product_categories']
    LOOP
        EXECUTE format('DROP POLICY IF EXISTS global_default_read ON public.%I', t);
        EXECUTE format(
            $fmt$CREATE POLICY global_default_read ON public.%I
                    FOR SELECT
                    USING (tenant_id IS NULL AND %s)$fmt$,
            t, scoped);
    END LOOP;
END
$$;

-- ── 3c. the purge function must carry the erased workspace's id on its audit row ───────────────
-- (141's body, unchanged except the INSERT column list: `account_erasures.tenant_id` is NOT NULL
--  from 1a, and the handler now calls this in the SERVICE scope because the function sets
--  `invoices.tenant_id = NULL`, which a tenant-scoped WITH CHECK would refuse.)
CREATE OR REPLACE FUNCTION funnelswift_erase_tenant(p_tenant uuid, p_actor uuid DEFAULT NULL)
RETURNS jsonb
LANGUAGE plpgsql
AS $$
DECLARE
    v_name       text := '';
    v_invoices   integer := 0;
    v_deleted    bigint := 0;
    v_total      bigint := 0;
    v_pass       integer := 0;
    v_progress   bigint := 0;
    v_n          bigint := 0;
    v_raw        bigint := 0;
    v_left       bigint := 0;
    v_touched    integer := 0;
    v_tenant_row integer := 0;
    r            record;
BEGIN
    SELECT name INTO v_name FROM tenants WHERE id = p_tenant;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'erasure: workspace % does not exist', p_tenant
            USING ERRCODE = 'no_data_found';
    END IF;

    UPDATE invoices SET tenant_id = NULL WHERE tenant_id = p_tenant;
    GET DIAGNOSTICS v_invoices = ROW_COUNT;

    LOOP
        v_pass := v_pass + 1;
        v_progress := 0;
        FOR r IN
            SELECT c.relname AS tbl
              FROM pg_class c
              JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = 'public'
               AND c.relkind = 'r'
               AND c.relname NOT IN ('invoices', 'account_erasures')
               AND EXISTS (
                     SELECT 1 FROM information_schema.columns ic
                      WHERE ic.table_schema = 'public'
                        AND ic.table_name = c.relname
                        AND ic.column_name = 'tenant_id'
                   )
        LOOP
            BEGIN
                EXECUTE format('DELETE FROM %I WHERE tenant_id = $1', r.tbl) USING p_tenant;
                GET DIAGNOSTICS v_n = ROW_COUNT;
                IF v_n > 0 THEN
                    v_progress := v_progress + v_n;
                    v_touched := v_touched + 1;
                END IF;
            EXCEPTION WHEN foreign_key_violation THEN
                NULL;
            END;
        END LOOP;
        EXIT WHEN v_progress = 0;
        v_total := v_total + v_progress;
        IF v_pass >= 12 THEN
            RAISE EXCEPTION 'erasure: workspace % still has linked rows after % passes',
                p_tenant, v_pass;
        END IF;
    END LOOP;

    DELETE FROM tenants WHERE id = p_tenant;
    GET DIAGNOSTICS v_tenant_row = ROW_COUNT;
    IF v_tenant_row = 0 THEN
        RAISE EXCEPTION 'erasure: workspace % vanished mid-purge', p_tenant;
    END IF;
    v_total := v_total + v_tenant_row;

    FOR r IN
        SELECT c.relname AS tbl
          FROM pg_class c
          JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public'
           AND c.relkind = 'r'
           AND c.relname NOT IN ('invoices', 'account_erasures')
           AND EXISTS (
                 SELECT 1 FROM information_schema.columns ic
                  WHERE ic.table_schema = 'public'
                    AND ic.table_name = c.relname
                    AND ic.column_name = 'tenant_id'
               )
    LOOP
        EXECUTE format('SELECT count(*) FROM %I WHERE tenant_id = $1', r.tbl)
            INTO v_raw USING p_tenant;
        v_left := v_left + v_raw;
    END LOOP;
    IF v_left > 0 THEN
        RAISE EXCEPTION 'erasure: % row(s) still name workspace % after the purge', v_left, p_tenant;
    END IF;

    INSERT INTO account_erasures
        (tenant_id, tenant_ref, actor_ref, tenant_name, rows_deleted, tables_touched, invoices_retained)
    VALUES
        (p_tenant, p_tenant, p_actor, coalesce(v_name, ''), v_total, v_touched, v_invoices);

    RETURN jsonb_build_object(
        'status', 'erased',
        'tenant_ref', p_tenant,
        'rows_deleted', v_total,
        'tables_touched', v_touched,
        'invoices_retained', v_invoices,
        'erased_at', now()
    );
END;
$$;

-- ── 4. index the tenant on the hot paths that had no leading-tenant index ─────────────────────
DO $$
DECLARE
    t text;
    has_created boolean;
    idx text;
BEGIN
    FOR t IN
        SELECT c.relname
          FROM pg_class c
          JOIN pg_namespace ns ON ns.oid = c.relnamespace
         WHERE ns.nspname = 'public'
           AND c.relkind = 'r'
           AND EXISTS (
                 SELECT 1 FROM information_schema.columns ic
                  WHERE ic.table_schema = 'public'
                    AND ic.table_name = c.relname
                    AND ic.column_name = 'tenant_id')
           AND NOT EXISTS (
                 SELECT 1 FROM pg_index i
                  WHERE i.indrelid = c.oid
                    AND i.indnatts > 0
                    AND i.indkey[0] = (SELECT a.attnum FROM pg_attribute a
                                        WHERE a.attrelid = c.oid AND a.attname = 'tenant_id'))
         ORDER BY c.relname
    LOOP
        SELECT EXISTS (SELECT 1 FROM information_schema.columns ic
                        WHERE ic.table_schema = 'public' AND ic.table_name = t
                          AND ic.column_name = 'created_at') INTO has_created;
        idx := 'ix_' || t || '_tenant';
        IF has_created THEN
            EXECUTE format('CREATE INDEX IF NOT EXISTS %I ON public.%I (tenant_id, created_at DESC)', idx, t);
        ELSE
            EXECUTE format('CREATE INDEX IF NOT EXISTS %I ON public.%I (tenant_id)', idx, t);
        END IF;
    END LOOP;
END
$$;

-- ── 5. the app role: DML on everything it may touch, if provisioning already ran ──────────────
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_funnelswift') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO app_funnelswift;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO app_funnelswift;
        RAISE NOTICE 'rls: granted DML to app_funnelswift';
    ELSE
        RAISE NOTICE 'rls: app_funnelswift not created yet — scripts/arch/provision-app-role.sh grants it';
    END IF;
END
$$;

-- ── 6. the boot gate: refuse to leave a tenant table unprotected ──────────────────────────────
DO $$
DECLARE
    bad text;
BEGIN
    SELECT string_agg(c.relname, ', ')
      INTO bad
      FROM pg_class c
      JOIN pg_namespace ns ON ns.oid = c.relnamespace
     WHERE ns.nspname = 'public'
       AND c.relkind = 'r'
       AND c.relname <> '_sqlx_migrations'
       AND (c.relname = 'tenants'
            OR EXISTS (SELECT 1 FROM information_schema.columns ic
                        WHERE ic.table_schema = 'public' AND ic.table_name = c.relname
                          AND ic.column_name = 'tenant_id'))
       AND (c.relrowsecurity = false OR c.relforcerowsecurity = false);
    IF bad IS NOT NULL THEN
        RAISE EXCEPTION '170: these tenant tables are NOT ENABLE+FORCE RLS: %', bad;
    END IF;

    SELECT string_agg(c.relname, ', ')
      INTO bad
      FROM pg_class c
      JOIN pg_namespace ns ON ns.oid = c.relnamespace
     WHERE ns.nspname = 'public'
       AND c.relkind = 'r'
       AND c.relrowsecurity = true
       AND NOT EXISTS (SELECT 1 FROM pg_policies p
                        WHERE p.schemaname = 'public' AND p.tablename = c.relname);
    IF bad IS NOT NULL THEN
        RAISE EXCEPTION '170: these tables have RLS enabled but NO policy: %', bad;
    END IF;
    RAISE NOTICE 'rls gate: every tenant table is ENABLE+FORCE with a policy';
END
$$;
