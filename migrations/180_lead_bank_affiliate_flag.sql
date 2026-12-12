-- 180_lead_bank_affiliate_flag.sql
-- LEAD BANK (kanban t_c9efd489): the flag that turns "an approved affiliate" into "one record in the
-- lead bank, flagged", the WHO half of tag attribution, and the recruit-me system tag.
--
-- is_affiliate: a materialised boolean on the lead. It is maintained by tag_logic::sync_lead_affiliate_flag
--   at the affiliate lifecycle points (approve/reject) and by the lead write paths (create/update), and
--   it is the column the lead bank's badge, filter and overlap count read. It is an email match, not a
--   second person: the SAME email on the affiliate row and the lead row is the link, so approving an
--   affiliate never inserts a duplicate lead — it flags the one that already exists (tag_logic
--   ::ensure_affiliate_lead creates one ONLY when no lead carries that email anywhere).
--
-- tagged_by: WHO set a tag (the user account id). Completes the attribution triad the task names —
--   who (tagged_by), when (created_at), from which surface (triggered_by). NULL for programmatic arms
--   (plan_upgrade) and pre-existing rows.
--
-- "affiliate push": the system tag David applies from the mobile surface to recruit a lead who is not
--   yet an affiliate. It is a tag like any other — additive, attributable, and it fires the CoreSwift
--   cross-app tag-sync (where CoreSwift owns the campaign copy and the send). Seeded idempotently under
--   the System tenant so it is offered to every workspace's picker (is_system = true).

ALTER TABLE leads ADD COLUMN IF NOT EXISTS is_affiliate BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE tag_change_log ADD COLUMN IF NOT EXISTS tagged_by UUID;

-- The two reads the lead bank makes: the overlap count (tenant-scoped) and the affiliate filter.
CREATE INDEX IF NOT EXISTS leads_is_affiliate_idx ON leads (is_affiliate) WHERE is_affiliate = true;

-- Backfill: any existing lead whose email already matches an ACTIVE affiliate is flagged on the spot,
-- so a lead captured before this migration does not need a re-approve to show its badge.
UPDATE leads l SET is_affiliate = true
 WHERE l.email IS NOT NULL
   AND EXISTS (
       SELECT 1 FROM affiliates a
        WHERE a.is_active = true
          AND COALESCE(a.approval_status, 'active') = 'active'
          AND lower(a.email) = lower(l.email)
   );

-- Seed the recruit-me tag. Idempotent by name under the System tenant; leaves a tenant's own
-- same-named tag alone.
INSERT INTO tags (id, tenant_id, name, is_system, created_at)
SELECT gen_random_uuid(), '00000000-0000-0000-0000-000000000001', 'affiliate push', true, now()
WHERE NOT EXISTS (
    SELECT 1 FROM tags WHERE name = 'affiliate push' AND is_system = true
);
