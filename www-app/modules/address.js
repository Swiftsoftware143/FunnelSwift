/* ============================================================================
   THE ACCOUNT ADDRESS — one screen, on purpose (kanban t_25c4a0d0, David 2026-12-09)

   Every kinetic card, bio-link and affiliate bridge link is PUBLIC, so an account needs its own
   address BEFORE its first card can be published. This module is that step and the place it is
   changed later:

     * first sign-in on an account with no address  → the step opens by itself (once per session)
     * the Kinetic Cards screen and Settings         → "Your address" opens the same step

   It talks to three routes, all of which take the workspace from the credential:
     GET  /api/v1/kinetic/address                    the whole story in one read
     GET  /api/v1/kinetic/subdomain/availability     the live check as the field is typed
     PUT  /api/v1/kinetic/subdomain                  save (the SAME validator the check uses)
     GET/PUT /api/v1/kinetic/custom-domain           the customer's own domain
     POST /api/v1/kinetic/custom-domain/verify       prove it points here (live fetch)

   The preview is the point: the customer sees `<their-name>.funnelswift.net` forming as they type,
   and is told in one sentence why a name cannot be used — never a bare code.
   ========================================================================== */
var KADDR = null;
var _addrAvail = null;

function ADDR_load(force) {
  if (KADDR && !force) return Promise.resolve(KADDR);
  return api("/api/v1/kinetic/address").then(function (d) {
    KADDR = d || {};
    return KADDR;
  });
}

function ADDR_say(text, cls) {
  var m = $("mm");
  if (!m) return;
  m.className = "msg " + (cls || "");
  m.textContent = text || "";
}

/* A short, readable reason for a failed save — the API's own sentence when it sent one. */
function ADDR_reason(e) {
  return (e && e.message) || "That address could not be saved — try another one.";
}

function ADDR_check(field, line) {
  var v = (field.value || "").trim().toLowerCase();
  field.value = v;
  var label = v || "your-name";
  var preview = $("addr-preview");
  if (preview) preview.textContent = label + "." + ((KADDR && KADDR.product_domain) || "funnelswift.net");
  if (!v) {
    line.textContent = "";
    line.style.color = "#64748b";
    return;
  }
  clearTimeout(_addrAvail);
  line.textContent = "Checking…";
  line.style.color = "#64748b";
  _addrAvail = setTimeout(function () {
    api("/api/v1/kinetic/subdomain/availability?value=" + encodeURIComponent(v))
      .then(function (r) {
        if ((field.value || "") !== v) return; /* a later keystroke owns the line now */
        if (r && r.available) {
          line.style.color = "#16a34a";
          line.textContent = "Available — this address is yours to take.";
        } else {
          line.style.color = "#dc2626";
          line.textContent = (r && r.reason) || "That address cannot be used.";
        }
      })
      .catch(function (e) {
        line.style.color = "#dc2626";
        line.textContent = ADDR_reason(e);
      });
  }, 350);
}

function ADDR_save(field, line) {
  var v = (field.value || "").trim().toLowerCase();
  if (!v) {
    line.style.color = "#dc2626";
    line.textContent = "Type the address you want first.";
    return;
  }
  ADDR_say("Saving…", "mi");
  api("/api/v1/kinetic/subdomain", { method: "PUT", body: JSON.stringify({ subdomain: v }) })
    .then(function (r) {
      var url = (r && r.url) || "https://" + v + ".funnelswift.net";
      ADDR_say("Saved — your address is " + url + ". Cards you publish will use it.", "mk");
      return ADDR_load(true).then(function () {
        C();
        if (typeof S === "function") S("cards");
      });
    })
    .catch(function (e) {
      line.style.color = "#dc2626";
      line.textContent = ADDR_reason(e);
      ADDR_say(ADDR_reason(e), "me");
    });
}

function ADDR_verify() {
  ADDR_say("Checking your domain — this can take a few seconds…", "mi");
  api("/api/v1/kinetic/custom-domain/verify", { method: "POST" })
    .then(function (r) {
      if (r && r.status === "verified") {
        ADDR_say("Verified — " + (r.custom_domain || "your domain") + " now serves your cards, and your address forwards to it.", "mk");
      } else {
        ADDR_say((r && r.detail) || "Not verified yet — check the DNS record and try again.", "me");
      }
      return ADDR_load(true).then(function () {
        C();
        ADDR_open();
      });
    })
    .catch(function (e) {
      ADDR_say(ADDR_reason(e), "me");
    });
}

function ADDR_saveDomain(field) {
  var v = (field.value || "").trim().toLowerCase();
  ADDR_say("Saving…", "mi");
  api("/api/v1/kinetic/custom-domain", { method: "PUT", body: JSON.stringify({ custom_domain: v }) })
    .then(function (r) {
      ADDR_say(v ? "Saved. Point the domain here, then press Verify — we check it live." : "Custom domain removed.", "mk");
      return ADDR_load(true).then(function () {
        C();
        ADDR_open();
      });
    })
    .catch(function (e) {
      ADDR_say(ADDR_reason(e), "me");
    });
}

/* The step itself. One modal: the address, the live preview, and (once an address exists) the
   customer's own domain with its verification state. */
function ADDR_open() {
  ADDR_load().then(function (d) {
    d = d || {};
    O("Your address", function () {
      var mb = $("mb");
      var current = d.subdomain || "";
      var domain = d.product_domain || "funnelswift.net";

      mb.appendChild(El("p", { style: "color:#475569;font-size:13px;margin:0 0 10px" },
        "Every card you publish is public, so your account needs its own address. It is the start of every card link you share."));

      var row = El("div", { style: "display:flex;align-items:center;gap:6px;margin-bottom:4px" });
      var field = El("input", {
        id: "addr-label", value: current || d.suggested || "", placeholder: "your-business",
        style: "flex:1;min-width:0;padding:9px 10px;border:1px solid #d1d5db;border-radius:8px;font-size:14px",
        oninput: "this.value=this.value.toLowerCase().replace(/^[^a-z0-9]+/,'').replace(/[^a-z0-9-]/g,'')"
      });
      row.appendChild(field);
      row.appendChild(El("span", { style: "color:#64748b;font-size:14px;white-space:nowrap" }, "." + domain));
      mb.appendChild(row);

      var previewLine = El("p", { style: "font-size:12px;color:#64748b;margin:6px 0 2px" }, "Your link will look like ");
      previewLine.appendChild(El("b", { id: "addr-preview", style: "font-size:12px" },
        (current || d.suggested || "your-name") + "." + domain));
      mb.appendChild(previewLine);

      var line = El("p", { id: "addr-line", style: "font-size:12px;color:#64748b;margin:4px 0 10px;min-height:16px" });
      mb.appendChild(line);
      field.addEventListener("input", function () { ADDR_check(field, line); });
      if (!current && d.suggested) ADDR_check(field, line);

      mb.appendChild(El("p", { style: "font-size:11px;color:#94a3b8;margin:0 0 12px" },
        "3–63 lowercase letters, numbers or hyphens. Some names are kept for us (app, admin, mail, …). Changing this later keeps your old address working for 12 months."));

      var mf = $("mf");
      mf.appendChild(El("button", { "class": "btn", onclick: function () { ADDR_save(field, line); } },
        current ? "Save address" : "Use this address"));
      if (current) {
        mf.appendChild(El("a", { "class": "btn btn-o", style: "text-decoration:none", href: d.url || ("https://" + current + "." + domain), target: "_blank" }, "Open it"));
      }
      mf.appendChild(El("button", { "class": "btn btn-o", onclick: C }, "Close"));

      if (!current) return; /* the rest is for an account that already has one */

      /* ── the customer's own domain ─────────────────────────────────────── */
      mb.appendChild(El("hr", { style: "border:0;border-top:1px solid #e2e8f0;margin:14px 0" }));
      mb.appendChild(El("h4", { style: "font-size:14px;margin:0 0 4px;color:#1e1b4b" }, "Your own domain (optional)"));
      mb.appendChild(El("p", { style: "font-size:12px;color:#64748b;margin:0 0 8px" },
        "Use a domain you own instead of the address above. Point it here, press Verify, and your address starts forwarding to it."));

      var st = d.custom_domain_status || "none";
      var stText = st === "verified"
        ? "Verified — serving your cards."
        : st === "pending" ? "Not verified yet. Add the DNS record below, then press Verify."
          : st === "failed" ? "Last check did not pass. Fix the DNS record and press Verify again."
            : "No custom domain yet.";
      mb.appendChild(El("p", { style: "font-size:12px;color:" + (st === "verified" ? "#16a34a" : "#64748b") + ";margin:0 0 6px" }, stText));

      var dfield = El("input", {
        id: "addr-domain", value: d.custom_domain || "", placeholder: "cards.yourbrand.com",
        style: "width:100%;padding:9px 10px;border:1px solid #d1d5db;border-radius:8px;font-size:13px;margin-bottom:6px"
      });
      mb.appendChild(dfield);
      mb.appendChild(El("p", { style: "font-size:11px;color:#94a3b8;margin:0 0 8px" },
        "DNS: an A record to 209.222.97.179 (proxied through Cloudflare) for the name above. If your DNS is managed by us, we add it for you."));

      mf.appendChild(El("button", { "class": "btn", onclick: function () { ADDR_saveDomain(dfield); } }, "Save domain"));
      if (d.custom_domain) {
        mf.appendChild(El("button", { "class": "btn", onclick: ADDR_verify }, "Verify"));
      }
    });
  });
}

/* First sign-in on an account with no address: open the step once per session. Never blocks the
   console — every other screen keeps working, and a card saved meanwhile is stored as a draft. */
function ADDR_boot() {
  if (typeof T === "undefined" || !T) return;
  try { if (sessionStorage.getItem("fs_addr_seen")) return; } catch (e) { /* private mode */ }
  ADDR_load().then(function (d) {
    if (d && !d.is_set) {
      try { sessionStorage.setItem("fs_addr_seen", "1"); } catch (e) { /* ignore */ }
      ADDR_open();
    }
  }).catch(function () { /* the console works without this read */ });
}
document.addEventListener("DOMContentLoaded", function () { setTimeout(ADDR_boot, 700); });
