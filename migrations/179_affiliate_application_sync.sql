-- AFFILIATE APPLICATION + APPROVAL + CORESWIFT SYNC (2026-12-12).
--
-- The front door (migration 173) already added `approval_status` ('pending_approval' by application,
-- 'active' on approval, 'rejected' with a reason) plus `application_notes`, `reviewed_by` and
-- `approved_at`. This migration adds the rest of the flow:
--
--   * `traffic_source`          — how the applicant found FunnelSwift (their account's source of entry),
--                                 shown on the application and carried in the operator's alert.
--   * `application_alert_sent_at` — stamps the ONE operator alert per application, so re-saving an
--                                 application can never re-mail the operator (David: "once per
--                                 application, no duplicate on re-save").
--   * `coreswift_sync_status` / `coreswift_sync_error` / `coreswift_synced_at` / `coreswift_list_id`
--                                 — the delivery state of the affiliate's push to the CoreSwift
--                                 'Affiliates' list. `not_synced` carries the reason and a Retry; a
--                                 failed push must never be a silent failure nor a second approval.
--
-- Additive only: existing affiliates keep `approval_status = 'active'` (they were approved under the
-- old auto-approve door) and a NULL sync state until a sync actually runs.

ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS traffic_source text;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS application_alert_sent_at timestamptz;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS coreswift_sync_status text;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS coreswift_sync_error text;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS coreswift_synced_at timestamptz;
ALTER TABLE affiliates ADD COLUMN IF NOT EXISTS coreswift_list_id text;

-- A value nobody planned for must not be storable: the sync state machine is a CHECK, not an ENUM.
ALTER TABLE affiliates DROP CONSTRAINT IF EXISTS affiliates_coreswift_sync_status_check;
ALTER TABLE affiliates
    ADD CONSTRAINT affiliates_coreswift_sync_status_check
    CHECK (coreswift_sync_status IS NULL OR coreswift_sync_status IN ('synced', 'not_synced'));
