-- Migration 193: retire the seeded "cold" lead-temperature system tag (David, 2026-12-20).
--
-- David's correction: "No cold tag is not even necessary since the software for warm and hot
-- leads and if it's not tagged for hot then it's automatically warm."
--
-- Migration 192 (2026-12-19) seeded three system temperature tags — hot, warm, cold — under the
-- System tenant (`tags.is_system = true`), so every workspace's picker showed all three. Cold is
-- retired: WARM IS THE DEFAULT and `hot` is the one temperature tag a lead carries. This migration:
--
--   1. deletes the seeded `cold` system tag row (the one 192 created under the System tenant);
--   2. strips the retired word `cold` from any lead's `tags` array, so no lead keeps carrying it
--      once the vocabulary is hot/warm only.
--
-- Idempotent: a replay deletes nothing and strips nothing.
-- A tenant-made tag called "cold" is untouched — this retires the default, not the word.

DELETE FROM tags
 WHERE lower(btrim(name)) = 'cold'
   AND is_system = true;

UPDATE leads
   SET tags = (
        SELECT COALESCE(jsonb_agg(to_jsonb(elem)), '[]'::jsonb)
          FROM jsonb_array_elements_text(leads.tags) AS elem
         WHERE lower(btrim(elem)) <> 'cold'
   )
 WHERE EXISTS (
        SELECT 1
          FROM jsonb_array_elements_text(leads.tags) AS elem
         WHERE lower(btrim(elem)) = 'cold'
   );
