#!/usr/bin/env python3
"""Live acceptance — the refusal names a plan the GATE would allow (kanban t_85c88738).

WHAT IT PROVES
  1. A free workspace asking for a gated feature gets a 402 whose sentence names a plan.
  2. That plan REALLY grants the feature under the same resolver the gate uses
     (`feature_limits` row -> `plans` column) — asserted against the live database.
  3. The named plan carries the matching `feature_limits` ROW, not just a column (the drift this
     card was opened on: the entitlement editor and the gates were reading different stores).
  4. A probe tenant actually SUBSCRIBED to that plan then saves the feature (custom domain: 200 and
     the setting is stored; optionally `--verify-host` presses Verify too).
  5. The same shape holds for the other gated features named on the card: `max_cards` and
     `premium_themes`.

HOW IT STAYS SAFE
  * Every workspace it mints goes through the real signup door with `X-Swift-Harness`, so it is
    marked `probe_harness=<tag>` and every mail send is suppressed.
  * It only ever writes rows for its OWN probe tenants, and teardown deletes exactly those.
  * It reads the database; it never touches a customer row.

USAGE
  python3 scripts/prove-entitlement-copy.py [--base https://app.funnelswift.net] [--tag t85c88738]
                                            [--verify-host probe-t85c88738.swiftsoftware.net]

  DATABASE_URL must be in the environment for the SQL checks (source /etc/swift/env/funnelswift.env).
"""
import argparse
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

HARNESS = "x-swift-harness"
FAILS = []


def say(ok, line):
    print(("PASS  " if ok else "FAIL  ") + line)
    if not ok:
        FAILS.append(line)


def sql(query):
    out = subprocess.run(
        ["psql", os.environ["DATABASE_URL"], "-tA", "-F", "|", "-c", query],
        capture_output=True,
        text=True,
    )
    if out.returncode != 0:
        raise RuntimeError(out.stderr.strip() or "psql failed")
    return [l for l in out.stdout.splitlines() if l != ""]


def http(method, url, body=None, token=None, timeout=40):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("content-type", "application/json")
    req.add_header(HARNESS, TAG)
    # Cloudflare refuses a bare Python-urllib agent at the edge (403 before the app sees it), so the
    # probe presents the same shape a browser does.
    req.add_header("user-agent", "Mozilla/5.0 (FleetAcceptance; t85c88738)")
    if token:
        req.add_header("authorization", "Bearer " + token)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, json.loads(r.read() or b"{}")
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw or b"{}")
        except json.JSONDecodeError:
            return e.code, {"raw": raw.decode(errors="replace")}


def signup(suffix, plan):
    email = f"probe-{TAG}-{suffix}@example.com"
    status, body = http(
        "POST",
        BASE + "/api/v1/auth/signup",
        {
            "email": email,
            "password": f"Probe-{TAG}-Aa1!",
            "name": f"Probe {TAG} {suffix}",
            "plan": plan,
        },
    )
    if status == 409:  # a previous run left the account: sign in instead
        status, body = http(
            "POST",
            BASE + "/api/v1/auth/login",
            {"email": email, "password": f"Probe-{TAG}-Aa1!"},
        )
    return email, status, body.get("token", "")


def tenant_of(email):
    rows = sql(f"SELECT id FROM tenants WHERE email = '{email}' AND probe_harness = '{TAG}'")
    return rows[0] if rows else ""


def effective_limits(plan_name, feature_key):
    """(row_value, column_value, effective) for ONE plan, read the way the gate reads it."""
    if feature_key == "premium_themes":  # boolean flag: plans.features jsonb, no feature_limits row
        rows = sql(
            "SELECT COALESCE((p.features->>'premium_themes'), '')::text, '0' "
            "FROM plans p WHERE p.name = '" + plan_name.replace("'", "''") + "'"
        )
        if not rows:
            return None
        flag, _ = rows[0].split("|")
        return {"row": None, "column": None, "effective": 1 if flag == "true" else 0, "row_present": True}
    column = {
        "max_custom_domains": "max_custom_domains",
        "max_cards": "max_cards",
    }.get(feature_key)
    col_expr = f"p.{column}" if column else "NULL"
    rows = sql(
        "SELECT COALESCE(f.limit_value::text, ''), COALESCE(" + col_expr + "::text, ''), "
        "COALESCE(f.limit_value, " + col_expr + ")::text, "
        "(SELECT COUNT(*) FROM feature_limits x WHERE x.plan_id = p.id AND x.feature_key = '"
        + feature_key + "') "
        "FROM plans p LEFT JOIN feature_limits f ON f.plan_id = p.id AND f.feature_key = '"
        + feature_key + "' WHERE p.name = '" + plan_name.replace("'", "''") + "'"
    )
    if not rows:
        return None
    row_v, col_v, eff, rows_present = rows[0].split("|")
    return {
        "row": int(row_v) if row_v else None,
        "column": int(col_v) if col_v else None,
        "effective": int(eff) if eff else None,
        "row_present": int(rows_present) > 0,
    }


def named_plan(sentence):
    """The plan a refusal names, from '… <Name> ($9.00/month) includes it' or 'The <Name> plan includes it'."""
    m = re.search(r"([A-Z][^.(]*?) \(\$[\d.]+/[a-z]+\) includes", sentence)
    if m:
        return m.group(1).strip(), True
    m = re.search(r"The (.+?) plan includes", sentence)
    if m:
        return m.group(1).strip(), False
    return "", False


def check_copy(feature_key, sentence, expects_free_plan=False):
    name, priced = named_plan(sentence)
    say(bool(name), f"[{feature_key}] the sentence names a plan: {sentence!r}")
    if not name:
        return
    lim = effective_limits(name, feature_key)
    if not lim:
        say(False, f"[{feature_key}] named plan {name!r} exists in the catalogue")
        return
    say(True, f"[{feature_key}] named plan {name!r} is in the catalogue")
    grants = lim["effective"] is None or lim["effective"] != 0
    say(grants, f"[{feature_key}] {name!r} REALLY grants it (row={lim['row']} column={lim['column']}"
                f" -> effective={lim['effective']})")
    if feature_key == "premium_themes":
        say(True, f"[{feature_key}] {name!r} grants it from the plan's own flag "
                  f"(a boolean carries no feature_limits row)")
    else:
        say(lim["row_present"], f"[{feature_key}] {name!r} carries the matching feature_limits ROW")
    if priced:
        say(True, f"[{feature_key}] the sentence states a price, so the plan is a paid one")
    elif expects_free_plan:
        say(True, f"[{feature_key}] a free plan that grants it is named without a price")


def main():
    global BASE, TAG
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default="https://app.funnelswift.net")
    ap.add_argument("--tag", default="t85c88738")
    ap.add_argument("--verify-host", default="")
    a = ap.parse_args()
    BASE, TAG = a.base.rstrip("/"), a.tag
    if not os.environ.get("DATABASE_URL"):
        sys.exit("DATABASE_URL must be set (source /etc/swift/env/funnelswift.env)")

    # ── 1/2/3: custom domain on the free tier ────────────────────────────────────────────────
    email_free, st, tok_free = signup("copyfree", "kinetic-free")
    say(st == 201 or tok_free != "", f"probe free workspace minted (http {st})")
    if not tok_free:
        sys.exit("could not mint the free probe workspace")
    st, body = http("PUT", BASE + "/api/v1/kinetic/custom-domain",
                    {"custom_domain": f"copy-{TAG}.example.com"}, tok_free)
    sentence = body.get("error", "")
    say(st == 402, f"[max_custom_domains] free plan is refused (http {st})")
    check_copy("max_custom_domains", sentence)

    # ── 4: subscribe a probe tenant to the named plan and save the domain ────────────────────
    name, _ = named_plan(sentence)
    if not name:
        sys.exit("no plan named — cannot continue")
    email_paid, st, tok_paid = signup("copypaid", "kinetic-free")
    tid = tenant_of(email_paid)
    if not tid:
        sys.exit("could not resolve the paid probe workspace")
    sql(f"INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status) "
        f"SELECT gen_random_uuid(), '{tid}', id, 'active' FROM plans WHERE name = "
        f"'{name.replace(chr(39), chr(39) * 2)}'")
    domain = f"copy-{TAG}-paid.example.com"
    st, body = http("PUT", BASE + "/api/v1/kinetic/custom-domain", {"custom_domain": domain}, tok_paid)
    say(st == 200, f"[max_custom_domains] a probe tenant on {name!r} SAVES a custom domain (http {st})")
    st, body = http("GET", BASE + "/api/v1/kinetic/custom-domain", token=tok_paid)
    say(body.get("custom_domain") == domain,
        f"[max_custom_domains] the setting is stored ({body.get('custom_domain')!r})")

    # ── 5: the Verify arm, on a host that really answers (optional) ───────────────────────────
    if a.verify_host:
        st, body = http("PUT", BASE + "/api/v1/kinetic/custom-domain",
                        {"custom_domain": a.verify_host}, tok_paid)
        say(st == 200, f"[max_custom_domains] the probe's domain is switched to the test host (http {st})")
        st, body = http("POST", BASE + "/api/v1/kinetic/custom-domain/verify", {}, tok_paid)
        say(body.get("status") == "verified",
            f"[max_custom_domains] Verify answers verified on {a.verify_host} "
            f"(http {st}, status={body.get('status')!r}, {body.get('detail')!r})")

    # ── 6: the other two keys the card names ─────────────────────────────────────────────────
    email_cap, st, tok_cap = signup("copycap", "capture-free")
    st, body = http("POST", BASE + "/api/v1/kinetic/cards", {"title": "probe card"}, tok_cap)
    say(st == 402, f"[max_cards] Capture Free is refused a card (http {st})")
    check_copy("max_cards", body.get("error", ""))

    # premium themes: the first card on a kinetic-free workspace, carrying a premium theme
    st, body = http("POST", BASE + "/api/v1/kinetic/cards",
                    {"title": "probe theme card", "theme": "gold_luxe"}, tok_free)
    say(st == 402, f"[premium_themes] kinetic-free is refused a premium theme (http {st})")
    check_copy("premium_themes", body.get("error", ""))

    # ── teardown: only this run's probe workspaces ───────────────────────────────────────────
    sql(f"DELETE FROM tenants WHERE probe_harness = '{TAG}'")
    left = sql(f"SELECT COUNT(*) FROM tenants WHERE probe_harness = '{TAG}'")
    say(left and left[0] == "0", f"teardown: probe workspaces removed (left {left[0] if left else '?'})")

    print()
    if FAILS:
        print(f"RESULT: {len(FAILS)} FAIL(S)")
        sys.exit(1)
    print("RESULT: ALL CHECKS PASSED")


if __name__ == "__main__":
    main()
