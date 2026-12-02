"use strict";

// ── WEBHOOKS ──
async function renderWebhooks() {
  let items = [];
  try { items = await api('/webhooks'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.webhooks || [];
  /* kanban t_ae907da8: prefill source for the editor, exactly as on the Affiliate Products screen. */
  EDIT_ROWS.webhooks = {};
  items.forEach(w => { EDIT_ROWS.webhooks[String(w.id)] = w; });

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Webhooks</h1>
      <button class="btn btn-primary btn-sm" id="add-webhook-btn">+ Add Webhook</button>
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">🔗</div><div class="title">No webhooks yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>URL</th><th>Events</th><th>Status</th><th>Created</th><th>Actions</th></tr></thead>
      <tbody>${items.map(w=>`<tr>
        <td><strong>${x(w.name||'-')}</strong></td>
        <td><code style="font-size:11px">${x(w.url||w.webhook_url)}</code></td>
        <td>${(w.events||[]).map(e=>`<span class="badge badge-blue">${x(e)}</span>`).join(' ')}</td>
        <td><span class="badge ${w.is_active===false?'badge-red':'badge-green'}">${w.is_active===false?'Inactive':'Active'}</span></td>
        <td>${formatDate(w.created_at)}</td>
        <td><button class="btn btn-secondary btn-xs" onclick="window._editWebhook('${w.id}')">Edit</button> <button class="btn btn-secondary btn-xs" onclick="window._webhookLog('${w.id}')">Log</button></td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindWebhooks() {
  document.getElementById('add-webhook-btn')?.addEventListener('click', () => openWebhookModal());
}
window._editWebhook = function(id) { openWebhookModal(id); };
/* kanban t_431faa99: the delivery log of one webhook (GET /api/v1/webhooks/:id/deliveries). The
   editor above could create, edit and switch a webhook off while nothing consumed it; this is the
   read side that makes the row's own history visible in the console that owns the editor. */
window._webhookLog = function(id) {
  STATE.modal = { title: 'Webhook deliveries', content: '<div class="empty"><div class="icon">⏳</div></div>' };
  renderApp();
  setTimeout(async () => {
    const body = document.getElementById('modal-body');
    if (!body) return;
    let rows = [];
    try {
      const d = await api('/webhooks/' + id + '/deliveries');
      rows = Array.isArray(d) ? d : ((d && (d.data || d.deliveries)) || []);
    } catch(e) {
      body.innerHTML = '<div class="empty"><div class="icon">⚠️</div><div class="title">Could not load the delivery log</div><div class="sub">' + x(e.message || '') + '</div></div>';
      return;
    }
    if (!rows.length) {
      body.innerHTML = '<div class="empty"><div class="icon">📭</div><div class="title">No deliveries yet</div><div class="sub">This log fills the first time an event fires the webhook.</div></div>';
      return;
    }
    body.innerHTML = `<div class="table-wrap"><table class="table">
      <thead><tr><th>When</th><th>Event</th><th>Status</th><th>Code</th><th>Attempt</th></tr></thead>
      <tbody>${rows.map(r => `<tr>
        <td>${formatDate(r.delivered_at)}</td>
        <td><span class="badge badge-blue">${x(r.event||'-')}</span></td>
        <td><span class="badge ${r.status==='success'?'badge-green':'badge-red'}">${x(r.status||'-')}</span></td>
        <td>${r.status_code==null?'-':r.status_code}</td>
        <td>${r.attempt||1} / ${r.max_attempts||3}</td>
      </tr>`).join('')}</tbody></table></div>`;
  }, 0);
};
function openWebhookModal(id) {
  STATE.modal = { title: id ? 'Edit Webhook' : 'Add Webhook', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let w = {};
    if (id) { try { w = await rowForEdit(id, EDIT_ROWS.webhooks, loadWebhookById); }
              catch(e) { return failEdit(e, 'Could not load the webhook'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    /* kanban t_ae907da8: `name` is REQUIRED by CreateWebhookRequest (webhooks.name is NOT NULL), and
       the form never sent it, so every Add answered 422 "missing field `name`" (measured on the
       deployed binary). The toggle now writes `is_active` -- the column and the model field -- where
       it used to send `active`, a key no request struct accepts (serde ignored it) and no response
       carries (`w.active` was always undefined, so every row printed Active). */
    body.innerHTML = `<form id="webhook-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(w.name||'')}" placeholder="Lead notifications" required></div>
      <div class="form-group"><label class="form-label">URL</label><input aria-label="URL" class="input" name="url" value="${x(w.url||'')}" placeholder="https://..." required></div>
      <div class="form-group"><label class="form-label">Events (comma separated)</label><input aria-label="Events (comma separated)" class="input" name="events" value="${x((w.events||[]).join(', '))}" placeholder="lead.created, tag.updated"><div style="font-size:12px;color:#64748b;margin-top:4px">Delivered automatically while the webhook is Active. The server publishes the events it can emit at <code>/api/v1/webhook-events</code>; a name it does not list never fires.</div></div>
      <label style="display:flex;align-items:center;gap:8px;font-size:13px;margin-bottom:12px"><span class="toggle ${w.is_active!==false?'on':''}" id="webhook-active-toggle"></span> Active</label>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'}</button>
      </div>
    </form>`;
    document.getElementById('webhook-active-toggle')?.addEventListener('click', function(){this.classList.toggle('on');});
    document.getElementById('webhook-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      /* The events input is one comma-separated string; CreateWebhookRequest/UpdateWebhookRequest
         both want Vec<String>, so it becomes an array here (as it always did on this screen). A
         stray space in the URL would fail the handler's own resolution check, so the two text
         fields are trimmed. The toggle was renamed from `active` to the column's own `is_active`. */
      data.name = (data.name || '').trim();
      data.url = (data.url || '').trim();
      data.events = data.events ? data.events.split(',').map(s=>s.trim()).filter(Boolean) : [];
      data.is_active = document.getElementById('webhook-active-toggle').classList.contains('on');
      try {
        if (id) await api('/webhooks/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/webhooks', { method: 'POST', body: JSON.stringify(data) });
        showToast('Saved!', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── INTEGRATION CENTER — RETIRED (kanban t_0aaf0bc5) ─────────────────────────────────────────
// This view listed `target_software` rows through the integration-targets route that migration 088
// retires. Measured 2026-10-02: 0 rows across 16 tenants, no dispatcher (nothing ever POSTed to the
// stored `webhook_url`), no delivery log and no test button — while the Webhooks view in this same
// sidebar has all four, and the Integration Center's provider keys (the Provider Keys view here,
// `provider_keys`) are the real per-provider credential store with a test-connection probe. Two
// screens for one job, and this was the strictly weaker one, so it is gone rather than repointed.

// ── PROVIDER KEYS + PAYMENT PROVIDERS (DB-backed, admin-entered — nothing hardwired) ──
let _providerCatalog = [];
let _providerComingSoon = [];
let _providerElsewhere = [];

function _rowField(row, name, idx) {
  if (row && !Array.isArray(row) && row[name] !== undefined) return row[name];
  return Array.isArray(row) ? row[idx] : undefined;
}

// At-rest posture of a SAVED credential (the rule CoreSwift's panel set, kanban t_d1fcda7e).
// The API measures it off the ciphertext COLUMN through the same `is_encrypted` predicate the write
// path seals with; this page prints it and never asserts it. Tri-state on purpose — a row the API did
// not report prints "unknown", never "in the clear", because those are different claims.
function _postureCell(set, sealed) {
  if (!set) return '<span style="color:var(--muted)" data-posture="none" title="Nothing is saved for this half yet.">\u2014</span>';
  if (sealed === true) return '<span class="badge badge-green" data-posture="sealed" title="A copy of the database cannot yield the saved credential.">encrypted</span>';
  if (sealed === false) return '<span class="badge badge-red" data-posture="plain" title="The saved credential is readable in the database as it stands \u2014 it arrived from a restored dump, a manual write or a rotation tool. Save it again from the form below and it is encrypted at rest.">in the clear</span>';
  return '<span style="color:var(--muted)" data-posture="unknown" title="The API did not report the at-rest state of this row.">unknown</span>';
}

// ── PAYMENT PROCESSORS (kanban t_a1329c01) ───────────────────────────────────────────────────
// Three selectable processors per workspace — Stripe direct, NMI and Electronic Payments (EPI) —
// with ONE of them active for checkout, a Test connection that only reads/query (never moves money)
// and one webhook address per provider. The card is driven entirely by GET /payment-processors: the
// catalogue, the required fields and the masks all come from the API, so nothing is hardcoded here
// and the raw credential is never rendered. Switching is a SETTING (one PUT), never a deploy.
let PROC_STATE = { doc: null };

function _procMsg(provider, text, ok) {
  const el = document.getElementById('proc-msg-' + provider);
  if (!el) return;
  el.style.display = 'block';
  el.style.color = ok ? '#166534' : '#b91c1c';
  el.textContent = text || '';
}

window._procSave = async function (provider) {
  const p = ((PROC_STATE.doc && PROC_STATE.doc.items) || []).find(i => i.provider === provider) || {};
  const val = id => { const el = document.getElementById(id); return el ? el.value : ''; };
  const body = { api_key: val('proc-key-' + provider) };
  if (p.requires_base_url) body.base_url = val('proc-base-' + provider);
  const meta = {};
  (p.requires_metadata || []).forEach(f => { meta[f] = val('proc-meta-' + provider + '-' + f); });
  body.metadata = meta;
  const sec = {};
  (p.requires_secrets || []).forEach(f => { sec[f] = val('proc-sec-' + provider + '-' + f); });
  body.secrets = sec;
  try {
    await api('/payment-processors/' + encodeURIComponent(provider), { method: 'PUT', body: JSON.stringify(body) });
    renderView();
  } catch (e) {
    _procMsg(provider, (e && e.message) ? e.message : 'Could not save this slot.', false);
  }
};

window._procTest = async function (provider) {
  _procMsg(provider, 'Testing with a read-only call — nothing is charged…', true);
  try {
    const r = await api('/payment-processors/' + encodeURIComponent(provider) + '/test', { method: 'POST', body: '{}' });
    const ok = !!(r && r.ok);
    _procMsg(provider, (r && r.message) ? r.message : (ok ? 'Connected.' : 'The provider did not answer.'), ok);
  } catch (e) {
    _procMsg(provider, (e && e.message) ? e.message : 'Could not test this slot.', false);
  }
};

window._procUse = async function (provider) {
  try {
    await api('/payment-processors', { method: 'PUT', body: JSON.stringify({ provider: provider }) });
    renderView();
  } catch (e) {
    _procMsg(provider, (e && e.message) ? e.message : 'Could not switch the active processor.', false);
  }
};

function _processorCard() {
  const d = PROC_STATE.doc;
  if (!d || !Array.isArray(d.items) || d.items.length === 0) return '';
  const activeItem = d.items.find(i => i.active);
  const activeLine = activeItem
    ? '<strong>' + x(activeItem.name) + '</strong>'
    : '<strong>none chosen</strong> — a checkout is refused in words ("' + x(d.not_configured_sentence || 'Payments are not set up for this workspace yet') + '") and nothing is created.';
  const slots = d.items.map(function (p) {
    const id = x(p.provider);
    let fields = '<div class="form-group" style="margin:0;min-width:220px;flex:1"><label class="form-label">' + x(p.name) + ' key</label>'
      + '<input aria-label="' + x(p.name) + ' key" class="input" type="password" autocomplete="off" id="proc-key-' + id + '" placeholder="' + x(p.api_key_masked || 'paste the credential') + '"></div>';
    if (p.requires_base_url) {
      fields += '<div class="form-group" style="margin:0;min-width:200px;flex:1"><label class="form-label">Base URL (optional)</label>'
        + '<input aria-label="' + x(p.name) + ' base URL" class="input" id="proc-base-' + id + '" placeholder="' + x(p.base_url || 'https://') + '"></div>';
    }
    (p.requires_metadata || []).forEach(function (f) {
      fields += '<div class="form-group" style="margin:0;min-width:150px"><label class="form-label">' + x(f) + '</label>'
        + '<input aria-label="' + x(p.name) + ' ' + x(f) + '" class="input" id="proc-meta-' + id + '-' + x(f) + '" value="' + x((p.metadata || {})[f] || '') + '"></div>';
    });
    (p.requires_secrets || []).forEach(function (f) {
      fields += '<div class="form-group" style="margin:0;min-width:200px;flex:1"><label class="form-label">' + x(f) + '</label>'
        + '<input aria-label="' + x(p.name) + ' ' + x(f) + '" class="input" type="password" autocomplete="off" id="proc-sec-' + id + '-' + x(f) + '" placeholder="' + x(((p.secrets_masked || {})[f]) || 'paste the value') + '"></div>';
    });
    const badges = (p.active ? '<span class="badge badge-green">Active for checkout</span>' : '')
      + ' ' + (p.configured ? '<span class="badge badge-green">Connected</span>' : '<span class="badge" style="background:#fef3c7;color:#92400e">Not connected</span>');
    return '<div style="border:1px solid var(--border);border-radius:8px;padding:14px;margin-bottom:12px">'
      + '<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap">'
      + '<div><strong>' + x(p.name) + '</strong> ' + badges + '</div>'
      + '<div style="font-size:11px;color:var(--muted)">Webhook address: <code>' + x(p.webhook_url || '') + '</code></div></div>'
      + '<p style="font-size:12px;color:var(--muted);margin:8px 0">' + x(p.description || '') + '</p>'
      + '<form onsubmit="window._procSave(\'' + id + '\');return false;" style="display:flex;gap:8px;flex-wrap:wrap;align-items:flex-end">'
      + fields
      + '<button type="submit" class="btn btn-primary btn-sm">Save</button>'
      + '<button type="button" class="btn btn-secondary btn-sm" onclick="window._procTest(\'' + id + '\')" title="Proves the credential with a read/query call only. It cannot move money.">Test connection</button>'
      + (p.active ? '' : '<button type="button" class="btn btn-secondary btn-sm" onclick="window._procUse(\'' + id + '\')" title="Checkout uses the active processor. This writes a setting; nothing is deployed.">Use for checkout</button>')
      + '</form><div id="proc-msg-' + id + '" style="display:none;font-size:12px;margin-top:8px"></div></div>';
  }).join('');
  return '<div class="card" style="margin-bottom:20px" id="payment-processors-card">'
    + '<h2 style="font-size:16px;font-weight:600;margin-bottom:12px">Payment processors</h2>'
    + '<p style="font-size:12px;color:var(--muted);margin-bottom:8px">Hold up to three processors side by side — <strong>Stripe direct</strong>, <strong>NMI</strong> and <strong>Electronic Payments (EPI)</strong> — and choose exactly one that checkout uses. Keys and companion secrets are encrypted at rest and only ever read back masked. <strong>Test connection</strong> proves a credential with a read or query call the provider documents; it never creates a charge.</p>'
    + '<p style="font-size:12px;color:var(--muted);margin-bottom:12px">Active for checkout: ' + activeLine + '</p>'
    + slots + '</div>';
}

async function renderProviderKeys() {
  let keys = [], payments = [], catalog = [];
  try { keys = await api('/provider-keys'); } catch(e) { keys = []; }
  if (!Array.isArray(keys)) keys = keys.items || keys.data || [];
  try { payments = await api('/payment-providers'); } catch(e) { payments = []; }
  if (!Array.isArray(payments)) payments = payments.items || [];
  try { catalog = await api('/available-providers'); } catch(e) { catalog = []; }
  if (!Array.isArray(catalog)) catalog = [];
  // Payment processor slots (kanban t_a1329c01): a failure here must not blank the rest of the
  // screen, so the card simply does not render and the reason is reported by its own actions.
  try { PROC_STATE.doc = await api('/payment-processors'); } catch(e) { PROC_STATE.doc = null; }
  // kanban t_c10c05b6 — the API serves OBJECTS ({key,name,coming_soon,credential_note,...}); the old
  // `typeof p === 'string'` filter always yielded [] and fell through to a hardcoded list of
  // providers this app does not even have (stripe, gemini, anthropic, twilio). Read the real key,
  // and keep coming_soon rows out of the picker because the API now refuses a key for them.
  // kanban t_2a019b99 — a row carrying credential_note is read from ANOTHER surface (the email rows
  // resolve from the Email Provider setting, never from provider_keys), so the API refuses a key for
  // it too and it must stay out of the picker.
  _providerComingSoon = (catalog || []).filter(p => p && p.coming_soon === true).map(p => p.name);
  _providerElsewhere = (catalog || []).filter(p => p && p.credential_note).map(p => p.name + ' (' + p.credential_note + ')');
  _providerCatalog = (catalog || [])
    .filter(p => p && typeof p === 'object' && p.key && p.coming_soon !== true && !p.credential_note).map(p => p.key);
  if (_providerCatalog.length === 0) _providerCatalog = ['coreswift','incentiveswift'];

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:8px">
      <h1 style="font-size:22px;font-weight:700">🔑 Provider Keys</h1>
    </div>
    <p style="font-size:13px;color:var(--muted);margin:0 0 16px">Credentials for third-party providers (AI, email, SMS, payments) are stored per tenant in the database and read at call time — no provider is hardwired. Keys are shown masked. The <strong>Encrypted</strong> column states the <strong>measured</strong> at-rest state of the saved copy: <strong>encrypted</strong> means a copy of the database cannot yield it, <strong>in the clear</strong> means it is readable as it stands (it arrived from a restored dump, a manual write or a rotation tool) — saving it again from the form below encrypts it.</p>

    <div class="card" style="margin-bottom:20px">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:12px">Provider credentials</h2>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>Provider</th><th>Base URL</th><th>Key</th><th>Encrypted</th><th>Added</th><th>Actions</th></tr></thead>
        <tbody>${keys.length === 0 ? `<tr><td colspan="6" style="text-align:center;color:var(--muted);padding:18px">No provider keys configured</td></tr>`
          : keys.map(k => {
            const prov = _rowField(k, 'provider', 0);
            const base = _rowField(k, 'base_url', 2);
            const key = _rowField(k, 'api_key_masked', 1);
            const created = (_rowField(k, 'created_at', 3) || '').toString().slice(0, 10);
            return `<tr>
              <td><span class="badge badge-blue">${x(prov)}</span></td>
              <td><code style="font-size:11px">${x(base || '—')}</code></td>
              <td><code style="font-size:11px">${x(key || '—')}</code></td>
              <td>${_postureCell(_rowField(k, 'api_key_set'), _rowField(k, 'api_key_sealed'))}</td>
              <td style="font-size:12px;color:var(--muted)">${x(created || '—')}</td>
              <td><button class="btn btn-secondary btn-xs" onclick="window._testProviderKey('${x(prov)}')" title="Probe this credential. A CoreSwift key makes a real call to the hub and reports what the key can see; any other provider reports whether a readable key is stored.">Test</button> <button class="btn btn-danger btn-xs" onclick="window._deleteProviderKey('${x(prov)}')">Delete</button> <span id="prov-test-${x(prov)}" style="font-size:11px;margin-left:6px;display:inline-block;max-width:340px;vertical-align:middle"></span></td>
            </tr>`;
          }).join('')}</tbody>
      </table></div>
      <form id="provider-key-form" style="display:flex;gap:8px;flex-wrap:wrap;align-items:flex-end;margin-top:14px">
        <div class="form-group" style="margin:0;min-width:170px">
          <label class="form-label">Provider</label>
          <input aria-label="Provider" class="input" name="provider" list="provider-catalog" placeholder="e.g. coreswift" required>
          <datalist id="provider-catalog">${_providerCatalog.map(p => `<option value="${x(p)}">`).join('')}</datalist>
        </div>
        <div class="form-group" style="margin:0;min-width:220px;flex:1">
          <label class="form-label">API Key</label>
          <input aria-label="API Key" class="input" name="api_key" type="password" placeholder="paste the provider key" autocomplete="off" required>
        </div>
        <div class="form-group" style="margin:0;min-width:200px;flex:1">
          <label class="form-label">Base URL (optional)</label>
          <input aria-label="Base URL (optional)" class="input" name="base_url" placeholder="https://api.example.com">
        </div>
        <button type="submit" class="btn btn-primary btn-sm">Save Key</button>
      </form>
      ${(_providerElsewhere && _providerElsewhere.length)
        ? `<p style="font-size:12px;color:var(--muted);margin-top:10px">Set up elsewhere — ${x(_providerElsewhere.join(', '))}, so this form refuses a key for them. <!-- kanban t_2a019b99: every row carrying credential_note is an email row today, so the jump target below is the Email Provider card (Email Templates view). Add a target per note if a non-email row ever gets one. -->See <a href="#" onclick="window._goEmailProvider();return false">Email Templates → Email Provider</a> for the system-wide sender. <!-- kanban t_7ac7ceb5: the card above writes the INSTALLATION's mail row; a workspace may store its own sender, and that door is in the workspace's own console (Settings → Email provider), which the customer console links to. -->Each workspace can also send through its own provider — set in that workspace's console under <strong>Settings → Email provider</strong>.</p>`
        : ''}
      ${(_providerComingSoon && _providerComingSoon.length)
        ? `<p style="font-size:12px;color:var(--muted);margin-top:10px">Coming Soon — not connectable, because nothing in this app reads their key: ${x(_providerComingSoon.join(', '))}. Listed so you know they are planned, not missing.</p>`
        : ''}
    </div>

    ${_processorCard()}
    <div class="card">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:12px">Payment providers</h2>
      <p style="font-size:12px;color:var(--muted);margin-bottom:12px">The secret key and the webhook signing secret are never shown back in full, and the <strong>Encrypted</strong> column states whether the saved copy is encrypted at rest.</p>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>Provider</th><th>Key</th><th>Signing secret</th><th>Encrypted</th><th>Status</th><th>Actions</th></tr></thead>
        <tbody>${payments.length === 0 ? `<tr><td colspan="6" style="text-align:left;color:var(--muted);padding:18px;line-height:1.5">No payment provider is configured, so nothing on the pricing page can be bought right now — every press on Upgrade is recorded as a purchase request instead of a charge. Two ways to switch selling on: paste a Stripe secret key (and its webhook signing secret) below, or open Plans and paste a payment link on each plan you want to sell today; a plan that carries its own link is sold without any key on this install.</td></tr>`
          : payments.map(p => {
            const ptype = _rowField(p, 'provider_type', 2);
            const key = _rowField(p, 'api_key_masked', 3);
            const active = _rowField(p, 'is_active', 4);
            // A provider with a key but no signing secret LOOKS complete and cannot verify a single
            // payment, so the gap is shown rather than hidden.
            const wh = p && (p.webhook_secret_set === true || p.webhook_secret_set === 'true');
            return `<tr>
              <td><span class="badge badge-blue">${x(ptype)}</span></td>
              <td><code style="font-size:11px">${x(key || '—')}</code></td>
              <td>${wh ? '<span class="badge badge-green">Set</span>' : '<span class="badge badge-red">Missing</span>'}</td>
              <td style="font-size:11px;white-space:nowrap" data-pp-posture>key ${_postureCell(p && p.api_key_set, p && p.api_key_sealed)} webhook ${_postureCell(p && p.webhook_secret_set, p && p.webhook_secret_sealed)}</td>
              <td><span class="badge ${active ? 'badge-green' : 'badge-red'}">${active ? 'Active' : 'Inactive'}</span></td>
              <td><button class="btn btn-secondary btn-xs" onclick="window._testPaymentProvider('${x(ptype)}','')">Test stored key</button> <button class="btn btn-secondary btn-xs" data-pp-toggle="${x(ptype)}" onclick="window._togglePaymentProvider('${x(ptype)}', ${(active === true || active === 'true') ? 'false' : 'true'})">${(active === true || active === 'true') ? 'Pause' : 'Resume'}</button> <button class="btn btn-danger btn-xs" onclick="window._deletePaymentProvider('${x(ptype)}')">Delete</button></td>
            </tr>`;
          }).join('')}</tbody>
      </table></div>
      <form id="payment-provider-form" style="display:flex;gap:8px;flex-wrap:wrap;align-items:flex-end;margin-top:14px">
        <div class="form-group" style="margin:0;min-width:170px">
          <label class="form-label">Provider type</label>
          <input aria-label="Provider type" class="input" name="provider_type" list="payment-catalog" placeholder="e.g. stripe" required>
          <datalist id="payment-catalog"><option value="stripe"></datalist><div style="font-size:11px;color:#64748b;margin-top:4px">Stripe is the only provider this installation can charge with. A PayPal, Mintbird or Groovesell key would save but could not take a payment, so those are not offered here.</div>
        </div>
        <div class="form-group" style="margin:0;min-width:260px;flex:1">
          <label class="form-label">Secret key</label>
          <input aria-label="Secret key" class="input" name="api_key" type="password" placeholder="paste the payment secret key" autocomplete="off">
        </div>
        <div class="form-group" style="margin:0;min-width:260px;flex:1">
          <label class="form-label">Webhook signing secret</label>
          <input aria-label="Webhook signing secret" class="input" name="webhook_secret" type="password" placeholder="whsec_… — required, or no payment can be verified" autocomplete="off">
        </div>
        <button type="submit" class="btn btn-primary btn-sm">Save Provider</button>
        <button type="button" class="btn btn-secondary btn-sm" id="payment-test-btn" title="Asks Stripe whether the key in the box works, without saving it.">Test key</button>
        <p style="width:100%;margin:6px 0 0;font-size:12px;color:#64748b">Leave either field blank to keep the value already stored. Stripe's signing secret is on the webhook endpoint page in the Stripe dashboard, and the exact endpoint to register there is written out in the Admin Guide under "Taking payments (Stripe)". Payments are refused, with the reason recorded, until the signing secret is saved.</p>
      </form>
    </div>
  </div>`;
}

window._deleteProviderKey = async function(provider) {
  if (!confirm('Delete the ' + provider + ' key?')) return;
  try { await api('/provider-keys/' + encodeURIComponent(provider), { method: 'DELETE' }); showToast('Provider key deleted', 'success'); renderView(); }
  catch(e) { showToast(e.message, 'error'); }
};

/* The backend has served POST /provider-keys/:provider/test since this screen shipped, and the
   console never called it: a credential could be saved, and NOTHING on this page could say whether
   the provider actually answers to it — an operator pasting a key had no way to tell a working key
   from a typo until a customer's lead silently failed to sync (kanban cron 2026-11-25). One Test
   button per saved row, and the answer printed is the API's own sentence: for CoreSwift the probe
   is a REAL hub call that reports how many lists the key can see; for every other provider it
   reports whether a readable key is stored, and says so instead of claiming a validation the app
   cannot perform. The result is painted in the row and toasted with reRender=false so the row does
   not disappear before it can be read. */
window._testProviderKey = async function(provider) {
  const cell = document.getElementById('prov-test-' + provider);
  if (cell) { cell.textContent = 'Testing…'; cell.style.color = 'var(--muted)'; }
  try {
    const r = await api('/provider-keys/' + encodeURIComponent(provider) + '/test', { method: 'POST' });
    const valid = !!(r && r.valid);
    const sentence = (r && r.detail) || (valid ? 'Credential accepted' : 'The provider refused this credential');
    if (cell) { cell.textContent = sentence; cell.style.color = valid ? 'var(--success)' : 'var(--danger)'; }
    showToast(provider + ': ' + sentence, valid ? 'success' : 'error', false);
  } catch (e) {
    if (cell) { cell.textContent = e.message; cell.style.color = 'var(--danger)'; }
    showToast(provider + ': ' + e.message, 'error', false);
  }
};

window._deletePaymentProvider = async function(ptype) {
  if (!confirm('Delete the ' + ptype + ' payment provider?')) return;
  try { await api('/payment-providers/' + encodeURIComponent(ptype), { method: 'DELETE' }); showToast('Payment provider deleted', 'success'); renderView(); }
  catch(e) { showToast(e.message, 'error'); }
};

// Pause / resume WITHOUT deleting. Every read of payment_providers requires is_active = true, so a
// paused provider stops the Upgrades button charging while the encrypted key and the webhook signing
// secret stay exactly where they are. Before this the only way to stop payments was Delete, which
// threw both secrets away and made pausing a full re-entry.
window._togglePaymentProvider = async function(ptype, makeActive) {
  const verb = makeActive ? 'resume' : 'pause';
  if (!confirm((makeActive ? 'Resume' : 'Pause') + ' the ' + ptype + ' payment provider? ' +
      (makeActive ? 'Upgrades will charge normally again.'
                  : 'New upgrades will be refused, with the reason recorded, until you resume it. Your saved key is kept.'))) return;
  try {
    const r = await api('/payment-providers/' + encodeURIComponent(ptype), { method: 'PATCH', body: JSON.stringify({ is_active: makeActive }) });
    if (r) showToast('Payment provider ' + (makeActive ? 'resumed' : 'paused'), 'success');
    else showToast('Could not ' + verb + ': ' + (LAST_ERR || 'unknown error'), 'error');
    renderView();
  } catch(e) { showToast(e.message, 'error'); }
};

// kanban t_6a192c06 — find out whether a payment key works BEFORE it matters. A raw fetch, NOT api():
// a refusal is a 424 whose BODY carries the provider's own sentence, while api() throws on !res.ok
// and would show the operator a short code instead of the reason Stripe gave.
// The key itself is never echoed back — only the mask, and only when a key was actually used.
window._testPaymentProvider = async function(ptype, apiKey) {
  const p = String(ptype || '').trim();
  if (!p) { showToast('Choose a provider type first', 'error', false); return; }
  const usingBox = !!(apiKey && String(apiKey).trim());
  showToast('Testing the ' + p + ' key with ' + (usingBox ? 'the key in the box' : 'the stored key') + '\u2026', 'info', false);
  try {
    const res = await fetch(API_BASE + '/payment-providers/' + encodeURIComponent(p) + '/test', {
      method: 'POST',
      headers: Object.assign({ 'Content-Type': 'application/json' }, TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}),
      body: JSON.stringify({ api_key: usingBox ? String(apiKey).trim() : '' })
    });
    let j = {};
    try { j = await res.json(); } catch (e) { j = {}; }
    const tail = j.api_key_masked ? ' (key ' + j.api_key_masked + ')' : '';
    showToast((j.message || (res.ok ? 'Key accepted' : 'The test could not run')) + tail, res.ok ? 'success' : 'error', false);
  } catch (err) {
    showToast('Could not run the key test: ' + ((err && err.message) ? err.message : err), 'error', false);
  }
};

function bindProviderKeys() {
  const kf = document.getElementById('provider-key-form');
  if (kf) kf.addEventListener('submit', async (e) => {
    e.preventDefault();
    const data = Object.fromEntries(new FormData(e.target));
    if (!data.base_url) delete data.base_url;
    try {
      // ONE call. POST /provider-keys upserts (ON CONFLICT (tenant_id, provider) DO UPDATE) and a
      // BLANK api_key KEEPS the stored one -- the promise the field's help text makes. The DELETE
      // that used to sit here destroyed the row first, so a blank key really did wipe the stored
      // credential and the request then answered 400 "api_key required" (measured live 2026-10-11).
      // Re-keying needs no delete: the upsert replaces exactly what it is given.
      await api('/provider-keys', { method: 'POST', body: JSON.stringify(data) });
      showToast('Provider key saved', 'success');
      renderView();
    } catch(err) { showToast(err.message, 'error'); }
  });

  const pf = document.getElementById('payment-provider-form');
  if (pf) pf.addEventListener('submit', async (e) => {
    e.preventDefault();
    const data = Object.fromEntries(new FormData(e.target));
    try {
      // ONE call. POST /payment-providers upserts and keeps a blank field's stored value
      // (COALESCE(NULLIF(EXCLUDED.api_key,''), payment_providers.api_key)) -- the promise this
      // form's own help text makes ("Leave either field blank to keep the value already stored").
      // The pre-DELETE that used to sit here destroyed the stored API key whenever the operator
      // left the Secret key box blank (measured live 2026-10-11: stored key length 0). Removing a
      // provider is the Delete button's job, never the Save form's.
      await api('/payment-providers', { method: 'POST', body: JSON.stringify(data) });
      showToast('Payment provider saved', 'success');
      renderView();
    } catch(err) { showToast(err.message, 'error'); }
  });

  // kanban t_6a192c06 — the box's own "Test key": the key in the field is tested as typed and is
  // never stored, so an operator can check a key before committing it (and a bad key can no longer
  // be discovered only by a customer).
  const pt = document.getElementById('payment-test-btn');
  if (pt && pf) pt.addEventListener('click', () => {
    const sel = pf.querySelector('input[name="provider_type"]');
    const box = pf.querySelector('input[name="api_key"]');
    window._testPaymentProvider(sel ? sel.value : '', box ? box.value : '');
  });
}

// ── API KEYS (kanban t_e033b249) ──────────────────────────────────────────────────────────────
// The durable bearer credential every FunnelSwift workspace auto-mints at signup. Until this
// screen the only way to read or rotate it was a psql session: `GET|POST /api/v1/api-keys` and
// its `/:id/reveal`, `/:id/regenerate` and `DELETE /:id` twins were served with no caller here.
// Response shapes measured from src/handlers/api_keys.rs:
//   GET    /api-keys                       -> { api_keys: [{id,name,key_prefix,created_at,
//                                                last_used_at,revoked_at,recoverable}] }
//   POST   /api-keys                       -> 201 {token,...} | 409 when a live key exists
//   POST   /api-keys/:id/reveal           -> { token, key_prefix }  (console session, one click, audited)
//   POST   /api-keys/:id/regenerate        -> {token,...}  (one atomic retire-then-mint)
//   DELETE /api-keys/:id                   -> revoke
// The server writes the audit rows itself (api_key_revealed / api_key_regenerated /
// api_key_revoked), so this screen never claims an audit it did not perform.
let API_KEYS_STATE = { list: null, err: null, token: null, tokenPrefix: '' };

async function fetchApiKeys() {
  try {
    const r = await api('/api-keys');
    API_KEYS_STATE.list = Array.isArray(r) ? r : ((r && r.api_keys) || []);
    API_KEYS_STATE.err = null;
  } catch (e) {
    API_KEYS_STATE.list = [];
    API_KEYS_STATE.err = (e && e.message) ? e.message : 'Could not load your keys.';
  }
}

function _apiKeyTokenModal(token, prefix) {
  API_KEYS_STATE.token = token || '';
  API_KEYS_STATE.tokenPrefix = prefix || '';
  STATE.modal = {
    title: 'Your API key',
    content: `<p style="font-size:12px;color:var(--muted);margin:0 0 10px">Prefix ${x(prefix || '')}. This key does not expire, and you can show it again at any time — each view is recorded.</p>
      <div class="form-group"><label class="form-label">Key</label>
        <input class="input" id="api-key-token" readonly value="${x(token || '')}" onfocus="this.select()">
      </div>
      <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:14px">
        <button class="btn btn-secondary btn-sm" onclick="window._closeModal()">Close</button>
        <button class="btn btn-primary btn-sm" onclick="window._apiKeyCopy()">Copy key</button>
      </div>`
  };
  renderApp();
}

window._apiKeyCopy = function () {
  const t = API_KEYS_STATE.token;
  if (!t) return;
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(t).then(
        () => showToast('Key copied to the clipboard', 'success', false),
        () => showToast('Select the key and copy it', 'info', false));
      return;
    }
  } catch (e) { /* fall through to the select-and-copy path */ }
  showToast('Select the key and copy it', 'info', false);
};

window._apiKeyView = async function (id) {
  if (!id) return;
  // Plan §6.2/§8 (David, 2026-11-25): View is ONE click from a valid console session — no password
  // re-prompt. Every view is recorded server-side (api_key_revealed).
  try {
    const r = await api('/api-keys/' + encodeURIComponent(id) + '/reveal', { method: 'POST', authRedirect: false });
    _apiKeyTokenModal(r && r.token, (r && r.key_prefix) || '');
  } catch (e) {
    showToast('Could not show the key: ' + ((e && e.message) ? e.message : 'unknown error'), 'error');
  }
};

// COPY = the same fetch, written to the clipboard and NEVER rendered (plan §6.3). Kept separate from
// View so the normal path never puts the secret in the DOM.
window._apiKeyCopy = async function (id) {
  if (!id) return;
  try {
    const r = await api('/api-keys/' + encodeURIComponent(id) + '/reveal', { method: 'POST', authRedirect: false });
    const t = (r && r.token) || '';
    if (!t) { showToast('The server returned no key to copy', 'error'); return; }
    mcpCopy(t);
  } catch (e) {
    showToast('Could not copy the key: ' + ((e && e.message) ? e.message : 'unknown error'), 'error');
  }
};

window._apiKeyRegenerate = async function (id) {
  if (!id) return;
  if (!confirm('Regenerate this key? The current key stops working immediately, so anything already wired up with it stops until you paste the new one in.')) return;
  try {
    const r = await api('/api-keys/' + encodeURIComponent(id) + '/regenerate', { method: 'POST', body: JSON.stringify({}) });
    API_KEYS_STATE.list = null;
    _apiKeyTokenModal(r && r.token, (r && r.key_prefix) || '');
  } catch (e) {
    showToast('Could not regenerate the key: ' + ((e && e.message) ? e.message : 'unknown error'), 'error');
  }
};

window._apiKeyRevoke = async function (id) {
  if (!id) return;
  if (!confirm('Revoke this key? Anything using it stops working at once. A workspace can then mint a fresh one.')) return;
  try {
    await api('/api-keys/' + encodeURIComponent(id), { method: 'DELETE' });
    API_KEYS_STATE.list = null;
    showToast('Key revoked', 'success');
  } catch (e) {
    showToast('Could not revoke the key: ' + ((e && e.message) ? e.message : 'unknown error'), 'error');
  }
};

window._apiKeyCreate = async function () {
  try {
    const r = await api('/api-keys', { method: 'POST', body: JSON.stringify({ name: 'API key' }) });
    API_KEYS_STATE.list = null;
    _apiKeyTokenModal(r && r.token, (r && r.key_prefix) || '');
  } catch (e) {
    API_KEYS_STATE.list = null;
    // The server's own sentence on the one-live-key path is "you already have a key — use
    // Regenerate". Printed as it arrived: the screen must not invent a softer story.
    showToast((e && e.message) ? e.message : 'Could not create a key.', 'error');
  }
};

async function renderApiKeys() {
  await fetchApiKeys();
  const list = API_KEYS_STATE.list || [];
  const live = list.filter(k => !k.revoked_at);
  const rows = list.map(k => `<tr>
      <td><strong>${x(k.name || 'API key')}</strong></td>
      <td><code style="font-size:11px">${x(k.key_prefix || '')}…</code></td>
      <td>${k.revoked_at ? '<span class="badge badge-red">revoked</span>' : '<span class="badge badge-green">active</span>'}
        ${k.recoverable === false ? '<span class="badge badge-yellow" title="This key was stored before keys could be displayed, so it cannot be shown. Regenerate it to get one you can copy.">cannot be displayed</span>' : ''}</td>
      <td style="font-size:12px;color:var(--muted)">${x(formatDate(k.created_at))}</td>
      <td style="font-size:12px;color:var(--muted)">${k.last_used_at ? x(formatDate(k.last_used_at)) : 'never'}</td>
      <td>${k.revoked_at ? '' : `<button class="btn btn-secondary btn-xs" onclick="window._apiKeyView('${x(k.id)}')">View</button>
        <button class="btn btn-secondary btn-xs" onclick="window._apiKeyCopy('${x(k.id)}')">Copy</button>
        <button class="btn btn-secondary btn-xs" onclick="window._apiKeyRegenerate('${x(k.id)}')">Regenerate</button>
        <button class="btn btn-danger btn-xs" onclick="window._apiKeyRevoke('${x(k.id)}')">Revoke</button>`}</td>
    </tr>`).join('');

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:8px">
      <h1 style="font-size:22px;font-weight:700">🔑 API Keys</h1>
      ${live.length ? '' : `<button class="btn btn-primary btn-sm" onclick="window._apiKeyCreate()">Create an API key</button>`}
    </div>
    <p style="font-size:13px;color:var(--muted);margin:0 0 16px">This workspace's key for the FunnelSwift API and MCP server. It is created with your account, it never expires, and you can view or copy it again at any time — View shows it in one click and Copy puts it on your clipboard without showing it. Every view is recorded.</p>
    ${API_KEYS_STATE.err ? `<div class="card" style="border-color:#fca5a5;margin-bottom:16px"><div style="font-size:13px;color:#991b1b">${x(API_KEYS_STATE.err)}</div></div>` : ''}
    ${API_KEYS_STATE.list === null ? `<div class="empty"><div class="icon">⏳</div><div class="title">Loading…</div></div>` : ''}
    ${list.length === 0 ? `<div class="empty"><div class="icon">🔑</div><div class="title">No API key yet</div><div class="desc">Minting one makes this workspace's API usable from your own tools.</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Key prefix</th><th>Status</th><th>Created</th><th>Last used</th><th>Actions</th></tr></thead>
      <tbody>${rows}</tbody>
    </table></div></div>`}
    ${live.length ? `<p style="font-size:12px;color:var(--muted);margin-top:12px">One live key per workspace. To replace it, press Regenerate — the old key stops working at the same moment the new one starts. Revoking retires it and lets the workspace mint a fresh one.</p>` : ''}
  </div>`;
}

function bindApiKeys() { /* actions are window-level handlers so the table rows survive a re-render */ }

// ── MCP — connect your AI tools (kanban t_aeefb4fb, 2026-11-24) ─────────────────────────────────
// FunnelSwift serves its OWN MCP door at https://app.funnelswift.net/mcp, built on the shared
// mcp-door crate. The credential is this workspace's OWN API key (the one the API Keys screen
// mints), looked up by sha256 hex on every call, so a revoke or a cancelled workspace kills it at
// once. Eleven reads and twelve writes (create/update/archive for funnels, pages, leads and tags —
// fleet MCP standard §9), each scoped to the caller's workspace; there is no free-form SQL door and
// no operator tool, and a foreign id answers not_found exactly like a missing one. This list is the
// door's real registration list; `src/mcp_guard.rs` fails the build's tests if the two drift, and
// www-app/index.html prints the same twenty-three.
const MCP_ENDPOINT = 'https://app.funnelswift.net/mcp';
const MCP_TOOLS = [
  ['list_funnels', 'your funnels — name, slug, headline, views, live or paused'],
  ['list_pages', 'landing pages — title, slug, template, block count, last edit'],
  ['get_page', "one landing page's settings (never its password hash or layout)"],
  ['page_stats', 'per-page daily views, clicks, shares, QR scans and unique visitors'],
  ['list_leads', 'leads — name, email, phone, stage and score'],
  ['lead_events', 'what a lead did — the event, the page, the time'],
  ['list_form_submissions', 'every capture-form submission'],
  ['list_tags', 'your tags and the group each one sits in'],
  ['list_email_domains', 'your sending domains and whether each is verified'],
  ['list_invoices', 'your invoices — amount, status, due and paid dates'],
  ['list_affiliate_products', 'affiliate products you can promote, and your commission'],
  ['create_funnel', 'make a funnel — name required, page copy optional'],
  ['update_funnel', "change a funnel's name, copy, phone prompt or pause switch"],
  ['archive_funnel', "pause a funnel's public page without deleting it"],
  ['create_page', 'make a landing page — title required, slug allocated for you'],
  ['update_page', "change a landing page's title, copy, theme, colours or blocks"],
  ['archive_page', 'stop a landing page serving without deleting it'],
  ['create_lead', 'add a lead — name, email, phone, company, source, tags'],
  ['update_lead', "change a lead's fields, stage, status or tags"],
  ['archive_lead', 'archive a lead (status becomes archived; nothing is deleted)'],
  ['create_tag', "make a tag, within the plan's tag allowance"],
  ['update_tag', 'rename or recolour a tag, or move it between groups'],
  ['archive_tag', 'remove a tag only when hard_delete is true — it has no archive state']
];
function mcpConfigText() {
  return JSON.stringify({ mcpServers: { funnelswift: { type: 'http', url: MCP_ENDPOINT,
    headers: { Authorization: 'Bearer YOUR_API_KEY' } } } }, null, 2);
}
function mcpCopy(text) {
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(() => showToast('Copied'),
      () => showToast('Copy blocked — select the text and copy it', 'error'));
  } else showToast('Copy blocked — select the text and copy it', 'error');
}
async function renderMcp() {
  let keys = [], err = null;
  try {
    const r = await api('/api-keys');
    keys = (Array.isArray(r) ? r : ((r && r.api_keys) || [])).filter(k => !k.revoked_at);
  } catch (e) { err = (e && e.message) ? e.message : "Could not read this workspace's API keys."; }
  const cfg = mcpConfigText();
  const keyBlock = err
    ? `<div style="font-size:13px;color:#991b1b">${x(err)}</div>`
    : (keys.length
      ? `<p style="font-size:13px;color:var(--muted);margin:0 0 8px">Use one of these as the Bearer token. Only the prefix is listed. <b>View</b> shows the whole key in one click (every view is recorded) and <b>Copy</b> puts it on your clipboard without showing it. To rotate a key, use the <b>API Keys</b> screen — this screen never rotates it.</p>
        <div class="table-wrap"><table class="table"><thead><tr><th>Name</th><th>Key prefix</th><th>Actions</th></tr></thead><tbody>${
          keys.map(k => `<tr><td><strong>${x(k.name || 'API key')}</strong></td><td><code style="font-size:11px">${x(k.key_prefix || '')}…</code></td>
            <td><button class="btn btn-secondary btn-xs" onclick="window._apiKeyView('${x(k.id)}')">View</button>
            <button class="btn btn-secondary btn-xs" onclick="window._apiKeyCopy('${x(k.id)}')">Copy</button></td></tr>`).join('')
        }</tbody></table></div>`
      : `<p style="font-size:13px;color:var(--muted);margin:0">No active API key on this workspace yet. Create one on <b>API Keys</b>, then come back — the MCP server accepts that key as a Bearer token.</p>`);
  const rows = MCP_TOOLS.map(t => `<tr>
      <td><code style="font-size:11px">${x(t[0])}</code></td>
      <td style="font-size:12px">${x(t[1])}</td>
    </tr>`).join('');
  return `<div>
    <h1 style="font-size:22px;font-weight:700">🤖 MCP — connect your AI tools</h1>
    <p style="font-size:13px;color:var(--muted);margin:0 0 16px">Point any MCP client — Claude Code, Cursor, Hermes, or your own agent — at the endpoint below and it can read this workspace's data. The client authenticates with this workspace's own API key, so it only ever sees this account. Everything here is read-only.</p>
    <div class="card" id="mcp-key-card" style="margin-bottom:16px">
      <div style="font-size:13px;font-weight:600;margin-bottom:6px">Your key</div>
      ${keyBlock}
    </div>
    <div class="card" style="margin-bottom:16px">
      <div style="font-size:13px;font-weight:600;margin-bottom:6px">Endpoint</div>
      <div style="display:flex;align-items:center;gap:8px">
        <code id="mcp-ep" style="font-size:12px;word-break:break-all;background:#f8fafc;border:1px solid #e2e8f0;border-radius:6px;padding:6px 8px;flex:1">${x(MCP_ENDPOINT)}</code>
        <button class="btn btn-secondary btn-sm" id="mcp-ep-copy">Copy</button>
      </div>
    </div>
    <div class="card" style="margin-bottom:16px">
      <div style="font-size:13px;font-weight:600;margin-bottom:6px">Client config — replace YOUR_API_KEY with the key above</div>
      <pre id="mcp-cfg" style="background:#0f172a;color:#e2e8f0;padding:12px;border-radius:8px;font-size:11px;overflow-x:auto;margin:0">${x(cfg)}</pre>
      <button class="btn btn-secondary btn-sm" id="mcp-cfg-copy" style="margin-top:8px">Copy config</button>
    </div>
    <div class="card">
      <div style="font-size:13px;font-weight:600;margin-bottom:4px">What it can do</div>
      <p style="font-size:12px;color:var(--muted);margin:0 0 10px">Twenty-three tools — eleven reads and twelve writes (create/update/archive for funnels, pages, leads and tags) — each scoped to the workspace that owns the key, so a client can only ever touch this account. Archive, not delete: a funnel or page is paused, a lead is marked archived, and a tag is deleted only when the client passes <code>hard_delete</code>. Every write is recorded with the key and the row; there is no free-form SQL door and no operator tool. The list below is the door's own registration list.</p>
      <div class="table-wrap"><table class="table"><thead><tr><th>Tool</th><th>What it answers</th></tr></thead><tbody>${rows}</tbody></table></div>
    </div>
  </div>`;
}
function bindMcp() {
  const ep = document.getElementById('mcp-ep-copy');
  if (ep) ep.onclick = () => mcpCopy(MCP_ENDPOINT);
  const cf = document.getElementById('mcp-cfg-copy');
  if (cf) cf.onclick = () => mcpCopy(mcpConfigText());
}

// (kanban t_5a3c2d9c) The Super Admin key-management screen (renderApiKeys + bindApiKeys +
// window._revokeKey) was RETIRED with the credential surface: its list, mint and revoke routes
// now answer 404. Removed with its nav item, its views entry and the bind dispatch case.

// ── SYSTEM SETTINGS (Super Admin only) ──
// MEASURED 2026-11-04: this screen used to render a "General Settings" card whose Default-Plan
// <select>, "Max Tenants Per User" <input>, "Registration Open" toggle and "Save Settings" button
// were ALL decorative — no reader in this file, no handler in src/, and `/api/v1/settings` is the
// tenant store, not a platform config. A previous pass removed the inert controls and said so on
// the screen instead of faking them.
//
// The backend now exists: GET|PUT /api/v1/admin/platform-settings (src/handlers/
// platform_settings_handler.rs, storage `system_settings.funnelswift_platform_settings`). TWO controls
// are rendered because only two have a real effect in THIS schema:
//   * Registration open — enforced at both signup doors. Closed refuses a NEW account with a
//     buyer-first sentence; existing accounts keep working.
//   * Default plan for a new workspace — decides the PRODUCT SIDE a signup with no plan of its own is
//     seated on. Only price-0 plans are offered, because a default seat is never a sale.
// The old third control, "max tenants per user", is deliberately NOT restored: one `users` row owns
// exactly one `tenants` row here, so a cap could neither admit nor refuse anything. The API states
// the same reason in `not_applicable`, so any client reading it learns the scope too.
async function renderSettings() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  let d = null, err = '';
  try { d = await api('/admin/platform-settings'); } catch (e) { err = e.message || String(e); }
  STATE.platformSettings = d;
  if (!d) {
    return `<div>
      <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">⚡ System Settings</h1>
      <div class="card"><div class="card-header"><span class="card-title">General Settings</span></div>
        <div class="empty" style="padding:24px 12px"><div class="icon">⚠️</div>
          <div class="title">Could not load the installation settings</div>
          <p style="color:var(--muted);font-size:13px">${esc(err)}</p></div></div></div>`;
  }
  const s = d.settings || {};
  const open = s.registration_open !== false;
  const plans = Array.isArray(d.seatable_plans) ? d.seatable_plans : [];
  const cur = s.default_plan_slug || '';
  const alertEmail = s.operator_alert_email || '';
  const payInstr = s.payment_instructions || '';
  const dp = d.default_plan || null;
  const opts = [`<option value="">— use the signup page&#39;s own plan —</option>`]
    .concat(plans.map(p => `<option value="${esc(p.slug)}"${p.slug === cur ? ' selected' : ''}>${esc(p.name)} — ${esc(p.slug)} (${esc(p.side)} side)</option>`))
    .join('');
  const notApplied = (dp && dp.seat_effective === false)
    ? `<div style="margin-top:10px;padding:10px 12px;border:1px solid #fecaca;background:#fef2f2;color:#991b1b;border-radius:10px;font-size:13px">⚠️ ${esc(dp.warning || 'The saved default plan is no longer usable.')}</div>`
    : '';
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">⚡ System Settings</h1>
    <div class="card">
      <div class="card-header"><span class="card-title">General Settings</span></div>
      <div style="padding:16px 18px">
        <div style="display:flex;align-items:flex-start;gap:12px;padding:12px 0;border-bottom:1px solid var(--border)">
          <input type="checkbox" id="ps-reg-open" ${open ? 'checked' : ''} style="margin-top:3px;width:16px;height:16px;cursor:pointer">
          <div>
            <label for="ps-reg-open" style="font-weight:600;cursor:pointer">New signups are ${open ? 'OPEN' : 'CLOSED'}</label>
            <div style="color:var(--muted);font-size:13px;margin-top:2px">
              When open, anyone can create a workspace from the public signup pages. When closed, a
              new signup is refused with a short message and <strong>nothing is created</strong> —
              existing customers keep signing in and working exactly as before.
            </div>
          </div>
        </div>
        <div style="padding:12px 0">
          <label for="ps-default-plan" style="font-weight:600;display:block;margin-bottom:4px">Default plan for a new workspace</label>
          <select aria-label="Default plan for a new workspace" id="ps-default-plan" class="input" style="max-width:420px">${opts}</select>
          <div style="color:var(--muted);font-size:13px;margin-top:6px">
            Applied only when a signup names no plan of its own — a visitor who picked a plan on the
            pricing page always gets what they chose. Only free (price-0) plans are offered: a default
            seat is not a sale, so nothing paid can be handed out by default.
          </div>
          ${notApplied}
        </div>
        <div style="padding:12px 0;border-top:1px solid var(--border)">
          <label for="ps-alert-email" style="font-weight:600;display:block;margin-bottom:4px">Email me when a customer signs up, asks to buy, or needs an answer</label>
          <input aria-label="Email me when a customer signs up, asks to buy, or needs an answer" id="ps-alert-email" class="input" type="email" autocomplete="off" placeholder="you@yourcompany.com" value="${esc(alertEmail)}" style="max-width:420px">
          <div style="color:var(--muted);font-size:13px;margin-top:6px">
            Three things reach this address the moment they happen: a new account signs up, a
            customer asks to buy a plan (while the installation cannot take a card, that ask is how a
            sale reaches you), and a customer writes to support. Each one is also recorded in its own
            list — Accounts, Plan requests and Support requests — so leaving the address empty only
            stops the emails, never the records.
          </div>
        </div>
        <div style="padding:12px 0;border-top:1px solid var(--border)">
          <label for="ps-pay-instructions" style="font-weight:600;display:block;margin-bottom:4px">How a customer pays you while card payments are off</label>
          <textarea aria-label="How a customer pays you while card payments are off" id="ps-pay-instructions" class="input" rows="4" placeholder="Example: Bank transfer to Swift Software LLC, account 1234567890, routing 021000021. Or Zelle to pay@yourcompany.com. Quote your workspace name so we can match it." style="max-width:520px;font-family:inherit;resize:vertical">${esc(payInstr)}</textarea>
          <div style="color:var(--muted);font-size:13px;margin-top:6px">
            Card payments are not switched on for this installation, so a customer who wants a paid
            plan asks instead of paying. These words are shown on that customer&rsquo;s Upgrade screen
            next to their request, and they are copied into the receipt email we send them, so they
            know exactly where to send the money and what to quote. Leave it empty and nothing is
            shown. Nothing here is charged automatically — you still activate the plan yourself once
            the money arrives.
          </div>
        </div>
        <div style="display:flex;align-items:center;gap:12px;margin-top:8px">
          <button class="btn btn-primary" id="ps-save">Save settings</button>
          <span id="ps-msg" style="font-size:13px"></span>
        </div>
      </div>
    </div>
    <div class="card" style="margin-top:16px">
      <div class="card-header"><span class="card-title">What is not here, and why</span></div>
      <div style="padding:16px 18px;color:var(--muted);font-size:13px">
        Plan pricing and gated features live under <strong>Plans</strong>; per-customer controls under
        <strong>Accounts</strong>. A per-user workspace cap is not offered because one account owns
        exactly one workspace in this app, so a cap has nothing it could admit or refuse.
      </div>
    </div>
  </div>`;
}
function bindSettings() {
  const box = $('ps-reg-open'), sel = $('ps-default-plan'), btn = $('ps-save'), msg = $('ps-msg');
  const alertIn = $('ps-alert-email');
  const payIn = $('ps-pay-instructions');
  if (!box || !btn) return;
  // The label states the CURRENT state, which only changes on save — so repaint it as the operator
  // ticks the box, rather than leaving the words disagreeing with the control.
  const paint = () => {
    const lab = document.querySelector('label[for="ps-reg-open"]');
    if (lab) lab.textContent = 'New signups are ' + (box.checked ? 'OPEN' : 'CLOSED');
  };
  box.addEventListener('change', paint);
  btn.addEventListener('click', async () => {
    btn.disabled = true;
    if (msg) { msg.textContent = 'Saving…'; msg.style.color = 'var(--muted)'; }
    try {
      const out = await api('/admin/platform-settings', {
        method: 'PUT',
        body: JSON.stringify({ registration_open: !!box.checked, default_plan_slug: sel ? (sel.value || null) : null, operator_alert_email: alertIn ? (alertIn.value || '') : null, payment_instructions: payIn ? (payIn.value || '') : null }),
      });
      const s = (out && out.settings) || {};
      // The status line is painted by this render, and renderView() below replaces the pane — so a
      // message written into #ps-msg is wiped a moment later (measured in the browser: the operator
      // pressed Save and read nothing). The console's own feedback channel is the toast, which
      // survives the repaint; the repainted toggle is the second, quieter confirmation that the
      // value came back from the server.
      showToast('Settings saved — new signups are ' + (s.registration_open ? 'OPEN' : 'CLOSED') +
        (s.default_plan_slug ? ' · default seat ' + s.default_plan_slug : ' · no default seat'),
        'success');
      renderView();
    } catch (e) {
      if (msg) { msg.textContent = 'Not saved: ' + (e.message || e); msg.style.color = '#b91c1c'; }
      btn.disabled = false;
    }
  });
}


// ═══════════════════════════════════════════════════════════════════
// CARD ANALYTICS — Views, UTM, Locations
// ═══════════════════════════════════════════════════════════════════
const ANALYTICS_COLORS = ['#6366f1','#10b981','#f59e0b','#ef4444','#8b5cf6','#06b6d4','#ec4899','#84cc16','#f97316','#14b8a6'];
let _analyticsChartInstances = {};

function destroyAnalyticsCharts() {
  Object.values(_analyticsChartInstances).forEach(c => { try { c.destroy(); } catch(e){} });
  _analyticsChartInstances = {};
}

// ── CARD ANALYTICS (Main Dashboard) ──
async function renderCardAnalytics() {
  let overview = null;
  /* A 402 here is the entitlement gate on GET /analytics/overview (has_analytics), NOT an empty
     report. The screen used to swallow every failure and then say "No tracking data yet. Share your
     cards to see analytics." — a false cause on a workspace whose plan simply does not include the
     feature. Measured 2026-10-11 on admin.funnelswift.net: a 402 rendered five zero stat-cards and
     the no-data line, with no hint that the plan is the reason. Name the plan limit instead. */
  let planGate = false;
  try { overview = await api('/analytics/overview'); }
  catch(e) { overview = null; planGate = String((e && e.message) || '') === '402'; }

  if (planGate) {
    return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">📊 Card Analytics</h1>
    <div class="card" style="padding:36px 24px;text-align:center">
      <div style="font-size:40px;line-height:1;margin-bottom:10px">🔒</div>
      <div style="font-size:16px;font-weight:600;margin-bottom:6px">Card Analytics is not included in this workspace's plan</div>
      <div style="color:var(--muted);font-size:13px;max-width:560px;margin:0 auto;line-height:1.6">
        Views, clicks and per-card conversion are a paid-plan feature. This is a plan limit, not an empty
        report — the numbers appear here once the workspace's plan includes analytics.
      </div>
    </div>
  </div>`;
  }

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">📊 Card Analytics</h1>

    <!-- Overview Cards -->
    <div class="stats-grid">
      <div class="stat-card" style="cursor:pointer" onclick="window._setState({subView:'cardList'})">
        <div class="stat-value">${overview?.total_cards||0}</div>
        <div class="stat-label">Total Cards</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${overview?.active_cards||0}</div>
        <div class="stat-label">Active Cards</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${(overview?.total_views||0).toLocaleString()}</div>
        <div class="stat-label">Total Views</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${(overview?.total_clicks||0).toLocaleString()}</div>
        <div class="stat-label">Total Clicks</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${(overview?.unique_visitors||0).toLocaleString()}</div>
        <div class="stat-label">Unique Visitors</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${(overview?.total_shares||0).toLocaleString()}</div>
        <div class="stat-label">Total Shares</div>
      </div>
      <div class="stat-card">
        <div class="stat-value">${(overview?.total_leaves||0).toLocaleString()}</div>
        <div class="stat-label">Exits</div>
      </div>
    </div>

    <!-- Charts Row -->
    <div style="display:grid;grid-template-columns:1fr 1fr;gap:20px;margin-top:20px">
      <!-- Daily Trend Chart -->
      <div class="card" style="padding:20px">
        <div class="card-header" style="padding:0;margin-bottom:12px">
          <span class="card-title">📈 Daily Views & Clicks (30 Days)</span>
        </div>
        <div style="height:250px">
          <canvas id="dailyTrendChart"></canvas>
        </div>
        ${(!overview?.daily_trend||overview.daily_trend.length===0)?'<div class="empty" style="padding:40px"><div class="icon">📭</div><div class="desc">No tracking data yet. Share your cards to see analytics.</div></div>':''}
      </div>

      <!-- Top Cards -->
      <div class="card" style="padding:20px">
        <div class="card-header" style="padding:0;margin-bottom:12px">
          <span class="card-title">🏆 Top Cards</span>
        </div>
        ${overview?.top_cards&&overview.top_cards.length>0 ? `<div style="max-height:250px;overflow-y:auto">
          <table class="table" style="font-size:12px">
            <thead><tr><th>Card</th><th>Type</th><th>Views</th><th>Clicks</th></tr></thead>
            <tbody>${overview.top_cards.map((c,i)=>`<tr style="cursor:pointer" onclick="window._setState({subView:'cardDetail',data:{cardId:'${c.card_id||c.id}'}})">
              <td><strong>${x(c.card_title||c.title||'Untitled')}</strong></td>
              <td><span class="badge badge-blue">${x(c.card_type||c.template_type||'card')}</span></td>
              <td>${(c.views||0).toLocaleString()}</td>
              <td>${(c.clicks||0).toLocaleString()}</td>
            </tr>`).join('')}</tbody>
          </table>
        </div>`:'<div class="empty" style="padding:40px"><div class="icon">📭</div><div class="desc">No card data yet</div></div>'}
      </div>
    </div>

    <!-- Top Countries -->
    ${overview?.top_countries&&overview.top_countries.length>0 ? `<div class="card" style="padding:20px;margin-top:20px">
      <div class="card-header" style="padding:0;margin-bottom:12px">
        <span class="card-title">🌍 Top Countries</span>
      </div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:12px">
        ${overview.top_countries.map(c=>`<div style="display:flex;align-items:center;gap:8px;padding:8px 12px;background:#f8fafc;border-radius:8px">
          <span style="font-size:20px">${countryFlag(c.country||'')}</span>
          <div style="flex:1"><strong>${x(c.country||'Unknown')}</strong></div>
          <div style="font-weight:600;color:var(--primary)">${(c.count||0).toLocaleString()}</div>
        </div>`).join('')}
      </div>
    </div>`:''}

    <!-- Sub-Views -->
    ${STATE.subView==='cardList' ? await renderCardList() : ''}
    ${STATE.subView==='cardDetail' ? await renderCardDetail() : ''}
  </div>`;
}

function bindCardAnalytics() {
  // Draw daily trend chart if data exists
  setTimeout(async () => {
    let overview = null;
    try { overview = await api('/analytics/overview'); } catch(e) { return; }
    const canvas = document.getElementById('dailyTrendChart');
    if (!canvas || !overview?.daily_trend?.length) return;
    destroyAnalyticsCharts();
    const dates = overview.daily_trend.map(d => fmtDayLabel(d.date));
    const views = overview.daily_trend.map(d => d.views||0);
    const clicks = overview.daily_trend.map(d => d.clicks||0);
    _analyticsChartInstances.dailyTrend = new Chart(canvas, {
      type: 'line',
      data: {
        labels: dates,
        datasets: [
          { label: 'Views', data: views, borderColor: '#6366f1', backgroundColor: 'rgba(99,102,241,0.1)', fill: true, tension: 0.3, pointRadius: 1 },
          { label: 'Clicks', data: clicks, borderColor: '#10b981', backgroundColor: 'rgba(16,185,129,0.1)', fill: true, tension: 0.3, pointRadius: 1 }
        ]
      },
      options: { responsive: true, maintainAspectRatio: false, plugins: { legend: { position: 'bottom', labels: { boxWidth:12, padding:16 } } }, scales: { y: { beginAtZero: true, ticks: { precision:0 } } } }
    });
  }, 100);
}

// ── CARD LIST (Sub-view) ──
async function renderCardList() {
  /* This screen says "All Cards", but it read the WORKSPACE-scoped `/kinetic/cards`, so an operator
     saw only their own workspace's cards and every other customer's cards were invisible (measured
     2026-10-20: `/kinetic/cards` -> 0 rows for a fresh operator, while `/admin/kinetic-cards` -> 7
     cards across 3 workspaces). The admin route existed with no door onto it. The per-card
     Stats/UTM panes are still workspace-scoped READS/WRITES, so they are offered only on the
     operator's own cards; a foreign card is shown, labelled with its workspace, and not editable. */
  const ownTenant = (typeof USER !== 'undefined' && USER && USER.tenant_id) ? USER.tenant_id : '';
  let cards = [];
  try { const r = await api('/admin/kinetic-cards'); cards = Array.isArray(r)?r:(r?.cards||r?.data||[]); } catch(e) { cards = []; }

  return `<div class="card" style="padding:20px;margin-top:20px">
    <div class="card-header" style="padding:0;margin-bottom:12px;display:flex;justify-content:space-between;align-items:center">
      <span class="card-title">📋 All Cards</span>
      <button class="btn btn-sm" onclick="window._setState({subView:null})" style="background:var(--border)">✕ Close</button>
    </div>
    ${cards.length===0?'<div class="empty"><div class="desc">No cards found</div></div>':`<div class="table-wrap"><table class="table" style="font-size:12px">
      <thead><tr><th>Card</th><th>Workspace</th><th>Type</th><th>Slug</th><th>Views</th><th>UTM</th><th>Actions</th></tr></thead>
      <tbody>${cards.map(c=>`<tr>
        <td><strong>${x(c.title||'Untitled')}</strong>${c.is_active===false?' <span class="badge" style="background:#e2e8f0">inactive</span>':''}</td>
        <td>${x(c.tenant_name||'Unknown')}</td>
        <td><span class="badge badge-blue">${x(c.template_type||c.type||'card')}</span></td>
        <td><code style="font-size:11px">${x(c.slug)}</code></td>
        <td>${(c.view_count||c.views||0).toLocaleString()}</td>
        <td>${c.utm_source?`<span class="badge badge-green">${x(c.utm_source)}</span>`:`<span class="badge" style="background:#e2e8f0">None</span>`}</td>
        <td>
          ${(!ownTenant||c.tenant_id===ownTenant)?`<button class="btn btn-primary btn-xs" onclick="window._setState({subView:'cardDetail',data:{cardId:'${c.id}'}})">📊 Stats</button>
          <button class="btn btn-xs" onclick="window._setState({view:'cardUtmBuilder',data:{cardId:'${c.id}'}})" style="background:var(--warning);color:#fff;margin-left:4px">🔗 UTM</button>`
          :`<span style="color:var(--muted,#94a3b8);font-size:11px">other workspace</span>`}
        </td>
      </tr>`).join('')}</tbody>
    </table></div>`}
  </div>`;
}

// ── CARD DETAIL (Per-Card Analytics) ──
async function renderCardDetail() {
  const cardId = STATE.data?.cardId;
  if (!cardId) return '<div class="empty"><div class="icon">⚠️</div><div class="title">No card selected</div></div>';

  let data = null;
  try { data = await api('/card-analytics/'+cardId); } catch(e) { data = null; }

  if (!data) return '<div class="empty"><div class="icon">⚠️</div><div class="title">Failed to load card analytics</div></div>';

  return `<div class="card" style="padding:20px;margin-top:20px">
    <div class="card-header" style="padding:0;margin-bottom:16px;display:flex;justify-content:space-between;align-items:center">
      <span class="card-title">📋 ${x(data.card_title||'Card')} — Detail</span>
      <div>
        <button class="btn btn-primary btn-sm" onclick="window._setState({view:'cardUtmBuilder',data:{cardId:'${cardId}'}})">🔗 UTM Builder</button>
        <button class="btn btn-sm" onclick="window._setState({subView:null})" style="background:var(--border);margin-left:8px">✕ Close</button>
      </div>
    </div>

    <!-- Stat Cards -->
    <div class="stats-grid">
      <div class="stat-card"><div class="stat-value">${(data.total_views||0).toLocaleString()}</div><div class="stat-label">Total Views</div></div>
      <div class="stat-card"><div class="stat-value">${(data.total_clicks||0).toLocaleString()}</div><div class="stat-label">Total Clicks</div></div>
      <div class="stat-card"><div class="stat-value">${(data.total_shares||0).toLocaleString()}</div><div class="stat-label">Shares</div></div>
      <div class="stat-card"><div class="stat-value">${(data.unique_visitors||0).toLocaleString()}</div><div class="stat-label">Unique Visitors</div></div>
      <div class="stat-card"><div class="stat-value">${(data.today_views||0).toLocaleString()}</div><div class="stat-label">Today</div></div>
      <div class="stat-card"><div class="stat-value">${(data.this_week_views||0).toLocaleString()}</div><div class="stat-label">This Week</div></div>
    </div>

    <!-- Charts -->
    <div style="display:grid;grid-template-columns:1fr 1fr;gap:20px;margin-top:20px">
      <div class="card" style="padding:16px">
        <div class="card-title" style="font-size:14px;margin-bottom:12px">📈 Daily Views (30 Days)</div>
        <div style="height:220px"><canvas id="cardDailyChart"></canvas></div>
      </div>
      <div class="card" style="padding:16px">
        <div class="card-title" style="font-size:14px;margin-bottom:12px">📊 Event Breakdown</div>
        <div style="height:220px"><canvas id="cardEventsChart"></canvas></div>
        ${(!data.events_by_type||data.events_by_type.length===0)?'<div class="empty" style="padding:20px"><div class="desc">No events recorded</div></div>':''}
      </div>
    </div>

    <!-- UTM Sources -->
    ${data.utm_sources&&data.utm_sources.length>0 ? `<div style="margin-top:20px">
      <div class="card-title" style="font-size:14px;margin-bottom:8px">🔗 UTM Sources</div>
      <div class="table-wrap"><table class="table" style="font-size:12px">
        <thead><tr><th>Source</th><th>Medium</th><th>Campaign</th><th>Hits</th></tr></thead>
        <tbody>${data.utm_sources.map(u=>`<tr><td>${x(u.utm_source||'-')}</td><td>${x(u.utm_medium||'-')}</td><td>${x(u.utm_campaign||'-')}</td><td><strong>${u.count||0}</strong></td></tr>`).join('')}</tbody>
      </table></div>
    </div>`:''}

    <!-- Locations -->
    ${data.top_locations&&data.top_locations.length>0 ? `<div style="margin-top:20px">
      <div class="card-title" style="font-size:14px;margin-bottom:8px">🌍 Top Locations</div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:8px">
        ${data.top_locations.map(l=>`<div style="display:flex;align-items:center;gap:6px;padding:6px 10px;background:#f8fafc;border-radius:6px;font-size:12px">
          <span>${countryFlag(l.country||'')}</span>
          <span style="flex:1">${[l.city,l.region,l.country].filter(Boolean).join(', ')||'Unknown'}</span>
          <strong>${l.count||0}</strong>
        </div>`).join('')}
      </div>
    </div>`:''}
  </div>`;
}

function bindCardDetail() {
  setTimeout(async () => {
    const cardId = STATE.data?.cardId;
    if (!cardId) return;
    let data = null;
    try { data = await api('/card-analytics/'+cardId); } catch(e) { return; }
    destroyAnalyticsCharts();

    // Daily chart
    const dailyCanvas = document.getElementById('cardDailyChart');
    if (dailyCanvas && data?.daily_stats?.length) {
      _analyticsChartInstances.cardDaily = new Chart(dailyCanvas, {
        type: 'line',
        data: {
          labels: data.daily_stats.map(d => fmtDayLabel(d.date)),
          datasets: [
            { label: 'Views', data: data.daily_stats.map(d=>d.views||0), borderColor: '#6366f1', backgroundColor: 'rgba(99,102,241,0.1)', fill: true, tension: 0.3, pointRadius: 1 },
            { label: 'Clicks', data: data.daily_stats.map(d=>d.clicks||0), borderColor: '#10b981', backgroundColor: 'rgba(16,185,129,0.1)', fill: true, tension: 0.3, pointRadius: 1 }
          ]
        },
        options: { responsive: true, maintainAspectRatio: false, plugins: { legend: { position: 'bottom', labels: { boxWidth:12, padding:16 } } }, scales: { y: { beginAtZero: true, ticks: { precision:0 } } } }
      });
    }

    // Events pie chart
    const eventsCanvas = document.getElementById('cardEventsChart');
    if (eventsCanvas && data?.events_by_type?.length) {
      _analyticsChartInstances.cardEvents = new Chart(eventsCanvas, {
        type: 'doughnut',
        data: {
          labels: data.events_by_type.map(e => e.event_type||'unknown'),
          datasets: [{ data: data.events_by_type.map(e=>e.count||0), backgroundColor: ANALYTICS_COLORS }]
        },
        options: { responsive: true, maintainAspectRatio: false, plugins: { legend: { position: 'bottom', labels: { boxWidth:12, padding:12, font: { size:11 } } } } }
      });
    }
  }, 150);
}

// ── UTM BUILDER ──
async function renderCardUtmBuilder() {
  const cardId = STATE.data?.cardId;
  let card = null, trackingUrl = '';

  if (cardId) {
    try { card = await api('/card-analytics/'+cardId); } catch(e) { card = null; }
    try { const tu = await api('/card-analytics/'+cardId+'/tracking-url'); trackingUrl = tu?.tracking_url||tu?.url||''; } catch(e) {}
  }

  let cards = [];
  try { const r = await api('/kinetic/cards'); cards = Array.isArray(r)?r:(r?.cards||r?.data||[]); } catch(e) {}

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">🔗 UTM Builder</h1>

    <!-- Card Selector (if no card pre-selected) -->
    ${!cardId ? `<div class="card" style="padding:20px;margin-bottom:16px">
      <div class="card-title" style="font-size:14px;margin-bottom:8px">Select a Card</div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:8px">
        ${cards.map(c=>`<div style="padding:10px 14px;background:#f8fafc;border-radius:8px;cursor:pointer;border:2px solid transparent" 
          onmouseenter="this.style.borderColor='var(--primary)'" onmouseleave="this.style.borderColor='transparent'"
          onclick="window._setState({data:{cardId:'${c.id}'}})">
          <strong>${x(c.title||'Untitled')}</strong>
          <div style="font-size:11px;color:var(--muted)">${x(c.slug)}</div>
          ${c.utm_source?`<span class="badge badge-green" style="margin-top:4px">UTM Set</span>`:''}
        </div>`).join('')}
      </div>
      ${cards.length===0?'<div class="empty"><div class="desc">No cards found</div></div>':''}
    </div>`:''}

    <!-- UTM Form (when card is selected) -->
    ${cardId ? `<div class="card" style="padding:20px">
      <div class="card-header" style="padding:0;margin-bottom:16px">
        <span class="card-title">UTM Parameters — ${x(card?.card_title||card?.title||'Card')}</span>
        ${cardId!==STATE.data?.cardId ? '' : ''}
      </div>
      <div class="form-grid" style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div class="form-group">
          <label class="form-label">UTM Source</label>
          <input aria-label="UTM Source" class="input" id="utm-source" value="${x(card?.utm_source||'')}" placeholder="e.g. newsletter, facebook, google">
        </div>
        <div class="form-group">
          <label class="form-label">UTM Medium</label>
          <input aria-label="UTM Medium" class="input" id="utm-medium" value="${x(card?.utm_medium||'')}" placeholder="e.g. email, cpc, social">
        </div>
        <div class="form-group">
          <label class="form-label">UTM Campaign</label>
          <input aria-label="UTM Campaign" class="input" id="utm-campaign" value="${x(card?.utm_campaign||'')}" placeholder="e.g. summer_sale, product_launch">
        </div>
        <div class="form-group">
          <label class="form-label">UTM Content</label>
          <input aria-label="UTM Content" class="input" id="utm-content" value="${x(card?.utm_content||'')}" placeholder="e.g. banner_a, sidebar_link">
        </div>
        <div class="form-group" style="grid-column:span 2">
          <label class="form-label">UTM Term</label>
          <input aria-label="UTM Term" class="input" id="utm-term" value="${x(card?.utm_term||'')}" placeholder="e.g. funnel+swift+cards">
        </div>
      </div>
      <div style="margin-top:16px;display:flex;gap:8px">
        <button class="btn btn-primary" id="save-utm-btn">💾 Save UTM</button>
        <button class="btn" id="gen-url-btn" style="background:var(--warning);color:#fff">🔗 Generate Tracked URL</button>
      </div>

      <!-- Generated URL -->
      <div id="utm-url-area" style="margin-top:16px;${trackingUrl?'':'display:none'}">
        <label class="form-label">Tracked URL</label>
        <div style="display:flex;gap:8px">
          <input aria-label="Tracked URL" class="input" id="utm-url-display" value="${x(trackingUrl)}" readonly style="font-family:monospace;font-size:12px">
          <button class="btn btn-primary btn-sm" id="copy-url-btn">📋 Copy</button>
        </div>
        <div style="font-size:11px;color:var(--muted);margin-top:4px">Share this URL to track clicks and views with UTM parameters</div>
      </div>
    </div>`:''}
  </div>`;
}

function bindCardUtmBuilder() {
  document.getElementById('save-utm-btn')?.addEventListener('click', async () => {
    const cardId = STATE.data?.cardId;
    if (!cardId) return;
    const data = {
      utm_source: document.getElementById('utm-source')?.value||'',
      utm_medium: document.getElementById('utm-medium')?.value||'',
      utm_campaign: document.getElementById('utm-campaign')?.value||'',
      utm_content: document.getElementById('utm-content')?.value||'',
      utm_term: document.getElementById('utm-term')?.value||''
    };
    try {
      await api('/card-analytics/'+cardId+'/utm', { method: 'PUT', body: JSON.stringify(data) });
      showToast('UTM parameters saved!', 'success');
    } catch(e) { showToast(e.message, 'error'); }
  });

  document.getElementById('gen-url-btn')?.addEventListener('click', async () => {
    const cardId = STATE.data?.cardId;
    if (!cardId) return;
    try {
      const res = await api('/card-analytics/'+cardId+'/tracking-url');
      const url = res?.tracking_url||res?.url||'';
      const area = document.getElementById('utm-url-area');
      const input = document.getElementById('utm-url-display');
      if (area) area.style.display = 'block';
      if (input) input.value = url;
    } catch(e) { showToast(e.message, 'error'); }
  });

  document.getElementById('copy-url-btn')?.addEventListener('click', () => {
    const input = document.getElementById('utm-url-display');
    if (!input) return;
    navigator.clipboard.writeText(input.value).then(() => showToast('URL copied!', 'success')).catch(() => showToast('Failed to copy', 'error'));
  });
}


// ── LOCATIONS ──
async function renderCardLocations() {
  let overview = null;
  /* A 402 on GET /analytics/overview is the entitlement gate (has_analytics), NOT an empty report.
     The sibling Card Analytics screen was fixed to name the plan limit; this screen still swallowed
     every failure and then said "No location data yet. Share your cards to see where your audience
     is." — a false cause on a workspace whose plan simply does not include analytics. Name the plan
     limit here too (measured live 2026-10-12 on a free-plan workspace: the API answers 402). */
  let planGate = false;
  try { overview = await api('/analytics/overview'); }
  catch(e) { overview = null; planGate = String((e && e.message) || '') === '402'; }

  if (planGate) {
    return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">🌍 Location Tracking</h1>
    <div class="card" style="padding:36px 24px;text-align:center">
      <div style="font-size:40px;line-height:1;margin-bottom:10px">🔒</div>
      <div style="font-size:16px;font-weight:600;margin-bottom:6px">Location Tracking is not included in this workspace's plan</div>
      <div style="color:var(--muted);font-size:13px;max-width:560px;margin:0 auto;line-height:1.6">
        Views by country are a paid-plan feature. This is a plan limit, not an empty report — the map fills in once the workspace's plan includes analytics.
      </div>
    </div>
  </div>`;
  }

  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">🌍 Location Tracking</h1>

    <div class="stats-grid">
      <div class="stat-card"><div class="stat-value">${(overview?.unique_visitors||0).toLocaleString()}</div><div class="stat-label">Unique Visitors</div></div>
      <div class="stat-card"><div class="stat-value">${overview?.top_countries?.length||0}</div><div class="stat-label">Countries Reached</div></div>
    </div>

    ${overview?.top_countries&&overview.top_countries.length>0 ? `<div class="card" style="padding:20px;margin-top:20px">
      <div class="card-title" style="font-size:14px;margin-bottom:12px">📍 Views by Country</div>
      <div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(240px,1fr));gap:12px">
        ${overview.top_countries.map((c,i)=>{
          const maxCount = overview.top_countries[0]?.count||1;
          const pct = Math.round((c.count/maxCount)*100);
          return `<div style="padding:12px 16px;background:#f8fafc;border-radius:8px">
            <div style="display:flex;align-items:center;gap:8px;margin-bottom:6px">
              <span style="font-size:24px">${countryFlag(c.country||'')}</span>
              <div style="flex:1"><strong>${x(c.country||'Unknown')}</strong></div>
              <div style="font-weight:700;color:var(--primary);font-size:16px">${(c.count||0).toLocaleString()}</div>
            </div>
            <div style="height:6px;background:#e2e8f0;border-radius:3px;overflow:hidden">
              <div style="height:100%;width:${pct}%;background:${ANALYTICS_COLORS[i%ANALYTICS_COLORS.length]};border-radius:3px;transition:width .3s"></div>
            </div>
          </div>`;
        }).join('')}
      </div>
    </div>`:'<div class="empty"><div class="icon">📭</div><div class="desc">No location data yet. Share your cards to see where your audience is.</div></div>'}
  </div>`;
}

function bindCardLocations() {}

// ── Helpers ──
function countryFlag(country) {
  const map = {
    'US':'🇺🇸','GB':'🇬🇧','CA':'🇨🇦','DE':'🇩🇪','FR':'🇫🇷','AU':'🇦🇺','BR':'🇧🇷','IN':'🇮🇳','JP':'🇯🇵','CN':'🇨🇳',
    'KR':'🇰🇷','MX':'🇲🇽','ES':'🇪🇸','IT':'🇮🇹','NL':'🇳🇱','SE':'🇸🇪','NO':'🇳🇴','DK':'🇩🇰','FI':'🇫🇮','PL':'🇵🇱',
    'CH':'🇨🇭','AT':'🇦🇹','BE':'🇧🇪','PT':'🇵🇹','IE':'🇮🇪','NZ':'🇳🇿','SG':'🇸🇬','AE':'🇦🇪','ZA':'🇿🇦','RU':'🇷🇺'
  };
  return map[country?.toUpperCase()] || '🌐';
}

// ═══ SIDEBAR VIEW: Site Settings (site_settings + SEO injection preview) ═════
async function renderSiteSettings() {
  let rows = [], inject = null;
  try { rows = await api('/admin/sites') || []; } catch (e) { }
  if (!Array.isArray(rows)) rows = rows.data || [];
  try { inject = await api('/seo/inject'); } catch (e) { }
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Site Settings</h1>
    <!-- routes: GET|PUT /api/v1/admin/sites(/:key) -->
    <div style="font-size:12px;color:var(--muted);margin-bottom:18px">Settings that apply to the whole site, including the <code>seo_*</code> values injected into every card, funnel and public page.</div>
    <div class="card">
      <div class="card-header"><span class="card-title">Configured settings</span></div>
      ${wiredTable(['Key', 'Value', ''], rows.map(r => `<tr><td><code>${x(r.key)}</code></td><td style="font-size:12px;color:var(--muted);max-width:420px;overflow:hidden;text-overflow:ellipsis">${x(typeof r.value === 'string' ? r.value : JSON.stringify(r.value))}</td><td><button class="btn" data-site-key="${x(r.key)}">Edit</button></td></tr>`), 'No site settings yet — add the first one below')}
    </div>
    <div class="card">
      <!-- route: PUT /api/v1/admin/sites/:key -->
      <div class="card-header"><div><div class="card-title">Add or update a setting</div><div class="card-subtitle">Create a setting, or change the value of one that already exists.</div></div></div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-bottom:8px">
        ${wiredInput('wired-ss-key', 'seo_site_name')}
        <button class="btn" id="wired-ss-load">Load</button>
      </div>
      <textarea class="input" id="wired-ss-value" aria-label="Value for the setting (JSON, or a plain string)" rows="4" style="width:100%;font-family:ui-monospace,Menlo,monospace;font-size:12px" placeholder='{"value": "..."} or a plain string'></textarea>
      <div style="margin-top:8px"><button class="btn btn-primary" id="wired-ss-save">Save setting</button><span id="wired-ss-msg" style="font-size:12px;margin-left:10px"></span></div>
    </div>
    <div class="card">
      <!-- route: GET /api/v1/seo/inject -->
      <div class="card-header"><div><div class="card-title">SEO injection preview</div><div class="card-subtitle">Exactly what a public page receives — the meta and script tags below.</div></div></div>
      <div style="font-size:12px;color:var(--muted);margin-bottom:6px">meta tags</div>
      <pre style="background:#0f172a;color:#e2e8f0;padding:10px;border-radius:8px;font-size:11px;overflow:auto">${x((inject && inject.meta_tags) || '(none)')}</pre>
      <div style="font-size:12px;color:var(--muted);margin:8px 0 6px">script tags</div>
      <pre style="background:#0f172a;color:#e2e8f0;padding:10px;border-radius:8px;font-size:11px;overflow:auto">${x((inject && inject.script_tags) || '(none)')}</pre>
    </div>
  </div>`;
}

function bindSiteSettings() {
  const load = document.getElementById('wired-ss-load');
  const save = document.getElementById('wired-ss-save');
  const keyEl = document.getElementById('wired-ss-key');
  const valEl = document.getElementById('wired-ss-value');
  const msg = document.getElementById('wired-ss-msg');
  const doLoad = async () => {
    const key = keyEl.value.trim();
    if (!key) { msg.textContent = '✗ enter a key'; return; }
    msg.textContent = 'Loading…';
    try {
      const r = await api('/admin/sites/' + encodeURIComponent(key));
      valEl.value = typeof r.value === 'string' ? r.value : JSON.stringify(r.value, null, 2);
      msg.textContent = '✓ loaded';
    } catch (e) { msg.textContent = '✗ ' + e.message; }
  };
  if (load) load.onclick = doLoad;
  document.querySelectorAll('button[data-site-key]').forEach(b => {
    b.onclick = async () => {
      keyEl.value = b.dataset.siteKey;
      await doLoad();
      valEl.scrollIntoView({ behavior: 'smooth', block: 'center' });
    };
  });
  if (save) save.onclick = async () => {
    const key = keyEl.value.trim();
    if (!key) { msg.textContent = '✗ enter a key'; return; }
    let value = valEl.value;
    try { value = JSON.parse(valEl.value); } catch (e) { value = valEl.value; }
    save.disabled = true; msg.textContent = 'Saving…';
    try {
      await api('/admin/sites/' + encodeURIComponent(key), { method: 'PUT', body: JSON.stringify({ value: value }) });
      msg.textContent = '✓ saved';
      showToast('Site setting saved', 'success');
      renderView();
    } catch (e) { msg.textContent = '✗ ' + e.message; save.disabled = false; }
  };
}

// ── SUPPORT REQUESTS (cron 2026-11-06) ──
// A workspace files a help request from its own Support screen. Read: GET /api/v1/admin/support-requests
// Write: PUT /api/v1/admin/support-requests/:id — status and the reply travel in ONE write, so the
// customer never reads a new state with the previous explanation still attached.
const SUP_LABEL = {
  open: 'Open — waiting on us',
  answered: 'Answered — the customer can read it',
  closed: 'Closed'
};
const SUP_BG = { open: '#fef3c7', answered: '#dcfce7', closed: '#f1f5f9' };
const SUP_FG = { open: '#92400e', answered: '#166534', closed: '#475569' };
function supChip(s) {
  const k = String(s || 'open');
  return '<span style="background:' + (SUP_BG[k] || '#f1f5f9') + ';color:' + (SUP_FG[k] || '#334155') +
    ';padding:2px 8px;border-radius:10px;font-size:11px;font-weight:600">' + x(SUP_LABEL[k] || k) + '</span>';
}
async function renderSupportRequests() {
  let payload = { requests: [], open: 0 };
  let err = '';
  try { payload = await api('/admin/support-requests') || payload; }
  catch (e) { err = (e && e.message) || 'Could not load the queue'; }
  const list = Array.isArray(payload.requests) ? payload.requests : [];
  const open = typeof payload.open === 'number' ? payload.open : list.filter(r => r.status === 'open').length;
  const rowFor = (r) => {
    const acts = r.status === 'closed'
      ? '<span style="font-size:11px;color:var(--muted)">Closed</span>'
      : ['answered', 'closed'].filter(st => st !== r.status).map(st =>
        '<button class="btn" data-sr-id="' + x(r.id) + '" data-sr-status="' + st +
        '" style="padding:4px 8px;font-size:11px;margin-left:4px">' + st + '</button>').join('');
    return '<tr data-support-request="' + x(r.id) + '">' +
      '<td><strong>' + x(r.tenant_name || r.tenant_id) + '</strong><div style="font-size:11px;color:var(--muted)">' +
      x(r.requested_by || '') + '</div></td>' +
      '<td><strong>' + x(r.subject) + '</strong>' +
      (r.body ? '<div style="font-size:11px;color:var(--muted);max-width:340px;white-space:pre-wrap">' + x(r.body) + '</div>' : '') + '</td>' +
      '<td>' + supChip(r.status) + '</td>' +
      '<td>' + formatDate(r.created_at) + '</td>' +
      '<td><input data-sr-reply="' + x(r.id) + '" aria-label="Your reply to this request" value="' + x(r.reply || '') + '" placeholder="Visible to the customer" ' +
      'style="width:180px;padding:3px 6px;font-size:11px;border:1px solid var(--border);border-radius:4px">' +
      '<div style="font-size:10px;color:var(--muted);margin-top:2px">' +
      (r.replied_at ? 'sent ' + formatDate(r.replied_at) : 'not answered yet') + '</div></td>' +
      '<td style="text-align:right;white-space:nowrap">' + acts + '</td></tr>';
  };
  return '<div>' +
    '<h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Support Requests</h1>' +
    '<div style="font-size:12px;color:var(--muted);margin-bottom:18px">A workspace asks for help from its own Support screen. Write the answer here and mark it answered &mdash; saving the sentence emails it to the person who asked, and it also stays on their request so they can read it again later.</div>' +
    (err ? '<div style="background:#fef2f2;border-left:4px solid #dc2626;padding:10px 12px;border-radius:6px;margin-bottom:14px;font-size:13px;color:#991b1b">' + x(err) + '</div>' : '') +
    (open ? '<div style="background:#fffbeb;border:1px solid #fde68a;padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:13px;color:#92400e"><strong>' + open + '</strong> workspace' + (open === 1 ? ' is' : 's are') + ' waiting on an answer.</div>' : '') +
    '<div class="card">' +
    wiredTable(['Workspace', 'Request', 'State', 'Asked', 'Answer to the customer', ''], list.map(rowFor), 'No workspace has asked for help') +
    '</div></div>';
}
function supReplyValue(id) {
  const el = document.querySelector('input[data-sr-reply="' + id + '"]');
  return el ? String(el.value || '') : '';
}
function bindSupportRequests() {
  document.querySelectorAll('button[data-sr-id]').forEach(b => {
    b.addEventListener('click', async () => {
      const id = b.getAttribute('data-sr-id');
      const status = b.getAttribute('data-sr-status');
      const reply = supReplyValue(id);
      if (status === 'answered' && !reply.trim()) {
        showToast('Write the answer before marking it answered', 'error');
        return;
      }
      b.disabled = true;
      try {
        const res = await api('/admin/support-requests/' + encodeURIComponent(id),
          { method: 'PUT', body: JSON.stringify({ status, reply }) });
        // The answer is EMAILED to the person who asked (the handler sends it and reports whether
        // the send went out). Saying only "Marked answered" would be the old lie: the row moved and
        // the customer was told nothing. When the send did not happen the operator is told why, so
        // a mail-provider failure never looks like a delivered answer.
        if (reply.trim()) {
          if (res && res.notified) {
            showToast('Answer saved and emailed to the customer', 'success');
          } else {
            showToast('Answer saved, but the customer was NOT emailed' +
              (res && res.notify_detail ? ': ' + res.notify_detail : ''), 'error');
          }
        } else {
          showToast('Marked ' + status, 'success');
        }
        // The row left the open queue on this save, so the label and the dashboard card must not
        // keep counting it until the next 45s tick.
        refreshSupportBadge();
        renderApp();
      } catch (e) {
        b.disabled = false;
        showToast((e && e.message) || 'Could not update the request', 'error');
      }
    });
  });
}
async function renderIntegrations() {
  let status = null, stats = null;
  try { status = await api('/integrations/coreswift/status'); } catch (e) { status = null; }
  try { stats = await api('/dashboard/stats'); } catch (e) { stats = null; }
  const sync = (status && status.sync) || {};
  const connected = !!(status && status.connected);
  const failed = Number((stats && stats.crm_sync_failed) || 0);
  const reason = (stats && stats.crm_sync_failed_reason) || '';
  const tags = Array.isArray(sync.tags) ? sync.tags.join(', ') : '';
  const current = sync.list_id || '';
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">Integrations</h1>
    <div class="card" data-integration="coreswift">
      <div class="card-header"><span class="card-title">🔌 CoreSwift CRM</span></div>
      ${connected
        ? `<p style="font-size:14px;margin:0 0 6px"><strong>Connected.</strong> Captures are pushed to <code>${x(status.base_url || '')}</code>${status.key_preview ? ` with key <code>${x(status.key_preview)}</code>` : ''}.</p>`
        : `<p style="font-size:14px;margin:0 0 6px"><strong>Not connected.</strong> No CoreSwift key is stored for this workspace, so no capture can reach your CRM.</p>
           <p style="font-size:13px;color:#64748b;margin:0 0 10px">Press <strong>Open Provider Keys</strong>, choose <strong>coreswift</strong> and paste the key from your CoreSwift workspace. Then come back here and switch lead sync on.</p>`}
      <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
        <button class="btn btn-sm" data-open-view="providerKeys">${connected ? 'Replace the key' : 'Open Provider Keys'}</button>
        <button class="btn btn-sm" id="fsint-test">Test the connection</button>
        <span id="fsint-msg" style="font-size:12px"></span>
      </div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">📥 Lead sync into CoreSwift</span></div>
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">With this on, every capture this workspace takes is also pushed into CoreSwift CRM. Off is the quiet default: leads stay here and nothing leaves.</p>
      <label style="display:flex;align-items:center;gap:8px;font-size:14px;margin-bottom:12px"><input type="checkbox" id="fsint-enabled" ${sync.enabled ? 'checked' : ''}> Push captures to CoreSwift</label>
      <div class="form-label">List every synced lead joins</div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
        <select class="input" id="fsint-list" style="min-width:280px" ${connected ? '' : 'disabled'}>
          <option value="${x(current)}">${current ? 'The list chosen now' : 'No list — the CRM decides'}</option>
        </select>
        <button class="btn btn-sm" id="fsint-lists" ${connected ? '' : 'disabled'}>Load the lists</button>
      </div>
      <p id="fsint-lists-msg" style="font-size:12px;color:#64748b;margin:6px 0 10px"></p>
      <div class="form-label">Extra tags on every synced lead</div>
      <input class="input" id="fsint-tags" value="${x(tags)}" placeholder="vip, webinar — comma separated">
      <div style="margin-top:12px"><button class="btn btn-primary btn-sm" id="fsint-save">Save</button><span id="fsint-savemsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">📊 Captures that did not reach CoreSwift</span></div>
      <p style="font-size:14px;margin:0">${failed
        ? `<strong>${failed}</strong> capture${failed === 1 ? '' : 's'} never reached your CRM. ${reason ? 'CoreSwift said: &ldquo;' + x(reason) + '&rdquo;' : ''}`
        : 'None — every capture this workspace took reached CoreSwift.'}</p>
    </div>
  </div>`;
}

function bindIntegrations() {
  const root = document.querySelector('[data-integration="coreswift"]');
  if (root) root.querySelectorAll('[data-open-view]').forEach(btn => btn.addEventListener('click', () => {
    STATE.view = btn.getAttribute('data-open-view'); STATE.subView = null; renderApp();
  }));
  const say = (id, tone, text) => {
    const el = document.getElementById(id);
    if (!el) return;
    el.style.color = tone === 'ok' ? '#16a34a' : tone === 'bad' ? '#dc2626' : '#64748b';
    el.textContent = text;
  };
  const testBtn = document.getElementById('fsint-test');
  if (testBtn) testBtn.addEventListener('click', async () => {
    say('fsint-msg', 'muted', 'Asking CoreSwift…');
    try {
      const r = await api('/provider-keys/coreswift/test', { method: 'POST' });
      const ok = !!(r && r.valid);
      say('fsint-msg', ok ? 'ok' : 'bad', (r && r.detail) || (ok ? 'CoreSwift answered.' : 'CoreSwift did not answer.'));
    } catch (e) { say('fsint-msg', 'bad', e.message); }
  });
  const listsBtn = document.getElementById('fsint-lists');
  if (listsBtn) listsBtn.addEventListener('click', async () => {
    const sel = document.getElementById('fsint-list');
    say('fsint-lists-msg', 'muted', 'Asking CoreSwift…');
    try {
      const r = await api('/integrations/coreswift/lists');
      const rows = Array.isArray(r && r.lists) ? r.lists : [];
      const idOf = l => String(l.id || l.list_id || '');
      if (sel) {
        const had = sel.value;
        sel.innerHTML = '<option value="">No list — the CRM decides</option>'
          + rows.map(l => `<option value="${x(idOf(l))}">${x(l.name || idOf(l) || 'list')}</option>`).join('');
        sel.value = rows.some(l => idOf(l) === had) ? had : '';
      }
      say('fsint-lists-msg', 'ok', rows.length
        ? rows.length + ' list' + (rows.length === 1 ? '' : 's') + ' in CoreSwift.'
        : 'CoreSwift has no lists yet — leave it on “No list”.');
    } catch (e) { say('fsint-lists-msg', 'bad', e.message); }
  });
  const save = document.getElementById('fsint-save');
  if (save) save.addEventListener('click', async () => {
    const enabled = !!(document.getElementById('fsint-enabled') || {}).checked;
    const listEl = document.getElementById('fsint-list');
    const list_id = ((listEl && listEl.value) || '').trim();
    const tagsEl = document.getElementById('fsint-tags');
    const tags = ((tagsEl && tagsEl.value) || '').split(',').map(s => s.trim()).filter(Boolean);
    say('fsint-savemsg', 'muted', 'Saving…');
    try {
      // The writer REPLACES the stored document, so every field goes back: an omitted `list_id`
      // would silently un-map the list the workspace chose.
      await api('/settings', { method: 'PUT', body: JSON.stringify({ key: 'coreswift_sync', value: { enabled, list_id, tags } }) });
      showToast('CoreSwift sync saved', 'success');
      renderView();
    } catch (e) { say('fsint-savemsg', 'bad', e.message); }
  });
}
