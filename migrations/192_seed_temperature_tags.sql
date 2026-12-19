-- Migration 192: seed the shared temperature tags (hot / warm / cold) as SYSTEM tags.
--
-- David 2026-12-19 (kanban t_1ba76eeb): "hot" is a DEFAULT tag that pops up in EVERY account in
-- BOTH FunnelSwift and CoreSwift, with "warm" and "cold" as the standard companions. The same
-- three names seeded here are seeded in CoreSwift so the standard tags sync 1:1 BY NAME across the
-- connection — no manual mapping.
--
-- In FunnelSwift the mechanism is `tags.is_system = true` under the System tenant
-- (00000000-0000-0000-0000-000000000001): the tag picker loads `WHERE tenant_id = $1 OR
-- is_system = true` (src/handlers/tag_handler.rs), so a system tag appears in every workspace's
-- picker without a per-account row. That is exactly "a default tag in everybody's account".
--
-- Idempotent: every statement is a guarded INSERT, so the runner may re-execute it on any boot.

-- ── 0. The System tenant is the documented home (043 header, 067 header, 115 body) ─────────────
INSERT INTO tenants (id, name, slug)
SELECT '00000000-0000-0000-0000-000000000001', 'System', 'system'
WHERE NOT EXISTS (SELECT 1 FROM tenants WHERE id = '00000000-0000-0000-0000-000000000001');

-- ── 1. The three temperature tags, under the System tenant, `is_system = true` ─────────────────
-- Colours follow the temperature axis: hot = red, warm = amber, cold = blue.
INSERT INTO tags (id, tenant_id, name, color, is_system)
SELECT gen_random_uuid(), '00000000-0000-0000-0000-000000000001', v.name, v.color, true
FROM (VALUES
        ('hot',  '#dc2626'),
        ('warm', '#f59e0b'),
        ('cold', '#3b82f6')
     ) AS v(name, color)
WHERE NOT EXISTS (SELECT 1 FROM tags t WHERE t.name = v.name AND t.is_system = true);
