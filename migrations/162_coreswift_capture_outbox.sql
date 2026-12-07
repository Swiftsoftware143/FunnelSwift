-- F-B (kanban t_5a156c82): capture-time outbox, event identity, and the contract ladder.
--
-- WHY. Until this migration the hub hand-off was built by `spawn_lead_push` from the request path:
-- a capture inserted the lead, then a detached task resolved the workspace's CoreSwift settings and
-- POSTed. If the process died between the COMMIT and that POST, nothing had been written to the
-- queue — the lead stayed in FunnelSwift and the CRM never heard about it, with only a log line
-- somebody would have to miss. A crash INSIDE a send left the row in `sending` forever, because no
-- worker ever looked at that status again.
--
-- The fix is the contract's own shape (`/opt/swift/docs/fleet-outbound-integration-contract-20261207.md`
-- §2/§3/§5): the queue row is written in the SAME transaction as the lead, it carries a stable
-- `event_id` (the idempotency key every retry reuses), and it is the only thing that can start a
-- send. A stale `sending` row is returned to `pending` by the sweeper, so a process death costs a
-- delay, never a lead.

ALTER TABLE coreswift_push_queue
    -- The contract's idempotency key. One row = one business event = one id for every retry.
    ADD COLUMN IF NOT EXISTS event_id UUID NOT NULL DEFAULT gen_random_uuid(),
    -- The contract vocabulary for the hand-off ("lead.captured", "lead.updated", "purchase.completed").
    ADD COLUMN IF NOT EXISTS event TEXT NOT NULL DEFAULT 'lead.captured',
    -- When the business event happened (capture time), not when the row was last touched.
    ADD COLUMN IF NOT EXISTS occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Set when a worker claims the row. The reaper below is the only reader that matters: a row
    -- whose `sending_at` is older than the bound belongs to a process that is gone.
    ADD COLUMN IF NOT EXISTS sending_at TIMESTAMPTZ,
    -- How many times the reaper has had to rescue this row. Bounded so a row that kills the sender
    -- every time it is claimed cannot loop forever.
    ADD COLUMN IF NOT EXISTS reaped INT NOT NULL DEFAULT 0;

-- ONE row per business event. The insert uses ON CONFLICT (event_id) DO NOTHING, so a bug that
-- re-ran the enqueue for the same id could never create a second delivery.
CREATE UNIQUE INDEX IF NOT EXISTS uq_coreswift_push_queue_event_id
    ON coreswift_push_queue (event_id);

-- The reaper's query: `status = 'sending'` older than the bound.
CREATE INDEX IF NOT EXISTS coreswift_push_queue_stale_sending
    ON coreswift_push_queue (sending_at)
    WHERE status = 'sending';

-- The contract's ladder is five attempts (1m/5m/30m/2h/6h). New rows are written with this
-- default; rows that already existed keep their own `max_attempts`, and the engine always writes
-- the value explicitly on insert, so this default is a backstop rather than the source of truth.
ALTER TABLE coreswift_push_queue ALTER COLUMN max_attempts SET DEFAULT 5;
