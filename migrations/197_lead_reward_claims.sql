-- 197_lead_reward_claims.sql — "Claim reward" (David): a card visitor opens a reward, then the
-- IncentiveSwift lead-back webhook confirms it. A click is "opened"; only the webhook flips it to
-- "claimed". Rewards stay in IncentiveSwift — this table only tracks the hand-off.
CREATE TABLE IF NOT EXISTS lead_reward_claims (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid NOT NULL,
    card_id       uuid,
    funnel_id     uuid,
    lead_id       uuid,
    lead_email    text NOT NULL,
    campaign_slug text NOT NULL,
    campaign_name text,
    campaign_link text,
    status        text NOT NULL DEFAULT 'opened',
    opened_at     timestamptz NOT NULL DEFAULT now(),
    claimed_at    timestamptz
);
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_email ON lead_reward_claims (lead_email);
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_card ON lead_reward_claims (card_id);
CREATE INDEX IF NOT EXISTS idx_lead_reward_claims_tenant ON lead_reward_claims (tenant_id);
