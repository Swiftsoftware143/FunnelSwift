-- 169: every plan STATES the allowance its gate enforces — `feature_limits` backfilled from the
--      plan columns, so the entitlement editor and the gates read ONE number per plan and key.
--
-- WHY (kanban t_85c88738, 2026-12-09). `resolved_limit` has always resolved a numeric entitlement
-- with the precedence `tenant override > feature_limits row > plans column`, and the admin
-- Entitlement panel writes ONLY `feature_limits`. The two stores had drifted into a partial shadow
-- of each other: measured live before this migration, `max_custom_domains` had a `feature_limits`
-- row for the AGENCY plan only (10), while the column carried capture-starter 1, kinetic-pro 1,
-- suite 3, both free tiers 0. The gate was right (it falls back to the column) but the DATA said
-- only one plan owned the feature — and the upgrade sentence, which read the column directly, had
-- no row to agree with for the plan it named. The next operator to open the panel would also have
-- seen five plans with "nothing configured" on a feature they in fact sell.
--
-- WHAT THIS DOES — nothing behavioural, by construction: it inserts a `feature_limits` row wherever
-- the plan's OWN column already holds a number, and copies that number. `resolved_limit` reads
-- `feature_limits` first, so after this migration every gate resolves exactly the value it resolved
-- before (row == column); before it, the same value came from the column. NULL columns are left
-- alone: NULL means "not configured", which the house rule treats as ALLOW (unlimited) for a
-- `feature_limits`-only key, and writing a number there would silently cap a plan.
--
-- EXISTING ROWS ARE NEVER OVERWRITTEN (`ON CONFLICT DO NOTHING`): a row that disagrees with its
-- column is an operator decision made in the panel — the row is what wins, and that is the whole
-- point of the precedence. This migration only fills gaps.
--
-- SAFE TO RE-RUN: every statement is idempotent (insert-if-absent, keyed on the unique
-- (plan_id, feature_key) constraint).
--
-- Scope is the numeric keys the gates read through `features::limit_column` — the same allowlist the
-- registry (`src/feature_registry.rs`) renders in the panel. No prices, no tiers, no new plan rows.
INSERT INTO feature_limits (id, plan_id, feature_key, limit_value, created_at)
SELECT gen_random_uuid(), p.id, k.feature_key, k.limit_value, now()
  FROM plans p
  CROSS JOIN LATERAL (
        VALUES ('max_cards',          p.max_cards),
               ('max_leads',          p.max_leads),
               ('max_tags',           p.max_tags),
               ('max_forms',          p.max_forms),
               ('max_custom_domains', p.max_custom_domains),
               ('max_team_members',   p.max_team_members),
               ('max_qr_codes',       p.max_qr_codes),
               ('max_action_buttons', p.max_action_buttons),
               ('max_ocr_scans',      p.max_ocr_scans)
       ) AS k(feature_key, limit_value)
 WHERE k.limit_value IS NOT NULL
ON CONFLICT (plan_id, feature_key) DO NOTHING;
