-- AFFILIATE LEGAL ONBOARDING (2026-12-11). Versioned documents, a clickwrap audit trail a court can read,
-- and an encrypted tax profile that gates payouts. Additive only.

-- 1. The affiliate's IDENTITY address is the account's login email and cannot be swapped for somebody
--    else's. What they may add is a PAYOUT address (PayPal), which is used to send money and for nothing
--    else — no mail, no login, no attribution.
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS payout_email text;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS payout_email_verified_at timestamptz;

-- 2. Versioned legal documents. Text lives beside the hash that was actually served, so an acceptance can
--    always be shown against the exact words the affiliate saw — never "the terms as they are today".
CREATE TABLE IF NOT EXISTS legal_document_versions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    doc_type text NOT NULL,
    version_tag text NOT NULL,
    content text NOT NULL,
    content_sha256 text NOT NULL,
    is_current boolean NOT NULL DEFAULT true,
    published_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (doc_type, version_tag)
);

CREATE UNIQUE INDEX IF NOT EXISTS legal_document_one_current
    ON legal_document_versions (doc_type) WHERE is_current;

-- 3. The ESIGN/UETA acceptance record. One row per affiliate per document version, immutable: no UPDATE
--    path exists, so a signature cannot be edited after the fact.
CREATE TABLE IF NOT EXISTS affiliate_legal_acceptances (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    affiliate_id text NOT NULL REFERENCES affiliates(id) ON DELETE CASCADE,
    document_version_id uuid NOT NULL REFERENCES legal_document_versions(id),
    typed_legal_signature text NOT NULL,
    accepted_ip inet,
    user_agent text,
    accepted_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (affiliate_id, document_version_id)
);

-- 4. Tax profile. The TIN is stored as the app's existing sealed envelope (AES-256-GCM, 'enc:v1:…'), never
--    in clear text; only the last four digits are readable, because the console has to show something.
--    A payer cannot withhold the requirement: no row here, no payout.
CREATE TABLE IF NOT EXISTS affiliate_tax_profiles (
    affiliate_id text PRIMARY KEY REFERENCES affiliates(id) ON DELETE CASCADE,
    tax_classification text NOT NULL CHECK (tax_classification IN
        ('individual','sole_proprietor','llc_single','llc_partnership','c_corp','s_corp','partnership','foreign_w8ben')),
    legal_name text NOT NULL,
    business_name text,
    address_line1 text NOT NULL,
    address_line2 text,
    city text NOT NULL,
    region text NOT NULL,
    postal_code text NOT NULL,
    country_code char(2) NOT NULL DEFAULT 'US',
    tin_sealed text,
    tin_last_four char(4),
    electronic_signature text NOT NULL,
    signed_ip inet,
    signed_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- A payout cannot be requested without a tax profile; this view is what the console and the payout path
-- both read, so they can never disagree about who is payable.
CREATE OR REPLACE VIEW affiliate_payout_readiness AS
SELECT a.id AS affiliate_id,
       a.tenant_id,
       a.name,
       COALESCE(a.payout_email, a.email) AS pay_to,
       (t.affiliate_id IS NOT NULL)      AS tax_on_file,
       (a.approval_status = 'active')    AS approved,
       ((t.affiliate_id IS NOT NULL) AND a.approval_status = 'active' AND COALESCE(a.payout_email, a.email) <> '') AS can_withdraw
  FROM affiliates a
  LEFT JOIN affiliate_tax_profiles t ON t.affiliate_id = a.id;

-- 5. Seed the documents that already exist as versioned rows so an acceptance has something to point at.
--    The served page is the authority; its hash is computed when the row is inserted by the app (a migration
--    cannot hash a page), so this only creates the slot.
INSERT INTO legal_document_versions (doc_type, version_tag, content, content_sha256, is_current)
VALUES ('affiliate_agreement', 'v1.0', 'See /affiliate-terms', 'pending-first-publish', true)
ON CONFLICT (doc_type, version_tag) DO NOTHING;
