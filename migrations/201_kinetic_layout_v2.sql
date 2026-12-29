-- 201_kinetic_layout_v2.sql — Kinetic Cards v2 (locked layout) content columns.
--
-- Adds the v2 content columns to the REAL tables (`kinetic_cards`, `leads`). Nothing old is
-- changed or dropped, so rolling back is setting `layout_version` back to 1. The table names
-- here are the real ones (the crate's own DDL said `kinetic_leads`; FunnelSwift's lead table
-- is `leads`).

ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS content_v2      JSONB;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS layout_version  SMALLINT NOT NULL DEFAULT 1;
-- Card ids this card opens (buttons, link rows, thank-you). Kept by save_content; read by
-- account_cards for the loop check.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS links_to        TEXT[]   NOT NULL DEFAULT '{}';
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS migration_notes JSONB;
CREATE INDEX IF NOT EXISTS kinetic_cards_links_to_idx ON kinetic_cards USING GIN (links_to);

-- New lead fields from the RSVP and pitch forms, plus the consent line as shown.
-- (`company` already exists on `leads`; IF NOT EXISTS makes it a no-op.)
ALTER TABLE leads ADD COLUMN IF NOT EXISTS guests       SMALLINT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS company      TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS topic        TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS link         TEXT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS consent_text TEXT;

-- New cards start on v2 (features ship on).
ALTER TABLE kinetic_cards ALTER COLUMN layout_version SET DEFAULT 2;

-- Review request rating, and event check-in.
ALTER TABLE leads ADD COLUMN IF NOT EXISTS rating       SMALLINT;
ALTER TABLE leads ADD COLUMN IF NOT EXISTS attended_at  TIMESTAMPTZ;
