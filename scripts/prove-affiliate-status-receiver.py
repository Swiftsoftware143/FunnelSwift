#!/usr/bin/env python3
"""Prove the affiliate STATUS receiver live (kanban t_15c98d09).

Real HTTP requests against the deployed flagship, signed with the value each SENDER app actually
holds in its own `admin_settings.affiliate_hmac_secret` — the same secret its `sign()` uses. The
secrets are read from the live databases and never printed.

Proves, in order:
  1. a fixture referral (probe tenant) shows no movement before the event
  2. a bad signature answers 401 and writes NOTHING
  3. MissedCall's secret -> 200 {"status":"recorded"}, one dated movement row, dashboard badge
     reads plan + Upgraded
  4. the same body replayed -> 200 {"status":"already-recorded"}, still ONE row
  5. ADASwift's secret cannot speak as MissedCall (401)
  6. ADASwift's own secret -> 200 recorded
  7. a stale (60-day-old) timestamp -> 401, no row
  8. sweep: every probe row removed

Everything it creates is named `PROBE-t15c98d09` / `probe-t15c98d09@…` and is deleted at the end,
so a re-run starts clean.
"""
import base64
import hashlib
import hmac
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

ENV_FILE = "/etc/swift/env/funnelswift.env"
APP = "http://127.0.0.1:8080"
PUBLIC = "https://app.funnelswift.net"
ROUTE = "/api/internal/events/user-upgraded"

PROBE_AFFILIATE = "b7c1c0de-7e2a-4f43-9a2e-5b8a1c6f15c9"  # a probe affiliate id (uuid: the contract's shape)
PROBE_EMAIL = "probe-t15c98d09@swiftsoftware.dev"
PROBE_USER_EMAIL = "probe-t15c98d09-user@swiftsoftware.dev"
PROBE_TENANT = "73b9a96a-901b-49b6-a69a-d5b98b845c80"  # probe-canary-a (test workspace)

ok = 0
failed = 0


def check(label, cond, detail=""):
    global ok, failed
    if cond:
        ok += 1
        print(f"  PASS  {label}" + (f"  [{detail}]" if detail else ""))
    else:
        failed += 1
        print(f"  FAIL  {label}" + (f"  [{detail}]" if detail else ""))


def env(path):
    out = {}
    with open(path) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            out[k.strip()] = v.strip().strip('"').strip("'")
    return out


E = env(ENV_FILE)
BASE = E["MIGRATION_DATABASE_URL"].replace("localhost", "127.0.0.1").rsplit("/", 1)[0]
JWT_SECRET = E.get("JWT_SECRET", "")
if not JWT_SECRET:
    sys.exit("JWT_SECRET missing from " + ENV_FILE)


def psql(dsn, sql, tuples=True):
    cmd = ["psql", dsn, "-tAqX", "-v", "ON_ERROR_STOP=1", "-F", "|", "-c", sql]
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"psql failed: {r.stderr.strip()[:300]}")
    rows = [ln for ln in r.stdout.splitlines() if ln != ""]
    if not tuples:
        return rows
    return [ln.split("|") for ln in rows]


def secret_for(app):
    rows = psql(
        f"{BASE}/{app}",
        "SELECT value #>> '{}' FROM admin_settings WHERE key='affiliate_hmac_secret'",
    )
    if not rows or not rows[0][0]:
        raise RuntimeError(f"{app} holds no affiliate_hmac_secret")
    return rows[0][0]


def b64u(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def jwt_for(user_id, tenant_id, email, role="user"):
    now = int(time.time())
    header = {"alg": "HS256", "typ": "JWT"}
    claims = {
        "sub": user_id,
        "tenant_id": tenant_id,
        "email": email,
        "role": role,
        "iat": now,
        "exp": now + 3600,
        "aud": "funnelswift-api",
        "iss": "funnelswift",
    }
    signing_input = (
        b64u(json.dumps(header, separators=(",", ":")).encode())
        + "."
        + b64u(json.dumps(claims, separators=(",", ":")).encode())
    )
    sig = hmac.new(JWT_SECRET.encode(), signing_input.encode(), hashlib.sha256).digest()
    return signing_input + "." + b64u(sig)


def http(method, url, body: bytes, headers=None):
    req = urllib.request.Request(url, data=body, method=method)
    # Cloudflare answers 1010 to urllib's default UA (measured on the public host); a normal UA is
    # what any real client sends.
    req.add_header("User-Agent", "FunnelSwift-affiliate-proof/1.0")
    for k, v in (headers or {}).items():
        req.add_header(k, v)
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


def sign(secret, ts, body):
    mac = hmac.new(secret.encode(), f"{ts}.".encode() + body, hashlib.sha256).hexdigest()
    return f"sha256={mac}"


def send(secret, body: bytes, ts=None):
    ts = ts or str(int(time.time()))
    return http(
        "POST",
        APP + ROUTE,
        body,
        {
            "Content-Type": "application/json",
            "X-Timestamp": ts,
            "X-Signature": sign(secret, ts, body),
        },
    )


def dashboard(token):
    status, text = http(
        "POST",
        APP + "/api/v1/affiliate/dashboard",
        b"{}",
        {"Content-Type": "application/json", "Authorization": "Bearer " + token},
    )
    if status != 200:
        return status, None
    return status, json.loads(text)


def referral(dash, email):
    for r in (dash or {}).get("referrals", []):
        if (r.get("email") or "").lower() == email.lower():
            return r
    return None


def movement_count():
    rows = psql(
        f"{BASE}/funnelswift",
        "SELECT count(*) FROM affiliate_plan_movements WHERE event_key LIKE "
        f"'user-upgraded:%:{PROBE_AFFILIATE}:%'",
    )
    return int(rows[0][0]) if rows else 0


def sweep():
    psql(
        f"{BASE}/funnelswift",
        "DELETE FROM affiliate_plan_movements WHERE affiliate_id='" + PROBE_AFFILIATE + "'",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        "DELETE FROM affiliate_plan_movements WHERE event_key LIKE 'user-upgraded:%' AND lead_id IN "
        f"(SELECT id FROM leads WHERE email IN ('{PROBE_EMAIL}','{PROBE_USER_EMAIL}'))",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        f"DELETE FROM leads WHERE email IN ('{PROBE_EMAIL}','{PROBE_USER_EMAIL}')",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        f"DELETE FROM affiliates WHERE id='{PROBE_AFFILIATE}' OR email='{PROBE_USER_EMAIL}'",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        f"DELETE FROM users WHERE email='{PROBE_USER_EMAIL}'",
        tuples=False,
    )


def create_fixture():
    user_id = str(uuid.uuid4())
    psql(
        f"{BASE}/funnelswift",
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role) VALUES "
        f"('{user_id}','{PROBE_TENANT}','{PROBE_USER_EMAIL}','probe-no-login',"
        "'probe t15c98d09','user')",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        "INSERT INTO affiliates (id, tenant_id, name, email, commission_rate, user_id) VALUES "
        f"('{PROBE_AFFILIATE}','{PROBE_TENANT}','probe t15c98d09','{PROBE_USER_EMAIL}',20,'{user_id}')",
        tuples=False,
    )
    psql(
        f"{BASE}/funnelswift",
        "INSERT INTO leads (id, tenant_id, name, email, source, created_by) VALUES "
        f"('{uuid.uuid4()}','{PROBE_TENANT}','probe t15c98d09','{PROBE_EMAIL}','affiliate','{user_id}')",
        tuples=False,
    )
    return user_id


def main():
    print("== fixture ==")
    sweep()
    user_id = create_fixture()
    token = jwt_for(user_id, PROBE_TENANT, PROBE_USER_EMAIL)
    status, dash = dashboard(token)
    check("the affiliate's dashboard answers for the probe referral", status == 200, f"http {status}")
    row = referral(dash, PROBE_EMAIL)
    check("the referral is listed before any event", row is not None)
    check(
        "no movement and no plan yet",
        row is not None and row.get("last_movement") is None and row.get("plan") is None,
        f"plan={row and row.get('plan')} last={row and row.get('last_movement')}",
    )

    mc = secret_for("missedcallrespondr")
    ada = secret_for("adaswift")

    # ── a bad signature writes nothing ────────────────────────────────────────────────────────
    print("== negative: signature ==")
    body = json.dumps(
        {
            "email": PROBE_EMAIL,
            "target_app_slug": "missedcallrespondr",
            "affiliate_id": PROBE_AFFILIATE,
            "new_plan_tier": "starter",
        },
        separators=(",", ":"),
    ).encode()
    ts = str(int(time.time()))
    status, text = http(
        "POST",
        APP + ROUTE,
        body,
        {"Content-Type": "application/json", "X-Timestamp": ts, "X-Signature": "sha256=" + "00" * 32},
    )
    check("a wrong signature answers 401", status == 401, f"http {status} {text[:80]}")
    check("nothing was written", movement_count() == 0)

    # ── MissedCall's own secret ──────────────────────────────────────────────────────────────
    print("== MissedCall Respondr signs (its own stored secret) ==")
    status, text = send(mc, body, ts)
    check('first delivery answers 200 {"status":"recorded"}', status == 200 and '"recorded"' in text, f"http {status} {text}")
    check("exactly one movement row", movement_count() == 1)
    meta = psql(
        f"{BASE}/funnelswift",
        "SELECT movement, to_plan, tenant_id, lead_id IS NOT NULL, affiliate_id, to_price "
        "FROM affiliate_plan_movements WHERE affiliate_id='" + PROBE_AFFILIATE + "'",
    )[0]
    check(
        "the row is a dated upgrade on the probe workspace, filed to the lead and the affiliate",
        meta[0] == "upgrade" and meta[1] == "starter" and meta[2] == PROBE_TENANT and meta[3] == "t"
        and meta[4] == PROBE_AFFILIATE,
        "|".join(meta),
    )

    status, dash = dashboard(token)
    row = referral(dash, PROBE_EMAIL)
    check(
        "the affiliate's dashboard badge reads Upgraded, with the seated plan",
        row is not None and row.get("last_movement") == "upgrade" and row.get("plan") == "starter"
        and row.get("pays") is True,
        f"plan={row and row.get('plan')} pays={row and row.get('pays')} last={row and row.get('last_movement')}",
    )
    check(
        "the movement also appears on the dated timeline",
        any(m.get("to_plan") == "starter" and m.get("movement") == "upgrade"
            for m in (dash or {}).get("movements", [])),
    )

    # ── replay ───────────────────────────────────────────────────────────────────────────────
    print("== replay ==")
    status, text = send(mc, body, ts)
    check('replay answers 200 {"status":"already-recorded"}', status == 200 and "already-recorded" in text, f"http {status} {text}")
    check("still exactly ONE movement row", movement_count() == 1)
    status, dash2 = dashboard(token)
    row2 = referral(dash2, PROBE_EMAIL)
    check(
        "the badge is unchanged by the replay",
        row2 is not None and row2.get("last_movement") == "upgrade" and row2.get("plan") == "starter",
    )

    # ── one app's secret cannot speak as the other ───────────────────────────────────────────
    print("== cross-app secret ==")
    status, text = send(ada, body, str(int(time.time())))
    check("ADASwift's secret claiming missedcallrespondr is refused with 401", status == 401, f"http {status}")
    check("nothing new was written", movement_count() == 1)

    # ── ADASwift's own secret, its own slug ─────────────────────────────────────────────────
    print("== ADASwift signs (its own stored secret) ==")
    ada_body = json.dumps(
        {
            "email": PROBE_EMAIL,
            "target_app_slug": "adaswift",
            "affiliate_id": PROBE_AFFILIATE,
            "new_plan_tier": "pro",
        },
        separators=(",", ":"),
    ).encode()
    status, text = send(ada, ada_body, str(int(time.time())))
    check('answers 200 {"status":"recorded"}', status == 200 and '"recorded"' in text, f"http {status} {text}")
    check("a second, distinct movement row exists", movement_count() == 2)

    # ── stale timestamp ─────────────────────────────────────────────────────────────────────
    print("== stale signature ==")
    old = str(int(time.time()) - 60 * 24 * 3600)
    status, text = send(mc, body, old)
    check("a 60-day-old signed event answers 401", status == 401, f"http {status}")
    check("no extra row", movement_count() == 2)

    # ── the same door through the public host, for senders that use the URL ──────────────────
    print("== public host ==")
    pub_ts = str(int(time.time()))
    pub_body = json.dumps(
        {
            "email": PROBE_EMAIL,
            "target_app_slug": "missedcallrespondr",
            "affiliate_id": PROBE_AFFILIATE,
            "new_plan_tier": "starter2",
        },
        separators=(",", ":"),
    ).encode()
    status, text = http(
        "POST",
        PUBLIC + ROUTE,
        pub_body,
        {"Content-Type": "application/json", "X-Timestamp": pub_ts, "X-Signature": sign(mc, pub_ts, pub_body)},
    )
    check("the route is reachable on the public host too", status == 200 and '"recorded"' in text, f"http {status} {text[:80]}")

    # ── sweep ───────────────────────────────────────────────────────────────────────────────
    print("== sweep ==")
    sweep()
    left = psql(
        f"{BASE}/funnelswift",
        "SELECT (SELECT count(*) FROM affiliate_plan_movements WHERE affiliate_id='"
        + PROBE_AFFILIATE
        + "'), (SELECT count(*) FROM leads WHERE email='"
        + PROBE_EMAIL
        + "'), (SELECT count(*) FROM affiliates WHERE id='"
        + PROBE_AFFILIATE
        + "'), (SELECT count(*) FROM users WHERE email='"
        + PROBE_USER_EMAIL
        + "')",
    )[0]
    check("every probe row is gone", left == ["0", "0", "0", "0"], "|".join(left))

    print(f"\n== RESULT: {ok} passed, {failed} failed ==")
    sys.exit(0 if failed == 0 else 1)


if __name__ == "__main__":
    main()
