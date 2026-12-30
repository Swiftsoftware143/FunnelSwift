-- 203_ada_accessibility.sql — per-card ADASwift accessibility integration (2026-12-30).
--
-- Two opt-in switches per card and one scan snapshot:
--   ada_toolbar  boolean  the public page loads the ADASwift assistive toolbar (loader.js, the
--                          platform client for funnelswift.net) so visitors can change contrast,
--                          text size, reading guide, text-to-speech and more. OFF by default.
--   ada_badge    boolean  the page shows the "WCAG 2.1 AA Checked by ADASwift" badge — rendered
--                          ONLY while `ada_scan` holds a FINISHED scan with zero violations.
--   ada_scan     jsonb    the latest ADASwift scan of this page: {status, scan_id, requested_at,
--                          url, violations, impact, top_issues, scanned_at, final_url, error}.
--
-- Both switches are per page (like the cookie banner and the legal footer overrides) — a card
-- owner opts in one page at a time. No table here, so no RLS block is needed.
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS ada_toolbar BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS ada_badge BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE kinetic_cards ADD COLUMN IF NOT EXISTS ada_scan JSONB;
