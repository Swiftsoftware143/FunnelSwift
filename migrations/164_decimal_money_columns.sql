-- Migration 164: widen every money column to numeric(14,4) so a 3- and 4-decimal rate or amount
-- survives exactly (the exact-decimal money change, kanban money-column migration).
--
-- WHY
--
-- The money columns were split across three shapes - double precision (plans.price,
-- plans.annual_price), numeric(x,2) (most rates and amounts) and unconstrained numeric
-- (affiliate_plan_movements.from_price/to_price, affiliate_rate_bands.rate). double precision is a
-- float: a value like 12.345 is only ever an approximation, and the rest cap at 2 decimals, so a
-- 12.345 rate could not even be STORED. The Rust side now reads and writes these columns as
-- rust_decimal::Decimal (no f64 on the money path), and the column type must match: numeric(14,4)
-- holds up to 14 significant digits with 4 decimals, exact.
--
-- A dry run on a scratch copy of the live database proved this file is EXACT: all 21 columns
-- converted, the per-column SUM delta 0.0000, no row changed in value (deleg_5012a501). The one
-- required companion change is handled here too: the trigger that keeps a plan-derived product's
-- rate equal to its plan reads plans.commission_rate into a local `numeric(5,2)`, which would
-- round any 3- or 4-decimal plan rate the moment a product is inserted or edited. The trigger is
-- dropped around the ALTERs and recreated identically, and the function's local is widened to
-- numeric(14,4) so the guard itself no longer truncates.
--
-- NO SEMICOLONS IN THIS HEADER (the deploy staging path splits on the statement separator).

-- 1. Drop the guard before the ALTERs so the function's numeric(5,2) local can never observe a
--    3- or 4-decimal plan rate mid-migration, and so the ALTERs are not shadowed by the trigger.
DROP TRIGGER IF EXISTS trg_plan_derived_product_rate ON public.affiliate_products;

-- 2. The 21 columns, widened in place with no value change (round to 4 decimals is a no-op for
--    everything already at <= 2 decimals and recovers the exact 3- or 4-decimal intent otherwise).
ALTER TABLE plans ALTER COLUMN price TYPE numeric(14,4) USING round(price::numeric, 4);
ALTER TABLE plans ALTER COLUMN annual_price TYPE numeric(14,4) USING round(annual_price::numeric, 4);
ALTER TABLE plans ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);

ALTER TABLE affiliates ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);
ALTER TABLE affiliates ALTER COLUMN override_commission_rate TYPE numeric(14,4) USING round(override_commission_rate::numeric, 4);

ALTER TABLE affiliate_commissions ALTER COLUMN amount TYPE numeric(14,4) USING round(amount::numeric, 4);
ALTER TABLE affiliate_links ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);
ALTER TABLE affiliate_payouts ALTER COLUMN amount TYPE numeric(14,4) USING round(amount::numeric, 4);

ALTER TABLE affiliate_plan_movements ALTER COLUMN from_price TYPE numeric(14,4) USING round(from_price::numeric, 4);
ALTER TABLE affiliate_plan_movements ALTER COLUMN to_price TYPE numeric(14,4) USING round(to_price::numeric, 4);

ALTER TABLE affiliate_product_groups ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);

ALTER TABLE affiliate_products ALTER COLUMN price TYPE numeric(14,4) USING round(price::numeric, 4);
ALTER TABLE affiliate_products ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);
ALTER TABLE affiliate_products ALTER COLUMN default_commission_rate TYPE numeric(14,4) USING round(default_commission_rate::numeric, 4);

ALTER TABLE affiliate_rate_bands ALTER COLUMN rate TYPE numeric(14,4) USING round(rate::numeric, 4);
ALTER TABLE affiliate_rate_bands ALTER COLUMN monthly_commission_cap TYPE numeric(14,4) USING round(monthly_commission_cap::numeric, 4);

ALTER TABLE affiliate_users ALTER COLUMN commission_rate TYPE numeric(14,4) USING round(commission_rate::numeric, 4);
ALTER TABLE affiliate_users ALTER COLUMN total_earned TYPE numeric(14,4) USING round(total_earned::numeric, 4);
ALTER TABLE affiliate_users ALTER COLUMN total_paid TYPE numeric(14,4) USING round(total_paid::numeric, 4);

ALTER TABLE checkout_sessions ALTER COLUMN amount TYPE numeric(14,4) USING round(amount::numeric, 4);
ALTER TABLE invoices ALTER COLUMN amount TYPE numeric(14,4) USING round(amount::numeric, 4);

-- 3. Widen the trigger function's local so the guard itself no longer truncates a 3- or 4-decimal
--    plan rate. Body is byte-identical to migration 083 except the local's type.
CREATE OR REPLACE FUNCTION public.enforce_plan_derived_product_rate()
 RETURNS trigger
 LANGUAGE plpgsql
AS $function$
    DECLARE
        plan_rate numeric(14,4);
        plan_name text;
    BEGIN
        IF NEW.plan_id IS NULL THEN
            RETURN NEW;
        END IF;
        SELECT p.commission_rate, p.name INTO plan_rate, plan_name
          FROM plans p WHERE p.id = NEW.plan_id;
        -- No plan row (unreachable behind the plan_id FK, which is ON DELETE SET NULL) or a plan with
        -- no rate: the database has no opinion about a value it cannot derive.
        IF plan_rate IS NULL THEN
            RETURN NEW;
        END IF;
        IF NEW.default_commission_rate IS NOT DISTINCT FROM plan_rate THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION USING
            ERRCODE = 'SW001',
            MESSAGE = format(
                'the commission rate on affiliate product "%s" comes from its plan "%s" (%s%%) - '
                'this product mirrors its plan and has no rate of its own, so edit the plan to change '
                'the rate',
                coalesce(NEW.name, NEW.id::text), coalesce(plan_name, 'unknown'), plan_rate),
            HINT = 'DECISION t_92bd5eb6, enforced by migration 083 (kanban t_5c2a9bde).';
    END;
    $function$;

-- 4. Recreate the guard, identical to migration 083's trigger definition.
CREATE TRIGGER trg_plan_derived_product_rate BEFORE INSERT OR UPDATE OF default_commission_rate, plan_id ON public.affiliate_products FOR EACH ROW EXECUTE FUNCTION enforce_plan_derived_product_rate();
