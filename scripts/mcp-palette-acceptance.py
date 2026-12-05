#!/usr/bin/env python3
"""Acceptance proof for the kinetic card palette on ALL THREE doors (kanban t_c7844ec9).

David's four-gate rule (2026-12-05): an endpoint is not shipped until the same operation is on the
REST API, on the MCP door and on the UI, with the SAME validation. This script proves the first two
against the LIVE app on a scratch probe workspace:

  * `tools/list` advertises `apply_card_palette` (and the tool count includes it);
  * MCP `apply_card_palette` derives + SAVES a monochromatic palette; the row in `kinetic_cards`
    holds exactly the values the tool returned, `scheme`/`base_color` round-trip, and the gradient
    stops follow the final accent/background;
  * the REST twin `POST /api/v1/kinetic/cards/:id/palette` returns the SAME palette for the same
    base+mode (one server function, not two implementations);
  * an `analogous` call returns a different, still-readable palette on both doors;
  * a pinned, unreadable combination is REFUSED in words on both doors, and the stored row is
    unchanged (no partial write);
  * another workspace's card answers 404 on the REST door.

Probe accounts carry `tenants.probe_harness`, so every row this writes is test data and is removed
at the end. The proof never touches a real workspace or a real key.

Usage: python3 scripts/mcp-palette-acceptance.py [--base http://127.0.0.1:8080]
"""

import argparse
import hashlib
import json
import secrets
import subprocess
import sys
import urllib.error
import urllib.request
import uuid

ENV_FILE = "/etc/swift/env/funnelswift.env"
TAG = "mcp-palette-proof"


def database_url() -> str:
    with open(ENV_FILE) as handle:
        for line in handle:
            if line.startswith("DATABASE_URL="):
                return line.strip().split("=", 1)[1]
    raise SystemExit("DATABASE_URL not found in " + ENV_FILE)


def sql(query: str) -> str:
    out = subprocess.run(
        ["psql", database_url(), "-At", "-v", "ON_ERROR_STOP=1", "-c", query],
        capture_output=True,
        text=True,
    )
    if out.returncode != 0:
        raise SystemExit("SQL failed: " + out.stderr.strip() + "\n" + query)
    return out.stdout.strip()


def q(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


class Mcp:
    def __init__(self, base: str, key: str):
        self.url = base.rstrip("/") + "/mcp"
        self.key = key
        self.next_id = 1

    def call(self, method: str, params=None):
        body = json.dumps(
            {"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params or {}}
        ).encode()
        request = urllib.request.Request(
            self.url,
            data=body,
            headers={
                "Content-Type": "application/json",
                "Authorization": "Bearer " + self.key,
                "User-Agent": "funnelswift-palette-acceptance/1",
            },
        )
        self.next_id += 1
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)

    def tool(self, name: str, arguments=None):
        """Returns (ok, payload_or_error_text)."""
        response = self.call("tools/call", {"name": name, "arguments": arguments or {}})
        if "error" in response:
            return False, response["error"]
        result = response.get("result", {})
        content = result.get("content") or [{}]
        text = content[0].get("text", "")
        if result.get("isError"):
            return False, text
        try:
            return True, json.loads(text)
        except json.JSONDecodeError:
            return True, text


def http(base: str, method: str, path: str, key: str, body=None):
    data = None if body is None else json.dumps(body).encode()
    headers = {
        "Authorization": "Bearer " + key,
        "Content-Type": "application/json",
        # The edge answers a python-urllib User-Agent with 403; a named client is allowed.
        "User-Agent": "funnelswift-palette-acceptance/1",
    }
    request = urllib.request.Request(
        base.rstrip("/") + path, data=data, headers=headers, method=method
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            raw = response.read().decode()
            return response.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as error:
        raw = error.read().decode()
        try:
            parsed = json.loads(raw) if raw else None
        except json.JSONDecodeError:
            parsed = raw
        return error.code, parsed


COLOUR_KEYS = [
    "bg_color",
    "accent_color",
    "text_color",
    "button_bg_color",
    "button_text_color",
    "gradient_from",
    "gradient_to",
]


def colours(payload) -> dict:
    return {k: payload.get(k) for k in COLOUR_KEYS if isinstance(payload, dict)}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="http://127.0.0.1:8080")
    args = parser.parse_args()

    stamp = secrets.token_hex(4)
    checks = []

    def check(name: str, ok: bool, detail: str = ""):
        checks.append({"check": name, "ok": bool(ok), "detail": detail})
        print(("PASS  " if ok else "FAIL  ") + name + (("  — " + detail) if detail else ""))

    tenant, tenant_b = str(uuid.uuid4()), str(uuid.uuid4())
    user = str(uuid.uuid4())
    key_id = str(uuid.uuid4())
    secret = "fs_" + secrets.token_hex(32)
    prefix = secret[:8]
    key_hash = hashlib.sha256(secret.encode()).hexdigest()
    card_mcp, card_rest, card_foreign = str(uuid.uuid4()), str(uuid.uuid4()), str(uuid.uuid4())

    sql(
        "INSERT INTO tenants (id, name, slug, email, status, probe_harness) VALUES "
        f"({q(tenant)}, {q('Palette proof ' + stamp)}, {q('palette-proof-' + stamp)}, "
        f"{q('probe@example.invalid')}, 'active', {q(TAG)}), "
        f"({q(tenant_b)}, {q('Palette proof B ' + stamp)}, {q('palette-proof-b-' + stamp)}, "
        f"{q('probe@example.invalid')}, 'active', {q(TAG)});"
    )
    sql(
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active) VALUES "
        f"({q(user)}, {q(tenant)}, {q('probe-palette-' + stamp + '@example.invalid')}, "
        "'not-a-login', 'Palette proof', 'user', true);"
    )
    sql(
        "INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status) VALUES "
        f"(gen_random_uuid(), {q(tenant)}, (SELECT id FROM plans WHERE slug = 'kinetic-free'), 'active');"
    )
    sql(
        "INSERT INTO api_keys (id, tenant_id, name, key_prefix, key_hash, key_sealed, created_by) "
        f"VALUES ({q(key_id)}, {q(tenant)}, 'palette proof key', {q(prefix)}, {q(key_hash)}, "
        f"'enc:v1:probe-not-revealable', {q(user)});"
    )
    sql(
        "INSERT INTO kinetic_cards (id, user_id, tenant_id, slug, title) VALUES "
        f"({q(card_mcp)}, {q(user)}, {q(tenant)}, {q('proof-mcp-' + stamp)}, 'Palette MCP proof'), "
        f"({q(card_rest)}, {q(user)}, {q(tenant)}, {q('proof-rest-' + stamp)}, 'Palette REST proof'), "
        f"({q(card_foreign)}, {q(user)}, {q(tenant_b)}, {q('proof-foreign-' + stamp)}, 'Foreign card');"
    )

    try:
        mcp = Mcp(args.base, secret)
        mcp.call(
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "palette-proof", "version": "1"},
            },
        )
        tools = mcp.call("tools/list").get("result", {}).get("tools", [])
        names = sorted(t["name"] for t in tools)
        check("tools/list advertises apply_card_palette", "apply_card_palette" in names, f"{len(names)} tools")
        spec = next((t for t in tools if t["name"] == "apply_card_palette"), None)
        props = sorted((spec or {}).get("inputSchema", {}).get("properties", {}).keys())
        check(
            "the tool's schema names base + mode",
            spec is not None and "base" in props and "mode" in props,
            ",".join(props),
        )

        # ── MCP: monochromatic derives + saves ────────────────────────────────────
        ok, applied = mcp.tool(
            "apply_card_palette",
            {"id": card_mcp, "base": "#6366f1", "mode": "monochromatic"},
        )
        mono = colours(applied) if ok else {}
        check(
            "MCP apply_card_palette (monochromatic) returns five colours + gradient stops",
            ok and all(mono.get(k) for k in COLOUR_KEYS),
            json.dumps(mono)[:200],
        )
        row = sql(
            "SELECT concat_ws('|', bg_color, accent_color, text_color, button_bg_color, "
            f"button_text_color, gradient_from, gradient_to, scheme, base_color, gradient_type) "
            f"FROM kinetic_cards WHERE id = {q(card_mcp)}"
        ).split("|")
        stored = dict(zip(COLOUR_KEYS + ["scheme", "base_color", "gradient_type"], row))
        check(
            "the MCP call SAVED exactly those colours (row readback)",
            all(stored.get(k, "").lower() == str(mono.get(k, "")).lower() for k in COLOUR_KEYS),
            json.dumps(stored)[:240],
        )
        check(
            "scheme + base round-trip on the row",
            stored["scheme"] == "monochromatic" and stored["base_color"] == "#6366f1",
            stored["scheme"] + " / " + stored["base_color"],
        )
        check(
            "gradient stops follow the final accent/background",
            stored["gradient_from"].lower() == mono["accent_color"].lower()
            and stored["gradient_to"].lower() == mono["bg_color"].lower(),
            stored["gradient_from"] + " -> " + stored["gradient_to"],
        )
        ratios = (applied or {}).get("contrast") if ok else None
        check(
            "the response carries measured contrast ratios",
            isinstance(ratios, dict) and float(ratios.get("text_on_bg", 0)) >= 4.5,
            json.dumps(ratios)[:160],
        )

        # ── REST twin returns the SAME palette for the same base + mode ───────────
        status, rest_mono = http(
            args.base,
            "POST",
            f"/api/v1/kinetic/cards/{card_rest}/palette",
            secret,
            {"base": "#6366f1", "mode": "monochromatic"},
        )
        check(
            "REST POST palette (monochromatic) answers 200",
            status == 200 and isinstance(rest_mono, dict),
            f"status {status}",
        )
        check(
            "REST and MCP derive the IDENTICAL palette (one server function)",
            rest_mono is not None and colours(rest_mono) == mono,
            json.dumps(colours(rest_mono or {}))[:200],
        )

        # ── analogous is a different palette and still readable ───────────────────
        ok_a, applied_a = mcp.tool(
            "apply_card_palette", {"id": card_mcp, "base": "#6366f1", "mode": "analogous"}
        )
        analog = colours(applied_a) if ok_a else {}
        check(
            "MCP analogous returns a DIFFERENT readable palette",
            ok_a and bool(analog.get("bg_color")) and analog != mono
            and float(((applied_a or {}).get("contrast") or {}).get("text_on_bg", 0)) >= 4.5,
            json.dumps(analog)[:200],
        )
        status, rest_analog = http(
            args.base,
            "POST",
            f"/api/v1/kinetic/cards/{card_rest}/palette",
            secret,
            {"base": "#6366f1", "mode": "analogous"},
        )
        check(
            "REST and MCP agree on analogous too",
            status == 200 and colours(rest_analog or {}) == analog,
            f"status {status}",
        )

        # ── unreadable pinned combination is refused in words, no partial write ───
        before = sql(
            "SELECT concat_ws('|', bg_color, accent_color, text_color) "
            f"FROM kinetic_cards WHERE id = {q(card_mcp)}"
        )
        ok_r, refusal = mcp.tool(
            "apply_card_palette",
            {
                "id": card_mcp,
                "base": "#6366f1",
                "mode": "monochromatic",
                "bg_color": "#ffffff",
                "text_color": "#fefefe",
            },
        )
        after = sql(
            "SELECT concat_ws('|', bg_color, accent_color, text_color) "
            f"FROM kinetic_cards WHERE id = {q(card_mcp)}"
        )
        check(
            "MCP refuses an unreadable pinned pair in words",
            not ok_r and "read" in str(refusal).lower(),
            str(refusal)[:160],
        )
        check("…and wrote NOTHING (row unchanged)", before == after, before + " vs " + after)
        status, rest_refusal = http(
            args.base,
            "POST",
            f"/api/v1/kinetic/cards/{card_rest}/palette",
            secret,
            {
                "base": "#6366f1",
                "mode": "monochromatic",
                "bg_color": "#ffffff",
                "text_color": "#fefefe",
            },
        )
        message = json.dumps(rest_refusal) if isinstance(rest_refusal, dict) else str(rest_refusal)
        check(
            "REST refuses the same pair with 422 in words",
            status == 422 and "read" in message.lower(),
            f"status {status} {message[:120]}",
        )
        status, _ = http(
            args.base,
            "POST",
            f"/api/v1/kinetic/cards/{card_foreign}/palette",
            secret,
            {"base": "#6366f1", "mode": "monochromatic"},
        )
        check("another workspace's card answers 404", status == 404, f"status {status}")
        status, _ = http(
            args.base,
            "POST",
            f"/api/v1/kinetic/cards/{card_rest}/palette",
            secret,
            {"base": "#6366f1", "mode": "complementary"},
        )
        check("an unknown mode is refused 422", status == 422, f"status {status}")

    finally:
        sql(
            "DELETE FROM kinetic_cards WHERE tenant_id IN "
            f"({q(tenant)}, {q(tenant_b)});"
        )
        sql(f"DELETE FROM api_keys WHERE tenant_id IN ({q(tenant)}, {q(tenant_b)});")
        sql(f"DELETE FROM tenant_plan_subscriptions WHERE tenant_id IN ({q(tenant)}, {q(tenant_b)});")
        sql(f"DELETE FROM users WHERE tenant_id IN ({q(tenant)}, {q(tenant_b)});")
        sql(f"DELETE FROM tenants WHERE id IN ({q(tenant)}, {q(tenant_b)});")

    failed = [c for c in checks if not c["ok"]]
    print(f"\n{len(checks) - len(failed)}/{len(checks)} checks passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
