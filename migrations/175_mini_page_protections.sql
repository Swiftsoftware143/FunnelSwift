-- 175 — the three protections a KINETIC CARD already had, on a MINI PAGE (kanban t_78c342b5).
--
-- A mini page lives in `funnels` (migration 054) and carried no password, no consent and no age
-- gate, so a business that needed "18+ only" or "this link is private" could only get it by
-- building a card instead of the landing page it actually wanted. The columns below are the SAME
-- five migration 024 added to `kinetic_cards`, with the same meaning, so one renderer and one
-- refusal sentence serve both page types and a visitor cannot tell which kind of page they are on.
--
--   password_hash            argon2 PHC string (never the password); NULL = no password.
--   consent_required         the visitor must accept before the page is shown.
--   age_gate_type            NULL/'none' | 'age_18' | 'age_21' | 'custom'.
--   age_gate_message         the owner's own sentence on the age gate.
--   consent_decline_redirect where a DECLINE goes (absolute http(s) only; validated in Rust).
--
-- EVIDENCE OF THE DECISION (`page_gate_decisions`). "They said they were 18" is the thing a
-- business may have to prove, and a cookie on the visitor's browser proves nothing to the owner.
-- One row per decision, written by the public gate door for BOTH page kinds, recording exactly
-- what was displayed (`wording` + its sha256, so changing the copy creates a new version instead
-- of rewriting history), what the visitor answered, and when. The IP is stored only as an HMAC
-- (see `record_gate_decision` in kinetic_handler.rs) — enough to correlate a dispute, never a
-- plain address to leak.
--
-- Idempotent (IF NOT EXISTS): re-runs safely on a fresh, restored or already-fixed database.

ALTER TABLE funnels ADD COLUMN IF NOT EXISTS password_hash TEXT;
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS consent_required BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS age_gate_type TEXT; -- 'none', 'age_18', 'age_21', 'custom'
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS age_gate_message TEXT;
ALTER TABLE funnels ADD COLUMN IF NOT EXISTS consent_decline_redirect TEXT;

CREATE INDEX IF NOT EXISTS idx_funnels_password_set
    ON funnels(id) WHERE password_hash IS NOT NULL;

CREATE TABLE IF NOT EXISTS page_gate_decisions (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL,
    page_kind       TEXT NOT NULL,             -- 'card' | 'mini_page'
    page_id         UUID NOT NULL,
    gate            TEXT NOT NULL,             -- 'consent' | 'age'
    decision        TEXT NOT NULL,             -- 'accepted' | 'declined'
    age_gate_type   TEXT,                      -- what the gate asked for at that moment
    wording         TEXT NOT NULL,             -- exactly the sentence the visitor was shown
    wording_sha256  TEXT NOT NULL,
    ip_hash         TEXT,                      -- HMAC, never the raw address
    user_agent      TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_page_gate_decisions_page
    ON page_gate_decisions(tenant_id, page_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_page_gate_decisions_tenant
    ON page_gate_decisions(tenant_id, created_at DESC);

-- Tenant isolation, same policy shape as migration 170. The app may connect as an owning role
-- today (superuser bypasses RLS), but the table is scoped and FORCEd now so the policy is already
-- correct the day DATABASE_URL moves to `app_funnelswift`.
ALTER TABLE page_gate_decisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE page_gate_decisions FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation ON page_gate_decisions;
CREATE POLICY tenant_isolation ON page_gate_decisions
    USING (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    )
    WITH CHECK (
        tenant_id = nullif(current_setting('app.tenant_id', true), '')::uuid
        OR nullif(current_setting('app.service', true), '') = 'on'
    );
