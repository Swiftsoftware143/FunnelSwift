-- 194_erase_tenant_single_overload.sql — the ONE workspace purge, ONE definition (kanban t_7314eb9e).
--
-- WHY: two `funnelswift_erase_tenant` overloads came to coexist and made the handler's 2-arg call
-- ambiguous, so the production "delete my data" door (POST /api/v1/auth/erase-data) 500s:
--   * migration 144 DROPPED the 2-arg and created the 3-arg `(uuid, uuid, text DEFAULT 'owner-request')`
--     so the closure timer could record a reason; that body INSERTs into account_erasures WITHOUT
--     `tenant_id`.
--   * migration 170 then re-created the 2-arg `(uuid, uuid)` WITHOUT dropping the 3-arg, because its
--     body needed to carry `account_erasures.tenant_id` (NOT NULL since migration 170's 1a).
-- The result: `SELECT funnelswift_erase_tenant($1, $2)` (auth::handlers::erase_data) saw TWO
-- candidates and PostgreSQL refused with "function funnelswift_erase_tenant(uuid, uuid) is not unique".
--
-- Both doors must keep working: the handler calls the 2-arg form, and ops/closure_erasure.py calls the
-- 3-arg form (`funnelswift_erase_tenant(tenant, NULL, 'closure-Nd')`). So this file drops BOTH
-- overloads and reinstates ONE function — the reason argument defaulted — whose body carries BOTH of
-- the later fixes: migration 170's `tenant_id` on the audit row AND migration 144's `reason` column.
-- A 2-arg call and a 3-arg call both resolve to this single definition.

DROP FUNCTION IF EXISTS funnelswift_erase_tenant(uuid, uuid);
DROP FUNCTION IF EXISTS funnelswift_erase_tenant(uuid, uuid, text);

CREATE FUNCTION funnelswift_erase_tenant(
    p_tenant uuid,
    p_actor uuid DEFAULT NULL,
    p_reason text DEFAULT 'owner-request'
)
RETURNS jsonb
LANGUAGE plpgsql
AS $$
DECLARE
    v_name       text := '';
    v_invoices   integer := 0;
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

    -- KEEP the billing documents, detached from the workspace that is about to disappear.
    UPDATE invoices SET tenant_id = NULL WHERE tenant_id = p_tenant;
    GET DIAGNOSTICS v_invoices = ROW_COUNT;

    -- Purge every table the CATALOGUE says carries this tenant, child-first by retry.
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
                -- A child this pass could not delete first; the next pass takes it.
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

    -- The workspace row itself: CASCADEs whatever hung off it without a tenant_id column.
    DELETE FROM tenants WHERE id = p_tenant;
    GET DIAGNOSTICS v_tenant_row = ROW_COUNT;
    IF v_tenant_row = 0 THEN
        RAISE EXCEPTION 'erasure: workspace % vanished mid-purge', p_tenant;
    END IF;
    v_total := v_total + v_tenant_row;

    -- PROVE the purge, do not assume it: no row anywhere may still name the workspace.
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
        (tenant_id, tenant_ref, actor_ref, tenant_name, rows_deleted, tables_touched, invoices_retained, reason)
    VALUES
        (p_tenant, p_tenant, p_actor, coalesce(v_name, ''), v_total, v_touched, v_invoices,
         coalesce(NULLIF(btrim(p_reason), ''), 'owner-request'));

    RETURN jsonb_build_object(
        'status', 'erased',
        'tenant_ref', p_tenant,
        'rows_deleted', v_total,
        'tables_touched', v_touched,
        'invoices_retained', v_invoices,
        'reason', coalesce(NULLIF(btrim(p_reason), ''), 'owner-request'),
        'erased_at', now()
    );
END;
$$;

COMMENT ON FUNCTION funnelswift_erase_tenant(uuid, uuid, text) IS
  'The one workspace purge (fleet standard §4). Invoices are DETACHED and kept; every other tenant row is deleted; refuses to report success while a row still names the workspace. p_actor is NULL for an automatic closure erasure; p_reason records owner-request vs closure-Nd.';
