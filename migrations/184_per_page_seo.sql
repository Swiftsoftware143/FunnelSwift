-- 184_per_page_seo.sql
-- PER-PAGE SEO (kanban t_c2b6713d, David 2026-12-11). A customer owns the search result and the
-- share preview for EACH page — title, description, share image, hide-from-search, keywords — from
-- the editor, without touching any other page. Every column is NULL by default: an empty field is
-- NOT a value, so the renderer falls back to the page's own content (title, first line of bio,
-- the page image, the account logo, then the platform default) and an untouched page still ships
-- real <title>/<meta> tags rather than empty ones.
--
--   seo_title        the search result title (<= ~60 chars).
--   seo_description  the search result description (<= ~160 chars).
--   seo_image        the share image (og:image). May be an absolute URL or an app-relative path
--                    (the editor stores `/api/v1/public/block-image/<id>`); the renderer resolves
--                    a relative path against the page's own canonical origin.
--   seo_noindex      hide from search engines: emits robots noindex and drops the page from the
--                    sitemap. NOT NULL DEFAULT false so an untouched page stays indexable; a
--                    password- or age-gated page is ALWAYS noindex at render regardless.
--   seo_keywords     optional, low-weight; never auto-stuffed.

ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS seo_title TEXT;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS seo_description TEXT;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS seo_image TEXT;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS seo_noindex BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS seo_keywords TEXT;
