
/* === LEGAL LIBRARY (fleet standard 2026-12-15) ===============================================
   The account's legal text, stored ONCE and inherited by every surface (public pages, lead forms,
   email footers). Editing the account default updates every surface that has not overridden it,
   with no redeploy — a surface stores a reference, never a copy.

   Two-level (David 2026-12-15): the account default is owner/admin-editable; any user can also set
   their OWN override (scope=user) which wins for the surfaces they own and falls back to the
   default when not set. Each document also links to its ONE shared page (no page per item). */

var LG_NOTE = "";

function LGSAY(t, ok) {
  var m = document.getElementById("lg-msg");
  if (!m) return;
  m.style.display = t ? "block" : "none";
  m.style.color = ok ? "#166534" : "#b91c1c";
  m.textContent = t || "";
}

function LGBADGE(src) {
  if (src === "account_default") return '<span style="color:#166534">Saved (account default)</span>';
  if (src === "user_override") return '<span style="color:#6d28d9">Your override</span>';
  if (src === "sample") return '<span style="color:#b45309">Sample text &mdash; edit and save to make it yours</span>';
  if (src === "item_override") return '<span style="color:#b45309">Overridden on a surface</span>';
  return '<span style="color:#94a3b8">Empty</span>';
}

function LLEGAL() {
  return api("/api/v1/legal-library").then(function (d) {
    var canEdit = U && (U.is_admin || ["admin", "company_admin", "owner"].indexOf((U.role || "").toLowerCase()) >= 0);
    var docs = d.documents || [];
    var overrides = d.user_overrides || {};
    var tenant = (U && (U.tenant_id || U.slug)) || "";
    var h = '<div class="cc"><h3>Legal Library</h3>';
    h += '<p style="color:#64748b;font-size:13px;max-width:80ch;margin:6px 0 6px">Store each legal document once. Every public page, lead form and email inherits it at runtime &mdash; edit the default and every surface that has not overridden it changes with no redeploy.</p>';
    h += '<span id="lg-msg" style="display:none;font-size:12px"></span>';

    docs.forEach(function (doc) {
      var ov = overrides[doc.doc_key] || null;
      var dflt = canEdit ? doc.body : doc.body;
      h += '<div class="card" style="margin-bottom:14px">';
      h += '<div style="display:flex;justify-content:space-between;align-items:baseline;flex-wrap:wrap;gap:6px">';
      h += '<h3 style="margin:0">' + X(doc.title) + '</h3><span style="font-size:11px">' + LGBADGE(doc.source) + '</span></div>';

      if (canEdit) {
        // The account default: the ONE edit point every surface inherits.
        h += '<div class="fld"><label>Text (account default)</label><textarea id="lg-body-' + doc.doc_key + '" rows="5" style="width:100%">' + X(doc.body) + '</textarea></div>';
        h += '<div class="fld"><label>Acknowledgement line (optional)</label><input id="lg-ack-' + doc.doc_key + '" value="' + X(doc.ack_line || "") + '" placeholder="I agree to the ..." style="width:100%"></div>';
        h += '<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">';
        h += '<button class="btn" onclick="LGSAVE(\'' + doc.doc_key + '\',\'account\')">Save default</button>';
      } else {
        // Non-admin: the account default is read-only; their OWN override is what they can edit.
        h += '<div class="fld"><label>Account default (set by the owner)</label><textarea rows="4" readonly style="width:100%;background:#f8fafc;color:#64748b">' + X(doc.body) + '</textarea></div>';
        h += '<div style="margin:10px 0 4px;color:#6d28d9;font-size:12px;font-weight:600">Your override &mdash; wins for your own cards and forms; empty falls back to the default above.</div>';
        h += '<div class="fld"><label>Your text</label><textarea id="lg-body-' + doc.doc_key + '" rows="4" style="width:100%">' + X(ov ? ov.body : "") + '</textarea></div>';
        h += '<div class="fld"><label>Your acknowledgement line (optional)</label><input id="lg-ack-' + doc.doc_key + '" value="' + X((ov && ov.ack_line) || "") + '" style="width:100%"></div>';
        h += '<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">';
        h += '<button class="btn" onclick="LGSAVE(\'' + doc.doc_key + '\',\'user\')">Save my override</button>';
      }

      // The ONE shared page for this document (admin/portfolio hand this out — never a per-item page).
      h += '<a href="/legal/' + doc.slug + '?tenant=' + encodeURIComponent(tenant) + '" target="_blank" rel="noopener" style="font-size:12px;color:#4f46e5">View shared page &nearr;</a>';
      h += '</div></div>';
    });
    h += '</div>';
    document.getElementById("ct").innerHTML = h;
    if (LG_NOTE) { LGSAY(LG_NOTE, true); LG_NOTE = ""; }
  }).catch(function (e) {
    document.getElementById("ct").innerHTML = '<div class="cc"><h3>Legal Library</h3><p style="color:#b91c1c;font-size:13px">The legal library could not be read' + (e && e.message ? " &mdash; " + X(e.message) : "") + '.</p></div>';
  });
}

function LGSAVE(doc_key, scope) {
  var body = (document.getElementById("lg-body-" + doc_key) || {}).value || "";
  var ack = (document.getElementById("lg-ack-" + doc_key) || {}).value || "";
  LGSAY("Saving&hellip;", true);
  api("/api/v1/legal-library", {
    method: "PUT",
    body: JSON.stringify({ doc_key: doc_key, body: body, ack_line: ack, scope: scope })
  }).then(function (r) {
    LG_NOTE = "Saved &mdash; " + (r && r.doc_key ? r.doc_key : doc_key) + " (version " + (r && r.version) + "). Every surface now inherits this text.";
    LLEGAL();
  }).catch(function (e) {
    LGSAY(e && e.message ? e.message : "Could not save.", false);
  });
}
