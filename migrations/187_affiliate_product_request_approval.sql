-- AFFILIATE PRODUCT REQUEST + APPROVAL (2026-12-14): a product selection is no longer a write the
-- affiliate makes and instantly gets. It becomes a REQUEST that is either auto-approved or held
-- pending until an admin approves, with a programme-wide auto-approve toggle. Additive throughout:
-- existing rows keep working because `status` defaults to 'approved'.
--
-- We EXTEND `affiliate_selections` (do not add a request table): a selection already names the
-- affiliate, product and code, and the picker already joins it for the `selected` flag — a second
-- table would split "what I asked for" from "what I promote" across two rows for no gain. The three
-- new columns carry the request state on the one row that already exists.

ALTER TABLE affiliate_selections
    ADD COLUMN IF NOT EXISTS status text NOT NULL DEFAULT 'approved';
ALTER TABLE affiliate_selections
    ADD COLUMN IF NOT EXISTS reviewed_by uuid;
ALTER TABLE affiliate_selections
    ADD COLUMN IF NOT EXISTS decided_at timestamptz;
ALTER TABLE affiliate_selections
    ADD COLUMN IF NOT EXISTS requested_at timestamptz NOT NULL DEFAULT now();

-- A value nobody planned for must not be storable: the state machine is a CHECK, not an ENUM.
ALTER TABLE affiliate_selections DROP CONSTRAINT IF EXISTS affiliate_selections_status_check;
ALTER TABLE affiliate_selections
    ADD CONSTRAINT affiliate_selections_status_check
    CHECK (status IN ('pending', 'approved', 'rejected'));

-- The auto-approve toggle is a programme-wide (platform) setting, the same store as the attribution
-- window. Key 'affiliate_product_approval', value {"auto_approve": bool}. Absent = auto-approve ON,
-- so an existing affiliate who picks products keeps the instant behaviour until the admin flips it.
