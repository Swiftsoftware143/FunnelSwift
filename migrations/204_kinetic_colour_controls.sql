-- 204_kinetic_colour_controls.sql — per-card colour controls (David, 2026-12-30).
--
-- The "Colours" panel in the card editor (Look & Feel → Colours) writes these seven columns.
-- All nullable: NULL = the card does not set it, so the page falls back to its own accent or to
-- the workspace brand palette (tenant_settings key `brand_palette`, no table here).
--   glow_a          hex   first glow colour behind the card (NULL = accent)
--   glow_b          hex   second glow colour behind the card (NULL = accent)
--   button_2_color  hex   where the main button fades to (NULL = no fade)
--   border_color    hex   outline colour of panels and rows (NULL = accent tint)
--   panel_opacity   smallint 40..100, panel see-through (40) to solid (100); NULL = default look
--   shadow          smallint 0..100, panel shadow strength; NULL = default look
--   ignore_palette  boolean NOT NULL DEFAULT false — this card opts out of the workspace palette
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS glow_a VARCHAR(7);
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS glow_b VARCHAR(7);
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS button_2_color VARCHAR(7);
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS border_color VARCHAR(7);
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS panel_opacity SMALLINT;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS shadow SMALLINT;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS ignore_palette BOOLEAN NOT NULL DEFAULT false;
