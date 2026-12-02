/* ── Workspaces ───────────────────────────────────────────────────────────────────────────────
   GET|POST /api/v1/workspaces, PATCH|DELETE /api/v1/workspaces/:id, POST /:id/default. */
var WS = { items: [], current: null, busy: false };

function wsMsg(text, ok) {
  var el = $("wsMsg");
  if (!el) return;
  el.textContent = text || "";
  el.style.color = ok === false ? "#b91c1c" : "#047857";
  el.style.display = text ? "block" : "none";
}

/* kanban (2026-11-24): the Workspaces screen and its Help both stated that the plan sets how many
   workspaces an account may have. Measured live: NO FunnelSwift plan carries a `max_workspaces`
   key, so the ceiling is unset for every plan and the claim was false on every screen. The line is
   now READ from the workspace's own plan row (`current_plan.features.max_workspaces`, the same field
   the server enforces in src/workspaces/handlers.rs), so it states the cap when a plan sets one and
   says plainly that none is set otherwise. A plan that does set one keeps the server's own refusal. */
function wsAllowanceLine() {
  var cp = (U && U.current_plan) || null;
  var f = (cp && cp.features) || null;
  var raw = f ? f.max_workspaces : null;
  var n = Number(raw);
  if (f && raw !== null && raw !== undefined && raw !== '' && isFinite(n) && n > 0) {
    return 'Your plan allows up to ' + n + ' workspace' + (n === 1 ? '' : 's') + '.';
  }
  return 'Your plan does not limit how many workspaces this account can run.';
}

function LWSP() {
  $("ct").innerHTML =
    '<div class="cc"><h2>🗂️ Workspaces</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">A workspace is a separate drawer inside this business account. '
    + wsAllowanceLine() + ' Exactly one workspace is the default a new sign-in opens.</p>'
    + '<div id="wsList" style="margin-top:12px"><div class="loading">Loading your workspaces…</div></div>'
    + '<div id="wsMsg" style="font-size:13px;margin-top:10px;display:none"></div></div>'
    + '<div class="cc"><h2>Add a workspace</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">Give it the name your team will recognise — a client, a location, or a brand you run from the same account.</p>'
    + '<div style="display:flex;gap:14px;flex-wrap:wrap;margin-top:12px;align-items:flex-end">'
    + '<div style="flex:1;min-width:200px"><label for="wsName" style="display:block;font-size:13px;font-weight:600;color:#334155;margin-bottom:6px">Workspace name</label>'
    + '<input type="text" id="wsName" maxlength="120" placeholder="e.g. Miami office" style="width:100%;box-sizing:border-box;padding:10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px"></div>'
    + '<button class="btn" id="wsCreate" onclick="createWorkspace()">Create workspace</button></div></div>';
  loadWorkspaces();
}

function loadWorkspaces() {
  api("/api/v1/workspaces").then(function (d) {
    WS.items = (d && d.workspaces) || [];
    renderWorkspaces();
  }).catch(function (e) {
    var el = $("wsList");
    if (el) el.innerHTML = '<div style="color:#b91c1c;font-size:13px">' + X(e.message) + "</div>";
  });
}

function renderWorkspaces() {
  var el = $("wsList");
  if (!el) return;
  var admin = wsCanManage();
  if (!WS.items.length) {
    el.innerHTML = '<div style="color:#64748b;font-size:13px">No workspaces yet — create the first one below.</div>';
    return;
  }
  el.innerHTML = WS.items.map(function (w) {
    var id = String(w.id);
    return '<div style="display:flex;gap:12px;align-items:center;justify-content:space-between;padding:10px 0;border-bottom:1px solid #eef2f7">'
      + "<div><strong>" + X(w.name) + "</strong>"
      + (w.is_default ? ' <span style="background:#eef2ff;color:#3730a3;font-size:11px;padding:1px 8px;border-radius:10px">Default</span>' : "") + (WS.current && String(WS.current.id) === id ? ' <span style="background:#ecfdf5;color:#047857;font-size:11px;padding:1px 8px;border-radius:10px">Signed in</span>' : "")
      + "</div><div style=\"display:flex;gap:8px\">"
      + (WS.current && String(WS.current.id) === id ? "" : '<button class="btn" onclick="switchWorkspace(\'' + id + "')\">Switch</button>") + (admin && !w.is_default ? '<button class="btn" onclick="setDefaultWorkspace(\'' + id + "')\">Make default</button>" : "")
      + (admin ? '<button class="btn" onclick="renameWorkspace(\'' + id + "')\">Rename</button>" : "")
      + (admin && WS.items.length > 1 ? '<button class="btn" onclick="deleteWorkspace(\'' + id + "')\">Delete</button>"
        : admin ? '<button class="btn" disabled title="An account must keep at least one workspace" style="opacity:.5;cursor:not-allowed">Delete</button>' : "")
      + "</div></div>";
  }).join("");
  /* The server refuses to delete an account's last workspace ("An account must always keep at
     least one workspace"), so the row must not offer a Delete that can only fail (measured
     2026-11-24: the button was live on the only workspace and every press answered 400). */
  if (WS.items.length === 1) {
    el.innerHTML += '<p style="color:#64748b;font-size:12px;margin:10px 0 0">This is the only workspace on the account, so it cannot be deleted. Create another one first &mdash; an account must always keep at least one.</p>';
  }
}

function switchWorkspace(id) {
  var idx = WS.items.findIndex(function (w) { return String(w.id) === String(id); });
  if (idx >= 0) wsSwitch(idx);
}

function createWorkspace() {
  var input = $("wsName");
  var name = ((input && input.value) || "").trim();
  if (!name) { wsMsg("Give the workspace a name first.", false); return; }
  var btn = $("wsCreate");
  if (btn) btn.disabled = true;
  api("/api/v1/workspaces", { method: "POST", body: JSON.stringify({ name: name }) })
    .then(function () {
      if (input) input.value = "";
      wsMsg("Workspace created.", true);
      loadWorkspaces();
    })
    .catch(function (e) { wsMsg(e.message, false); })
    .then(function () { if (btn) btn.disabled = false; });
}

function renameWorkspace(id) {
  var current = (WS.items.filter(function (w) { return String(w.id) === id; })[0] || {}).name || "";
  var name = window.prompt("New name for this workspace:", current);
  if (name === null) return;
  api("/api/v1/workspaces/" + id, { method: "PATCH", body: JSON.stringify({ name: name }) })
    .then(function () { wsMsg("Workspace renamed.", true); loadWorkspaces(); })
    .catch(function (e) { wsMsg(e.message, false); });
}

function setDefaultWorkspace(id) {
  api("/api/v1/workspaces/" + id + "/default", { method: "POST" })
    .then(function () { wsMsg("This workspace now opens on sign-in.", true); loadWorkspaces(); })
    .catch(function (e) { wsMsg(e.message, false); });
}

function deleteWorkspace(id) {
  if (!window.confirm("Delete this workspace? Your account must keep at least one.")) return;
  api("/api/v1/workspaces/" + id, { method: "DELETE" })
    .then(function () { wsMsg("Workspace deleted.", true); loadWorkspaces(); })
    .catch(function (e) { wsMsg(e.message, false); });
}

/* ── Top-bar workspace switcher ──────────────────────────────────────────────────────────────
   Switch / add / rename / delete / make-default, from the header. A member sees Switch + Add;
   the owner/admin also sees Rename / Delete / Make default — the server enforces the same rule. */
function wsCanManage() {
  return !!(U && (U.is_workspace_owner || U.is_admin));
}

function paintWsSwitcher() {
  var el = $("wsCurrentName");
  if (el) el.textContent = WS.current ? WS.current.name : "Workspace";
}

async function loadWsSwitcher() {
  try {
    var d = await api("/api/v1/workspaces");
    WS.items = (d && d.workspaces) || [];
  } catch (e) { WS.items = []; }
  var cur = null;
  try { cur = JSON.parse(localStorage.getItem("ws_fs_workspace") || "null"); } catch (e) {}
  var match = null;
  if (cur && cur.id) match = WS.items.filter(function (w) { return w.id === cur.id; })[0];
  if (!match) match = WS.items.filter(function (w) { return w.is_default; })[0] || WS.items[0] || null;
  WS.current = match;
  if (match) { try { localStorage.setItem("ws_fs_workspace", JSON.stringify(match)); } catch (e) {} }
  paintWsSwitcher();
  if ($("wsList")) renderWorkspaces();
}

function toggleWsMenu() {
  var m = $("wsMenu");
  if (!m) return;
  if (m.style.display !== "none") { m.style.display = "none"; return; }
  renderWsMenu();
  m.style.display = "block";
}

function wsBtn(label, onclick, danger) {
  return '<button onclick="' + onclick + '" style="background:#fff;color:' + (danger ? "#b91c1c" : "#1e1b4b") + ';border:1px solid ' + (danger ? "#fecaca" : "#e2e8f0") + ';border-radius:8px;padding:3px 8px;font-size:11px;font-weight:600;cursor:pointer">' + label + '</button>';
}

function renderWsMenu() {
  var m = $("wsMenu");
  if (!m) return;
  var admin = wsCanManage();
  var h = '<div style="padding:8px 14px 4px;font-size:11px;color:#64748b;text-transform:uppercase;letter-spacing:.4px">Workspaces</div>';
  if (!WS.items.length) h += '<div style="padding:6px 14px;font-size:13px;color:#64748b">No workspaces yet.</div>';
  WS.items.forEach(function (w, i) {
    var cur = WS.current && WS.current.id === w.id;
    h += '<div style="display:flex;align-items:center;gap:6px;padding:6px 14px 2px">'
      + '<span style="flex:1;font-weight:' + (cur ? "600" : "400") + ';overflow:hidden;text-overflow:ellipsis;white-space:nowrap">' + X(w.name) + '</span>'
      + (w.is_default ? '<span style="font-size:10px;color:#64748b">default</span>' : '')
      + (cur ? '<span style="font-size:12px">&#10003;</span>' : '') + '</div>';
    h += '<div style="display:flex;gap:4px;padding:2px 14px 8px;border-bottom:1px solid #eef2f7">'
      + (cur ? '' : wsBtn("Switch", "wsSwitch(" + i + ")"))
      + (admin ? wsBtn("Rename", "wsRename(" + i + ")") : '')
      + (admin && !w.is_default ? wsBtn("Make default", "wsMakeDefault(" + i + ")") : '')
      + (admin ? wsBtn("Delete", "wsDelete(" + i + ")", true) : '')
      + '</div>';
  });
  h += '<div style="border-top:1px solid #eef2f7;margin:4px 0 0"></div>';
  h += '<button onclick="wsAdd()" style="width:100%;text-align:left;background:none;border:none;padding:8px 14px;font-size:13px;font-weight:600;color:#1e1b4b;cursor:pointer">➕ Add workspace</button>';
  m.innerHTML = h;
}

async function wsSwitch(idx) {
  var w = WS.items[idx];
  if (!w || WS.busy) return;
  WS.busy = true;
  try {
    var d = await api("/api/v1/workspaces/" + w.id + "/switch", { method: "POST" });
    var tok = d.token;
    if (!tok) throw new Error("No token returned");
    T = tok;
    localStorage.setItem("ws_fs_token", tok);
    try { localStorage.setItem("ws_fs_workspace", JSON.stringify(d.workspace || w)); } catch (e) {}
    window.location.reload();
  } catch (e) {
    alert((e && e.message) ? e.message : "Could not switch workspace");
  } finally { WS.busy = false; }
}

async function wsAdd() {
  if (WS.busy) return;
  var name = (window.prompt("Name for the new workspace") || "").trim();
  if (!name) return;
  WS.busy = true;
  try {
    await api("/api/v1/workspaces", { method: "POST", body: JSON.stringify({ name: name }) });
    await loadWsSwitcher();
    renderWsMenu();
  } catch (e) {
    alert((e && e.message) ? e.message : "Could not add workspace");
  } finally { WS.busy = false; }
}

async function wsRename(idx) {
  var w = WS.items[idx];
  if (!w || WS.busy) return;
  var name = (window.prompt("New name for this workspace:", w.name) || "").trim();
  if (!name || name === w.name) return;
  WS.busy = true;
  try {
    await api("/api/v1/workspaces/" + w.id, { method: "PATCH", body: JSON.stringify({ name: name }) });
    await loadWsSwitcher();
    renderWsMenu();
  } catch (e) {
    alert((e && e.message) ? e.message : "Could not rename workspace");
  } finally { WS.busy = false; }
}

async function wsMakeDefault(idx) {
  var w = WS.items[idx];
  if (!w || WS.busy) return;
  WS.busy = true;
  try {
    await api("/api/v1/workspaces/" + w.id + "/default", { method: "POST" });
    await loadWsSwitcher();
    renderWsMenu();
  } catch (e) {
    alert((e && e.message) ? e.message : "Could not change the default workspace");
  } finally { WS.busy = false; }
}

async function wsDelete(idx) {
  var w = WS.items[idx];
  if (!w || WS.busy) return;
  if (!window.confirm('Delete "' + w.name + '"? Your account must keep at least one workspace.')) return;
  WS.busy = true;
  try {
    await api("/api/v1/workspaces/" + w.id, { method: "DELETE" });
    await loadWsSwitcher();
    renderWsMenu();
  } catch (e) {
    alert((e && e.message) ? e.message : "Could not delete workspace");
  } finally { WS.busy = false; }
}

loadWsSwitcher();

/* ── Inbox ────────────────────────────────────────────────────────────────────────────────────
   GET|POST /api/v1/private-email/domains (+ /:id/verify, /:id/records), /boxes, /messages. */
var INBOX = { domains: [], boxes: [], messages: [], q: "" };

function inboxMsg(text, ok) {
  var el = $("inboxMsg");
  if (!el) return;
  el.textContent = text || "";
  el.style.color = ok === false ? "#b91c1c" : "#047857";
  el.style.display = text ? "block" : "none";
}

function LINBOX() {
  $("ct").innerHTML =
    '<div class="cc"><h2>📬 Your inbox</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">Your own addresses on your own domain. Open the mail client to read and answer — it is the same account, so there is nothing to sign in to twice.</p>'
    + '<div style="margin:12px 0 4px"><a class="btn" id="inboxOpen" href="https://inbox.funnelswift.net" target="_blank" rel="noopener" style="text-decoration:none;display:inline-block">Open the mail client</a></div>'
    + '<div id="inboxMsg" style="font-size:13px;margin-top:10px;display:none"></div></div>'
    + '<div class="cc"><h2>Your domains</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">Add the domain you already own. We print the exact records to paste at your DNS provider, and until they verify the addresses below cannot receive mail.</p>'
    + '<div id="inboxDomains" style="margin-top:12px"><div class="loading">Loading domains…</div></div>'
    + '<div style="display:flex;gap:14px;flex-wrap:wrap;margin-top:16px;align-items:flex-end">'
    + '<div style="flex:1;min-width:200px"><label for="domName" style="display:block;font-size:13px;font-weight:600;color:#334155;margin-bottom:6px">Your domain</label>'
    + '<input type="text" id="domName" maxlength="255" placeholder="yourbusiness.com" style="width:100%;box-sizing:border-box;padding:10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px"></div>'
    + '<div style="flex:1;min-width:220px"><label for="domKey" style="display:block;font-size:13px;font-weight:600;color:#334155;margin-bottom:6px">Mailgun API key</label>'
    + '<input type="password" id="domKey" maxlength="200" placeholder="key-… (stored encrypted)" style="width:100%;box-sizing:border-box;padding:10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px"></div>'
    + '<button class="btn" id="domAdd" onclick="addInboxDomain()">Add domain</button></div></div>'
    + '<div class="cc"><h2>Your addresses</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">Every address the inbox receives on. A plan limit is enforced by the server, and its refusal is the sentence shown here — never a dead button.</p>'
    + '<div id="inboxBoxes" style="margin-top:12px"><div class="loading">Loading addresses…</div></div>'
    + '<div style="display:flex;gap:14px;flex-wrap:wrap;margin-top:16px;align-items:flex-end">'
    + '<div style="flex:1;min-width:180px"><label for="boxDomain" style="display:block;font-size:13px;font-weight:600;color:#334155;margin-bottom:6px">On domain</label>'
    + '<select id="boxDomain" style="width:100%;box-sizing:border-box;padding:10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px"></select></div>'
    + '<div style="flex:1;min-width:140px"><label for="boxLocal" style="display:block;font-size:13px;font-weight:600;color:#334155;margin-bottom:6px">Address</label>'
    + '<input type="text" id="boxLocal" maxlength="64" placeholder="info" style="width:100%;box-sizing:border-box;padding:10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px"></div>'
    + '<button class="btn" id="boxAdd" onclick="addInboxBox()">Create address</button></div></div>'
    + '<div class="cc"><h2>Recent mail</h2>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">The newest messages that arrived at any of your addresses. Reading the whole thread happens in the mail client.</p>'
    + '<div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px;align-items:center">'
    + '<input type="search" id="inboxSearch" value="' + X(INBOX.q || "") + '" placeholder="Search subject, sender or text" aria-label="Search mail" autocomplete="off" style="flex:1;min-width:200px;box-sizing:border-box;padding:9px 10px;border:1px solid #e2e8f0;border-radius:8px;font-size:14px">'
    + '<button class="btn" id="inboxSearchClear" style="display:' + (INBOX.q ? "inline-block" : "none") + '">Clear search</button>'
    + '</div>'
    + '<div id="inboxRecent" style="margin-top:12px"><div class="loading">Loading messages…</div></div></div>';
  bindInboxSearch();
  loadInbox();
}

function loadInbox() {
  api("/api/v1/private-email/domains").then(function (d) {
    INBOX.domains = (d && d.domains) || [];
    renderInboxDomains();
    loadInboxBoxes();
  }).catch(function (e) {
    var el = $("inboxDomains");
    if (el) el.innerHTML = '<div style="color:#b91c1c;font-size:13px">' + X(e.message) + "</div>";
  });
  loadInboxMessages();
}

/* SEARCH (kanban t_843293af). The server's list route has always accepted `q` (subject, sender and
   the opening text, case-insensitive) and this list never sent it. Type-and-pause re-queries 350 ms
   after typing stops, or at once on Enter. BOTH clear buttons are bound by hand: `a || b` binds only
   the first element that exists, which is how the in-place button went dead in the mail client. */
function inboxMessagesUrl() {
  var q = String(INBOX.q || "").trim();
  return "/api/v1/private-email/messages?limit=20" + (q ? "&q=" + encodeURIComponent(q) : "");
}

function loadInboxMessages() {
  api(inboxMessagesUrl()).then(function (d) {
    INBOX.messages = (d && d.messages) || [];
    renderInboxRecent();
  }).catch(function (e) {
    var el = $("inboxRecent");
    if (el) el.innerHTML = '<div style="color:#b91c1c;font-size:13px">' + X(e.message) + "</div>";
  });
}

function runInboxSearch(val) {
  var next = String(val == null ? "" : val).trim();
  if (next === INBOX.q) return;
  INBOX.q = next;
  loadInboxMessages();
}

function clearInboxSearch() {
  INBOX.q = "";
  var si = $("inboxSearch");
  if (si) { si.value = ""; try { si.focus(); } catch (e) {} }
  loadInboxMessages();
}

function bindInboxSearch() {
  var si = $("inboxSearch");
  if (!si) return;
  var t = null;
  si.oninput = function () {
    var v = this.value;
    clearTimeout(t);
    t = setTimeout(function () { runInboxSearch(v); }, 350);
  };
  si.onkeydown = function (e) {
    if (e.key === "Enter") { e.preventDefault(); clearTimeout(t); runInboxSearch(this.value); }
  };
}

function renderInboxDomains() {
  var el = $("inboxDomains");
  var sel = $("boxDomain");
  if (!el || !sel) return;
  if (!INBOX.domains.length) {
    el.innerHTML = '<div style="color:#64748b;font-size:13px">No domain yet. Add the one you own below, then paste the records we print.</div>';
    sel.innerHTML = "";
    return;
  }
  el.innerHTML = INBOX.domains.map(function (d) {
    var state = d.verified ? "Receiving" : "Waiting for your records";
    return '<div style="display:flex;gap:12px;align-items:center;justify-content:space-between;padding:10px 0;border-bottom:1px solid #eef2f7">'
      + "<div><strong>" + X(d.domain) + "</strong>"
      + ' <span style="color:#64748b;font-size:13px;margin-left:8px">' + X(state) + "</span></div>"
      + '<div style="display:flex;gap:8px">'
      + '<button class="btn" onclick="showInboxRecords(\'' + String(d.id) + "')\">Show records</button>"
      + '<button class="btn" onclick="verifyInboxDomain(\'' + String(d.id) + "')\">Check again</button>"
      + "</div></div>";
  }).join("");
  var ready = INBOX.domains.filter(function (d) { return d.verified; });
  var pick = ready.length ? ready : INBOX.domains;
  sel.innerHTML = pick.map(function (d) {
    return '<option value="' + X(String(d.id)) + '">' + X(d.domain) + "</option>";
  }).join("");
}

function loadInboxBoxes() {
  api("/api/v1/private-email/boxes").then(function (d) {
    INBOX.boxes = (d && d.boxes) || [];
    var el = $("inboxBoxes");
    if (!el) return;
    if (!INBOX.boxes.length) {
      el.innerHTML = '<div style="color:#64748b;font-size:13px">No address yet — create the first one below.</div>';
    } else {
      el.innerHTML = INBOX.boxes.map(function (b) {
        return '<div style="display:flex;gap:12px;align-items:center;justify-content:space-between;padding:10px 0;border-bottom:1px solid #eef2f7">'
          + "<div><strong>" + X(b.email_address) + "</strong>"
          + ' <span style="color:#64748b;font-size:13px;margin-left:8px">' + X(b.status || "") + "</span></div></div>";
      }).join("");
    }
  }).catch(function (e) {
    var el = $("inboxBoxes");
    if (el) el.innerHTML = '<div style="color:#b91c1c;font-size:13px">' + X(e.message) + "</div>";
  });
}

function renderInboxRecent() {
  var el = $("inboxRecent");
  if (!el) return;
  var sc = $("inboxSearchClear");
  if (sc) { sc.style.display = INBOX.q ? "inline-block" : "none"; sc.onclick = clearInboxSearch; }
  if (!INBOX.messages.length) {
    el.innerHTML = INBOX.q
      ? '<div style="color:#64748b;font-size:13px">No mail matches &ldquo;' + X(INBOX.q) + '&rdquo;. The search looks at the subject, the sender and the opening text of every message in this view. <button class="btn" id="inboxSearchClear2">Clear the search</button></div>'
      : '<div style="color:#64748b;font-size:13px">Nothing has arrived yet. Mail to any address above appears here.</div>';
    var sc2 = $("inboxSearchClear2");
    if (sc2) sc2.onclick = clearInboxSearch;
    return;
  }
  el.innerHTML = INBOX.messages.map(function (m) {
    var when = m.received_at ? TSFMT(m.received_at, 1) : "";
    return '<div style="padding:10px 0;border-bottom:1px solid #eef2f7">'
      + '<div style="display:flex;gap:10px;justify-content:space-between"><strong>' + X(m.subject || "(no subject)") + "</strong>"
      + '<span style="color:#64748b;font-size:13px">' + X(when) + "</span></div>"
      + '<div style="color:#64748b;font-size:13px">' + X(m.from_address || "") + " → " + X(m.address || "") + "</div>"
      + '<div style="color:#64748b;font-size:13px;margin-top:4px">' + X(m.snippet || "") + "</div></div>";
  }).join("");
}

function addInboxDomain() {
  var nameEl = $("domName"), keyEl = $("domKey");
  var name = ((nameEl && nameEl.value) || "").trim();
  var key = ((keyEl && keyEl.value) || "").trim();
  if (!name) { inboxMsg("Type the domain you own first.", false); return; }
  var btn = $("domAdd");
  if (btn) btn.disabled = true;
  api("/api/v1/private-email/domains", {
    method: "POST",
    body: JSON.stringify({ domain: name, mailgun_api_key: key })
  }).then(function () {
    if (nameEl) nameEl.value = "";
    if (keyEl) keyEl.value = "";
    inboxMsg("Domain added. Paste the records it prints, then press Check again.", true);
    loadInbox();
  }).catch(function (e) { inboxMsg(e.message, false); })
    .then(function () { if (btn) btn.disabled = false; });
}

function addInboxBox() {
  var domainId = ($("boxDomain") || {}).value;
  var localEl = $("boxLocal");
  var local = ((localEl && localEl.value) || "").trim();
  if (!domainId) { inboxMsg("Add a domain first.", false); return; }
  if (!local) { inboxMsg("Type the address you want, e.g. info.", false); return; }
  var btn = $("boxAdd");
  if (btn) btn.disabled = true;
  api("/api/v1/private-email/boxes", {
    method: "POST",
    body: JSON.stringify({ domain_id: domainId, local_part: local })
  }).then(function () {
    if (localEl) localEl.value = "";
    inboxMsg("Address created. Mail to it now lands in the inbox.", true);
    loadInbox();
  }).catch(function (e) { inboxMsg(e.message, false); })
    .then(function () { if (btn) btn.disabled = false; });
}

function verifyInboxDomain(id) {
  api("/api/v1/private-email/domains/" + id + "/verify", { method: "POST" })
    .then(function (d) {
      var ok = !!(d && d.verified);
      inboxMsg(ok ? "Your records are live — this domain receives mail now." : "Not verified yet: the records are not visible in DNS.", ok);
      loadInbox();
    }).catch(function (e) { inboxMsg(e.message, false); });
}

function showInboxRecords(id) {
  api("/api/v1/private-email/domains/" + id + "/records").then(function (d) {
    var rows = (d && d.records) || [];
    window.alert("Paste these at your DNS provider:\n\n" + rows.map(function (r) {
      return [r.type, r.name, r.value].filter(Boolean).join("  ");
    }).join("\n"));
    inboxMsg(rows.length ? "Records shown — " + rows.length + " line(s)." : "No records to show yet.", true);
  }).catch(function (e) { inboxMsg(e.message, false); });
}
