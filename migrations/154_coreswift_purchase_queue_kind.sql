-- 154: the CoreSwift push queue carries TWO kinds of hand-off (kanban t_8f9e1bba).
--
-- The queue was built for CAPTURED LEADS: a body posted to `POST {hub}/api/external/contacts`
-- with the workspace's own BYOK CoreSwift key, retried by `coreswift::spawn_push_retry_worker`.
--
-- A PURCHASE is a different hand-off in every dimension that matters to a retry: it goes to
-- `POST {hub}/api/v1/webhooks/purchase` with the shared INTERNAL_SYNC_KEY, and its body already
-- names the HUB workspace it belongs to (resolved by slug before it is queued). One queue with a
-- `kind` discriminator is better than a second table: the claim/sweep/backoff/retirement logic is
-- identical, and a second table would be a second place to get SKIP LOCKED wrong.
--
-- `DEFAULT 'lead'` means every row that existed before this migration keeps its current meaning.

ALTER TABLE coreswift_push_queue
    ADD COLUMN IF NOT EXISTS kind TEXT NOT NULL DEFAULT 'lead';

-- The sweep claims by (status, due) and then dispatches by kind; this index keeps that cheap for
-- whichever kind is backed up.
CREATE INDEX IF NOT EXISTS coreswift_push_queue_kind_due
    ON coreswift_push_queue (kind, status, next_retry_at);
