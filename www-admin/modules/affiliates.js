"use strict";

/* EXACT MONEY/RATE ENTRY (kanban t_72e1fae7).
   The price/rate boxes send the TEXT that was typed, so the server parses the exact decimal. The
   old code ran parseFloat/Number here, which turned the operator's digits into a binary float
   before the exact-decimal math ever saw them. A value with more than four decimal places is
   refused on the spot — four is what every money/rate column stores — instead of being rounded. */
function fsRateText(raw) {
  if (raw === undefined || raw === null) return '';
  return String(raw).trim();
}
function fsRateOk(text) {
  return text === '' || /^\d+(\.\d{1,4})?$/.test(text);
}
const FS_RATE_SENTENCE = ' must be a number with up to 4 decimal places, for example 12.3456';

// ── AFFILIATES (Super Admin only) ──
function fsBookCard(b) {
  if (!b) return '';
  const rows = (b.rows || []).slice(0, 25).map(r => `<tr>
        <td>${x(r.affiliate_name || r.affiliate_email || '-')}</td>
        <td>${x(r.product_name || '-')}</td>
        <td>${x(r.status || '')}</td>
        <td style="text-align:right">${x(r.currency || 'USD')} ${Number(r.amount || 0).toFixed(2)}</td>
        <td>${formatDate(r.recorded_at)}</td>
      </tr>`).join('');
  const totals = (b.totals || []).map(t => `${x(t.currency || 'USD')} ${Number(t.total || 0).toFixed(2)} ${x(t.status || '')}`).join(' \u00b7 ');
  return `<div class="card" style="margin-top:16px">
    <div class="card-header" style="padding:0 0 8px"><h3 style="font-size:15px;font-weight:700">${x(b.label || '')}</h3><span style="font-size:12px;color:#64748b">${totals || 'No commission booked yet'}</span></div>
    <div class="table-wrap"><table class="table">
      <thead><tr><th>Affiliate</th><th>Offer</th><th>Status</th><th style="text-align:right">Amount</th><th>Recorded</th></tr></thead>
      <tbody>${rows || '<tr><td colspan="5" style="text-align:center;color:#94a3b8">Nothing booked in this book yet.</td></tr>'}</tbody>
    </table></div>
  </div>`;
}

// The CoreSwift list picker's options, read from the affiliate-sync-settings payload (the hub's own
// list catalogue, best-effort — an outage leaves `lists` empty and the stored id is still shown).
function fsCsListOptions(settings) {
  const raw = settings && settings.lists;
  let arr = [];
  if (Array.isArray(raw)) arr = raw;
  else if (raw && Array.isArray(raw.lists)) arr = raw.lists;
  else if (raw && Array.isArray(raw.items)) arr = raw.items;
  else if (raw && Array.isArray(raw.data)) arr = raw.data;
  return arr.map(function (l) {
    const id = l.id || l.uuid || l.list_id || '';
    return { id: String(id), name: l.name || l.label || String(id) };
  });
}
function fsAffApprovalBadge(a) {
  const s = a.approval_status || 'active';
  const map = {
    active: ['badge-green', 'Approved'],
    pending_approval: ['badge-yellow', 'Pending'],
    rejected: ['badge-red', 'Rejected'],
    probation: ['badge-blue', 'Probation'],
    suspended: ['badge', 'Suspended'],
  };
  const [cls, label] = map[s] || ['badge', s];
  const reason = s === 'rejected' && a.application_notes ? ` title="${x(a.application_notes)}"` : '';
  return `<span class="badge ${cls}"${reason}>${x(label)}</span>`;
}
function fsAffSyncBadge(a) {
  const s = a.coreswift_sync_status;
  if (s === 'synced') return '<span class="badge badge-green">synced</span>';
  if (s === 'not_synced') {
    return `<span class="badge badge-red" title="${x(a.coreswift_sync_error || '')}">not synced</span>` +
      `<div style="font-size:12px;color:#b91c1c;margin-top:2px">${x(a.coreswift_sync_error || '')}</div>` +
      `<button class="btn btn-secondary btn-xs" style="margin-top:4px" onclick="window._retryAffiliateSync('${x(a.id)}')">Retry</button>`;
  }
  return '<span style="color:#94a3b8">—</span>';
}

async function renderAffiliates() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div><div class="desc">Only super admins can manage affiliates.</div></div>`;

  let d = null;
  try { d = await api('/admin/affiliates'); } catch(e) { d = null; }
  const items = (d && d.items) || [];
  const pending = items.filter(a => a.approval_status === 'pending_approval');

  let settings = null;
  try { settings = await api('/admin/affiliate-sync-settings'); } catch(e) { settings = null; }
  const csOptions = fsCsListOptions(settings);
  const currentListId = (settings && settings.coreswift_list_id) || '';
  const currentListName = (csOptions.find(o => o.id === currentListId) || {}).name || (currentListId || 'not set');

  // The operator's TWO BOOKS (kanban t_ef7052c9, wired here by t_b89dfb6b): read-only.
  let books = null;
  try { books = await api('/admin/affiliate-ledger'); } catch (e) { books = null; }

  // ATTRIBUTION WINDOW (kanban t_e76597e1): the programme-wide default, edited here. Each
  // affiliate carries the value in force when they were approved, so this only changes the next.
  let attSet = null;
  try { attSet = await api('/admin/affiliate-attribution-settings'); } catch (e) { attSet = null; }
  const currentWindow = (attSet && attSet.window_months != null) ? attSet.window_months : '';

  // PRODUCT REQUEST APPROVAL (kanban t_3b0c3ad3): an affiliate's product selection is a request.
  // Auto-approve approves it instantly; manual holds it here until the operator approves/rejects.
  let prodReq = null;
  try { prodReq = await api('/admin/affiliate-product-requests'); } catch (e) { prodReq = null; }
  const prodRequests = (prodReq && prodReq.requests) || [];
  const pendingRequests = prodRequests.filter(r => r.status === 'pending');
  let prodApproval = null;
  try { prodApproval = await api('/admin/affiliate-product-approval-settings'); } catch (e) { prodApproval = null; }
  const autoApprove = !prodApproval || prodApproval.auto_approve !== false;

  const appRow = a => `<tr>
    <td><strong>${x(a.name || a.full_name || '-')}</strong><div style="font-size:12px;color:#64748b">${x(a.email || '-')}</div></td>
    <td>${x(a.tenant_name || '-')}</td>
    <td>${x(a.traffic_source || '(not recorded)')}</td>
    <td>${formatDate(a.created_at || a.joined_at)}</td>
    <td style="white-space:nowrap">
      <button class="btn btn-primary btn-xs" onclick="window._approveAffiliate('${x(a.id)}')">✓ Approve</button>
      <button class="btn btn-danger btn-xs" onclick="window._rejectAffiliate('${x(a.id)}')">✕ Reject</button>
    </td>
  </tr>`;

  const rosterRow = a => `<tr>
    <td><code style="font-size:11px">${x(a.id)}</code></td>
    <td><strong>${x(a.name || a.full_name || '-')}</strong><div style="font-size:11px;color:#64748b">${a.attribution_window_months != null ? 'Window: ' + a.attribution_window_months + ' mo' : 'Window: lifetime'}</div></td>
    <td>${x(a.email || '-')}</td>
    <td>${x(a.tenant_name || '-')}</td>
    <td>${x(a.traffic_source || '—')}</td>
    <td>${fsAffApprovalBadge(a)}</td>
    <td>${fsAffSyncBadge(a)}</td>
    <td>${formatDate(a.created_at || a.joined_at)}</td>
    <td style="white-space:nowrap">
      ${a.approval_status === 'pending_approval' ? `<button class="btn btn-primary btn-xs" onclick="window._approveAffiliate('${x(a.id)}')">✓ Approve</button> <button class="btn btn-danger btn-xs" onclick="window._rejectAffiliate('${x(a.id)}')">✕ Reject</button>` : ''}
      ${a.coreswift_sync_status === 'not_synced' ? `<button class="btn btn-secondary btn-xs" onclick="window._retryAffiliateSync('${x(a.id)}')">Retry</button>` : ''}
      <button class="btn btn-secondary btn-xs" onclick="window._affCommissions('${x(a.id)}')">Commissions</button>
      <button class="btn btn-secondary btn-xs" onclick="window._editAffiliate('${x(a.id)}')">Edit</button>
    </td>
  </tr>`;

  const listOpts = csOptions.map(o => `<option value="${x(o.id)}"${o.id === currentListId ? ' selected' : ''}>${x(o.name)}</option>`).join('');
  const settingsCard = `<div class="card" style="margin-bottom:16px">
    <div class="card-header" style="padding:12px 16px"><h3 style="font-size:15px;font-weight:700">Affiliate sync — CoreSwift</h3></div>
    <div style="padding:12px 16px">
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">When you approve an application, the person is added to this CoreSwift list with the <b>affiliate</b> tag. CoreSwift's campaigns do the rest — FunnelSwift sends no onboarding email.</p>
      <label style="font-size:12px;color:#64748b">Target CoreSwift list</label>
      <div style="display:flex;gap:8px;align-items:center">
        <select id="aff-sync-list" class="input" style="flex:1">
          <option value="">No list — approve without sync</option>
          ${listOpts}
          ${currentListId && !csOptions.some(o => o.id === currentListId) ? `<option value="${x(currentListId)}" selected>${x(currentListId)} (not in the live list)</option>` : ''}
        </select>
        <button class="btn btn-primary btn-sm" onclick="window._saveAffiliateSyncSettings()">Save list</button>
      </div>
      <div id="aff-sync-settings-note" style="font-size:12px;margin-top:8px;color:#64748b">${settings && settings.lists_reason ? '⚠ ' + x(settings.lists_reason) : ''}</div>
      ${!currentListId ? '<div style="font-size:12px;color:#b45309;margin-top:6px">No list is set — approving an application will still approve the affiliate, but the CoreSwift sync is skipped until you pick a list.</div>' : ''}
    </div>
  </div>`;

  const attributionCard = `<div class="card" style="margin-bottom:16px">
    <div class="card-header" style="padding:12px 16px"><h3 style="font-size:15px;font-weight:700">Attribution window</h3></div>
    <div style="padding:12px 16px">
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">How long after a referral's first touch an affiliate still earns commission. Each affiliate keeps the value in force when they were <b>approved</b> — changing this never rewrites an affiliate already on the books.</p>
      <label style="font-size:12px;color:#64748b">Window (months)</label>
      <div style="display:flex;gap:8px;align-items:center">
        <input id="aff-att-window" class="input" style="flex:1" type="number" min="0" step="1" value="${currentWindow}" placeholder="Blank = lifetime">
        <button class="btn btn-primary btn-sm" onclick="window._saveAttributionSettings()">Save window</button>
      </div>
      <div style="font-size:12px;color:#64748b;margin-top:8px">Blank or 0 = lifetime. A whole number of months closes the window that many months after first touch.</div>
    </div>
  </div>`;

  const requestRow = r => `<tr>
    <td><strong>${x(r.product_name || '-')}</strong><div style="font-size:11px;color:#64748b">${x(r.source_app || '')}</div></td>
    <td><strong>${x(r.affiliate_name || '-')}</strong><div style="font-size:11px;color:#64748b">${x(r.affiliate_email || '-')}</div></td>
    <td>${x(r.tenant_name || '-')}</td>
    <td>${formatDate(r.requested_at)}</td>
    <td style="white-space:nowrap">
      <button class="btn btn-primary btn-xs" onclick="window._approveProductRequest('${x(r.id)}')">✓ Approve</button>
      <button class="btn btn-danger btn-xs" onclick="window._rejectProductRequest('${x(r.id)}')">✕ Reject</button>
    </td>
  </tr>`;

  const productRequestsCard = `<div class="card" style="margin-bottom:16px;border-color:#f59e0b">
    <div class="card-header" style="padding:12px 16px"><h3 style="font-size:15px;font-weight:700">Product requests <span class="badge badge-yellow">${pendingRequests.length}</span></h3></div>
    <div style="padding:12px 16px">
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">An affiliate's product selection is a request. <b>Auto-approve</b> approves it instantly; <b>Manual</b> holds every request here until you approve or reject it.</p>
      <label style="font-size:12px;color:#64748b">Approval mode</label>
      <div style="display:flex;gap:8px;align-items:center;margin-bottom:12px">
        <select id="aff-prod-approval" class="input" style="flex:1">
          <option value="auto"${autoApprove ? ' selected' : ''}>Auto-approve requests</option>
          <option value="manual"${autoApprove ? '' : ' selected'}>Manual — I approve each request</option>
        </select>
        <button class="btn btn-primary btn-sm" onclick="window._saveProductApproval()">Save</button>
      </div>
      ${pendingRequests.length
        ? `<div class="table-wrap"><table class="table"><thead><tr><th>Product</th><th>Affiliate</th><th>Workspace</th><th>Requested</th><th>Decision</th></tr></thead><tbody>${pendingRequests.map(requestRow).join('')}</tbody></table></div>`
        : `<div class="empty" style="padding:16px"><div class="title">No product requests waiting</div><div class="desc">${autoApprove ? 'With auto-approve on, every request is approved instantly.' : 'When an affiliate requests a product, it lands here for a one-click approve or reject.'}</div></div>`}
    </div>
  </div>`;

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Affiliates</h1>
      <div class="btn-group">
        <button class="btn btn-secondary btn-sm" id="export-affiliates-btn">📥 Export CSV</button>
        <button class="btn btn-primary btn-sm" id="add-affiliate-btn">+ Add Affiliate</button>
      </div>
    </div>
    ${settingsCard}
    ${attributionCard}
    ${productRequestsCard}
    <div class="card" style="margin-bottom:16px;border-color:#f59e0b">
      <div class="card-header" style="padding:12px 16px"><h3 style="font-size:15px;font-weight:700">Applications awaiting review <span class="badge badge-yellow">${pending.length}</span></h3></div>
      ${pending.length
        ? `<div class="table-wrap"><table class="table"><thead><tr><th>Applicant</th><th>Workspace</th><th>Traffic source</th><th>Applied</th><th>Decision</th></tr></thead><tbody>${pending.map(appRow).join('')}</tbody></table></div>`
        : `<div class="empty" style="padding:20px"><div class="title">No applications waiting</div><div class="desc">When a person applies, they land here for a one-click approve or reject.</div></div>`}
    </div>
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>ID</th><th>Name</th><th>Email</th><th>Workspace</th><th>Source</th><th>Approval</th><th>CoreSwift</th><th>Joined</th><th>Actions</th></tr></thead>
      <tbody>${items.length ? items.map(rosterRow).join('') : '<tr><td colspan="9" style="text-align:center;color:#94a3b8">No affiliates yet.</td></tr>'}</tbody>
    </table></div></div>
    ${fsBookCard(books && books.in_house)}
    ${fsBookCard(books && books.third_party)}
  </div>`;
}

window._approveAffiliate = async function(id) {
  if (!confirm('Approve this application? The person is put on the CoreSwift affiliate list.')) return;
  try {
    const r = await api('/admin/affiliates/' + encodeURIComponent(id) + '/approve', { method: 'POST' });
    const s = r && r.sync;
    if (s && s.status === 'synced') showToast('Approved and added to the CoreSwift list.', 'success');
    else showToast('Approved — but the CoreSwift sync failed: ' + (s && s.error ? s.error : 'see the row'), 'error');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._rejectAffiliate = async function(id) {
  const reason = prompt('Reason for rejecting (shown on the application):', '');
  if (reason === null) return;
  try {
    await api('/admin/affiliates/' + encodeURIComponent(id) + '/reject', { method: 'POST', body: JSON.stringify({ reason: reason }) });
    showToast('Rejected.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._retryAffiliateSync = async function(id) {
  try {
    const r = await api('/admin/affiliates/' + encodeURIComponent(id) + '/retry-sync', { method: 'POST' });
    const s = r && r.sync;
    if (s && s.status === 'synced') showToast('Sync succeeded — the affiliate is on the CoreSwift list.', 'success');
    else showToast('Sync still failing: ' + (s && s.error ? s.error : 'see the row'), 'error');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._saveAffiliateSyncSettings = async function() {
  const sel = document.getElementById('aff-sync-list');
  if (!sel) return;
  try {
    const r = await api('/admin/affiliate-sync-settings', { method: 'PUT', body: JSON.stringify({ coreswift_list_id: sel.value }) });
    showToast(r && r.coreswift_list_id ? 'CoreSwift list saved.' : 'List cleared — approvals will skip the sync until one is set.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._saveAttributionSettings = async function() {
  const inp = document.getElementById('aff-att-window');
  if (!inp) return;
  const v = (inp.value || '').trim();
  let window_months = null;
  if (v !== '') {
    const n = parseInt(v, 10);
    if (isNaN(n)) { showToast('Enter a whole number of months, or leave blank for lifetime.', 'error'); return; }
    if (n > 0) window_months = n;
    // n <= 0 means lifetime, sent as null
  }
  try {
    await api('/admin/affiliate-attribution-settings', { method: 'PUT', body: JSON.stringify({ window_months: window_months }) });
    showToast(window_months ? ('Attribution window set to ' + window_months + ' month(s).') : 'Attribution window set to lifetime.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._saveProductApproval = async function() {
  const sel = document.getElementById('aff-prod-approval');
  if (!sel) return;
  const auto_approve = sel.value !== 'manual';
  try {
    await api('/admin/affiliate-product-approval-settings', { method: 'PUT', body: JSON.stringify({ auto_approve: auto_approve }) });
    showToast(auto_approve ? 'Product requests are now auto-approved.' : 'Product requests now wait for your approval.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._approveProductRequest = async function(id) {
  if (!confirm('Approve this product request? The affiliate can start promoting it.')) return;
  try {
    await api('/admin/affiliate-product-requests/' + encodeURIComponent(id) + '/approve', { method: 'POST' });
    showToast('Product request approved.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

window._rejectProductRequest = async function(id) {
  if (!confirm('Reject this product request?')) return;
  try {
    await api('/admin/affiliate-product-requests/' + encodeURIComponent(id) + '/reject', { method: 'POST' });
    showToast('Product request rejected.', 'success');
  } catch(e) { showToast(e.message, 'error'); }
  renderView();
};

function bindAffiliates() {
  document.getElementById('add-affiliate-btn')?.addEventListener('click', () => openAffiliateModal());
  document.getElementById('export-affiliates-btn')?.addEventListener('click', async () => {
    try {
      const d = await api('/admin/affiliates');
      const arr = (d && d.items) || [];
      const csv = 'ID,Name,Email,Workspace,Source,Approval,Sync,Joined\n' + arr.map(a=>`${a.id},${a.name||a.full_name},${a.email},${a.tenant_name||''},${a.traffic_source||''},${a.approval_status||'active'},${a.coreswift_sync_status||''},${a.created_at||a.joined_at}`).join('\n');
      const blob = new Blob([csv], {type:'text/csv'});
      const url = URL.createObjectURL(blob);
      const el = document.createElement('a'); el.href = url; el.download = 'affiliates.csv'; el.click();
      showToast('Exported!', 'success');
    } catch(e) { showToast(e.message, 'error'); }
  });
}
// ── AFFILIATE LEADS (Super Admin) ──────────────────────────────────────────────────────────────
// GET /api/v1/admin/affiliate-leads shipped on 2026-09-28 — its handler quotes the ask verbatim
// ("the admin should see all the affiliate leads and which affiliate they belong to. Direct signups
// show system. And a column for whether the lead themselves became an affiliate") — and NO screen in
// this console ever called it. David's rule: a backend route with no UI is a DEFECT.
//
// PROGRAMME-WIDE on purpose: the leads belong to the AFFILIATES' tenants (each capture is stored
// under the tenant whose form took it), so a tenant-scoped read shows the platform admin an empty
// screen forever. Read-only: this screen writes nothing.
async function renderAffiliateLeads() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div><div class="desc">Only super admins can see the affiliate programme's leads.</div></div>`;
  let d = null, err = null;
  try { d = await api('/admin/affiliate-leads'); } catch (e) { err = e.message; }
  if (!d) return `<div class="card"><div class="empty"><div class="icon">⚠️</div><div class="title">Could not load the affiliate leads</div><div class="desc">${x(err || 'Unknown error')}</div></div></div>`;
  const s = d.summary || {};
  const leads = d.leads || [];
  const num = v => (v == null ? 0 : v);
  const money = v => '$' + Number(v || 0).toFixed(2);
  const tile = (label, value, note) => `<div class="card" style="padding:16px"><div style="font-size:12px;color:#64748b;text-transform:uppercase;letter-spacing:.04em">${x(label)}</div><div id="al-tile-${x(label.toLowerCase().replace(/[^a-z]+/g,'-'))}" style="font-size:24px;font-weight:700;margin-top:4px">${value}</div>${note ? `<div style="font-size:12px;color:#94a3b8;margin-top:2px">${x(note)}</div>` : ''}</div>`;
  const rows = leads.map(l => {
    const who = l.affiliate_name || 'system';
    const mine = (who !== 'system');
    const search = [l.name, l.email, l.phone, who, l.plan, l.status, l.last_movement].map(v => String(v || '').toLowerCase()).join(' ');
    const comm = l.commission_count
      ? `${num(l.commission_count)} · ${money(l.commission_total)}${l.commission_status ? ' (' + x(l.commission_status) + ')' : ''}`
      : '—';
    return `<tr data-al-search="${x(search)}">
      <td><strong>${x(l.name || '(no name)')}</strong><div style="font-size:12px;color:#64748b">${x(l.email || '')}${l.phone ? ' · ' + x(l.phone) : ''}</div></td>
      <td>${mine ? x(who) : '<span class="badge badge-yellow">system</span>'}</td>
      <td>${l.became_affiliate ? '<span class="badge badge-green">Yes</span>' : '<span class="badge">No</span>'}</td>
      <td>${x(l.plan || '—')}${l.pays ? ' <span class="badge badge-blue">paying</span>' : ''}</td>
      <td>${x(l.status || 'new')}</td>
      <td>${comm}</td>
      <td>${l.last_movement ? x(l.last_movement) + (l.last_movement_date ? '<div style="font-size:12px;color:#64748b">' + x(l.last_movement_date) + '</div>' : '') : '—'}</td>
      <td>${formatDate(l.created_at)}</td>
    </tr>`;
  }).join('');
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <div><h1 style="font-size:22px;font-weight:700">Affiliate Leads</h1>
      <p style="font-size:13px;color:#64748b;margin-top:4px">Every lead the affiliate programme produced and which affiliate it belongs to. A lead nobody referred shows <b>system</b> — nobody is paid for it. <b>Became affiliate</b> marks a lead who later joined the programme themselves.</p></div>
    </div>
    <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px;margin-bottom:16px">
      ${tile('Leads', num(s.total), 'in the programme')}
      ${tile('Attributed', num(s.credited), 'credited to an affiliate')}
      ${tile('From affiliate forms', num(s.from_affiliate_forms))}
      ${tile('Joined programme', num(s.became_affiliates), 'became affiliates')}
      ${tile('Upgraded', num(s.upgraded))}
      ${tile('Downgraded', num(s.downgraded))}
      ${tile('Commission value', money(s.commission_value))}
    </div>
    <div class="card">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:12px">
        <h2 style="font-size:16px;font-weight:600">Leads</h2>
        <input id="aff-lead-search" class="input" aria-label="Filter affiliate leads by name, email or affiliate" style="max-width:280px" placeholder="Filter by name, email or affiliate" />
      </div>
      ${leads.length ? `<div class="table-wrap"><table class="table"><thead><tr><th>Lead</th><th>Affiliate</th><th>Became affiliate</th><th>Plan</th><th>Status</th><th>Commission</th><th>Last movement</th><th>Created</th></tr></thead><tbody>${rows}</tbody></table></div>
        <p style="font-size:12px;color:#94a3b8;margin-top:8px">Showing the newest ${leads.length} of ${num(s.total)} (the API returns the latest 200).</p>`
      : `<div class="empty"><div class="icon">🤝</div><div class="title">No affiliate leads yet</div><div class="desc">This screen fills as affiliates' forms capture leads: a lead lands here when it is submitted through an affiliate form, stamped with a referring account, or carries a product's system tag.</div></div>`}
    </div>
  </div>`;
}
function bindAffiliateLeads() {
  const box = document.getElementById('aff-lead-search');
  if (!box) return;
  box.oninput = () => {
    const q = box.value.trim().toLowerCase();
    document.querySelectorAll('tr[data-al-search]').forEach(tr => {
      tr.style.display = (!q || (tr.getAttribute('data-al-search') || '').indexOf(q) !== -1) ? '' : 'none';
    });
  };
}

window._editAffiliate = function(id) { openAffiliateModal(id); };

/* The operator's window into one affiliate's earnings (2026-11-07).
   `GET /api/v1/affiliates/:id/commissions` has existed since the affiliate programme shipped, but no
   screen ever called it: the Affiliates table offered Edit only, so "what has this person earned and
   what do we still owe them?" could only be answered from a psql session — the Payouts screen records
   money that was ALREADY paid, not what was earned. The server scopes the read to the caller's own
   tenant, so this cannot show another workspace's money. */
window._affCommissions = function(id) {
  STATE.modal = { title: 'Commissions', content: '<div class="empty"><div class="icon">⏳</div></div>' };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    const body = document.getElementById('modal-body');
    if (!body) return;
    let rows = [], aff = null;
    try {
      const both = await Promise.all([
        api('/affiliates/' + encodeURIComponent(id)).catch(() => null),
        api('/affiliates/' + encodeURIComponent(id) + '/commissions')
      ]);
      aff = both[0];
      rows = Array.isArray(both[1]) ? both[1] : ((both[1] && both[1].data) || []);
    } catch (e) {
      body.innerHTML = '<div class="empty"><div class="icon">⚠️</div><div class="title">Could not load the commissions</div><div class="desc">' + x(e.message) + '</div></div>';
      return;
    }
    if (aff && aff.name) {
      const t = document.querySelector('.modal-title');
      if (t) t.textContent = 'Commissions — ' + aff.name;
    }
    const num = v => { const n = Number(v); return isFinite(n) ? n : 0; };
    const earned = rows.reduce((s, r) => s + num(r.amount), 0);
    const unpaid = rows.filter(r => String(r.status || 'pending').toLowerCase() !== 'paid').reduce((s, r) => s + num(r.amount), 0);
    const paid = earned - unpaid;
    let tableRows = '';
    rows.forEach(r => {
      const settled = String(r.status || 'pending').toLowerCase() === 'paid';
      tableRows += '<tr>'
        + '<td>' + formatDate(r.created_at) + '</td>'
        + '<td><strong>' + formatCurrency(num(r.amount)) + '</strong></td>'
        + '<td><span class="badge ' + (settled ? 'badge-green' : 'badge-yellow') + '">' + x(r.status || 'pending') + '</span></td>'
        + '<td>' + (r.lead_id ? '<code style="font-size:11px">' + x(String(r.lead_id).substring(0, 8)) + '</code>' : '-') + '</td>'
        + '<td>' + (r.paid_at ? formatDate(r.paid_at) : '-') + '</td>'
        + '</tr>';
    });
    const emptyState = '<div class="empty"><div class="icon">💵</div><div class="title">Nothing earned yet</div>'
      + '<div class="desc">A commission lands here the moment this affiliate’s referral converts. Nothing has been paid out so far.</div></div>';
    const table = '<div class="table-wrap"><table class="table"><thead><tr>'
      + '<th>Earned</th><th>Amount</th><th>Status</th><th>Lead</th><th>Paid on</th>'
      + '</tr></thead><tbody>' + tableRows + '</tbody></table></div>';
    body.innerHTML = '<div class="stats-grid" style="margin-bottom:14px">'
      + '<div class="stat-card"><div class="stat-value">' + formatCurrency(earned) + '</div><div class="stat-label">Earned</div></div>'
      + '<div class="stat-card"><div class="stat-value">' + formatCurrency(unpaid) + '</div><div class="stat-label">Still owed</div></div>'
      + '<div class="stat-card"><div class="stat-value">' + formatCurrency(paid) + '</div><div class="stat-label">Already paid</div></div>'
      + '</div>'
      + (rows.length === 0 ? emptyState : table)
      + '<div style="display:flex;justify-content:flex-end;margin-top:12px">'
      + '<button type="button" class="btn btn-secondary" onclick="window._closeModal()">Close</button></div>';
  }, 0);
};
function openAffiliateModal(id) {
  STATE.modal = { title: id ? 'Edit Affiliate' : 'Add Affiliate', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    let a = {};
    if (id) { try { a = await rowForEdit(id, null, (i) => api('/affiliates/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the affiliate'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    const statusSel = id ? `<div class="form-group"><label class="form-label">Status</label><select aria-label="Status" class="input" name="is_active"><option value="true" ${a.is_active!==false?'selected':''}>Active</option><option value="false" ${a.is_active===false?'selected':''}>Inactive</option></select></div>` : '';
    body.innerHTML = `<form id="affiliate-form">
      <div class="form-row"><div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(a.name||a.full_name||'')}" required></div><div class="form-group"><label class="form-label">Email</label><input aria-label="Email" class="input" name="email" type="email" value="${x(a.email||'')}"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Commission Rate (%)</label><input aria-label="Commission Rate (%)" class="input" name="commission_rate" type="number" step="any" inputmode="decimal" value="${a.commission_rate||''}"></div>${statusSel}</div>
      <div class="form-group"><label class="form-label">Industry</label><input aria-label="Industry" class="input" name="industry" value="${x(a.industry||'')}"></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Override rate (%)</label><input aria-label="Override rate (%)" class="input" name="override_commission_rate" type="number" step="any" inputmode="decimal" min="0" max="100" value="${a.override_commission_rate!=null?a.override_commission_rate:''}"></div><div class="form-group"><label class="form-label">Override note (why)</label><input aria-label="Override note (why)" class="input" name="override_note" value="${x(a.override_note||'')}"></div></div>
      <p style="color:var(--muted);font-size:12px;margin:0 0 6px">An override beats every group, product and plan rate for this person. The normal rate is set automatically by performance bands — leave the override blank to use it.</p>
      <label style="display:flex;gap:8px;align-items:center;font-size:13px;margin-bottom:8px"><input type="checkbox" name="clear_override" ${a.override_commission_rate!=null?'':'disabled'}> Remove the existing override${a.override_commission_rate!=null?' (currently '+a.override_commission_rate+'%)':''}</label>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Affiliate</button>
      </div>
    </form>`;
    document.getElementById('affiliate-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      // EXACT (kanban t_72e1fae7): the typed text, not a parsed float.
      const rateText = fsRateText(data.commission_rate);
      if (!fsRateOk(rateText)) { showToast('Commission rate' + FS_RATE_SENTENCE, 'error'); return; }
      if (rateText === '') delete data.commission_rate; else data.commission_rate = rateText;
      // is_active is a <select> -> the strings "true"/"false"; the API wants a boolean.
      if (data.is_active !== undefined) data.is_active = (data.is_active === 'true');
      // The override: blank means "leave the normal rate alone". Ticking the box is the ONLY way
      // to take an existing override away (the API keeps an omitted value on purpose).
      if (data.clear_override) { data.clear_override = true; delete data.override_commission_rate; delete data.override_note; }
      else {
        delete data.clear_override;
        const overrideText = fsRateText(data.override_commission_rate);
        if (!fsRateOk(overrideText)) { showToast('Override rate' + FS_RATE_SENTENCE, 'error'); return; }
        if (overrideText === '') delete data.override_commission_rate;
        else data.override_commission_rate = overrideText;
        if (data.override_note === '') delete data.override_note;
      }
      try {
        if (id) await api('/affiliates/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/affiliates', { method: 'POST', body: JSON.stringify(data) });
        showToast(id?'Affiliate updated':'Affiliate created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── AFFILIATE PRODUCTS (Both roles — different view) ──
async function renderAffiliateProducts() {
  let items = [];
  try { items = await api('/affiliate-products'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.products || [];
  /* kanban t_ae907da8: the row an Edit button came from already carries every field the modal
     renders (GET /api/v1/affiliate-products is SELECT *), so the modal prefills from it and never
     touches the unrouted detail GET. EDIT_ROWS is the same source the Tags/System Tags editors use. */
  EDIT_ROWS.affiliateProducts = {};
  items.forEach(p => { EDIT_ROWS.affiliateProducts[String(p.id)] = p; });

  const isAdmin = isSuperAdmin();

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">${isAdmin?'Affiliate Products':'My Products'}</h1>
      ${isAdmin ? `<button class="btn btn-primary btn-sm" id="add-product-btn">+ Add Product</button>` : ''}
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">📦</div><div class="title">No products yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Product</th><th>Free plan</th><th>Commission</th><th>Tag</th><th>Shelf</th><th>Status</th>${isAdmin?'<th>Tenant</th>':''}<th>Actions</th></tr></thead>
      <tbody>${items.map(p=>`<tr>
        <td><strong>${x(p.name||p.product_name||'-')}</strong>${p.description?`<div style="font-size:11px;color:var(--muted)">${x(p.description)}</div>`:''}${p.system_tag_name?`<div style="font-size:11px;color:var(--primary)">Tag: ${x(p.system_tag_name)}</div>`:''}</td>
        <td>${p.plan_stated ? `<span class="badge badge-green">${x(p.plan_name||p.plan_slug||'')}</span>` : `<span style="color:var(--muted);font-size:12px">in that app</span>`}</td>
        <td>${p.commission_type==='flat' && p.flat_commission_amount ? `<strong>${x(p.currency||'USD')} ${x(p.flat_commission_amount)}</strong> <span style="font-size:11px;color:var(--muted)">flat</span>` : `<strong>${p.default_commission_rate||p.commission_rate||0}%</strong>${p.plan_stated?` <span style="font-size:11px;color:var(--muted)">from its plan</span>`:''}`}</td>
        <td>${p.system_tag_name ? `<span style="font-size:12px;color:var(--primary)">${x(p.system_tag_name)}</span>` : `<span style="color:var(--danger,#b91c1c);font-size:12px">no tag — cannot be credited</span>`}</td>
        <td>${p.product_origin==='third_party'?`<span class="badge badge-yellow">Verified partner offer</span>`:`<span class="badge badge-blue">Official in-house software</span>`}</td>
        <td><span class="badge ${p.status==='live'?'badge-green':'badge-yellow'}">${x(p.status||'draft')}</span></td>
        ${isAdmin?`<td><span class="badge badge-green">${x(p.tenant_name||p.tenant_id||'-')}</span></td>`:''}
        <td><button class="btn btn-secondary btn-xs" onclick="window._editAffiliateProduct('${p.id}')">${isAdmin?'Edit':'View'}</button></td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindAffiliateProducts() {
  document.getElementById('add-product-btn')?.addEventListener('click', () => openAffiliateProductModal());
}
window._editAffiliateProduct = function(id) { openAffiliateProductModal(id); };
function openAffiliateProductModal(id) {
  STATE.modal = { title: id ? (isSuperAdmin()?'Edit Product':'View Product') : 'Add Product' };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    let p = {};
    if (id) { try { p = await rowForEdit(id, EDIT_ROWS.affiliateProducts, loadAffiliateProductById); }
              catch(e) { return failEdit(e, 'Could not load the affiliate product'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    const isAdmin = isSuperAdmin();
    /* kanban t_5c2a9bde: a plan-derived product (`plan_stated`, i.e. plan_id IS NOT NULL) has no rate
       of its own — its rate IS its plan's (kanban t_92bd5eb6, migration 076), and the API now refuses a
       change with a 409 naming the plan. So the field is rendered read-only with the plan to edit, and
       the form does not send the key at all: a save can then never race the plan's own rate. */
    const rateLocked = !!p.plan_stated;
    body.innerHTML = `<form id="product-form">
      <div class="form-row"><div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(p.name||p.product_name||'')}" ${isAdmin?'':'readonly'}></div><div class="form-group"><label class="form-label">URL</label><input aria-label="URL" class="input" name="url" value="${x(p.url||'')}" ${isAdmin?'':'readonly'}></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Commission Rate (%)</label><input aria-label="Commission Rate (%)" class="input" name="default_commission_rate" type="number" step="any" inputmode="decimal" value="${p.default_commission_rate||p.commission_rate||''}" ${isAdmin && !rateLocked?'':'readonly'}>${rateLocked?`<div style="font-size:11px;color:var(--muted);margin-top:4px">Comes from its plan ${x(p.plan_name||p.plan_slug||'')} — edit the plan to change it.</div>`:''}</div><div class="form-group"><label class="form-label">Shelf (who sells it)</label><select aria-label="Shelf (who sells it)" class="input" name="product_origin" ${isAdmin?'':'disabled'}><option value="in_house" ${!p.is_third_party?'selected':''}>Official in-house software</option><option value="third_party" ${p.is_third_party?'selected':''}>Verified partner offer</option></select><div style="font-size:11px;color:var(--muted);margin-top:4px">Decides the shelf the affiliate sees AND which commission ledger the money is booked in. ADASwift is a partner offer because SwiftImpact Solutions sells it.</div></div></div>
      <div class="form-group"><label class="form-label">Description</label><textarea aria-label="Description" class="input" name="description" rows="2" ${isAdmin?'':'readonly'}>${x(p.description||'')}</textarea></div>
      <!-- THE OFFER (kanban t_ef7052c9). Everything an affiliate reads before promoting, and the terms
           the money path honours: a flat offer pays its flat amount, the hold dates when the money
           clears, and the window says how long a referred signup still counts. The shelf above is the
           classification; nothing here is a list in code. No backticks in this comment: it would end
           the template literal that builds the form. -->
      <div class="form-row">
        <div class="form-group"><label class="form-label">Status</label><select aria-label="Status" class="input" name="status" ${isAdmin?'':'disabled'}><option value="draft" ${(p.status||'draft')==='draft'?'selected':''}>draft</option><option value="live" ${p.status==='live'?'selected':''}>live</option><option value="paused" ${p.status==='paused'?'selected':''}>paused</option><option value="ended" ${p.status==='ended'?'selected':''}>ended</option></select><div style="font-size:11px;color:var(--muted);margin-top:4px">A partner offer cannot go live without a destination URL and a commission value. Status and the old Active flag are the same lifecycle.</div></div>
        <div class="form-group"><label class="form-label">Business name</label><input aria-label="Business name" class="input" name="owner_name" value="${x(p.owner_name||'')}" ${isAdmin?'':'readonly'}><div style="font-size:11px;color:var(--muted);margin-top:4px">Who sells it — SwiftSoftware for our own software, SwiftImpact Solutions for ADASwift.</div></div>
      </div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Product type</label><select aria-label="Product type" class="input" name="product_type" ${isAdmin?'':'disabled'}><option value="software" ${(p.product_type||'software')==='software'?'selected':''}>software</option><option value="saas" ${p.product_type==='saas'?'selected':''}>saas</option><option value="course" ${p.product_type==='course'?'selected':''}>course</option><option value="service" ${p.product_type==='service'?'selected':''}>service</option><option value="physical" ${p.product_type==='physical'?'selected':''}>physical</option><option value="other" ${p.product_type==='other'?'selected':''}>other</option></select></div>
        <div class="form-group"><label class="form-label">Commission type</label><select aria-label="Commission type" class="input" name="commission_type" ${isAdmin?'':'disabled'}><option value="percentage" ${(p.commission_type||'percentage')==='percentage'?'selected':''}>percentage of the sale</option><option value="flat" ${p.commission_type==='flat'?'selected':''}>flat amount</option></select></div>
      </div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Flat amount</label><input aria-label="Flat amount" class="input" name="flat_commission_amount" inputmode="decimal" value="${p.flat_commission_amount!=null?x(p.flat_commission_amount):''}" ${isAdmin?'':'readonly'}><div style="font-size:11px;color:var(--muted);margin-top:4px">Used when the type is flat. Leave blank for percentage.</div></div>
        <div class="form-group"><label class="form-label">Currency</label><input aria-label="Currency" class="input" name="currency" maxlength="3" value="${x(p.currency||'USD')}" ${isAdmin?'':'readonly'}></div>
      </div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Hold (days before it clears)</label><input aria-label="Hold days" class="input" name="hold_days" type="number" min="0" step="1" value="${p.hold_days!=null?p.hold_days:30}" ${isAdmin?'':'readonly'}></div>
        <div class="form-group"><label class="form-label">Attribution window (months)</label><input aria-label="Attribution window (months)" class="input" name="attribution_window_months" type="number" min="0" step="1" value="${p.attribution_window_months!=null?p.attribution_window_months:''}" ${isAdmin?'':'readonly'}><div style="font-size:11px;color:var(--muted);margin-top:4px">Blank or 0 = lifetime. A sale recorded after this window pays nothing.</div></div>
      </div>
      <div class="form-group"><label class="form-label">Payout method note</label><input aria-label="Payout method note" class="input" name="payout_method_note" value="${x(p.payout_method_note||'')}" ${isAdmin?'':'readonly'}></div>
      <div class="form-group"><label class="form-label">Partner contact</label><input aria-label="Partner contact" class="input" name="partner_contact" value="${x(p.partner_contact||'')}" ${isAdmin?'':'readonly'}></div>
      <div class="form-group"><label class="form-label">Tracking template</label><input aria-label="Tracking template" class="input" name="tracking_template" value="${x(p.tracking_template||'')}" ${isAdmin?'':'readonly'}><div style="font-size:11px;color:var(--muted);margin-top:4px">Optional. The parameter the partner's own site reads, with {code} where the affiliate's code goes. Empty = the copied link is the plain destination and the partner reports the sale.</div></div>
      <div class="form-group"><label class="form-label">Instructions for affiliates (markdown)</label><textarea aria-label="Instructions for affiliates" class="input" name="instructions_md" rows="3" ${isAdmin?'':'readonly'}>${x(p.instructions_md||'')}</textarea><div style="font-size:11px;color:var(--muted);margin-top:4px">Shown to the affiliate on the offer, under "Read before you promote".</div></div>
      <!-- kanban t_2b82d8f0: the System Tag link (affiliate attribution). A product with no tag can be
           promoted but never attributed: tag_logic::attribute_affiliate_on_tags (src/tag_logic.rs:319)
           resolves every active product whose system_tag_id equals the tag the lead received. Options are
           loaded below from GET /api/v1/admin/system-tags — the route that had no caller in any shipped
           surface. "(No system tag)" clears the link; the API needs the explicit additive
           clear_system_tag flag for that, because a bare null KEEPS the stored tag (a backtick in
           this comment would terminate the template literal that builds this form). -->
      <div class="form-group"><label class="form-label">System Tag</label><select aria-label="System Tag" class="input" name="system_tag_id" id="product-system-tag" ${isAdmin?'':'disabled'}><option value="">(No system tag)</option>${p.system_tag_id?`<option value="${x(p.system_tag_id)}" selected>${x(p.system_tag_name||'Current system tag')}</option>`:''}</select><div style="font-size:11px;color:var(--muted);margin-top:4px">Attributes this product to the affiliate who brought a lead carrying the tag.</div></div>
      ${isAdmin?`<div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Product</button>
      </div>`:''}
    </form>`;
    if (isAdmin) {
      /* The picker is FILLED by the route that had no caller (kanban t_2b82d8f0). */
      api('/admin/system-tags').then((list) => {
        const sel = document.getElementById('product-system-tag');
        if (!sel) return;
        const arr = Array.isArray(list) ? list : ((list && list.data) || []);
        arr.forEach((t) => {
          if (String(t.id) === String(p.system_tag_id || '')) return;   /* already offered, with its own name */
          const o = document.createElement('option');
          o.value = t.id; o.textContent = t.name || '';
          sel.appendChild(o);
        });
      }).catch(() => {});
      const tagSel = document.getElementById('product-system-tag');
      if (tagSel) tagSel.value = p.system_tag_id || '';
      /* kanban t_24941022: the lifecycle toggle, in the same shape as #webhook-active-toggle. */
      document.getElementById('product-form')?.addEventListener('submit', async (e) => {
        e.preventDefault();
        const fd = new FormData(e.target);
        const data = Object.fromEntries(fd);
        /* kanban t_2b82d8f0: a BLANK number input arrives as '' and serde refuses it
           ("invalid type: string \"\", expected f64" -> 422), so the key is dropped instead: absent means
           "keep" on PUT and 0.0 on POST (the handler's own unwrap_or). Measured on the deployed binary. */
        /* EXACT (kanban t_72e1fae7): the box's text goes out as-is, so a rate typed as 12.3456 is
           stored as 12.3456. A blank box is still dropped (absent = keep on PUT, 0 on POST). */
        const productRateText = fsRateText(data.default_commission_rate);
        if (!fsRateOk(productRateText)) { showToast('Commission rate' + FS_RATE_SENTENCE, 'error'); return; }
        if (productRateText === '') delete data.default_commission_rate;
        else data.default_commission_rate = productRateText;
        /* kanban t_5c2a9bde: a plan-derived product's rate comes from its plan, so the form never sends
           the key at all — the API would refuse a different value with a 409 naming the plan, and the
           handler writes the plan's own rate back for a product whose plan owns the column. */
        if (rateLocked) delete data.default_commission_rate;
        /* `system_tag_id` goes out as JSON null, never "" (axum answers a bare 422 "UUID parsing failed");
           null alone KEEPS a stored tag (measured), so un-assigning one sends the additive
           `clear_system_tag` flag — kanban t_2b82d8f0. */
        const tagVal = data.system_tag_id || '';
        data.system_tag_id = tagVal || null;
        if (id && !tagVal && p.system_tag_id) data.clear_system_tag = true;
        /* kanban t_24941022 / t_ef7052c9: ONE lifecycle. The Status select now carries the lifecycle (the
           old Active toggle was the same state in a second vocabulary); the API sets is_active from it and
           a migration-176 trigger keeps every other writer in step. */
        const statusSel = document.querySelector('#product-form [name="status"]');
        const chosenStatus = statusSel ? statusSel.value : (p.status || 'draft');
        data.status = chosenStatus;
        delete data.is_active;
        /* The shelf IS the classification: the API derives is_third_party (and migration 176 derives
           product_origin from it), so only the one word is sent. */
        delete data.is_third_party;
        /* A blank numeric box on PUT means "keep": drop it. `attribution_window_months` is the one
           exception — 0 is a real answer (lifetime), so a typed 0 is sent and a blank box is dropped. */
        ['hold_days', 'attribution_window_months'].forEach(function(k){
          if (data[k] === '' || data[k] == null) delete data[k];
        });
        if (data.flat_commission_amount === '' || data.flat_commission_amount == null) delete data.flat_commission_amount;
        try {
          if (id) await api('/affiliate-products/'+id, { method: 'PUT', body: JSON.stringify(data) });
          else await api('/affiliate-products', { method: 'POST', body: JSON.stringify(data) });
          showToast(id?'Product updated':'Product created', 'success');
          STATE.modal = null; renderApp();
        } catch(e) { showToast(e.message, 'error'); }
      });
    }
  }, 100);
}

// ── AFFILIATE PAYOUTS ──
// kanban cron-2026-10-31: both payout WRITE routes shipped with NO UI anywhere in the fleet —
// `POST /api/v1/affiliate-payouts` (record a payout) and `POST /api/v1/affiliate-payouts/:id/pay`
// (settle it) — while this screen rendered a "+ Record Payout" button whose bind function was
// empty, so clicking it did nothing at all (measured on admin.funnelswift.net: the served page is
// byte-identical to this file and `function bindAffiliatePayouts() {}` is on it). An operator could
// neither record nor settle an affiliate payout from the console. David's rule: a backend route
// with no UI is a defect. PAYOUT_ROWS is the row an action button came from, keyed by id.
let PAYOUT_ROWS = {};
async function renderAffiliatePayouts() {
  let items = [];
  try { items = await api('/affiliate-payouts'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.payouts || [];
  PAYOUT_ROWS = {};
  items.forEach(p => { PAYOUT_ROWS[String(p.id)] = p; });

  const isAdmin = isSuperAdmin();

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">${isAdmin?'Affiliate Payouts':'My Payouts'}</h1>
      ${isAdmin ? `<button class="btn btn-primary btn-sm" id="add-payout-btn">+ Record Payout</button>` : ''}
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">💰</div><div class="title">No payouts yet</div><div class="desc">${isAdmin?'Use “Record Payout” to log what an affiliate has earned.':'A payout appears here once the operator records one.'}</div></div>` : `
    <div class="stats-grid">
      <div class="stat-card"><div class="stat-value">${formatCurrency(items.reduce((s,i)=>s+(i.amount||0),0))}</div><div class="stat-label">Total${isAdmin?' Payouts':' Earned'}</div></div>
      <div class="stat-card"><div class="stat-value">${items.filter(i=>i.status==='pending').length}</div><div class="stat-label">Pending</div></div>
      <div class="stat-card"><div class="stat-value">${items.filter(i=>i.status==='paid').length}</div><div class="stat-label">Paid</div></div>
    </div>
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>ID</th>${isAdmin?'<th>Affiliate</th>':''}<th>Amount</th><th>Method</th><th>Status</th><th>Date</th>${isAdmin?'<th>Actions</th>':''}</tr></thead>
      <tbody>${items.map(p=>`<tr>
        <td><code style="font-size:11px">${x(p.id).substring(0,8)}</code></td>
        ${isAdmin?`<td>${x(p.affiliate_name||p.affiliate_id||'-')}</td>`:''}
        <td><strong>${formatCurrency(p.amount)}</strong></td>
        <td>${x(p.method||'-')}</td>
        <td><span class="badge ${p.status==='paid'?'badge-green':p.status==='pending'?'badge-yellow':'badge-red'}">${x(p.status)}</span></td>
        <td>${formatDate(p.paid_at||p.created_at||p.payout_date)}</td>
        ${isAdmin?`<td>${p.status==='paid'?'<span style="font-size:12px;color:var(--muted)">Settled</span>':`<button class="btn btn-primary btn-xs" data-pay-payout="${x(p.id)}">Mark paid</button>`}</td>`:''}
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindAffiliatePayouts() {
  document.getElementById('add-payout-btn')?.addEventListener('click', () => window._openPayoutModal());
  document.querySelectorAll('[data-pay-payout]').forEach(btn => {
    btn.addEventListener('click', () => window._payPayout(btn.getAttribute('data-pay-payout')));
  });
}
/* Settling a payout is a money record, so it is confirmed before the write and the table repaints
   from GET /affiliate-payouts afterwards — the row itself is the proof, not the toast. */
window._payPayout = function(id) {
  const p = PAYOUT_ROWS[String(id)] || {};
  STATE.modal = { title: 'Mark this payout as paid?', content:
    `<p style="font-size:13px;margin:0 0 6px">${formatCurrency(p.amount)} to <strong>${x(p.affiliate_name||p.affiliate_id||'this affiliate')}</strong>.</p>
     <p style="font-size:12px;color:var(--muted);margin:0 0 12px">This records the payment in the affiliate's history. It does not move money.</p>
     <div style="display:flex;gap:8px;justify-content:flex-end">
       <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
       <button type="button" class="btn btn-primary" id="payout-pay-confirm">Yes, mark paid</button>
     </div>` };
  renderApp();
  document.getElementById('payout-pay-confirm')?.addEventListener('click', async () => {
    try {
      await api('/affiliate-payouts/' + encodeURIComponent(id) + '/pay', { method: 'POST' });
      showToast('Payout marked paid', 'success');
      STATE.modal = null; renderApp();
    } catch(e) { showToast(e.message, 'error'); }
  });
};
/* Recording a payout needs the affiliate's PLATFORM USER id: `affiliate_payouts.affiliate_user_id`
   is a uuid keyed to `affiliates.user_id`, which the affiliate list only started carrying once the
   server selected that column. An affiliate with no linked account cannot be paid, so the form says
   exactly that instead of offering a choice the server would refuse. */
window._openPayoutModal = function() {
  STATE.modal = { title: 'Record a Payout', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    const body = document.getElementById('modal-body');
    if (!body) return;
    let affs = [];
    try { affs = await api('/affiliates'); } catch(e) { affs = []; }
    if (!Array.isArray(affs)) affs = affs.data || affs.affiliates || [];
    const payable = affs.filter(a => a.user_id);
    if (payable.length === 0) {
      body.innerHTML = `<div class="empty">
        <div class="icon">🔗</div>
        <div class="title">No affiliate has a linked account yet</div>
        <div class="desc">A payout is recorded against the affiliate's own user account. None of the ${affs.length} affiliate${affs.length===1?'':'s'} in this workspace is linked to one yet: an affiliate who joins the programme themselves carries a linked account, while one added by hand in this console does not. A linked affiliate appears in this form.</div>
        <div style="margin-top:12px"><button type="button" class="btn btn-secondary" onclick="window._closeModal()">Close</button></div>
      </div>`;
      return;
    }
    body.innerHTML = `<form id="payout-form">
      <div class="form-group"><label class="form-label">Affiliate</label>
        <select aria-label="Affiliate" class="input" name="affiliate_user_id" required>
          ${payable.map(a=>`<option value="${x(a.user_id)}">${x(a.name||a.email||'Affiliate')} — ${x(a.email||'')}</option>`).join('')}
        </select></div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Amount</label><input aria-label="Amount" class="input" name="amount" type="number" min="0.01" step="any" inputmode="decimal" required placeholder="0.00"><div style="font-size:11px;color:var(--muted);margin-top:4px">Exactly as typed, up to 4 decimal places.</div></div>
        <div class="form-group"><label class="form-label">Method</label>
          <select aria-label="Method" class="input" name="method">
            <option value="bank_transfer">Bank transfer</option>
            <option value="paypal">PayPal</option>
            <option value="stripe">Stripe</option>
            <option value="cheque">Cheque</option>
            <option value="other">Other</option>
          </select></div>
      </div>
      <p id="payout-cap-line" style="font-size:12px;color:var(--muted);margin:6px 0 0"></p>
      <p style="color:var(--muted);font-size:12px;margin:0 0 6px">A recorded payout starts as <strong>pending</strong>. Use “Mark paid” on its row once the money has actually gone out — that is what dates it in the affiliate's history.</p>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">Record Payout</button>
      </div>
    </form>`;
    // The cap line paints under the amount input the moment an affiliate is chosen, so an operator
    // sees the cap (or its absence) BEFORE recording a payout — never after a refusal.
    const capSel = document.querySelector('#payout-form select[name="affiliate_user_id"]');
    const capLine = document.getElementById('payout-cap-line');
    const paintCap = async () => {
      if (!capLine) return;
      const uid = capSel && capSel.value;
      if (!uid) { capLine.textContent = ''; return; }
      capLine.textContent = 'Checking monthly cap…';
      try {
        const c = await api('/affiliate-payouts/cap/' + encodeURIComponent(uid));
        if (c && c.in_band === false) {
          capLine.textContent = 'This affiliate has no band yet, so no cap is in force. Bands apply on the daily recompute.';
        } else if (c && c.cap != null) {
          const m = new Date(asUtc(c.period_start)).toLocaleDateString('en-US', { month: 'long', year: 'numeric', timeZone: 'UTC' });
          capLine.textContent = 'Monthly cap ' + formatCurrency(c.cap) + ' · paid in ' + m + ': ' + formatCurrency(c.paid_this_month) + ' · remaining ' + formatCurrency(c.remaining);
        } else {
          capLine.textContent = "No monthly cap on this affiliate's band.";
        }
      } catch(e) { capLine.textContent = ''; }
    };
    capSel?.addEventListener('change', paintCap);
    paintCap();
    document.getElementById('payout-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const d = Object.fromEntries(new FormData(e.target));
      // MONEY BOX (kanban t_e2a6f982): the amount is sent as the TEXT that was typed, so the
      // server parses the exact decimal. parseFloat here was the weak spot — and the browser's
      // step=0.01 used to reject a four-place amount before it was ever sent.
      const rawAmount = String(d.amount == null ? '' : d.amount).trim();
      if (!/^\d+(\.\d{1,4})?$/.test(rawAmount) || !(parseFloat(rawAmount) > 0)) {
        showToast('Enter an amount greater than zero, with up to 4 decimal places', 'error'); return;
      }
      try {
        await api('/affiliate-payouts', { method: 'POST', body: JSON.stringify({
          affiliate_user_id: d.affiliate_user_id, amount: rawAmount, method: d.method, status: 'pending' }) });
        showToast('Payout recorded', 'success');
        STATE.modal = null; renderApp();
      } catch(err) { showToast(err.message, 'error'); }
    });
  }, 100);
};

// ════════════════ RATE BANDS (Super Admin) ════════════════
// David, 2026-10-03: the performance bands are seeded policy ("rows you can edit"). The admin guide
// already said so; this is the screen that makes it true. Editing a band takes effect on the next
// scheduled recompute (internal apply-rate-bands, daily).
let BAND_ROWS = {};
async function renderRateBands() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div><div class="desc">Only super admins can edit rate bands.</div></div>`;
  let bands = [];
  try { const r = await api('/affiliate-rate-bands'); bands = Array.isArray(r) ? r : (r.bands || []); }
  catch(e) { showToast(e.message, 'error'); }
  BAND_ROWS = {};
  bands.forEach(b => { BAND_ROWS[String(b.id)] = b; });
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:16px">
      <h1 style="font-size:22px;font-weight:700">Rate Bands</h1>
      <button class="btn btn-primary btn-sm" id="add-band-btn">+ Add Band</button>
    </div>
    <p style="color:var(--muted);font-size:13px;margin-bottom:16px">An affiliate's standing rate rises
    automatically to the <strong>best band they qualify for</strong> &mdash; a minimum number of paying
    customers and a minimum number of apps per customer, with the rate to pay while it applies. These are
    your rows: edit the thresholds or percentages here (no code change), and the next scheduled recompute
    picks them up. An affiliate below every band keeps their existing rate. A band can also carry a
    <strong>monthly cap</strong> &mdash; the most its affiliates can be paid in one calendar month
    (UTC). A cap never forfeits commission: anything above it stays owed and is paid from the 1st of
    the next month. Leave it blank for no cap.</p>
    ${bands.length === 0 ? `<div class="empty"><div class="icon">📈</div><div class="title">No bands yet</div><div class="desc">Add one to start raising rates automatically.</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Band</th><th>Min paying customers</th><th>Min apps / customer</th><th>Rate</th><th>Order</th><th>Active</th><th>Monthly cap</th><th>Actions</th></tr></thead>
      <tbody>${bands.map(b=>`<tr>
        <td><strong>${x(b.label)}</strong></td>
        <td>${b.min_paying_customers}</td>
        <td>${b.min_apps_per_customer}</td>
        <td><strong>${b.rate}%</strong></td>
        <td>${b.sort_order}</td>
        <td><span class="badge ${b.is_active?'badge-green':'badge-yellow'}">${b.is_active?'Active':'Off'}</span></td>
        <td>${b.monthly_commission_cap!=null?formatCurrency(b.monthly_commission_cap)+' / month':'<span style="opacity:.6">No cap</span>'}</td>
        <td>
          <button class="btn btn-secondary btn-xs" onclick="window._editBand('${b.id}')">Edit</button>
          <button class="btn btn-secondary btn-xs" onclick="window._deleteBand('${b.id}')">Delete</button>
        </td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindRateBands() {
  document.getElementById('add-band-btn')?.addEventListener('click', () => openBandModal());
}
window._editBand = function(id) { openBandModal(id); };
window._deleteBand = async function(id) {
  const b = BAND_ROWS[String(id)] || {};
  if (!confirm('Delete the band "' + (b.label || '') + '"? Affiliates whose rate it set keep their current rate. The band\'s monthly cap is removed with it, so its affiliates become uncapped.')) return;
  try { await api('/affiliate-rate-bands/' + id, { method: 'DELETE' }); showToast('Band deleted', 'success'); renderApp(); }
  catch(e) { showToast(e.message, 'error'); }
};
function openBandModal(id) {
  const b = id ? (BAND_ROWS[String(id)] || {}) : {};
  STATE.modal = { title: id ? 'Edit Rate Band' : 'Add Rate Band' };
  STATE.modalData = { id };
  renderApp();
  setTimeout(() => {
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="band-form">
      <div class="form-group"><label class="form-label">Label</label><input aria-label="Label" class="input" name="label" value="${x(b.label||'')}" required placeholder="e.g. Growing"></div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Minimum paying customers</label><input aria-label="Minimum paying customers" class="input" name="min_paying_customers" type="number" min="0" step="1" value="${b.min_paying_customers!=null?b.min_paying_customers:0}"></div>
        <div class="form-group"><label class="form-label">Minimum apps per customer</label><input aria-label="Minimum apps per customer" class="input" name="min_apps_per_customer" type="number" min="1" step="1" value="${b.min_apps_per_customer!=null?b.min_apps_per_customer:1}"></div>
      </div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Rate (%)</label><input aria-label="Rate (%)" class="input" name="rate" type="number" min="0" max="100" step="any" inputmode="decimal" value="${b.rate!=null?b.rate:''}" required></div>
        <div class="form-group"><label class="form-label">Sort order</label><input aria-label="Sort order" class="input" name="sort_order" type="number" step="1" value="${b.sort_order!=null?b.sort_order:0}"></div>
      </div>
      <div class="form-group"><label class="form-label">Monthly cap ($)</label><input aria-label="Monthly cap ($)" class="input" name="monthly_commission_cap" type="number" min="0" step="any" inputmode="decimal" value="${b.monthly_commission_cap!=null?b.monthly_commission_cap:''}" placeholder="No cap"></div>
      <p style="color:var(--muted);font-size:12px;margin:2px 0 8px">The most commission this band's affiliates can be <strong>paid</strong> in one calendar month (UTC). Leave blank for no cap. A cap never forfeits commission &mdash; anything above it stays owed and can be paid from the 1st of the next month.</p>
      <label style="display:flex;align-items:center;gap:8px;font-size:13px;margin:8px 0 0"><span class="toggle ${b.is_active!==false?'on':''}" id="band-active-toggle"></span> Active</label>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Band</button>
      </div>
    </form>`;
    document.getElementById('band-active-toggle')?.addEventListener('click', function(){ this.classList.toggle('on'); });
    document.getElementById('band-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const data = Object.fromEntries(new FormData(e.target));
      data.min_paying_customers = parseInt(data.min_paying_customers || '0', 10);
      data.min_apps_per_customer = parseInt(data.min_apps_per_customer || '1', 10);
      data.sort_order = parseInt(data.sort_order || '0', 10);
      /* EXACT (kanban t_72e1fae7): both money boxes are sent as typed text. */
      const bandRateText = fsRateText(data.rate);
      if (!fsRateOk(bandRateText) || bandRateText === '') { showToast('Rate' + FS_RATE_SENTENCE, 'error'); return; }
      data.rate = bandRateText;
      const capText = fsRateText(data.monthly_commission_cap);
      if (!fsRateOk(capText)) { showToast('Monthly cap' + FS_RATE_SENTENCE, 'error'); return; }
      data.monthly_commission_cap = capText === '' ? null : capText;
      data.is_active = document.getElementById('band-active-toggle').classList.contains('on');
      try {
        if (id) await api('/affiliate-rate-bands/' + id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/affiliate-rate-bands', { method: 'POST', body: JSON.stringify(data) });
        showToast(id ? 'Band updated' : 'Band created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── EMAIL TEMPLATES ──

// ════════════════ COMMISSION GROUPS ════════════════
// David, 2026-09-29: *"I can do it override and do an overall by selecting which products are the
// same."* The backend for this has existed since `7ee9eb1` and had NO screen — a capability nobody
// could reach is a defect in this fleet. This is the screen: tick several products, give them ONE
// rate, and set a single product's rate on its own.
async function renderCommissionGroups() {
  let groups = [], products = [];
  try { groups = await api('/affiliate-product-groups'); } catch(e) { groups = []; }
  try { products = await api('/affiliate-products'); } catch(e) { products = []; }
  if (!Array.isArray(groups)) groups = groups.data || groups.groups || [];
  if (!Array.isArray(products)) products = products.data || products.products || [];
  /* The calculator's affiliate picker. Read-only list; a refusal leaves an empty picker, never a
     broken screen. */
  let affiliates = [];
  try { affiliates = await api('/affiliates'); } catch(e) { affiliates = []; }
  if (!Array.isArray(affiliates)) affiliates = affiliates.data || affiliates.affiliates || [];
  /* kanban t_5c2a9bde + t_db5d07aa: a plan-derived product (`plan_stated`) is NOT offered in EITHER form.
     Its rate IS its plan's rate (kanban t_92bd5eb6, migration 076): POST /api/v1/affiliate-product-rates/bulk
     refuses the WHOLE request with a 409 naming the plan to edit, and — kanban t_db5d07aa — so do the group
     routes, because a group rate OUTRANKS the product's own rate (`src/commission.rs`, rule 2) and would
     therefore have spoken for the plan: POST /api/v1/affiliate-product-groups (and /:id/products) now answer
     the same 409, and migration 089 refuses the write in the database. So the tick-box list below is the
     same list the bulk form uses: every product whose rate is its OWN. */
  const ratable = products.filter(p => !p.plan_stated);
  const planLocked = products.length - ratable.length;
  const planNote = `${planLocked} product(s) are not listed here: a plan product's rate comes from its plan —
    open <strong>Plans</strong> to change it, and it cannot be put in a group (a group rate would outrank the plan).`;
  EDIT_ROWS.commissionGroups = {};
  groups.forEach(g => { EDIT_ROWS.commissionGroups[String(g.id)] = g; });
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Commission Groups</h1>
    </div>
    <p style="color:var(--muted);font-size:13px;margin-bottom:14px">A group gives <strong>several products one
    rate</strong>. The order is fixed and shown on every commission: <strong>an affiliate's own override beats
    a group rate, a group rate beats a product's own rate, and a product's rate beats the plan's.</strong>
    A <strong>plan</strong> product is the exception: its rate comes from its plan, so it is not offered here —
    a group rate would outrank the plan it mirrors. Groups belong to <strong>this workspace</strong>: an admin
    here sees, re-rates and deletes its own groups (and the shared catalogue's) and can never reach another
    workspace's group or product.</p>

    <div class="card">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:10px">Create a group (one rate for several products)</h2>
      ${planLocked > 0 ? `<p style="color:var(--muted);font-size:12px;margin-bottom:10px">${planNote}</p>` : ''}
      <form id="group-form">
        <div class="form-row">
          <div class="form-group"><label class="form-label">Group name</label>
            <input aria-label="Group name" class="input" name="name" placeholder="e.g. Software bundle" required></div>
          <div class="form-group"><label class="form-label">Rate for the whole group (%)</label>
            <input aria-label="Rate for the whole group (%)" class="input" name="commission_rate" type="number" step="any" inputmode="decimal" min="0" max="100" placeholder="e.g. 35"></div>
        </div>
        <div class="form-group"><label class="form-label">Which products are the same?</label>
          ${ratable.length === 0 ? '<p style="color:var(--muted);font-size:12px">No products with a rate of their own yet.</p>' : `
          <div style="max-height:190px;overflow:auto;border:1px solid var(--border);border-radius:6px;padding:8px">
            ${ratable.map(p => `<label style="display:flex;gap:8px;align-items:center;padding:4px 0;font-size:13px">
              <input type="checkbox" name="product_ids" value="${x(p.id)}"> ${x(p.name || p.product_name || '-')}
              <span style="color:var(--muted)">— now ${p.default_commission_rate != null ? p.default_commission_rate : (p.commission_rate != null ? p.commission_rate : 0)}%</span></label>`).join('')}
          </div>`}
        </div>
        <button type="submit" class="btn btn-primary btn-sm">Create Group</button>
      </form>
    </div>

    ${groups.length === 0 ? '' : `<div class="card">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:10px">Groups (${groups.length})</h2>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>Group</th><th>Rate</th><th>Products</th><th>Actions</th></tr></thead>
        <tbody>${groups.map(g => `<tr>
          <td><strong>${x(g.name || '-')}</strong>${g.description ? `<div style="font-size:11px;color:var(--muted)">${x(g.description)}</div>` : ''}</td>
          <td><strong>${g.commission_rate != null ? g.commission_rate : '-'}%</strong></td>
          <td>${g.product_count != null ? g.product_count : (Array.isArray(g.product_ids) ? g.product_ids.length : '—')}</td>
          <td style="white-space:nowrap">
            <button class="btn btn-secondary btn-xs" onclick="window._membersCommissionGroup('${g.id}')">Members</button>
            <button class="btn btn-secondary btn-xs" onclick="window._editCommissionGroup('${g.id}')">Edit rate</button>
            <button class="btn btn-danger btn-xs" onclick="window._deleteCommissionGroup('${g.id}')">Delete</button>
          </td>
        </tr>`).join('')}</tbody>
      </table></div></div>`}

    <div class="card" id="commission-preview-card">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:10px">What would this pay?</h2>
      <p style="color:var(--muted);font-size:12px;margin-bottom:10px">The same rules the commission
      ledger uses, in the same order: an affiliate&rsquo;s own override, then a group rate, then the
      product&rsquo;s own rate, then the plan&rsquo;s. The answer comes from the server, so it can never
      disagree with what is actually paid.</p>
      <form id="commission-preview-form">
        <div class="form-row">
          <div class="form-group"><label class="form-label">Sale amount</label>
            <input aria-label="Sale amount" class="input" name="amount" type="number" step="0.01" min="0" required placeholder="e.g. 199"></div>
          <div class="form-group"><label class="form-label">Product (optional)</label>
            <select aria-label="Product (optional)" class="input" name="product_id">
              <option value="">Not product specific</option>
              ${products.map(p => `<option value="${x(p.id)}">${x(p.name || p.product_name || '-')}</option>`).join('')}
            </select></div>
          <div class="form-group"><label class="form-label">Affiliate (optional)</label>
            <select aria-label="Affiliate (optional)" class="input" name="affiliate_id">
              <option value="">No affiliate &mdash; the general rate</option>
              ${affiliates.map(a => `<option value="${x(a.affiliate_id || a.id)}">${x(a.name || a.full_name || a.email || '-')}</option>`).join('')}
            </select></div>
        </div>
        <button type="submit" class="btn btn-secondary btn-sm">Show the payout</button>
      </form>
      <div id="commission-preview-out" style="margin-top:12px;font-size:14px"></div>
    </div>

    <div class="card">
      <h2 style="font-size:16px;font-weight:600;margin-bottom:10px">Set a rate for selected products</h2>
      <p style="color:var(--muted);font-size:12px;margin-bottom:10px">Use this to change one product's own rate
      without making a group, or to correct several at once.</p>
      ${planLocked > 0 ? `<p style="color:var(--muted);font-size:12px;margin-bottom:10px">${planNote}</p>` : ''}
      <form id="bulk-rate-form">
        <div class="form-group">
          ${ratable.length === 0 ? '<p style="color:var(--muted);font-size:12px">No products with a rate of their own yet.</p>' : `
          <div style="max-height:190px;overflow:auto;border:1px solid var(--border);border-radius:6px;padding:8px">
            ${ratable.map(p => `<label style="display:flex;gap:8px;align-items:center;padding:4px 0;font-size:13px">
              <input type="checkbox" name="product_ids" value="${x(p.id)}"> ${x(p.name || p.product_name || '-')}
              <span style="color:var(--muted)">— now ${p.default_commission_rate != null ? p.default_commission_rate : (p.commission_rate != null ? p.commission_rate : 0)}%</span></label>`).join('')}
          </div>`}
        </div>
        <div class="form-row">
          <div class="form-group"><label class="form-label">New rate for the ticked products (%)</label>
            <input aria-label="New rate for the ticked products (%)" class="input" name="commission_rate" type="number" step="any" inputmode="decimal" min="0" max="100" required placeholder="e.g. 25"></div>
        </div>
        <button type="submit" class="btn btn-primary btn-sm">Set Rate</button>
      </form>
    </div>
  </div>`;
}
function bindCommissionGroups() {
  document.getElementById('group-form')?.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const ids = fd.getAll('product_ids').map(String).filter(Boolean);
    const rateRaw = fd.get('commission_rate');
    const payload = { name: (fd.get('name') || '').toString().trim() };
    // EXACT (kanban t_72e1fae7): the typed rate text, never Number().
    if (rateRaw !== null && rateRaw !== '') {
      const groupRate = fsRateText(rateRaw);
      if (!fsRateOk(groupRate)) { showToast('Rate for the group' + FS_RATE_SENTENCE, 'error'); return; }
      payload.commission_rate = groupRate;
    }
    if (ids.length) payload.product_ids = ids;
    if (!payload.name) { showToast('A group needs a name', 'error'); return; }
    try {
      const r = await api('/affiliate-product-groups', { method: 'POST', body: JSON.stringify(payload) });
      /* The SERVER's own counts, not the tick count (kanban t_e8a297fb). A group is scoped to this
         workspace plus the shared catalogue, so an id the call could not reach comes back as
         `products_skipped` — the toast must never claim more landed than actually did, the same rule
         the bulk rate toast below follows (kanban t_5c2a9bde). */
      const done = (r && typeof r.products_assigned === 'number') ? r.products_assigned : 0;
      const skipped = (r && r.products_skipped) || 0;
      showToast('Group created' + (done ? ' with ' + done + ' product(s)' : '')
        + (skipped ? ' — ' + skipped + ' product(s) not reachable from this workspace' : ''),
        (skipped && !done) ? 'error' : 'success');
      renderView();
    } catch(e) { showToast(e.message, 'error'); }
  });
  document.getElementById('bulk-rate-form')?.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const ids = fd.getAll('product_ids').map(String).filter(Boolean);
    // EXACT (kanban t_72e1fae7): the typed rate text, never Number().
    const rate = fsRateText(fd.get('commission_rate'));
    if (!ids.length) { showToast('Tick at least one product', 'error'); return; }
    if (!fsRateOk(rate) || rate === '') { showToast('Enter a rate' + FS_RATE_SENTENCE, 'error'); return; }
    try {
      const r = await api('/affiliate-product-rates/bulk', { method: 'POST', body: JSON.stringify({ product_ids: ids, commission_rate: rate }) });
      /* The server's own count, not the tick count: it reports what it actually wrote (`products_updated`)
         and the ids it could not reach (`products_skipped`), so a toast can never claim more than landed
         (kanban t_5c2a9bde). */
      const done = (r && typeof r.products_updated === 'number') ? r.products_updated : ids.length;
      const skipped = (r && r.products_skipped) || 0;
      showToast('Rate set on ' + done + ' product(s)' + (skipped ? ' — ' + skipped + ' not reachable' : ''), (skipped && !done) ? 'error' : 'success');
      renderView();
    } catch(e) { showToast(e.message, 'error'); }
  });
  /* kanban cron-2026-11-08 — GET /api/v1/affiliate-commission-rules/preview had NO caller in any
     served root: the operator could set a rate but never see what it pays. This form asks the
     server (the same resolve() the ledger uses) and prints its own rate and sentence. */
  document.getElementById('commission-preview-form')?.addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const fd = new FormData(ev.target);
    const amount = Number(fd.get('amount'));
    const out = document.getElementById('commission-preview-out');
    const money = v => '$' + (Number(v) || 0).toFixed(2);
    if (!Number.isFinite(amount) || amount <= 0) {
      if (out) out.innerHTML = '<span style="color:#b91c1c">Enter a sale amount above zero.</span>';
      return;
    }
    const qs = new URLSearchParams({ amount: String(amount) });
    const pid = String(fd.get('product_id') || '').trim();
    const aid = String(fd.get('affiliate_id') || '').trim();
    if (pid) qs.set('product_id', pid);
    if (aid) qs.set('affiliate_id', aid);
    if (out) out.innerHTML = '<span style="color:var(--muted)">Working it out&hellip;</span>';
    try {
      const r = await api('/affiliate-commission-rules/preview?' + qs.toString());
      const rate = Number((r && r.rate) || 0);
      const pay = Number((r && r.commission) || 0);
      if (out) out.innerHTML = '<div><strong>' + money(pay) + '</strong> on a ' + money(amount)
        + ' sale &mdash; at ' + rate + '%.</div>'
        + (r && r.explanation ? '<div style="color:var(--muted);font-size:12px;margin-top:4px">Rate from '
            + x(r.explanation) + '</div>' : '');
    } catch(e) {
      if (out) out.innerHTML = '<span style="color:#b91c1c">' + x(e.message || 'Could not work that out') + '</span>';
    }
  });
}
window._deleteCommissionGroup = async function(id) {
  if (!confirm('Delete this group? Products in it keep their own rates — deleting a group never deletes products.')) return;
  try { await api('/affiliate-product-groups/' + encodeURIComponent(id), { method: 'DELETE' }); showToast('Group deleted', 'success'); renderView(); }
  catch(e) { showToast(e.message, 'error'); }
};

/* kanban t_4b7991fd: `PUT /:id` (re-rate/rename) and `POST /:id/products` (replace membership) were
   API-only — the module doc claimed every route here had a control, and these two did not. Both are
   wired below in the shape t_619533e2/t_dc79fb2a used for tab audience: a control on the view that
   calls the route, and a toast driven by the SERVER's own numbers, never the tick count (t_e8a297fb).
   WIRED, not retired, because delete+recreate is not an equivalent operator path: a group DELETE nulls
   every member's `group_id` (products fall back to their own rate until re-ticked) and re-creating a
   group owned by the shared SYSTEM catalogue would re-own it to this workspace. "Edit rate" changes
   the rate in place; "Members" replaces the membership and reports what really landed. */
window._editCommissionGroup = function(id) {
  const g = EDIT_ROWS.commissionGroups[String(id)] || {};
  STATE.modal = { title: 'Edit Commission Group' };
  STATE.modalData = { id };
  renderApp();
  setTimeout(() => {
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="group-edit-form">
      <div class="form-group"><label class="form-label">Group name</label>
        <input aria-label="Group name" class="input" name="name" value="${x(g.name || '')}" required></div>
      <div class="form-group"><label class="form-label">Rate for the whole group (%)</label>
        <input aria-label="Rate for the whole group (%)" class="input" name="commission_rate" type="number" step="any" inputmode="decimal" min="0" max="100" value="${g.commission_rate != null ? g.commission_rate : ''}" placeholder="e.g. 35"></div>
      <div class="form-group"><label class="form-label">Description</label>
        <textarea aria-label="Description" class="input" name="description" rows="2">${x(g.description || '')}</textarea></div>
      <label style="display:flex;gap:8px;align-items:center;font-size:13px">
        <input type="checkbox" name="clear_rate"> Remove the group rate — every member falls back to its own rate</label>
      <p style="font-size:12px;color:var(--muted);margin-top:8px">Changing the rate here re-rates the
      group <strong>in place</strong>: its membership does not move (use <strong>Members</strong> for that).</p>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">Update Group</button>
      </div>
    </form>`;
    document.getElementById('group-edit-form').addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const fd = new FormData(ev.target);
      const name = (fd.get('name') || '').toString().trim();
      if (!name) { showToast('A group needs a name', 'error'); return; }
      /* The PUT COALESCEs per field: an omitted field keeps its stored value, and the description is
         sent as typed so emptying the box is the one way to clear it. */
      const payload = { name, description: (fd.get('description') || '').toString() };
      const rateRaw = fd.get('commission_rate');
      if (fd.get('clear_rate')) payload.clear_commission_rate = true;
      else if (rateRaw !== null && rateRaw !== '') {
        const groupRate = fsRateText(rateRaw);
        if (!fsRateOk(groupRate)) { showToast('Rate for the group' + FS_RATE_SENTENCE, 'error'); return; }
        payload.commission_rate = groupRate;
      }
      try {
        const r = await api('/affiliate-product-groups/' + encodeURIComponent(id), { method: 'PUT', body: JSON.stringify(payload) });
        showToast((r && r.message) ? r.message : 'Group updated', 'success');
        window._closeModal(); renderView();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 0);
};

window._membersCommissionGroup = function(id) {
  const g = EDIT_ROWS.commissionGroups[String(id)] || {};
  STATE.modal = { title: 'Members of ' + (g.name || 'this group') };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    /* Fresh reads, not the last table render: membership is pre-ticked from `product_ids` the SERVER
       reports for this group, so the editor can never show a tick state the database does not have. */
    let products = [], groups = [];
    try { products = await api('/affiliate-products'); } catch(e) { products = []; }
    try { groups = await api('/affiliate-product-groups'); } catch(e) { groups = []; }
    if (!Array.isArray(products)) products = products.data || products.products || [];
    if (!Array.isArray(groups)) groups = groups.data || groups.groups || [];
    const fresh = groups.find(gg => String(gg.id) === String(id));
    const current = new Set(((fresh && fresh.product_ids) || g.product_ids || []).map(String));
    /* The same list the create form offers: a plan product has no rate of its own, so a group rate
       would outrank its plan — both group routes answer that 409. */
    const ratable = products.filter(p => !p.plan_stated);
    /* kanban t_b2a9059b: re-read the host AFTER the reads. renderApp() rebuilds #modal-body, so a
       reference captured before these `await`s points at a DETACHED node the moment the shell
       re-renders (a nav click while the modal is still loading is enough). The markup then lands
       where nobody can see it and the getElementById below returns null, so the bind throws and
       Save Membership stays dead. Capturing here keeps capture -> inject -> bind in one block. */
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="group-members-form">
      <p style="font-size:12px;color:var(--muted);margin-bottom:10px">Tick every product this group should
      cover. Saving <strong>replaces</strong> the membership: an unticked product leaves the group and
      falls back to its own rate; tick nothing to empty the group. A product not listed here (a plan
      product, or another workspace's) is never reachable from this workspace and is left exactly as it is.</p>
      ${ratable.length === 0 ? '<p style="color:var(--muted);font-size:12px">No products with a rate of their own yet.</p>' : `
      <div style="max-height:240px;overflow:auto;border:1px solid var(--border);border-radius:6px;padding:8px">
        ${ratable.map(p => `<label style="display:flex;gap:8px;align-items:center;padding:4px 0;font-size:13px">
          <input type="checkbox" name="product_ids" value="${x(p.id)}" ${current.has(String(p.id)) ? 'checked' : ''}> ${x(p.name || p.product_name || '-')}
          <span style="color:var(--muted)">— now ${p.default_commission_rate != null ? p.default_commission_rate : (p.commission_rate != null ? p.commission_rate : 0)}%</span></label>`).join('')}
      </div>`}
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">Save Membership</button>
      </div>
    </form>`;
    const form = document.getElementById('group-members-form');
    if (form) form.addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const ids = new FormData(ev.target).getAll('product_ids').map(String).filter(Boolean);
      const ticked = new Set(ids);
      try {
        const r = await api('/affiliate-product-groups/' + encodeURIComponent(id) + '/products', { method: 'POST', body: JSON.stringify({ product_ids: ids }) });
        /* The SERVER's own counts, never the tick count (kanban t_e8a297fb): `products_in_group` is what
           really landed and `products_skipped` is a ticked id this workspace cannot reach, so the toast
           never claims more than the database holds. "N left" is the members the SERVER itself showed
           (`current`, from this group's `product_ids`) that the operator did not tick — deliberately NOT
           `previously_removed`: the replace CLEARS every link and then re-sets the ticked ones, so that
           number counts a re-ticked member as removed and would report more leaving than really did
           (measured: 1 product unticked reported "2 removed" — kanban t_4b7991fd). */
        const landed = (r && typeof r.products_in_group === 'number') ? r.products_in_group : 0;
        const left = Array.from(current).filter((cid) => !ticked.has(String(cid))).length;
        const skipped = (r && r.products_skipped) || 0;
        showToast('Membership replaced — ' + landed + ' product(s) in the group'
          + (left ? ', ' + left + ' left' : '')
          + (skipped ? ' — ' + skipped + ' not reachable from this workspace' : ''),
          (skipped && !landed) ? 'error' : 'success');
        window._closeModal(); renderView();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 0);
};

// ── AFFILIATE REPORTS (kanban t_84ee1817) ───────────────────────────────────────────────────────
// Four views over one reconcilable ledger: by affiliate, by organic (the no-id control), by product,
// by business. One shared filter bar; money that reconciles (ledger = paid + outstanding + reversed,
// shown side by side); CSV export on every view; an affiliate never reaches this screen (admin-only).
const REPORT_VIEWS = [
  { key: 'affiliate', label: 'By Affiliate', icon: '🤝' },
  { key: 'organic',   label: 'By Organic',   icon: '🌱' },
  { key: 'product',   label: 'By Product',   icon: '📦' },
  { key: 'business',  label: 'By Business',  icon: '🏢' },
];
let REPORT_STATE = { view: 'affiliate', from: '', to: '', product: '', business: '', affiliate: '', rail: '', sortKey: null, sortDir: 1, rows: [], totals: null, options: { products: [], affiliates: [] } };

function fsMoney(v) { const n = Number(v == null ? 0 : v); return (isFinite(n) ? n : 0).toFixed(2); }
function fsNum(v) { return Number(v == null ? 0 : v); }

async function renderAffiliateReports() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div><div class="desc">Only admins can see the affiliate programme's reports.</div></div>`;
  // Options for the filter bar (best-effort; an outage leaves the selects empty but the report still runs).
  try { const d = await api('/admin/affiliates'); REPORT_STATE.options.affiliates = (d && d.items) || []; } catch(e) { REPORT_STATE.options.affiliates = []; }
  try { let p = await api('/affiliate-products/admin'); if (!Array.isArray(p)) p = p.items || p.data || p.products || []; REPORT_STATE.options.products = p || []; } catch(e) { REPORT_STATE.options.products = []; }
  const businesses = Array.from(new Set((REPORT_STATE.options.products || []).map(p => p.owner_name || p.business).filter(Boolean)));
  const affOpts = (REPORT_STATE.options.affiliates || []).map(a => `<option value="${x(a.id)}">${x(a.name || a.full_name || a.email)}</option>`).join('');
  const prodOpts = (REPORT_STATE.options.products || []).map(p => `<option value="${x(p.id)}">${x(p.name || p.product_name)}</option>`).join('');
  const bizOpts = businesses.map(b => `<option value="${x(b)}">${x(b)}</option>`).join('');
  const tabs = REPORT_VIEWS.map(v => `<button type="button" class="btn ${REPORT_STATE.view===v.key?'btn-primary':'btn-secondary'} btn-sm" data-report-view="${v.key}">${v.icon} ${v.label}</button>`).join(' ');
  return `<div>
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
      <h1 style="font-size:22px;font-weight:700">Affiliate Reports</h1>
      <button class="btn btn-secondary btn-sm" id="report-export-btn">📥 Export CSV</button>
    </div>
    <p style="font-size:13px;color:var(--muted);margin:4px 0 14px">Who earned what, which product sold, which business owes what, and how much came in with no affiliate. Every number reconciles to the ledger and the payout rows.</p>

    <div class="card" style="padding:12px;margin-bottom:14px">
      <div class="btn-group" id="report-tabs">${tabs}</div>
      <div style="display:flex;gap:10px;flex-wrap:wrap;margin-top:12px;align-items:end">
        <div class="form-group" style="margin:0"><label class="form-label">From</label><input class="input" type="date" id="report-from" value="${x(REPORT_STATE.from)}"></div>
        <div class="form-group" style="margin:0"><label class="form-label">To</label><input class="input" type="date" id="report-to" value="${x(REPORT_STATE.to)}"></div>
        <div class="form-group" style="margin:0"><label class="form-label">Product</label><select class="input" id="report-product" style="min-width:150px"><option value="">All products</option>${prodOpts}</select></div>
        <div class="form-group" style="margin:0"><label class="form-label">Business</label><select class="input" id="report-business" style="min-width:150px"><option value="">All businesses</option>${bizOpts}</select></div>
        <div class="form-group" style="margin:0"><label class="form-label">Affiliate</label><select class="input" id="report-affiliate" style="min-width:150px"><option value="">All affiliates</option>${affOpts}</select></div>
        <div class="form-group" style="margin:0"><label class="form-label">Rail</label><select class="input" id="report-rail" style="min-width:110px"><option value="">All rails</option><option value="nmi">NMI</option><option value="epi">EPI</option><option value="stripe">Stripe</option><option value="paypal">PayPal</option></select></div>
        <button class="btn btn-primary btn-sm" id="report-apply-btn">Apply</button>
      </div>
    </div>

    <div class="card" style="padding:12px;margin-bottom:14px" id="report-reconcile-card">
      <div style="display:flex;gap:22px;flex-wrap:wrap;align-items:center">
        <div><div style="font-size:11px;color:var(--muted)">Ledger (earned)</div><div style="font-size:18px;font-weight:700" id="rc-ledger">$0.00</div></div>
        <div><div style="font-size:11px;color:var(--muted)">Paid out</div><div style="font-size:18px;font-weight:700" id="rc-paid">$0.00</div></div>
        <div><div style="font-size:11px;color:var(--muted)">Outstanding</div><div style="font-size:18px;font-weight:700" id="rc-outstanding">$0.00</div></div>
        <div><div style="font-size:11px;color:var(--muted)">Refunds / clawbacks</div><div style="font-size:18px;font-weight:700" id="rc-reversed">$0.00</div></div>
        <div><span class="badge" id="rc-badge">…</span></div>
      </div>
      <div style="font-size:11px;color:var(--muted);margin-top:6px">earned = paid + outstanding + reversed. A report that disagrees with the ledger is a defect.</div>
    </div>

    <div class="card" style="padding:0">
      <div class="table-wrap" id="report-table-wrap"><table class="table"><tbody><tr><td style="text-align:center;color:#94a3b8;padding:28px">Loading…</td></tr></tbody></table></div>
    </div>
  </div>`;
}

function fsReportQuery() {
  const p = [];
  p.push('view=' + encodeURIComponent(REPORT_STATE.view));
  if (REPORT_STATE.from) p.push('from=' + encodeURIComponent(REPORT_STATE.from));
  if (REPORT_STATE.to) p.push('to=' + encodeURIComponent(REPORT_STATE.to));
  if (REPORT_STATE.product) p.push('product_id=' + encodeURIComponent(REPORT_STATE.product));
  if (REPORT_STATE.business) p.push('business=' + encodeURIComponent(REPORT_STATE.business));
  if (REPORT_STATE.affiliate) p.push('affiliate_id=' + encodeURIComponent(REPORT_STATE.affiliate));
  if (REPORT_STATE.rail) p.push('rail=' + encodeURIComponent(REPORT_STATE.rail));
  return p.join('&');
}

function fsReportColumns(view) {
  if (view === 'affiliate') return [
    { key: 'name', label: 'Affiliate', type: 'text' },
    { key: 'leads', label: 'Leads', type: 'num' },
    { key: 'accounts', label: 'Accounts', type: 'num' },
    { key: 'purchases', label: 'Purchases', type: 'num' },
    { key: 'gross', label: 'Gross', type: 'money' },
    { key: 'commission', label: 'Commission', type: 'money' },
    { key: 'pending', label: 'Pending', type: 'money' },
    { key: 'paid', label: 'Paid', type: 'money' },
    { key: 'reversed', label: 'Clawbacks', type: 'money' },
    { key: 'outstanding', label: 'Outstanding', type: 'money' },
    { key: 'conversion_rate', label: 'Conv. %', type: 'pct' },
  ];
  if (view === 'product') return [
    { key: 'name', label: 'Product', type: 'text' },
    { key: 'business', label: 'Business', type: 'text' },
    { key: 'origin', label: 'Origin', type: 'text' },
    { key: 'leads', label: 'Leads', type: 'num' },
    { key: 'accounts', label: 'Accounts', type: 'num' },
    { key: 'purchases', label: 'Purchases', type: 'num' },
    { key: 'gross', label: 'Gross', type: 'money' },
    { key: 'commission', label: 'Commission', type: 'money' },
    { key: 'average_order', label: 'Avg order', type: 'money' },
  ];
  if (view === 'business') return [
    { key: 'name', label: 'Business', type: 'text' },
    { key: 'origin', label: 'Origin', type: 'text' },
    { key: 'leads', label: 'Leads', type: 'num' },
    { key: 'accounts', label: 'Accounts', type: 'num' },
    { key: 'purchases', label: 'Purchases', type: 'num' },
    { key: 'gross', label: 'Gross', type: 'money' },
    { key: 'commission', label: 'Owed', type: 'money' },
    { key: 'paid', label: 'Paid', type: 'money' },
    { key: 'outstanding', label: 'Outstanding', type: 'money' },
  ];
  // organic — single control row
  return [
    { key: 'name', label: 'Bucket', type: 'text' },
    { key: 'leads', label: 'Leads', type: 'num' },
    { key: 'accounts', label: 'Accounts', type: 'num' },
    { key: 'purchases', label: 'Purchases', type: 'num' },
    { key: 'gross', label: 'Gross', type: 'money' },
  ];
}

function fsReportCellValue(row, col) {
  if (col.key === 'name') return row.affiliate_name || row.product_name || row.business || '—';
  if (col.key === 'business') return row.business || '—';
  if (col.key === 'origin') {
    if (row.product_origin === 'third_party' || row.is_third_party) return '<span class="badge badge-blue">third-party</span>';
    if (row.product_origin === 'in_house') return '<span class="badge badge-green">in-house</span>';
    return '—';
  }
  return fsNum(row[col.key]);
}

function fsReportCellHtml(row, col) {
  const v = fsReportCellValue(row, col);
  if (col.key === 'name') {
    const sub = row.affiliate_email ? `<div style="font-size:11px;color:var(--muted)">${x(row.affiliate_email)}</div>` : (row.business && row.product_name ? `<div style="font-size:11px;color:var(--muted)">${x(row.product_name)}</div>` : '');
    return `<td><strong>${x(v)}</strong>${sub}</td>`;
  }
  if (col.key === 'origin') return `<td>${v}</td>`;
  if (col.type === 'money') return `<td style="text-align:right">$${fsMoney(v)}</td>`;
  if (col.type === 'num') return `<td style="text-align:right">${Number(v).toLocaleString()}</td>`;
  if (col.type === 'pct') return `<td style="text-align:right">${(Number(v)*100).toFixed(1)}%</td>`;
  return `<td>${x(v)}</td>`;
}

function fsRenderReportTable() {
  const wrap = document.getElementById('report-table-wrap');
  if (!wrap) return;
  const view = REPORT_STATE.view;
  const cols = fsReportColumns(view);
  const rows = REPORT_STATE.rows || [];
  // Sort
  if (REPORT_STATE.sortKey) {
    const col = cols.find(c => c.key === REPORT_STATE.sortKey);
    if (col) rows.sort((a, b) => {
      const av = fsReportCellValue(a, col), bv = fsReportCellValue(b, col);
      const cmp = (typeof av === 'number' && typeof bv === 'number') ? (av - bv) : String(av).localeCompare(String(bv));
      return cmp * REPORT_STATE.sortDir;
    });
  }
  const head = cols.map(c => {
    const arrow = REPORT_STATE.sortKey === c.key ? (REPORT_STATE.sortDir === 1 ? ' ▲' : ' ▼') : '';
    return `<th style="cursor:pointer;white-space:nowrap" data-sort-key="${c.key}">${c.label}${arrow}</th>`;
  }).join('');
  const body = rows.length ? rows.map(r => `<tr>${cols.map(c => fsReportCellHtml(r, c)).join('')}</tr>`).join('')
    : `<tr><td colspan="${cols.length}" style="text-align:center;color:#94a3b8;padding:24px">No rows for this filter.</td></tr>`;
  wrap.innerHTML = `<table class="table"><thead><tr>${head}</tr></thead><tbody>${body}</tbody></table>`;
  wrap.querySelectorAll('th[data-sort-key]').forEach(th => th.onclick = () => {
    const key = th.dataset.sortKey;
    if (REPORT_STATE.sortKey === key) REPORT_STATE.sortDir *= -1;
    else { REPORT_STATE.sortKey = key; REPORT_STATE.sortDir = 1; }
    fsRenderReportTable();
  });
}

function fsRenderReconcile() {
  const t = REPORT_STATE.totals || {};
  const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = '$' + fsMoney(v); };
  set('rc-ledger', t.ledger); set('rc-paid', t.paid); set('rc-outstanding', t.outstanding); set('rc-reversed', t.reversed);
  const badge = document.getElementById('rc-badge');
  if (badge) {
    badge.textContent = t.reconciled ? '✓ reconciles' : '✗ MISMATCH';
    badge.className = 'badge ' + (t.reconciled ? 'badge-green' : 'badge-red');
  }
}

async function fsLoadReport() {
  const wrap = document.getElementById('report-table-wrap');
  if (wrap) wrap.innerHTML = '<table class="table"><tbody><tr><td style="text-align:center;color:#94a3b8;padding:28px">Loading…</td></tr></tbody></table>';
  try {
    const d = await api('/admin/affiliate-report?' + fsReportQuery());
    REPORT_STATE.rows = d.rows || [];
    REPORT_STATE.totals = d.totals || {};
    fsRenderReconcile();
    fsRenderReportTable();
  } catch (e) {
    if (wrap) wrap.innerHTML = `<table class="table"><tbody><tr><td style="text-align:center;color:#b91c1c;padding:24px">${x(e.message)}</td></tr></tbody></table>`;
    showToast(e.message, 'error');
  }
}

function bindAffiliateReports() {
  document.querySelectorAll('[data-report-view]').forEach(btn => btn.onclick = () => {
    REPORT_STATE.view = btn.dataset.reportView;
    document.querySelectorAll('[data-report-view]').forEach(b => { b.className = b.dataset.reportView === REPORT_STATE.view ? 'btn btn-primary btn-sm' : 'btn btn-secondary btn-sm'; });
    REPORT_STATE.sortKey = null; REPORT_STATE.sortDir = 1;
    fsLoadReport();
  });
  const from = document.getElementById('report-from'), to = document.getElementById('report-to'),
        product = document.getElementById('report-product'), business = document.getElementById('report-business'),
        affiliate = document.getElementById('report-affiliate'), rail = document.getElementById('report-rail');
  const apply = document.getElementById('report-apply-btn');
  if (apply) apply.onclick = () => {
    REPORT_STATE.from = from ? from.value : ''; REPORT_STATE.to = to ? to.value : '';
    REPORT_STATE.product = product ? product.value : ''; REPORT_STATE.business = business ? business.value : '';
    REPORT_STATE.affiliate = affiliate ? affiliate.value : ''; REPORT_STATE.rail = rail ? rail.value : '';
    REPORT_STATE.sortKey = null; REPORT_STATE.sortDir = 1;
    fsLoadReport();
  };
  const exp = document.getElementById('report-export-btn');
  if (exp) exp.onclick = async () => {
    try {
      const res = await fetch(API_BASE + '/admin/affiliate-report.csv?' + fsReportQuery(), { headers: TOKEN ? { Authorization: 'Bearer ' + TOKEN } : {} });
      if (!res.ok) throw new Error('Could not build the file');
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a'); a.href = url; a.download = 'affiliate-report.csv'; document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      showToast('Report exported', 'success');
    } catch (e) { showToast(e.message, 'error'); }
  };
  fsLoadReport();
}
