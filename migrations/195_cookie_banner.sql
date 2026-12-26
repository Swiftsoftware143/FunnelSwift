-- 195 — per-card cookie consent banner (kanban t_8ed82814, David 2026-12-26).
--
-- A creator turns a cookie banner ON per kinetic card, and may supply a privacy-policy link URL
-- the banner shows. When ON, the card's public page renders a full-width banner fixed to the
-- bottom (Accept + Decline, ADA-accessible) and remembers the visitor's choice per card/tenant in
-- localStorage — one card's toggle or choice never affects another card or tenant.
--
-- The banner WORDING is resolved at runtime from the account's Legal Library `cookie_consent` doc
-- (item override -> user override -> account default -> sample), never copied into the card row;
-- the privacy link falls back to the account's shared privacy page when the field is blank.

ALTER TABLE kinetic_cards
    ADD COLUMN IF NOT EXISTS cookie_banner_enabled BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS cookie_banner_privacy_url TEXT;
