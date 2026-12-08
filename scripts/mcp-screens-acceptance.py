#!/usr/bin/env python3
"""Acceptance proof for the six shipped screens the MCP door did not cover (kanban t_e85ae2aa).

Proves, against the LIVE door and the LIVE database:

  * tools/list names all 17 new tools (62 in total, paged);
  * Kinetic Cards CRUD through the CARD verbs — create -> list -> read -> update -> archive — with
    the row read back from `kinetic_cards`, and the older `*_page` names proved to be the same
    implementation (the card they create is visible to `list_pages`);
  * site settings: get (masked) and update through the tenant settings door, row read back;
  * team: list, invite, change role, remove — user rows read back, removal is a DEACTIVATION;
  * do-not-mail: add, list, remove against probe-…@example.test, row read back and gone;
  * analytics: the workspace summary;
  * SEO: the workspace key is REFUSED with the route's own sentence, and an OPERATOR key reads and
    writes it — the platform row is read back and then restored to exactly what it was (absent).

Two probe accounts are created with `tenants.probe_harness` set (the fleet's marker-at-creation
rule). The key's `key_hash` is sha256(secret) — the app's own stored form — so the proof needs no
reveal and never touches a real account's key. Both accounts are deleted at the end; every row this
script writes lives under them and cascades. The one global row (an `seo_` setting) is deleted again
and the script asserts the table is back to its starting state.

Usage: python3 scripts/mcp-screens-acceptance.py [--base http://127.0.0.1:8080]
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
TAG = "mcp-screens-proof"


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
            },
        )
        self.next_id += 1
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)

    def tool(self, name: str, arguments=None):
        """Returns (ok, payload_or_error_sentence)."""
        response = self.call("tools/call", {"name": name, "arguments": arguments or {}})
        if "error" in response:
            return False, json.dumps(response["error"])
        result = response.get("result", {})
        text = (result.get("content") or [{}])[0].get("text", "")
        if result.get("isError"):
            return False, text
        try:
            return True, json.loads(text)
        except json.JSONDecodeError:
            return True, text

    def tools_list(self):
        names, cursor = [], None
        while True:
            params = {"cursor": cursor} if cursor else {}
            result = self.call("tools/list", params).get("result", {})
            names += [t["name"] for t in result.get("tools", [])]
            cursor = result.get("nextCursor")
            if not cursor:
                return sorted(names)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="http://127.0.0.1:8080")
    args = parser.parse_args()

    stamp = secrets.token_hex(4)
    checks = []

    def check(name: str, ok: bool, detail: str = ""):
        checks.append({"check": name, "ok": bool(ok), "detail": detail})
        print(("PASS  " if ok else "FAIL  ") + name + (("  — " + detail) if detail else ""))

    tenant = str(uuid.uuid4())
    user = str(uuid.uuid4())
    key_id = str(uuid.uuid4())
    secret = "fs_" + secrets.token_hex(32)
    prefix = secret[:12]
    key_hash = hashlib.sha256(secret.encode()).hexdigest()

    admin_tenant = str(uuid.uuid4())
    admin_user = str(uuid.uuid4())
    admin_key_id = str(uuid.uuid4())
    admin_secret = "fs_" + secrets.token_hex(32)
    admin_prefix = admin_secret[:12]
    admin_key_hash = hashlib.sha256(admin_secret.encode()).hexdigest()

    seo_before = sql("SELECT count(*) FROM site_settings WHERE key = 'seo_site_name'")
    created_seo_row = seo_before == "0"

    sql(
        "INSERT INTO tenants (id, name, slug, email, status, probe_harness) VALUES "
        f"({q(tenant)}, {q('MCP screens proof ' + stamp)}, {q('mcp-screens-' + stamp)}, "
        f"{q('probe@example.test')}, 'active', {q(TAG)}), "
        f"({q(admin_tenant)}, {q('MCP screens operator proof ' + stamp)}, "
        f"{q('mcp-screens-op-' + stamp)}, {q('probe@example.test')}, 'active', {q(TAG)});"
    )
    sql(
        "INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active) VALUES "
        f"({q(user)}, {q(tenant)}, {q('probe-screens-' + stamp + '@example.test')}, "
        f"'not-a-login', 'MCP screens proof', 'user', true), "
        f"({q(admin_user)}, {q(admin_tenant)}, {q('probe-operator-' + stamp + '@example.test')}, "
        f"'not-a-login', 'MCP screens operator', 'admin', true);"
    )
    # The product's plan carries the analytics flag and 25 seats — the two allowances this proof
    # exercises. A plan-less account would be refused for a different reason than the one under test.
    sql(
        "INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status) VALUES "
        f"(gen_random_uuid(), {q(tenant)}, (SELECT id FROM plans WHERE slug = 'agency'), 'active'), "
        f"(gen_random_uuid(), {q(admin_tenant)}, (SELECT id FROM plans WHERE slug = 'agency'), 'active');"
    )
    sql(
        "INSERT INTO api_keys (id, tenant_id, name, key_prefix, key_hash, key_sealed, created_by) "
        f"VALUES ({q(key_id)}, {q(tenant)}, 'screens proof key', {q(prefix)}, {q(key_hash)}, "
        f"'enc:v1:probe-not-revealable', {q(user)}), "
        f"({q(admin_key_id)}, {q(admin_tenant)}, 'screens operator key', {q(admin_prefix)}, "
        f"{q(admin_key_hash)}, 'enc:v1:probe-not-revealable', {q(admin_user)});"
    )

    try:
        mcp = Mcp(args.base, secret)
        mcp.call(
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "screens-proof", "version": "1"},
            },
        )
        names = mcp.tools_list()
        wanted = [
            "list_cards",
            "get_card",
            "create_card",
            "update_card",
            "archive_card",
            "get_seo_settings",
            "update_seo_settings",
            "get_site_settings",
            "update_site_settings",
            "list_team",
            "invite_team_member",
            "update_team_member",
            "remove_team_member",
            "list_suppressions",
            "add_suppression",
            "remove_suppression",
            "get_analytics",
        ]
        missing = [n for n in wanted if n not in names]
        check(
            "tools/list names all 17 new tools (62 total, paged)",
            not missing and len(names) == 62 and len(names) == len(set(names)),
            f"{len(names)} tools; missing={missing}",
        )

        # ── Kinetic Cards CRUD, under the card verbs ──────────────────────────────
        ok, created = mcp.tool("create_card", {"title": "Screens proof card " + stamp})
        card_id = created.get("id") if isinstance(created, dict) else None
        check("create_card", ok and bool(card_id), str(created)[:160])
        ok, listing = mcp.tool("list_cards", {})
        listing = listing if isinstance(listing, dict) else {}
        row = next((i for i in listing.get("items", []) if i.get("id") == card_id), None)
        check(
            "list_cards shows the card read back from the DB",
            ok and row is not None and row.get("title") == "Screens proof card " + stamp,
            json.dumps(row)[:160] if row else "not found",
        )
        ok, detail = mcp.tool("get_card", {"id": card_id})
        check(
            "get_card returns the one card",
            ok and card_id in json.dumps(detail),
            json.dumps(detail)[:160],
        )
        ok, _ = mcp.tool("update_card", {"id": card_id, "tagline": "Updated by the proof"})
        check(
            "update_card stored the change",
            ok and sql(f"SELECT tagline FROM kinetic_cards WHERE id = {q(str(card_id))}")
            == "Updated by the proof",
        )
        ok, _ = mcp.tool("archive_card", {"id": card_id})
        check(
            "archive_card set is_active false and kept the row",
            ok and sql(f"SELECT is_active FROM kinetic_cards WHERE id = {q(str(card_id))}") == "f",
        )
        ok, pages = mcp.tool("list_pages", {})
        pages = pages if isinstance(pages, dict) else {}
        check(
            "the older *_page names are the same rows (list_pages sees the card)",
            ok and any(i.get("id") == card_id for i in pages.get("items", [])),
        )
        ok, refused = mcp.tool("get_card", {"id": str(uuid.uuid4())})
        check(
            "get_card on an unknown id answers not_found",
            not ok and "not_found" in str(refused).lower(),
            str(refused)[:120],
        )

        # ── site settings ─────────────────────────────────────────────────────────
        ok, settings = mcp.tool("get_site_settings", {})
        check("get_site_settings lists this workspace's rows", ok and "settings" in settings,
              json.dumps(settings)[:120])
        ok, _ = mcp.tool(
            "update_site_settings",
            {"key": "custom_domain", "value": f"probe-{stamp}.example.test"},
        )
        check(
            "update_site_settings stored the row",
            ok and sql(
                f"SELECT value FROM tenant_settings WHERE tenant_id = {q(tenant)} "
                "AND key = 'custom_domain'"
            ).strip('"')
            == f"probe-{stamp}.example.test",
        )
        ok, one = mcp.tool("get_site_settings", {"key": "custom_domain"})
        one = one if isinstance(one, dict) else {}
        check(
            "get_site_settings?key= narrows to it",
            ok and one.get("count") == 1,
            json.dumps(one)[:120],
        )

        # ── team ──────────────────────────────────────────────────────────────────
        ok, team = mcp.tool("list_team", {})
        team = team if isinstance(team, dict) else {}
        check("list_team lists the workspace", ok and team.get("seats", {}).get("used") == 1,
              json.dumps(team)[:160])
        invitee = f"probe-teammate-{stamp}@example.test"
        ok, invited = mcp.tool(
            "invite_team_member", {"email": invitee, "name": "Probe teammate", "role": "user"}
        )
        teammate_id = sql(
            f"SELECT id FROM users WHERE tenant_id = {q(tenant)} AND email = {q(invitee)}"
        )
        check("invite_team_member created the user row", ok and bool(teammate_id),
              "user row present" if teammate_id else str(invited)[:160])
        ok, _ = mcp.tool(
            "update_team_member", {"id": teammate_id, "role": "company_admin"}
        )
        check(
            "update_team_member changed the role",
            ok
            and sql(f"SELECT role FROM users WHERE id = {q(teammate_id)}") == "company_admin",
        )
        ok, _ = mcp.tool("remove_team_member", {"id": teammate_id})
        check(
            "remove_team_member deactivated (row kept, is_active false)",
            ok
            and sql(f"SELECT is_active FROM users WHERE id = {q(teammate_id)}") == "f",
        )
        ok, refused = mcp.tool("remove_team_member", {"id": user})
        check(
            "remove_team_member refuses the caller's own login in words",
            not ok and "own login" in str(refused).lower(),
            str(refused)[:120],
        )

        # ── do-not-mail ───────────────────────────────────────────────────────────
        blocked = f"probe-{stamp}@example.test"
        ok, _ = mcp.tool("add_suppression", {"address": blocked, "mail_class": "all"})
        suppression_id = sql(
            f"SELECT id FROM email_suppressions WHERE tenant_id = {q(tenant)} "
            f"AND address = {q(blocked)}"
        )
        check("add_suppression stored the row", ok and bool(suppression_id),
              "row present" if suppression_id else "missing")
        ok, listed = mcp.tool("list_suppressions", {})
        listed = listed if isinstance(listed, dict) else {}
        check(
            "list_suppressions shows it",
            ok and any(i.get("address") == blocked for i in listed.get("suppressions", [])),
        )
        ok, _ = mcp.tool("remove_suppression", {"id": suppression_id})
        left = sql(
            f"SELECT count(*) FROM email_suppressions WHERE tenant_id = {q(tenant)} "
            f"AND address = {q(blocked)}"
        )
        check("remove_suppression deleted the row", ok and left == "0", left)
        ok, refused = mcp.tool("add_suppression", {"address": "not-an-address"})
        check(
            "add_suppression refuses a non-address with the route's sentence",
            not ok and "email address" in str(refused).lower(),
            str(refused)[:120],
        )

        # ── analytics ─────────────────────────────────────────────────────────────
        ok, summary = mcp.tool("get_analytics", {})
        check(
            "get_analytics returns the workspace summary",
            ok and isinstance(summary, dict) and len(summary) > 0,
            json.dumps(summary)[:160],
        )

        # ── SEO: refused for a workspace key, allowed for the operator's ──────────
        ok, refused = mcp.tool("get_seo_settings", {})
        check(
            "get_seo_settings refuses a workspace key with the route's sentence",
            not ok and "admin" in str(refused).lower(),
            str(refused)[:120],
        )
        ok, refused = mcp.tool("update_seo_settings", {"site_name": "nope"})
        check(
            "update_seo_settings refuses a workspace key too",
            not ok and "admin" in str(refused).lower(),
            str(refused)[:120],
        )

        operator = Mcp(args.base, admin_secret)
        operator.call(
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "screens-operator-proof", "version": "1"},
            },
        )
        ok, seo = operator.tool("get_seo_settings", {})
        check("get_seo_settings answers an operator key", ok, json.dumps(seo)[:120])
        ok, _ = operator.tool(
            "update_seo_settings", {"site_name": f"FunnelSwift probe {stamp}"}
        )
        stored = sql(
            "SELECT value FROM site_settings WHERE key = 'seo_site_name'"
        )
        check(
            "update_seo_settings stored the platform row",
            ok and f"FunnelSwift probe {stamp}" in stored,
            stored[:80],
        )
        check(
            "the operator's own tool call is audited against the key",
            sql(
                "SELECT count(*) FROM activity_log WHERE action = 'seo_settings.updated' "
                f"AND user_id = {q('mcp-key:' + admin_key_id)}"
            )
            != "0",
        )
    finally:
        # Restore the global SEO row to exactly what it was, then delete both probe accounts.
        if created_seo_row:
            sql("DELETE FROM site_settings WHERE key = 'seo_site_name'")
        sql(f"DELETE FROM tenants WHERE id IN ({q(tenant)}, {q(admin_tenant)})")

    residue = sql(
        f"SELECT (SELECT count(*) FROM tenants WHERE probe_harness = {q(TAG)}) "
        f"+ (SELECT count(*) FROM users WHERE tenant_id IN ({q(tenant)}, {q(admin_tenant)})) "
        f"+ (SELECT count(*) FROM kinetic_cards WHERE tenant_id IN ({q(tenant)}, {q(admin_tenant)})) "
        f"+ (SELECT count(*) FROM email_suppressions WHERE tenant_id IN ({q(tenant)}, {q(admin_tenant)})) "
        f"+ (SELECT count(*) FROM tenant_settings WHERE tenant_id IN ({q(tenant)}, {q(admin_tenant)})) "
        f"+ (SELECT count(*) FROM activity_log WHERE tenant_id IN ({q(tenant)}, {q(admin_tenant)})) "
        f"+ (SELECT count(*) FROM site_settings WHERE key = 'seo_site_name')"
    )
    check("residue 0 (every probe row and the SEO row restored)", residue == "0", residue)

    failed = [c for c in checks if not c["ok"]]
    print(f"\n{len(checks) - len(failed)}/{len(checks)} checks passed")
    if failed:
        print("FAILED: " + ", ".join(c["check"] for c in failed))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
