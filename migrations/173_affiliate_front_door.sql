-- AFFILIATE FRONT DOOR (2026-12-11): an application a person reviews, catalogue headings whose names the
-- admin can change, and the abuse counters the programme needs. Additive throughout: existing affiliates keep
-- working because approval_status defaults to 'active'.

-- 1. Application + approval state on the affiliate record.
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS approval_status text NOT NULL DEFAULT 'active';
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS application_notes text;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS reviewed_by uuid;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS approved_at timestamptz;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS daily_manual_limit integer NOT NULL DEFAULT 25;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS total_invites_sent integer NOT NULL DEFAULT 0;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS total_bounces integer NOT NULL DEFAULT 0;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS total_spam_complaints integer NOT NULL DEFAULT 0;

-- A value nobody planned for must not be storable: the state machine is a CHECK, not an ENUM.
ALTER TABLE affiliates DROP CONSTRAINT IF EXISTS affiliates_approval_status_check;
ALTER TABLE affiliates
    ADD CONSTRAINT affiliates_approval_status_check
    CHECK (approval_status IN ('pending_approval', 'active', 'rejected', 'probation', 'suspended'));

-- 2. Catalogue headings. NOT the existing affiliate_product_groups (that one is a rate band per tenant) —
--    these are the headings in the affiliate's product list, and the NAME is data so the admin can rename
--    one without a deploy (David: nothing a customer reads lives in code).
CREATE TABLE IF NOT EXISTS affiliate_catalogue_groups (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    slug text NOT NULL UNIQUE,
    name text NOT NULL,
    sort_order integer NOT NULL DEFAULT 0,
    is_active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

INSERT INTO affiliate_catalogue_groups (slug, name, sort_order) VALUES
    ('swiftsoftware', 'SwiftSoftware Products', 10),
    ('sister',        'Sister Company Offers',  20)
ON CONFLICT (slug) DO NOTHING;

ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS catalogue_group_id uuid
    REFERENCES affiliate_catalogue_groups(id) ON DELETE SET NULL;
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS instructions_md text;
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS owed_by text;

-- Existing catalogue opens with two populated headings: the in-house flag decides which.
UPDATE affiliate_products p
   SET catalogue_group_id = g.id
  FROM affiliate_catalogue_groups g
 WHERE p.catalogue_group_id IS NULL
   AND g.slug = CASE WHEN COALESCE(p.is_third_party, false) THEN 'sister' ELSE 'swiftsoftware' END;

-- 3. The attribution window is a SETTING, not a constant (founders deal vs a 12-month deal).
--    tenant_settings key 'affiliate_attribution_months': integer text; absent or empty = lifetime.
