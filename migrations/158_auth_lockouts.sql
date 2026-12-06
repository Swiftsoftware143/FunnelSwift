-- 158_auth_lockouts.sql — the audit trail for the sign-in lockout (David, 2026-12-06).
--
-- WHY A NEW TABLE
--   The standard requires ONE audit line per lock — masked address (or its hash), IP, failure
--   count, action, lock seconds. `activity_log` cannot carry it: `tenant_id` is NOT NULL with a FK
--   to `tenants`, and a lock is routinely set for an address that has no workspace at all (an
--   unknown email, or a whole client IP). Writing those rows anywhere tenant-scoped would either
--   fail or attach a stranger's failed guesses to a customer's activity feed.
--
-- WHAT IT HOLDS
--   One row per lock (not per attempt): `action` is the door (`login`, `forgot-password`,
--   `reset-password`), `bucket` is `account` or `ip`, `key_hash` is sha256 of the bucket key,
--   `masked_email` is `d***@example.com` when the caller sent an address, `ip` is the client
--   address as the proxy reported it, `failure_count` is the failures in the window that produced
--   the lock, `lock_seconds` is how long the lock was set for and `offence` is its rung on the
--   backoff ladder. The raw address is never stored.
--
-- Idempotent: IF NOT EXISTS.

CREATE TABLE IF NOT EXISTS auth_lockouts (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    occurred_at   timestamptz NOT NULL DEFAULT now(),
    action        text        NOT NULL,
    bucket        text        NOT NULL,
    key_hash      text        NOT NULL,
    masked_email  text,
    ip            text        NOT NULL,
    failure_count integer     NOT NULL,
    lock_seconds  integer     NOT NULL,
    offence       integer     NOT NULL
);

CREATE INDEX IF NOT EXISTS auth_lockouts_occurred_idx ON auth_lockouts (occurred_at DESC);
CREATE INDEX IF NOT EXISTS auth_lockouts_bucket_idx ON auth_lockouts (bucket, occurred_at DESC);
