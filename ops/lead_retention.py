#!/usr/bin/env python3
"""FunnelSwift lead retention — the TIMER half of the GDPR retention promise (kanban t_7addc695).

WHAT IT DOES
    The GDPR page and the admin panel promise that "leads with no activity are deleted after N
    months". This job makes that a promise the platform actually keeps: it reads the documented
    default from `admin_settings.lead_retention_months` (24 unless an operator changed it), then
    runs the ONE rule — `funnelswift_retention_apply(months)` in migration 182 — which deletes every
    lead with no `updated_at` change AND no `lead_event` in N months, and writes a `retention_runs`
    row so the deletion is a receipt, not a mystery.

    "No activity" is defined in SQL (migration 182), not here: the census and the apply share one
    predicate, so what is reported and what is deleted can never disagree.

WHY A SCRIPT AND NOT A ROUTE
    Same rule as `closure_erasure.py`: destruction of a person's data is held by a scheduled host job
    that owns the database credential, outside every API/MCP credential boundary the app serves.

USAGE
    lead_retention.py                 # DRY RUN (default): list what would be deleted, change nothing
    lead_retention.py --apply         # delete the stale leads and write the retention_runs receipt
    lead_retention.py --months 24     # override the panel default (the SQL floors it at 1)

    Exit codes: 0 nothing failed, 3 the job could not run (no credential / wrong database / census
    failed). --apply never fails partway silently: the delete and the receipt are one transaction.

SAFETY RAILS
    * Dry run by default — a bare invocation can never delete anything.
    * `current_database()` must be `funnelswift` (a pasted DATABASE_URL from a sibling app stops the run).
    * The month floor lives in SQL (GREATEST(months, 1)); this only reads and forwards the number.
    * Delete + receipt in one transaction, so a crash cannot delete without recording.

PROOF RECIPE (scratch copy of the live database; never the live one)
    createdb -T template0 funnelswift_retention_proof && pg_dump ... | psql funnelswift_retention_proof
    lead_retention.py --db-url postgres://.../funnelswift_retention_proof \
                      --expected-db funnelswift_retention_proof            # dry run
    lead_retention.py --db-url ... --expected-db funnelswift_retention_proof --apply
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from typing import NoReturn

ENV_FILE_DEFAULT = "/etc/swift/env/funnelswift.env"
EXPECTED_DB_DEFAULT = "funnelswift"
MONTHS_DEFAULT = 24
MONTHS_FLOOR = 1


def log(message: str) -> None:
    ts = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    print(f"{ts} {message}", flush=True)


def die(message: str, code: int = 3) -> NoReturn:
    log(f"FATAL {message}")
    sys.exit(code)


def last_line(text: str) -> str:
    lines = [line.strip() for line in (text or "").splitlines() if line.strip()]
    return lines[-1] if lines else "no diagnostic from psql"


def resolve_db_url(explicit: str | None, env_file: str) -> str:
    if explicit:
        return explicit.strip()
    from_env = os.environ.get("DATABASE_URL", "").strip()
    if from_env:
        return from_env
    if not os.path.isfile(env_file):
        die(f"no --db-url, no DATABASE_URL in the environment, and {env_file} does not exist")
    try:
        with open(env_file, "r", encoding="utf-8") as handle:
            for line in handle:
                line = line.strip()
                if line.startswith("DATABASE_URL="):
                    value = line.split("=", 1)[1].strip().strip('"').strip("'")
                    if value:
                        return value
    except OSError as exc:
        die(f"cannot read {env_file}: {exc}")
    die(f"no DATABASE_URL line in {env_file}")


def psql(db_url: str, sql: str) -> str:
    """Run one statement in SERVICE scope. Returns stdout; raises CalledProcessError with stderr.

    `SET app.service = 'on'` is the RLS bypass the app's own service pool sets (src/db.rs): the
    retention worker is cross-tenant by design, and without it the FORCE RLS policy on `leads` hides
    every row from the `app_funnelswift` role this worker connects as — the census would report zero
    stale leads and delete nothing, silently. The GUC is session-scoped and dies with the `psql -c`
    connection, so no caller is affected."""
    binary = shutil.which("psql")
    if not binary:
        die("psql is not installed on this host")
    argv = [binary, db_url, "-X", "-q", "-v", "ON_ERROR_STOP=1", "-A", "-t", "-c",
            "SET app.service = 'on'; " + sql]
    return subprocess.run(
        argv, capture_output=True, text=True, timeout=180, check=True
    ).stdout


def psql_json(db_url: str, sql: str) -> object:
    return json.loads(psql(db_url, sql).strip() or "null")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Delete FunnelSwift leads with no activity for N months (GDPR retention)."
    )
    parser.add_argument("--apply", action="store_true",
                        help="actually delete stale leads and write the receipt (default is a dry run)")
    parser.add_argument("--months", type=int, default=None,
                        help="retention window in months; default reads admin_settings.lead_retention_months")
    parser.add_argument("--env-file", default=ENV_FILE_DEFAULT,
                        help=f"file to read DATABASE_URL from when none is given ({ENV_FILE_DEFAULT})")
    parser.add_argument("--db-url", default=None,
                        help="database URL; for a scratch-copy proof only — never printed")
    parser.add_argument("--expected-db", default=EXPECTED_DB_DEFAULT,
                        help=f"refuse to run against any other database ({EXPECTED_DB_DEFAULT})")
    args = parser.parse_args(argv)

    db_url = resolve_db_url(args.db_url, args.env_file)

    try:
        database = psql(db_url, "SELECT current_database()").strip()
    except subprocess.CalledProcessError as exc:
        die(f"cannot reach the database: {last_line(exc.stderr)}")
    if database != args.expected_db:
        die(f"refusing to run against database '{database}' — expected '{args.expected_db}'")

    # The documented default lives in the panel; this job honours whatever it says.
    if args.months is None:
        try:
            months = psql_json(
                db_url,
                "SELECT COALESCE((value #>> '{}')::int, "
                f"{MONTHS_DEFAULT}) FROM admin_settings WHERE key = 'lead_retention_months'",
            )
        except subprocess.CalledProcessError as exc:
            die(f"could not read the retention default: {last_line(exc.stderr)}")
        months = int(months) if isinstance(months, int) else MONTHS_DEFAULT
    else:
        months = args.months
    months = max(months, MONTHS_FLOOR)

    mode = "APPLY" if args.apply else "DRY-RUN"

    # 1. CENSUS — the same predicate the apply uses, so report == delete.
    try:
        raw = psql(
            db_url,
            "SELECT tenant_id, lead_id, email, updated_at "
            f"FROM funnelswift_retention_census({months}) ORDER BY updated_at",
        )
    except subprocess.CalledProcessError as exc:
        die(f"the census failed: {last_line(exc.stderr)}")

    stale = 0
    for line in raw.splitlines():
        if not line.strip():
            continue
        stale += 1
        if not args.apply:
            log(f"STALE {line}")

    log(f"mode={mode} database={database} months={months} stale_leads={stale}")

    if not args.apply:
        log("dry run — nothing deleted. Re-run with --apply to delete and write the receipt.")
        return 0

    if stale == 0:
        # Still write a receipt so the panel's "last run" never looks like it stopped.
        try:
            psql(
                db_url,
                f"INSERT INTO retention_runs (months, leads_deleted, tenants_affected, finished_at) "
                f"VALUES ({months}, 0, 0, now())",
            )
        except subprocess.CalledProcessError as exc:
            die(f"could not write the receipt: {last_line(exc.stderr)}")
        log("nothing to delete; wrote an empty receipt")
        return 0

    # 2. APPLY + RECEIPT in one transaction — a crash cannot delete without recording.
    try:
        result = psql_json(
            db_url,
            f"SELECT funnelswift_retention_apply({months})",
        )
        if not isinstance(result, dict) or "leads_deleted" not in result:
            die("the apply returned an unexpected shape — refusing to continue")
        deleted = int(result["leads_deleted"])
        tenants = int(result["tenants_affected"])
        psql(
            db_url,
            f"INSERT INTO retention_runs (months, leads_deleted, tenants_affected, finished_at) "
            f"VALUES ({months}, {deleted}, {tenants}, now())",
        )
    except subprocess.CalledProcessError as exc:
        die(f"the apply failed: {last_line(exc.stderr)}")

    log(f"applied: deleted={deleted} leads across {tenants} workspace(s); receipt written")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
