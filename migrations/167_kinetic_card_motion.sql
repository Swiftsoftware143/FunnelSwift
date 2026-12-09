-- Per-card MOTION setting (kanban t_c0327f61, David 2026-12-08).
--
-- The kinetic card page carried motion that every visitor got: a fade-in, a pulsing avatar and
-- 0.2s hover transitions. The owner now chooses how much movement their own page makes, and the
-- choice is DATA on the card, so switching it needs no deploy:
--
--   off     — no animation at all (a still page)
--   subtle  — the current look plus a 60ms entrance stagger (DEFAULT, so every existing card keeps
--             exactly the page it served before this column existed)
--   lively  — subtle, plus a very slow gradient drift behind the card (transform-only)
--
-- `prefers-reduced-motion: reduce` is ALWAYS honoured regardless of this value — it is an
-- accessibility requirement, not a setting.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS motion VARCHAR(10) NOT NULL DEFAULT 'subtle';

-- The three values are the whole vocabulary; a fourth would render as no class at all. Guarded so
-- the statement stays re-runnable (a hand-applied migration is not recorded by sqlx and replays).
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'kinetic_cards_motion_check'
    ) THEN
        ALTER TABLE kinetic_cards
            ADD CONSTRAINT kinetic_cards_motion_check
            CHECK (motion IN ('off', 'subtle', 'lively'));
    END IF;
END $$;
