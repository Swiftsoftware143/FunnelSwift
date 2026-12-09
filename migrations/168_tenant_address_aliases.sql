-- 168: a workspace's ADDRESS is part of its identity — retire to an alias, never to nothing.
--
-- David, 2026-12-09 (kanban t_25c4a0d0): every kinetic card / bio-link / affiliate bridge link is
-- public, so an account needs its own address before the first card is published, and RENAMING that
-- address must keep the old one working for 12 months (a link printed on a card, in a DM or on a QR
-- code outlives the rename by years).
--
-- The current address stays where every existing reader already looks for it (`tenant_settings`
-- key='subdomain'); this table is the RETIRED half: one row per old hostname, with the day it stops
-- answering. `kinetic_handler::host_claim` consults it AFTER the live setting, so a retired address
-- still resolves the right workspace and `render_card` can answer the visitor with a 301 to the
-- address that is live now.
--
-- Hosts are stored fully qualified and lower case (`glowstudio.funnelswift.net`) because that is the
-- shape the lookup gets from the request's Host header — one comparison, no string surgery.
CREATE TABLE IF NOT EXISTS tenant_address_aliases (
    host       text        PRIMARY KEY,
    tenant_id  uuid        NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    kind       text        NOT NULL DEFAULT 'subdomain',
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX IF NOT EXISTS tenant_address_aliases_tenant_idx
    ON tenant_address_aliases (tenant_id);

-- A retired address is a hostname: lower case, no scheme, no trailing dot. Enforced here so a
-- future writer cannot store a value the Host-header lookup can never match.
ALTER TABLE tenant_address_aliases
    DROP CONSTRAINT IF EXISTS tenant_address_aliases_host_shape;
ALTER TABLE tenant_address_aliases
    ADD CONSTRAINT tenant_address_aliases_host_shape
    CHECK (host = lower(host) AND host <> '' AND host NOT LIKE '%/%' AND host NOT LIKE '%:%');

-- ONE WORKSPACE PER ADDRESS — made real by the database, not only by the SELECT-then-INSERT check
-- in the handler (two claims racing past that read is exactly how two accounts end up with the
-- same public name). Partial: the blank/absent rows some tenants carry are not addresses.
CREATE UNIQUE INDEX IF NOT EXISTS tenant_settings_subdomain_unique
    ON tenant_settings (lower(value #>> '{}'))
    WHERE key = 'subdomain' AND COALESCE(value #>> '{}', '') <> '';

CREATE UNIQUE INDEX IF NOT EXISTS tenant_settings_custom_domain_unique
    ON tenant_settings (lower(value #>> '{}'))
    WHERE key = 'custom_domain' AND COALESCE(value #>> '{}', '') <> '';
