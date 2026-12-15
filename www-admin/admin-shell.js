"use strict";
// ── FunnelSwift Admin SPA ──
// Fleet guide-path standard (kanban t_06354530, t_85fcd538): the served admin index carries the
// guide door as BYTES in #console-nav-footer; this shell detaches that node once and re-adopts it
// into the sidebar footer on every render, so a grep of index.html finds a real anchor and exactly
// ONE link is visible after sign-in (and none on the sign-in screen, which has no sidebar).
const GUIDE_FOOTER_NODE = document.getElementById('console-nav-footer');
if (GUIDE_FOOTER_NODE && GUIDE_FOOTER_NODE.parentNode) GUIDE_FOOTER_NODE.parentNode.removeChild(GUIDE_FOOTER_NODE);
const API_BASE = '/api/v1';
let TOKEN = localStorage.getItem('ws_fs_token') || '';
let USER = null; // { user_id, tenant_id, email, name, role, is_admin, api_key, current_plan, planObj }
let STATE = { view: 'dashboard', modal: null, data: {}, toast: null, subView: null };
// Open asks in the operator's plan-request queue (below). Kept at this level because the shell is
// re-rendered on every view switch: the sidebar label has to carry the count from the module, not
// from a DOM node that the next render throws away. `var` so the boot IIFE cannot hit a TDZ.
var PLAN_REQ_OPEN = 0;
// The same for the support-request queue: the count must survive a re-render because the sidebar
// label is rebuilt on every view switch, and the boot IIFE paints it before any view has rendered.
var SUP_LIST = null;
var SUP_OPEN = 0;
// Workspaces (kanban B203): the switcher's list and the active workspace. Fetched once at boot and
// re-fetched after any mutation, because the shell is rebuilt on every render and a cached list
// would keep showing a renamed workspace under its old name (measured in IncentiveSwift).
var WS_LIST = null;
var WS_ERR = '';
// Whether THIS session may rename / delete / change the default. Answered by the server on the
// list read (`can_manage`), because FunnelSwift ownership is "the tenant's oldest active person"
// and signup writes role='user' for the workspace's own creator — a role check would hide the
// controls from a real owner.
var WS_CAN = null;

// ── API ──
async function api(path, opts={}) {
  const headers = { 'Content-Type': 'application/json', ...(opts.headers||{}) };
  if (TOKEN) headers['Authorization'] = 'Bearer ' + TOKEN;
  const res = await fetch(API_BASE + path, { ...opts, headers });
  /* A 401 on the SIGN-IN call is the answer to a mistyped password, not a session that ended:
     bouncing it through clearSession()/`/login` threw the operator off the console to the customer
     sign-in page with the typed email wiped and no message at all (measured live 2026-11-05: one
     POST /auth/login -> 401, form empty, error box hidden). `authRedirect:false` lets that ONE call
     fall through to the branch below, which raises the server's own sentence ("Invalid email or
     password") for the form to print. Every other 401 keeps the redirect. */
  if (res.status === 401 && opts.authRedirect !== false) { clearSession(); window.location.href = '/login'; throw new Error('auth'); }
  if (res.status === 402) { showToast('Upgrade required — this feature needs a paid plan', 'error', false); throw new Error('402'); }
  /* kanban cron-2026-10-30 — the refusal's MACHINE CODE and HTTP status are carried on the error.
     A caller that only sees the human sentence cannot tell "this install has no payment provider"
     (a normal state, already explained on the Plans screen) from a real failure: `_startUpgrade`
     matched /payment_provider/ against the prose, but the prose is "No charge was made — …", so the
     branch never fired and the buyer got a red "Could not start checkout: …". Attaching code/status
     lets a caller branch on the code the server actually sent. */
  if (!res.ok) { const e = await res.json().catch(()=>({error:'Request failed'})); const err = new Error(e.message||(typeof e.error==='string'?e.error:'')||'Error '+res.status); err.status = res.status; err.code = (typeof e.error==='string'?e.error:''); err.body = e; throw err; }
  const text = await res.text();
  return text ? JSON.parse(text) : null;
}

// ── Toast ──
function showToast(msg, type='info', reRender=true) {
  STATE.toast = { msg, type };
  /* kanban t_d10ac776/[post]: a modal's body is NOT part of this shell's markup -- renderApp()
     paints `<div class="modal-body" id="modal-body">${m.content||''}</div>` from the PLACEHOLDER
     the opener stored, while every opener fills that node itself afterwards, in its own
     setTimeout, from its own fetch. So the immediate renderApp() here repainted the shell over an
     open modal and destroyed the injected form: the overlay stayed up and the admin had nothing to
     submit (measured on the failed-create path, admin.funnelswift.net). While a modal is open the
     toast is therefore painted into the node it owns, `#toast`, and the shell is left alone --
     exactly what this slot's own 3500 ms clear timer already does in reverse.
     Outside a modal the repaint is KEPT on purpose: it is the refresh mechanism for 52 of
     showToast's 93 call sites (classify-renders.py: those sites call no renderView themselves), so
     dropping it everywhere would stop those panels reloading. This is arm (a) narrowed to the one
     situation where the repaint is destructive. */
  if (!STATE.modal && reRender) {
    renderApp();
  } else {
    const prev = document.getElementById('toast');
    if (prev) prev.remove();
    const app = document.getElementById('app');
    if (app) {
      const el = document.createElement('div');
      el.className = 'toast toast-' + type;
      el.id = 'toast';
      el.textContent = msg;
      app.appendChild(el);
    }
  }
  /* kanban t_20c72970: clear the slot WITHOUT rebuilding the shell. A modal is not part of the
     shell's markup: every modal fills #modal-body itself, after its own fetch, in its own
     setTimeout (openAffiliateProductModal, openTagModal, openWebhookModal, ...), so the full
     renderApp() that used to run here repainted the shell 3500 ms later and wiped a body a modal
     had already painted -- an operator who opened any modal within 3.5 s of a toast saw an empty
     form with no way to save (measured, admin.funnelswift.net). Candidate (b) -- have renderApp()
     preserve the painted #modal-body -- was rejected by measurement: re-injecting the saved
     innerHTML re-creates the nodes, so every handler a modal bound as a property (the product
     form's submit listener) is gone and the form renders but cannot be submitted. STATE.toast is
     the only state this timer changes, so removing the painted node leaves the DOM exactly as a
     re-render would produce, minus the modal body. Doing no renderApp() here at all also means a
     STALE timer (two toasts in flight, single toast slot) can no longer repaint the shell over an
     open modal. */
  setTimeout(() => {
    STATE.toast = null;
    const t = document.getElementById('toast');
    if (t) t.remove();
  }, 3500);
}

// ── Helpers ──
function x(s) { return String(s === 0 ? '0' : (s || '')).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }
function $(id) { return document.getElementById(id); }
/* kanban t_02f8fd6d: this gate asked for a vocabulary the app never issues. /api/v1/auth/me
   (src/auth/handlers.rs) returns `role` straight from the JWT and `is_admin` (= role === "admin"),
   and `auth.is_admin` is what every /api/v1/admin/* route checks server-side. `role === "super_admin"`
   and `is_super_admin` are therefore never true for a real sign-in (users.role is admin | company_admin
   | user), so the entire SUPER ADMIN nav section was hidden and its screens answered "Access Denied" —
   including the Tag Groups screen whose Edit button this card fixes. Accept the server's own
   vocabulary, the way IncentiveSwift's console already does. */
function isSuperAdmin() { return !!(USER && (USER.role === 'super_admin' || USER.role === 'admin' || USER.is_admin === true)); }
function canManageAffiliates() { return isSuperAdmin(); }
/* The Profile → Role line used to paint a bare "User" for every non-admin — the binary
   isSuperAdmin() word, not the account's real role (kanban: the same defect the sibling consoles
   fixed with roleLabel). Show the stored role, written out; the stored value as-is when it has no
   label (honest, never an invented role), and an em-dash when the server sent nothing. The Plan
   badge beside it carries the REAL plan name from GET /auth/me. */
const ROLE_LABELS = { super_admin:'Super admin', admin:'Admin', account_owner:'Account owner',
  owner:'Owner', company_admin:'Company admin', agency_admin:'Agency admin',
  client_admin:'Client admin', team_member:'Team member', member:'Member', user:'Member',
  viewer:'Viewer' };
function roleLabel(r) { const s = String(r == null ? '' : r).trim(); if (!s) return '—'; return ROLE_LABELS[s.toLowerCase()] || s; }
// Timestamps arrive as naive-UTC strings (the columns are `timestamp without time zone` and the
// Rust models serialise `NaiveDateTime`, so the JSON carries no zone suffix) and the analytics
// buckets arrive as date-only `YYYY-MM-DD`. A bare `new Date(v)` reads a naive value as LOCAL and
// a date-only value as UTC midnight, so the reader's offset shifted both: 4 hours on a timestamp,
// and a whole day on a bucket for every reader west of UTC. `asUtc` pins a naive timestamp to UTC
// (and is a no-op for the tz-suffixed ones, e.g. leads.updated_at / affiliates.rate_updated_at);
// `fmtDayLabel` reads a day bucket as a day and never routes it through Date.
const asUtc = (v) => { const s = String(v == null ? '' : v); return /[zZ]|[+-]\d\d:?\d\d$/.test(s) ? s : s + 'Z'; };
const fmtDayLabel = (v) => { const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(String(v == null ? '' : v)); if (!m) return '-'; return ['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'][+m[2]-1] + ' ' + (+m[3]); };
function formatDate(d) { if(!d) return '-'; return new Date(asUtc(d)).toLocaleDateString('en-US',{month:'short',day:'numeric',year:'numeric'}); }
function formatCurrency(n) { return new Intl.NumberFormat('en-US',{style:'currency',currency:'USD'}).format(n||0); }
// Fleet plan-limit convention (src/features.rs::check_numeric_limit / resolved_limit): -1 = unlimited,
// 0 = NOT included on this plan (the gate refuses it), N>0 = a cap of N, and an unset (null) column is
// unlimited too (resolved_limit answers Ok on None). NEVER render a limit as `v || '∞'`: 0 is falsy,
// so that prints "unlimited" for a feature the gate REFUSES (measured live: Capture Free / Starter
// showed ∞ cards, Kinetic Free / Pro showed ∞ leads).
const fmtPlanLimit = (v) => (v === null || v === undefined || Number(v) < 0) ? '∞' : (Number(v) === 0 ? 'None' : v);
/* A plan's `features` is a map of BOOLEAN gates plus a free-text `description` meta key. The
   catalogue used to print the raw object (`JSON.stringify(p.features).slice(0,50)`), which rendered
   in the operator's main Plans screen as `{"custom_domain":false,"description":"Perfect for` —
   an internal blob, cut mid-word, and the one column an operator actually reads. Render the GATES
   as words instead: how many are on, which ones, with the plan's description as the tooltip.
   The raw JSON editor stays available in the Edit Features dialog for power edits. */
const FEAT_ACRONYMS = {api:'API',sms:'SMS',qr:'QR',seo:'SEO',ocr:'OCR',url:'URL',id:'ID',sso:'SSO',crm:'CRM',ai:'AI',pdf:'PDF'};
function featLabel(k){
  const words = String(k).split('_').filter(Boolean)
    .map(w => FEAT_ACRONYMS[w.toLowerCase()] || (w.charAt(0).toUpperCase() + w.slice(1)));
  return words.join(' ');
}
function featSummary(f){
  f = (f && typeof f === 'object' && !Array.isArray(f)) ? f : {};
  const desc = typeof f.description === 'string' ? f.description : '';
  const gates = Object.keys(f).filter(k => k !== 'description' && k !== 'name' && k !== 'label');
  const on = gates.filter(k => { const v = f[k]; return v === true || (typeof v === 'number' && v !== 0); });
  if (!gates.length) {
    return desc ? `<span class="badge badge-blue" title="${x(desc)}">Described</span> `
                + `<span style="font-size:12px;color:var(--muted)">no feature flags</span>`
                : `<span style="color:var(--muted)">—</span>`;
  }
  if (!on.length) {
    return `<span class="badge badge-yellow" title="${x(desc)}">No features on</span> `
         + `<span style="font-size:12px;color:var(--muted)">of ${gates.length}</span>`;
  }
  const names = on.map(featLabel);
  const shown = names.slice(0, 2).join(', ');
  const more = names.length - Math.min(2, names.length);
  return `<span class="badge badge-green" title="${x(desc)}">${on.length} on</span> `
       + `<span style="font-size:12px;color:var(--muted)" title="${x(names.join(', '))}">`
       + x(shown) + (more > 0 ? ` +${more} more` : '') + `</span>`;
}

/* ── kanban t_02f8fd6d: prefill sources for the Edit modals ──────────────────────────────────
   The rows each list screen last rendered, keyed by id. These lists are `SELECT *`, so the row an
   Edit button came from already carries every field its modal reads — prefilling from it is the
   only source that cannot disagree with what the operator clicked. */
const EDIT_ROWS = { tags: {}, sysTags: {}, groups: {}, affiliateProducts: {}, webhooks: {} };
/* `rows` is that cache (optional); `fallback(id)` is the detail route for an out-of-band id.
   NOTE: GET /api/v1/tag-groups/:id is NOT routed (PUT/DELETE only — src/api_router.rs), which is
   what made the tag-group Edit answer an empty-bodied 405 and open a blank form. Its fallback is
   the LIST route, which IS served. */
async function rowForEdit(id, rows, fallback) {
  if (!id) return {};
  const hit = rows && rows[String(id)];
  if (hit) return hit;
  return (await fallback(String(id))) || {};
}
/* A failed prefill must never leave an editable form half-empty (the pre-fix tag-group Edit
   rendered an empty, `required` Name for a group that HAS one, so a no-touch save was impossible
   and a retyped name silently renamed the group): close the modal and say what failed instead of
   swallowing the rejection. */
function failEdit(e, what) {
  showToast((what || 'Could not load the record') + ': ' + ((e && e.message) || 'unknown error'), 'error');
  STATE.modal = null;
  renderApp();
}
/* Fallback for an out-of-band tag-group id: the LIST route, scoped and served. */
async function loadTagGroupById(id) {
  const list = await api('/tag-groups');
  const arr = Array.isArray(list) ? list : ((list && (list.data || list.groups)) || []);
  const found = arr.filter(g => String(g.id) === String(id))[0];
  if (!found) throw new Error('Tag group not found');
  return found;
}

/* -- kanban t_5289fd7b / t_968c2b09: the tags GROUP column and editor -------------------------
   `tags` stores `group_id` (Option<Uuid>, src/models/tag.rs) and has NO `group_name` column, and
   `UpdateTagRequest` accepts no such field -- so the old cell fell back to a hard-coded badge on
   every row (it read a key neither that table nor GET /api/v1/tags returns) and the old editor's
   free-text group box wrote a key serde silently ignored.
   The VOCABULARY is now the admin read GET /api/v1/admin/tag-groups (kanban t_968c2b09): the
   caller's own groups PLUS the groups its visible tags point at. The fleet's shared taxonomy is
   owned by the SYSTEM tenant, so the tenant-scoped GET /api/v1/tag-groups answers [] here and this
   console could not name a single taxonomy group -- the admin read is derived from `tags.group_id`,
   the very column being rendered, so it can never disagree with the rows it names. It is a READ:
   rename/delete stay tenant-scoped and the Tag Groups screen offers them only for its OWN rows. */
const TAG_GROUPS = { list: [], names: {} };
async function loadTagGroups() {
  let items = [];
  // kanban t_968c2b09 follow-up: the admin read is the OPERATOR's vocabulary. GET
  // /api/v1/admin/tag-groups is gated (`if !auth.is_admin -> Forbidden "Admin access required"`,
  // src/handlers/tag_group_handler.rs), so a tenant session's attempt answered a GUARANTEED 403 --
  // a red error in the console's own network log on every Tags load, for every customer. The
  // fallback below already answers for a tenant (its own groups), so gating the admin attempt on
  // the operator role changes NO data: the tenant path is exactly what today's 403 fell through
  // to. renderTags() -> loadTagGroups() runs only from renderApp(), which renders only once TOKEN
  // and USER are both present, so the role is always known here.
  try { items = await api(isSuperAdmin() ? '/admin/tag-groups' : '/tag-groups'); }
  catch(e) { try { items = await api('/tag-groups'); } catch(e2) { items = []; } }
  if (!Array.isArray(items)) items = items.data || items.groups || [];
  TAG_GROUPS.list = items;
  TAG_GROUPS.names = {};
  items.forEach(g => { TAG_GROUPS.names[String(g.id)] = g.name; });
}
function tagGroupCell(t) {
  if (!t || !t.group_id) return '<span style="color:var(--muted)">—</span>';
  const id = String(t.group_id);
  const name = TAG_GROUPS.names[id];
  if (name) return `<span class="badge badge-blue">${x(name)}</span>`;
  return `<span class="badge badge-blue" title="group id ${x(id)} - not in this console's tag-groups list">${x(id.slice(0,8)+'…')}</span>`;
}
/* kanban t_f94a8a00: a tag's group can now be CLEARED. `update_tag()` binds `req.group_id.or(
   tag.group_id)`, so an absent key AND an explicit null both mean "keep the stored one" -- null cannot
   express a clear, and a bare "" is an axum 422. The clear is therefore an explicit ADDITIVE flag,
   `clear_group: true` (UpdateTagRequest.clear_group): it ungroups the tag and leaves every body shape
   a shipped caller already sends (null = keep) meaning exactly what it means today, so no surface can
   silently wipe a tag's group. The select ALWAYS offers "— No group —"; choosing it sends
   `clear_group` (not a group_id), while an untouched select still sends the stored group (a no-op). */
function tagGroupOptions(current) {
  const cur = current ? String(current) : '';
  let opts = `<option value=""${cur ? '' : ' selected'}>— No group —</option>`;
  let found = false;
  TAG_GROUPS.list.forEach(g => {
    const id = String(g.id);
    if (id === cur) found = true;
    opts += `<option value="${x(id)}"${id === cur ? ' selected' : ''}>${x(g.name)}</option>`;
  });
  if (cur && !found)
    opts += `<option value="${x(cur)}" selected>${x(cur.slice(0,8)+'…')} - not in this console's group list</option>`;
  return opts;
}

/* Fallback for the affiliate-product Edit (kanban t_2b82d8f0): `GET
   /api/v1/affiliate-products/:id` is NOT routed either (PUT/DELETE only — src/api_router.rs), so the
   console's Edit prefilled through an empty-bodied 405 and failEdit closed the modal without a form.
   Same shape as loadTagGroupById: the LIST route is served, so resolve the row from it. */
async function loadAffiliateProductById(id) {
  const list = await api('/affiliate-products');
  const arr = Array.isArray(list) ? list : ((list && (list.data || list.products)) || []);
  const found = arr.filter(p => String(p.id) === String(id))[0];
  if (!found) throw new Error('Affiliate product not found');
  return found;
}

/* Fallback for an out-of-band WEBHOOK id (kanban t_ae907da8). `GET /api/v1/webhooks/:id` is not
   routed either (PUT/DELETE only — src/api_router.rs), so the editor's prefill used to reject with
   an empty-bodied 405 and failEdit closed the modal without a form. The LIST route is served, so
   resolve the row from it — the same shape as loadAffiliateProductById and loadTagGroupById. */
async function loadWebhookById(id) {
  const list = await api('/webhooks');
  const arr = Array.isArray(list) ? list : ((list && (list.data || list.webhooks)) || []);
  const found = arr.filter(w => String(w.id) === String(id))[0];
  if (!found) throw new Error('Webhook not found');
  return found;
}

// ── Login ──
async function doLogin(email, password) {
  const res = await api('/auth/login', { method: 'POST', body: JSON.stringify({ email, password }), authRedirect: false });
  TOKEN = res.token;
  localStorage.setItem('ws_fs_token', TOKEN);
  await loadUser();
  renderApp();
}

async function loadUser() {
  try {
    const me = await api('/auth/me');
    // `/me` serves the tenant's active plan row as `current_plan` (every column, including `price`);
    // it carries no plan id and no slug, so bind the plan from the field the endpoint really returns
    // instead of re-fetching a row that cannot be addressed (kanban t_c284c098).
    USER = { ...me, planObj: me.current_plan || null };
  } catch(e) { clearSession(); }
}

const IMP_ORIGINAL_KEY = 'ws_fs_original_token';

// ONE place that ends a session in this console. A session that leaves without the parked
// impersonation token is how the sign-in screen's banner button put the operator straight back in
// (kanban t_559c9a48), so EVERY path that drops the session — the Logout control, a request
// answered 401, and a failed /auth/me — drops both together.
function clearSession() {
  TOKEN = '';
  USER = null;
  try {
    localStorage.removeItem('ws_fs_token');
    localStorage.removeItem(IMP_ORIGINAL_KEY);
  } catch (e) {}
  const b = document.getElementById('imp-banner');
  if (b) b.remove();
}

// Logging out ends EVERY session this console holds. _impersonate() parks the operator's OWN token
// under `ws_fs_original_token` so their session can be restored, and the sign-in screen renders a
// banner button that does exactly that — so logging out WHILE impersonating used to leave the
// operator signed in one click away: measured in real Chromium on admin.funnelswift.net (kanban
// t_559c9a48), the logout landed on the sign-in screen, the banner was still there, its "Stop
// impersonating" button answered /api/v1/auth/me 200 role=admin, and the operator's live token was
// still in browser storage after signing out. No server call is owed: the impersonation session is
// a stateless JWT, so ending it IS discarding it (see admin_handler::stop_impersonation) — and that
// token is `ws_fs_token`, the active one this console already drops.
function doLogout() {
  clearSession();
  window.location.href = '/login';
}

// ── Render ──
function renderApp() {
  const app = document.getElementById('app');
  if (!TOKEN || !USER) {
    app.innerHTML = renderLogin();
    bindLogin();
    return;
  }
  app.innerHTML = renderShell();
  /* Fleet guide-path standard (kanban t_06354530, t_85fcd538): re-adopt the served
     #console-nav-footer node into the sidebar footer (super-admin only, as before), so the one
     visible link is the SAME bytes the marker guard greps in index.html. The literal fallback keeps
     the link present if an older served index.html is served against this shell. */
  if (isSuperAdmin()) {
    const gf = document.querySelector('.nav-footer');
    if (gf) {
      if (GUIDE_FOOTER_NODE) { GUIDE_FOOTER_NODE.hidden = false; gf.prepend(GUIDE_FOOTER_NODE); }
      else gf.insertAdjacentHTML('afterbegin', '<a class="nav-guide" id="admin-guide-link" href="/admin-guide.html" target="_blank" rel="noopener" title="FunnelSwift Admin Guide - accounts, plans, template gating, system tags and bulk operations">📖 Admin Guide</a>');
    }
  }
  /* cron 2026-11-23 — below 768px the rail shows the glyph only, and two DIFFERENT screens share
     one (🔑 Provider Keys / API Keys, 📊 Dashboard / Card Analytics); a touch screen has no hover
     to ask. Each item gets a tooltip built from the aria-label it already carries, so the tooltip
     and the accessible name can never disagree. Runs after every shell paint because the sidebar
     is re-rendered on each view switch. */
  nameRail();
  bindShell();
  renderView();
}

function renderLogin() {
  return `<div class="flex items-center justify-center min-h-screen bg-gray-50">
    <div class="card w-full max-w-sm" style="padding:40px">
      <div style="text-align:center;margin-bottom:24px">
        <div style="font-size:40px;margin-bottom:8px">🚀</div>
        <h1 style="font-size:20px;font-weight:700">FunnelSwift Admin</h1>
        <p style="font-size:13px;color:var(--muted)">Sign in to manage your account</p>
      </div>
      <div id="login-error" style="background:#fee2e2;color:#991b1b;padding:10px;border-radius:8px;font-size:13px;margin-bottom:12px;display:none"></div>
      <div class="form-group"><label class="form-label">Email</label><input aria-label="Email" class="input" id="login-email" type="email" placeholder="you@yourcompany.com" autocomplete="email"></div>
      <div class="form-group"><label class="form-label">Password</label><input aria-label="Password" class="input" id="login-pass" type="password" placeholder="Enter password" autocomplete="current-password"></div>
      <button class="btn btn-primary" style="width:100%;justify-content:center;padding:10px" id="login-btn">Sign In</button>
      <div style="text-align:center;margin-top:14px;font-size:13px"><a href="https://app.funnelswift.net/login.html?forgot=1" style="color:#6366f1">Forgot password?</a></div>
    </div>
  </div>`;
}

function bindLogin() {
  const btn = document.getElementById('login-btn');
  const email = document.getElementById('login-email');
  const pass = document.getElementById('login-pass');
  const err = document.getElementById('login-error');
  btn.onclick = async () => {
    btn.disabled = true; btn.textContent = 'Signing in...'; err.style.display = 'none';
    try { await doLogin(email.value.trim(), pass.value); }
    catch(e) { err.textContent = e.message; err.style.display = 'block'; btn.disabled = false; btn.textContent = 'Sign In'; }
  };
  /* Enter signs in from EITHER field (2026-11-05): only the password field was wired, so a user who
     typed their email and pressed Enter got nothing at all — measured live: 0 requests. The button is
     disabled for the whole request, so a held key cannot post twice. */
  const submit = () => { if (btn.disabled) return; btn.click(); };
  email.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); submit(); } };
  pass.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); submit(); } };
  if (email) email.focus();
}

// ── SHELL ──
function renderShell() {
  const nav = buildNav();
  const u = USER || {};
  const initials = ((u.name||u.email)||'U')[0].toUpperCase();
  // kanban t_4e4695da — this badge used to print the raw role word ("User"/"Super Admin"),
  // which is the stray label David reported: under the account name belongs the workspace's
  // TIER. `/auth/me` already resolves `plan_name` from the active subscription (falling back
  // to "Free"); "Admin" stays as a second badge only for the platform operator. Mirrors the
  // app-root console fix (t_ff948669) so both FunnelSwift consoles read the same way.
  // kanban t_4e4695da settled the WORD (never the role word); this settles the VALUE. The badge
  // must paint only what the server sent: `/auth/me` resolves `plan_name` from the active
  // subscription, so an absent/blank value means "no plan read", and guessing "Free" there is how
  // a paying workspace gets shown a tier it does not own. Same rule the app-root console follows
  // (t_ff948669): no plan read, no badge. "Admin" stays as a second badge for the operator only.
  const planLabel = String(u.plan_name == null ? '' : u.plan_name).trim();

  return `<div class="flex">
    <div class="sidebar">
      <!-- Phone only (<=768px): the rail hides every label, so this opens the widened rail and names
           itself for assistive tech. Hidden on desktop by .sidebar .rail-toggle{display:none}. -->
      <button type="button" class="rail-toggle" id="fsRailToggle" aria-label="Show the menu labels" aria-expanded="false" title="Menu" onclick="fsRailToggle()">☰</button>
      <div class="logo-area">
        <span class="icon">🚀</span>
        <span class="title">FunnelSwift</span>
      </div>
      ${nav}
      ${wsSwitcherHtml()}
      <div class="nav-footer">
        <a class="nav-guide" id="fsThemeToggle" onclick="fsThemeToggle()" title="${document.documentElement.getAttribute('data-theme')==='dark'?'Switch to day mode':'Switch to night mode'}" style="cursor:pointer">🌙 <span id="fsThemeLabel">${document.documentElement.getAttribute('data-theme')==='dark'?'Day mode':'Night mode'}</span></a>
        <div style="display:flex;gap:12px;padding:8px 0 10px;border-top:1px solid var(--border);margin-top:8px">
          <a href="https://swiftsoftware.net/updates" target="_blank" rel="noopener" style="font-size:12px;color:var(--muted);text-decoration:none">📰 Updates</a>
          <a href="https://swiftsoftware.net/funnelswift-roadmap" target="_blank" rel="noopener" style="font-size:12px;color:var(--muted);text-decoration:none">🗺️ Roadmap</a>
          <a href="https://swiftsoftware.net/funnelswift-feedback" target="_blank" rel="noopener" style="font-size:12px;color:var(--muted);text-decoration:none">💬 Feedback</a>
        </div>
        <div class="nav-user">
          <div class="avatar"${u.avatar_url?` style="background-image:url('${x(u.avatar_url)}');background-size:cover;background-position:center"`:''}>${u.avatar_url?'':initials}</div>
          <div style="flex:1;min-width:0">
            <div style="font-weight:500;font-size:12px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${x(u.email)}">${x(u.name || u.email)}</div>
            ${planLabel ? '<div class="role-badge">' + x(planLabel) + '</div>' : ''}${isSuperAdmin() ? '<div class="role-badge admin">Admin</div>' : ''}
          </div>
          <span class="logout" onclick="window._logout()" title="Sign Out">⏻</span>
        </div>
      </div>
    </div>
    <div class="main">
      <div id="view-container"></div>
    </div>
    ${STATE.toast ? `<div class="toast toast-${STATE.toast.type}" id="toast">${x(STATE.toast.msg)}</div>` : ''}
    ${STATE.modal ? renderModal(STATE.modal) : ''}
  </div>`;
}

window._logout = doLogout;

/* ── PHONE RAIL (cron 2026-11-23) ────────────────────────────────────────────────────────────
   At <=768px the sidebar collapses to a 60px strip and every .nav-text is hidden, so the operator
   gets 45 icons with no names and two glyphs that each stand for two different screens. The rail
   toggle widens it to the full 240px list (labels, section headers, badges) and picking a section
   folds it back so the content underneath is visible again. Desktop (>768px) never renders the
   toggle — .sidebar .rail-toggle{display:none} outside the media query. */
function nameRail() {
  document.querySelectorAll('.sidebar .nav-item[aria-label]').forEach(function (el) {
    if (!el.getAttribute('title')) el.setAttribute('title', el.getAttribute('aria-label'));
  });
}
window.fsRailToggle = function () {
  var sb = document.querySelector('.sidebar');
  if (!sb) return;
  var on = sb.classList.toggle('expanded');
  var btn = document.getElementById('fsRailToggle');
  if (btn) {
    btn.setAttribute('aria-expanded', on ? 'true' : 'false');
    btn.setAttribute('aria-label', on ? 'Hide the menu labels' : 'Show the menu labels');
    btn.innerHTML = on ? '✕' : '☰';
  }
};
/* Picking a section closes the widened rail again (capture phase so it runs before the view swap). */
document.addEventListener('click', function (ev) {
  var sb = document.querySelector('.sidebar.expanded');
  if (!sb) return;
  var item = ev.target && ev.target.closest ? ev.target.closest('.nav-item') : null;
  if (item && sb.contains(item)) {
    sb.classList.remove('expanded');
    var btn = document.getElementById('fsRailToggle');
    if (btn) { btn.setAttribute('aria-expanded', 'false'); btn.innerHTML = '☰'; }
  }
}, true);

// ── NAVIGATION ──
function buildNav() {
  // Role-aware navigation structure
  const sections = [];

  // My Account (both roles)
  sections.push(`<button type="button" class="nav-item" data-view="myAccount" aria-label="My Account"><span class="icon">👤</span><span class="nav-text">My Account</span></button>`);
  sections.push(`<div class="sidebar-section-label">MAIN</div>`);

  // Main nav (both roles)
  const mainItems = [
    { id: 'dashboard', icon: '📊', label: 'Dashboard' },
    // The Team screen (2026-11-08). `POST /api/v1/team/invite` shipped 2026-10-31 and
    // `GET /api/v1/team/members` carries the seat allowance with the list, but the console had NO
    // caller for the invite door and used the list only to fill the lead owner picker — so a
    // workspace could not see its own people or add one, and the plan's `max_team_members`
    // allowance bounded nothing a customer could reach. David's rule: a backend route with no UI
    // is a defect.
    { id: 'team', icon: '👥', label: 'Team' },
    // Workspaces (kanban B203): the same defect the Team screen closed — /api/v1/workspaces
    // served add / rename / default / delete / switch with no screen calling any of it.
    { id: 'workspaces', icon: '🏢', label: 'Workspaces' },
    { id: 'portfolio', icon: '🏢', label: 'Portfolio Companies' },
    { id: 'plans', icon: '💳', label: 'Plans' },
    // Its own tab, as the admin guide says: the owner sees it in any role.
    { id: 'doNotMail', icon: '🚫', label: 'Do not mail' },
    { id: 'leads', icon: '👥', label: 'Leads' },
    { id: 'tags', icon: '🏷️', label: 'Tags' },
  ];
  mainItems.forEach(n => {
    sections.push(`<button type="button" class="nav-item ${STATE.view===n.id?'active':''}" data-view="${n.id}" aria-label="${n.label}"><span class="icon">${n.icon}</span><span class="nav-text">${n.label}</span></button>`);
  });

  // Library (fleet standard 6129/6149): one section, two tabs — Legal + Playbooks. Both wired to
  // the EXISTING stores (legal_documents + the playbooks system); no second store is built.
  sections.push(`<div class="sidebar-section-label">LIBRARY</div>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='library'?'active':''}" data-view="library" aria-label="Library"><span class="icon">📚</span><span class="nav-text">Library</span></button>`);

  // Affiliate Section
  sections.push(`<div class="sidebar-section-label">AFFILIATE</div>`);
  if (isSuperAdmin()) {
    sections.push(`<button type="button" class="nav-item ${STATE.view==='affiliates'?'active':''}" data-view="affiliates" aria-label="Affiliates"><span class="icon">🤝</span><span class="nav-text">Affiliates</span></button>`);
    // The programme's LEADS: GET /api/v1/admin/affiliate-leads had no screen (David's rule: a
    // backend route with no UI is a defect). Admin-only, because the route is.
    sections.push(`<button type="button" class="nav-item ${STATE.view==='affiliateLeads'?'active':''}" data-view="affiliateLeads" aria-label="Affiliate Leads"><span class="icon">📇</span><span class="nav-text">Affiliate Leads</span></button>`);
  }
  sections.push(`<button type="button" class="nav-item ${STATE.view==='affiliateProducts'?'active':''}" data-view="affiliateProducts" aria-label="Affiliate Products"><span class="icon">📦</span><span class="nav-text">Affiliate Products</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='affiliatePayouts'?'active':''}" data-view="affiliatePayouts" aria-label="${isSuperAdmin()?'Affiliate Payouts':'My Payouts'}"><span class="icon">💰</span><span class="nav-text">${isSuperAdmin()?'Affiliate Payouts':'My Payouts'}</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='commissionGroups'?'active':''}" data-view="commissionGroups" aria-label="Commission Groups"><span class="icon">🧩</span><span class="nav-text">Commission Groups</span></button>`);
  if (isSuperAdmin()) sections.push(`<button type="button" class="nav-item ${STATE.view==='rateBands'?'active':''}" data-view="rateBands" aria-label="Rate Bands"><span class="icon">📈</span><span class="nav-text">Rate Bands</span></button>`);
  // The operator's four money reports (kanban t_84ee1817): by affiliate / organic / product /
  // business, reconciled to the ledger. Admin-only — an affiliate's performance never leaks.
  sections.push(`<button type="button" class="nav-item ${STATE.view==='affiliateReports'?'active':''}" data-view="affiliateReports" aria-label="Affiliate Reports"><span class="icon">📊</span><span class="nav-text">Affiliate Reports</span></button>`);

  // Tools
  sections.push(`<div class="sidebar-section-label">TOOLS</div>`);
  // Email Templates is an OPERATOR screen: it reads /api/v1/admin/email-templates and
  // /api/v1/admin/email-config, both of which answer 403 to anything but the platform admin, so a
  // non-admin was offered a screen that could never load. Same rule the ADASwift console adopted
  // (7437e34): an admin-only screen is not shown to a non-admin.
  if (isSuperAdmin()) sections.push(`<button type="button" class="nav-item ${STATE.view==='emailTemplates'?'active':''}" data-view="emailTemplates" aria-label="Email Templates"><span class="icon">✉️</span><span class="nav-text">Email Templates</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='campaigns'?'active':''}" data-view="campaigns" aria-label="Campaigns"><span class="icon">📢</span><span class="nav-text">Campaigns</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='cardAnalytics'?'active':''}" data-view="cardAnalytics" aria-label="Card Analytics"><span class="icon">📊</span><span class="nav-text">Card Analytics</span></button>`);
  /* kanban: `renderCardLocations` has been in the view router since the frontend baseline and had
     NO entry point anywhere in this console (the only other mentions are the map and the bind
     switch) — an implemented screen nobody could open, the same "surface with no way in" defect the
     Portfolio and Commission-Group cards fixed. Views-by-country is the report the screen renders
     from GET /analytics/overview, so it belongs beside Card Analytics. */
  sections.push(`<button type="button" class="nav-item ${STATE.view==='cardLocations'?'active':''}" data-view="cardLocations" aria-label="Locations"><span class="icon">🌍</span><span class="nav-text">Locations</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='webhooks'?'active':''}" data-view="webhooks" aria-label="Webhooks"><span class="icon">🔗</span><span class="nav-text">Webhooks</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='integrations'?'active':''}" data-view="integrations" aria-label="Integrations"><span class="icon">🔌</span><span class="nav-text">Integrations</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='providerKeys'?'active':''}" data-view="providerKeys" aria-label="Provider Keys"><span class="icon">🔑</span><span class="nav-text">Provider Keys</span></button>`);
  /* kanban t_e033b249 — the account's OWN API key. GET|POST /api/v1/api-keys and its
     reveal / regenerate / delete twins were served with NO caller in this console, and every
     workspace auto-mints a key at signup, so the plaintext could only be recovered with a psql
     session. Sits beside Provider Keys (the third-party credentials) but is a different thing:
     this is the credential for THIS workspace's own API and MCP server. */
  sections.push(`<button type="button" class="nav-item ${STATE.view==='apiKeys'?'active':''}" data-view="apiKeys" aria-label="API Keys"><span class="icon">🔑</span><span class="nav-text">API Keys</span></button>`);
  /* FunnelSwift's OWN MCP door at app.funnelswift.net/mcp accepts this workspace's own API key and
     answers eleven reads and twelve writes (kanban t_aeefb4fb 2026-11-24, t_03af3510 2026-11-25).
     Placed as the LAST item of the
     user's own menu and labelled exactly `MCP`, per docs/fleet-mcp-nav-convention.md (revised
     2026-11-21): one entry, same label and position in every app. It was shipped beside API Keys as
     "AI Tools (MCP)", which broke that rule and disagreed with this app's own tenant console. */
  // Email Branding (kanban t_c06a32eb follow-up): the per-tenant email-branding backend shipped
  // with NO screen anywhere in this console. David's rule: "A backend route with no UI is a DEFECT".
  sections.push(`<button type="button" class="nav-item ${STATE.view==='emailBranding'?'active':''}" data-view="emailBranding" aria-label="Email Branding"><span class="icon">🎨</span><span class="nav-text">Email Branding</span></button>`);
  sections.push(`<button type="button" class="nav-item ${STATE.view==='leadCapture'?'active':''}" data-view="leadCapture" aria-label="Lead Capture"><span class="icon">🧲</span><span class="nav-text">Lead Capture</span></button>`);

  // Super Admin (divider + admin-only)
  if (isSuperAdmin()) {
    sections.push(`<div class="nav-divider"></div>`);
    sections.push(`<div class="sidebar-section-label">SUPER ADMIN</div>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='superAdmin'?'active':''}" data-view="superAdmin" aria-label="Super Admin"><span class="icon">⚙️</span><span class="nav-text">Super Admin</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='systemTags'?'active':''}" data-view="systemTags" aria-label="System Tags" style="padding-left:28px"><span class="icon">🔖</span><span class="nav-text">System Tags</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='tagGroups'?'active':''}" data-view="tagGroups" aria-label="Tag Groups" style="padding-left:28px"><span class="icon">📁</span><span class="nav-text">Tag Groups</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='mobileInterest'?'active':''}" data-view="mobileInterest" aria-label="Mobile App Interest" style="padding-left:28px"><span class="icon">📱</span><span class="nav-text">Mobile App Interest</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='siteSettings'?'active':''}" data-view="siteSettings" aria-label="Site Settings"><span class="icon">🌐</span><span class="nav-text">Site Settings</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='tagRules'?'active':''}" data-view="tagRules" aria-label="Tag Rules"><span class="icon">⚙️</span><span class="nav-text">Tag Rules</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='checkoutSessions'?'active':''}" data-view="checkoutSessions" aria-label="Checkout Sessions"><span class="icon">🧾</span><span class="nav-text">Checkout Sessions</span></button>`);
    // kanban cron-1019: a workspace that ASKS to be moved onto a paid plan writes a `plan_requests`
    // row (the customer's Upgrade screen does this when no payment provider is configured). The
    // operator's queue route existed with NO screen here — the ask was readable only by calling the
    // API. This is that screen, and the count rides in the label so an ask is visible without
    // opening it.
    sections.push(`<button type="button" class="nav-item ${STATE.view==='planRequests'?'active':''}" data-view="planRequests" aria-label="Plan Requests${PLAN_REQ_OPEN ? ' (' + PLAN_REQ_OPEN + ')' : ''}"><span class="icon">🙋</span><span class="nav-text">Plan Requests${PLAN_REQ_OPEN ? ' (' + PLAN_REQ_OPEN + ')' : ''}</span></button>`);
    // 2026-11-23: the invoice book (GET|POST /api/v1/admin/invoices). With card payments off, a raised
    // invoice is the record of what a customer owes; before this screen the only book was an inbox.
    sections.push(`<button type="button" class="nav-item ${STATE.view==='invoices'?'active':''}" data-view="invoices" aria-label="Invoices"><span class="icon">🧾</span><span class="nav-text">Invoices</span></button>`);
    // cron 2026-11-06: the operator's queue for GET /api/v1/admin/support-requests. The tenant
    // console can now FILE a help request, and a row nobody can answer is a customer waiting on a
    // state no screen could move (the same defect the plan-request queue was built for).
    // The COUNT rides in the label for the same reason it does on Plan Requests: an ask that
    // arrives while the console is open must not wait for the operator to think of opening a tab.
    sections.push(`<button type="button" class="nav-item ${STATE.view==='supportRequests'?'active':''}" data-view="supportRequests" aria-label="Support Requests${SUP_OPEN ? ' (' + SUP_OPEN + ')' : ''}"><span class="icon">🛟</span><span class="nav-text">Support Requests${SUP_OPEN ? ' (' + SUP_OPEN + ')' : ''}</span></button>`);
    // Submit Feedback queue (kanban B209, t_2b4e36f9): the platform-only reader of GET /api/v1/feedback.
    // Admin-only, because the route answers 403 to anything but the platform operator.
    sections.push(`<button type="button" class="nav-item ${STATE.view==='feedback'?'active':''}" data-view="feedback" aria-label="Feedback"><span class="icon">💬</span><span class="nav-text">Feedback</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='tenants'?'active':''}" data-view="tenants" aria-label="Accounts"><span class="icon">🏢</span><span class="nav-text">Accounts</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='settings'?'active':''}" data-view="settings" aria-label="System Settings"><span class="icon">⚡</span><span class="nav-text">System Settings</span></button>`);
    sections.push(`<button type="button" class="nav-item ${STATE.view==='planAdmin'?'active':''}" data-view="planAdmin" aria-label="Plans &amp; Features"><span class="icon">🎚️</span><span class="nav-text">Plans &amp; Features</span></button>`);
  }

  // The MCP entry is the LAST item of the user's own menu (convention revised 2026-11-21), so it sits
  // after every user item and after the platform-only group, identical for a customer and an operator.
  sections.push(`<button type="button" class="nav-item ${STATE.view==='mcp'?'active':''}" data-view="mcp" aria-label="MCP"><span class="icon">🤖</span><span class="nav-text">MCP</span></button>`);

  return `<div class="flex-1">${sections.join('')}</div>`;
}

// ── WORKSPACES ─────────────────────────────────────────────────────────────────────────────────
// The session token carries `wsid` (create_jwt), so the ACTIVE workspace is read from the token
// rather than guessed from the default.
function wsCurId() {
  try {
    const part = String(TOKEN || '').split('.')[1];
    if (!part) return '';
    const claims = JSON.parse(atob(part.replace(/-/g, '+').replace(/_/g, '/')));
    return claims && claims.wsid ? String(claims.wsid) : '';
  } catch (e) { return ''; }
}
function wsCanManage() {
  const u = USER || {};
  if (u.is_admin) return true;
  return ['admin', 'super_admin', 'company_admin'].indexOf(String(u.role || '')) >= 0;
}
async function wsLoadList() {
  try {
    const d = await api('/workspaces');
    WS_LIST = Array.isArray(d && d.workspaces) ? d.workspaces : [];
    WS_CAN = (d && typeof d.can_manage === 'boolean') ? d.can_manage : null;
    WS_ERR = '';
  } catch (e) { WS_ERR = e.message || String(e); }
  try { renderApp(); } catch (e) {}
}
// The two-level switcher: the account is the session, the workspace is what every screen shows.
function wsSwitcherHtml() {
  if (!WS_LIST || !WS_LIST.length) return '';
  const cur = wsCurId() || ((WS_LIST.find(w => w.is_default) || {}).id || '');
  const active = WS_LIST.find(w => String(w.id) === String(cur)) || WS_LIST[0] || null;
  return `<div style="padding:0 12px 10px" data-workspace-switcher="1">
    <label for="ws-switcher-select" style="font-size:11px;text-transform:uppercase;letter-spacing:.4px;color:var(--muted)">Workspace</label>
    <select id="ws-switcher-select" class="input" style="margin-top:4px;padding:6px 8px;font-size:13px" title="Switch the console to another workspace">
      ${WS_LIST.map(w => `<option value="${x(w.id)}"${active && String(w.id) === String(active.id) ? ' selected' : ''}>${x(w.name)}${w.is_default ? ' (default)' : ''}</option>`).join('')}
    </select>
    <button type="button" class="btn btn-secondary btn-sm" style="margin-top:6px;width:100%;justify-content:center" data-ws-manage="1" onclick="window._wsOpenManage()">Manage workspaces</button>
  </div>`;
}

window._wsOpenManage = function () { STATE.view = 'workspaces'; STATE.subView = null; renderApp(); };
window._wsSwitch = async function (id) {
  try {
    const d = await api('/workspaces/' + encodeURIComponent(id) + '/switch', { method: 'POST' });
    if (d && d.token) { TOKEN = d.token; localStorage.setItem('ws_fs_token', d.token); }
    await loadUser();
    await wsLoadList();
    showToast('Switched workspace', 'success');
    renderApp();
  } catch (e) { showToast('Could not switch workspace: ' + e.message, 'error'); }
};
window._wsAdd = async function () {
  const el = document.getElementById('ws-new-name');
  const name = el ? String(el.value || '').trim() : '';
  if (!name) { showToast('Give the workspace a name', 'error'); return; }
  try {
    await api('/workspaces', { method: 'POST', body: JSON.stringify({ name }) });
    showToast('Workspace added', 'success');
    await wsLoadList();
  } catch (e) { showToast(e.message, 'error'); }
};
window._wsEdit = function (id) {
  const w = (WS_LIST || []).find(x => String(x.id) === String(id));
  const name = w ? w.name : '';
  const cell = document.querySelector('[data-ws-name="' + id + '"]');
  if (!cell) return;
  cell.innerHTML = '<input class="input" style="max-width:240px" id="ws-rename-input" value="' + x(name).replace(/"/g, '&quot;') + '">'
    + '<button type="button" class="btn btn-primary btn-sm" style="margin-left:6px" onclick="window._wsRenameSave(\'' + id + '\')">Save</button>'
    + '<button type="button" class="btn btn-secondary btn-sm" style="margin-left:4px" onclick="renderApp()">Cancel</button>';
  const inp = document.getElementById('ws-rename-input');
  if (inp) { inp.focus(); inp.onkeydown = (e) => { if (e.key === 'Enter') window._wsRenameSave(id); }; }
};
window._wsRenameSave = async function (id) {
  const inp = document.getElementById('ws-rename-input');
  const name = inp ? String(inp.value || '').trim() : '';
  if (!name) { showToast('Give the workspace a name', 'error'); return; }
  try {
    await api('/workspaces/' + encodeURIComponent(id), { method: 'PATCH', body: JSON.stringify({ name }) });
    showToast('Workspace renamed', 'success');
    await wsLoadList();
  } catch (e) { showToast(e.message, 'error'); }
};
window._wsDefault = async function (id) {
  try {
    await api('/workspaces/' + encodeURIComponent(id) + '/default', { method: 'POST' });
    showToast('Default workspace changed', 'success');
    await wsLoadList();
  } catch (e) { showToast(e.message, 'error'); }
};
window._wsDelete = async function (id) {
  const w = (WS_LIST || []).find(x => String(x.id) === String(id));
  const name = w ? w.name : 'this workspace';
  if (!confirm('Delete the workspace "' + name + '"? This cannot be undone.')) return;
  try {
    await api('/workspaces/' + encodeURIComponent(id), { method: 'DELETE' });
    showToast('Workspace deleted', 'success');
    await wsLoadList();
  } catch (e) { showToast(e.message, 'error'); }
};

async function renderWorkspaces() {
  let list = WS_LIST;
  if (!list) { try { const d = await api('/workspaces'); list = WS_LIST = Array.isArray(d && d.workspaces) ? d.workspaces : []; WS_CAN = (d && typeof d.can_manage === 'boolean') ? d.can_manage : null; } catch (e) { list = []; WS_ERR = e.message || String(e); } }
  const cur = wsCurId();
  // The server's own answer wins; the role list is only a fallback for an older read.
  const can = WS_CAN === true ? true : (WS_CAN === false ? false : wsCanManage());
  /* kanban (2026-11-24): the add-card note promised a plan ceiling that no FunnelSwift plan
     carries (measured: `plans.features` has no `max_workspaces` on any plan), so it told the
     operator to expect an upgrade prompt that could never appear. Read the ceiling from the
     signed-in workspace's own plan row — the field src/workspaces/handlers.rs enforces — and
     state the truth either way. */
  const _wsf = (USER && USER.planObj && USER.planObj.features) || null;
  const _wsRaw = _wsf ? _wsf.max_workspaces : null;
  const _wsNum = Number(_wsRaw);
  const wsCapNote = (_wsf && _wsRaw !== null && _wsRaw !== undefined && _wsRaw !== '' && isFinite(_wsNum) && _wsNum > 0)
    ? 'Your plan allows up to ' + _wsNum + ' workspace' + (_wsNum === 1 ? '' : 's') + ' — adding past it is refused with the reason.'
    : 'Your plan does not limit how many workspaces this account can run.';
  const rows = list.map(w => `<tr data-workspace-row="${x(w.id)}">
      <td data-ws-name="${x(w.id)}"><strong>${x(w.name)}</strong></td>
      <td>${w.is_default ? '<span class="badge" style="background:#dbeafe;color:#1e40af">Default</span>' : '<span style="color:var(--muted)">—</span>'}</td>
      <td>${String(w.id) === String(cur) ? '<span class="badge" style="background:#d1fae5;color:#065f46">Active</span>' : '<span style="color:var(--muted)">—</span>'}</td>
      <td style="text-align:right;white-space:nowrap">
        ${String(w.id) !== String(cur) ? `<button type="button" class="btn btn-secondary btn-sm" onclick="window._wsSwitch('${x(w.id)}')">Switch to</button>` : ''}
        ${can ? `<button type="button" class="btn btn-secondary btn-sm" style="margin-left:6px" onclick="window._wsEdit('${x(w.id)}')">Rename</button>` : ''}
        ${can && !w.is_default ? `<button type="button" class="btn btn-secondary btn-sm" style="margin-left:6px" onclick="window._wsDefault('${x(w.id)}')">Make default</button>` : ''}
        ${can && list.length > 1 ? `<button type="button" class="btn btn-danger btn-sm" style="margin-left:6px" onclick="window._wsDelete('${x(w.id)}')">Delete</button>` : ''}
      </td>
    </tr>`).join('');
  return `<div>
    <div class="page-head" style="display:flex;align-items:center;justify-content:space-between;margin-bottom:14px">
      <div>
        <h1 class="page-title" style="font-size:20px;font-weight:700">Workspaces</h1>
        <p style="font-size:13px;color:var(--muted)">Each workspace keeps its own funnels, leads, tags and cards. Switch between them from the sidebar.</p>
      </div>
    </div>
    ${WS_ERR ? `<div data-ws-error="1" style="margin-bottom:12px;padding:10px 14px;border:1px solid #fecaca;background:#fef2f2;color:#991b1b;border-radius:10px;font-size:13px">${x(WS_ERR)}</div>` : ''}
    <div class="card">
      <h3 style="font-size:15px;font-weight:600;margin-bottom:10px">Your workspaces</h3>
      <table class="table" style="width:100%" data-workspaces-table="1">
        <thead><tr><th>Name</th><th>Default</th><th>Active</th><th style="text-align:right">Actions</th></tr></thead>
        <tbody>${rows || '<tr><td colspan="4" style="text-align:center;color:var(--muted);padding:18px">No workspaces yet.</td></tr>'}</tbody>
      </table>
      <p style="font-size:12px;color:var(--muted);margin-top:10px">An account always keeps at least one workspace, and the workspace you are signed into cannot be deleted — switch away first. Portfolio businesses always keep their workspaces.</p>
    </div>
    <div class="card">
      <h3 style="font-size:15px;font-weight:600;margin-bottom:10px">Add a workspace</h3>
      <div style="display:flex;gap:8px;align-items:flex-end;flex-wrap:wrap">
        <div style="flex:1;min-width:240px">
          <label class="form-label" for="ws-new-name">Name</label>
          <input id="ws-new-name" class="input" placeholder="e.g. Second store">
        </div>
        <button type="button" class="btn btn-primary" onclick="window._wsAdd()">Add workspace</button>
      </div>
      <p style="font-size:12px;color:var(--muted);margin-top:8px">${wsCapNote}</p>
    </div>
  </div>`;
}

function bindShell() {
  const wsSel = document.getElementById('ws-switcher-select');
  if (wsSel) wsSel.onchange = () => { const v = wsSel.value; if (v && v !== wsCurId()) window._wsSwitch(v); };
  document.querySelectorAll('.nav-item[data-view]').forEach(el => {
    el.onclick = () => {
      STATE.view = el.dataset.view;
      STATE.subView = null;
      renderApp();
    };
  });
}

function bindView(view) {
  switch(view) {
    case 'dashboard': bindDashboard(); break;
    case 'team': bindTeam(); break;
    case 'myAccount': bindMyAccount(); break;
    case 'portfolio': bindPortfolio(); break;
    case 'plans': bindPlans(); break;
    case 'planAdmin': bindPlanAdmin(); break;
    case 'leads': bindLeads(); break;
    case 'tags': bindTags(); break;
    case 'library': bindLibrary(); break;
    case 'affiliates': bindAffiliates(); break;
    case 'affiliateProducts': bindAffiliateProducts(); break;
    case 'affiliatePayouts': bindAffiliatePayouts(); break;
    case 'affiliateLeads': bindAffiliateLeads(); break;
    case 'commissionGroups': bindCommissionGroups(); break;
    case 'rateBands': bindRateBands(); break;
    case 'affiliateReports': bindAffiliateReports(); break;
    case 'emailTemplates': bindEmailTemplates(); break;
    case 'campaigns': bindCampaigns(); break;
    case 'webhooks': bindWebhooks(); break;
    case 'integrations': bindIntegrations(); break;
    case 'providerKeys': bindProviderKeys(); break;
    case 'apiKeys': bindApiKeys(); break;
    case 'mcp': bindMcp(); break;
    case 'superAdmin': bindSuperAdmin(); break;
    case 'systemTags': bindSystemTags(); break;
    case 'tagGroups': bindTagGroups(); break;
    case 'tenants': bindTenants(); break;
    case 'settings': bindSettings(); break;
    case 'emailBranding': bindEmailBranding(); break;
    case 'doNotMail': bindDoNotMail(); break;
    case 'leadCapture': bindLeadCapture(); break;
    case 'siteSettings': bindSiteSettings(); break;
    case 'tagRules': bindTagRules(); break;
    case 'checkoutSessions': break;
    case 'planRequests': bindPlanRequests(); break;
    case 'invoices': bindInvoices(); break;
    case 'supportRequests': bindSupportRequests(); break;
    case 'feedback': break;
    case 'cardAnalytics': bindCardAnalytics(); break;
    case 'cardUtmBuilder': bindCardUtmBuilder(); break;
    case 'cardLocations': bindCardLocations(); break;
  }
}

// ── DASHBOARD ──
async function renderDashboard() {
  let stats = null;
  try { stats = await api('/dashboard/stats'); } catch(e) { stats = null; }
  let recent = null;
  try { recent = await api('/dashboard/activity?limit=10'); } catch(e) { recent = null; }

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">Dashboard</h1>
    <div id="payCard"></div>
    <div id="preqCard"></div>
    <div id="supCard"></div>
    <div id="crmCard"></div>
    <div class="stats-grid">
      <div class="stat-card"><div class="stat-value">${stats?.total_leads||0}</div><div class="stat-label">Total Leads</div></div>
      <div class="stat-card"><div class="stat-value">${stats?.total_cards||0}</div><div class="stat-label">Cards Created</div></div>
      <div class="stat-card"><div class="stat-value">${stats?.total_affiliates||0}</div><div class="stat-label">Affiliates</div></div>
      <div class="stat-card"><div class="stat-value">${stats?.tags_own ?? stats?.total_tags ?? 0}</div><div class="stat-label">Tags</div></div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">📋 Recent Activity</span></div>
      <div class="table-wrap">
        <table class="table">
          <thead><tr><th>Action</th><th>Details</th><th>Date</th></tr></thead>
          <tbody>${recent&&recent.length?recent.slice(0,10).map(r=>`<tr><td>${x(r.action||r.type||'Activity')}</td><td>${x(activityDetail(r))}</td><td>${formatDate(r.created_at)}</td></tr>`).join(''):'<tr><td colspan="3" class="empty">No recent activity</td></tr>'}</tbody>
        </table>
      </div>
    </div>
  </div>`;
}
// The waiting-requests card is painted from the list refreshPlanRequestBadge() already caches, so a
// dashboard paint never adds a second call to the same route.
// ── RECENT ACTIVITY: the DETAILS cell ───────────────────────────────────────────────────────────
// GET /api/v1/dashboard/activity returns `ActivityLog` rows: action, entity_type, entity_id,
// metadata, created_at. It has NEVER returned `details` or `description`, and this cell read exactly
// those two names, so every row on the operator's dashboard showed a bare '-' whatever had happened
// (measured 2026-10-22: five stage_change rows carrying {"new_stage":"Contacted"} rendered '-').
// Render the fields that exist: the entity plus the metadata's own pairs, which is the sentence the
// row was always meant to show. A row with no metadata still names its entity and short id, and only
// a row with nothing at all falls back to '-'.
function activityDetail(r){
  if(!r) return '-';
  const ent=String(r.entity_type||'').trim();
  const entLabel=ent?ent.charAt(0).toUpperCase()+ent.slice(1):'';
  const parts=[];
  const meta=r.metadata;
  if(meta&&typeof meta==='object'){
    Object.keys(meta).forEach(function(k){
      const v=meta[k];
      if(v===null||v===undefined||v==='') return;
      const val=(typeof v==='object')?JSON.stringify(v):String(v);
      parts.push(k.replace(/_/g,' ')+': '+val);
    });
  }else if(typeof meta==='string'&&meta.trim()){
    parts.push(meta.trim());
  }
  if(parts.length) return (entLabel?entLabel+' - ':'')+parts.join(', ');
  const id=String(r.entity_id||'').trim();
  if(entLabel) return entLabel+(id?' '+id.slice(0,8):'');
  return '-';
}
function bindDashboard() { paintPlanRequests(); paintSupportRequests(); refreshPaymentHealth(); paintCrmSync(); }
window._setState = function (patch) {
  for (const k of Object.keys(patch || {})) {
    if (k === 'data') Object.assign(STATE.data, patch.data);
    else STATE[k] = patch[k];
  }
  renderApp();
};
window._navTo = function(view) { STATE.view = view; renderApp(); };
window._toast = showToast;
// ── Impersonation: the way in, and the way back out ──
// POST /api/v1/admin/impersonate swaps this console into a tenant's session; POST
// /api/v1/admin/stop-impersonation ends it server-side. The way IN shipped without the way OUT:
// no control called stop-impersonation, nothing on screen said whose session this was, and the
// operator's OWN token was overwritten with no copy kept — so an operator who impersonated from
// this console was stranded in the tenant's account. Both halves live here now: the original
// token is kept, a banner names the account, and Stop restores the operator's own session.

function showImpBanner(name) {
  let b = document.getElementById('imp-banner');
  if (!b) { b = document.createElement('div'); b.id = 'imp-banner'; document.body.appendChild(b); }
  b.setAttribute('style', 'position:fixed;top:0;left:0;right:0;z-index:99999;background:#e11d48;' +
    'color:#fff;padding:8px 24px;font-size:13px;font-weight:600;display:flex;justify-content:center;' +
    'align-items:center;gap:12px;box-shadow:0 2px 8px rgba(0,0,0,.25)');
  b.innerHTML = '<span>\u26A0\uFE0F Viewing as <span id="imp-name"></span> — you are impersonating this account</span>' +
    '<button id="imp-stop" style="background:#fff;color:#e11d48;border:none;border-radius:4px;' +
    'padding:4px 12px;font-size:12px;font-weight:600;cursor:pointer">Stop impersonating</button>';
  document.getElementById('imp-name').textContent = name || 'this account';
  document.getElementById('imp-stop').onclick = stopImpersonation;
}

async function stopImpersonation() {
  // Tell the server first, so the session it minted is actually ended rather than merely dropped
  // by the browser. A failure here must not strand the operator in the tenant either.
  try { await api('/admin/stop-impersonation', { method: 'POST' }); } catch (e) { /* fall through */ }
  const orig = localStorage.getItem(IMP_ORIGINAL_KEY);
  localStorage.removeItem(IMP_ORIGINAL_KEY);
  if (orig) { TOKEN = orig; localStorage.setItem('ws_fs_token', orig); }
  window.location.reload();
}

function renderModal(m) {
  return `<div class="modal-overlay" onclick="window._closeModal(event)">
    <div class="modal ${m.wide ? 'modal-lg' : ''}" onclick="event.stopPropagation()">
      <div class="modal-header">
        <span class="modal-title">${x(m.title)}</span>
        <button class="modal-close" aria-label="Close dialog" onclick="window._closeModal()">✕</button>
      </div>
      <div class="modal-body" id="modal-body">${typeof m.content === 'function' ? m.content() : (m.content||'')}</div>
    </div>
  </div>`;
}
window._closeModal = function(e) {
  if (e && e.target !== e.currentTarget) return;
  STATE.modal = null;
  STATE.modalData = null;
  renderApp();
};

// ── PLANS ──
// ── UPGRADE (2026-10-19) ────────────────────────────────────────────────────────────────────────
// The Plans screen shipped a "Compare Plans & Upgrade" button whose only action was
// `_navTo('plans')` — the view it was already on. A free-plan customer had NO way to start an
// upgrade from this console: the click did nothing and no request was made. Every paid, non-current
// plan now carries an Upgrade button that POSTs /api/v1/checkout/create (the same route the tenant
// app's Upgrade tab uses), follows the provider's URL on success, and — when the install has no
// payment provider configured yet — says so plainly instead of failing silently.
function planIsCurrent(p) {
  const cp = (USER && (USER.current_plan || USER.planObj)) || null;
  if (!cp) return false;
  if (cp.slug) return String(cp.slug) === String(p.slug);
  if (cp.name) return String(cp.name) === String(p.name);
  return false;
}

// ═══════════════════════════════════════════════════════════════════════════════
// WIRED SURFACES — kanban t_4cc3f695 (dead-endpoint triage)
// Every endpoint below was served by the backend with no caller in any shipped
// shell. Each one is now reachable from this console: four first-class sidebar
// views, plus a panel appended to the view that owns the feature. Panels mount
// after the owning view renders and swallow their own errors, so a failing
// endpoint can never blank a working view.
// ═══════════════════════════════════════════════════════════════════════════════

function wiredPanel(view, title, subtitle) {
  const c = document.getElementById('view-container');
  if (!c) return null;
  const host = document.createElement('div');
  host.innerHTML = '<div class="card"><div class="card-header"><div><div class="card-title">' + x(title) +
    '</div><div class="card-subtitle">' + x(subtitle) + '</div></div></div><div class="wbody"></div></div>';
  c.appendChild(host);
  return host.querySelector('.wbody');
}

function wiredErr(body, e) {
  body.innerHTML = '<div class="empty"><div class="icon">⚠️</div><div class="desc">' + x((e && e.message) || String(e)) + '</div></div>';
}

function wiredInput(id, placeholder, type, value) {
  return '<input class="input" id="' + id + '" type="' + (type || 'text') + '" aria-label="' + x(placeholder || 'Field') + '" placeholder="' + x(placeholder || '') + '" value="' + x(value === undefined || value === null ? '' : value) + '" style="max-width:320px">';
}

function wiredTable(cols, rows, empty) {
  if (!rows || !rows.length) return '<div class="empty" style="padding:14px">' + x(empty || 'Nothing here yet') + '</div>';
  return '<div class="table-wrap"><table class="table"><thead><tr>' + cols.map(c => '<th>' + x(c) + '</th>').join('') +
    '</tr></thead><tbody>' + rows.join('') + '</tbody></table></div>';
}

function mountWiredPanels(view) {
  try {
    switch (view) {
      case 'dashboard': wiredInsights(); wiredSourceInsights(); break;
      case 'affiliateProducts': wiredAffiliateProductSync(); break;
      case 'portfolio': wiredPortfolioSync(); break;
      case 'emailTemplates': wiredTemplateTypes(); break;
      case 'settings': wiredSettingDelete(); break;
      case 'affiliates': wiredAffiliateDetail(); break;
    }
  } catch (e) { /* a panel must never break the view it is attached to */ }
}

// ── GET /api/v1/dashboard/stats — the two figures the stat row above does NOT show ───────────
// This panel used to repeat the "Total Leads" stat card above it: same number, second label. It now
// carries the week count and the conversion share, both already computed for /dashboard/stats (no
// new request, no new endpoint), so the dashboard says something it did not say twice.
async function wiredInsights() {
  const body = wiredPanel('dashboard', '📈 Tenant insights', 'This week, and what share of leads converted.');
  if (!body) return;
  try {
    const d = await api('/dashboard/stats');
    body.innerHTML = '<div class="stats-grid">' +
      '<div class="stat-card"><div class="stat-value">' + x(d.leads_this_week || 0) + '</div><div class="stat-label">Leads this week</div></div>' +
      '<div class="stat-card"><div class="stat-value">' + x(d.conversion_rate || 0) + '%</div><div class="stat-label">Conversion rate</div></div>' +
      '</div>';
  } catch (e) { wiredErr(body, e); }
}

// ── GET /api/v1/insights — the SOURCE comparison the guide promises ────────────────────────────
// The endpoint answers per-source leads/converted/conversion_rate, a day-by-day trend and the
// status mix for ONE window; the CUSTOMER console (app.funnelswift.net) already renders it and this
// workspace-admin console never called it at all (measured 2026-11-23: the dashboard's own "Tenant
// insights" panel read /dashboard/stats and repeated two figures). A workspace admin deciding which
// channel to spend on had nowhere to see which channel actually converts.
//
// READ-ONLY: one GET per window switch, nothing written. `days` is clamped server-side (1..365).
// The panel is mounted only on the dashboard view, so no other screen pays for the request.
async function wiredSourceInsights(win) {
  let days = win || 30;
  const body = wiredPanel('dashboard', '📈 Which channel converts',
    'Every lead in the window counted under the source it was captured with — give each channel its own card slug and this is the per-channel comparison.');
  if (!body) return;
  body.innerHTML = '<div class="empty" style="padding:14px">Reading your leads…</div>';
  // The window switch is rendered by this panel and re-runs THIS function, so the panel replaces
  // itself rather than stacking a second copy (a re-mount would append a new card to the view).
  const draw = async (d) => {
    const sources = (d && d.sources) || [];
    const rows = sources.slice(0, 10).map(s =>
      '<tr><td>' + x(s.source || '(direct)') + '</td>' +
      '<td style="text-align:right">' + x(s.leads || 0) + '</td>' +
      '<td style="text-align:right">' + x(s.converted || 0) + '</td>' +
      '<td style="text-align:right">' + x((s.conversion_rate || 0) + '%') + '</td>' +
      '<td style="text-align:right;color:var(--muted)">' + x(s.last_lead_at ? String(s.last_lead_at).slice(0, 10) : '—') + '</td></tr>').join('');
    const statuses = (d && d.statuses) || [];
    const chips = statuses.map(t => '<span class="badge" style="margin:2px 4px 2px 0">' +
      x((t.status || '(unset)') + ': ' + (t.leads || 0)) + '</span>').join('');
    const extra = sources.length > 10 ? '<p style="font-size:12px;color:var(--muted);margin-top:6px">+ ' + x(sources.length - 10) + ' more source(s) with fewer leads — narrow the window to see them here.</p>' : '';
    body.innerHTML =
      '<div style="display:flex;gap:6px;margin-bottom:12px" role="group" aria-label="Reporting window">' +
        [7, 30, 90].map(n => '<button class="btn btn-sm' + (n === days ? ' btn-primary' : '') + '" data-ins-win="' + n + '">Last ' + n + ' days</button>').join('') +
      '</div>' +
      '<div class="stats-grid">' +
        '<div class="stat-card"><div class="stat-value">' + x(d.window_leads || 0) + '</div><div class="stat-label">Leads in the last ' + x(days) + ' days</div></div>' +
        '<div class="stat-card"><div class="stat-value">' + x(d.converted || 0) + '</div><div class="stat-label">Converted</div></div>' +
        '<div class="stat-card"><div class="stat-value">' + x((d.conversion_rate || 0) + '%') + '</div><div class="stat-label">Conversion rate</div></div>' +
        '<div class="stat-card"><div class="stat-value">' + x(d.total_leads || 0) + '</div><div class="stat-label">Leads all time</div></div>' +
      '</div>' +
      (rows
        ? '<div class="table-wrap" style="margin-top:12px"><table class="table"><thead><tr><th>Source</th><th style="text-align:right">Leads</th><th style="text-align:right">Converted</th><th style="text-align:right">Rate</th><th style="text-align:right">Last lead</th></tr></thead><tbody>' + rows + '</tbody></table></div>' + extra
        : '<div class="empty" style="padding:14px">No leads were captured in this window, so there is nothing to compare yet. A lead counts under the source recorded when it was captured; a lead with no source shows as (direct).</div>') +
      (chips ? '<div style="margin-top:12px"><div style="font-size:12px;color:var(--muted);margin-bottom:4px">Where this window’s leads stand</div>' + chips + '</div>' : '');
    // Bind the window switch AFTER the markup exists (the panel replaces its own body).
    body.querySelectorAll('[data-ins-win]').forEach(b => {
      b.onclick = async () => {
        const n = Number(b.getAttribute('data-ins-win'));
        b.disabled = true;
        // The stat label and the pressed button both read `days`, so it must move with the press;
        // without this the panel re-read the 7-day numbers under a "last 30 days" heading.
        days = n;
        try { const fresh = await api('/insights?days=' + n); await draw(fresh || {}); }
        catch (e) { wiredErr(body, e); }
      };
    });
  };
  try {
    const d = await api('/insights?days=' + days);
    await draw(d || {});
  } catch (e) { wiredErr(body, e); }
}

// ── POST /api/v1/admin/affiliate-products/sync ───────────────────────────────
async function wiredAffiliateProductSync() {
  const body = wiredPanel('affiliateProducts', '📦 Sync affiliate products', 'Give every plan an affiliate product to hand out — paid plans are left alone.');
  if (!body) return;
  body.innerHTML = '<div style="font-size:13px;color:var(--muted);margin-bottom:10px">Creates one affiliate product row per plan that does not have one yet. Paid plans are left alone — an affiliate may only hand out a FREE plan (migration 070).</div>' +
    '<button class="btn btn-primary" id="wired-ap-sync">Sync from plans</button><span id="wired-ap-msg" style="font-size:12px;margin-left:10px"></span>';
  /* kanban t_b2a9059b: same one-shape bind as the panels below. This panel injects its markup and
     binds in one synchronous block, so a re-render cannot catch it detached today — guarded anyway
     so every wired control binds the same way (`const el = $(...); if (!el) return;`). */
  const apSync = document.getElementById('wired-ap-sync');
  if (!apSync) return;
  apSync.onclick = async () => {
    const b = document.getElementById('wired-ap-sync'), m = document.getElementById('wired-ap-msg');
    b.disabled = true; m.textContent = 'Syncing…';
    try {
      const r = await api('/admin/affiliate-products/sync', { method: 'POST' });
      /* kanban t_a88f6d66: the route now SKIPS the plans it may not materialise (migration 070's
         free-plan rule) and reports them, instead of answering 500 "Database error". Name them, so
         the panel can explain why a paid plan has no product. */
      const skipped = (r.skipped_plans || []).map(p => p.name + (p.price != null ? ' ($' + p.price + ')' : '')).join(', ');
      m.textContent = '✓ ' + (r.message || 'Synced') + (r.created !== undefined ? ' (' + r.created + ' created)' : '') +
        (skipped ? ' — left alone (paid): ' + skipped : '');
      showToast('Affiliate products synced', 'success');
      renderView();
    } catch (e) { m.textContent = '✗ ' + e.message; b.disabled = false; }
  };
}

// ── POST /api/v1/admin/portfolio-sync ────────────────────────────────────────
async function wiredPortfolioSync() {
  const body = wiredPanel('portfolio', '🏢 Sync a portfolio company', 'Create or re-use the login for a CoreSwift portfolio company.');
  if (!body) return;
  body.innerHTML = '<div style="font-size:13px;color:var(--muted);margin-bottom:10px">Creates (or re-uses) the user account for a CoreSwift portfolio company.</div>' +
    '<div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">' +
    wiredInput('wired-ps-name', 'Company name') + wiredInput('wired-ps-email', 'owner@company.com', 'email') +
    wiredInput('wired-ps-desc', 'Description') +
    '<button class="btn btn-primary" id="wired-ps-go">Sync company</button><span id="wired-ps-msg" style="font-size:12px"></span></div>';
  /* kanban t_b2a9059b: as above — synchronous panel, guarded for the same one shape. */
  const psGo = document.getElementById('wired-ps-go');
  if (!psGo) return;
  psGo.onclick = async () => {
    const m = document.getElementById('wired-ps-msg'), b = document.getElementById('wired-ps-go');
    const payload = {
      name: document.getElementById('wired-ps-name').value.trim(),
      email: document.getElementById('wired-ps-email').value.trim(),
      description: document.getElementById('wired-ps-desc').value.trim(),
    };
    if (!payload.email) { m.textContent = '✗ email is required'; return; }
    b.disabled = true; m.textContent = 'Syncing…';
    try {
      const r = await api('/admin/portfolio-sync', { method: 'POST', body: JSON.stringify(payload) });
      m.textContent = '✓ ' + (r.message || 'Synced');
      showToast('Portfolio company synced', 'success');
      renderView();
    } catch (e) { m.textContent = '✗ ' + e.message; b.disabled = false; }
  };
}

// ── GET /api/v1/admin/email-templates/types ──────────────────────────────────
async function wiredTemplateTypes() {
  const body = wiredPanel('emailTemplates', '🧩 Template types the sender knows', 'Which email templates the sender will use, and the fields each one fills.');
  if (!body) return;
  try {
    const types = await api('/admin/email-templates/types') || [];
    body.innerHTML = wiredTable(['Type', 'Description', 'Merge fields'],
      types.map(t => '<tr><td><code>' + x(t.type) + '</code></td><td>' + x(t.description || '') + '</td><td style="font-size:12px;color:var(--muted)">' +
        x((t.merge_fields || []).join(', ')) + '</td></tr>'), 'No template types');
  } catch (e) { wiredErr(body, e); }
}

// ── DELETE /api/v1/settings/:key ─────────────────────────────────────────────
async function wiredSettingDelete() {
  const body = wiredPanel('settings', '🗑️ Remove a setting', 'Delete a saved setting. SEO settings and lead stages are protected.');
  if (!body) return;
  let rows = [];
  try { rows = await api('/settings') || []; } catch (e) { wiredErr(body, e); return; }
  if (!Array.isArray(rows)) rows = rows.data || [];
  body.innerHTML = '<div style="font-size:13px;color:var(--muted);margin-bottom:10px">SEO settings and <code>lead_stages</code> are protected server-side and will be refused.</div>' +
    wiredTable(['Key', 'Value', ''], rows.map(r => '<tr><td><code>' + x(r.key) + '</code></td><td style="font-size:12px;color:var(--muted);max-width:420px;overflow:hidden;text-overflow:ellipsis">' +
      x(typeof r.value === 'string' ? r.value : JSON.stringify(r.value)) + '</td><td><button class="btn" data-key="' + x(r.key) + '">Delete</button></td></tr>'),
      'No settings for this tenant') + '<div id="wired-set-msg" style="font-size:12px;margin-top:8px"></div>';
  body.querySelectorAll('button[data-key]').forEach(btn => {
    btn.onclick = async () => {
      const key = btn.dataset.key;
      if (!confirm('Delete setting "' + key + '"?')) return;
      btn.disabled = true;
      try {
        await api('/settings/' + encodeURIComponent(key), { method: 'DELETE' });
        showToast('Setting deleted', 'success');
        renderView();
      } catch (e) { document.getElementById('wired-set-msg').textContent = '✗ ' + e.message; btn.disabled = false; }
    };
  });
}

// ── GET /api/v1/affiliates/:id + /:id/commissions ───────────────────────────
// kanban t_71523b62: the "Calculate tier" control that used to sit here called
// POST /api/v1/affiliates/:id/calculate-tier, a route DELETED with affiliate tiers
// (migration 093 / commit 0989bc9) — a dead button on a retired feature. It is replaced
// by a read of the LIVE explainability the performance bands write (`rate_reason` /
// `rate_band_id` / `rate_updated_at`, migration 094), so the admin can see WHY an
// affiliate is at a rate, not just what it is.
async function wiredAffiliateDetail() {
  const body = wiredPanel('affiliates', '💵 Affiliate commissions & rate', 'One affiliate\'s current rate, why it is that rate, and the commissions they have earned.');
  if (!body) return;
  let affs = [];
  try { affs = await api('/affiliates') || []; } catch (e) { }
  if (!Array.isArray(affs)) affs = affs.data || [];
  body.innerHTML = '<div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-bottom:12px">' +
    '<select class="input" id="wired-aff-sel" aria-label="Affiliate to show" style="max-width:320px"><option value="">Choose an affiliate…</option>' +
    affs.map(a => '<option value="' + x(a.id) + '">' + x(a.name || a.email || a.id) + '</option>').join('') + '</select>' +
    '<button class="btn" id="wired-aff-rate">Show rate &amp; reason</button><button class="btn btn-primary" id="wired-aff-load">Load commissions</button>' +
    '<span id="wired-aff-msg" style="font-size:12px"></span></div><div id="wired-aff-out"></div>';
  const sel = document.getElementById('wired-aff-sel'), out = document.getElementById('wired-aff-out'), msg = document.getElementById('wired-aff-msg');
  /* kanban t_b2a9059b: `sel`/`out`/`msg` above are references captured BEFORE the /affiliates
     await; a re-render landing in that window leaves them in a DETACHED subtree (the markup above
     went where nobody can see it) and a document-wide lookup returns null, so the unguarded
     property write threw an uncaught TypeError and BOTH controls stayed dead (the throw aborted
     this binder before the second bind). Each bind is guarded independently so one lost node can
     never take the other control down with it. */
  const affRate = document.getElementById('wired-aff-rate');
  const affLoad = document.getElementById('wired-aff-load');
  if (affRate) affRate.onclick = async () => {
    if (!sel.value) { msg.textContent = '✗ pick an affiliate'; return; }
    msg.textContent = 'Loading…';
    try {
      const a = await api('/affiliates/' + encodeURIComponent(sel.value));
      const rate = (a.commission_rate === null || a.commission_rate === undefined) ? '—' : a.commission_rate + '%';
      const why = a.rate_reason ? x(a.rate_reason) : '<span style="color:var(--muted)">not set by a performance band</span>';
      const when = a.rate_updated_at ? formatDate(a.rate_updated_at) : '—';
      out.innerHTML = '<div class="stats-grid"><div class="stat-card"><div class="stat-value">' + x(rate) +
        '</div><div class="stat-label">Standing rate</div></div><div class="stat-card"><div class="stat-value">' + x(when) +
        '</div><div class="stat-label">Rate last set</div></div></div>' +
        '<div style="font-size:13px;margin-top:10px"><strong>Why this rate:</strong> ' + why + '</div>';
      msg.textContent = '';
    } catch (e) { msg.textContent = '✗ ' + e.message; }
  };
  if (affLoad) affLoad.onclick = async () => {
    if (!sel.value) { msg.textContent = '✗ pick an affiliate'; return; }
    msg.textContent = 'Loading…';
    try {
      const rows = await api('/affiliates/' + encodeURIComponent(sel.value) + '/commissions') || [];
      out.innerHTML = wiredTable(['Amount', 'Rate', 'Commission', 'Status', 'Created'],
        (Array.isArray(rows) ? rows : []).map(c => '<tr><td>' + formatCurrency(c.amount || 0) + '</td><td>' + x(c.rate || c.commission_rate || '') +
          '</td><td>' + formatCurrency(c.commission || c.commission_amount || 0) + '</td><td>' + x(c.status || '') + '</td><td>' + formatDate(c.created_at) + '</td></tr>'),
        'No commissions');
      msg.textContent = '';
    } catch (e) { msg.textContent = '✗ ' + e.message; }
  };
}

// Run once at boot: a wait nobody can see is the defect this screen exists for, so the count is put
// on the nav label before the operator clicks anything.
async function refreshPlanRequestBadge() {
  if (!USER || (USER.role !== 'admin' && !USER.is_admin)) return;
  try {
    const d = await api('/admin/plan-requests');
    PREQ_LIST = Array.isArray(d && d.requests) ? d.requests : [];
  } catch (e) { return; }
  paintPlanRequests();
}

// kanban cron-1020 — the count reached the sidebar ONLY at boot, so a request that arrived while an
// operator had the console open was invisible until they reloaded (measured: filing a request left
// the open console unchanged, with the row already in the queue). Two things follow from one cached
// read: the sidebar label (as before) and a card at the TOP of the dashboard, because a label on a
// collapsed sidebar section is easy to miss and this is the one screen the operator lands on. Both
// repaint from the same list, so they can never disagree, and a workspace with nothing waiting gets
// no card at all — nothing is invented.
var PREQ_LIST = null;
/* ── LEADS THAT NEVER REACHED THE CRM (2026-11-28) ───────────────────────────────────────────
   GET /api/dashboard/stats has counted `crm_sync_failed` and carried the newest refusal's own
   sentence since migration 152 (kanban t_2b0af5f5), and NO screen rendered either field — so a
   capture the CRM refused was invisible unless the operator thought to open Leads. This card names
   the number, quotes CoreSwift's sentence, and opens the one door that fixes it. */
async function paintCrmSync() {
  const box = document.getElementById('crmCard');
  if (!box) return;
  let stats = null;
  try { stats = await api('/dashboard/stats'); } catch (e) { box.innerHTML = ''; return; }
  const n = Number((stats && stats.crm_sync_failed) || 0);
  if (!n) { box.innerHTML = ''; return; }
  const cEsc = v => String(v == null ? '' : v).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const reason = (stats && stats.crm_sync_failed_reason) ? String(stats.crm_sync_failed_reason) : '';
  box.innerHTML = '<div class="card" data-crm-sync-failed="' + n + '" style="border-left:4px solid #ef4444;margin-bottom:16px">'
    + '<div style="font-size:12px;color:#64748b;text-transform:uppercase;letter-spacing:.04em">Your CRM did not take these</div>'
    + '<div style="font-size:20px;font-weight:800">' + n + ' capture' + (n === 1 ? '' : 's') + ' never reached CoreSwift</div>'
    + '<div style="color:#475569;font-size:13px;margin-top:2px">The leads are saved here and safe &mdash; they are just not in your CRM yet.'
    + (reason ? ' CoreSwift said: &ldquo;' + cEsc(reason) + '&rdquo;' : '') + '</div>'
    + '<div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px">'
    + '<button class="btn" data-open-view="integrations">Fix the CoreSwift connection</button>'
    + '<button class="btn" data-open-view="leads">See the leads</button></div></div>';
  box.querySelectorAll('[data-open-view]').forEach(btn => btn.addEventListener('click', () => {
    STATE.view = btn.getAttribute('data-open-view'); STATE.subView = null; renderApp();
  }));
}

/* ── INTEGRATIONS: THE CORESWIFT CONNECTION (2026-11-28) ─────────────────────────────────────
   The app's own refusal text already told operators to "reconnect CoreSwift in Settings >
   Integrations" and to "store your CoreSwift API key on the Integration Center" — and this console
   had no such screen, so a workspace whose CRM key was refused had nowhere to go, and its captures
   piled up in a queue nobody could see. Everything the screen needs was served the whole time:
   GET /api/v1/integrations/coreswift/status (connection + this workspace's own switch),
   GET /api/v1/integrations/coreswift/lists (the hub's list picker; answers 424 with CoreSwift's
   reason), POST /api/v1/provider-keys/coreswift/test (a REAL hub call) and the validated writer
   PUT /api/v1/settings {key:'coreswift_sync'}. */

function paintPlanRequests() {
  if (PREQ_LIST === null) return;
  const openRows = PREQ_LIST.filter(r => planReqQueue(r) === 'open');
  PLAN_REQ_OPEN = openRows.length;
  const nav = document.querySelector('.nav-item[data-view="planRequests"]');
  if (nav) {
    const lbl = nav.querySelector('.nav-text');
    if (lbl) lbl.textContent = 'Plan Requests' + (PLAN_REQ_OPEN ? ' (' + PLAN_REQ_OPEN + ')' : '');
    nav.style.background = PLAN_REQ_OPEN ? 'rgba(239,68,68,.08)' : '';
  }
  const box = document.getElementById('preqCard');
  if (!box) return;
  if (!openRows.length) { box.innerHTML = ''; return; }
  const r = openRows[0];
  const who = r.tenant_name || r.requested_by || '';
  box.innerHTML = '<div class="card" data-plan-requests-waiting="' + PLAN_REQ_OPEN + '"'
    + ' style="border-left:4px solid #ef4444;margin-bottom:16px">'
    + '<div style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap">'
    + '<div><div style="font-size:12px;color:#64748b;text-transform:uppercase;letter-spacing:.04em">Waiting on you</div>'
    + '<div style="font-size:20px;font-weight:800">' + PLAN_REQ_OPEN + ' plan request' + (PLAN_REQ_OPEN === 1 ? '' : 's') + '</div>'
    + '<div style="color:#475569;font-size:13px;margin-top:2px">' + x(r.plan_name || r.plan_slug || '')
    + (who ? ' &middot; ' + x(who) : '') + ' &middot; ' + formatDate(r.created_at) + '</div></div>'
    + '<button class="btn" data-open-plan-requests="1">Open the queue</button></div></div>';
  const btn = box.querySelector('[data-open-plan-requests]');
  if (btn) btn.addEventListener('click', () => { STATE.view = 'planRequests'; STATE.subView = null; renderApp(); });
}

// The support-request twin of the block above, and the same defect it was written for: a customer
// files "checkout will not take my card", the row lands in a queue nobody is looking at, and the
// only signal was a tab with no number on it. One cached read paints BOTH the sidebar count and the
// dashboard card, so they cannot disagree, and a workspace with nothing waiting gets no card.
async function refreshSupportBadge() {
  if (!USER || (USER.role !== 'admin' && !USER.is_admin)) return;
  try {
    const d = await api('/admin/support-requests');
    SUP_LIST = Array.isArray(d && d.requests) ? d.requests : [];
  } catch (e) { return; }
  paintSupportRequests();
}
function paintSupportRequests() {
  if (SUP_LIST === null) return;
  const openRows = SUP_LIST.filter(r => r.status === 'open');
  SUP_OPEN = openRows.length;
  const nav = document.querySelector('.nav-item[data-view="supportRequests"]');
  if (nav) {
    const lbl = nav.querySelector('.nav-text');
    if (lbl) lbl.textContent = 'Support Requests' + (SUP_OPEN ? ' (' + SUP_OPEN + ')' : '');
    nav.style.background = SUP_OPEN ? 'rgba(239,68,68,.08)' : '';
  }
  const box = document.getElementById('supCard');
  if (!box) return;
  if (!openRows.length) { box.innerHTML = ''; return; }
  const r = openRows[0];
  const who = r.tenant_name || r.requested_by || '';
  box.innerHTML = '<div class="card" data-support-requests-waiting="' + SUP_OPEN + '"'
    + ' style="border-left:4px solid #ef4444;margin-bottom:16px">'
    + '<div style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap">'
    + '<div><div style="font-size:12px;color:#64748b;text-transform:uppercase;letter-spacing:.04em">Waiting on you</div>'
    + '<div style="font-size:20px;font-weight:800">' + SUP_OPEN + ' support request' + (SUP_OPEN === 1 ? '' : 's') + '</div>'
    + '<div style="color:#475569;font-size:13px;margin-top:2px">' + x(r.subject || '')
    + (who ? ' &middot; ' + x(who) : '') + ' &middot; ' + formatDate(r.created_at) + '</div></div>'
    + '<button class="btn" data-open-support-requests="1">Open the queue</button></div></div>';
  const btn = box.querySelector('[data-open-support-requests]');
  if (btn) btn.addEventListener('click', () => { STATE.view = 'supportRequests'; STATE.subView = null; renderApp(); });
}

// ── CHECKOUT HEALTH: the operator finally learns that nobody can pay (2026-11-11) ─────────────
// A workspace that presses Upgrade while no payment provider is active is refused BEFORE any charge
// (`POST /checkout/create` -> 424 payment_provider_not_configured). The buyer is told nothing was
// charged; the refusal is also logged. The OPERATOR was told nothing UNPROMPTED: the Provider Keys
// screen shows an empty list to anyone who opens it, and otherwise the only signal was a line in
// `docker logs`, which no one reads until a customer complains. Measured live 2026-11-10 at 23:14 and
// 23:18 (-0500): two real checkout attempts by one workspace were refused for exactly this reason
// while `payment_providers` held 0 rows, and nothing on the dashboard said so.
// This card turns that state into something the operator sees on the dashboard they already open,
// with the one control that fixes it.
// SOURCE OF TRUTH (2026-11-11, cron): the card first decided from GET /payment-providers, which is
// scoped to the CALLER's tenant and blind to whether the stored key can actually be READ — so two
// live states lied. (a) A provider row saved with an empty or unreadable key painted NOTHING while
// every checkout was refused `payment_provider_not_configured` (measured live 2026-11-11: one row,
// api_key_set=false, checkout/status configured=false, dashboard silent). (b) The till resolves the
// platform key from ANY admin-owned workspace, so a caller whose own tenant held no row was told
// "buyers cannot pay" while buyers could. GET /checkout/status runs the SAME resolver the till
// charges through, so the card now reports the till's own verdict and names which fix is needed.
// NON-VACUITY: painted ONLY when the read SUCCEEDED and answered configured === false. A failed
// read paints nothing — "I could not check" is never shown as "you cannot take money" — and a
// connected installation sees no card at all. The copy names the platform account on purpose: a
// workspace that brought its own merchant key can still be charged, so the card cannot claim it cannot.
// THE CARD REPORTS WHAT A PRESS ACTUALLY REACHES (2026-11-19). It used to test only
// `configured === false`, which is true whenever no provider KEY is saved — even when an active
// plan carries its own hosted payment page, or the operator has published "how to pay" words that
// every buyer reads on the upgrade screen. Measured live on this install: with a hosted link on
// one active plan the till status answered configured:false, upgrade_path:"payment_link",
// sellable_plans:1 — a press of Upgrade reaches a page that takes money, while this card said
// "Buyers cannot pay" and sent the operator chasing a problem nobody has. `upgrade_path` is the
// same three-valued answer the customer till uses (checkout / payment_link / request) and
// `payment_instructions` is the operator's own published words, so the panel and the buyer cannot
// disagree. A failed or malformed read leaves PAY_STATUS null and paints NOTHING — "I could not
// check" is never shown as "you cannot take money".
var PAY_STATUS = null;
async function refreshPaymentHealth() {
  if (!USER || (USER.role !== 'admin' && !USER.is_admin)) return;
  try {
    const s = await api('/checkout/status');
    PAY_STATUS = (s && typeof s === 'object' && !Array.isArray(s) && typeof s.configured === 'boolean') ? s : null;
  } catch (e) { return; }
  paintPaymentHealth();
}
function paintPaymentHealth() {
  if (PAY_STATUS === null) return;
  const box = document.getElementById('payCard');
  if (!box) return;
  // `esc` is NOT in this module's scope (measured 2026-11-19: the instructions arm threw
  // ReferenceError: esc is not defined and painted nothing), so the card carries its own escaper.
  const pEsc = v => String(v == null ? '' : v).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const pay = PAY_STATUS;
  const up = pay.upgrade_path || (pay.configured ? 'checkout' : 'request');
  if (up === 'checkout') { box.innerHTML = ''; return; }   // money can be taken: stay quiet
  const doors = '<div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px">'
    + '<button class="btn" data-open-view="providerKeys">Open Payment Providers</button>'
    + '<button class="btn" data-open-view="plans">Add a payment page to plans</button>'
    + '<button class="btn" data-open-view="settings">Tell buyers how to pay</button></div>';
  const banner = (colour, kicker, title, body, extra) =>
    '<div class="card" style="border-left:4px solid ' + colour + ';margin-bottom:16px">'
    + '<div style="font-size:12px;color:#64748b;text-transform:uppercase;letter-spacing:.04em">' + kicker + '</div>'
    + '<div style="font-size:20px;font-weight:800">' + title + '</div>'
    + '<div style="color:#475569;font-size:13px;margin-top:2px">' + body + '</div>'
    + (extra || '') + doors + '</div>';
  if (up === 'payment_link') {
    const n = Number(pay.sellable_plans || 0);
    box.innerHTML = '<div data-payment-path="payment_link">' + banner('#2563eb',
      'No card checkout — a plan carries its own payment page',
      'Buyers can pay through a plan\u2019s own payment page',
      'No payment provider key is saved, but ' + (n === 1 ? 'one active plan carries' : n + ' active plans carry')
      + ' a hosted payment page, so pressing Upgrade opens that page and the workspace is switched on once you confirm the request. Those plans can be bought today — nothing else is needed to sell them.') + '</div>';
  } else if (pay.payment_instructions && String(pay.payment_instructions).trim()) {
    box.innerHTML = '<div data-payment-path="instructions">' + banner('#d97706',
      'No card can be charged — but buyers are told how to pay',
      'Buyers pay by your own instructions',
      'No card is charged and no plan carries a payment page, so a buyer presses Upgrade, reads the words you published below and asks for the plan; you switch the workspace on when the money lands. Nothing takes a card automatically.',
      '<div style="margin-top:8px;padding:8px 10px;background:#f8fafc;border:1px solid #e2e8f0;border-radius:8px;font-size:13px;color:#334155;white-space:pre-wrap">'
      + pEsc(String(pay.payment_instructions).slice(0, 400)) + '</div>') + '</div>';
  } else {
    const savedUnusable = !!pay.provider;
    const detail = savedUnusable
      ? 'A ' + pEsc(String(pay.provider)) + ' key is saved on the platform account but it cannot be read, so every workspace without its own key is refused at checkout before any charge is made. Re-enter the key and those buyers can pay again.'
      : "No payment provider is connected on the platform account, so every workspace without its own key is refused at checkout before any charge is made. Add the platform's <strong>Stripe</strong> key and those buyers can pay again — a PayPal key can be stored but cannot take a payment yet. A hosted payment link pasted on a plan (Plans &rarr; Payment link) also works today, with no key at all, and so do your own &ldquo;how to pay&rdquo; words under Settings.";
    box.innerHTML = '<div data-payment-path="request">' + banner('#dc2626',
      'Checkout is switched off',
      'Buyers cannot pay',
      detail) + '</div>';
    const fix = box.querySelector('[data-open-view="providerKeys"]');
    if (fix) fix.textContent = savedUnusable ? 'Fix the payment provider' : 'Connect a payment provider';
  }
  box.querySelectorAll('[data-open-view]').forEach(btn => btn.addEventListener('click', () => {
    STATE.view = btn.getAttribute('data-open-view'); STATE.subView = null; renderApp();
  }));
}

/* ── Bridge for the CLASSIC <script> blocks that follow — its paragraph continues after the
   night/day block below, which a previous edit had left inside this comment. */

// ── NIGHT / DAY MODE ─────────────────────────────────────────────────────────────────────────────
// This console is light-first, so the switch ADDS the dark palette rather than replacing a dark one.
// The choice is remembered per browser and applied in <head> before paint (no flash of the wrong theme).
function fsThemeApply(name) {
  var t = (name === 'dark') ? 'dark' : 'light';
  document.documentElement.setAttribute('data-theme', t);
  try { localStorage.setItem('fs_theme', t); } catch (e) {}
  // ONE choice across the domain (fleet standard): the guides and marketing pages read this
  // cookie, and the boot above prefers it, so picking Night mode here is persisted everywhere.
  try { document.cookie = 'ws_theme=' + t + ';domain=funnelswift.net;path=/;max-age=31536000;SameSite=Lax'; } catch (e) {}
  var b = document.getElementById('fsThemeToggle');
  if (b) { b.title = (t === 'dark') ? 'Switch to day mode' : 'Switch to night mode'; }
  var lab = document.getElementById('fsThemeLabel');
  if (lab) lab.textContent = (t === 'dark') ? 'Day mode' : 'Night mode';
}
function fsThemeToggle() {
  fsThemeApply(document.documentElement.getAttribute('data-theme') === 'dark' ? 'light' : 'dark');
}

/* ── Bridge for the CLASSIC <script> blocks that follow ─────────────────────────────────────
   Everything above this line runs in a `type="module"` block, and a module's bindings are NOT
   globals. The "Submit Feedback" button, the operator's Feedback tab and the inline-guide kick
   below all live in plain <script> blocks, so `x`, `STATE`, `api`, `renderApp`, `showToast` and
   `TOKEN` were undefined there. Measured live 2026-11-13 on admin.funnelswift.net: the Feedback
   tab painted "⚠️ Error x is not defined" (a blank pane where the operator reads what customers
   sent) and pressing the sidebar's 💬 Feedback button threw on click; the guide kick's own
   `typeof STATE !== 'undefined'` guard skipped silently, so the in-console guide never opened.
   Publish exactly the names those blocks read. TOKEN is a getter because it changes on sign-in
   and sign-out, and STATE is published by reference because it is only ever mutated in place. */
Object.defineProperty(window, 'TOKEN', { get: function () { return TOKEN; }, configurable: true });
window.STATE = STATE;
window.api = api;
window.renderApp = renderApp;
window.showToast = showToast;
window.x = x;
// The day/night switch is an INLINE onclick on the sidebar item, and inline handlers run in
// global scope, where a module binding does not exist (measured live 2026-11-22: pressing the
// switch threw "fsThemeToggle is not a function"). Publish the pair beside the other bridges.
window.fsThemeToggle = fsThemeToggle;
window.fsThemeApply = fsThemeApply;

