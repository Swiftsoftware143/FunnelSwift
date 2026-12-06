-- 157_users_email_lower_unique.sql — ONE email address = ONE account (David, 2026-12-06).
--
-- WHAT WAS WRONG
--   `users_email_key` is `UNIQUE (email)` on the raw column, so it is CASE SENSITIVE:
--   `Marcus@Example.com` and `marcus@example.com` are two rows to the database, and two racing
--   signups for the same address in different casing could both insert. Every login/reset path in
--   this app looks the address up as `lower(email)`, so those two rows are the SAME login to the
--   product — a person ends up with two accounts, two workspaces and two billing relationships
--   because a signup that appeared to fail was retried.
--
-- WHAT THIS DOES
--   1. REFUSES TO RUN SILENTLY on an install that already holds duplicates: the block below lists
--      every colliding address (ids + stored spellings) and raises, so the operator sees exactly
--      which accounts must be merged or retired by hand. A bare CREATE UNIQUE INDEX failing with
--      23505 would name one row and no address; a skipped index would leave the hole open.
--   2. Creates the case-insensitive index the app's own lookup already assumes. It is the
--      BACKSTOP behind each door's pre-check (a pre-check cannot see a writer that has not
--      committed yet).
--
-- ONE ROW PER ADDRESS — INCLUDING CLOSED ACCOUNTS. `closed_at` (migration 132) is a STATE, not a
-- delete: a cancelled account and its workspace are held for 30 days so support can restore them.
-- While that row exists the address is still that account's, so a duplicate signup is refused
-- (which is the point: no second billing relationship). The erasure path removes the row after
-- the holding window, and the address is free again for a genuinely new signup.
--
-- Idempotent: IF NOT EXISTS, and the duplicate probe is a read.

DO $$
DECLARE
    collisions text;
BEGIN
    SELECT string_agg(
               format('%s -> %s', le, ids),
               E'\n'
               ORDER BY le
           )
      INTO collisions
      FROM (
            SELECT lower(email) AS le,
                   string_agg(format('%s (%s, workspace %s)', id, email, tenant_id), ', ') AS ids
              FROM users
          GROUP BY lower(email)
            HAVING count(*) > 1
           ) dupes;

    IF collisions IS NOT NULL THEN
        RAISE EXCEPTION E'users: more than one account shares an email address (case-insensitive). Merge or retire these rows, then re-run this migration:\n%', collisions;
    END IF;
END
$$;

CREATE UNIQUE INDEX IF NOT EXISTS users_email_lower_key ON users (lower(email));
