-- 166_playbooks.sql
-- The strategy-as-data spine (kanban t_8d827f42, skill marketing-strategy-playbooks).
--
-- WHY HERE. A playbook is a versioned RECORD that the app runs, never a code path: goal (ONE
-- metric + target), audience (a saved segment RULE), steps (trigger -> wait -> branch ->
-- channel+template -> exit), MANDATORY stop conditions, variants and learnings. Editing it must
-- never need a deploy, which is what "the strategy is fluid" means in practice.
--
-- FunnelSwift is the capture front door: leads, lead_events, contact_tags, tag_rules (saved
-- segments), email_templates, the do-not-mail gate and a live sender all already exist here, and
-- the outbox pattern (event_id + delivery-state + the 1m/5m/30m/2h/6h ladder of
-- /opt/swift/docs/fleet-outbound-integration-contract-20261207.md) is already the house style.
-- The page and the checkout are NOT ours: they are Mintbird and PopLinks/PageSprout, and this
-- schema REFERENCES them by carrying their events in. It never duplicates a page, a cart or a
-- scheduler.
--
-- THE SIX TABLES.
--   playbooks         one row per playbook per workspace, plus its CURRENT document
--   playbook_versions one immutable snapshot per saved version (the version history)
--   playbook_events   THE EVENT INBOX: our own events and third-party webhooks on ONE envelope,
--                     idempotent on (tenant, source, event_id)
--   playbook_runs     one enrolment of one subject in one playbook
--   playbook_steps    the QUEUE: one row per SEND (a wait is folded into due_at, never a row), the
--                     delivery-state table with attempts, last_error and the retry ladder
--   playbook_outcomes the outcome ledger: a purchase, reply, booking or opt-out that happened to a
--                     subject of a run, which is what the goal is scored against
--
-- Every statement is IF NOT EXISTS / guarded so a replayed migration is a no-op. Comments carry no
-- statement separator on purpose: the deploy staging path splits files on it.

CREATE TABLE IF NOT EXISTS playbooks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    slug text NOT NULL,
    name text NOT NULL,
    enabled boolean NOT NULL DEFAULT false,
    -- The playbook's current document. `doc` is the WHOLE record (goal, audience, steps, stop
    -- conditions, variants, learnings) so a reader never has to join four tables to run it.
    doc jsonb NOT NULL,
    -- Denormalised from `doc` so the list screen and the 30-day score can be answered without
    -- opening the JSON, and so a CHECK can refuse a playbook that has no scoreable goal.
    goal_metric text NOT NULL,
    goal_target numeric NOT NULL,
    version integer NOT NULL DEFAULT 1,
    -- The variant with the best result so far, written by the ledger read, never by a guess.
    variant_winner text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, slug),
    CONSTRAINT playbooks_goal_target_positive CHECK (goal_target > 0)
);

CREATE TABLE IF NOT EXISTS playbook_versions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    playbook_id uuid NOT NULL REFERENCES playbooks(id) ON DELETE CASCADE,
    tenant_id uuid NOT NULL,
    version integer NOT NULL,
    doc jsonb NOT NULL,
    -- Who saved it: a user id, or `api-key:<id>`, or `system` for a seed.
    changed_by text,
    note text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (playbook_id, version)
);

CREATE TABLE IF NOT EXISTS playbook_events (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    -- The contract's idempotency key: ONE business event carries ONE id and every retry reuses it.
    event_id text NOT NULL,
    event_type text NOT NULL,
    -- Who owns the fact: funnelswift, mintbird, poplinks, pagesprout, coreswift, missedcall, ...
    source text NOT NULL,
    -- The person the event is about, normalised (lowercased email, or E.164-ish phone).
    subject_key text NOT NULL,
    subject jsonb NOT NULL DEFAULT '{}'::jsonb,
    payload jsonb NOT NULL DEFAULT '{}'::jsonb,
    occurred_at timestamptz NOT NULL DEFAULT now(),
    -- received -> processed | duplicate | ignored | failed
    status text NOT NULL DEFAULT 'received',
    processed_at timestamptz,
    note text,
    received_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, source, event_id)
);

CREATE INDEX IF NOT EXISTS playbook_events_pending
    ON playbook_events (received_at) WHERE status = 'received';

CREATE INDEX IF NOT EXISTS playbook_events_subject
    ON playbook_events (tenant_id, subject_key, received_at DESC);

CREATE TABLE IF NOT EXISTS playbook_runs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL,
    playbook_id uuid NOT NULL REFERENCES playbooks(id) ON DELETE CASCADE,
    -- The version the run STARTED on. A later edit never rewrites history: the version history
    -- says what changed and when, and this column says which one this person actually received.
    playbook_version integer NOT NULL,
    subject_key text NOT NULL,
    subject jsonb NOT NULL DEFAULT '{}'::jsonb,
    trigger_event_id uuid REFERENCES playbook_events(id) ON DELETE SET NULL,
    -- active | completed | stopped
    status text NOT NULL DEFAULT 'active',
    -- purchase | opt_out | reply | manual | steps_exhausted
    stop_reason text,
    stopped_at timestamptz,
    started_at timestamptz NOT NULL DEFAULT now(),
    variant text
);

-- ONE live enrolment per subject per playbook: a second abandoned cart while the first nudge
-- sequence is still running must not double-send. A stopped or completed run is released, so the
-- same person can be recovered again next season (a partial index, not a table constraint).
CREATE UNIQUE INDEX IF NOT EXISTS playbook_runs_one_active
    ON playbook_runs (playbook_id, subject_key) WHERE status = 'active';

CREATE INDEX IF NOT EXISTS playbook_runs_stop_lookup
    ON playbook_runs (tenant_id, subject_key) WHERE status = 'active';

CREATE TABLE IF NOT EXISTS playbook_steps (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL,
    playbook_id uuid NOT NULL,
    run_id uuid NOT NULL REFERENCES playbook_runs(id) ON DELETE CASCADE,
    -- Position of this send inside the playbook's step list (waits occupy positions too).
    step_index integer NOT NULL,
    step_key text NOT NULL,
    -- email | sms
    channel text NOT NULL,
    -- The template the step sends. For email it is a `email_templates.template_type` (so a
    -- workspace can override the words without a deploy), with an inline default when none exists.
    template text NOT NULL,
    variant text,
    -- pending | sending | sent | failed | cancelled | skipped
    status text NOT NULL DEFAULT 'pending',
    due_at timestamptz NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    max_attempts integer NOT NULL DEFAULT 5,
    next_attempt_at timestamptz,
    sending_at timestamptz,
    last_error text,
    sent_at timestamptz,
    -- What the provider answered for the send that worked (its own id where it gives one).
    provider_ref text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, step_index)
);

CREATE INDEX IF NOT EXISTS playbook_steps_due
    ON playbook_steps (due_at) WHERE status = 'pending';

CREATE INDEX IF NOT EXISTS playbook_steps_stale_sending
    ON playbook_steps (sending_at) WHERE status = 'sending';

CREATE INDEX IF NOT EXISTS playbook_steps_run
    ON playbook_steps (run_id, step_index);

CREATE TABLE IF NOT EXISTS playbook_outcomes (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL,
    playbook_id uuid NOT NULL REFERENCES playbooks(id) ON DELETE CASCADE,
    run_id uuid REFERENCES playbook_runs(id) ON DELETE SET NULL,
    -- The event that produced the outcome, so the ledger line can be traced back to the inbox.
    event_id uuid REFERENCES playbook_events(id) ON DELETE SET NULL,
    -- purchase | reply | booking | opt_out
    kind text NOT NULL,
    value_cents bigint,
    subject_key text NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now()
);

-- One outcome per run per event per kind: a retried or duplicated inbox row can never score the
-- same purchase twice.
CREATE UNIQUE INDEX IF NOT EXISTS playbook_outcomes_once
    ON playbook_outcomes (playbook_id, run_id, kind, event_id);

CREATE INDEX IF NOT EXISTS playbook_outcomes_window
    ON playbook_outcomes (playbook_id, occurred_at DESC);
