-- 197_lead_reward_claims.sql — "Claim reward" (David): a funnel lead claims an IncentiveSwift reward.
-- One row per claim, keyed on the lead's email (the join key for the cross-app lead-back webhook).
CREATE TABLE IF NOT EXISTS lead_reward_claims (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid NOT NULL,
    funnel_id     uuid,
    lead_id       uuid,
    lead_email    text NOT NULL,
    campaign_slug text NOT NULL,
    campaign_name text,
    campaign_link text,
    claimed_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_email ON lead_reward_claims (lead_email);
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_tenant ON lead_reward_claims (tenant_id);
