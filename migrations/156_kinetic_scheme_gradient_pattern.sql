-- Migration 156: kinetic card colour-scheme model, gradients and patterns.
--
-- David, 2026-12-05: "whatever the branding is, configurable - monochromatic or analogous colour
-- scheme and gradients (for blending colours) and patterns or textures". The five colour columns
-- already exist and are hand-picked one at a time; this adds the SCHEME MODEL (one base colour ->
-- a derived ramp) and the surface treatments that ride on top of those colours.
--
--   scheme         '' | 'monochromatic' | 'analogous'   — how the ramp was derived (informational:
--                  the derived colours are written to the five colour columns; this records HOW).
--   base_color     the ONE colour the ramp started from (#rrggbb).
--   gradient_type  '' | 'linear' | 'radial'              — blended background, two stops.
--   gradient_from  first stop  (#rrggbb).
--   gradient_to    second stop (#rrggbb).
--   pattern        '' | 'dots' | 'grid' | 'diagonal' | 'crosshatch' | 'noise'  — low-opacity texture.
--
-- An empty string (not NULL) is the "off" value for every one of these, so COALESCE in the write
-- path and a plain read on the render path never have to special-case NULL.

ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS scheme        VARCHAR(20) NOT NULL DEFAULT '';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS base_color    VARCHAR(7)  NOT NULL DEFAULT '';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS gradient_type VARCHAR(20) NOT NULL DEFAULT '';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS gradient_from VARCHAR(7)  NOT NULL DEFAULT '';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS gradient_to   VARCHAR(7)  NOT NULL DEFAULT '';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS pattern       VARCHAR(30) NOT NULL DEFAULT '';
