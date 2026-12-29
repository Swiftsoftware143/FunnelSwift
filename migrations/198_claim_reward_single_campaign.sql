-- 198_claim_reward_single_campaign.sql — David's redesign: ONE campaign per card. The owner picks
-- one IncentiveSwift campaign for the reward button; the public page shows a single button.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS reward_campaign_slug text;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS reward_campaign_name text;
