-- Kinetic cards v2, editor additions. Rename kinetic_cards / kinetic_leads / accounts to the
-- real table names, and copy this to the next free migration number.

-- Draft and Publish: autosave writes the draft; Publish copies it to content_v2.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS content_draft JSONB;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS draft_saved_at TIMESTAMPTZ;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS published_at TIMESTAMPTZ;

-- Tap counts per button or row (key = buttons.primary, contacts.2, links.0, socials, ...).
CREATE TABLE IF NOT EXISTS kinetic_card_taps (
    card_id   TEXT        NOT NULL,
    tap_key   TEXT        NOT NULL,
    day       DATE        NOT NULL DEFAULT CURRENT_DATE,
    taps      BIGINT      NOT NULL DEFAULT 0,
    PRIMARY KEY (card_id, tap_key, day)
);
-- card_tapped: INSERT ... ON CONFLICT (card_id, tap_key, day) DO UPDATE SET taps = kinetic_card_taps.taps + 1

-- Visits with their UTM tags (for source and campaign in the analytics home).
CREATE TABLE IF NOT EXISTS kinetic_card_visits (
    card_id      TEXT        NOT NULL,
    at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    utm_source   TEXT,
    utm_medium   TEXT,
    utm_campaign TEXT,
    utm_term     TEXT,
    utm_content  TEXT
);
CREATE INDEX IF NOT EXISTS kinetic_card_visits_card_at ON kinetic_card_visits (card_id, at);

-- Leads keep the UTM tags they came with.
ALTER TABLE kinetic_leads ADD COLUMN IF NOT EXISTS utm_source TEXT;
ALTER TABLE kinetic_leads ADD COLUMN IF NOT EXISTS utm_medium TEXT;
ALTER TABLE kinetic_leads ADD COLUMN IF NOT EXISTS utm_campaign TEXT;
ALTER TABLE kinetic_leads ADD COLUMN IF NOT EXISTS utm_term TEXT;
ALTER TABLE kinetic_leads ADD COLUMN IF NOT EXISTS utm_content TEXT;

-- Privacy Policy and Terms, written once per account and shown as pop-ups on every card.
ALTER TABLE accounts ADD COLUMN IF NOT EXISTS kinetic_privacy_text TEXT;
ALTER TABLE accounts ADD COLUMN IF NOT EXISTS kinetic_terms_text TEXT;

-- Custom link names must stay unique (set_slug returns "That link name is taken.").
CREATE UNIQUE INDEX IF NOT EXISTS kinetic_cards_slug_unique ON kinetic_cards (lower(slug));
