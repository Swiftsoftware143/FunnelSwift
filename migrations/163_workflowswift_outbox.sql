-- F-C (kanban t_93d4e854): the WorkflowSwift hand-off becomes a durable outbox.
--
-- WHY. The lead -> WorkflowSwift push was the last best-effort HTTP call left in this app: the
-- lead-create route spawned `deliver_lead` and, when WorkflowSwift was down, logged one warning and
-- forgot the event. WorkflowSwift accepting the lead and starting no workflow is a CONFIGURATION
-- answer; WorkflowSwift being unreachable is an OUTAGE, and an outage must cost a delay, not the
-- event (fleet outbound contract §3/§5).
--
-- The row carries the same contract envelope and the same stable `event_id` as the CoreSwift
-- outbox, and the queue is written in the SAME transaction as the lead. The sweeper
-- (`handlers::workflowswift_push::spawn_retry_worker`) is the only sender, on the fleet ladder
-- 1m/5m/30m/2h/6h, with the destination's own reason kept per row.
--
-- A second table rather than a `destination` column on `coreswift_push_queue`: the CoreSwift queue's
-- claim, reaper and console read are all written against that table's meaning, and its rows carry a
-- hub tenant slug contract this destination knows nothing about. Two destinations, two tables, one
-- ladder constant.

CREATE TABLE IF NOT EXISTS workflowswift_push_queue (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id UUID NOT NULL,
    -- The lead that produced the event, when there is one.
    lead_id UUID,
    -- The contract's idempotency key: one business event, one id for every retry.
    event_id UUID NOT NULL DEFAULT gen_random_uuid(),
    -- "lead.captured" today; the contract vocabulary leaves room for more.
    event TEXT NOT NULL DEFAULT 'lead.captured',
    -- When the business event happened, not when the row was last touched.
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The contract envelope: {event_id, event, occurred_at, data:{...LeadPush...}}.
    payload JSONB NOT NULL,
    -- pending | sending | sent | failed | cancelled
    status TEXT NOT NULL DEFAULT 'pending',
    -- Why a `sent` row wrote nothing: 'pushed' (a workflow matched) or 'no_workflow' (the
    -- destination accepted it and matched no active workflow). NULL while pending.
    outcome TEXT,
    attempt INT NOT NULL DEFAULT 0,
    max_attempts INT NOT NULL DEFAULT 5,
    last_error TEXT,
    next_retry_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    sent_at TIMESTAMPTZ,
    -- Set when a worker claims the row; a stale value belongs to a dead process (reaper).
    sending_at TIMESTAMPTZ,
    reaped INT NOT NULL DEFAULT 0
);

-- ONE row per business event: a re-run of the enqueue can never create a second delivery.
CREATE UNIQUE INDEX IF NOT EXISTS uq_workflowswift_push_queue_event_id
    ON workflowswift_push_queue (event_id);

-- The sweep's query: due pending rows, oldest first.
CREATE INDEX IF NOT EXISTS workflowswift_push_queue_due
    ON workflowswift_push_queue (status, next_retry_at);

CREATE INDEX IF NOT EXISTS workflowswift_push_queue_tenant
    ON workflowswift_push_queue (tenant_id, created_at DESC);

-- The reaper's query: rows left in `sending` by a process that is gone.
CREATE INDEX IF NOT EXISTS workflowswift_push_queue_stale_sending
    ON workflowswift_push_queue (sending_at)
    WHERE status = 'sending';
