-- 181_consolidate_page_types.sql
-- PAGE-TYPE COLLAPSE (kanban t_1175decc, David 2026-12-11): the product now has exactly three page
-- types — Bio Link, Digital Business Card, Micro Page. The retired products "Mini Funnel" and "Hero
-- Page" are STYLES a micro page can be (an offer page or a hero page), so their stored ids fold onto
-- `mini_page`.
--
-- `mini_funnel` and `hero` were canonical card types until this collapse (migration 057 mapped the
-- hyphenated `mini-funnel`/`hero-page` onto them, and `hero_page` is the legacy underscore spelling
-- of the hero type). Nothing new writes any of them any more: card_types.rs aliases every spelling to
-- `mini_page`, and the theme catalogue now ships its offer/hero templates as type `mini_page`. This
-- migration rewrites any row that still carries the old ids; their `/f/` and `/h/` URL prefixes are
-- gone — a micro page publishes at `/m/`.

UPDATE kinetic_cards
   SET template_type = 'mini_page'
 WHERE lower(btrim(template_type)) IN ('mini_funnel', 'hero', 'hero_page', 'mini-funnel', 'hero-page');
