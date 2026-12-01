-- FunnelSwift — a real monthly commission cap, on the surface that replaced the dead tier form.
-- History: 5a048f6 removed a 'Monthly Cap ($)' box from the Affiliate Tiers form because no column
-- existed and every value was discarded; 093 dropped affiliate_tiers entirely (read by nothing on the
-- money path) and 094 replaced it with affiliate_rate_bands, the successor of that form. David,
-- 2026-12-01: "BUILD IT FOR REAL ... the excess carries or is forfeited — pick the behaviour that
-- cannot silently lose the affiliate's money." This is CARRY, and it is enforced at payout time.
--
-- NULL = uncapped. The column is added nullable with no backfill, so every existing band stays
-- uncapped and today's payouts behave exactly as they do now until an operator sets a number.
ALTER TABLE affiliate_rate_bands
    ADD COLUMN IF NOT EXISTS monthly_commission_cap numeric(12,2);

ALTER TABLE affiliate_rate_bands
    DROP CONSTRAINT IF EXISTS affiliate_rate_bands_monthly_cap_nonneg;
ALTER TABLE affiliate_rate_bands
    ADD CONSTRAINT affiliate_rate_bands_monthly_cap_nonneg
    CHECK (monthly_commission_cap IS NULL OR monthly_commission_cap >= 0);

-- The cap is read at payout time for one affiliate's user id, and the month's paid total is summed
-- per affiliate. Both are advisory-safe indexes, not constraints.
CREATE INDEX IF NOT EXISTS idx_affiliate_payouts_paid_month
    ON affiliate_payouts (affiliate_user_id, paid_at)
    WHERE status = 'paid';
