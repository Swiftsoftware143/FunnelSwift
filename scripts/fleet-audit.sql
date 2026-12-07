-- fleet-audit.sql — mechanical compliance report for ARCHITECTURE.md v1
-- Usage: psql "$DATABASE_URL" -f /opt/swift/scripts/fleet-audit.sql
-- Read-only. Catalog only. Every section prints a count and the first 8 offenders, so a red line
-- names something you can open rather than a number nobody can act on.
\pset pager off
\echo '=== 1. TABLES WITHOUT tenant_id (tables that look tenant-scoped)'
WITH t AS (
  SELECT c.relname
  FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
  WHERE n.nspname='public' AND c.relkind='r'
    AND EXISTS (SELECT 1 FROM information_schema.columns x
                WHERE x.table_schema='public' AND x.table_name=c.relname AND x.column_name='id')
    AND NOT EXISTS (SELECT 1 FROM information_schema.columns x
                WHERE x.table_schema='public' AND x.table_name=c.relname AND x.column_name='tenant_id')
)
SELECT count(*) AS offenders, string_agg(relname, ', ' ORDER BY relname) FILTER (WHERE rn<=8) AS sample
FROM (SELECT relname, row_number() OVER (ORDER BY relname) rn FROM t) s;

\echo '=== 2. tenant_id NULLABLE'
SELECT count(*) AS offenders, string_agg(table_name, ', ' ORDER BY table_name) AS sample
FROM information_schema.columns
WHERE table_schema='public' AND column_name='tenant_id' AND is_nullable='YES';

\echo '=== 3. TIMESTAMP WITHOUT TIME ZONE columns'
SELECT count(*) AS offenders, string_agg(table_name||'.'||column_name, ', ' ORDER BY table_name, column_name) AS sample
FROM (SELECT table_name, column_name, row_number() OVER (ORDER BY table_name, column_name) rn
      FROM information_schema.columns
      WHERE table_schema='public' AND data_type='timestamp without time zone') s
WHERE rn<=8;

\echo '=== 4. MONEY AS float8 / real (drift risk)'
SELECT count(*) AS offenders, string_agg(table_name||'.'||column_name, ', ') AS sample
FROM information_schema.columns
WHERE table_schema='public' AND data_type IN ('double precision','real')
  AND (column_name ~* '(price|amount|total|fee|rate|cost|revenue|commission|balance|credit|cents)');

\echo '=== 5. NUMERIC money not scale 4'
SELECT count(*) AS offenders, string_agg(table_name||'.'||column_name||'('||numeric_precision||','||numeric_scale||')', ', ') AS sample
FROM information_schema.columns
WHERE table_schema='public' AND data_type='numeric'
  AND (column_name ~* '(price|amount|total|fee|cost|revenue|commission|balance|credit)')
  AND coalesce(numeric_scale,-1) <> 4;

\echo '=== 6. RLS NOT ENABLED (tenant tables)'
SELECT count(*) AS offenders, string_agg(relname, ', ' ORDER BY relname) FILTER (WHERE rn<=8) AS sample
FROM (SELECT c.relname, row_number() OVER (ORDER BY c.relname) rn
      FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
      WHERE n.nspname='public' AND c.relkind='r' AND c.relrowsecurity=false
        AND EXISTS (SELECT 1 FROM information_schema.columns x
                    WHERE x.table_schema='public' AND x.table_name=c.relname AND x.column_name='tenant_id')) s;

\echo '=== 7. FK ON DELETE CASCADE'
SELECT count(*) AS offenders, string_agg(conrelid::regclass||'->'||confrelid::regclass, ', ') FILTER (WHERE rn<=8) AS sample
FROM (SELECT conrelid, confrelid, row_number() OVER (ORDER BY conrelid::regclass::text) rn
      FROM pg_constraint WHERE contype='f' AND confdeltype='c') s;

\echo '=== 8. JSONB columns (allowed only in version bodies / integration config)'
SELECT count(*) AS offenders, string_agg(table_name||'.'||column_name, ', ') AS sample
FROM information_schema.columns
WHERE table_schema='public' AND data_type='jsonb';

\echo '=== 9. INDEXES ON TENANT TABLES NOT LEADING WITH tenant_id (excluding PK/unique on id)'
SELECT count(*) AS offenders, string_agg(indexname, ', ') FILTER (WHERE rn<=8) AS sample
FROM (
  SELECT i.indexrelid::regclass::text AS indexname,
         row_number() OVER (ORDER BY i.indexrelid::regclass::text) rn
  FROM pg_index i
  JOIN pg_class t ON t.oid=i.indrelid
  JOIN pg_namespace n ON n.oid=t.relnamespace
  WHERE n.nspname='public' AND t.relkind='r'
    AND EXISTS (SELECT 1 FROM information_schema.columns x
                WHERE x.table_schema='public' AND x.table_name=t.relname AND x.column_name='tenant_id')
    AND coalesce((SELECT a.attname FROM pg_attribute a
                  WHERE a.attrelid=t.oid AND a.attnum=(i.indkey::int2[])[0]), '') <> 'tenant_id'
    AND NOT i.indisprimary
    AND NOT (i.indisunique AND coalesce((SELECT a.attname FROM pg_attribute a
                  WHERE a.attrelid=t.oid AND a.attnum=(i.indkey::int2[])[0]), '')='id')
) s;

\echo '=== 10. MIGRATION LEDGER'
SELECT count(*) AS applied,
       coalesce(max(version)::text,'none') AS highest,
       (SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name='_sqlx_migrations') AS has_ledger
FROM _sqlx_migrations;

\echo '=== 11. APP ROLE / RLS BYPASS'
SELECT rolname, rolsuper, rolbypassrls
FROM pg_roles WHERE rolname = current_user;
