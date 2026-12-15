-- 190 — custom code (header / footer / body) per kinetic card, for third-party widget embeds
-- (a chatbot or an ADA widget, both <script> tags). kanban t_7c3a96d3, David 2026-12-15.
--
-- SCRIPTS ARE ALLOWED: the code is stored VERBATIM (never sanitised) — the driving use case is a JS
-- embed, so escaping/sanitising it away would break the widget. The security boundary is the RENDER,
-- not storage: the code renders ONLY inside an isolated <iframe sandbox> on the card page, and only
-- when BOTH gates pass server-side —
--   (1) the plan grants the `custom_code` feature flag (paid Kinetic tiers), AND
--   (2) the card is served on the tenant's VERIFIED custom domain (never a *.kntcrd.com subdomain,
--       never the shared funnelswift redirect host) — so any malicious script is confined to the
--       customer's own domain and cannot reach FunnelSwift's host, other cards, or other tenants.
-- On the fallback (subdomain/shared host) the code is NEITHER rendered NOR dropped — it stays stored
-- and the editor explains why it is not visible there.

-- 1. The three nullable code columns.
ALTER TABLE kinetic_cards
    ADD COLUMN IF NOT EXISTS header_code TEXT,
    ADD COLUMN IF NOT EXISTS footer_code TEXT,
    ADD COLUMN IF NOT EXISTS body_code TEXT;

-- 2. The paid Kinetic tiers grant the flag (the SAME tiering as `premium_themes` — a Kinetic card
--    feature — migration 044). Free plans keep the key absent (= the gate refuses). Idempotent.
UPDATE plans
   SET features = COALESCE(features, '{}'::jsonb) || jsonb_build_object('custom_code', true),
       updated_at = now()
 WHERE name IN ('Kinetic Pro', 'Suite', 'Agency / Scale');
