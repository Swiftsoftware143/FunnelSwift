"use strict";

// ── SUPER ADMIN DASHBOARD ──
async function renderSuperAdmin() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;

  let stats = {};
  try { stats = await api('/admin/stats'); } catch(e) { stats = {}; }
  // Money is printed as list price, never as revenue: nothing has been collected while no payment
  // provider is set up, and the card says so beside the numbers (cron 2026-11-06).
  const money = v => (Number(v) || 0).toLocaleString('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: 0 });
  const mix = Array.isArray(stats.plan_mix) ? stats.plan_mix : [];
  const nrefused = Number(stats.checkouts_refused) || 0;
  const nrefusedTest = Number(stats.checkouts_refused_test) || 0;
  const npaid = Number(stats.checkouts_paid) || 0;
  const nreq = Number(stats.open_plan_requests) || 0;
  // CUSTOMER demand only (2026-11-08): the API now reports our own test/harness attempts
  // separately (checkouts_refused_test), so this sentence can no longer sell our own clicking
  // back to the operator as buyers who were turned away. When there are any, say how many were
  // set aside rather than dropping them silently.
  const note = nrefused + (nrefused === 1 ? ' customer checkout was' : ' customer checkouts were') + ' turned away because no payment provider is set up, ' +
    npaid + ' paid, ' + nreq + (nreq === 1 ? ' plan request is' : ' plan requests are') + ' waiting for an answer.' +
    (nrefusedTest ? ' ' + nrefusedTest + (nrefusedTest === 1 ? ' attempt' : ' attempts') + ' from your own test and harness accounts are excluded from that customer count.' : '');
  // THE MONEY CARDS COUNT CUSTOMERS TOO (measured live 2026-11-25). "On a Paid Plan" and "Plan
  // Value" used to include the owner's own portfolio workspaces while "Total Customer Accounts"
  // beside them excluded those same rows — one screen, two definitions of a customer, and $237/mo
  // of the $474 was the owner's own money. The API now holds those rows out (and test addresses)
  // exactly as the accounts card does; say so, or the smaller number reads as lost revenue.
  const xm = stats.plan_mix_excluded || {};
  const xmN = (Number(xm.portfolio) || 0) + (Number(xm.test) || 0);
  const mixNote = xmN ? ' ' + xmN + (xmN === 1 ? ' workspace is' : ' workspaces are') +
    ' held out of the plan cards: your own portfolio companies and test workspaces.' : '';

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">⚙️ Super Admin Dashboard</h1>
    <div class="stats-grid">
      <div class="stat-card"><div class="stat-value">${stats.total_tenants||0}</div><div class="stat-label">Total Customer Accounts</div></div>
      <div class="stat-card"><div class="stat-value">${stats.total_users||0}</div><div class="stat-label">Total Users</div></div>
      <div class="stat-card"><div class="stat-value">${stats.total_affiliates||0}</div><div class="stat-label">Total Affiliates</div></div>
      <div class="stat-card"><div class="stat-value">${stats.total_plans||0}</div><div class="stat-label">Active Plans</div></div>
      <div class="stat-card"><div class="stat-value">${stats.workspaces_paid||0}</div><div class="stat-label">On a Paid Plan</div></div>
      <div class="stat-card"><div class="stat-value">${money(stats.plan_value_monthly)}</div><div class="stat-label">Plan Value / mo</div></div>
      <div class="stat-card"><div class="stat-value">${money(stats.plan_value_yearly)}</div><div class="stat-label">Plan Value / yr</div></div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">Plans in Use &mdash; list price, not money collected</span></div>
      ${mix.length === 0
        ? '<div class="empty"><div class="icon">💳</div><div class="title">Nobody is on a paid plan yet</div></div>'
        : '<div class="table-wrap"><table class="table"><thead><tr><th>Plan</th><th>Workspaces</th><th>Price / mo</th><th>Value / mo</th></tr></thead><tbody>' +
            mix.map(p => '<tr><td>' + (p.name || p.slug) + '</td><td>' + (p.count || 0) + '</td><td>' + money(p.price) + '</td><td>' + money((p.count || 0) * (p.price || 0)) + '</td></tr>').join('') +
          '</tbody></table></div>'}
      <p style="font-size:12px;color:var(--muted);margin-top:10px">${note}${mixNote}</p>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">Quick Actions</span></div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:12px">
        <div class="card" style="text-align:center;cursor:pointer" onclick="window._navTo('systemTags')"><div style="font-size:24px">🔖</div><div style="font-weight:600;margin-top:4px">System Tags</div><div style="font-size:12px;color:var(--muted)">Manage system-wide tags</div></div>
        <div class="card" style="text-align:center;cursor:pointer" onclick="window._navTo('tagGroups')"><div style="font-size:24px">📁</div><div style="font-weight:600;margin-top:4px">Tag Groups</div><div style="font-size:12px;color:var(--muted)">Configure tag groups</div></div>
        <div class="card" style="text-align:center;cursor:pointer" onclick="window._navTo('tenants')"><div style="font-size:24px">🏢</div><div style="font-weight:600;margin-top:4px">Accounts</div><div style="font-size:12px;color:var(--muted)">Manage customer accounts</div></div>
      </div>
    </div>
  </div>`;
}
function bindSuperAdmin() {}

// ── MOBILE APP INTEREST (Super Admin only) ──
// The reader for the emails the public /download-app page's iOS "Notify me" form captures. It was
// built in the same commit as the writer on purpose — this console already records the opposite
// complaint about the provisioning log ("a writer and NO reader in the console"). Super Admin,
// because the rows belong to no tenant: they are the PRODUCT's waitlist.
async function renderMobileInterest() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;

  let data = { count: 0, items: [] };
  try { data = (await api('/admin/mobile-interest?limit=200')) || data; } catch(e) { data = { count: 0, items: [] }; }
  const items = Array.isArray(data.items) ? data.items : [];
  const allEmails = items.map(i => i.email || '').filter(Boolean).join('\n');

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <div><h1 style="font-size:22px;font-weight:700">📱 Mobile App Interest</h1>
      <p style="font-size:13px;color:var(--muted)">Everyone who asked to be told when the mobile app ships, newest first. Captured by the "Notify Me" form on the public download page &mdash; no account, no tenant.</p></div>
      <div style="text-align:right"><div style="font-size:24px;font-weight:700">${data.count || 0}</div><div style="font-size:12px;color:var(--muted)">on the list</div></div>
    </div>
    ${items.length === 0
      ? `<div class="empty"><div class="icon">📭</div><div class="title">Nobody has asked yet</div><p style="font-size:12px;color:var(--muted);margin-top:6px">An address appears here the moment somebody uses the "Notify Me" button on funnelswift.net/download-app.</p></div>`
      : `<div class="card"><div class="table-wrap"><table class="table">
          <thead><tr><th>When</th><th>Email</th><th>Platform</th><th>Where</th></tr></thead>
          <tbody>${items.map(i => `<tr>
            <td style="white-space:nowrap;font-size:12px;color:var(--muted)">${x(i.created_at ? new Date(i.created_at).toLocaleString() : '-')}</td>
            <td>${x(i.email || '-')}</td>
            <td><span class="badge badge-yellow">${x(i.platform || '-')}</span></td>
            <td style="font-size:12px;color:var(--muted)">${x(i.source || '-')}</td>
          </tr>`).join('')}</tbody>
        </table></div>
        <div style="margin-top:12px"><button class="btn btn-sm" id="copy-mobile-emails" onclick="var t=document.getElementById('mobile-emails');t.select();t.setSelectionRange(0,t.value.length);var b=this;navigator.clipboard.writeText(t.value).then(function(){b.textContent='Copied';}).catch(function(){b.textContent='Press Ctrl+C to copy the selected text';});">Copy all emails</button></div>
        <textarea id="mobile-emails" readonly style="position:absolute;left:-9999px;top:0">${x(allEmails)}</textarea>
      </div>`}
  </div>`;
}

// A workspace owner address that NO customer can hold — the fleet's probe badge. Two arms:
//  * the reserved TLDs (RFC 2606/6761: .invalid/.example/.test/.local, plus example.com/.net/.org);
//  * the fleet's OWN machine-minted probe domains, which are not reserved TLDs and so were invisible
//    to the first cut of this badge. The nightly tenancy canary keys its fixtures at
//    `probe-canary-a@swiftsoftware.dev` (reverse-tested by `fleet/canary-identity-restore.py`), so
//    the two `Tenancy Canary A/B` workspaces sat in the operator's Tenants list looking like
//    unrecognised signups — the exact question kanban t_a055baf8 asks.
//    `maxxspace.com` is the fleet's mail.tm probe inbox: the tag-provision probe mints its owner
//    address there (`probe-arm…@maxxspace.com`, measured live in ADASwift 2026-10-16), and a probe
//    row landing in THIS app reads as a customer until this arm is present (kanban t_8fa22773).
// `swiftsoftware.com` is deliberately NOT here: it is a real, routable domain and the operator's own.
const RESERVED_ADDR_RE = /@(?:[^@]*\.)?(?:invalid|example|test|local)$|@(?:[^@]*\.)?example\.(?:com|net|org)$/i;
const FLEET_PROBE_ADDR_RE = /@(?:[^@]*\.)?(?:swiftsoftware\.(?:dev|local)|sw\.dev|maxxspace\.com)$|@local\.(?:funnelswift|coreswift|adaswift|incentiveswift|workflowswift|missedcallrespondr|multidirectory)$/i;
function isProbeAddress(addr) {
  const a = String(addr || '');
  return RESERVED_ADDR_RE.test(a) || FLEET_PROBE_ADDR_RE.test(a);
}
// The AUTHORITATIVE arm (kanban t_fc88ec2a): `tenants.probe_harness` is written at signup by the
// door that minted the workspace, so a non-empty value names a harness even when the owner address
// looks ordinary. Before this the list could only GUESS from the address, so a harness that signed
// up with an ordinary-looking address rendered as an ordinary customer and the only tell was a name
// the operator had to recognise. The address arms stay as a FALLBACK for rows minted before the
// column existed (and for rows a probe left behind at a door that does not write it) — the column
// simply outranks them.
const probeHarnessOf = (t) => String((t && t.probe_harness) || '').trim();
// ── PERSISTENT FIXTURES (cron 2026-10-18) ────────────────────────────────────────────────────────
// The tenancy canaries and the fixed seed row are the fleet's OWN fixtures: `canary-id-watch` looks
// both canary workspaces up by NAME on every run (`probe-canary-a` / `probe-canary-b`), so deleting
// one is not cleanup — the next canary run silently recreates a fresh tenant and its verdict stops
// meaning anything. Their owner addresses sit on the fleet's own mail domain, so the probe predicate
// above counts them as probes and "Select probes" ARMED them: one click put the canaries in the
// selection and left a live Delete button aimed at the fleet's own fixtures. The API now refuses a
// fixture outright; this predicate is the other half — the picker must not ARM one either.
const FIXTURE_SLUG_PREFIXES = ['probe-canary-'];
const FIXTURE_IDS = ['00000000-0000-0000-0000-000000000001'];
function isFleetFixture(t) {
  const slug = String((t && (t.slug || t.tenant_slug)) || '').toLowerCase();
  const id = String((t && t.id) || '').toLowerCase();
  return FIXTURE_SLUG_PREFIXES.some(p => slug.startsWith(p)) || FIXTURE_IDS.indexOf(id) !== -1;
}
function probeBadgeFor(t, ownerEmail) {
  if (isFleetFixture(t)) {
    return ` <span class="badge" title="a fleet fixture the canary looks up by name - kept on purpose, never deletable">fixture</span>`;
  }
  const harness = probeHarnessOf(t);
  const probe = !!harness || isProbeAddress(ownerEmail);
  if (!probe) return '';
  const why = harness
    ? `minted by the "${harness}" test harness - a probe, not a customer`
    : 'a reserved address - a fleet probe, not a customer';
  return ` <span class="badge badge-yellow" title="${x(why)}">probe</span>`;
}
// ── the PLAN cell ──
// The cell used to print `t.plan_name || t.plan_slug || 'Free'`, so a workspace with NO subscription
// row at all (measured live 2026-10-18: CEOBotTest and the two tenancy canaries have zero active
// subscriptions) advertised a confident "Free" badge next to workspaces genuinely on "Capture Free" /
// "Kinetic Free". Those are two different states -- "on the free tier" and "never put on a plan" --
// and the operator could not tell them apart. It is a select now: it shows the REAL plan when there
// is one, says "no plan" when there is none, and assigns through `POST /api/v1/tenants/:id/plan`
// (handlers::tenant_handler::assign_plan -> set_active_plan, the same writer the Plan Admin screen
// uses), so the fix happens where the problem is seen instead of two screens away.
let TENANT_PLAN_ROWS = [];
// Show the workspaces the API holds back from this list (cron 2026-10-25).
// `GET /api/v1/tenants` hides every row whose `tenants.probe_harness` tag is set — the authoritative
// attribution a harness writes at signup — and offers `?include_probe=1` to see them. Until now NO
// caller sent that parameter, so the rows the tag hides were unreachable from the operator's own
// screen: "Select probes (n)" counted only what the address heuristic on a VISIBLE row could see, and
// a probe workspace the panel could not list could not be reviewed or cleared from it. Measured live
// 2026-10-25: the list carried 13 rows and the database held a 14th, tagged workspace that the panel
// could not show at all. The switch below asks for them; the probe badge and the select-probes button
// already know how to render a row that carries the tag.
let TENANT_SHOW_PROBES = false;
// Show the owner's own companies in this customer list (kanban t_4a9454c1). They are NOT customers:
// they live on the Portfolio Companies screen, and `GET /api/v1/tenants` holds every account listed
// there back unless `?include_portfolio=1` is asked for. Off by default, so the names the operator
// scrolls past are paying customers, not his own businesses; ticking it lists the whole platform and
// every portfolio row is badged.
let TENANT_SHOW_PORTFOLIO = false;
// The hunt for dead credentials (2026-10-27). A workspace whose credentials mail went out and whose
// owner never came back sits in the list beside daily users and is invisible, because the list is
// sorted by creation date. This flag filters WHAT IS DRAWN only: the bulk delete still acts on the
// ticked ids, so a filter can never widen a destructive action. `last_sign_in` is null when the app
// has recorded no sign-in at all, which is exactly the row being hunted.
let TENANT_ONLY_NEVER = false;
// Outcome of the last in-place credential resend, drawn as a banner above the table (2026-11-05).
let TENANT_RESEND_MSG = '';
function tenantPlanCell(t) {
  const cur = String(t.plan_slug || '');
  const opts = ['<option value=""' + (cur ? '' : ' selected') + '>— no plan —</option>']
    .concat(TENANT_PLAN_ROWS.map(p =>
      `<option value="${x(p.slug)}"${p.slug === cur ? ' selected' : ''}>${x(p.name)}</option>`));
  const sel = `<select class="input plan-sel" data-tenant="${x(t.id)}" data-current="${x(cur)}" ` +
    `style="min-width:150px" title="Assign this workspace's plan (writes the active subscription row)">` +
    opts.join('') + `</select>`;
  // "— no plan —" is a true statement about the SUBSCRIPTION, but it is a misleading one about the
  // LIMITS: every gate compares a plan-less workspace against the install's price-0 tier
  // (`features::effective_plan`, fail-closed), so 7 of this install's 13 workspaces are enforced
  // against a real tier while this column named none (measured live 2026-10-31). The server now
  // publishes the same `plan_effective_name` + `plan_is_default` pair that the customer's own
  // dashboard reads, so the operator sees the tier the workspace is HELD to — and can tell it apart
  // from a plan the customer actually chose.
  if (!cur && t.plan_effective_name) {
    return sel + `<div style="font-size:11px;color:var(--muted);margin-top:4px" ` +
      `title="No plan is assigned to this workspace, so every limit is enforced against this tier.">` +
      `held to ${x(t.plan_effective_name)}${t.plan_is_default ? ' (default)' : ''}</div>`;
  }
  return sel;
}
// The workspace whose people are open below the Tenants table (2026-10-18). `null` = closed.
let TENANT_USER_TENANT = null, TENANT_USER_TENANT_NAME = '', TENANT_USERS = null, TENANT_USERS_MSG = '';
// ── TENANTS (Super Admin only) ──
async function renderTenants() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;

  let items = [];
  // Both visibility switches are sent together, so what the screen draws and what it says it is
  // hiding always come from ONE listing shape.
  const tenantQuery = () => {
    const q = [];
    if (TENANT_SHOW_PROBES) q.push('include_probe=1');
    if (TENANT_SHOW_PORTFOLIO) q.push('include_portfolio=1');
    return '/tenants' + (q.length ? '?' + q.join('&') : '');
  };
  try { items = await api(tenantQuery()); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.tenants || [];
  // HIDDEN PROBES (cron 2026-10-27). The list holds probe workspaces back unless `?include_probe=1`
  // is asked for, which is right — but nothing on this screen said they EXISTED, so an operator
  // reading "13 workspaces" had no way to know a harness had left three more behind, and the sweep
  // only happened if someone remembered to tick the box. This counts the difference between the two
  // answers to the SAME listing (a set difference on the ids the server returned, no second
  // predicate that could drift from the badge) and offers one press to show them. Both calls are
  // the app's own route; a failure on either leaves the count at 0 and the screen exactly as before.
  let hiddenProbes = 0;
  if (!TENANT_SHOW_PROBES) {
    try {
      const withP = await api('/tenants?include_probe=1' + (TENANT_SHOW_PORTFOLIO ? '&include_portfolio=1' : ''));
      const arrP = Array.isArray(withP) ? withP : (withP.data || withP.tenants || []);
      const seen = new Set((Array.isArray(items) ? items : []).map(t => String(t && t.id)));
      hiddenProbes = (Array.isArray(arrP) ? arrP : []).filter(t => !seen.has(String(t && t.id))).length;
    } catch(e) { hiddenProbes = 0; }
  }
  // Drawn rows only. Select-all and Select-probes both read this list, so they can only ever act on
  // rows the operator can see.
  if (TENANT_ONLY_NEVER) items = items.filter(t => !t.last_sign_in);
  // The vocabulary the plan select offers: read once per render from the same `/plans` catalogue the
  // Plans screen uses (6 rows live), never a hard-coded list -- a new plan appears here the moment it
  // is created.
  try { const ps = await api('/plans'); TENANT_PLAN_ROWS = Array.isArray(ps) ? ps : (ps.plans || ps.data || []); }
  catch(e) { TENANT_PLAN_ROWS = []; }

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:8px;display:flex;justify-content:space-between;align-items:center">
      <h1 style="font-size:22px;font-weight:700;margin:0">🏢 Accounts</h1>
      <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;justify-content:flex-end">
        <label style="display:flex;align-items:center;gap:6px;font-size:13px;color:var(--muted);margin-right:4px" title="Only the accounts where no sign-in has ever been recorded — the ones whose credentials mail went out and whose owner never came back.">
          <input type="checkbox" id="tnOnlyNever"${TENANT_ONLY_NEVER ? ' checked' : ''}> Only never signed in
        </label>
        <label style="display:flex;align-items:center;gap:6px;font-size:13px;color:var(--muted);margin-right:4px" title="Your own companies are not customers. They live on the Portfolio Companies screen and are left out here; tick this to see the whole platform in one table — every portfolio account is then badged portfolio.">
          <input type="checkbox" id="tnShowPortfolio"${TENANT_SHOW_PORTFOLIO ? ' checked' : ''}> Include portfolio companies
        </label>
        <button class="btn btn-secondary btn-xs" id="tnHidden" style="${hiddenProbes ? '' : 'display:none'}" title="Test accounts a harness minted. They are not customers, so the list holds them back — this says how many are being held and shows them in one press.">${hiddenProbes} test account${hiddenProbes===1?'':'s'} hidden — show</button>
        <label style="display:flex;align-items:center;gap:6px;font-size:13px;color:var(--muted);margin-right:4px" title="Test accounts a harness minted. Hidden by default: they are not customers. Ticking this lists them so they can be reviewed, selected and cleared.">
          <input type="checkbox" id="tnShowProbes"${TENANT_SHOW_PROBES ? ' checked' : ''}> Show test accounts
        </label>
        <button class="btn btn-secondary btn-sm" id="tnProbes" data-tenants="select-probes" disabled>Select tests (0)</button>
        <button class="btn btn-danger btn-sm" id="tnDel" disabled>Delete selected</button>
      </div>
    </div>
    <p style="font-size:12px;color:var(--muted);margin:0 0 14px">Customers on the platform. Your own businesses are <strong>not</strong> here — they live on <strong>Portfolio Companies</strong>, unless you tick “Include portfolio companies”. A workspace is something inside an account, not the account itself.</p>
    ${TENANT_RESEND_MSG?'<div class="card" style="border-left:4px solid #b45309;padding:12px 14px;margin-bottom:14px;font-size:13px">'+TENANT_RESEND_MSG+'</div>':''}<div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th style="width:34px"><input type="checkbox" id="tnAll" title="Select all"></th><th>Name</th><th>Owner</th><th>Slug</th><th>Plan</th><th title="When anyone in this account last signed in. 'not recorded' means the app has no sign-in for it — the column started empty, so an older account can read that way even if its owner has used it.">Last sign-in</th><th>Status</th><th>Users</th><th>Created</th><th></th></tr></thead>
      <tbody>${items.map(t=>`<tr data-probe="${(!isFleetFixture(t) && probeBadgeFor(t, String(t.owner_email||t.email||''))) ? '1' : ''}" data-portfolio="${t.is_portfolio ? '1' : ''}">
        <td><input type="checkbox" class="tn-chk" aria-label="Select ${x(t.name||t.company_name||'this account')}" value="${t.id}"></td>
        <td><strong>${x(t.name||t.company_name)}</strong>${t.is_portfolio?' <span class="badge badge-muted" title="One of your own companies, not a customer — it lives on Portfolio Companies">portfolio</span>':''}</td>
        <td style="font-size:12px;color:var(--muted)">${(()=>{const oe=String(t.owner_email||t.email||'');if(!oe) return '\u2014'+probeBadgeFor(t,'');return x(oe)+probeBadgeFor(t,oe);})()}${t.owner_credentials_undelivered?'<div style="margin-top:4px"><span class="badge badge-yellow" title="The first password we minted for this owner was never delivered - a provider refusal, or a reserved test address withheld at source. Nobody has ever read it, so this account cannot be signed into until you send a new one.">password never delivered</span></div>':''}${(t.user_count||0)===0?'<div style="margin-top:4px"><span class="badge badge-red" title="This account exists but nobody can sign in to it: it has no login at all. Press Create login to mint the owner account and email its details.">no login yet</span></div>':''}</td>
        <td><code>${x(t.slug||t.tenant_slug)}</code></td>
        <td>${tenantPlanCell(t)}</td>
        <td style="font-size:12px">${t.last_sign_in ? x(new Date(asUtc(t.last_sign_in)).toLocaleString('en-US', { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })) : '<span style="color:var(--muted)" title="No sign-in recorded for this account. The app only began recording sign-ins on 27 Oct 2026, so this can read that way for an account whose owner has in fact used it.">not recorded</span>'}</td>
        <td><span class="badge ${t.status==='active'?'badge-green':'badge-yellow'}">${x(t.status||'active')}</span></td>
        <td><button class="btn btn-secondary btn-xs tu-open" data-tenant="${x(t.id)}" data-name="${x(t.name||t.company_name||'')}" title="See this account's people, and add one">${t.user_count||0} user${(t.user_count||0)===1?'':'s'}</button></td>
        <td>${formatDate(t.created_at)}</td>
        <td>${(t.user_count||0)===0?`<button class="btn btn-primary btn-xs tn-owner" data-tenant="${x(t.id)}" data-email="${x(t.owner_email||t.email||'')}" data-name="${x(t.name||t.company_name||'')}" title="Create the first login for this account and email the details to its owner">Create login</button> ` : ''}${t.owner_credentials_undelivered && t.owner_user_id ? `<button class="btn btn-primary btn-xs tn-resend" data-user="${x(t.owner_user_id)}" data-email="${x(t.owner_email||'')}" title="Mint a brand-new password for the owner and email it">Send login</button> ` : ''}${isSuperAdmin()?`<button class="btn btn-secondary btn-xs" onclick="window._impersonate('${t.id}')">Impersonate</button>`:''}</td>
      </tr>`).join('')}</tbody>
    </table></div></div>
    ${TENANT_USER_TENANT ? `<div class="card" id="tenant-users-panel" style="margin-top:16px">
      <div class="card-header" style="padding:0;margin-bottom:12px;display:flex;justify-content:space-between;align-items:center">
        <h2 style="font-size:16px;font-weight:700;margin:0">👥 People in ${x(TENANT_USER_TENANT_NAME||'this account')}</h2>
        <div style="display:flex;gap:8px;align-items:center">
          <a class="btn btn-secondary btn-sm" id="tu-guide" href="/admin-guide.html#teammates" target="_blank" rel="noopener" title="What each role can do, and what happens when you add a teammate">📖 How roles work</a>
          <button class="btn btn-secondary btn-sm" id="tu-close">Close</button>
        </div>
      </div>
      ${TENANT_USERS === null ? '<div class="empty" style="padding:16px">Loading…</div>' : (TENANT_USERS.length === 0
        ? '<div style="color:var(--muted);font-size:13px;margin-bottom:10px">Nobody in this account yet.</div>'
        : `<div class="table-wrap"><table class="table"><thead><tr><th>Name</th><th>Email</th><th>Role</th><th>Last sign-in</th><th>Status</th><th></th></tr></thead><tbody>${TENANT_USERS.map(u=>`<tr><td>${x(u.name||u.first_name||'—')}</td><td>${x(u.email)}</td><td><select class="input tu-role-sel" data-user="${x(u.id)}" data-current="${x(u.role)}" title="Change this teammate's role" style="font-size:12px;padding:2px 6px">${['user','company_admin','admin','business_user'].includes(u.role)?'':`<option value="${x(u.role)}" selected>${x(roleLabel(u.role))}</option>`}${['user','company_admin','admin','business_user'].map(r=>`<option value="${r}"${r===u.role?' selected':''}>${x(roleLabel(r))}</option>`).join('')}</select></td><td>${u.last_login_at?x(formatDate(u.last_login_at)):'<span style="color:var(--muted)">never</span>'}</td><td><span class="badge ${u.is_active?'badge-green':'badge-yellow'}">${u.is_active?'active':'disabled'}</span>${u.password_undelivered?'<span class="badge badge-yellow" title="The credentials email carrying their first password never went out. Use Resend login to mint a new one.">first password not delivered</span>':''}</td><td><button class="btn btn-ghost tu-resend" data-user="${x(u.id)}" data-email="${x(u.email)}" title="Email this teammate a fresh password and switch the old one off" style="font-size:12px;padding:2px 8px;margin-right:6px">Resend login</button><button class="btn btn-ghost tu-remove" data-user="${x(u.id)}" data-email="${x(u.email)}" title="Remove this teammate from the account" style="font-size:12px;padding:2px 8px">Remove</button></td></tr>`).join('')}</tbody></table></div>`)}
      <div style="display:flex;gap:8px;align-items:flex-end;margin-top:14px;flex-wrap:wrap">
        <div style="flex:1;min-width:160px"><label style="font-size:12px;color:var(--muted)">Name</label><input aria-label="Name" class="input" id="tu-name" placeholder="Their name"></div>
        <div style="flex:1;min-width:200px"><label style="font-size:12px;color:var(--muted)">Email</label><input aria-label="Email" class="input" id="tu-email" placeholder="them@company.com"></div>
        <div style="min-width:170px"><label style="font-size:12px;color:var(--muted)">Role</label><select aria-label="Role" class="input" id="tu-role"><option value="user" selected>Member</option><option value="company_admin">Company admin</option><option value="admin">Admin (full access)</option><option value="business_user">Business user</option></select></div>
        <button class="btn btn-sm" id="tu-add">Add user</button>
      </div>
      <div id="tu-msg" style="margin-top:10px;font-size:13px">${TENANT_USERS_MSG||''}</div>
      <div style="font-size:12px;color:var(--muted);margin-top:6px">Adding a user mints their login and emails the password. If the email cannot be sent, the password is shown here once so you can hand it over.</div>
    </div>` : ''}
  </div>`;
}
// Bulk tenant delete (kanban t_ac2fe688). The backend refuses two deletes — the account you are
// signed in as, and a portfolio company — and answers per-id, so a refused row shows its reason
// instead of hiding behind a generic failure.
function bindTenantResend() {
  // Send a fresh password to a workspace owner whose credentials mail never went out (2026-11-05).
  // The People panel already had a per-user resend; the Tenants list is the screen the operator
  // actually watches, so the badge and the action belong on the row it badges.
  document.querySelectorAll('.tn-resend').forEach(btn => btn.addEventListener('click', async () => {
    const uid = btn.getAttribute('data-user'), mail = btn.getAttribute('data-email') || 'the owner';
    if (!uid) return;
    if (!confirm('Send ' + mail + ' a brand-new password? Their current password stops working immediately.')) return;
    btn.disabled = true; btn.textContent = 'sending...';
    try {
      const r = await api('/admin/users/' + encodeURIComponent(uid) + '/resend-credentials', { method: 'POST', body: '{}' });
      const pw = (r && r.handover_password) || '';
      if (r && r.credentials_emailed) {
        TENANT_RESEND_MSG = '\u2705 A new password was emailed to ' + x(mail) + '.';
      } else if (r && r.withheld) {
        TENANT_RESEND_MSG = '\u26d4 Nothing was emailed (' + x(mail) + ' is a reserved test address). Hand them this password: <code>' + x(pw) + '</code>';
      } else {
        TENANT_RESEND_MSG = '\u26a0\ufe0f No email left the system' + (r && r.detail ? ': ' + x(r.detail) : '.') + (pw ? ' Hand them this password: <code>' + x(pw) + '</code>' : '');
      }
      renderApp();
    } catch (e) {
      TENANT_RESEND_MSG = '\u26d4 Could not send the login: ' + x((e && e.message) || String(e));
      renderApp();
    }
  }));
}

// A workspace with NO login at all had no repair from this screen (2026-11-14): every other
// action here is keyed on a user id, and "Add a teammate" lives one panel deeper and defaults to a
// member role. Measured live: "Xride Drivers" held a workspace, an active plan and an API key but
// not one users row, so the person named on it could never sign in. One press now mints the owner
// account; a reserved test address is withheld at source and the password is shown for handover.
function bindTenantOwnerCreate() {
  document.querySelectorAll('.tn-owner').forEach(btn => btn.addEventListener('click', async () => {
    const tid = btn.getAttribute('data-tenant');
    const mail = btn.getAttribute('data-email') || '';
    const label = btn.getAttribute('data-name') || 'this account';
    if (!tid) return;
    let address = mail;
    if (!address) {
      address = (prompt('Which email address owns ' + label + '?\n\nNobody can sign in without one.', '') || '').trim();
      if (!address) return;
    }
    if (!confirm('Create the first login for ' + label + ' and email its details to ' + address + '?')) return;
    btn.disabled = true; btn.textContent = 'creating...';
    try {
      const r = await api('/tenants/' + encodeURIComponent(tid) + '/owner', { method: 'POST', body: JSON.stringify({ email: address }) });
      const pw = (r && r.handover_password) || '';
      if (r && r.credentials_emailed) {
        TENANT_RESEND_MSG = '\u2705 ' + x(label) + ' now has a login, and the details were emailed to ' + x(address) + '.';
      } else if (r && r.withheld) {
        TENANT_RESEND_MSG = '\u26d4 ' + x(label) + ' now has a login. Nothing was emailed (' + x(address) + ' is a reserved test address). Hand them this password: <code>' + x(pw) + '</code>';
      } else {
        TENANT_RESEND_MSG = '\u26a0\ufe0f ' + x(label) + ' now has a login, but no email left the system' + (r && r.detail ? ': ' + x(r.detail) : '.') + (pw ? ' Hand them this password: <code>' + x(pw) + '</code>' : '');
      }
      renderApp();
    } catch (e) {
      TENANT_RESEND_MSG = '\u26d4 Could not create the login: ' + x((e && e.message) || String(e));
      renderApp();
    }
  }));
}

function bindTenants() {
  bindTenantOwnerCreate();
  bindTenantResend();
  const all = document.getElementById('tnAll');
  const del = document.getElementById('tnDel');
  const boxes = () => Array.from(document.querySelectorAll('.tn-chk'));
  const sync = () => {
    const picked = boxes().filter(b => b.checked);
    if (del) {
      del.disabled = picked.length === 0;
      del.textContent = picked.length ? `Delete selected (${picked.length})` : 'Delete selected';
    }
    if (all) all.checked = boxes().length > 0 && picked.length === boxes().length;
  };
  if (all) all.addEventListener('change', () => { boxes().forEach(b => { b.checked = all.checked; }); sync(); });
  // ONE-CLICK PROBE SELECT (cron 2026-10-18). The rows carry `data-probe="1"` from the SAME predicate
  // that renders the probe badge (`probeBadgeFor`), so the button's count, the rows it ticks and the
  // badges on screen cannot disagree — which is exactly how a test-account sweep under-counts when the
  // operator has to tick rows by eye. Rows the API refuses are still ticked: bulk-delete answers per
  // id and keeps the reason next to the row it kept.
  const probeBoxes = () => Array.from(document.querySelectorAll('tr[data-probe="1"] .tn-chk'));
  // The visibility switch (cron 2026-10-25): ask the API for the rows `probe_harness` holds back,
  // then re-render so the probe badge, the row's `data-probe` flag and the "Select probes (n)" count
  // are all recomputed from the same listing. Un-ticking asks for the customer list again, which is
  // the state the screen shipped in.
  const sp = document.getElementById('tnShowProbes');
  if (sp) sp.addEventListener('change', () => { TENANT_SHOW_PROBES = !!sp.checked; renderApp(); });
  // The portfolio switch (kanban t_4a9454c1): the same re-render asks the API for the rows it holds
  // back, so the badge, the count and the rows all come from one listing.
  const pf = document.getElementById('tnShowPortfolio');
  if (pf) pf.addEventListener('change', () => { TENANT_SHOW_PORTFOLIO = !!pf.checked; renderApp(); });
  // The count beside it is only a promise if pressing it works: it flips the SAME switch, so the
  // number the operator read and the rows that appear come from one listing.
  const hp = document.getElementById('tnHidden');
  if (hp) hp.addEventListener('click', () => { TENANT_SHOW_PROBES = true; renderApp(); });
  const on = document.getElementById('tnOnlyNever');
  if (on) on.addEventListener('change', () => { TENANT_ONLY_NEVER = !!on.checked; renderApp(); });
  const pb = document.getElementById('tnProbes');
  if (pb) {
    pb.textContent = 'Select tests (' + probeBoxes().length + ')';
    pb.disabled = probeBoxes().length === 0;
    pb.addEventListener('click', () => {
      boxes().forEach(b => { b.checked = false; });
      probeBoxes().forEach(b => { b.checked = true; });
      sync();
    });
  }
  boxes().forEach(b => b.addEventListener('change', sync));
  // Assign a workspace's plan from the row it is read on. The backend route has existed since
  // `assign_plan` (POST /api/v1/tenants/:id/plan) and its only caller was the Plan Admin screen's
  // two-dropdown form, so an operator looking at "no plan" here had to remember which screen could
  // fix it. Same writer either way: `set_active_plan` on the active subscription row.
  document.querySelectorAll('.plan-sel').forEach(sel => sel.addEventListener('change', async () => {
    const tid = sel.getAttribute('data-tenant');
    const slug = sel.value;
    const prev = sel.getAttribute('data-current') || '';
    if (slug === prev) return;
    if (!slug) { sel.value = prev; showToast('An account keeps its plan once it has one - pick a plan', 'info'); return; }
    const plan = TENANT_PLAN_ROWS.find(p => p.slug === slug);
    if (!plan) { sel.value = prev; showToast('That plan is not in the catalogue', 'error'); return; }
    sel.disabled = true;
    try {
      await api('/tenants/' + encodeURIComponent(tid) + '/plan', { method: 'POST', body: JSON.stringify({ plan_id: plan.id }) });
      showToast('Plan set to ' + (plan.name || slug), 'success');
      renderApp();
    } catch (e) {
      sel.disabled = false;
      sel.value = prev;
      showToast((e && e.message) || 'Could not set the plan', 'error');
    }
  }));
  if (del) del.addEventListener('click', async () => {
    const ids = boxes().filter(b => b.checked).map(b => b.value).filter(Boolean);
    if (ids.length === 0) return;
    if (!confirm(`Delete ${ids.length} account(s)? This cannot be undone.`)) return;
    del.disabled = true;
    try {
      const r = await api('/tenants/bulk-delete', { method: 'POST', body: JSON.stringify({ ids }) });
      const n = r && typeof r.deleted === 'number' ? r.deleted : 0;
      const refused = (r && r.failed) || [];
      showToast(`${n} account(s) deleted` + (refused.length ? ` — ${refused.length} refused or not found` : ''),
                refused.length ? 'error' : 'success');
      if (refused.length && refused[0] && refused[0].error) showToast(refused[0].error, 'error');
    } catch (e) {
      showToast((e && e.message) || 'Delete failed', 'error');
    }
    renderApp();
  });
  // ── one workspace's people: open, list, add ──
  document.querySelectorAll('.tu-open').forEach(b => b.addEventListener('click', async () => {
    TENANT_USER_TENANT = b.getAttribute('data-tenant');
    TENANT_USER_TENANT_NAME = b.getAttribute('data-name') || '';
    TENANT_USERS = null; TENANT_USERS_MSG = '';
    renderApp();
    try {
      const r = await api('/admin/tenants/' + encodeURIComponent(TENANT_USER_TENANT) + '/users', { method: 'POST', body: '{}' });
      TENANT_USERS = Array.isArray(r) ? r : ((r && (r.users || r.data)) || []);
    } catch (e) { TENANT_USERS = []; TENANT_USERS_MSG = '<span style="color:#b91c1c">Could not load the people here: ' + x(e.message) + '</span>'; }
    renderApp();
  }));
  const closeTu = document.getElementById('tu-close');
  if (closeTu) closeTu.addEventListener('click', () => { TENANT_USER_TENANT = null; TENANT_USERS = null; TENANT_USERS_MSG = ''; renderApp(); });
  const addTu = document.getElementById('tu-add');
  if (addTu) addTu.addEventListener('click', async () => {
    const nameEl = document.getElementById('tu-name'), mailEl = document.getElementById('tu-email');
    const email = (mailEl && mailEl.value || '').trim();
    if (!email) { showToast('An email address is required', 'error', false); return; }
    addTu.disabled = true;
    try {
      const r = await api('/admin/users', { method: 'POST', body: JSON.stringify({ tenant_id: TENANT_USER_TENANT, name: (nameEl && nameEl.value || '').trim(), email, role: ((document.getElementById('tu-role')||{}).value || 'user') }) });
      // The credentials mail is the only way the customer learns their password. When it did not go
      // out, the route hands the generated value back ONCE — that is the whole point of this pane.
      if (r && r.credentials_emailed) {
        TENANT_USERS_MSG = '<span style="color:#15803d">✅ Added ' + x(r.email) + ' — their login details were emailed.</span>';
      } else if (r && r.withheld) {
        TENANT_USERS_MSG = '<span style="color:#b45309">⛔ Added ' + x(r.email) + ', but nothing was emailed (reserved/test address). Hand them this password:</span> <code style="background:#f1f5f9;padding:2px 6px;border-radius:4px">' + x(r.handover_password || '') + '</code>';
      } else {
        TENANT_USERS_MSG = '<span style="color:#b91c1c">❌ Added ' + x(r && r.email || email) + ', but the credentials email FAILED — they have no way in. Hand them this password:</span> <code style="background:#f1f5f9;padding:2px 6px;border-radius:4px">' + x((r && r.handover_password) || '') + '</code>' + (r && r.detail ? '<div style="font-size:12px;color:#b91c1c">' + x(r.detail) + '</div>' : '');
      }
      try {
        const l = await api('/admin/tenants/' + encodeURIComponent(TENANT_USER_TENANT) + '/users', { method: 'POST', body: '{}' });
        TENANT_USERS = Array.isArray(l) ? l : ((l && (l.users || l.data)) || []);
      } catch (e) {}
    } catch (e) {
      TENANT_USERS_MSG = '<span style="color:#b91c1c">' + x(e.message) + '</span>';
    }
    renderApp();
  });
  // Move an existing teammate to another role. The route refuses two cases in words — your own
  // role, and the workspace's only admin — so those refusals land in the panel instead of a toast
  // that disappears.
  document.querySelectorAll('.tu-role-sel').forEach(sel => sel.addEventListener('change', async () => {
    const uid = sel.getAttribute('data-user');
    const role = sel.value;
    const prev = sel.getAttribute('data-current') || '';
    if (!uid || role === prev) return;
    sel.disabled = true;
    try {
      const r = await api('/admin/users/' + encodeURIComponent(uid) + '/role', { method: 'POST', body: JSON.stringify({ role }) });
      TENANT_USERS_MSG = '<span style="color:#15803d">✅ ' + x((r && r.email) || 'That teammate') + ' is now ' + x(roleLabel((r && r.role) || role)) + (r && r.sessions_revoked ? ' — their open sessions are ended, so ask them to sign in again and they will have the new role.' : '.') + '</span>';
      try {
        const l = await api('/admin/tenants/' + encodeURIComponent(TENANT_USER_TENANT) + '/users', { method: 'POST', body: '{}' });
        TENANT_USERS = Array.isArray(l) ? l : ((l && (l.users || l.data)) || []);
      } catch (e) {}
    } catch (e) {
      sel.value = prev;
      sel.disabled = false;
      TENANT_USERS_MSG = '<span style="color:#b91c1c">' + x((e && e.message) || 'Could not change that role') + '</span>';
    }
    renderApp();
  }));
  // Re-issue a login (2026-11-04). The pane lists every teammate and can correct a role or remove
  // one, but when the credentials mail never arrived the operator's only remedy was to delete the
  // account and mint it again - which throws away every lead and ticket attached to that user id.
  // The route mints a new password and mails it through the SAME credentials mailer the two create
  // doors use; a reserved test address is withheld, so the password comes back for handing over.
  document.querySelectorAll('.tu-resend').forEach(btn => btn.addEventListener('click', async () => {
    const uid = btn.getAttribute('data-user'), mail = btn.getAttribute('data-email') || 'that teammate';
    if (!uid) return;
    if (!confirm('Email ' + mail + ' a fresh password? Their current password stops working immediately.')) return;
    btn.disabled = true;
    try {
      const r = await api('/admin/users/' + encodeURIComponent(uid) + '/resend-credentials', { method: 'POST', body: '{}' });
      if (r && r.credentials_emailed) {
        TENANT_USERS_MSG = '<span style="color:#15803d">\u2705 New login details were emailed to ' + x(mail) + '.</span>';
      } else if (r && r.withheld) {
        TENANT_USERS_MSG = '<span style="color:#b45309">\u26d4 Nothing was emailed (' + x(mail) + ' is a reserved test address). Hand them this password:</span> <code style="background:#f1f5f9;padding:2px 6px;border-radius:4px">' + x(r.handover_password || '') + '</code>';
      } else {
        TENANT_USERS_MSG = '<span style="color:#b91c1c">\u274c The credentials email FAILED for ' + x(mail) + ' - hand them this password:</span> <code style="background:#f1f5f9;padding:2px 6px;border-radius:4px">' + x((r && r.handover_password) || '') + '</code>' + (r && r.detail ? '<div style="font-size:12px;color:#b91c1c">' + x(r.detail) + '</div>' : '');
      }
    } catch (e) {
      TENANT_USERS_MSG = '<span style="color:#b91c1c">' + x((e && e.message) || 'Could not re-issue that login') + '</span>';
    }
    btn.disabled = false;
    renderApp();
  }));
  // Remove a teammate (2026-10-23). The pane could add one and move a role but never take one out,
  // so a duplicate invite or a departure left a working login behind. The route answers the mode:
  // a teammate with no history is deleted; one who owns leads or payouts is switched off instead,
  // and the pane says which happened rather than claiming a delete that did not occur.
  document.querySelectorAll('.tu-remove').forEach(btn => btn.addEventListener('click', async () => {
    const uid = btn.getAttribute('data-user'), mail = btn.getAttribute('data-email') || 'that teammate';
    if (!uid) return;
    if (!confirm('Remove ' + mail + ' from this workspace? They will no longer be able to sign in.')) return;
    btn.disabled = true;
    try {
      const r = await api('/admin/users/' + encodeURIComponent(uid), { method: 'DELETE' });
      TENANT_USERS_MSG = (r && r.deactivated)
        ? '<span style="color:#b45309">🔒 ' + x(mail) + ' still owns leads or payouts, so their record was kept and their sign-in is switched off.</span>'
        : '<span style="color:#15803d">✅ ' + x(mail) + ' was removed from this workspace.</span>';
      try {
        const l = await api('/admin/tenants/' + encodeURIComponent(TENANT_USER_TENANT) + '/users', { method: 'POST', body: '{}' });
        TENANT_USERS = Array.isArray(l) ? l : ((l && (l.users || l.data)) || []);
      } catch (e) {}
    } catch (e) {
      TENANT_USERS_MSG = '<span style="color:#b91c1c">' + x((e && e.message) || 'Could not remove that teammate') + '</span>';
    }
    renderApp();
  }));
  sync();
}

async function showExactEmail() {
  /* The sketch on this card is drawn by the browser, so it can drift from the server's renderer.
     This asks the backend for the REAL bytes its mail path would emit for this account
     (GET /settings/branding/preview-body) and shows them in place. Nothing is mailed: the answer
     carries sent:false, and the recipient is always the caller, so it is not a relay. */
  const btn = document.getElementById('brand-exact');
  const wrap = document.getElementById('brand-exact-wrap');
  const frame = document.getElementById('brand-exact-frame');
  const subj = document.getElementById('brand-exact-subject');
  const msg = document.getElementById('brand-preview-msg');
  if (btn) btn.disabled = true;
  if (msg) { msg.style.color = '#64748b'; msg.textContent = 'Rendering the exact email…'; }
  try {
    const res = await fetch(API_BASE + '/settings/branding/preview-body', {
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}
    });
    if (res.status === 401) { clearSession(); window.location.href = '/login'; return; }
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(body.message || (typeof body.error === 'string' ? body.error : '') || ('Error ' + res.status));
    const esc = s => String(s || '').replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
    if (subj) subj.textContent = 'Subject: ' + (body.subject || '');
    if (frame) frame.srcdoc = body.html
      || ('<pre style="font:13px/1.5 -apple-system,Segoe UI,Roboto,sans-serif;white-space:pre-wrap;padding:16px;color:#111827">' + esc(body.text) + '</pre>');
    if (wrap) wrap.style.display = 'block';
    if (msg) {
      msg.style.color = body.logo_is_own ? '#16a34a' : '#64748b';
      msg.textContent = body.logo_is_own
        ? 'This is the exact mail, with YOUR logo and name at the top of it.'
        : (body.branded
          ? 'This is the exact mail. Your branding has no logo yet, so the header carries the FunnelSwift wordmark.'
          : 'This is the exact mail with nothing branded yet — it carries the FunnelSwift identity.');
    }
  } catch (e) {
    if (msg) { msg.style.color = '#dc2626'; msg.textContent = 'Could not render the exact email: ' + e.message; }
  } finally { if (btn) btn.disabled = false; }
}
