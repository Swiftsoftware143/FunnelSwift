"use strict";

window._startUpgrade = async function (slug) {
  if (!slug) return;
  try {
    // The term travels with the press; the till prices the sale from the plan row (annual_price for
    // a year), so nothing here sets a price the server would trust.
    const r = await api('/checkout/create', { method: 'POST', body: JSON.stringify({ plan_slug: slug, billing_cycle: PLAN_TERM === 'year' ? 'year' : 'month' }) });
    const url = r && (r.url || r.checkout_url || (r.session && r.session.url));
    if (url) { window.location.href = url; return; }
    /* NO PAYMENT LINK IS THE ANSWER for a $0 tier: the server has already moved the workspace and
       says so in its own sentence. Painting "no payment link came back" as an ERROR over a switch
       that succeeded was the original miss — branch on the server's sentence, then refresh. */
    if (r && r.message) {
      showToast(r.message, 'info', false);
      await loadUser();
      renderApp();
      return;
    }
    showToast('Checkout was created but no payment link came back — nothing was charged. Please contact support.', 'error', false);
  } catch (e) {
    const msg = String((e && e.message) || '');
    const code = String((e && e.code) || '');
    if (msg === '402') return;                 // api() already toasted the plan limit
    /* kanban cron-2026-10-30 — MEASURED on admin.funnelswift.net (free workspace, "Request plan"):
       the server answered 503 {error:"payment_provider_not_configured", message:"No charge was made —
       nothing was sent to a payment provider… your request has been passed to the team that runs it…"},
       and this catch fired the GENERIC arm, painting a red toast "Could not start checkout: <that whole
       sentence> — nothing was charged." — an ERROR frame plus a duplicated "nothing was charged" for a
       state the Plans card on the same screen already explains ("Card payment is not switched on for
       this installation yet…"). The old match read the human prose for /payment_provider/, but the prose
       says "No charge was made". Branch on the CODE the server sent and paint the server's own
       buyer-first sentence as information, verbatim. */
    if (code === 'payment_provider_not_configured' || /payment_provider_not_configured|no active payment provider/i.test(msg)) {
      showToast(msg, 'info', false);
    } else {
      showToast('Could not start checkout: ' + msg + ' — nothing was charged.', 'error', false);
    }
  }
};
/* A $0 TIER IS A REAL DESTINATION, not a dead label (measured live 2026-11-15 on
   admin.funnelswift.net). The plan gate refuses a Kinetic card on Capture Free with "Cards is not
   included in Capture Free. The Kinetic Free plan includes it \u2014 open Upgrade to switch to it."
   The Plans screen listed Kinetic Free and rendered it as the TEXT "Free plan" with nothing to
   press, so the instruction the customer had just been given ended at a dead end. The route it
   needs already existed: POST /checkout/create moves a $0 workspace between two $0 tiers, charges
   nothing and answers the server's own sentence (measured 200: "You are now on the Kinetic Free
   plan. Nothing was charged \u2014 a plan that costs nothing needs no payment provider."). This is
   the press that reaches it, and it re-reads the session so the plan badge follows immediately. */
window._switchFreePlan = async function (slug) {
  if (!slug) return;
  try {
    const r = await api('/checkout/create', { method: 'POST', body: JSON.stringify({ plan_slug: slug }) });
    // A free switch answers with a sentence and NO payment link — that answer IS the success.
    const said = (r && r.message) ? r.message : ('You are now on the ' + slug + ' plan. Nothing was charged.');
    showToast(said, 'info', false);
    await loadUser();
    renderApp();
  } catch (e) {
    showToast(String((e && e.message) || 'Could not switch plan'), 'error', false);
  }
};
// The term switch's click handler. Inline on* attributes compile in GLOBAL scope and cannot see a
// module binding, which is why every control here goes through a `window._*` entry point.
window._setPlanTerm = function (t) {
  PLAN_TERM = (t === 'year') ? 'year' : 'month';
  renderApp();
};

// ───────────────────────────────────────────────────────────────────────────────────────────────

// Purchase requests, the missing half: the card above told the operator to "switch the workspace to
// the plan they asked for" and gave him no control to do it — on an install with no payment provider
// that sentence was the ONLY way a paying customer could get the plan they asked for, so the promise
// had no button behind it. This assigns the plan through the route that already exists
// (`POST /api/v1/tenants/:id/plan` → `set_active_plan`, the sole writer of the active subscription)
// and then re-renders, where the row reads back `plan_applied` from the server and shows as Applied.
window._applyRequestedPlan = async function (reqId, tenantId, slug) {
  if (!tenantId || !slug) { showToast('This request has no workspace recorded — nothing changed.', 'error', false); return; }
  try {
    const raw = await api('/plans');
    const list = Array.isArray(raw) ? raw : ((raw && (raw.plans || raw.data)) || []);
    const plan = list.find(p => String(p.slug) === String(slug));
    if (!plan) { showToast('That plan is no longer offered on this install — nothing changed.', 'error', false); return; }
    if (!confirm('Put this workspace on the ' + (plan.name || slug) + ' plan?\n\nThis assigns the plan by hand: nothing is charged here, and the customer sees it on their dashboard immediately.')) return;
    await api('/tenants/' + encodeURIComponent(tenantId) + '/plan', { method: 'POST', body: JSON.stringify({ plan_id: plan.id }) });
    showToast('Plan assigned — the workspace is now on ' + (plan.name || slug) + '.', 'success', false);
    renderApp();
  } catch (e) {
    showToast('Could not assign the plan: ' + ((e && e.message) || e) + ' — nothing changed.', 'error', false);
  }
};

// Withdraw the customer's OWN open ask. One write path: `DELETE /api/v1/plan-requests/:id`, the
// same route the app-root console calls, so the two screens cannot disagree. The server refuses a
// `done`/`declined` ask with 409 and a sentence, which is shown as-is (rewriting an answer is not a
// customer action); every other failure says plainly that nothing changed.
window._withdrawPlanRequest = async function (id) {
  if (!id) return;
  if (!confirm('Withdraw this plan request?\n\nNothing has been charged, and you can ask again later.')) return;
  try {
    await api('/plan-requests/' + encodeURIComponent(id), { method: 'DELETE' });
    showToast('Request withdrawn — nothing is pending on your side.', 'success', false);
    renderApp();
  } catch (e) {
    showToast(String((e && e.message) || 'Could not withdraw the request'), 'error', false);
  }
};
// WHICH TERM THE BUYER IS SHOPPING (2026-11-12). This screen priced every tier from
// `plans.price` and pressed Buy with no `billing_cycle`, while the public pricing page sells
// each paid tier with a yearly figure ("$9/month or $89 a year") and the till has priced the
// yearly term from `plans.annual_price` since 2026-10-24. So from this screen the annual deal
// the site advertises could not be bought at all.
let PLAN_TERM = 'month';
// SHOW OUR OWN PURCHASE ATTEMPTS (2026-11-27). The queue applies the fleet's own "not a customer"
// predicate (probe harness tag + fleet-identity addresses), so the owner's clicking no longer buries
// a real customer asking to buy — but nothing is hidden for good: this flag asks the server to fold
// them back in, and every such row is badged "our test" so it cannot be mistaken for a sale.
let PREQ_SHOW_OWN = false;
window._showOwnPurchaseAttempts = function () { PREQ_SHOW_OWN = true; renderApp(); };
window._hideOwnPurchaseAttempts = function () { PREQ_SHOW_OWN = false; renderApp(); };

async function renderPlans() {
  let plans = [];
  try { plans = await api('/plans'); } catch(e) { plans = []; }
  if (!Array.isArray(plans)) plans = plans.data || plans.plans || [];
  const _paid = plans.filter(p => Number(p.price) > 0 && !planIsCurrent(p));
  const _target = _paid.length ? _paid[0] : null;
  // CAN THIS INSTALL TAKE PAYMENT, BEFORE WE INVITE A PURCHASE (2026-10-30). The backend has
  // answered this at GET /api/v1/checkout/status since 2026-10-25 — the route existed with no UI in
  // THIS console, so the panel still offered an Upgrade that POST /checkout/create can only refuse
  // with 503 payment_provider_not_configured (measured live: five such refusals in two minutes on
  // 2026-10-30 00:42-00:44Z). Ask first; when payment is off, the button files a request instead of
  // pretending a checkout is about to open. A failed ask is not fatal: the card behaves as before.
  let _pay = null;
  try { _pay = await api('/checkout/status'); } catch (e) { _pay = null; }
  const _payOff = !!(_pay && (_pay.upgrade_path ? _pay.upgrade_path === 'request' : _pay.configured === false));
  /* A PLAN CAN CARRY ITS OWN PAYMENT PAGE (2026-11-18). `plans.purchase_url` is a hosted payment
     page the operator pastes in (a Stripe Payment Link, a PayPal button); POST /checkout/create
     hands the buyer straight to it with NO provider key, so `configured === false` is not the
     answer for that row. The buyer console learned this on 2026-11-16 and this panel did not, so
     the panel said "Request plan" for a plan that could be paid for and filed an ask instead of
     taking the money. Sellable = THIS plan has a link, or a PROVIDER is connected (which can charge
     any plan). A link on a sibling plan is not permission to offer this one: `upgrade_path:
     "payment_link"` describes the install, not the row. */
  const _planSellable = (p) => {
    if (String((p && p.purchase_url) || '').trim()) return true;      // this plan carries its own page
    const up = _pay && (_pay.upgrade_path || (_pay.configured ? 'checkout' : 'request'));
    return up === 'checkout';                                         // a provider can charge any plan
  };
  // YEARLY TERM. `_yearAny` gates the switch: an install whose catalogue carries no yearly price
  // keeps exactly today's screen. A tier with no yearly price is named "monthly only" rather than
  // sold at the monthly rate under a yearly badge.
  const _yearAny = plans.some(p => Number(p.annual_price || 0) > 0);
  const _term = (PLAN_TERM === 'year' && _yearAny) ? 'year' : 'month';
  const _priceCell = (p) => {
    if (!(Number(p.price) > 0)) return 'Free';
    if (_term === 'year' && Number(p.annual_price) > 0) return formatCurrency(p.annual_price) + '/year';
    return formatCurrency(p.price) + '/month';
  };
  const _termCell = (p) => {
    if (isSuperAdmin()) return String(p.billing_cycle || 'month');
    if (_term === 'year') return Number(p.annual_price) > 0 ? 'year' : 'monthly only';
    return 'month';
  };

  // Purchase requests — workspaces that pressed Upgrade while no payment provider was configured.
  // `POST /api/v1/checkout/create` records each one (status `provider_missing`) and tells the
  // customer it "has been recorded for the platform team, who can activate this plan by hand".
  // Until this card nothing in the console read those rows, so the promise had no screen behind it.
  // PLATFORM-ONLY QUEUE, GATED (2026-10-27). This fetch used to run for EVERY caller, so a
  // customer opening Plans fired a request the token can never be allowed to make — measured live
  // on a fresh signup: `403 /api/v1/admin/checkout-requests` in the console on every visit, and a
  // block of operator prose they could not use. Gate it on the operator role.
  let preq = [], preqHidden = 0;
  if (isSuperAdmin()) {
    try {
      const r = await api('/admin/checkout-requests?limit=50' + (PREQ_SHOW_OWN ? '&include_probe=1' : ''));
      preq = (r && r.requests) || [];
      preqHidden = Number((r && r.hidden_test) || 0);
    } catch(e) { preq = []; preqHidden = 0; }
  }
  // THE CUSTOMER'S OWN ASKS (2026-10-27). `GET /api/v1/plan-requests` (list_mine) and its withdraw
  // twin `DELETE /api/v1/plan-requests/:id` shipped for the app-root console but had no control in
  // THIS console, so the panel David calls "the panel" showed a customer the plan cards and nothing
  // about the ask they had already filed — a backend route with no UI. Same rows, same vocabulary
  // and the same one write path as the app-root card, so the two screens cannot disagree.
  let mine = [];
  // HOW TO PAY (2026-11-16): the operator's own payment details come back with the list, so a
  // customer with an open ask sees where to send the money without waiting for a reply. Empty =
  // nothing is shown, exactly as before.
  let payHow = '';
  if (!isSuperAdmin()) {
    try { const r = await api('/plan-requests'); mine = (r && r.requests) || []; payHow = (r && r.payment_instructions) || ''; } catch(e) { mine = []; payHow = ''; }
  }

  // PLANS NOBODY CAN BUY (cron 2026-11-17). Every row below already carries its own "no payment
  // link — cannot be bought yet" note, but a per-row note is easy to scroll past: measured live on
  // this install, FOUR paid plans are on sale and NONE of them carries a payment page, so the
  // operator's catalogue looked healthy while not one plan could take money. This is the same
  // summary the MissedCall console carries (its cron fix, 2026-11-17), stated once above the table
  // with the count and the way out. It is a READ of the rows already loaded — no extra request.
  const _onSale = plans.filter(p => Number(p.price) > 0 && p.is_active !== false);
  const _unbuyable = _onSale.filter(p => !String(p.purchase_url || '').trim());
  window._unbuyablePlans = _unbuyable.length;
  let _tOff = false;
  if (_target) _tOff = !_planSellable(_target);

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Plans</h1>
      ${isSuperAdmin() ? `<button class="btn btn-primary btn-sm" id="add-plan-btn">+ Add Plan</button>` : ''}
    </div>
    ${(isSuperAdmin() && _unbuyable.length) ? `<div data-unbuyable-summary="1" style="border-left:4px solid #b45309;background:#fffbeb;padding:12px 14px;margin:0 0 16px">
      <div style="font-weight:700;font-size:14px;color:#92400e">${_unbuyable.length} of ${_onSale.length} plan${_onSale.length === 1 ? '' : 's'} on sale cannot be bought — no payment page</div>
      <div style="font-size:13px;color:#475569;margin-top:2px">A customer can pick ${_unbuyable.length === 1 ? 'this plan' : 'these plans'} (${_unbuyable.map(p => x(p.name)).join(', ')}) but there is nowhere to send the money, so the buyer is asked to request ${_unbuyable.length === 1 ? 'it' : 'them'} instead of paying. Open each one in Edit and paste the checkout address your payment provider gives you for that price — the row turns green and the plan can be sold the same minute.</div>
    </div>` : ''}
    ${(!isSuperAdmin() && _yearAny) ? `<div class="card" id="plan-term-switch" style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
      <span style="font-size:14px;font-weight:600;color:var(--muted)">Pay:</span>
      <button class="btn btn-xs ${_term === 'month' ? 'btn-primary' : 'btn-secondary'}" data-plan-term="month" onclick="window._setPlanTerm('month')">Monthly</button>
      <button class="btn btn-xs ${_term === 'year' ? 'btn-primary' : 'btn-secondary'}" data-plan-term="year" onclick="window._setPlanTerm('year')">Yearly — 2 months free</button>
      <span style="font-size:12px;color:var(--muted)">${_term === 'year' ? 'Prices below are for a whole year. A tier with no yearly price is sold monthly only.' : 'Prices below are per month.'}</span>
    </div>` : ''}
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Price</th><th>Billing</th><th>Cards</th><th>Leads</th><th>Team</th><th>Features</th><th>Actions</th></tr></thead>
      <tbody>${plans.map(p=>`<tr>
        <td><strong>${x(p.name)}</strong><div style="font-size:11px;color:var(--muted)">${x(p.slug)}</div>${p.purchase_url?'<div style="font-size:11px;color:#15803d;margin-top:2px">💳 hosted payment link</div>':(p.price>0?'<div style="font-size:11px;color:#92400e;margin-top:2px" title="A paid plan needs a way to be paid: open Edit and paste the checkout address your payment provider gives you for this price. Until then a buyer who picks it asks the team instead of paying.">⚠ no payment link — cannot be bought yet</div>':'')}</td>
        <td>${_priceCell(p)}</td>
        <td><span class="badge badge-blue">${x(_termCell(p))}</span></td>
        <td>${fmtPlanLimit(p.max_cards)}</td>
        <td>${fmtPlanLimit(p.max_leads)}</td>
        <td>${fmtPlanLimit(p.max_team_members)}</td>
        <td>
          ${p.has_webhooks?'<span class="badge badge-green">Webhooks</span> ':''}
          ${p.has_analytics?'<span class="badge badge-blue">Analytics</span> ':''}
          ${p.has_import_export?'<span class="badge badge-yellow">Import/Export</span>':''}
        </td>
        <td>${
          isSuperAdmin()
            ? `<button class="btn btn-secondary btn-xs" onclick="window._editPlan('${p.id}')">Edit</button>`
            : (planIsCurrent(p)
                ? `<span class="badge badge-blue">Current plan</span>`
                : (Number(p.price) > 0
                    ? (!_planSellable(p)
                        ? `<button class="btn btn-secondary btn-xs" data-upgrade-plan="${x(p.slug)}" title="This plan has no payment page yet. Pressing this records your request for the team that runs it — nothing is charged." onclick="window._startUpgrade('${x(p.slug)}')">Request plan</button>`
                        : `<button class="btn btn-primary btn-xs" data-upgrade-plan="${x(p.slug)}" onclick="window._startUpgrade('${x(p.slug)}')">Upgrade</button>`)
                    : `<button class="btn btn-secondary btn-xs" data-switch-plan="${x(p.slug)}" title="This plan costs nothing — switching to it charges nothing." onclick="window._switchFreePlan('${x(p.slug)}')">Switch to this plan</button>`))
        }</td>
      </tr>`).join('')}</tbody>
    </table></div></div>
    ${!isSuperAdmin() && _target ? `
    <div class="card" style="text-align:center;padding:30px;background:#eef2ff;border:2px solid var(--primary);margin-top:16px">
      <div style="font-size:32px;margin-bottom:8px">🚀</div>
      <h2 style="font-size:18px;font-weight:700;margin-bottom:8px">${_tOff?'Get this plan activated':'Ready to unlock more features?'}</h2>
      <p style="font-size:14px;color:var(--muted);margin-bottom:16px">${_tOff
        ? 'This plan has no payment page yet, so it cannot be paid for here. Ask for it and the team that runs this \u2014 they switch your workspace on and tell you how to pay.'
        : 'Upgrade to a paid plan to get more cards, leads, and advanced features.'}</p>
      <button class="btn ${_tOff?'btn-secondary':'btn-primary'}" data-upgrade-plan="${x(_target.slug)}" onclick="window._startUpgrade('${x(_target.slug)}')">${_tOff?'Request '+x(_target.name):'Upgrade to '+x(_target.name)}</button>
    </div>`:''}
    ${!isSuperAdmin() && mine.length ? `
    <div class="card" style="margin-top:20px" id="my-plan-requests">
      <div style="margin-bottom:12px"><h3 style="font-size:16px;font-weight:700;margin:0">Your plan requests</h3>
      <p style="font-size:12px;color:var(--muted);margin:4px 0 0">What this workspace asked for and where it stands. Nothing has been charged. An open request can be taken back; an answered one cannot.</p></div>
      ${payHow ? `<div id="how-to-pay" style="margin:0 0 14px;padding:12px 14px;border:1px solid #bfdbfe;background:#eff6ff;border-radius:10px">
        <div style="font-weight:600;margin-bottom:6px">How to pay now</div>
        <div style="white-space:pre-wrap;font-size:13px;line-height:1.5">${x(payHow)}</div>
        <div style="font-size:12px;color:var(--muted);margin-top:8px">Quote your workspace name with the payment so it can be matched. Your plan is activated once the money arrives — nothing is taken automatically.</div>
      </div>` : ''}
      <div class="table-wrap"><table class="table">
        <thead><tr><th>When</th><th>Plan you asked for</th><th>Status</th><th>Note from our team</th><th>Action</th></tr></thead>
        <tbody>${mine.map(q => {
          const when = q.created_at ? String(q.created_at).slice(0, 10) : '—';
          const st = String(q.status || 'open');
          const label = { open: 'With our team', contacted: 'We have contacted you', closed: 'Closed — see the note from our team', done: 'Closed — see the note from our team', declined: 'Closed — see the note from our team', withdrawn: 'Withdrawn by you' }[st] || st;
          const cls = st === 'contacted' ? 'badge-blue' : ((st === 'closed' || st === 'done' || st === 'declined' || st === 'withdrawn') ? '' : 'badge-yellow');
          return `<tr data-plan-request="${x(q.id)}">
            <td style="white-space:nowrap;font-size:12px;color:var(--muted)">${x(when)}</td>
            <td><strong>${x(q.plan_name || q.plan_slug || '—')}</strong>${q.plan_slug ? `<div style="font-size:11px;color:var(--muted)">${x(q.plan_slug)}</div>` : ''}</td>
            <td><span class="badge ${cls}" data-request-state="${x(st)}">${x(label)}</span></td>
            <td style="font-size:12px;max-width:280px">${q.reply ? x(q.reply) : '<span style="color:var(--muted)">—</span>'}</td>
            <td>${(st === 'open' || st === 'contacted')
              ? `<button class="btn btn-secondary btn-xs" data-withdraw-request="${x(q.id)}" onclick="window._withdrawPlanRequest('${x(q.id)}')">Withdraw</button>`
              : '—'}</td>
          </tr>`;
        }).join('')}</tbody>
      </table></div>
    </div>`:''}
    ${(preq.length > 0 || preqHidden > 0) ? `
    <div class="card" style="margin-top:20px" id="purchase-requests">
      <div style="margin-bottom:12px"><h3 style="font-size:16px;font-weight:700;margin:0">Purchase requests</h3>
      <p style="font-size:12px;color:var(--muted);margin:4px 0 0">Workspaces that pressed Upgrade while this installation had no payment provider connected. Nothing was charged. Switch the workspace to the plan they asked for, or connect a provider under Provider Keys, and the next attempt will charge normally.</p>
      ${preqHidden > 0 || PREQ_SHOW_OWN ? `<p style="font-size:12px;color:var(--muted);margin:8px 0 0">${PREQ_SHOW_OWN
        ? `Showing every attempt, including our own testing — those rows are badged. <button class="btn btn-secondary btn-xs" onclick="window._hideOwnPurchaseAttempts()">Show customers only</button>`
        : `${preqHidden} attempt${preqHidden === 1 ? '' : 's'} from our own workspace or a test harness ${preqHidden === 1 ? 'is' : 'are'} held back — ${preqHidden === 1 ? 'it is' : 'they are'} not a customer wanting to buy. <button class="btn btn-secondary btn-xs" onclick="window._showOwnPurchaseAttempts()">Show ${preqHidden === 1 ? 'it' : 'them'}</button>`}</p>` : ''}
      </div>
      ${preq.length > 0 ? `
      <div class="table-wrap"><table class="table">
        <thead><tr><th>When</th><th>Workspace</th><th>Plan they asked for</th><th>Amount</th><th>Status</th><th>Action</th></tr></thead>
        <tbody>${preq.map(q => {
          const when = q.created_at ? new Date(q.created_at).toLocaleString() : '-';
          const label = q.status === 'provider_missing' ? 'No payment provider yet'
                      : (q.status === 'cancelled' ? 'Cancelled at checkout' : 'Checkout failed');
          const cls = q.status === 'provider_missing' ? 'badge-yellow' : 'badge-red';
          return `<tr>
            <td style="white-space:nowrap;font-size:12px;color:var(--muted)">${x(when)}</td>
            <td>${x(q.tenant_name || '—')}${q.is_test ? ' <span class="badge badge-muted">our test</span>' : ''}</td>
            <td>${q.plan_name ? `<strong>${x(q.plan_name)}</strong>` : '—'}${q.plan_slug ? `<div style="font-size:11px;color:var(--muted)">${x(q.plan_slug)}</div>` : ''}</td>
            <td>${q.amount ? formatCurrency(Number(q.amount)) : '—'}</td>
            <td><span class="badge ${cls}">${x(label)}</span></td>
            <td>${q.plan_applied
              ? `<span class="badge badge-green">Applied — workspace is on this plan</span>`
              : ((plans || []).find(p => String(p.slug) === String(q.plan_slug))
                  ? `<button class="btn btn-primary btn-xs" data-apply-request="${x(q.id)}" onclick="window._applyRequestedPlan('${x(q.id)}','${x(q.tenant_id)}','${x(q.plan_slug)}')">Apply ${x(q.plan_name || q.plan_slug)}</button>`
                  : `<span style="color:var(--muted);font-size:12px">that plan is no longer offered</span>`)}</td>
          </tr>`;
        }).join('')}</tbody>
      </table></div>` : ''}
    </div>`:''}
  </div>`;
}
function bindPlans() {
  document.getElementById('add-plan-btn')?.addEventListener('click', () => openPlanModal());
}
window._editPlan = function(id) { openPlanModal(id); };
function openPlanModal(id) {
  STATE.modalData = { id };
  STATE.modal = { title: id ? 'Edit Plan' : 'Add Plan', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  // Load plan data into modal
  setTimeout(async () => {
    let plan = {};
    if (id) { try { plan = await rowForEdit(id, null, (i) => api('/plans/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the plan'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    const f = (k, def) => plan[k] !== undefined ? plan[k] : def;
    body.innerHTML = `<form id="plan-form">
      <div class="form-row"><div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(f('name',''))}" required></div><div class="form-group"><label class="form-label">Slug</label><input aria-label="Slug" class="input" name="slug" value="${x(f('slug',''))}" required></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Price ($)</label><input aria-label="Price ($)" class="input" name="price" type="number" step="any" inputmode="decimal" value="${f('price',0)}"><div style="font-size:11px;color:var(--muted);margin-top:4px">Exactly as typed, up to 4 decimal places.</div></div><div class="form-group"><label class="form-label">Annual Price ($)</label><input aria-label="Annual Price ($)" class="input" name="annual_price" type="number" step="any" inputmode="decimal" value="${f('annual_price','')}"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Billing Cycle</label><select aria-label="Billing Cycle" class="input" name="billing_cycle"><option value="month" ${f('billing_cycle')==='month'?'selected':''}>Monthly</option><option value="year" ${f('billing_cycle')==='year'?'selected':''}>Yearly</option><option value="lifetime" ${f('billing_cycle')==='lifetime'?'selected':''}>Lifetime</option></select></div><div class="form-group"><label class="form-label">Side</label><select aria-label="Side" class="input" name="side"><option value="main" ${(f('side')==='main'||f('side')==='capture')?'selected':''}>Capture (main)</option><option value="kinetic" ${f('side')==='kinetic'?'selected':''}>Kinetic</option><option value="both" ${f('side')==='both'?'selected':''}>Both sides</option></select></div></div>
      <div class="form-group" style="margin-top:8px"><label class="form-label">Payment link (optional)</label><input aria-label="Payment link (optional)" class="input" name="purchase_url" type="url" placeholder="https://buy.stripe.com/..." value="${x(f('purchase_url','')||'')}"><div style="font-size:11px;color:var(--muted);margin-top:4px">A hosted payment page for this plan (a Stripe Payment Link, a PayPal button, anything that takes the money). With no payment provider key on this installation, pressing Upgrade sends the buyer here instead of refusing \u2014 paste one and this plan can be sold today. The plan is switched on by hand from the plan-request queue once the payment lands.</div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Max Cards</label><input aria-label="Max Cards" class="input" name="max_cards" type="number" value="${f('max_cards','')}" placeholder="Unlimited"></div><div class="form-group"><label class="form-label">Max Leads</label><input aria-label="Max Leads" class="input" name="max_leads" type="number" value="${f('max_leads','')}" placeholder="Unlimited"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Max Tags</label><input aria-label="Max Tags" class="input" name="max_tags" type="number" value="${f('max_tags','')}" placeholder="Unlimited"></div><div class="form-group"><label class="form-label">Max Forms</label><input aria-label="Max Forms" class="input" name="max_forms" type="number" value="${f('max_forms','')}" placeholder="Unlimited"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Max Team Members</label><input aria-label="Max Team Members" class="input" name="max_team_members" type="number" value="${f('max_team_members','')}" placeholder="Unlimited"></div><div class="form-group"><label class="form-label">Max Custom Domains</label><input aria-label="Max Custom Domains" class="input" name="max_custom_domains" type="number" value="${f('max_custom_domains','')}" placeholder="Unlimited"></div></div>
      <div style="font-size:11px;color:var(--muted);margin:-4px 0 8px">Team Members is how many logins this plan allows in one workspace: 1 is the owner alone, leave it blank for unlimited. The customer's own dashboard reads the same number as "Team used / allowed".</div>
      <div class="form-row"><div class="form-group"><label class="form-label">Max QR Codes</label><input aria-label="Max QR Codes" class="input" name="max_qr_codes" type="number" value="${f('max_qr_codes','')}" placeholder="Unlimited"></div><div class="form-group"><label class="form-label">Max OCR Scans</label><input aria-label="Max OCR Scans" class="input" name="max_ocr_scans" type="number" value="${f('max_ocr_scans','')}" placeholder="Unlimited"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Max Action Buttons</label><input aria-label="Max Action Buttons" class="input" name="max_action_buttons" type="number" value="${f('max_action_buttons','')}" placeholder="Unlimited"></div><div class="form-group"></div></div>
      <div style="font-size:11px;color:var(--muted);margin:-4px 0 8px">Action buttons are the call-to-action buttons on ONE card (a per-card limit, not an account total). 0 means the plan includes none, which is what the Capture tiers carry; blank means this plan sets no action-button limit at all. The customer's own plan card reads the same number.</div>
      <div style="margin-top:12px"><div class="form-label" style="margin-bottom:8px">Feature Toggles</div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px">
          ${['has_webhooks','has_dual_routing','has_mini_funnels','has_card_gating','has_remove_branding','has_white_label','has_multi_tenant','has_analytics','has_import_export'].map(k=>`<label style="display:flex;align-items:center;gap:8px;font-size:13px"><span class="toggle ${f(k)===true?'on':''}" data-toggle="${k}"></span> ${k.replace('has_','').replace(/_/g,' ').replace(/\b\w/g,l=>l.toUpperCase())}</label>`).join('')}
        </div>
      </div>
      <div style="margin-top:16px"><div class="form-label" style="margin-bottom:8px">Templates this plan may use</div>
        ${id ? `<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
          <select aria-label="Template access" class="input" id="plan-tpl-mode" style="max-width:260px">
            <option value="all">Every template</option>
            <option value="only">Only the templates I list</option>
            <option value="none">No page templates at all</option>
          </select>
          <input aria-label="Allowed template ids" class="input" id="plan-tpl-ids" style="flex:1;min-width:220px;display:none" placeholder="biz_executive, page_saas">
        </div>
        <div id="plan-tpl-note" style="font-size:11px;color:var(--muted);margin-top:4px">Loading the plan's saved template list&hellip;</div>`
        : `<div style="font-size:11px;color:var(--muted)">Save the plan first, then reopen it to limit which page templates it may use.</div>`}
      </div>
      <div style="margin-top:16px;display:flex;gap:8px;justify-content:flex-end">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Plan</button>
      </div>
    </form>`;
    document.getElementById('plan-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      // MONEY BOXES (kanban t_72e1fae7): the price and annual price are sent as the TEXT that was
      // typed, so the server parses the exact decimal. parseFloat here was the weak spot: it turned
      // the operator's digits into a binary float before the exact-decimal math ever saw them.
      let badMoney = '';
      ['price','annual_price'].forEach(k=>{
        if (data[k]===undefined) return;
        const raw = String(data[k]).trim();
        if (raw === '') { delete data[k]; return; }
        if (!/^\d+(\.\d{1,4})?$/.test(raw)) {
          badMoney = (k==='price'?'Price':'Annual price') + ' must be a number with up to 4 decimal places, for example 1234.5678';
        }
        data[k] = raw;
      });
      if (badMoney) { showToast(badMoney, 'error'); return; }
      // Whole-number limits stay numbers; they are not money.
      ['max_cards','max_leads','max_tags','max_forms','max_custom_domains','max_qr_codes','max_action_buttons','max_team_members','max_ocr_scans'].forEach(k=>{ if(data[k]!==''&&data[k]!==undefined) data[k]=parseFloat(data[k]); else delete data[k]; });
      // Feature toggles
      document.querySelectorAll('.toggle[data-toggle]').forEach(t=>{ data[t.dataset.toggle] = t.classList.contains('on'); });
      try {
        if (id) await api('/plans/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/plans', { method: 'POST', body: JSON.stringify(data) });
        // The plan's template whitelist rides its own route (PUT /admin/plans/:id/templates):
        // all -> null, none -> [], only these -> the ids typed. Saved after the plan itself so a
        // changed name/price is never lost behind a whitelist error.
        if (id && tplMode) {
          const mode = tplMode.value;
          const listed = String(tplIds && tplIds.value ? tplIds.value : '').split(',').map(s => s.trim()).filter(Boolean);
          const allowed = mode === 'all' ? null : (mode === 'none' ? [] : listed);
          await api('/admin/plans/' + id + '/templates', { method: 'PUT', body: JSON.stringify({ allowed_template_ids: allowed }) });
        }
        showToast(id?'Plan updated':'Plan created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
    // Toggle clicks
    document.querySelectorAll('.toggle[data-toggle]').forEach(t=>{ t.onclick = function(){ this.classList.toggle('on'); }; });

    // ── Templates this plan may use (`plans.allowed_template_ids`) ──
    // GET|PUT /api/v1/admin/plans/:id/templates shipped with NO screen, and the column it writes
    // was read by no gate at all: an operator could save a whitelist, read "Template list updated",
    // and every template still passed. features::allowed_templates refuses a template the plan does
    // not list now, and the catalogue badges it locked — so this is the control over it.
    const tplMode = document.getElementById('plan-tpl-mode');
    const tplIds = document.getElementById('plan-tpl-ids');
    const tplNote = document.getElementById('plan-tpl-note');
    const showTplIds = () => { if (tplIds && tplMode) tplIds.style.display = tplMode.value === 'only' ? '' : 'none'; };
    if (tplMode && id) {
      tplMode.onchange = showTplIds;
      try {
        const cur = await api('/admin/plans/' + id + '/templates');
        const rule = cur && cur.rule;
        if (rule === 'none') tplMode.value = 'none';
        else if (rule === 'specific') { tplMode.value = 'only'; tplIds.value = (cur.allowed_template_ids || []).join(', '); }
        else tplMode.value = 'all';
        showTplIds();
        if (tplNote) tplNote.textContent = rule === 'all'
          ? 'This plan may use every template its other gates allow.'
          : rule === 'none'
            ? 'No page template is available on this plan.'
            : 'Only the templates listed here are available on this plan.';
      } catch (e) {
        if (tplNote) tplNote.textContent = 'Could not read the saved template list: ' + (e.message || e) + '. Reload this plan to try again.';
      }
    }
  }, 100);
}



// ── PLAN ADMIN (operator parity) — plans · feature flags · tenant overrides · plan assignment ──
async function renderPlanAdmin() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;
  let plans = [], tenants = [];
  try { const r = await api('/admin/plans'); plans = r.plans || r.data || (Array.isArray(r) ? r : []); } catch (e) { plans = []; }
  try { const t = await api('/tenants?include_portfolio=1'); tenants = Array.isArray(t) ? t : (t.tenants || t.data || []); } catch (e) { tenants = []; }
  STATE.data.planAdminPlans = plans;
  STATE.data.planAdminTenants = tenants;
  // Disambiguate the tenant picker (2026-11-02): four live workspaces are all named
  // "My Workspace", so the operator's plan-assignment and per-tenant override pickers
  // showed four identical options and a plan/override could land on the wrong workspace.
  // Only repeated names get the owner (or slug) appended, so unique names stay short.
  const nameCounts = {};
  tenants.forEach(t => { const n = t.name || t.email || t.id; nameCounts[n] = (nameCounts[n] || 0) + 1; });
  const tenantOpts = tenants.map(t => {
    const nm = t.name || t.email || t.id;
    const who = (nameCounts[nm] > 1 && (t.owner_email || t.slug)) ? ' · ' + x(t.owner_email || t.slug) : '';
    return `<option value="${x(t.id)}">${x(nm)}${who}${t.plan_name ? ' — ' + x(t.plan_name) : ''}</option>`;
  }).join('');
  // PLANS NOBODY CAN BUY (cron 2026-11-17). This is the screen that carries the Edit controls and
  // the "Check payment pages" button, so it is where the operator must be told the count: measured
  // live on this install, four paid plans are on sale and NONE carries a payment page, so not one
  // plan could take money while the catalogue looked healthy. The same figure is what the check
  // now names when it opened nothing (it reads window._unbuyablePlans).
  const _onSale = plans.filter(p => Number(p.price) > 0 && p.is_active !== false);
  const _unbuyable = _onSale.filter(p => !String(p.purchase_url || '').trim());
  window._unbuyablePlans = _unbuyable.length;
  // HOW A BUYER CAN PAY BY HAND (2026-11-20). A plan with no payment page is not the only thing that
  // decides whether money can be taken: the operator's own WRITTEN payment instructions are shown to
  // every buyer who asks — on the pricing page and on their own plan screen — and they need no
  // payment provider at all. Measured live on this install: 4 of 4 paid plans carry no page, no
  // provider is connected, and no instructions are written, so a buyer who pressed Upgrade had
  // nowhere to send the money and this screen said nothing about the third missing piece.
  // One-shot read; a FAILED read stays null, so "I could not check" never renders as "not set".
  if (STATE.payWords === undefined) {
    STATE.payWords = null;
    api('/admin/platform-settings').then(r => {
      STATE.payWords = (r && r.settings && typeof r.settings.payment_instructions === 'string')
        ? r.settings.payment_instructions.trim() : '';
      renderApp();
    }).catch(() => { STATE.payWords = null; });
  }
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <div><h1 style="font-size:22px;font-weight:700">🎚️ Plans &amp; Features</h1>
      <p style="font-size:13px;color:var(--muted)">Operator control: plan catalogue, feature flags, per-tenant feature overrides, plan assignment.</p></div>
      <div style="display:flex;gap:8px;flex-wrap:wrap">
        <button class="btn btn-secondary btn-sm" id="planadmin-check-pay-pages" title="Open every plan's stored payment page right now and put the verdict on the plan it belongs to. Read-only.">🔗 Check payment pages</button>
        <button class="btn btn-secondary btn-sm" id="planadmin-reload">↻ Reload</button>
      </div>
    </div>
    <div class="card">
      <!-- route: GET /api/v1/admin/plans -->
      <div class="card-header"><div><div class="card-title">Plan catalogue</div><div class="card-subtitle">Every plan this app offers, with its price, lead and tag caps, and its feature flags.</div></div></div>
      <div id="planadmin-pay-check"></div>
      ${_unbuyable.length ? `<div data-unbuyable-summary="1" style="border-left:4px solid #b45309;background:#fffbeb;padding:12px 14px;margin:12px 0 16px">
        <div style="font-weight:700;font-size:14px;color:#92400e">${_unbuyable.length} of ${_onSale.length} plan${_onSale.length === 1 ? '' : 's'} on sale cannot be bought — no payment page</div>
        <div style="font-size:13px;color:#475569;margin-top:2px">A customer can pick ${_unbuyable.length === 1 ? 'this plan' : 'these plans'} (${_unbuyable.map(p => x(p.name)).join(', ')}) but there is nowhere to send the money, so the buyer asks for ${_unbuyable.length === 1 ? 'it' : 'them'} instead of paying. Press Edit Features on each row below and paste the checkout address your payment provider gives you for that price.</div>
        ${(STATE.payWords !== null) ? (STATE.payWords
          ? `<div data-hand-pay="written" style="font-size:13px;color:#475569;margin-top:6px">Your written payment instructions are published to every buyer who asks — on your pricing page and on their own plan screen — so you can take the money by hand while no plan carries a payment page.</div>`
          : `<div data-hand-pay="missing" style="font-size:13px;color:#991b1b;margin-top:6px">You have not written how customers pay either, so a buyer who asks has nowhere to send the money. <button class="btn btn-secondary btn-xs" data-write-pay-words="1" onclick="window._navTo('settings')">Write how customers pay</button> — the words go on your pricing page and on the buyer's plan screen, and no payment provider is needed.</div>`) : ''}
      </div>` : ''}
      <div class="table-wrap"><table class="table" id="planadmin-plans-table">
        <thead><tr><th>Name</th><th>Slug</th><th>Price</th><th>Max Leads</th><th>Max Tags</th><th>Workspaces</th><th>Provider</th><th>Features</th><th>Actions</th></tr></thead>
        <tbody>${plans.length ? plans.map(p => {
          /* A plan a workspace is ON cannot be deleted, and the app refuses it with a sentence that
             names the count (DELETE /api/v1/admin/plans/:id, ON DELETE NO ACTION on
             tenant_plan_subscriptions.plan_id). Until 2026-11-15 that route had NO control in any
             shipped shell — a backend door with no UI — so the only way to retire a plan was to
             curl it. The count now rides GET /admin/plans, so this screen says WHY before the
             click instead of surfacing a refusal afterwards. */
          const held = Number(p.tenant_count || 0);
          return `<tr data-plan-row="${x(p.id)}">
          <td><strong>${x(p.name)}</strong>${p.is_active === false ? ' <span class="badge badge-yellow" title="Hidden from the catalogue: new customers are not offered this plan. Workspaces already on it keep it, with its limits and features.">hidden</span>' : ''}</td>
          <td><code>${x(p.slug)}</code></td>
          <td>${formatCurrency(p.price)}</td>
          <td>${fmtPlanLimit(p.max_leads)}</td>
          <td>${fmtPlanLimit(p.max_tags)}</td>
          <td>${held ? `<span class="badge badge-blue" title="A workspace on this plan pins it, so it cannot be deleted. Move them to another plan first, or press Hide to stop offering it to new customers.">${held}</span>` : `<span style="color:var(--muted)">none</span>`}</td>
          <td>${p.payment_provider ? `<span class="badge badge-blue">${x(p.payment_provider)}</span>` : '-'}</td>
          <td>${featSummary(p.features)}</td>
          <td style="white-space:nowrap"><button class="btn btn-secondary btn-xs" data-plan-edit="${x(p.id)}">Edit Features</button>
            ${held
              ? `<button class="btn btn-secondary btn-xs" disabled title="${x(p.name)} is still the plan on ${held} workspace${held === 1 ? '' : 's'} — move them to another plan first, or press Hide to stop offering it to new customers.">Delete</button>`
              : `<button class="btn btn-danger btn-xs" data-plan-delete="${x(p.id)}" data-plan-name="${x(p.name)}">Delete</button>`}
            ${p.is_active === false
              ? `<button class="btn btn-secondary btn-xs" data-plan-listing="${x(p.id)}" data-listing="true" title="Offer ${x(p.name)} to new customers again.">Show</button>`
              : `<button class="btn btn-secondary btn-xs" data-plan-listing="${x(p.id)}" data-listing="false" title="Stop offering ${x(p.name)} to new customers. Nothing is deleted — workspaces already on it keep it, with its limits and features.">Hide</button>`}</td>
        </tr>`;
        }).join('') : `<tr><td colspan="9">No plans returned</td></tr>`}</tbody>
      </table></div>
    </div>
    <div class="card">
      <div class="card-header">
        <div><div class="card-title">Feature registry — every gated key × every plan</div>
        <!-- routes: GET /api/v1/admin/plans/registry · PUT /api/v1/admin/plans/entitlement -->
        <div class="card-subtitle">Every gated feature against every plan — click a cell to turn it on or off.</div></div>
        <button class="btn btn-primary btn-sm" id="planadmin-grant-top">Grant everything to the top tier</button>
      </div>
      <div id="planadmin-registry"><div class="empty" style="padding:14px"><div class="desc">Loading the registry…</div></div></div>
    </div>
    <div class="card">
      <div class="card-title">Assign plan to tenant</div>
      <!-- route: POST /api/v1/admin/plans/assign -->
      <div class="card-subtitle">Move a tenant onto a plan.</div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px">
        <select id="planadmin-assign-tenant" class="input" aria-label="Workspace to move onto a new plan" style="min-width:260px"><option value="">— select tenant —</option>${tenantOpts}</select>
        <select id="planadmin-assign-plan" class="input" aria-label="Plan to assign" style="min-width:200px"><option value="">— select plan —</option>${plans.map(p => `<option value="${x(p.id)}">${x(p.name)} — ${formatCurrency(p.price)}</option>`).join('')}</select>
        <button class="btn btn-primary btn-sm" id="planadmin-assign-btn">Assign Plan</button>
      </div>
      <div id="planadmin-assign-msg" style="font-size:12px;color:var(--muted);margin-top:8px"></div>
    </div>
    <div class="card">
      <div class="card-title">Tenant feature override</div>
      <!-- routes: GET|POST /api/v1/admin/tenants/:id/feature-override(s) -->
      <div class="card-subtitle">Override one feature for a single tenant.</div>
      <p style="font-size:13px;color:var(--muted);margin:8px 0 0">Override <strong>one</strong> feature for a single tenant. This is the highest-precedence lever: it wins over the plan's own number for this tenant only (tenant override &gt; plan row &gt; plan column). For a limit key use <code>-1</code> unlimited, <code>0</code> disabled, <code>&gt;0</code> capped. For a boolean key use <code>1</code> on, <code>0</code> off. Leave the value blank to <strong>clear</strong> the override so the plan decides again. The key must be one the gates read — a retired or unknown name is refused (400), like the matrix above.</p>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px">
        <select id="planadmin-ov-tenant" class="input" aria-label="Workspace to override a feature for" style="min-width:260px"><option value="">— select tenant —</option>${tenantOpts}</select>
        <input id="planadmin-ov-key" class="input" aria-label="Feature key to override (for example max_leads)" placeholder="feature_key (e.g. max_leads)" style="min-width:220px">
        <input id="planadmin-ov-val" class="input" type="number" aria-label="Feature limit for this workspace (leave blank to clear the override)" placeholder="limit_value (blank = clear)" style="width:220px">
        <button class="btn btn-primary btn-sm" id="planadmin-ov-save">Set / Clear Override</button>
        <button class="btn btn-secondary btn-sm" id="planadmin-ov-load">Load Existing</button>
      </div>
      <div id="planadmin-ov-out" style="margin-top:12px;font-size:13px"></div>
      <div id="planadmin-ov-msg" style="font-size:12px;color:var(--muted);margin-top:8px"></div>
    </div>
  </div>`;
}

function bindPlanAdmin() {
  const rl = $('planadmin-reload'); if (rl) rl.onclick = () => renderView();
  /* RE-OPEN EVERY STORED PAYMENT PAGE (2026-11-13). A plan's payment link is proven once, when it is
     pasted; nothing looked again, so a page the provider retired left the plan reading sellable while
     a buyer pressed Upgrade onto a dead page — exactly what happened to this fleet's CRM. This asks
     the question again and prints the verdict per plan. It is a READ of remote pages: it writes
     nothing, so it is safe to press at any time. */
  const cpp = $('planadmin-check-pay-pages');
  if (cpp) cpp.onclick = async () => {
    const out = $('planadmin-pay-check');
    cpp.disabled = true;
    if (out) out.innerHTML = '<div style="padding:12px 0;font-size:13px;color:var(--muted)">Opening every stored payment page…</div>';
    try {
      const r = await api('/admin/plans/payment-pages/check', { method: 'POST', body: '{}' });
      const rows = (r && r.plans) || [];
      // A CHECK THAT OPENED NOTHING IS NOT GOOD NEWS WHEN NOTHING IS STORED (cron 2026-11-17).
      // The server's "nothing to open" and this title used to be the whole answer while the table
      // above listed plans nobody can buy; it read like a clean bill of health. Say the count the
      // Plans screen already computed, and say what to do.
      const _gap = Number(window._unbuyablePlans || 0);
      const _opened = Number((r && r.checked) || 0);
      const _title = (r && r.dead) ? 'At least one payment page is dead'
        : (_opened ? 'Every stored payment page opened'
        : (_gap ? (_gap + ' plan' + (_gap === 1 ? ' is' : 's are') + ' on sale with no payment page — nobody can buy ' + (_gap === 1 ? 'it' : 'them') + ' yet')
        : 'No plan has a payment page yet'));
      const _note = String((r && r.note) || '') + ((!(_opened) && _gap) ? ' Open each of the ' + _gap + ' plan' + (_gap === 1 ? '' : 's') + ' in Edit and paste the checkout address your payment provider gives you — until then a buyer who picks one asks the team instead of paying.' : '');
      const badge = (s) => s === 'ok' ? '<span class="badge badge-green">opens</span>'
        : s === 'dead' ? '<span class="badge badge-red">dead page</span>'
        : s === 'not_https' ? '<span class="badge badge-red">not https</span>'
        : s === 'needs_browser' ? '<span class="badge badge-yellow">could not check</span>'
        : '<span class="badge badge-yellow">unreachable</span>';
      const body = rows.length
        ? '<div class="table-wrap"><table class="table"><thead><tr><th>Plan</th><th>Page</th><th>Verdict</th><th>HTTP</th></tr></thead><tbody>'
          + rows.map(p => '<tr><td><strong>' + x(p.name) + '</strong><div style="font-size:11px;color:var(--muted)">' + x(p.slug) + '</div></td>'
            + '<td style="font-size:11px;word-break:break-all">' + x(p.url) + '</td>'
            + '<td>' + badge(String(p.status || '')) + '</td>'
            + '<td>' + (p.http ? x(String(p.http)) : '—') + '</td></tr>').join('')
          + '</tbody></table></div>'
        : '';
      if (out) out.innerHTML = '<div data-pay-check-result="1" style="border-left:4px solid ' + ((r && r.dead) ? '#dc2626' : (_opened ? '#15803d' : '#b45309'))
        + ';background:#fff;padding:12px 14px;margin:0 0 12px">'
        + '<div style="font-weight:700;font-size:14px">' + x(_title) + '</div>'
        + '<div style="font-size:13px;color:#475569;margin-top:2px">' + x(_note) + '</div>'
        + '<div style="font-size:12px;color:var(--muted);margin-top:4px">Checked ' + x(String((r && r.checked) || 0)) + ' page(s) — ' + x(String((r && r.ok) || 0)) + ' opened, ' + x(String((r && r.dead) || 0)) + ' dead.</div>'
        + body + '</div>';
    } catch (e) {
      if (out) out.innerHTML = '<div style="padding:10px 0;color:#b91c1c;font-size:13px">Could not run the check: ' + x(e.message) + '</div>';
    }
    cpp.disabled = false;
  };
  document.querySelectorAll('[data-plan-edit]').forEach(b => b.onclick = () => window._editPlanFeatures(b.dataset.planEdit));
  /* RETIRING A PLAN NOW HAS A SCREEN (2026-11-15). DELETE /api/v1/admin/plans/:id was served by the
     backend with NO control in any shipped shell — a backend door with no UI, which is a defect by
     this app's own standard. The button is only painted for a plan no workspace is on (the count
     rides GET /admin/plans); an in-use plan shows a disabled button that names the reason, so the
     operator never gets a refusal they could have known about. The route's own refusal is still
     surfaced verbatim if the count changed between page load and click — a workspace can be moved
     onto the plan by someone else in that window, and the database, not this screen, is the judge. */
  window._deletePlan = async function (id, name) {
    if (!id) return;
    if (!window.confirm('Delete the plan "' + (name || '') + '"?\n\nThis cannot be undone. A plan that a workspace is still on is refused, never deleted.')) return;
    try {
      const r = await api('/admin/plans/' + id, { method: 'DELETE' });
      showToast((r && r.message) || 'Plan deleted', 'success');
    } catch (e) {
      showToast('Could not delete the plan: ' + e.message, 'error');
    }
  };
  document.querySelectorAll('[data-plan-delete]').forEach(b => b.onclick = () => window._deletePlan(b.dataset.planDelete, b.dataset.planName));
  /* HIDE A PLAN FROM THE CATALOGUE (2026-11-15). DELETE refuses a plan any workspace sits on, and its
     refusal used to tell the operator to "switch the plan off instead" — a switch that did not exist,
     because `plans` had no lifecycle column. PUT /admin/plans/:id/listing is that switch: it hides the
     plan from the anonymous price list (what the marketing pricing page reads) and touches nothing
     else — the row, its subscribers, its limits and its features all stay. The server's own sentence
     says how many workspaces keep the plan, so the toast answers "what happened to them". */
  window._listPlan = async function (id, list) {
    if (!id) return;
    const on = list === 'true' || list === true;
    if (!on && !window.confirm('Stop offering this plan to new customers?\\n\\nNothing is deleted. Every workspace already on it keeps it, with its limits and features. You can put it back with Show.')) return;
    try {
      const r = await api('/admin/plans/' + id + '/listing', { method: 'PUT', body: JSON.stringify({ is_active: on }) });
      showToast((r && r.message) || (on ? 'Plan is on sale again' : 'Plan hidden from the catalogue'), 'success');
      renderView();
    } catch (e) {
      showToast('Could not change the listing: ' + e.message, 'error');
    }
  };
  document.querySelectorAll('[data-plan-listing]').forEach(b => b.onclick = () => window._listPlan(b.dataset.planListing, b.dataset.listing));
  const ab = $('planadmin-assign-btn');
  if (ab) ab.onclick = async () => {
    const tenant_id = ($('planadmin-assign-tenant') || {}).value;
    const plan_id = ($('planadmin-assign-plan') || {}).value;
    const msg = $('planadmin-assign-msg');
    if (!tenant_id || !plan_id) { if (msg) msg.textContent = 'Select both a tenant and a plan.'; return; }
    ab.disabled = true; if (msg) msg.textContent = 'Assigning…';
    try {
      const r = await api('/admin/plans/assign', { method: 'POST', body: JSON.stringify({ tenant_id, plan_id }) });
      // The app now tells the customer their plan moved (2026-11-12), so say whether that mail went
      // out instead of leaving the operator guessing what the customer knows.
      const told = r && r.notified === true ? ' The customer has been emailed about the change.'
        : (r && r.notify_reason === 'unchanged') ? ' The workspace was already on that plan, so no email was sent.'
        : (r && r.notify_reason === 'no_recipient') ? ' No customer email address was found, so nobody was told.'
        : (r && r.notify_reason === 'mail_failed') ? ' The customer could NOT be emailed — the plan is set, so tell them yourself.'
        : (r && r.notify_reason === 'withheld') ? ' The plan is set, but the customer was NOT emailed — ' + (r.notify_detail || 'their address is on the do-not-mail list') + '. Tell them yourself.'
        : '';
      if (msg) msg.textContent = '✓ ' + (r.message || 'Plan assigned') + told;
      showToast(r.notified === true ? 'Plan assigned — customer emailed' : 'Plan assigned', 'success');
    } catch (e) { if (msg) msg.textContent = '✗ ' + e.message; }
    ab.disabled = false;
  };
  const os = $('planadmin-ov-save');
  if (os) os.onclick = async () => {
    const tid = ($('planadmin-ov-tenant') || {}).value;
    const key = (($('planadmin-ov-key') || {}).value || '').trim();
    const raw = (($('planadmin-ov-val') || {}).value || '').trim();
    // A blank value is an explicit CLEAR (null), not a zero — 0 means "disabled for this tenant"
    // and must never be sent by accident. The input ships empty for the same reason.
    const val = raw === '' ? null : parseInt(raw, 10);
    const msg = $('planadmin-ov-msg');
    if (!tid || !key || (val !== null && isNaN(val))) { if (msg) msg.textContent = 'Tenant and feature_key are required; limit_value must be a number (or blank to clear).'; return; }
    os.disabled = true;
    try {
      const r = await api('/admin/tenants/' + tid + '/feature-override', { method: 'POST', body: JSON.stringify({ feature_key: key, limit_value: val }) });
      const done = (r && r.status) ? r.status : 'set';
      if (msg) msg.textContent = '✓ ' + (done === 'cleared' ? 'Override cleared — the plan decides again.' : 'Override set: ' + key + ' = ' + val + ' for this tenant only.');
      showToast(r.message || 'Override saved', 'success');
      loadPlanRegistry();
    } catch (e) { if (msg) msg.textContent = '✗ ' + e.message; }
    os.disabled = false;
  };
  const ol = $('planadmin-ov-load');
  if (ol) ol.onclick = async () => {
    const tid = ($('planadmin-ov-tenant') || {}).value;
    const out = $('planadmin-ov-out');
    if (!tid) { if (out) out.textContent = 'Select a tenant first.'; return; }
    ol.disabled = true;
    try {
      const r = await api('/admin/tenants/' + tid + '/feature-overrides');
      const ov = (r && r.overrides) || [];
      if (out) out.innerHTML = ov.length
        ? `<table class="table"><thead><tr><th>feature_key</th><th>limit_value</th></tr></thead><tbody>${ov.map(o => `<tr><td><code>${x(o.feature_key)}</code></td><td>${x(o.limit_value)}</td></tr>`).join('')}</tbody></table>`
        : 'No overrides set for this tenant.';
    } catch (e) { if (out) out.textContent = '✗ ' + e.message; }
    ol.disabled = false;
  };
  const gt = $('planadmin-grant-top');
  if (gt) gt.onclick = async () => {
    if (!confirm('Grant EVERY registry feature to the top tier?\n\nExisting limit caps are never raised, and booleans not already granted are turned on.')) return;
    gt.disabled = true;
    try { const r = await api('/admin/plans/grant-top-tier', { method: 'POST' }); showToast(r.message || 'Top tier granted', 'success'); }
    catch (e) { showToast('✗ ' + e.message, 'error'); }
    gt.disabled = false;
    loadPlanRegistry();
  };
  loadPlanRegistry();
}

// ── Feature registry matrix (kanban t_35acff73, AF-5) ─────────────────────────────────────────
// One row per key the app's gates can read, one column per plan, showing the value the GATE will
// actually see (not just what the row stores). Loaded AFTER its container exists, in
// bindPlanAdmin — a loader that runs before its own element is the bug that leaves a panel stuck
// on "Loading…" forever.
async function loadPlanRegistry() {
  const host = $('planadmin-registry');
  if (!host) return;
  try {
    const d = await api('/admin/plans/registry');
    host.innerHTML = planRegistryHTML(d);
  } catch (e) {
    host.innerHTML = '<div class="empty" style="padding:14px"><div class="desc">Could not load the registry: ' + x(e.message) + '</div></div>';
  }
}

function planRegistryValue(kind, v) {
  if (kind === 'boolean') return v === true ? '✅' : (v === false ? '❌' : '—');
  if (v === null || v === undefined) return '<span style="color:var(--muted)" title="not configured — the gate ALLOWS">unset</span>';
  if (v === -1) return '∞';
  if (v === 0) return '<span class="badge badge-red">off</span>';
  return String(v);
}

function planRegistryHTML(d) {
  const feats = (d && d.features) || [], plans = (d && d.plans) || [];
  if (!feats.length || !plans.length) return '<div class="empty" style="padding:14px"><div class="desc">The registry returned nothing.</div></div>';
  const head = '<tr><th style="text-align:left">Feature (gate key)</th>' +
    plans.map(p => '<th>' + (p.is_top ? '★ ' : '') + x(p.name) +
      '<div style="font-weight:400;font-size:11px;color:var(--muted)">' + x(p.slug) + ' · ' + formatCurrency(p.price) + '</div></th>').join('') +
    '</tr>';
  const rows = feats.map(f => {
    const cells = plans.map(p => {
      const v = (p.values || {})[f.key];
      const hint = f.kind === 'boolean' ? 'true or false' : 'a number: -1 unlimited, 0 off, blank = unset';
      return '<td style="text-align:center;cursor:pointer" title="click to change — ' + x(hint) + '" ' +
        'onclick="window._fsEditEntitlement(\'' + x(p.slug) + '\',\'' + x(f.key) + '\',\'' + x(f.kind) + '\')">' +
        planRegistryValue(f.kind, v) + '</td>';
    }).join('');
    return '<tr><td style="text-align:left"><strong>' + x(f.label) + '</strong>' +
      '<div style="font-size:11px;color:var(--muted)"><code>' + x(f.key) + '</code> · ' + x(f.kind) +
      (f.unit ? ' (' + x(f.unit) + ')' : '') + '</div></td>' + cells + '</tr>';
  }).join('');
  const viol = (d && d.superset_violations) || [];
  const inert = (d && d.inert_on_top) || [];
  const topName = (d && d.top_plan && d.top_plan.name) || 'the top tier';
  const status = (viol.length === 0
    ? '<div style="color:#16a34a;font-weight:600">✅ No plan beats ' + x(topName) + ' on any registry key.</div>'
    : '<div style="color:#dc2626;font-weight:600">⚠ ' + viol.length + ' key(s) where another plan beats the top tier: ' +
      viol.map(v => x(v.feature) + ' (' + x(v.beats_plan) + ' = ' + x(v.beats_value) + ', top = ' + x(v.top) + ')').join('; ') + '</div>') +
    (inert.length
      ? '<div style="color:#b45309;margin-top:4px">Inert on the top tier (no row, no column — the gate allows by ABSENCE, not by a grant): ' +
        inert.map(i => x(i.key)).join(', ') + '</div>'
      : '');
  const retired = (d && d.retired_keys) || [];
  const retiredNames = retired.map(r => '<span title="' + x(r.reason || '') + '">' + x(r.key) + '</span>').join(', ');
  const retiredLine = retired.length
    ? '<div style="font-size:11px;color:#b45309;margin-top:6px">Retired keys — no gate reads them, so ' +
      'they are not editable here and they enforce nothing. The <code>feature_limits</code> rows were ' +
      'DELETED by the migration that retired them (086 the ungated keys, 088 the retired routing ' +
      'resource, 090 the api-key family): ' + retiredNames + '. ' +
      '<strong>None of them is a usage cap:</strong> no API-call volume and no stored size is metered on ' +
      'any plan — the app counts no requests and no bytes, so this matrix cannot show a calls-per-period ' +
      'allowance. Hover a key for why it was retired.</div>'
    : '';
  return '<div style="font-size:12px;margin-bottom:8px">' + status + '</div>' +
    '<div class="table-wrap"><table class="table"><thead>' + head + '</thead><tbody>' + rows + '</tbody></table></div>' +
    '<div style="font-size:11px;color:var(--muted);margin-top:6px">' + x((d && d.limit_semantics) || '') + '<br>' + x((d && d.boolean_semantics) || '') + '</div>' +
    retiredLine;
}

window._fsEditEntitlement = async function (plan, feature, kind) {
  const answer = prompt(kind === 'boolean'
    ? 'Set ' + feature + ' for ' + plan + ' — type true or false'
    : 'Set ' + feature + ' for ' + plan + ' — a number (-1 = unlimited, 0 = off, blank = unset)', '');
  if (answer === null) return;
  let value;
  if (kind === 'boolean') {
    const t = answer.trim().toLowerCase();
    if (t !== 'true' && t !== 'false') { showToast('Type true or false', 'error'); return; }
    value = t === 'true';
  } else if (answer.trim() === '') {
    value = null;
  } else {
    value = parseInt(answer, 10);
    if (isNaN(value)) { showToast('That is not a number', 'error'); return; }
  }
  try {
    const r = await api('/admin/plans/entitlement', { method: 'PUT', body: JSON.stringify({ plan: plan, feature: feature, value: value }) });
    showToast('Saved — the gate now sees ' + JSON.stringify(r.effective), 'success');
  } catch (e) { showToast('✗ ' + e.message, 'error'); }
};

/* kanban t_aad42041: the plan-features editor is the one modal whose SUCCESS path calls BOTH
   showToast() (which re-renders the shell) and an inline status line. STATE.modal.content used to be
   a STRING captured when the modal opened, so showToast's renderApp() rebuilt the modal from that
   stale string: #planadmin-features-msg came back empty and the textarea was repainted with the
   features the plan had at OPEN time. admin_update_plan_features MERGES
   (`features = features::jsonb || $1::jsonb`), so an operator who saved, saw the reverted box, typed a
   second change on top of it and saved again re-sent the OLD value of every key the first save had
   changed -- the first change was silently undone behind a 200 and a green toast. So:
     * renderModal() now evaluates a FUNCTION content, and this modal's content reads the draft (PFS)
       below -- that is what makes a repaint show the truth instead of the open-time snapshot;
     * the Save control is an inline `onclick`, because renderApp() replaces the node and a handler
       bound as a property on that node is destroyed with it, so a second Save click performed no
       request at all;
     * the success path stores the SAVED value in the draft (and in the list row the editor prefills
       from) BEFORE it toasts, so the box the operator keeps editing holds what the DB holds;
     * the refusal path (400, e.g. the retired features.card_types key) writes the same draft with NO
       toast, so the operator's '✗ ...' stays on screen exactly as before.
   The box is also the draft's authority while typing (oninput), so no repaint can drop a keystroke. */
const PFS = { id: null, features: '{}', templates: '', msg: '', busy: false };
window._planFeaturesInput = function (v) { PFS.features = v; };
window._planTemplatesInput = function (v) { PFS.templates = v; };
window._planFeaturesHTML = function () {
  return `<div style="font-size:12px;color:var(--muted);margin-bottom:6px">The JSON object below is merged into the plan's existing <code>features</code>.</div>
      <textarea id="planadmin-features-json" class="input" style="width:100%;height:170px;font-family:ui-monospace,monospace;font-size:12px" oninput="window._planFeaturesInput(this.value)">${x(PFS.features)}</textarea>
      <div style="font-size:12px;color:var(--muted);margin:10px 0 4px">allowed_template_ids (optional JSON array, leave blank to keep unchanged)</div>
      <input id="planadmin-templates-json" class="input" style="width:100%" placeholder='["tpl_1","tpl_2"]' value="${x(PFS.templates)}" oninput="window._planTemplatesInput(this.value)">
      <div style="display:flex;gap:8px;margin-top:14px">
        <button class="btn btn-primary btn-sm" id="planadmin-features-save" onclick="window._savePlanFeatures()">Save Features</button>
        <button class="btn btn-secondary btn-sm" onclick="window._closeModal()">Cancel</button>
      </div>
      <div id="planadmin-features-msg" style="font-size:12px;margin-top:10px;color:var(--muted)">${x(PFS.msg)}</div>`;
};
window._editPlanFeatures = function (id) {
  const p = (STATE.data.planAdminPlans || []).find(z => z.id === id) || {};
  PFS.id = id;
  PFS.features = JSON.stringify(p.features || {}, null, 2);
  PFS.templates = p.allowed_template_ids ? JSON.stringify(p.allowed_template_ids) : '';
  PFS.msg = '';
  PFS.busy = false;
  STATE.modal = { title: 'Feature flags — ' + (p.name || id), content: window._planFeaturesHTML };
  renderApp();
};
window._savePlanFeatures = async function () {
  if (PFS.busy) return;
  /* snapshot the box FIRST: it is the authority on what the operator typed, and the success path
     re-renders, so the box is rebuilt from this draft */
  const ta = document.getElementById('planadmin-features-json');
  const tp = document.getElementById('planadmin-templates-json');
  const sv = document.getElementById('planadmin-features-save');
  const msg = document.getElementById('planadmin-features-msg');
  if (ta) PFS.features = ta.value;
  if (tp) PFS.templates = tp.value;
  /* the NON-success paths write the live status node, exactly as they always did: they raise no toast,
     so no re-render is involved and the operator's text is left where it is. */
  const sayMsg = (t) => { PFS.msg = t; if (msg) msg.textContent = t; };
  let features;
  try { features = JSON.parse(PFS.features || '{}'); }
  catch (e) { sayMsg('✗ features must be valid JSON: ' + e.message); return; }
  const tplRaw = (PFS.templates || '').trim();
  const body = { features };
  if (tplRaw) { try { body.allowed_template_ids = JSON.parse(tplRaw); } catch (e) { sayMsg('✗ allowed_template_ids must be valid JSON array'); return; } }
  PFS.busy = true; sayMsg('Saving…'); if (sv) sv.disabled = true;
  try {
    const r = await api('/admin/plans/' + PFS.id + '/features', { method: 'PUT', body: JSON.stringify(body) });
    PFS.busy = false; if (sv) sv.disabled = false;
    /* the SAVED value stays in the box (and in the row the editor prefills from) so the toast's
       re-render repaints the operator's own committed value, and a SECOND change typed on top of it is
       merged against what the first save wrote rather than against the open-time snapshot. */
    PFS.features = JSON.stringify(features, null, 2);
    const row = (STATE.data.planAdminPlans || []).find(z => z.id === PFS.id);
    if (row) { row.features = features; if (body.allowed_template_ids) row.allowed_template_ids = body.allowed_template_ids; }
    sayMsg('✓ ' + (r.message || 'Features updated'));
    showToast('Plan features updated', 'success');
  } catch (e) { PFS.busy = false; if (sv) sv.disabled = false; sayMsg('✗ ' + e.message); }
};

// ═══ SIDEBAR VIEW: Checkout Sessions ═════════════════════════════════════════
async function renderCheckoutSessions() {
  let sessions = [];
  try { sessions = await api('/checkout/sessions') || []; } catch (e) { }
  const list = Array.isArray(sessions) ? sessions : (sessions.sessions || []);
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Checkout Sessions</h1>
    <!-- route: GET /api/v1/checkout/sessions -->
    <div style="font-size:12px;color:var(--muted);margin-bottom:18px">Every payment session this workspace has started, with its provider, amount and status.</div>
    <div class="card">
      ${wiredTable(['Session', 'Plan', 'Provider', 'Amount', 'Status', 'Created'],
        list.map(s => {
          // The API already names the plan and lifts the refusal reason out of `metadata`
          // (checkout_handler::list_checkout_sessions). Render both: the screen's question is
          // "which plan did this workspace try to buy, and what happened".
          const ref = String(s.id || '').slice(0, 8);
          const plan = s.plan_name
            || (s.purchasable_type && s.purchasable_type !== 'plan'
                ? String(s.purchasable_type).replace(/_/g, ' ')
                : '\u2014');
          const reason = s.reason ? String(s.reason).replace(/_/g, ' ') : '';
          const reasonHtml = reason
            ? '<div style="font-size:11px;color:var(--muted)">' + x(reason) + '</div>'
            : '';
          return '<tr><td style="font-size:12px" title="' + x(s.id) + '">' + x(ref || '\u2014') + '</td>'
            + '<td>' + x(plan) + reasonHtml + '</td>'
            + '<td>' + x(s.provider_type) + '</td>'
            + '<td>' + formatCurrency(s.amount || 0) + ' ' + x(s.currency || '') + '</td>'
            + '<td><span class="badge badge-blue">' + x(s.status) + '</span></td>'
            + '<td>' + formatDate(s.created_at) + '</td></tr>';
        }),
        'No checkout sessions')}
    </div>
  </div>`;
}

// ═══ SIDEBAR VIEW: Plan Requests ═════════════════════════════════════════════
// kanban cron-1019 — the operator's queue for a workspace that ASKED to be moved onto a paid plan.
// The ask is filed from the customer's own Upgrade screen (this install has no payment provider, so
// a purchase cannot complete and the ask IS the buying path), and it is a real row in
// `plan_requests`. Before this screen the operator could only read it by calling the API, while the
// customer waited on a state nobody could move. Read: GET /api/v1/admin/plan-requests.
// Write: PUT /api/v1/admin/plan-requests/:id — the same row the customer's screen re-reads on load.
const PLAN_REQ_LABEL = {
  open: 'Open — waiting on us',
  contacted: 'Contacted — we reached out',
  // The contract's terminal state (2026-11-27): finished — granted, declined or withdrawn — with the
  // outcome written under the chip from the server's own `plan_note`/reply.
  closed: 'Closed',
  // Legacy STORED words. No row can render them raw any more: the chip reads the server's
  // `queue_status`, and these keys only answer if an older API build is still running.
  done: 'Closed',
  declined: 'Closed',
  withdrawn: 'Closed — withdrawn by the customer'
};
// The three actions the queue offers, in order. Nothing else: `done`/`declined` were the old
// vocabulary and are no longer buttons.
const PLAN_REQ_ACTIONS = [['open', 'Open'], ['contacted', 'Contacted'], ['closed', 'Closed']];
// What the server said it actually did on the last save, keyed by request id. Rendering it under
// the status chip keeps the screen honest about a close that applied no plan change.
const PLAN_REQ_NOTE = {};
const PLAN_REQ_BG = { open: '#fef3c7', contacted: '#dbeafe', closed: '#dcfce7' };
const PLAN_REQ_FG = { open: '#92400e', contacted: '#1e40af', closed: '#166534' };
// The canonical state for a row: the server's `queue_status` when present, else the raw word mapped
// here — so a legacy `done`/`declined`/`withdrawn` row can never print its stored spelling.
function planReqQueue(r) {
  const q = String((r && r.queue_status) || '').trim().toLowerCase();
  if (q) return q;
  const s = String((r && r.status) || '').trim().toLowerCase();
  if (s === 'done' || s === 'declined' || s === 'withdrawn') return 'closed';
  return s === 'contacted' ? 'contacted' : 'open';
}
function planReqChip(r) {
  const k = planReqQueue(r);
  return '<span data-plan-request-state="' + x(k) + '" style="background:' + (PLAN_REQ_BG[k] || '#f1f5f9') + ';color:' + (PLAN_REQ_FG[k] || '#334155') +
    ';padding:2px 8px;border-radius:10px;font-size:11px;font-weight:600">' + x(PLAN_REQ_LABEL[k] || k) + '</span>';
}

async function renderPlanRequests() {
  let payload = { requests: [], open: 0 };
  let err = '';
  try { payload = await api('/admin/plan-requests') || payload; }
  catch (e) { err = (e && e.message) || 'Could not load the queue'; }
  // Keep the shared cache warm from the queue's own read (cron-1020): the operator's status move
  // re-renders this screen, so the dashboard card must not keep counting a request they just closed
  // — one list feeds both surfaces, so they can never disagree.
  if (!err && Array.isArray(payload.requests)) { PREQ_LIST = payload.requests; paintPlanRequests(); }
  const list = Array.isArray(payload.requests) ? payload.requests : [];
  const open = typeof payload.open === 'number' ? payload.open : list.filter(r => planReqQueue(r) === 'open').length;
  PLAN_REQ_OPEN = open;
  const rowFor = (r) => {
    const qs = planReqQueue(r);
    // A WITHDRAWN ask has no answer to give: the customer took it back, and the server refuses to
    // move it (409). Offering the state buttons here would only produce a red toast, so the cell says
    // what happened instead — the row stays readable as a record.
    const acts = String(r.status || '').toLowerCase() === 'withdrawn'
      ? '<span style="font-size:11px;color:var(--muted)">Customer withdrew it</span>'
      : PLAN_REQ_ACTIONS.filter(([st]) => st !== qs).map(([st, label]) =>
      '<button class="btn" data-pr-id="' + x(r.id) + '" data-pr-status="' + st + '" data-pr-ws="' + x(r.tenant_name || '') +
      '" data-pr-tenant="' + x(r.tenant_id || '') + '" data-pr-slug="' + x(r.plan_slug || '') +
      '" data-pr-cycle="' + x(r.billing_cycle || '') +
      '" style="padding:4px 8px;font-size:11px;margin-left:4px">' + label + '</button>').join('');
    // THE TERM THE CUSTOMER ASKED FOR is part of the ask (2026-11-18). `plan_requests.billing_cycle`
    // has carried 'monthly' | 'yearly' since migration 124 and the fulfilment charges on it, but this
    // table named only the plan — so the operator pressed "done" without seeing whether the customer
    // wanted a month or a year. Printed here, from the row, never inferred from the catalogue price.
    const term = String(r.billing_cycle || '').trim().toLowerCase() === 'yearly'
      ? '<span style="background:#eef2ff;color:#3730a3;padding:1px 7px;border-radius:9px;font-size:10px;font-weight:700;margin-left:6px">Yearly</span>'
      : (String(r.billing_cycle || '').trim().toLowerCase() === 'monthly'
        ? '<span style="background:#f1f5f9;color:#475569;padding:1px 7px;border-radius:9px;font-size:10px;font-weight:700;margin-left:6px">Monthly</span>'
        : '');
    // WHAT THE WORKSPACE HOLDS TODAY (2026-11-27). Closing a request moves the workspace onto the
    // plan it asked for UNLESS it already holds a dearer one — so the tier it is on now is the fact
    // that decides what the button under this row will do. Printed from the server's own
    // `current_plan_*` fields, never inferred from the ask.
    const curName = String((r && r.current_plan_name) || '').trim();
    const curPrice = Number(r && r.current_plan_price);
    const curCell = '<td data-current-plan="' + x(curName) + '">' +
      (curName
        ? '<strong>' + x(curName) + '</strong><div style="font-size:10px;color:var(--muted)">' +
          (isFinite(curPrice) && curPrice > 0 ? '$' + (Math.round(curPrice * 100) / 100) + ' / month' : 'no cost') +
          '</div>'
        : '<span style="font-size:11px;color:var(--muted)">&mdash;</span>') +
      '</td>';
    return '<tr data-plan-request="' + x(r.id) + '" id="plan-request-' + x(r.id) + '">' +
      '<td><strong>' + x(r.tenant_name || r.tenant_id) + '</strong><div style="font-size:11px;color:var(--muted)">' +
      x(r.requested_by || '') + '</div>' +
      // THE ID THE OPERATOR ALERT PRINTS (2026-11-26). The alert mails the request id and tells the
      // operator the queue prints it; without this line that sentence was a promise with nothing
      // behind it. Printing it also makes a MISSING row visible: the mail names an id, and an
      // operator can see at a glance that no row carries it.
      '<div style="font-size:10px;color:var(--muted);font-family:ui-monospace,SFMono-Regular,monospace">' +
      'request ' + x(r.id) + '</div></td>' +
      curCell +
      '<td>' + x(r.plan_name || r.plan_slug) + term +
      (r.note ? '<div style="font-size:11px;color:var(--muted);max-width:280px">' + x(r.note) + '</div>' : '') + '</td>' +
      '<td>' + planReqChip(r) +
      (PLAN_REQ_NOTE[r.id] ? '<div style="font-size:11px;color:var(--muted);max-width:230px;margin-top:3px">' + x(PLAN_REQ_NOTE[r.id]) + '</div>' : '') +
      '</td>' +
      '<td>' + formatDate(r.created_at) + '</td>' +
      '<td><div style="display:flex;gap:4px;align-items:center">' +
      '<input data-pr-reply="' + x(r.id) + '" aria-label="Your reply to this plan request" value="' + x(r.reply || '') + '" placeholder="Visible to the customer" ' +
      'style="width:150px;padding:3px 6px;font-size:11px;border:1px solid var(--border);border-radius:4px">' +
      '<button class="btn" data-pr-save-reply="' + x(r.id) + '" data-pr-cur="' + x(r.status) + '" ' +
      'style="padding:3px 6px;font-size:11px">Save</button></div>' +
      (r.replied_at ? '<div style="font-size:10px;color:var(--muted);margin-top:2px">sent ' + formatDate(r.replied_at) + '</div>' : '') +
      '</td>' +
      '<td style="text-align:right;white-space:nowrap">' + acts + '</td></tr>';
  };
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Plan Requests</h1>
    <!-- routes: GET /api/v1/admin/plan-requests · PUT /api/v1/admin/plan-requests/:id -->
    <div style="font-size:12px;color:var(--muted);margin-bottom:18px">A workspace asks to be moved onto a paid plan from its own Upgrade screen. Nothing is charged on either side — moving the state here is what the customer sees the next time their screen loads. <strong>Now on</strong> is the tier the workspace holds today: closing a request moves it onto the plan it asked for unless that one is dearer, so a workspace already above the ask keeps its plan and the note under the state says so.</div>
    ${err ? '<div style="background:#fef2f2;border-left:4px solid #dc2626;padding:10px 12px;border-radius:6px;margin-bottom:14px;font-size:13px;color:#991b1b">' + x(err) + '</div>' : ''}
    ${open ? '<div style="background:#fffbeb;border:1px solid #fde68a;padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:13px;color:#92400e"><strong>' + open + '</strong> workspace' + (open === 1 ? ' is' : 's are') + ' waiting on an answer.</div>' : ''}
    <div class="card">
      ${wiredTable(['Workspace', 'Now on', 'Requested plan', 'State', 'Asked', 'Note to customer', ''], list.map(rowFor), 'No workspace has asked for a plan change')}
    </div>
  </div>`;
}


// ═══ SIDEBAR VIEW: Invoices ═════════════════════════════════════════════════
// 2026-11-23 — the money record this console never had. Card payments are off on this install, so a
// workspace that wants a paid plan files a REQUEST (the queue next door), and the operator's
// "How to pay" words say where to send the money. Nothing stored what a customer OWED or had PAID,
// so the book was an inbox. `GET|POST /api/v1/admin/invoices` + `PUT /api/v1/admin/invoices/:id` are
// that book; this is their screen. The customer reads the same rows on their own Upgrade screen.
const INV_LABEL = { pending: 'Unpaid', paid: 'Paid', void: 'Cancelled' };
const INV_BG = { pending: '#fef3c7', paid: '#dcfce7', void: '#f1f5f9' };
const INV_FG = { pending: '#92400e', paid: '#166534', void: '#475569' };
let INV_ROWS = [];
/* The outcome line of the last invoice action. It lives in MODULE state, not just in the DOM, because
   every status change ends with renderApp(), which repaints this screen and replaces #inv-msg — so a
   message written before the repaint was wiped the instant it was set. Rendering it with the screen is
   what makes the operator actually see what happened to the plan (2026-11-23). */
let INV_MSG = null;


function invChip(s) {
  const k = String(s || 'pending');
  return '<span data-invoice-state="' + x(k) + '" style="background:' + (INV_BG[k] || '#f1f5f9') +
    ';color:' + (INV_FG[k] || '#334155') + ';padding:2px 8px;border-radius:10px;font-size:11px;font-weight:600">' +
    x(INV_LABEL[k] || k) + '</span>';
}

function invAmountText(a) {
  const v = String(a == null ? '' : a).trim();
  if (!v) return '—';
  const n = Number(v);
  if (!isFinite(n)) return '$' + x(v);
  return '$' + (Math.abs(n - Math.round(n)) < 0.005 ? String(Math.round(n)) : n.toFixed(2));
}

async function renderInvoices() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;
  let err = '';
  let tenants = [], plans = [];
  try { const r = await api('/admin/invoices'); INV_ROWS = Array.isArray(r && r.invoices) ? r.invoices : []; }
  catch (e) { INV_ROWS = []; err = (e && e.message) || 'Could not load the invoice book'; }
  try { tenants = await api('/tenants'); if (!Array.isArray(tenants)) tenants = (tenants && tenants.tenants) || []; } catch (e) { tenants = []; }
  try { const ps = await api('/plans'); plans = Array.isArray(ps) ? ps : ((ps && (ps.plans || ps.data)) || []); } catch (e) { plans = []; }

  const unpaid = INV_ROWS.filter(v => String(v.status || 'pending') === 'pending');
  const owed = unpaid.reduce((t, v) => t + (Number(v.amount) || 0), 0);

  const tenantOpts = tenants
    .filter(t => t && t.id)
    .map(t => '<option value="' + x(t.id) + '">' + x(t.name || t.email || t.id) + '</option>').join('');
  const planOpts = plans
    .filter(pp => pp && pp.id)
    .map(pp => '<option value="' + x(pp.id) + '">' + x(pp.name || pp.slug) + '</option>').join('');

  const rowFor = (v) => {
    const acts = ['pending', 'paid', 'void'].filter(st => st !== String(v.status || 'pending')).map(st =>
      '<button class="btn" data-inv-id="' + x(v.id) + '" data-inv-set="' + st +
      '" style="padding:3px 8px;font-size:11px;margin-left:4px">' +
      (st === 'paid' ? 'Mark paid' : (st === 'void' ? 'Cancel' : 'Reopen')) + '</button>').join('');
    return '<tr data-invoice-id="' + x(v.id) + '">' +
      '<td><strong>' + x(v.tenant_name || (v.detached ? 'Workspace erased' : (v.tenant_id || 'Unknown workspace'))) + '</strong>' +
      (v.detached ? '<div style="font-size:10px;color:var(--muted);margin-top:2px">invoice retained</div>' : '') + '</td>' +
      '<td>' + x(v.plan_name || v.note || 'One-off charge') + '</td>' +
      '<td style="font-weight:700">' + invAmountText(v.amount) + '</td>' +
      '<td>' + (v.due_date ? formatDate(v.due_date) : '—') + '</td>' +
      '<td>' + invChip(v.status) +
      (v.paid_at ? '<div style="font-size:10px;color:var(--muted);margin-top:2px">paid ' + formatDate(v.paid_at) + '</div>' : '') + '</td>' +
      '<td>' + formatDate(v.created_at) + '</td>' +
      '<td style="text-align:right;white-space:nowrap">' + acts + '</td></tr>';
  };

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Invoices</h1>
    <!-- routes: GET|POST /api/v1/admin/invoices · PUT /api/v1/admin/invoices/:id -->
    <div style="font-size:12px;color:var(--muted);margin-bottom:18px">What each workspace owes and has paid while card payments are off. Raising an invoice charges nothing by itself — the customer sees it on their own Upgrade screen, and you settle it here when the money arrives.</div>
    ${err ? '<div style="background:#fef2f2;border-left:4px solid #dc2626;padding:10px 12px;border-radius:6px;margin-bottom:14px;font-size:13px;color:#991b1b">' + x(err) + '</div>' : ''}
    ${unpaid.length ? '<div style="background:#fffbeb;border:1px solid #fde68a;padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:13px;color:#92400e"><strong>' + unpaid.length + '</strong> invoice' + (unpaid.length === 1 ? ' is' : 's are') + ' unpaid — ' + invAmountText(owed.toFixed(2)) + ' outstanding.</div>' : ''}
    <div class="card" style="margin-bottom:18px">
      <h3 style="font-size:15px;font-weight:700;margin-bottom:10px">Raise an invoice</h3>
      <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:10px">
        <label style="font-size:12px;color:var(--muted)">Workspace<select id="inv-tenant" aria-label="Workspace" class="input" style="width:100%"><option value="">Choose a workspace…</option>${tenantOpts}</select></label>
        <label style="font-size:12px;color:var(--muted)">Plan (optional)<select id="inv-plan" aria-label="Plan" class="input" style="width:100%"><option value="">No plan — one-off charge</option>${planOpts}</select></label>
        <label style="font-size:12px;color:var(--muted)">Amount<input id="inv-amount" aria-label="Amount" class="input" placeholder="49.00" style="width:100%"></label>
        <label style="font-size:12px;color:var(--muted)">Due date<input id="inv-due" aria-label="Due date" type="date" class="input" style="width:100%"></label>
        <label style="font-size:12px;color:var(--muted)">What it covers<input id="inv-note" aria-label="What it covers" class="input" placeholder="Optional note for the customer" style="width:100%"></label>
      </div>
      <div style="margin-top:12px;display:flex;gap:10px;align-items:center;flex-wrap:wrap">
        <button class="btn btn-primary" id="inv-create">Raise invoice</button>
        <span id="inv-msg" style="font-size:12px;color:${INV_MSG ? (INV_MSG.isErr ? '#dc2626' : '#16a34a') : 'var(--muted)'}">${INV_MSG ? x(INV_MSG.text) : ''}</span>
      </div>
    </div>
    <div class="card">
      ${wiredTable(['Workspace', 'Covers', 'Amount', 'Due', 'Status', 'Raised', ''], INV_ROWS.map(rowFor), 'No invoice has been raised yet')}
    </div>
  </div>`;
}

function invSetMsg(text, isErr) {
  INV_MSG = { text: String(text == null ? '' : text), isErr: !!isErr };
  const m = document.getElementById('inv-msg');
  if (!m) return;
  m.style.color = isErr ? '#dc2626' : '#16a34a';
  m.textContent = INV_MSG.text;
}

async function invCreateFromForm() {
  const t = document.getElementById('inv-tenant');
  const pl = document.getElementById('inv-plan');
  const a = document.getElementById('inv-amount');
  const d = document.getElementById('inv-due');
  const n = document.getElementById('inv-note');
  const body = {
    tenant_id: t ? String(t.value || '') : '',
    plan_id: pl ? String(pl.value || '') : '',
    amount: a ? String(a.value || '').trim() : '',
    due_date: d ? String(d.value || '') : '',
    note: n ? String(n.value || '') : '',
  };
  if (!body.tenant_id) { invSetMsg('Choose the workspace this invoice is for.', true); return; }
  if (!body.amount) { invSetMsg('Enter an amount above zero, for example 49.00.', true); return; }
  invSetMsg('Raising…', false);
  try {
    await api('/admin/invoices', { method: 'POST', body: JSON.stringify(body) });
    invSetMsg('Invoice raised — the customer sees it on their Upgrade screen.', false);
    renderApp();
  } catch (e) { invSetMsg((e && e.message) || 'That invoice could not be raised', true); }
}

async function invSetStatus(id, status) {
  if (!id) return;
  try {
    const r = await api('/admin/invoices/' + encodeURIComponent(id), { method: 'PUT', body: JSON.stringify({ status: status }) });
    /* 2026-11-23 — marking a bill PAID also moves the workspace onto the plan it was for, and tells
       the customer. The operator must SEE what happened: a paid bill that silently left the tier
       alone is exactly how money got taken with nothing delivered. The server answers plan_applied
       plus a plain-English note (already on it / dearer plan held / plan deleted / notice withheld). */
    const note = r && r.plan_note ? String(r.plan_note) : '';
    if (status === 'paid') {
      if (r && r.plan_applied) invSetMsg('Invoice paid — ' + note + '.', false);
      else if (note) invSetMsg('Invoice paid. The plan did not change: ' + note + '.', false);
      else invSetMsg('Invoice paid.', false);
    } else {
      invSetMsg(status === 'void' ? 'Invoice voided.' : 'Invoice set back to pending.', false);
    }
    renderApp();
  } catch (e) { invSetMsg((e && e.message) || 'That status could not be saved', true); }
}

function bindInvoices() {
  const mk = document.getElementById('inv-create');
  if (mk) mk.addEventListener('click', invCreateFromForm);
  document.querySelectorAll('[data-inv-set]').forEach(b => {
    b.addEventListener('click', () => invSetStatus(b.getAttribute('data-inv-id'), b.getAttribute('data-inv-set')));
  });
}

function planReqReplyValue(id) {
  const el = document.querySelector('input[data-pr-reply="' + id + '"]');
  return el ? String(el.value || '') : '';
}

function bindPlanRequests() {
  // The note can be saved on its own: an operator who only wants to EXPLAIN a declined ask should
  // not have to move the state to do it, and a corrected sentence should not restate the state.
  document.querySelectorAll('button[data-pr-save-reply]').forEach(b => {
    b.addEventListener('click', async () => {
      const id = b.getAttribute('data-pr-save-reply');
      const cur = b.getAttribute('data-pr-cur') || 'open';
      b.disabled = true;
      try {
        await api('/admin/plan-requests/' + encodeURIComponent(id),
          { method: 'PUT', body: JSON.stringify({ status: cur, reply: planReqReplyValue(id) }) });
        showToast('Note saved \u2014 the customer reads it on their Upgrade screen', 'success');
        renderApp();
      } catch (e) {
        b.disabled = false;
        showToast((e && e.message) || 'Could not save the note', 'error');
      }
    });
  });
  document.querySelectorAll('button[data-pr-id]').forEach(b => {
    b.addEventListener('click', async () => {
      const id = b.getAttribute('data-pr-id');
      const status = b.getAttribute('data-pr-status');
      const ws = b.getAttribute('data-pr-ws') || 'this workspace';
      // THE TERM TRAVELS WITH THE MOVE (2026-11-18). The server's plan-request `done` arm applies the
      // term the customer asked for — but this screen moved the workspace FIRST, with no term, so
      // `set_active_plan` created the subscription on the catalogue default ('month') and the server's
      // own term-aware move then found the workspace "already on" that plan and applied nothing. A
      // customer who asked for a YEAR was invoiced monthly. The cycle is sent with the move now; an
      // empty value (a row that predates the column) keeps the old behaviour exactly.
      const actionLabel = (PLAN_REQ_ACTIONS.find(([st]) => st === status) || [status, status])[1];
      b.disabled = true;
      try {
        // THE SERVER IS THE ONLY WRITER OF THE PLAN (2026-11-19). This screen used to move the
        // workspace itself, BEFORE the request was saved — an unguarded POST /tenants/:id/plan that
        // would happily downgrade a paying workspace onto a stale ask. `PUT /admin/plan-requests/:id`
        // performs the move when the request is CLOSED (with the term the customer asked for) and now
        // REFUSES a downgrade, so the screen only reports what the server actually did.
        const resp = await api('/admin/plan-requests/' + encodeURIComponent(id),
          { method: 'PUT', body: JSON.stringify({ status, reply: planReqReplyValue(id) }) });
        const finished = status === 'closed' || status === 'done';
        const moved = finished
          ? (resp && resp.plan_applied
            ? ' and moved the workspace onto the plan it asked for'
            : (resp && resp.plan_note ? ' — ' + resp.plan_note : ''))
          : '';
        if (finished && resp && resp.plan_applied === false && resp.plan_note) {
          PLAN_REQ_NOTE[id] = resp.plan_note;
        } else {
          delete PLAN_REQ_NOTE[id];
        }
        showToast('Marked ' + actionLabel + ' for ' + ws + moved, 'success');
        renderApp();
      } catch (e) {
        b.disabled = false;
        showToast((e && e.message) || 'Could not update the request', 'error');
      }
    });
  });
}
