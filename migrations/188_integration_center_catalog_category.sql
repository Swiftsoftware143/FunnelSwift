-- 172_integration_center_catalog_category.sql
-- FunnelSwift: the Integration Center becomes a Global-Control-style catalogue grid (fleet rule
-- 2026-12-15, kanban t_a98bc967). Two new catalogue columns drive the grid:
--   category   - the filter chip the provider card groups under (CRM / Email / Payments / ...)
--   signup_url - "Sign up at LINK" on the card, where the provider's own sign-up is known.
-- Populated ONLY for the integrations this app ACTUALLY USES. The coming_soon rows (openai,
-- deepseek, nexweave, sam_gov, usaspending, telnyx, affiliate_payout, kinetic, ocr) stay
-- untouched: the SPA never renders a coming_soon row, so they get no category and no link.
-- The four email rows carry credential_note ("the Email Provider setting") — they are configured
-- in Settings -> Email provider, not by a Connect key, so the SPA renders them as a "configured
-- elsewhere" card (no dead Connect button), while category keeps them filterable under Email.
-- ADDITIVE + IDEMPOTENT: ADD COLUMN IF NOT EXISTS, and each UPDATE is a no-op once applied.

ALTER TABLE available_providers
    ADD COLUMN IF NOT EXISTS category text,
    ADD COLUMN IF NOT EXISTS signup_url text;

UPDATE available_providers SET category = 'CRM',                signup_url = 'https://coreswiftcrm.com' WHERE key = 'coreswift';
UPDATE available_providers SET category = 'Loyalty & Rewards',  signup_url = 'https://incentiveswift.com' WHERE key = 'incentiveswift';
UPDATE available_providers SET category = 'Payments',           signup_url = 'https://stripe.com/connect' WHERE key = 'stripe_connect';
UPDATE available_providers SET category = 'Email',              signup_url = 'https://www.mailgun.com'   WHERE key = 'mailgun';
UPDATE available_providers SET category = 'Email',              signup_url = 'https://sendgrid.com'      WHERE key = 'sendgrid';
UPDATE available_providers SET category = 'Email',              signup_url = 'https://sendiio.com'       WHERE key = 'sendiio';
UPDATE available_providers SET category = 'Email',              signup_url = NULL                        WHERE key = 'smtp';
