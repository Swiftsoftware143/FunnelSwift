-- AFFILIATE OFFER SHELVES (2026-12-12, kanban t_ef7052c9): a catalogue row becomes a real OFFER —
-- a lifecycle, a commission SHAPE (percentage or flat), a currency, a hold and a per-offer attribution
-- window — and the shelf it appears on is DECIDED by who sells it (`product_origin`), never by a
-- hardcoded list. David's rule: a third-party offer is DATA, so adding one or moving it between
-- shelves is an admin edit, not a deploy.
--
-- Additive throughout: every existing row keeps the behaviour it has today (an active product is
-- live, and an in-house row is paid as a percentage of the recorded sale).

-- ── 1. Lifecycle ────────────────────────────────────────────────────────────────────────────────
-- There was no `status` at all; the only lifecycle flag was `is_active`, which the attribution
-- readers use as a machine key. `status` is the human lifecycle the panel shows
-- (draft | live | paused | ended); `is_active` stays the machine flag so migration 055's readers keep
-- resolving exactly what they resolved before. The handlers keep the two in step (one writer).
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS status text;
UPDATE affiliate_products
   SET status = CASE WHEN COALESCE(is_active, true) THEN 'live' ELSE 'ended' END
 WHERE status IS NULL;
ALTER TABLE affiliate_products ALTER COLUMN status SET DEFAULT 'draft';
ALTER TABLE affiliate_products ALTER COLUMN status SET NOT NULL;
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_status_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_status_check
    CHECK (status IN ('draft', 'live', 'paused', 'ended'));

-- ONE lifecycle for EVERY writer, not just the panel: `status` and `is_active` are the same state in
-- two vocabularies (humans read status; the attribution readers resolve is_active). A writer that
-- changes one moves the other, so a plan-sync INSERT or a raw retire cannot leave "draft" on a
-- promotable row, or "live" on a retired one.
CREATE OR REPLACE FUNCTION affiliate_products_lifecycle() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.status = 'draft' AND COALESCE(NEW.is_active, false) THEN
            NEW.status := 'live';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status THEN
        NEW.is_active := (NEW.status = 'live');
    ELSIF NEW.is_active IS DISTINCT FROM OLD.is_active THEN
        IF NEW.is_active THEN
            NEW.status := 'live';
        ELSIF OLD.status = 'live' THEN
            NEW.status := 'paused';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_affiliate_products_lifecycle ON affiliate_products;
CREATE TRIGGER trg_affiliate_products_lifecycle
    BEFORE INSERT OR UPDATE ON affiliate_products
    FOR EACH ROW EXECUTE FUNCTION affiliate_products_lifecycle();

-- ── 2. How the offer pays ──────────────────────────────────────────────────────────────────────
-- Percentage OR flat amount, in a stated currency. A flat offer pays the same whatever the sale was;
-- that is what a partner service often negotiates, so the money path has to honour it (commission.rs).
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS commission_type text NOT NULL DEFAULT 'percentage';
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_commission_type_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_commission_type_check
    CHECK (commission_type IN ('percentage', 'flat'));
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS flat_commission_amount numeric(14,4);
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS currency text NOT NULL DEFAULT 'USD';
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_currency_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_currency_check
    CHECK (currency ~ '^[A-Z]{3}$');

-- Hold: days a recorded commission sits before it clears. Per-offer, because a service sale settles
-- differently from a software subscription.
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS hold_days integer NOT NULL DEFAULT 30;
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_hold_days_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_hold_days_check
    CHECK (hold_days >= 0);

-- Attribution window per OFFER (migration 173 made the window a tenant setting; an offer can differ:
-- a partner's contract may be 6 months while the software is lifetime). NULL = lifetime, which is
-- what every existing row gets, so nothing that pays today stops paying.
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS attribution_window_months integer;
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_attribution_window_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_attribution_window_check
    CHECK (attribution_window_months IS NULL OR attribution_window_months > 0);

-- The partner-facing facts an affiliate needs before promoting: how they get paid, whom to ask, and
-- the (optional) parameter the partner's own site reads when it sees a tracked visit.
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS payout_method_note text;
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS partner_contact text;
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS tracking_template text;

-- ── 3. WHO SELLS IT is ONE column ──────────────────────────────────────────────────────────────
-- `product_origin` is GENERATED from `is_third_party`, so the classification and its label can never
-- disagree, and flipping an offer between shelves is the admin edit the panel already offers (the
-- Third Party select) — never a deploy, never a code list.
ALTER TABLE affiliate_products ADD COLUMN IF NOT EXISTS product_origin text
    GENERATED ALWAYS AS (CASE WHEN COALESCE(is_third_party, false) THEN 'third_party' ELSE 'in_house' END) STORED;

-- ── 4. The shelf HEADING is data, and the shelf a row sits on FOLLOWS its classification ─────────
-- Migration 173 seeded two headings; renaming one is an UPDATE, which is why the wording change below
-- needs no deploy and no migration of its own.
UPDATE affiliate_catalogue_groups SET name = 'Official in-house software', updated_at = now()
 WHERE slug = 'swiftsoftware';
UPDATE affiliate_catalogue_groups SET name = 'Verified partner offers', updated_at = now()
 WHERE slug = 'sister';

-- The mirror that CANNOT drift: catalogue_group_id is written from is_third_party on every write that
-- touches the classification, so "which shelf" has exactly one answer.
CREATE OR REPLACE FUNCTION affiliate_products_set_shelf() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    SELECT g.id INTO NEW.catalogue_group_id
      FROM affiliate_catalogue_groups g
     WHERE g.slug = CASE WHEN COALESCE(NEW.is_third_party, false) THEN 'sister' ELSE 'swiftsoftware' END;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS trg_affiliate_products_shelf ON affiliate_products;
CREATE TRIGGER trg_affiliate_products_shelf
    BEFORE INSERT OR UPDATE OF is_third_party ON affiliate_products
    FOR EACH ROW EXECUTE FUNCTION affiliate_products_set_shelf();

UPDATE affiliate_products p
   SET catalogue_group_id = g.id
  FROM affiliate_catalogue_groups g
 WHERE g.slug = CASE WHEN COALESCE(p.is_third_party, false) THEN 'sister' ELSE 'swiftsoftware' END
   AND p.catalogue_group_id IS DISTINCT FROM g.id;

-- ── 5. THE LIVE GATE (database side) ───────────────────────────────────────────────────────────
-- No third-party offer goes live without a real http(s) destination, and no offer of any kind goes
-- live without a commission value. In-house rows stay promotable: their destination is the app itself
-- (a deliberately NULL url is not a missing field there) and their commission comes from the product
-- or its plan. The handler answers the same rule with a sentence before this fires; this constraint is
-- what makes it true for every other door, including psql.
ALTER TABLE affiliate_products DROP CONSTRAINT IF EXISTS affiliate_products_live_offer_check;
ALTER TABLE affiliate_products ADD CONSTRAINT affiliate_products_live_offer_check CHECK (
    status <> 'live' OR (
        (
            COALESCE(is_third_party, false) = false
            OR (url IS NOT NULL AND btrim(url) <> '' AND url ~* '^https?://[^[:space:]]+$')
        )
        AND (
            (commission_type = 'percentage' AND COALESCE(default_commission_rate, 0) > 0)
            OR (commission_type = 'flat' AND COALESCE(flat_commission_amount, 0) > 0)
        )
    )
);

-- ── 6. TWO BOOKS, ONE LEDGER TABLE ────────────────────────────────────────────────────────────
-- The card's decision, recorded: the book a commission belongs to is DERIVED from the offer it pays
-- on (`product_id` → product_origin) rather than stored a second time on the commission. One money
-- truth, two read models. A commission with no product (organic) books as in-house.
CREATE OR REPLACE VIEW affiliate_commissions_in_house WITH (security_invoker = true) AS
SELECT c.*
  FROM affiliate_commissions c
  LEFT JOIN affiliate_products p ON p.id = c.product_id
 WHERE COALESCE(p.product_origin, 'in_house') = 'in_house';

CREATE OR REPLACE VIEW affiliate_commissions_third_party WITH (security_invoker = true) AS
SELECT c.*
  FROM affiliate_commissions c
  JOIN affiliate_products p ON p.id = c.product_id
 WHERE p.product_origin = 'third_party';

-- ── 7. DATA: ADASwift is sold by SwiftImpact Solutions ────────────────────────────────────────
-- It moves to the partner shelf and the partner book because of WHO SELLS IT, not because it lacks an
-- integration: it keeps its `source_app` and `is_active`, which are the keys migration 055 and both
-- attribution readers resolve (`source_app='adaswift' AND is_active`). Losing either would land
-- affiliate money with product_id NULL — the exact defect 055 was written to fix.
--
-- The tracking template is deliberately left NULL: ADASwift's own site does not read a parameter we
-- can name today, so the copied link is the real destination and the partner reports the sale against
-- the affiliate's code. When SwiftImpact confirms its parameter, that is an admin edit to this row.
UPDATE affiliate_products
   SET owner_name = 'SwiftImpact Solutions',
       product_type = 'service',
       is_third_party = true,
       status = 'live',
       url = 'https://adaswift.com/',
       commission_type = 'percentage',
       currency = 'USD',
       hold_days = 30,
       attribution_window_months = 12,
       payout_method_note = 'Paid with your other commissions by the programme''s payout run once the 30-day hold clears; SwiftImpact Solutions funds its own offers.',
       partner_contact = 'SwiftImpact Solutions LLC — https://app.adaswift.com/contact.html',
       instructions_md = 'ADASwift is an ADA-compliance service sold by SwiftImpact Solutions LLC, not by SwiftSoftware. Share your tracked link and ask the business to quote your affiliate code when they contact SwiftImpact, so the sale is recorded against you. You earn 20% of the recorded sale amount, held 30 days before it clears. Describe ADASwift as a compliance service and do not promise a specific audit result — SwiftImpact assesses every site.',
       updated_at = now()
 WHERE source_app = 'adaswift'
   AND COALESCE(is_active, true)
   AND name = 'ADASwift Free';
