-- 200_funnel_reward_campaign.sql — the "Claim reward" button on funnel thank-you pages too (David:
-- "wired on the thank you too"). Same single-campaign model as kinetic cards (migration 198). Also
-- adds the opener's IP to lead_reward_claims so the rate-limit can bound by IP, not just email.
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS reward_campaign_slug text;
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS reward_campaign_name text;
ALTER TABLE lead_reward_claims ADD COLUMN IF NOT EXISTS ip text;
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_ip ON lead_reward_claims (ip);
