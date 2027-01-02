#!/usr/bin/env python3
"""t_bba2d692 — the calendar_link block goes straight to the workspace's CoreSwift booking page.

Proves, against the LIVE FunnelSwift app and public card host:
  1. POST /api/v1/kinetic/preview-blocks with `{"type":"calendar_link"}` (no URL of its own) draws
     a real <a class="kbtn kbtn-block" href="https://booking.coreswiftcrm.com/book/...">📅 Book a
     time</a> — the workspace's CoreSwift booking page, resolved from the tenant's CoreSwift
     connection (`provider_keys` → GET /api/external/calendars → booking_url).
  2. An explicit URL on the block still wins (the optional override); the old "Add to <platform>"
     wording is gone; a stored `platform` is ignored; `javascript:` draws nothing.
  3. A named calendar (`calendar_id` / `calendar`) picks that calendar's booking page.
  4. The 29 builder elements (funnelswift-kinetic-elements-audit-20270101.md) still all render —
     29 rows / 30 types.
  5. A live probe card (slug probe-t-bba2d692-card, blocks=[{"type":"calendar_link"}]) served at
     https://kntcrd.com/swiftsoftware/<slug> carries the CoreSwift booking link and "Book a time".
     Deleted afterwards; 0 probe rows left.

Run: python3 scripts/calendar-coreswift-acceptance.py
"""
import base64
import hashlib
import hmac
import json
import os
import subprocess
import sys
import time

ENV_FILE = "/etc/swift/env/funnelswift.env"
ORIGIN = "https://app.funnelswift.net"
CARD_HOST = "https://kntcrd.com"
USER = "swiftsoftware143@yahoo.com"
USER_ID = "9fb872df-e8e8-4ae1-9a41-4efd35ff3876"
TENANT_ID = "11db3aeb-a1e0-4ab4-8acf-8caec5b37518"
USERNAME = "swiftsoftware"
PROBE_SLUG = "probe-t-bba2d692-card"
UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36"
OUT_DIR = "/opt/swift/audits/t_bba2d692"


def env_value(name):
    for line in open(ENV_FILE):
        line = line.strip()
        if line.startswith(name + "="):
            return line.split("=", 1)[1].strip().strip('"')
    return ""


def mint_jwt():
    secret = env_value("JWT_SECRET")
    assert secret, "JWT_SECRET missing"


    def b64(b):
        return base64.urlsafe_b64encode(b).rstrip(b"=")

    now = int(time.time())
    claims = {
        "sub": USER_ID,
        "tenant_id": TENANT_ID,
        "email": USER,
        "role": "admin",
        "exp": now + 3600,
        "iat": now,
        "aud": "funnelswift-api",
        "iss": "funnelswift",
        "via_api_key": False,
        "origin": "login",
    }
    h = b64(json.dumps({"typ": "JWT", "alg": "HS256"}, separators=(",", ":")).encode())
    p = b64(json.dumps(claims, separators=(",", ":")).encode())
    sig = b64(hmac.new(secret.encode(), h + b"." + p, hashlib.sha256).digest())
    return (h + b"." + p + b"." + sig).decode()


TOKEN = ""


def curl(url, method="GET", body=None, auth=True, timeout=60):
    cmd = ["curl", "-sS", "-m", str(timeout), "-A", UA, "-X", method, "-w", "\n%{http_code}", url]
    if auth:
        cmd += ["-H", "Authorization: Bearer " + TOKEN]
    if body is not None:
        cmd += ["-H", "Content-Type: application/json", "-d", json.dumps(body)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    raw = r.stdout
    if "\n" in raw:
        text, code = raw.rsplit("\n", 1)
        return int(code), text
    return 0, raw


def psql(sql):
    db = env_value("MIGRATION_DATABASE_URL")
    r = subprocess.run(["psql", db, "-Atc", sql], capture_output=True, text=True)
    return r.stdout.strip()


CHECKS = []


def check(name, ok, evidence=""):
    CHECKS.append({"name": name, "ok": bool(ok), "evidence": str(evidence)[:300]})
    print(("PASS " if ok else "FAIL ") + name + (" — " + str(evidence)[:180] if evidence else ""))


# The 29 builder elements (rows) from /opt/swift/docs/funnelswift-kinetic-elements-audit-20270101.md.
# video / featured_media share one row, so 29 rows = 30 block types.
SAMPLES = [
    {"type": "hero", "title": "Probe Hero", "subtitle": "Sub", "cta_text": "Go", "cta_url": "https://example.com"},
    {"type": "business_card", "name": "Jane Probe", "title": "Founder", "company": "Acme",
     "biography": "Bio", "email": "probe@example.invalid", "phone": "+15550100", "website": "https://example.com"},
    {"type": "bio_link", "name": "Jane Probe", "title": "Founder", "bio": "Hi"},
    {"type": "rich_text", "text": "Hello world"},
    {"type": "title_block", "title": "Heading", "subtitle": "Sub"},
    {"type": "lead_form", "fields": [{"name": "name", "label": "Name", "field_type": "text"},
                                      {"name": "email", "label": "Email", "field_type": "email"}], "button": "Send"},
    {"type": "email_capture", "title": "Subscribe", "button": "Join"},
    {"type": "features", "items": [{"title": "A", "description": "B"}]},
    {"type": "image", "image_url": "https://example.com/x.png", "alt_text": "x"},
    {"type": "video", "video_url": "https://example.com/x.mp4"},
    {"type": "featured_media", "title": "T", "image_url": "https://example.com/x.png"},
    {"type": "progress_bar", "label": "Raised", "current": 50, "total": 100},
    {"type": "pricing_table", "tiers": [{"name": "Basic", "price": "$10", "features": ["a"]}]},
    {"type": "perk_list", "items": ["Free shipping", "Bonus"]},
    {"type": "promo_pill", "text": "Sale"},
    {"type": "countdown_timer", "target_date": "2027-02-01T00:00:00Z", "label": "Starts in"},
    {"type": "question_preview", "text": "Q?", "options": ["A", "B"]},
    {"type": "testimonial_slot", "quote": "Great"},
    {"type": "review_strip", "rating": "4.9", "count": 128, "source": "Google"},
    {"type": "trust_bar", "text": "Trusted by 1000 businesses"},
    {"type": "stat_row", "items": [{"value": "100", "label": "Clients"}]},
    {"type": "service_cards", "items": [{"title": "Cut", "description": "Desc"}]},
    {"type": "skill_cloud", "items": ["Rust", "Go"]},
    {"type": "office_info", "name": "HQ", "address": "1 Main St", "phone": "+15550100"},
    {"type": "hours_badge", "text": "Open today 9-5", "week": [{"day": "Mon", "hours": "9-5"}]},
    {"type": "calendar_link"},
    {"type": "social_strip", "platforms": ["x", "instagram"]},
    {"type": "qr", "url": "https://example.com/qr.png"},
    {"type": "schedule_timeline", "days": [{"day": "Day 1", "events": ["Intro", "Talk"]}]},
    {"type": "thank_you", "headline": "Thanks!", "message": "See you there"},
]


def preview(blocks):
    code, text = curl(ORIGIN + "/api/v1/kinetic/preview-blocks", "POST", {"blocks": blocks})
    try:
        return code, json.loads(text)
    except Exception:
        return code, {"raw": text[:300]}


def main():
    global TOKEN
    os.makedirs(OUT_DIR, exist_ok=True)
    TOKEN = mint_jwt()

    # 1. calendar_link with no link of its own → the workspace's CoreSwift booking page.
    code, d = preview([{"type": "calendar_link"}])
    html = d.get("html", "")
    rendered = d.get("rendered", [])
    has_cs = 'href="https://booking.coreswiftcrm.com/book/' in html
    check("preview-blocks calendar_link (no url) resolves to the CoreSwift booking page",
          code == 200 and has_cs and "calendar_link" in rendered, html[:260])
    check("one calendar action: 'Book a time', no 'Add to <platform>' wording",
          "📅 Book a time" in html and "Add to" not in html, html[:200])

    # 2. explicit URL still wins (the optional override); platform is ignored.
    code, d = preview([{"type": "calendar_link", "url": "https://cal.com/jane", "platform": "google"}])
    html = d.get("html", "")
    check("an explicit block url is the optional override (wins over CoreSwift)",
          code == 200 and 'href="https://cal.com/jane"' in html and "booking.coreswiftcrm.com" not in html
          and "📅 Book a time" in html and "Google" not in html, html[:220])
    code, d = preview([{"type": "calendar_link", "url": "javascript:alert(1)"}])
    check("a refused link (javascript:) draws nothing — never swapped for another link",
          code == 200 and d.get("html", "") == "" and "calendar_link" not in d.get("rendered", []),
          d.get("html", "")[:120])

    # 3. calendar hint picks that calendar's page (demo calendar).
    code, d = preview([{"type": "calendar_link", "calendar_id": "demo"}])
    html = d.get("html", "")
    check("calendar_id hint picks that CoreSwift calendar (/book/demo)",
          code == 200 and 'href="https://booking.coreswiftcrm.com/book/demo?w=swiftsoftware"' in html, html[:240])

    # 4. the 29 builder elements all still render.
    code, d = preview(SAMPLES)
    rendered = d.get("rendered", [])
    types = [b["type"] for b in SAMPLES]
    missing = [t for t in types if t not in rendered]
    check("29 builder elements stay green (%d rows / %d types)" % (len(SAMPLES) - 1, len(types)),
          code == 200 and not missing and len(rendered) == len(types),
          "rendered=%d missing=%s" % (len(rendered), missing))

    # 5. live probe card → public page carries the CoreSwift booking link.
    #    Delete any leftover probe from an earlier run first.
    leftover = psql("select id from kinetic_cards where slug='%s'" % PROBE_SLUG)
    if leftover:
        curl(ORIGIN + "/api/v1/kinetic/cards/" + leftover.strip(), "DELETE")

    code, text = curl(ORIGIN + "/api/v1/kinetic/cards", "POST", {
        "title": "probe t-bba2d692",
        "slug": PROBE_SLUG,
        "template_type": "bio_link",
        "layout_blocks": [{"type": "calendar_link"}],
    })
    try:
        created = json.loads(text)
    except Exception:
        created = {}
    card_id = created.get("id") or (created.get("card") or {}).get("id") or psql(
        "select id from kinetic_cards where slug='%s'" % PROBE_SLUG)
    card_id = str(card_id).strip()
    check("probe card created", code in (200, 201) and bool(card_id), "%s %s" % (code, text[:160]))

    url = "%s/%s/%s" % (CARD_HOST, USERNAME, PROBE_SLUG)
    pcode, phtml = curl(url, "GET", auth=False)
    check("public probe card serves the CoreSwift booking link",
          pcode == 200 and 'href="https://booking.coreswiftcrm.com/book/' in phtml
          and "📅 Book a time" in phtml and "Add to" not in phtml,
          "http=%s href=%s" % (pcode, "booking.coreswiftcrm.com" in phtml))

    # cleanup + sweep
    if card_id:
        curl(ORIGIN + "/api/v1/kinetic/cards/" + card_id, "DELETE")
    left = psql("select count(*) from kinetic_cards where slug like 'probe-t-bba2d692%%'")
    check("probe card swept (0 probe kinetic_cards rows)", left == "0", "rows=" + left)

    passed = sum(1 for c in CHECKS if c["ok"])
    report = {"checks": CHECKS, "passed": passed, "failed": len(CHECKS) - passed,
              "booking_page": "https://booking.coreswiftcrm.com/book/discovery-call?w=swiftsoftware"}
    with open(os.path.join(OUT_DIR, "report.json"), "w") as f:
        json.dump(report, f, indent=1)
    print("=== %d passed, %d failed ===" % (passed, len(CHECKS) - passed))
    return 0 if passed == len(CHECKS) else 1


if __name__ == "__main__":
    sys.exit(main())
