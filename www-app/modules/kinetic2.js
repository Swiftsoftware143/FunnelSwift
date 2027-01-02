/* ═══ KINETIC 2 — the template editor screen (kanban t_c491ba07) ═════════════════════════════════
   The Kinetic 2 engine (crates/kinetic-cards, `content_v2`: 8 card types, 60 templates, 25 block
   kinds) had no console screen: its assets and API existed and nothing in this console called
   them, so no card had ever been built from a template. This module is that screen (sidebar →
   Kinetic 2 editor, /app#kinetic2):

     Template picker  GET  /api/kinetic/catalog            (types + templates + themes)
     New card         POST /api/kinetic/cards {template, title?, slug?}
     Load for editing GET  /api/kinetic/cards/{id}/draft   (draft content, else live content)
     Save             PUT  /api/kinetic/cards/{id}/content
     Save draft       PUT  /api/kinetic/cards/{id}/draft
     Publish          POST /api/kinetic/cards/{id}/publish
     Address          PUT  /api/kinetic/cards/{id}/slug
     Photo            POST /api/kinetic/cards/{id}/image   (cropped avatar)
     IncentiveSwift   GET  /api/kinetic/integrations/incentiveswift

   The editor loads the crate's OWN assets — /api/kinetic/assets/kinetic-editor.js + .css (the
   section list, the "+ Add" picker, the pick form, the photo cropper) and kinetic-preview.js +
   kinetic-preview.wasm (the Rust renderer compiled to WebAssembly: the live preview, the entry
   list and the picker all come from the same code the public page runs). Saving still goes
   through the server, which runs the same checker and answers 422 with the list of problems.
   ═══════════════════════════════════════════════════════════════════════════════════════════════ */

var K2S = {
  cat: null,        // /api/kinetic/catalog
  cards: null,      // GET /api/v1/kinetic/cards
  card: null,       // this card's row from the list
  cardId: "",       // editing target
  slug: "",
  content: null,    // the card's content_v2 working copy
  kp: null,         // KineticPreview instance (wasm)
  entries: [],      // render::expand_order — the section list
  groups: [],       // picker::menu — "+ Add"
  warnings: [],
  problems: [],
  incentives: null,
  saveContactPossible: false,
  hasDraft: false,
  dirty: false,
  type: "",         // template-picker type tab on the home screen
  t: null           // debounce timer
};

var K2_ASSETS_P = null;
var K2_STYLE_DONE = false;

function K2Style() {
  if (K2_STYLE_DONE) return;
  K2_STYLE_DONE = true;
  var st = document.createElement("style");
  st.textContent =
    ".k2-muted{color:#64748b;font-size:13px}" +
    ".k2-err{color:#b91c1c;font-size:13px}" +
    ".k2-ok{color:#15803d;font-size:13px}" +
    ".k2-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(230px,1fr));gap:10px}" +
    ".k2-tpl{border:1px solid #e2e8f0;border-radius:10px;padding:12px;background:#fff;display:flex;flex-direction:column;gap:6px}" +
    ".k2-tpl h4{margin:0;font-size:14px;color:#1e1b4b}" +
    ".k2-tpl p{margin:0;font-size:12px;color:#64748b;line-height:1.45}" +
    ".k2-tabs{display:flex;flex-wrap:wrap;gap:6px;margin:0 0 12px}" +
    ".k2-tab{border:1px solid #cbd5e1;background:#fff;border-radius:100px;padding:6px 12px;font-size:12px;cursor:pointer;color:#334155;font-family:inherit}" +
    ".k2-tab.on{background:#4f46e5;border-color:#4f46e5;color:#fff}" +
    ".k2-cardrow{display:flex;justify-content:space-between;align-items:center;gap:10px;border:1px solid #e2e8f0;border-radius:10px;padding:10px 12px;margin-bottom:8px;flex-wrap:wrap;background:#fff}" +
    ".k2-ed{display:grid;grid-template-columns:minmax(300px,1fr) minmax(300px,1fr);gap:16px;align-items:start}" +
    "@media(max-width:900px){.k2-ed{grid-template-columns:1fr}}" +
    ".k2-panel{border:1px solid #e2e8f0;border-radius:10px;padding:12px;margin-bottom:12px;background:#fff}" +
    ".k2-panel h4{margin:0 0 8px;font-size:12px;color:#1e1b4b;text-transform:uppercase;letter-spacing:.05em}" +
    ".k2-fld{display:block;margin-bottom:8px}" +
    ".k2-fld span{display:block;font-size:12px;color:#475569;margin-bottom:3px}" +
    ".k2-in{width:100%;padding:8px 9px;border:1px solid #cbd5e1;border-radius:8px;font-size:13px;box-sizing:border-box;font-family:inherit}" +
    ".k2-row{display:flex;gap:8px;flex-wrap:wrap;align-items:center}" +
    ".k2-prev{display:block;width:100%;max-width:430px;margin:0 auto;height:760px;border:1px solid #e2e8f0;border-radius:10px;background:#f8fafc}" +
    ".k2-prob{border:1px solid #fecaca;background:#fef2f2;color:#991b1b;border-radius:8px;padding:8px 10px;font-size:12px;margin-bottom:6px}" +
    ".k2-warn{border:1px solid #fde68a;background:#fffbeb;color:#92400e;border-radius:8px;padding:8px 10px;font-size:12px;margin-top:8px}" +
    ".k2-msg{font-size:13px;margin:6px 0}" +
    ".k2-json{width:100%;font-family:ui-monospace,Menlo,Consolas,monospace;font-size:11px;border:1px solid #cbd5e1;border-radius:8px;padding:8px;box-sizing:border-box}" +
    ".k2-hint{font-size:12px;color:#64748b;margin:4px 0 8px}";
  document.head.appendChild(st);
}

function K2Token() {
  try { return localStorage.getItem("ws_fs_token") || ""; } catch (e) { return ""; }
}

/* JSON request that never throws on an HTTP error: returns {status, ok, data}. The v2 routes
   answer problems as {ok:false, problems:[{path,code,message}]} on 422 — api() would flatten that
   into a bare status line, so the editor reads the body itself. */
function K2Req(url, method, body) {
  var h = { "Content-Type": "application/json" };
  var t = K2Token();
  if (t) h["Authorization"] = "Bearer " + t;
  var o = { method: method || "GET", headers: h };
  if (body !== undefined && body !== null) o.body = JSON.stringify(body);
  return fetch(url, o).then(function (r) {
    return r.text().then(function (txt) {
      var d = null;
      try { d = txt ? JSON.parse(txt) : null; } catch (e) { d = null; }
      return { status: r.status, ok: r.ok, data: d };
    });
  });
}

function K2ProblemsOf(r) {
  var d = r && r.data;
  if (d && d.problems && d.problems.length) return d.problems;
  var m = (d && (d.error || d.message)) || "";
  if (!m && r && r.status === 402) m = "Plan limit reached. Upgrade to continue.";
  if (!m && r && r.status === 401) m = "Your session has ended — sign in again.";
  if (!m) m = "The request could not be completed (code " + (r ? r.status : "?") + ").";
  return [{ path: "", code: "error", message: m }];
}

function K2PaintProblems() {
  var host = $("k2-problems");
  if (!host) return;
  host.innerHTML = "";
  (K2S.problems || []).slice(0, 12).forEach(function (p) {
    var d = document.createElement("div");
    d.className = "k2-prob";
    d.textContent = (p.path ? p.path + ": " : "") + (p.message || p.code || "Problem");
    host.appendChild(d);
  });
}

function K2Msg(text, cls) {
  var m = $("k2-msg");
  if (!m) return;
  m.className = "k2-msg " + (cls === "ok" ? "k2-ok" : cls === "err" ? "k2-err" : "k2-muted");
  m.textContent = text || "";
}

function K2State() {
  var m = $("k2-state");
  if (!m) return;
  var bits = [];
  if (K2S.dirty) bits.push("Unsaved changes");
  if (K2S.hasDraft) bits.push("Draft saved — publish it to go live");
  m.textContent = bits.join(" · ");
  m.className = "k2-msg " + (K2S.dirty ? "k2-err" : "k2-muted");
}

/* ── The crate's assets, loaded once: editor JS/CSS + preview WASM ───────────────────────────── */
function K2Script(src) {
  return new Promise(function (resolve, reject) {
    var s = document.createElement("script");
    s.src = src;
    s.async = false;
    s.onload = function () { resolve(); };
    s.onerror = function () { reject(new Error("Could not load " + src)); };
    document.head.appendChild(s);
  });
}

function K2Assets() {
  if (K2_ASSETS_P) return K2_ASSETS_P;
  K2Style();
  if (!document.getElementById("k2-editor-css")) {
    var l = document.createElement("link");
    l.id = "k2-editor-css";
    l.rel = "stylesheet";
    l.href = "/api/kinetic/assets/kinetic-editor.css";
    document.head.appendChild(l);
  }
  var ready = (window.KineticSections && window.KineticPreview)
    ? Promise.resolve()
    : K2Script("/api/kinetic/assets/kinetic-editor.js").then(function () {
        return window.KineticPreview ? undefined : K2Script("/api/kinetic/assets/kinetic-preview.js");
      });
  K2_ASSETS_P = ready
    .then(function () {
      if (K2S.kp) return K2S.kp;
      return window.KineticPreview.load("/api/kinetic/assets/kinetic-preview.wasm").then(function (kp) {
        K2S.kp = kp;
        return kp;
      });
    })
    .catch(function (e) {
      K2_ASSETS_P = null;
      throw e;
    });
  return K2_ASSETS_P;
}

/* ── Catalogue helpers ─────────────────────────────────────────────────────────────────────── */
function K2Catalog() {
  if (K2S.cat) return Promise.resolve(K2S.cat);
  return K2Req("/api/kinetic/catalog").then(function (r) {
    if (!r.ok || !r.data || !r.data.types) throw new Error("Could not load the card template library.");
    K2S.cat = r.data;
    return r.data;
  });
}
function K2TypeLabel(t) {
  var ts = (K2S.cat && K2S.cat.types) || [];
  for (var i = 0; i < ts.length; i++) if (ts[i].type === t) return ts[i].label;
  return t || "";
}
function K2FindTpl(id) {
  var ts = (K2S.cat && K2S.cat.types) || [];
  for (var i = 0; i < ts.length; i++) {
    var l = ts[i].templates || [];
    for (var j = 0; j < l.length; j++) if (l[j].id === id) { l[j]._type = ts[i].type; l[j]._typeLabel = ts[i].label; return l[j]; }
  }
  return null;
}
function K2TplOfLayout(layout) {
  var out = [], ts = (K2S.cat && K2S.cat.types) || [];
  for (var i = 0; i < ts.length; i++) {
    (ts[i].templates || []).forEach(function (t) {
      if (t.layout === layout) { var c = Object.assign({}, t); c._type = ts[i].type; c._typeLabel = ts[i].label; out.push(c); }
    });
  }
  return out;
}
function K2CardSummaries() {
  return (K2S.cards || []).map(function (c) { return { id: c.id, name: c.title || c.slug || "" }; });
}
function K2CardPickList() {
  return (K2S.cards || []).filter(function (c) { return c.id !== K2S.cardId; }).map(function (c) { return { id: c.id, name: c.title || c.slug || "" }; });
}
function K2CampaignIds() {
  var i = K2S.incentives;
  if (!i || !i.connected) return null;
  return (i.campaigns || []).map(function (c) { return c.id; });
}
function K2PickItem(key) {
  var gs = K2S.groups || [];
  for (var i = 0; i < gs.length; i++) {
    var it = gs[i].items || [];
    for (var j = 0; j < it.length; j++) if (it[j].key === key) return it[j];
  }
  return null;
}
function K2PubUrl() {
  var card = K2S.card;
  if (!card || !card.url) return "";
  var slug = K2S.slug || card.slug || "";
  var base = card.url.replace(/\/[^\/]+$/, "/");
  return base + encodeURIComponent(slug);
}

/* ── Home: the workspace's Kinetic 2 cards + the template picker ───────────────────────────── */
function LK2() {
  K2Style();
  K2S.cardId = "";
  K2S.card = null;
  K2S.content = null;
  K2S.problems = [];
  var ct = $("ct");
  ct.innerHTML =
    '<div class="cc k2-wrap">' +
    '<div style="margin-bottom:12px"><h3 style="margin:0">Kinetic 2 — template editor</h3>' +
    '<p class="k2-muted" style="margin:4px 0 0">Start a card from one of the templates below, then edit its text, buttons, sections and colours with a live preview. ' +
    'Cards made here are Kinetic 2 cards (layout 2). Your classic cards stay on <a href="#cards">My Cards</a>.</p></div>' +
    '<div id="k2-home"><p class="k2-muted">Loading the template library…</p></div></div>';
  K2Home();
}

function K2Home() {
  Promise.all([K2Catalog(), K2Req("/api/v1/kinetic/cards")]).then(function (res) {
    var cat = res[0];
    K2S.cards = (res[1].data && res[1].data.cards) || [];
    var host = $("k2-home");
    if (!host) return;
    host.innerHTML = "";

    // 1. this workspace's Kinetic 2 cards
    var v2 = K2S.cards.filter(function (c) { return c.is_v2; });
    var hd = document.createElement("h4");
    hd.style.cssText = "margin:14px 0 8px;font-size:14px;color:#1e1b4b";
    hd.textContent = "Your Kinetic 2 cards (" + v2.length + ")";
    host.appendChild(hd);
    if (!v2.length) {
      var nop = document.createElement("p");
      nop.className = "k2-muted";
      nop.style.margin = "0 0 12px";
      nop.textContent = "No Kinetic 2 card yet — pick a template below to make your first one.";
      host.appendChild(nop);
    }
    v2.forEach(function (c) {
      var row = document.createElement("div");
      row.className = "k2-cardrow";
      var left = document.createElement("div");
      var b = document.createElement("b");
      b.style.fontSize = "14px";
      b.textContent = c.title || c.slug;
      left.appendChild(b);
      var sub = document.createElement("div");
      sub.className = "k2-muted";
      sub.textContent = (c.is_active ? "" : "Draft · ") + (c.url || "");
      left.appendChild(sub);
      row.appendChild(left);
      var right = document.createElement("div");
      right.className = "k2-row";
      if (c.url && c.is_active) {
        var a = document.createElement("a");
        a.className = "btn btn-o btn-sm";
        a.href = c.url;
        a.target = "_blank";
        a.rel = "noopener";
        a.textContent = "Open public page ↗";
        right.appendChild(a);
      }
      var ed = document.createElement("button");
      ed.type = "button";
      ed.className = "btn btn-sm btn-p";
      ed.textContent = "Edit";
      ed.setAttribute("data-card", c.id);
      ed.addEventListener("click", function () { K2Open(c.id); });
      right.appendChild(ed);
      row.appendChild(right);
      host.appendChild(row);
    });

    // 2. the template picker: types from GET /api/kinetic/catalog, templates under each
    var types = cat.types || [];
    var tabWrap = document.createElement("div");
    tabWrap.className = "k2-tabs";
    types.forEach(function (t) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "k2-tab";
      b.setAttribute("data-type", t.type);
      b.textContent = t.label + " (" + (t.templates || []).length + ")";
      b.addEventListener("click", function () { K2S.type = t.type; K2Home(); });
      tabWrap.appendChild(b);
    });
    host.appendChild(document.createElement("hr")).style.cssText = "border:none;border-top:1px solid #e2e8f0;margin:16px 0";
    var th = document.createElement("h4");
    th.style.cssText = "margin:0 0 8px;font-size:14px;color:#1e1b4b";
    th.textContent = "Start from a template";
    host.appendChild(th);
    host.appendChild(tabWrap);

    var cur = K2S.type || (types[0] && types[0].type);
    var curType = null;
    types.forEach(function (t) { if (t.type === cur) curType = t; });
    if (curType) {
      Array.prototype.forEach.call(tabWrap.children, function (b) {
        if (b.getAttribute("data-type") === cur) b.className = "k2-tab on";
      });
      var grid = document.createElement("div");
      grid.className = "k2-grid";
      (curType.templates || []).forEach(function (t) {
        var tile = document.createElement("div");
        tile.className = "k2-tpl";
        var h4 = document.createElement("h4");
        h4.textContent = t.name;
        tile.appendChild(h4);
        var p = document.createElement("p");
        p.textContent = t.summary || "";
        tile.appendChild(p);
        var meta = document.createElement("div");
        meta.className = "k2-muted";
        meta.style.fontSize = "11px";
        var bits = [];
        if (t.layout) bits.push(t.layout.replace(/_/g, " "));
        if (t.blocks && t.blocks.length) bits.push(t.blocks.length + " blocks");
        if (t.default_theme) bits.push("theme: " + t.default_theme);
        meta.textContent = bits.join(" · ");
        tile.appendChild(meta);
        var use = document.createElement("button");
        use.type = "button";
        use.className = "btn btn-sm btn-p";
        use.textContent = "Use this template";
        use.setAttribute("data-tpl", t.id);
        use.addEventListener("click", function () { K2NewCardModal(t.id, curType.label); });
        tile.appendChild(use);
        grid.appendChild(tile);
      });
      host.appendChild(grid);
    }
    K2HomeCount = (cat.types || []).reduce(function (n, t) { return n + (t.templates || []).length; }, 0);
    K2HomeTypes = (cat.types || []).length;
  }).catch(function (e) {
    var host = $("k2-home");
    if (host) host.innerHTML = '<p class="k2-err">' + X((e && e.message) || String(e)) + "</p>";
  });
}
var K2HomeCount = 0;
var K2HomeTypes = 0;

/* ── New card from a template ──────────────────────────────────────────────────────────────── */
function K2NewCardModal(tplId, typeLabel) {
  var tpl = K2FindTpl(tplId);
  if (!tpl) return;
  O("New Kinetic 2 card — " + tpl.name, function () {
    var mb = $("mb");
    mb.innerHTML = "";
    var p = document.createElement("p");
    p.className = "k2-muted";
    p.style.margin = "0 0 10px";
    p.textContent = (typeLabel ? typeLabel + " · " : "") + (tpl.summary || "") +
      " The card starts from this template — you can change the text, buttons, sections and colours on the next screen.";
    mb.appendChild(p);

    var l1 = document.createElement("label");
    l1.className = "k2-fld";
    var s1 = document.createElement("span");
    s1.textContent = "Card name (shown as the card's heading)";
    l1.appendChild(s1);
    var t1 = document.createElement("input");
    t1.className = "k2-in";
    t1.id = "k2-new-title";
    t1.type = "text";
    t1.placeholder = "Your name or business";
    t1.maxLength = 100;
    l1.appendChild(t1);
    mb.appendChild(l1);

    var l2 = document.createElement("label");
    l2.className = "k2-fld";
    var s2 = document.createElement("span");
    s2.textContent = "Address on kntcrd.com (optional — made from the name when empty)";
    l2.appendChild(s2);
    var t2 = document.createElement("input");
    t2.className = "k2-in";
    t2.id = "k2-new-slug";
    t2.type = "text";
    t2.placeholder = "your-address";
    t2.maxLength = 50;
    l2.appendChild(t2);
    mb.appendChild(l2);

    var msg = document.createElement("div");
    msg.id = "k2-new-msg";
    msg.className = "k2-msg k2-muted";
    mb.appendChild(msg);

    var row = document.createElement("div");
    row.className = "k2-row";
    var go = document.createElement("button");
    go.type = "button";
    go.className = "btn btn-p";
    go.id = "k2-new-create";
    go.textContent = "Create card";
    go.addEventListener("click", function () {
      var title = ($("k2-new-title") && $("k2-new-title").value || "").trim();
      var slug = ($("k2-new-slug") && $("k2-new-slug").value || "").trim();
      if (!title) {
        msg.className = "k2-msg k2-err";
        msg.textContent = "Give the card a name first — it is the heading on the card.";
        return;
      }
      go.disabled = true;
      msg.className = "k2-msg k2-muted";
      msg.textContent = "Creating the card…";
      K2Req("/api/kinetic/cards", "POST", { template: tplId, title: title, slug: slug }).then(function (r) {
        go.disabled = false;
        if (r.ok && r.data && r.data.ok) {
          C();
          K2Open(r.data.id);
          return;
        }
        if (r.status === 402) {
          var m = K2ProblemsOf(r)[0].message;
          msg.className = "k2-msg k2-err";
          msg.textContent = m;
          var up = document.createElement("a");
          up.href = "#upgrade";
          up.textContent = " See the plans";
          msg.appendChild(up);
          return;
        }
        msg.className = "k2-msg k2-err";
        msg.textContent = K2ProblemsOf(r).map(function (x) { return x.message; }).join(" ");
      }).catch(function (e) {
        go.disabled = false;
        msg.className = "k2-msg k2-err";
        msg.textContent = (e && e.message) || String(e);
      });
    });
    row.appendChild(go);
    var cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "btn";
    cancel.textContent = "Cancel";
    cancel.addEventListener("click", function () { C(); });
    row.appendChild(cancel);
    mb.appendChild(row);
    try { t1.focus(); } catch (e) {}
  });
}

/* ── Open a card in the editor ─────────────────────────────────────────────────────────────── */
function K2Open(cardId) {
  K2Style();
  K2S.cardId = cardId;
  K2S.problems = [];
  K2S.dirty = false;
  K2S.hasDraft = false;
  K2S.content = null;
  K2S.entries = [];
  K2S.groups = [];
  $("ct").innerHTML = '<div class="cc k2-wrap"><p class="k2-muted" id="k2-loading">Opening the Kinetic 2 editor…</p></div>';
  Promise.all([
    K2Catalog(),
    K2Req("/api/kinetic/cards/" + encodeURIComponent(cardId) + "/draft"),
    K2Req("/api/v1/kinetic/cards"),
    K2Req("/api/kinetic/integrations/incentiveswift"),
    K2Assets()
  ]).then(function (res) {
    var draft = res[1];
    if (!draft.ok || !draft.data || !draft.data.content) {
      $("ct").innerHTML = '<div class="cc k2-wrap"><p class="k2-err">' +
        X(K2ProblemsOf(draft)[0].message) + '</p><p><button type="button" class="btn btn-o" onclick="LK2()">← All Kinetic 2 cards</button></p></div>';
      return;
    }
    K2S.cards = (res[2].data && res[2].data.cards) || [];
    K2S.incentives = res[3].ok ? (res[3].data || { connected: false, campaigns: [] }) : { connected: false, campaigns: [] };
    K2S.content = draft.data.content;
    K2S.hasDraft = !!draft.data.has_draft;
    var row = null;
    (K2S.cards || []).forEach(function (c) { if (c.id === cardId) row = c; });
    K2S.card = row || null;
    K2S.slug = (row && row.slug) || "";
    K2DrawEditor();
    K2View();
  }).catch(function (e) {
    $("ct").innerHTML = '<div class="cc k2-wrap"><p class="k2-err">' + X((e && e.message) || String(e)) +
      '</p><p><button type="button" class="btn btn-o" onclick="LK2()">← All Kinetic 2 cards</button></p></div>';
  });
}

function K2Inp(id, label, value, ph) {
  return '<label class="k2-fld"><span>' + X(label) + '</span><input class="k2-in" id="' + id +
    '" type="text" placeholder="' + X(ph || "") + '" value="' + X(value == null ? "" : value) + '"></label>';
}

function K2DrawEditor() {
  var c = K2S.content;
  var hd = c.header || {};
  var cat = K2S.cat || {};
  var tpl = K2FindTpl(c.template);
  var layout = tpl ? tpl.layout : "";
  var pub = K2PubUrl();
  var themes = cat.themes || [];

  var themeOpts = '<option value="">Template default' + (tpl ? " (" + X(tpl.default_theme || "") + ")" : "") + "</option>";
  themes.forEach(function (t) {
    themeOpts += '<option value="' + X(t.id) + '"' + (c.theme === t.id ? " selected" : "") + ">" + X(t.label) + (t.premium ? " (premium)" : "") + "</option>";
  });

  var tplOpts = "";
  K2TplOfLayout(layout).forEach(function (t) {
    tplOpts += '<option value="' + X(t.id) + '"' + (t.id === c.template ? " selected" : "") + ">" + X(t.name) + " · " + X(t._typeLabel || t._type || "") + "</option>";
  });

  var KINDS = [["link", "Web link"], ["call", "Call"], ["text", "Text message"], ["whatsapp", "WhatsApp"], ["email", "Email"],
    ["book", "Book a time"], ["form", "Open the card's form"], ["download", "Download"], ["app_store", "App Store"],
    ["play_store", "Play Store"], ["card", "Open another card"], ["calendar", "Calendar file"], ["reward", "IncentiveSwift reward"]];
  var pr = c.primary || null;
  var kindOpts = "";
  KINDS.forEach(function (k) {
    kindOpts += '<option value="' + k[0] + '"' + (pr && pr.kind === k[0] ? " selected" : "") + ">" + X(k[1]) + "</option>";
  });

  var h = "";
  h += '<div class="cc k2-wrap">';
  h += '<div class="k2-row" style="justify-content:space-between;margin-bottom:8px">';
  h += '<button type="button" class="btn btn-o btn-sm" id="k2-back">← All Kinetic 2 cards</button>';
  h += '<div class="k2-row">';
  if (pub) h += '<a id="k2-pub" class="btn btn-o btn-sm" href="' + X(pub) + '" target="_blank" rel="noopener">Open public page ↗</a>';
  h += '<button type="button" class="btn btn-sm" id="k2-btn-draft">Save draft</button>';
  h += '<button type="button" class="btn btn-sm btn-p" id="k2-btn-save">Save</button>';
  h += '<button type="button" class="btn btn-sm btn-p" id="k2-btn-publish">Publish</button>';
  h += "</div></div>";
  h += '<div class="k2-row" style="justify-content:space-between"><div id="k2-msg" class="k2-msg k2-muted"></div><div id="k2-state" class="k2-msg k2-muted"></div></div>';
  h += '<div id="k2-problems"></div>';
  h += '<div class="k2-ed"><div id="k2-left">';

  // Card & address
  h += '<div class="k2-panel"><h4>Card &amp; address</h4>';
  h += '<div class="k2-muted" style="margin-bottom:8px">Template: <b>' + X(tpl ? tpl.name : c.template) + "</b> · " + X(K2TypeLabel(tpl && tpl._type || (tpl && tpl.card_type) || "")) + "</div>";
  h += '<div class="k2-row" style="align-items:flex-end">';
  h += '<label class="k2-fld" style="flex:1;min-width:160px;margin-bottom:0"><span>Address (kntcrd.com/…)</span>' +
    '<input class="k2-in" id="k2-slug" type="text" maxlength="50" value="' + X(K2S.slug) + '"></label>';
  h += '<button type="button" class="btn btn-o btn-sm" id="k2-slug-btn">Change address</button>';
  h += "</div>";
  h += '<div class="k2-hint" id="k2-slug-note"></div>';
  h += '<div class="k2-row" id="k2-owner-row" style="display:none"><input type="file" id="k2-owner" accept="image/png,image/jpeg,image/webp" style="font-size:12px"></div>';
  h += "</div>";

  // Header fields
  h += '<div class="k2-panel"><h4>Heading</h4>';
  h += K2Inp("k2-f-name", "Name (required)", hd.name, "Your name or business");
  h += K2Inp("k2-f-title", "Job title", hd.title, "Founder");
  h += K2Inp("k2-f-org", "Company", hd.org, "Northwind Group");
  h += K2Inp("k2-f-tagline", "One line under the name", hd.tagline, "What you do, in one line");
  h += '<label class="k2-fld"><span>About (short paragraph)</span><textarea class="k2-in" id="k2-f-about" rows="3" maxlength="280">' + X(hd.about || "") + "</textarea></label>";
  h += K2Inp("k2-f-avatar", "Photo URL (round picture)", hd.avatar_url, "https://…");
  h += '<div class="k2-row"><input type="file" id="k2-f-avatarfile" accept="image/png,image/jpeg,image/webp" style="font-size:12px"><span class="k2-muted" id="k2-avatar-msg" style="font-size:12px">or upload a photo</span></div>';
  h += "</div>";

  // Main button
  h += '<div class="k2-panel"><h4>Main button</h4>';
  if (pr) {
    h += K2Inp("k2-f-plabel", "Button label", pr.label, "Book a meeting");
    h += '<label class="k2-fld"><span>What it does</span><select class="k2-in" id="k2-f-pkind">' + kindOpts + "</select></label>";
    h += K2Inp("k2-f-pvalue", "Address / phone / email / card id (by kind)", pr.value, "https://…");
  } else {
    h += '<p class="k2-muted">This card has no main button. Add one with “+ Add a button or section” in Sections.</p>';
  }
  h += "</div>";

  // Look
  h += '<div class="k2-panel"><h4>Look</h4>';
  h += '<label class="k2-fld"><span>Theme</span><select class="k2-in" id="k2-f-theme">' + themeOpts + "</select></label>";
  h += K2Inp("k2-f-brand", "Brand colour (one hex colour — overrides the theme accent)", c.brand_color, "#1a7f99");
  h += '<label class="k2-fld"><span>Template (same card type only)</span><select class="k2-in" id="k2-f-template">' + tplOpts + "</select></label>";
  h += "</div>";

  // Sections
  h += '<div class="k2-panel"><h4>Sections</h4>';
  h += '<p class="k2-hint">Click a row to edit it · ↑ ↓ (or drag) to move · × to remove · “+ Add a button or section” adds from the picker.</p>';
  h += '<div id="k2-sections"></div><div id="k2-edit" style="margin-top:8px"></div>';
  h += "</div>";

  // Advanced JSON
  h += '<div class="k2-panel"><h4>Advanced</h4>';
  h += '<details id="k2-json-wrap"><summary style="font-size:13px;cursor:pointer">Card data (JSON) — every field, blocks included</summary>' +
    '<p class="k2-hint">The whole card as data. Edit and press Apply, then Save. The preview and Save refuse anything the checker rejects.</p>' +
    '<textarea class="k2-json" id="k2-json" rows="10" spellcheck="false"></textarea>' +
    '<div class="k2-row" style="margin-top:6px"><button type="button" class="btn btn-o btn-sm" id="k2-json-apply">Apply JSON</button>' +
    '<button type="button" class="btn btn-o btn-sm" id="k2-json-refresh">Reload from card</button></div></details>';
  h += "</div>";

  h += "</div>"; // left

  // Right: preview
  h += '<div id="k2-right"><div class="k2-panel" style="position:sticky;top:8px"><h4>Live preview</h4>';
  h += '<iframe id="k2-prev" class="k2-prev" title="Card preview" sandbox="allow-scripts allow-popups allow-forms"></iframe>';
  h += '<div id="k2-warn"></div></div></div>';
  h += "</div></div>";

  $("ct").innerHTML = h;

  // ── bindings ──
  $("k2-back").addEventListener("click", function () { LK2(); });
  $("k2-btn-save").addEventListener("click", K2Save);
  $("k2-btn-draft").addEventListener("click", K2SaveDraft);
  $("k2-btn-publish").addEventListener("click", K2Publish);
  $("k2-slug-btn").addEventListener("click", K2ChangeSlug);

  function hdr(key, val, trim) {
    var v = (val || "");
    if (trim !== false) v = v.trim();
    if (v) K2S.content.header[key] = v; else delete K2S.content.header[key];
    K2Soon();
  }
  $("k2-f-name").addEventListener("input", function () { hdr("name", this.value); });
  $("k2-f-title").addEventListener("input", function () { hdr("title", this.value); });
  $("k2-f-org").addEventListener("input", function () { hdr("org", this.value); });
  $("k2-f-tagline").addEventListener("input", function () { hdr("tagline", this.value); });
  $("k2-f-about").addEventListener("input", function () { hdr("about", this.value, false); });
  $("k2-f-avatar").addEventListener("input", function () { hdr("avatar_url", this.value); });

  $("k2-f-avatarfile").addEventListener("change", function () {
    var f = this.files && this.files[0];
    if (!f) return;
    this.value = "";
    var host = $("k2-edit");
    window.KineticSections.cropImage(host, f, { aspect: 1, width: 640, round: true, label: "Crop the photo" }, function (dataUrl) {
      $("k2-avatar-msg").textContent = "Uploading…";
      K2Req("/api/kinetic/cards/" + encodeURIComponent(K2S.cardId) + "/image", "POST", { kind: "avatar", data: dataUrl }).then(function (r) {
        if (r.ok && r.data && r.data.url) {
          K2S.content.header.avatar_url = r.data.url;
          $("k2-f-avatar").value = r.data.url;
          $("k2-avatar-msg").textContent = "Photo saved to the card.";
          K2S.dirty = true; K2State(); K2View();
        } else {
          $("k2-avatar-msg").textContent = K2ProblemsOf(r)[0].message;
        }
      }).catch(function (e) {
        $("k2-avatar-msg").textContent = (e && e.message) || String(e);
      });
    }, function () { host.innerHTML = ""; });
  });

  if (pr) {
    $("k2-f-plabel").addEventListener("input", function () { K2Primary("label", this.value); });
    $("k2-f-pkind").addEventListener("change", function () { K2Primary("kind", this.value); });
    $("k2-f-pvalue").addEventListener("input", function () { K2Primary("value", this.value); });
  }

  $("k2-f-theme").addEventListener("change", function () {
    if (this.value) K2S.content.theme = this.value; else delete K2S.content.theme;
    K2Soon();
  });
  $("k2-f-brand").addEventListener("input", function () {
    var v = this.value.trim();
    if (v) K2S.content.brand_color = v; else delete K2S.content.brand_color;
    K2Soon();
  });
  $("k2-f-template").addEventListener("change", function () {
    K2S.content.template = this.value;
    K2Soon();
  });

  $("k2-json-apply").addEventListener("click", function () {
    var raw = $("k2-json").value;
    var obj = null;
    try { obj = JSON.parse(raw); } catch (e) {
      K2S.problems = [{ path: "json", code: "invalid", message: "That isn't valid JSON: " + ((e && e.message) || "") }];
      K2PaintProblems();
      return;
    }
    K2S.content = obj;
    K2S.problems = [];
    K2S.dirty = true;
    K2View(true);
  });
  $("k2-json-refresh").addEventListener("click", function () {
    $("k2-json").value = JSON.stringify(K2S.content, null, 2);
  });
  $("k2-json").addEventListener("focus", function () { if (!this.value) this.value = JSON.stringify(K2S.content, null, 2); });

  K2State();
}

function K2Primary(field, val) {
  var c = K2S.content;
  if (!c.primary) c.primary = { label: "", kind: "link" };
  var v = (val || "").trim();
  if (field === "label") c.primary.label = val || "";
  if (field === "kind") c.primary.kind = v || "link";
  if (field === "value") { if (v) c.primary.value = v; else delete c.primary.value; }
  K2Soon();
}

function K2Soon() {
  K2S.dirty = true;
  K2State();
  if (K2S.t) clearTimeout(K2S.t);
  K2S.t = setTimeout(function () { K2S.t = null; K2View(); }, 250);
}

/* ── The WASM view: live preview + entry list + picker ─────────────────────────────────────── */
function K2View(fromJson) {
  if (!K2S.kp || !K2S.content) return;
  var r;
  try {
    r = K2S.kp.call({
      op: "view",
      content: K2S.content,
      cards: K2CardSummaries(),
      campaigns: K2CampaignIds(),
      card_id: K2S.cardId
    });
  } catch (e) {
    K2S.problems = [{ path: "content", code: "preview", message: "The preview could not read the card: " + ((e && e.message) || e) }];
    K2PaintProblems();
    return;
  }
  K2ApplyReply(r, fromJson);
}

function K2ApplyReply(r, fromJson) {
  if (!r || !r.ok) {
    K2S.problems = (r && r.problems) || [{ path: "", code: "invalid", message: "The card does not pass the check." }];
    K2PaintProblems();
    return;
  }
  K2S.problems = [];
  K2S.content = r.content;
  K2S.entries = r.entries || [];
  K2S.groups = r.groups || [];
  K2S.warnings = r.warnings || [];
  K2S.saveContactPossible = !!r.save_contact_possible;
  K2PaintProblems();
  K2PaintPreview(r.html);
  K2MountSections();
  K2PaintWarn();
  var j = $("k2-json");
  if (j && document.activeElement !== j) j.value = JSON.stringify(K2S.content, null, 2);
}

function K2PaintPreview(html) {
  var f = $("k2-prev");
  if (!f) return;
  var doc = html || "";
  // The crate's WASM preview renders with Assets::None (no stylesheet in the page), so the frame
  // links the crate's own kinetic.css — the served public page inlines the same sheet.
  if (doc.indexOf("<head>") >= 0) {
    doc = doc.replace("<head>", '<head>\n<link rel="stylesheet" href="/api/kinetic/assets/kinetic.css">\n');
  }
  f.setAttribute("srcdoc", doc || "<!doctype html><html><body></body></html>");
}

function K2PaintWarn() {
  var w = $("k2-warn");
  if (!w) return;
  w.innerHTML = "";
  (K2S.warnings || []).slice(0, 6).forEach(function (x) {
    var d = document.createElement("div");
    d.className = "k2-warn";
    d.textContent = (x.path ? x.path + ": " : "") + (x.message || x.warnings || x);
    w.appendChild(d);
  });
}

function K2MountSections() {
  var host = $("k2-sections");
  if (!host || !window.KineticSections) return;
  var saveContact = K2S.saveContactPossible ? !!K2S.content.save_contact : null;
  var secs = (K2S.entries || []).map(function (e) {
    return { key: e.key, label: e.label, edit: e.edit || null };
  });
  host.innerHTML = "";
  K2S.mount = window.KineticSections.mount(host, {
    sections: secs,
    addable: [],
    picker: K2S.groups || [],
    saveContact: saveContact,
    onChange: K2Moved,
    onEdit: K2EditEntry,
    onPick: K2Picked
  });
}

function K2Moved(order, change) {
  if (!change) return;
  if (change.type === "remove") {
    K2Wasm({ op: "remove", key: change.key });
    return;
  }
  if (change.type === "save_contact") {
    K2S.content.save_contact = false;
    K2S.dirty = true;
    K2View();
    return;
  }
  if (K2S.content) K2S.content.section_order = (order || []).slice();
  K2S.dirty = true;
  K2State();
  K2View();
}

function K2Wasm(req) {
  if (!K2S.kp) return;
  var full = {
    content: K2S.content,
    cards: K2CardSummaries(),
    campaigns: K2CampaignIds(),
    card_id: K2S.cardId,
    op: req.op
  };
  Object.keys(req).forEach(function (k) { full[k] = req[k]; });
  var r;
  try { r = K2S.kp.call(full); } catch (e) {
    K2S.problems = [{ path: "", code: "error", message: (e && e.message) || String(e) }];
    K2PaintProblems();
    return;
  }
  if (!r || !r.ok) {
    K2S.problems = (r && r.problems) || [{ path: "", code: "invalid", message: "That change isn't allowed on this card." }];
    K2PaintProblems();
    return;
  }
  var eh = $("k2-edit");
  if (eh) eh.innerHTML = "";
  K2S.dirty = true;
  K2State();
  K2ApplyReply(r);
}

/* ctx shared by pickForm: cards this account owns + the IncentiveSwift connection */
function K2PickCtx() {
  return {
    cards: K2CardPickList(),
    incentive: K2S.incentives || { connected: false, campaigns: [] },
    calendars: null
  };
}

function K2EditEntry(entry) {
  var host = $("k2-edit");
  if (!host) return;
  host.innerHTML = "";
  var item = entry && entry.edit && K2PickItem(entry.edit.item);
  if (!item) {
    var p = document.createElement("p");
    p.className = "k2-muted";
    p.textContent = "“" + (entry && entry.label || "This section") + "” has no quick form — change it in the Card data (JSON) panel.";
    host.appendChild(p);
    return;
  }
  var ctx = K2PickCtx();
  ctx.edit = entry.edit;
  window.KineticSections.pickForm(host, item, ctx, function (pick) {
    K2Wasm({ op: "update", key: entry.key, pick: pick });
  }, function () { host.innerHTML = ""; });
  if (host.scrollIntoView) host.scrollIntoView({ block: "nearest" });
}

function K2Picked(item) {
  var host = $("k2-edit");
  if (!host) return;
  host.innerHTML = "";
  window.KineticSections.pickForm(host, item, K2PickCtx(), function (pick) {
    K2Wasm({ op: "apply", pick: pick });
  }, function () { host.innerHTML = ""; });
  if (host.scrollIntoView) host.scrollIntoView({ block: "nearest" });
}

/* ── Save / draft / publish / address ──────────────────────────────────────────────────────── */
function K2Save() {
  K2Msg("Saving…");
  K2Req("/api/kinetic/cards/" + encodeURIComponent(K2S.cardId) + "/content", "PUT", K2S.content).then(function (r) {
    if (r.ok && r.data && r.data.ok) {
      K2S.content = r.data.content || K2S.content;
      K2S.dirty = false;
      K2S.hasDraft = false;
      K2S.problems = [];
      K2PaintProblems();
      K2Msg("Saved. The card is live on its public address.", "ok");
      K2State();
      K2View();
    } else {
      K2S.problems = K2ProblemsOf(r);
      K2PaintProblems();
      K2Msg("Not saved — fix the problems listed above.", "err");
    }
  }).catch(function (e) {
    K2Msg("Not saved: " + ((e && e.message) || e), "err");
  });
}

function K2SaveDraft() {
  K2Msg("Saving the draft…");
  K2Req("/api/kinetic/cards/" + encodeURIComponent(K2S.cardId) + "/draft", "PUT", K2S.content).then(function (r) {
    if (r.ok && r.data && r.data.ok) {
      K2S.hasDraft = true;
      K2S.dirty = false;
      K2S.problems = r.data.problems || [];
      K2PaintProblems();
      K2Msg(K2S.problems.length ? "Draft saved. It still has problems — see above." : "Draft saved. Press Publish when you are ready for it to go live.", K2S.problems.length ? "err" : "ok");
      K2State();
    } else {
      K2S.problems = K2ProblemsOf(r);
      K2PaintProblems();
      K2Msg("Draft not saved — fix the problems listed above.", "err");
    }
  }).catch(function (e) {
    K2Msg("Draft not saved: " + ((e && e.message) || e), "err");
  });
}

function K2Publish() {
  K2Msg("Publishing…");
  K2Req("/api/kinetic/cards/" + encodeURIComponent(K2S.cardId) + "/publish", "POST", K2S.content).then(function (r) {
    if (r.ok && r.data && r.data.ok) {
      if (r.data.published === false) {
        K2Msg("Nothing new to publish.", "muted");
        return;
      }
      K2S.content = r.data.content || K2S.content;
      K2S.dirty = false;
      K2S.hasDraft = false;
      K2S.problems = [];
      K2PaintProblems();
      K2Msg("Published. The card is live on its public address.", "ok");
      K2State();
      K2View();
    } else {
      K2S.problems = K2ProblemsOf(r);
      K2PaintProblems();
      K2Msg("Not published — fix the problems listed above.", "err");
    }
  }).catch(function (e) {
    K2Msg("Not published: " + ((e && e.message) || e), "err");
  });
}

function K2ChangeSlug() {
  var slug = ($("k2-slug") && $("k2-slug").value || "").trim().toLowerCase();
  if (!slug) { K2Msg("Type an address first.", "err"); return; }
  K2Msg("Changing the address…");
  K2Req("/api/kinetic/cards/" + encodeURIComponent(K2S.cardId) + "/slug", "PUT", { slug: slug }).then(function (r) {
    if (r.ok && r.data && r.data.ok) {
      K2S.slug = r.data.slug;
      if (K2S.card) { K2S.card.slug = r.data.slug; K2S.card.url = K2PubUrl(); }
      var p = $("k2-pub");
      if (p) p.href = K2PubUrl();
      $("k2-slug").value = r.data.slug;
      K2S.problems = [];
      K2PaintProblems();
      K2Msg("Address changed to " + K2PubUrl(), "ok");
    } else {
      K2S.problems = K2ProblemsOf(r);
      K2PaintProblems();
      K2Msg("Address not changed — see above.", "err");
    }
  }).catch(function (e) {
    K2Msg("Address not changed: " + ((e && e.message) || e), "err");
  });
}
