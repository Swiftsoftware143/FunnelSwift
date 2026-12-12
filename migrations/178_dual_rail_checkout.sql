-- 178 — TWO RAILS AT THE TILL: card at list − 5%, PayPal at list (David, 2026-12-11 · ARCHITECTURE 4.17)
--
-- Measured before this migration: `checkout_sessions` recorded ONE number (`amount`) and the
-- processor (`provider_type`). A sale could not say what the list price had been, what discount was
-- given, or which rail took the money, so a PayPal purchase at list and a card purchase at
-- list − 5% would have been indistinguishable rows — and a refund had no rail to match.
--
-- What this migration does, and why each part is load-bearing:
--   1. `checkout_sessions` gains the sale record the invoice needs: `rail` (nmi | epi | stripe |
--      paypal), `list_amount`, `discount`, and `refund_amount` + `refunded_at`. `amount` keeps its
--      meaning: WHAT WAS ACTUALLY CHARGED.
--   2. Money stays `numeric(14,4)` (the fleet's exact-decimal column type). Percentages are applied
--      at the minor unit and rounded once — never `f64`.
--   3. Existing rows are backfilled as what they were: a card sale at today's price, so its list
--      price is derived with the same arithmetic the app uses (÷ 0.95, rounded to the cent). The
--      `provider_type='link'` / `'none'` rows are NOT sales (a hosted-page hand-off and a refused
--      attempt), so they stay `rail IS NULL` — a refused attempt is not a sale and must not read as
--      one.
--   4. Invariants are enforced by the DATABASE, not by the reader:
--        * discount = list − charged          (the two numbers can never disagree)
--        * a PayPal sale takes no discount     (paypal pays list, deliberately)
--        * a refund equals what that rail charged — never the list price, never a guess.
--
-- Nothing is deleted. The money history stays append-only.

-- 1 ── THE SALE RECORD ────────────────────────────────────────────────────────────────────────────
ALTER TABLE checkout_sessions
    ADD COLUMN IF NOT EXISTS rail varchar(16),
    ADD COLUMN IF NOT EXISTS list_amount numeric(14,4),
    ADD COLUMN IF NOT EXISTS discount numeric(14,4) NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS refund_amount numeric(14,4),
    ADD COLUMN IF NOT EXISTS refunded_at timestamptz;

-- 2 ── BACKFILL: a real sale was a card sale at today's price ──────────────────────────────────────
-- A row the checkout actually charged carries provider_type = stripe (the only charged provider this
-- install ever ran). `link`/`none` are hand-offs and refusals, not sales: their rail stays NULL.
UPDATE checkout_sessions
   SET rail = provider_type
 WHERE rail IS NULL
   AND provider_type IN ('stripe', 'nmi', 'epi', 'paypal');

-- `round(amount / 0.95, 2)` is the same list the app derives (÷ 0.95 to the cent).
UPDATE checkout_sessions
   SET list_amount = round(amount / 0.95, 2)
 WHERE list_amount IS NULL
   AND amount > 0;

UPDATE checkout_sessions
   SET discount = GREATEST(list_amount - amount, 0)
 WHERE list_amount IS NOT NULL
   AND rail IS DISTINCT FROM 'paypal';

-- 3 ── THE INVARIANTS, AS DATABASE RULES ───────────────────────────────────────────────────────────
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'checkout_sessions_rail_known') THEN
        ALTER TABLE checkout_sessions
            ADD CONSTRAINT checkout_sessions_rail_known
            CHECK (rail IS NULL OR rail IN ('nmi', 'epi', 'stripe', 'paypal'));
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'checkout_sessions_pricing_adds_up') THEN
        ALTER TABLE checkout_sessions
            ADD CONSTRAINT checkout_sessions_pricing_adds_up
            CHECK (list_amount IS NULL OR (list_amount - discount = amount AND list_amount >= amount));
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'checkout_sessions_paypal_takes_no_discount') THEN
        ALTER TABLE checkout_sessions
            ADD CONSTRAINT checkout_sessions_paypal_takes_no_discount
            CHECK (rail IS DISTINCT FROM 'paypal' OR discount = 0);
    END IF;

    -- A REFUND RETURNS WHAT THAT RAIL CHARGED. The list price is never refundable on a card sale,
    -- and a refund larger than the charge is impossible by construction.
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'checkout_sessions_refund_matches_the_rail') THEN
        ALTER TABLE checkout_sessions
            ADD CONSTRAINT checkout_sessions_refund_matches_the_rail
            CHECK (refund_amount IS NULL OR refund_amount = amount);
    END IF;
END $$;

-- The reconciliation read: "what did each rail take this month, at list and after discount".
CREATE INDEX IF NOT EXISTS checkout_sessions_rail_idx
    ON checkout_sessions (rail, created_at DESC);

COMMENT ON COLUMN checkout_sessions.rail IS
    'The rail that took the money: nmi/epi/stripe = a card through our merchant account, paypal = the full-list rail. Chosen at the till, never remembered in a cookie and never defaulted to paypal. NULL on a row that was never a sale (a hosted-link hand-off or a refused attempt).';
COMMENT ON COLUMN checkout_sessions.list_amount IS
    'The list price this purchase was quoted at. list_amount - amount = the card discount given (0 on paypal).';
COMMENT ON COLUMN checkout_sessions.discount IS
    'The card discount actually given: 5% off list, i.e. list - charged. Always 0 on the paypal rail.';
COMMENT ON COLUMN checkout_sessions.refund_amount IS
    'Set when the sale is refunded: ALWAYS equals amount — a refund returns what that rail charged, never the list price.';
