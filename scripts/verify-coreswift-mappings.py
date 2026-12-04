#!/usr/bin/env python3
"""
verify-coreswift-mappings.py — proof for the FunnelSwift CoreSwift tag-to-list routing
(kanban t_83b97e41), run against a SCRATCH database copy and a STUB hub.

It never writes to the live database and never contacts the real CoreSwift hub: the
probe tenant's provider_keys.base_url is pointed at the in-process stub before the app
boots, and the stub is the only thing listening on the address the app resolves.

Scenarios (each prints PASS/FAIL):
  a. two tags -> two lists:  lead A "Driver Applicant" -> list A; lead B "Attorney" -> list B;
      both rows carry 'pushed' and name the matched rule in coreswift_sync_detail.
  b. priority:             a lead carrying BOTH tags goes ONLY to the higher-priority rule's list.
  c. enabled:false / reorder: a disabled rule never routes; reordering changes the winner.
  d. no match -> legacy:   a lead no rule matches keeps the single list_id behaviour.
  e. PUT atomic + GET round-trip + non-uuid list id refused in words (400).
  f. reachable by API key: a minted api_keys bearer reads the same document.

Usage: python3 scripts/verify-coreswift-mappings.py
Run from the app repo root (the binary boots against ./migrations).
"""

import base64
import atexit
import hashlib
import hmac
import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(REPO, "target", "release", "funnelswift")
CONTAINER = "funnelswift"
PGCONTAINER = "swift-postgres"

PROBE_TENANT = "11db3aeb-a1e0-4ab4-8acf-8caec5b37518"
PROBE_USER = "9fb872df-e8e8-4ae1-9a41-4efd35ff3876"
PROBE_EMAIL = "swiftsoftware143@yahoo.com"


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def pg(args, pw, input_bytes=None):
    cmd = ["docker", "exec", "-e", f"PGPASSWORD={pw}",
           "-e", "PGOPTIONS=-c lock_timeout=15s -c statement_timeout=600s"]
    if input_bytes is not None:
        cmd.append("-i")
    cmd += [PGCONTAINER] + args
    return subprocess.run(cmd, capture_output=True, text=True, input=input_bytes, timeout=900)


def psql(db, sql, pw):
    return pg(["psql", "-U", "swift", "-d", db, "-tAc", sql], pw).stdout.strip()


def live_env():
    out = subprocess.run(
        ["docker", "exec", CONTAINER, "sh", "-c", 'tr "\\0" "\\n" < /proc/1/environ'],
        capture_output=True, text=True, check=True,
    ).stdout
    env = {}
    for line in out.splitlines():
        if "=" in line:
            k, _, v = line.partition("=")
            env[k] = v
    return env


def free_port():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def b64url(b):
    return base64.urlsafe_b64encode(b).rstrip(b"=").decode()


def make_jwt(secret, sub, tenant_id, email, role="admin"):
    header = {"alg": "HS256", "typ": "JWT"}
    now = int(time.time())
    payload = {
        "sub": sub,
        "tenant_id": tenant_id,
        "email": email,
        "role": role,
        "iat": now,
        "exp": now + 3600,
        "iss": "funnelswift",
        "aud": "funnelswift-api",
    }
    seg = lambda d: b64url(json.dumps(d, separators=(",", ":")).encode())
    signing = f"{seg(header)}.{seg(payload)}"
    sig = hmac.new(secret.encode(), signing.encode(), hashlib.sha256).digest()
    return f"{signing}.{b64url(sig)}"


def http(method, url, token=None, body=None, timeout=10):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, json.loads(r.read().decode() or "{}")
    except urllib.error.HTTPError as e:
        try:
            detail = json.loads(e.read().decode() or "{}")
        except Exception:
            detail = {}
        return e.code, detail


class Stub:
    """Records POST bodies to /api/external/contacts; answers 200 on demand."""

    def __init__(self, port):
        self.port = port
        self.requests = []
        self.lock = threading.Lock()
        outer = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _read(self):
                n = int(self.headers.get("Content-Length", 0) or 0)
                raw = self.rfile.read(n) if n else b""
                return json.loads(raw.decode() or "{}") if raw else {}

            def do_POST(self):
                body = self._read()
                with outer.lock:
                    outer.requests.append({
                        "path": self.path,
                        "body": body,
                        "auth": self.headers.get("Authorization", ""),
                    })
                self._reply(200, {"ok": True})

            def _reply(self, code, obj):
                raw = json.dumps(obj).encode()
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

        self.httpd = ThreadingHTTPServer(("127.0.0.1", port), H)
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)

    def start(self):
        self.thread.start()

    def stop(self):
        self.httpd.shutdown()
        self.httpd.server_close()

    def count(self):
        with self.lock:
            return len(self.requests)

    def bodies(self):
        with self.lock:
            return [r["body"] for r in self.requests]


results = []


def check(name, ok, detail=""):
    results.append((name, ok, detail))
    print(f"  [{'PASS' if ok else 'FAIL'}] {name}" + (f" — {detail}" if detail else ""))


def main():
    live = live_env()
    url = live["DATABASE_URL"]
    pw = urllib.parse.unquote(urllib.parse.urlparse(url).password or "")
    jwt_secret = live["JWT_SECRET"]
    enc_secret = live["PROVIDER_KEY_ENC_SECRET"]

    probe_db = f"cs_map_probe_funnelswift_{os.getpid()}"
    app_port = free_port()
    stub_port = free_port()

    # 1. scratch database: copy of live, never the live database.
    pg(["dropdb", "-U", "swift", "--if-exists", probe_db], pw)
    pg(["createdb", "-U", "swift", probe_db], pw)
    dump = pg(["pg_dump", "-U", "swift", "funnelswift"], pw)
    load = pg(["psql", "-U", "swift", "-d", probe_db], pw, input_bytes=dump.stdout)
    if load.returncode != 0:
        print("FATAL: pg_dump | psql into probe failed:", load.stderr[-2000:])
        sys.exit(2)
    print(f"scratch db {probe_db} provisioned (copy of live)")

    # Confirm the probe tenant/user exist in the copy.
    tid = psql(probe_db, f"SELECT id FROM tenants WHERE id='{PROBE_TENANT}'", pw)
    uid = psql(probe_db, f"SELECT id FROM users WHERE id='{PROBE_USER}' AND is_active", pw)
    assert tid and uid, "probe tenant/user not found in scratch copy"
    print(f"probe tenant {tid} user {uid}")

    # Point the tenant's coreswift key at the stub (in-process, never the real hub).
    stub_url = f"http://127.0.0.1:{stub_port}"
    psql(probe_db,
         f"UPDATE provider_keys SET base_url='{stub_url}' "
         f"WHERE provider='coreswift' AND is_active AND tenant_id='{PROBE_TENANT}'", pw)

    # Start clean: no sync switch, no routing rules.
    psql(probe_db,
         f"DELETE FROM tenant_settings WHERE tenant_id='{PROBE_TENANT}' "
         f"AND key IN ('coreswift_sync','coreswift_mappings')", pw)

    token = make_jwt(jwt_secret, PROBE_USER, PROBE_TENANT, PROBE_EMAIL)

    # 2. stub hub
    stub = Stub(stub_port)
    stub.start()

    # 3. boot the freshly built release binary against the probe DB + stub.
    env = {
        "DATABASE_URL": f"postgres://swift:{pw}@localhost:5432/{probe_db}",
        "HOST": "127.0.0.1",
        "PORT": str(app_port),
        "JWT_SECRET": jwt_secret,
        "PROVIDER_KEY_ENC_SECRET": enc_secret,
        "INTERNAL_SYNC_KEY": live.get("INTERNAL_SYNC_KEY", ""),
        "CORESWIFT_URL": stub_url,
        "EMAIL_SENDING_PAUSED": "1",
        "RUST_LOG": "warn",
    }
    logf = open(f"/tmp/{probe_db}.boot.log", "w")
    proc = subprocess.Popen([BIN], env=env, cwd=REPO, stdout=logf, stderr=subprocess.STDOUT)
    print(f"booted {BIN} pid={proc.pid} port={app_port} stub={stub_url}")

    # Safety net: however main() exits (assert, early return, normal), tear the probe binary and the
    # scratch database down so a red check cannot leave a live probe process or a stray database.
    def _cleanup():
        if proc.poll() is None:
            proc.kill()
        try:
            stub.stop()
        except Exception:
            pass
        try:
            pg(["dropdb", "-U", "swift", "--if-exists", "--force", probe_db], pw)
        except Exception:
            pass

    atexit.register(_cleanup)

    base = f"http://127.0.0.1:{app_port}"

    def wait_ready(timeout=60):
        t0 = time.time()
        while time.time() - t0 < timeout:
            try:
                with urllib.request.urlopen(f"{base}/api/health", timeout=3) as r:
                    if r.status in (200, 401, 403, 404, 405):
                        return True
            except Exception:
                pass
            time.sleep(1)
        return False

    if not wait_ready():
        print("FATAL: app did not become ready")
        print(open(logf.name).read()[-3000:])
        sys.exit(2)
    print("app ready")

    pid = os.getpid()

    def capture(tag, email):
        body = {
            "name": "Routing Probe",
            "email": email,
            "phone": "+1 305 555 0199",
            "company": "Acme Tech",
            "source": "verify",
            "tags": [tag],
        }
        return http("POST", f"{base}/api/v1/leads", token, body)

    def capture_two(tags, email):
        body = {
            "name": "Routing Probe",
            "email": email,
            "phone": "+1 305 555 0199",
            "company": "Acme Tech",
            "source": "verify",
            "tags": tags,
        }
        return http("POST", f"{base}/api/v1/leads", token, body)

    def lead_row(email):
        return psql(probe_db,
                    f"SELECT coreswift_sync_status || '|' || COALESCE(coreswift_sync_detail,'') "
                    f"FROM leads WHERE tenant_id='{PROBE_TENANT}' AND email='{email}' "
                    f"ORDER BY created_at DESC LIMIT 1", pw)

    def put_mappings(rules):
        return http("PUT", f"{base}/api/v1/integrations/coreswift/mappings", token,
                    {"mappings": rules})

    def get_mappings(tok=None):
        return http("GET", f"{base}/api/v1/integrations/coreswift/mappings", tok or token)

    list_a = str(uuid.uuid4())  # "Driver Applicants"
    list_b = str(uuid.uuid4())  # "B2B Accounts"
    legacy = str(uuid.uuid4())  # the workspace's single default list

    # Enable the single-list switch (the legacy default the routing rules override).
    code, resp = http("PUT", f"{base}/api/v1/integrations/coreswift/sync", token,
                      {"enabled": True, "list_id": legacy, "tags": []})
    check("setup: sync switch enabled", code == 200, f"code={code}")

    # ── e (part 1): non-uuid list id is refused in words ──
    code, resp = put_mappings([{"lead_tag": "Attorney", "coreswift_list_id": "not-a-uuid",
                                "coreswift_tags": [], "enabled": True}])
    check("e: non-uuid list id refused 400", code == 400, f"code={code} resp={resp}")
    err = json.dumps(resp).lower()
    check("e: refusal names the uuid problem",
          "uuid" in err or "list id" in err, f"resp={resp}")

    # ── a: two tags -> two lists ──
    code, resp = put_mappings([
        {"lead_tag": "Driver Applicant", "coreswift_list_id": list_a,
         "coreswift_tags": ["driver"], "enabled": True},
        {"lead_tag": "Attorney", "coreswift_list_id": list_b,
         "coreswift_tags": ["legal"], "enabled": True},
    ])
    check("a: mappings write answers 200", code == 200, f"code={code} resp={resp}")
    check("a: GET round-trips 2 rules", len((resp.get("mappings") or [])) == 2,
          f"n={len(resp.get('mappings') or [])}")

    before = stub.count()
    code, _ = capture("Driver Applicant", f"driver-a-{pid}@acmetech.co")
    check("a: driver lead captured 201", code == 201, f"code={code}")
    time.sleep(2)
    code, _ = capture("Attorney", f"attorney-b-{pid}@acmetech.co")
    check("a: attorney lead captured 201", code == 201, f"code={code}")
    time.sleep(2)

    bodies = stub.bodies()
    by_a = [b for b in bodies if b.get("email") == f"driver-a-{pid}@acmetech.co"]
    by_b = [b for b in bodies if b.get("email") == f"attorney-b-{pid}@acmetech.co"]
    check("a: driver lead -> list A", bool(by_a) and by_a[-1].get("list_id") == list_a,
          f"list={by_a[-1].get('list_id') if by_a else None}")
    check("a: attorney lead -> list B", bool(by_b) and by_b[-1].get("list_id") == list_b,
          f"list={by_b[-1].get('list_id') if by_b else None}")
    check("a: mapped tags applied",
          bool(by_a) and "driver" in by_a[-1].get("tags", [])
          and bool(by_b) and "legal" in by_b[-1].get("tags", []),
          f"a_tags={by_a[-1].get('tags') if by_a else None} b_tags={by_b[-1].get('tags') if by_b else None}")

    ra = lead_row(f"driver-a-{pid}@acmetech.co")
    rb = lead_row(f"attorney-b-{pid}@acmetech.co")
    check("a: driver row pushed + names rule", ra.startswith("pushed|") and list_a in ra,
          f"row={ra!r}")
    check("a: attorney row pushed + names rule", rb.startswith("pushed|") and list_b in rb,
          f"row={rb!r}")

    # ── b: priority — a lead with BOTH tags goes ONLY to the higher-priority rule ──
    before = stub.count()
    code, _ = capture_two(["Driver Applicant", "Attorney"], f"both-b-{pid}@acmetech.co")
    check("b: both-tags lead captured 201", code == 201, f"code={code}")
    time.sleep(2)
    both = [b for b in stub.bodies()[before:]
            if b.get("email") == f"both-b-{pid}@acmetech.co"]
    check("b: exactly one push for the both-tags lead", len(both) == 1, f"n={len(both)}")
    check("b: higher-priority rule (Driver Applicant) won",
          bool(both) and both[-1].get("list_id") == list_a,
          f"list={both[-1].get('list_id') if both else None}")

    # ── c (part 1): enabled:false rule never routes ──
    code, _ = put_mappings([
        {"lead_tag": "Attorney", "coreswift_list_id": list_b,
         "coreswift_tags": ["legal"], "enabled": False},
        {"lead_tag": "Driver Applicant", "coreswift_list_id": list_a,
         "coreswift_tags": ["driver"], "enabled": True},
    ])
    check("c: disabled-rule write answers 200", code == 200, f"code={code}")
    before = stub.count()
    code, _ = capture("Attorney", f"attorney-disabled-{pid}@acmetech.co")
    time.sleep(2)
    dis = [b for b in stub.bodies()[before:]
           if b.get("email") == f"attorney-disabled-{pid}@acmetech.co"]
    check("c: disabled rule does not route", bool(dis) and dis[-1].get("list_id") == legacy,
          f"list={dis[-1].get('list_id') if dis else None} (expected legacy {legacy})")

    # ── c (part 2): reordering changes the winner ──
    code, _ = put_mappings([
        {"lead_tag": "Attorney", "coreswift_list_id": list_b,
         "coreswift_tags": ["legal"], "enabled": True},
        {"lead_tag": "Driver Applicant", "coreswift_list_id": list_a,
         "coreswift_tags": ["driver"], "enabled": True},
    ])
    check("c: reordered write answers 200", code == 200, f"code={code}")
    before = stub.count()
    code, _ = capture_two(["Driver Applicant", "Attorney"], f"both-reordered-{pid}@acmetech.co")
    time.sleep(2)
    reo = [b for b in stub.bodies()[before:]
           if b.get("email") == f"both-reordered-{pid}@acmetech.co"]
    check("c: reordering changes the winner (Attorney now first)",
          bool(reo) and reo[-1].get("list_id") == list_b,
          f"list={reo[-1].get('list_id') if reo else None}")

    # ── d: no rule matches -> legacy single list_id ──
    before = stub.count()
    code, _ = capture("Random Unmatched", f"nomatch-d-{pid}@acmetech.co")
    time.sleep(2)
    nm = [b for b in stub.bodies()[before:]
          if b.get("email") == f"nomatch-d-{pid}@acmetech.co"]
    check("d: unmatched lead keeps legacy list", bool(nm) and nm[-1].get("list_id") == legacy,
          f"list={nm[-1].get('list_id') if nm else None}")

    # ── e (part 2): PUT replaces atomically + GET round-trips ──
    code, resp = put_mappings([
        {"lead_tag": "Only One", "coreswift_list_id": list_a,
         "coreswift_tags": [], "enabled": True},
    ])
    check("e: replace answers 200", code == 200, f"code={code}")
    code, got = get_mappings()
    check("e: GET round-trips the replaced set", code == 200 and len(got.get("mappings", [])) == 1
          and got["mappings"][0]["lead_tag"] == "Only One"
          and got["mappings"][0]["priority"] == 1,
          f"code={code} mappings={got.get('mappings')}")
    check("e: empty set round-trips to zero",
          put_mappings([])[0] == 200 and len(get_mappings()[1].get("mappings", [])) == 0,
          f"mappings={get_mappings()[1].get('mappings')}")

    # ── f: reachable by API key ──
    # Mint an api_keys row directly (auth only reads key_hash + revoked_at + live creator).
    apitok = "fs_" + "a" * 64
    key_hash = hashlib.sha256(apitok.encode()).hexdigest()
    # One LIVE key per tenant (partial unique index `idx_api_keys_tenant_live_unique`), so retire the
    # probe tenant's existing live key in the SCRATCH copy before inserting ours.
    psql(probe_db,
         f"UPDATE api_keys SET revoked_at = now() "
         f"WHERE tenant_id='{PROBE_TENANT}' AND revoked_at IS NULL", pw)
    # key_sealed is NOT NULL and CHECK-constrained to the `enc:v1:` envelope; it is only read by the
    # reveal door, never by auth, so a placeholder envelope is enough for this reachability proof.
    psql(probe_db,
         f"INSERT INTO api_keys (id, tenant_id, name, key_prefix, key_hash, key_sealed, created_by) "
         f"VALUES (gen_random_uuid(), '{PROBE_TENANT}', 'verify', '{apitok[:12]}', "
         f"'{key_hash}', 'enc:v1:verify-only', '{PROBE_USER}')", pw)
    assert psql(probe_db, f"SELECT count(*) FROM api_keys WHERE key_hash='{key_hash}'", pw) == "1", \
        "api_keys probe row did not insert"
    # Restore the two rules so the API-key read has something to show.
    put_mappings([
        {"lead_tag": "Driver Applicant", "coreswift_list_id": list_a,
         "coreswift_tags": [], "enabled": True},
        {"lead_tag": "Attorney", "coreswift_list_id": list_b,
         "coreswift_tags": [], "enabled": True},
    ])
    code, got = get_mappings(tok=apitok)
    check("f: mappings reachable by API key", code == 200 and len(got.get("mappings", [])) == 2,
          f"code={code} n={len(got.get('mappings', []))}")

    # ── f (part 2): reachable by MCP ──
    def mcp_tool(name, args=None):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"name": name, "arguments": args or {}}}).encode()
        req = urllib.request.Request(f"{base}/mcp", data=body,
                                     headers={"Content-Type": "application/json",
                                              "Authorization": f"Bearer {apitok}"})
        with urllib.request.urlopen(req, timeout=30) as r:
            resp = json.load(r)
        if "error" in resp:
            return False, resp["error"]
        result = resp.get("result", {})
        if result.get("isError"):
            return False, result
        text = (result.get("content") or [{}])[0].get("text", "")
        try:
            return True, json.loads(text)
        except json.JSONDecodeError:
            return True, text

    ok, data = mcp_tool("get_coreswift_mappings")
    check("f: MCP get_coreswift_mappings reads the set",
          ok and isinstance(data, dict) and len(data.get("mappings", [])) == 2,
          f"ok={ok} data={data}")
    ok, _ = mcp_tool("set_coreswift_mappings", {
        "mappings": [{"lead_tag": "Attorney", "coreswift_list_id": list_b,
                      "coreswift_tags": [], "enabled": True}],
    })
    check("f: MCP set_coreswift_mappings replaces", ok, f"ok={ok}")
    ok, data = mcp_tool("get_coreswift_mappings")
    check("f: MCP write is visible to the read",
          ok and isinstance(data, dict) and len(data.get("mappings", [])) == 1
          and data["mappings"][0]["lead_tag"] == "Attorney",
          f"ok={ok} data={data}")

    # ── teardown ──
    proc.send_signal(signal.SIGTERM)
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
    stub.stop()
    logf.close()
    # FORCE tears down any lingering pool connection so the drop never fails with "in use".
    pg(["dropdb", "-U", "swift", "--if-exists", "--force", probe_db], pw)
    print(f"teardown: binary stopped, scratch db {probe_db} dropped")

    fails = [n for n, ok, _ in results if not ok]
    print()
    for n, ok, d in results:
        print(f"{'PASS' if ok else 'FAIL'}  {n}" + (f"  ({d})" if d else ""))
    print(f"RESULT: {'PASS' if not fails else 'FAIL'} ({len(results) - len(fails)}/{len(results)} checks)")
    sys.exit(0 if not fails else 1)


if __name__ == "__main__":
    main()
