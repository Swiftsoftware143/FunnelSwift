-- ONE CREDIT PER PURCHASE, ENFORCED BY THE DATABASE (2026-12-11).
--
-- Both commission doors used to ask "has this purchase been credited?" and then insert. Between the
-- question and the insert a second retry could slip through — and the two doors keyed the same
-- purchase differently (one on event_id, one falling back to provider_session_id), so even the
-- question gave different answers per door. A unique index on a normalised key removes the race
-- entirely: ten simultaneous retries leave exactly one row.
--
-- The key is the same value both doors now compute: event_id first, provider_session_id second.
ALTER TABLE affiliate_commissions
    ADD COLUMN IF NOT EXISTS idempotency_key text;

-- Backfill existing rows. Where history already holds two rows for one purchase, only the EARLIEST
-- gets the key: the index is then creatable, and the duplicate is left visible for a human to
-- reverse rather than silently deleted by a migration.
WITH keyed AS (
    SELECT id,
           COALESCE(NULLIF(metadata ->> 'event_id', ''), NULLIF(metadata ->> 'provider_session_id', '')) AS k,
           ROW_NUMBER() OVER (
               PARTITION BY COALESCE(NULLIF(metadata ->> 'event_id', ''), NULLIF(metadata ->> 'provider_session_id', ''))
               ORDER BY created_at ASC, id ASC
           ) AS rn
      FROM affiliate_commissions
)
UPDATE affiliate_commissions c
   SET idempotency_key = keyed.k
  FROM keyed
 WHERE c.id = keyed.id
   AND keyed.k IS NOT NULL
   AND keyed.rn = 1;

-- Plain unique index (not partial): Postgres treats NULLs as distinct, so rows without a key are
-- unaffected, and `ON CONFLICT (idempotency_key)` needs no predicate to infer it.
CREATE UNIQUE INDEX IF NOT EXISTS affiliate_commissions_purchase_key
    ON affiliate_commissions (idempotency_key);
