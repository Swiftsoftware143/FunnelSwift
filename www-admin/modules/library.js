"use strict";

// ── LIBRARY (fleet standard 6129/6149) ─────────────────────────────────────────────
// Top-level "Library" (singular) section with THREE tabs:
//   • Legal     -> GET /api/v1/legal-library (list) and PUT /api/v1/legal-library (upsert).
//                  The store is `legal_documents` keyed (tenant_id, doc_key); the ONE resolver
//                  (src/handlers/legal_library.rs::resolve) reads it at runtime for every surface.
//   • Playbooks -> GET/POST /api/v1/playbooks, PUT /api/v1/playbooks/:id and
//                  POST /api/v1/playbooks/:id/enabled. The store is the existing playbooks system.
//   • Media     -> GET/POST /api/v1/media and GET/DELETE /api/v1/media/:id (kanban t_08f6049c).
//                  The store is Cloudflare R2: the row carries the bucket key, the bytes never
//                  touch this box. Images and short video, referenced by items by id.
// A surface stores a REFERENCE or an override, never its own copy: editing the account default
// here updates every surface with no redeploy.

// The six doc kinds FunnelSwift ships (mirrors src/handlers/legal_library.rs::DOC_KINDS).
// Only the explanatory subtitle lives here; title/slug/body all come from the API.
const LIB_KIND_HINTS = {
  campaign_rules: 'The rules and terms a visitor agrees to when they enter a campaign.',
  privacy_policy: 'What you collect and why — shown on every public page and the email footer.',
  terms_of_service: 'The terms that govern use of your pages and features.',
  affiliate_disclosure: 'The disclosure shown wherever an affiliate link appears.',
  gdpr_notice: 'The data-rights notice for your public surfaces (GDPR).',
  cookie_consent: 'The cookie-consent wording your pages show in the consent banner.',
};

let LIB_LEGAL = { documents: [], user_overrides: {} };

// ── VIEW ────────────────────────────────────────────────────────────────────────────
async function renderLibrary() {
  const tab = (STATE.data && STATE.data.libraryTab) || 'legal';
  const body = tab === 'playbooks' ? await libraryPlaybooksBody()
    : tab === 'media' ? await libraryMediaBody()
    : await libraryLegalBody();
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:4px">Library</h1>
    <div style="font-size:13px;color:var(--muted);margin-bottom:16px">The text, strategies and media your pages inherit — stored once, read everywhere.</div>
    <div class="tabs">
      <div class="tab ${tab === 'legal' ? 'active' : ''}" data-lib-tab="legal">⚖️ Legal</div>
      <div class="tab ${tab === 'playbooks' ? 'active' : ''}" data-lib-tab="playbooks">🧩 Playbooks</div>
      <div class="tab ${tab === 'media' ? 'active' : ''}" data-lib-tab="media">🖼️ Media</div>
    </div>
    ${body}
  </div>`;
}

function bindLibrary() {
  document.querySelectorAll('[data-lib-tab]').forEach(function (t) {
    t.addEventListener('click', function () {
      STATE.data.libraryTab = t.getAttribute('data-lib-tab');
      renderView();
    });
  });
  const tab = STATE.data && STATE.data.libraryTab;
  if (tab === 'playbooks') bindPlaybooksTab();
  else if (tab === 'media') bindMediaTab();
  else bindLegalTab();
}

// ── LEGAL TAB ───────────────────────────────────────────────────────────────────────
function canEditAccountDefault() {
  if (!USER) return false;
  if (USER.is_admin === true) return true;
  return ['admin', 'company_admin', 'owner', 'super_admin'].indexOf(USER.role) !== -1;
}

function libSourceBadge(source) {
  switch (source) {
    case 'account_default': return '<span class="badge badge-green">saved</span>';
    case 'sample': return '<span class="badge badge-yellow">sample</span>';
    case 'user_override': return '<span class="badge badge-purple">your override</span>';
    case 'item_override': return '<span class="badge badge-blue">item override</span>';
    case 'empty': return '<span class="badge badge-red">empty</span>';
    default: return '<span class="badge badge-blue">' + x(source || '') + '</span>';
  }
}

async function libraryLegalBody() {
  try {
    LIB_LEGAL = await api('/legal-library');
  } catch (e) {
    return '<div class="empty"><div class="icon">⚠️</div><div class="title">Could not load the Legal Library</div><div class="desc">' + x(e.message || '') + '</div></div>';
  }
  const docs = Array.isArray(LIB_LEGAL.documents) ? LIB_LEGAL.documents : [];
  const overrides = LIB_LEGAL.user_overrides || {};
  const isAdmin = canEditAccountDefault();
  const sharedRoot = 'https://funnelswift.net/legal/';

  if (!docs.length) {
    return '<div class="empty"><div class="icon">⚖️</div><div class="title">No legal documents</div><div class="desc">The store answered no document kinds.</div></div>';
  }

  const cards = docs.map(function (d) {
    const key = d.doc_key;
    const hasOverride = !!(overrides[key] && overrides[key].body);
    const preview = (d.body || '').trim();
    const shown = preview.length > 180 ? preview.slice(0, 180) + '…' : preview;
    const tenantRef = USER && USER.tenant_id ? ('?tenant=' + encodeURIComponent(USER.tenant_id)) : '';
    return `<div class="card" style="padding:16px;margin-bottom:12px">
      <div class="card-header" style="margin-bottom:8px">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
          <span class="card-title">${x(d.title)}</span>
          ${libSourceBadge(d.source)}
          ${hasOverride ? '<span class="badge badge-purple">you have an override</span>' : ''}
        </div>
        <div style="display:flex;gap:8px;align-items:center">
          <a class="btn btn-secondary btn-sm" href="${sharedRoot + x(d.slug) + tenantRef}" target="_blank" rel="noopener">Shared page ↗</a>
          <button class="btn btn-primary btn-sm" onclick="window._editLegalDoc('${x(key)}')">Edit</button>
        </div>
      </div>
      <div style="font-size:12px;color:var(--muted);margin-bottom:8px">${x(LIB_KIND_HINTS[key] || '')}</div>
      <div style="font-size:13px;color:var(--text);white-space:pre-wrap">${preview ? x(shown) : '<span style="color:var(--muted)">No text saved yet.</span>'}</div>
      ${d.ack_line ? '<div style="font-size:12px;color:var(--muted);margin-top:8px"><strong>Acknowledgment line:</strong> ' + x(d.ack_line) + '</div>' : ''}
    </div>`;
  }).join('');

  const scopeNote = isAdmin
    ? 'You are an owner/admin: editing below writes the <strong>account default</strong>, which every surface inherits immediately.'
    : 'You are a team member: editing below writes <strong>your own override</strong>, which your surfaces use instead of the account default.';

  return `<div style="font-size:12px;color:var(--muted);margin-bottom:14px">${scopeNote} Stored once, read at runtime by every page, form and email — no redeploy.</div>
    ${cards}`;
}

function bindLegalTab() {
  // Edit buttons are wired via window._editLegalDoc (onclick) — nothing to bind here.
}

window._editLegalDoc = function (docKey) {
  const doc = (LIB_LEGAL.documents || []).find(function (d) { return d.doc_key === docKey; }) || {};
  const override = (LIB_LEGAL.user_overrides || {})[docKey];
  const isAdmin = canEditAccountDefault();
  // Admins edit the account default; a team member edits their own override (falling back to the
  // account default as a helpful starting point, which the two-level rule then supersedes).
  const source = isAdmin ? doc : (override || doc);
  STATE.modal = {
    title: (isAdmin ? 'Edit account default — ' : 'Edit your override — ') + (doc.title || docKey),
    content: '<div class="empty"><div class="icon">⏳</div></div>',
    wide: true,
  };
  renderApp();
  setTimeout(function () {
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="legal-form">
      <div class="form-group">
        <label class="form-label">Text</label>
        <textarea class="input" name="body" id="legal-body" rows="10" style="width:100%;font-family:inherit" aria-label="Legal text">${x((source.body) || '')}</textarea>
      </div>
      <div class="form-group">
        <label class="form-label">Acknowledgment line (optional — the sentence shown on consent forms and the email footer)</label>
        <input class="input" name="ack_line" id="legal-ack" value="${x(source.ack_line || '')}" aria-label="Acknowledgment line" placeholder="I agree to the Privacy Policy and Terms of Service.">
      </div>
      <div style="font-size:12px;color:var(--muted);margin-bottom:12px">Saving ${isAdmin ? 'replaces the account default' : 'stores your personal override'} for this document. Every surface still pointing at it reflects the change at once.</div>
      <div style="display:flex;gap:8px;justify-content:flex-end">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">Save</button>
      </div>
    </form>`;
    document.getElementById('legal-form').addEventListener('submit', async function (e) {
      e.preventDefault();
      const payload = {
        doc_key: docKey,
        body: (document.getElementById('legal-body').value || '').trim(),
        ack_line: (document.getElementById('legal-ack').value || '').trim(),
        scope: isAdmin ? 'account' : 'user',
      };
      try {
        await api('/legal-library', { method: 'PUT', body: JSON.stringify(payload) });
        showToast('Saved — every surface reflects it now.', 'success');
        STATE.modal = null; renderApp();
      } catch (err) { showToast(err.message, 'error'); }
    });
  }, 0);
};

// ── PLAYBOOKS TAB ────────────────────────────────────────────────────────────────────
const PB_METRIC_LABELS = {
  recovered_revenue_cents: 'Recovered revenue',
  recovered_orders: 'Recovered orders',
  purchases: 'Purchases',
  bookings: 'Bookings',
  replies: 'Replies',
};

let LIB_PLAYBOOKS = { items: [] };

async function libraryPlaybooksBody() {
  let data = { items: [], ingest_url: null };
  try { data = await api('/playbooks'); } catch (e) {
    return '<div class="empty"><div class="icon">⚠️</div><div class="title">Could not load Playbooks</div><div class="desc">' + x(e.message || '') + '</div></div>';
  }
  const items = Array.isArray(data.items) ? data.items : [];
  LIB_PLAYBOOKS.items = items;

  const list = items.length === 0
    ? '<div class="empty"><div class="icon">🧩</div><div class="title">No playbooks yet</div><div class="desc">A playbook is a standing strategy this workspace runs — stored as a record, not code. The first time this screen loads it seeds three starters, switched off.</div></div>'
    : `<div class="table-wrap"><table class="table">
        <thead><tr><th>Playbook</th><th>Goal</th><th>30-day result</th><th>Version</th><th>On / off</th><th></th></tr></thead>
        <tbody>${items.map(function (p) {
          const goal = p.goal || {};
          const res = p.result || {};
          const metricLabel = PB_METRIC_LABELS[goal.metric] || goal.metric || 'result';
          let achieved = (res.achieved == null) ? 0 : res.achieved;
          if (goal.metric === 'recovered_revenue_cents') achieved = '$' + ((achieved || 0) / 100).toFixed(2);
          const pct = res.percent_of_target == null ? '' : (' · ' + res.percent_of_target + '% of target');
          return `<tr>
            <td><strong>${x(p.name || p.slug || 'Playbook')}</strong></td>
            <td>${x(metricLabel)} → ${goal.target == null ? '—' : goal.target}${goal.metric === 'recovered_revenue_cents' ? '¢' : ''}</td>
            <td>${achieved} / target${pct} · ${res.messages_sent == null ? 0 : res.messages_sent} sent</td>
            <td><span class="badge badge-blue">v${p.version || 1}</span></td>
            <td><span class="toggle ${p.enabled ? 'on' : ''}" data-pb-toggle="${x(p.id)}" role="switch" aria-checked="${p.enabled ? 'true' : 'false'}" aria-label="Toggle ${x(p.name || 'playbook')}" title="Switch ${p.enabled ? 'off' : 'on'}"></span></td>
            <td><button class="btn btn-secondary btn-sm" onclick="window._editPlaybook('${x(p.id)}')">Edit</button></td>
          </tr>`;
        }).join('')}</tbody>
      </table></div>`;

  return `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:14px;gap:12px;flex-wrap:wrap">
      <div style="font-size:12px;color:var(--muted);max-width:640px">A playbook is a versioned record this workspace runs. Editing writes a new version — no deploy. Off stops new enrolments; anyone already in a sequence still receives what was promised.</div>
      <button class="btn btn-primary btn-sm" onclick="window._newPlaybook()">+ New playbook</button>
    </div>
    ${list}`;
}

function bindPlaybooksTab() {
  document.querySelectorAll('[data-pb-toggle]').forEach(function (t) {
    t.addEventListener('click', async function () {
      const id = t.getAttribute('data-pb-toggle');
      const enable = !t.classList.contains('on');
      try {
        await api('/playbooks/' + id + '/enabled', { method: 'POST', body: JSON.stringify({ enabled: enable }) });
        showToast(enable ? 'Playbook switched on.' : 'Playbook switched off.', 'success');
        renderView();
      } catch (e) { showToast(e.message, 'error'); }
    });
  });
}

// ── PLAYBOOK EDITOR ──────────────────────────────────────────────────────────────────
let PB_EDITING = null; // the full playbook item being edited, or null for create

function pbStepsFromDoc(doc) {
  const steps = (doc && Array.isArray(doc.steps)) ? doc.steps : [];
  return steps.map(function (s) {
    if (s.kind === 'send') {
      return { kind: 'send', channel: (s.channel || 'email'), template: (s.template || '') };
    }
    return { kind: 'wait', minutes: (s.minutes == null ? 0 : s.minutes) };
  });
}

// The DOM is the source of truth for the steps list: read it, mutate, re-render.
function pbCollectSteps() {
  const host = document.getElementById('pb-steps');
  if (!host) return [];
  const steps = [];
  host.querySelectorAll('.pb-step').forEach(function (row) {
    const channelEl = row.querySelector('[data-f="channel"]');
    if (channelEl) {
      steps.push({
        kind: 'send',
        channel: channelEl.value || 'email',
        template: (row.querySelector('[data-f="template"]') || {}).value || '',
      });
    } else {
      const minutes = parseInt((row.querySelector('[data-f="minutes"]') || {}).value || '0', 10) || 0;
      steps.push({ kind: 'wait', minutes: minutes });
    }
  });
  return steps;
}

function pbRenderSteps(steps) {
  const host = document.getElementById('pb-steps');
  if (!host) return;
  if (!steps.length) {
    host.innerHTML = '<div style="font-size:12px;color:var(--muted)">No steps yet — add a wait or a send.</div>';
    return;
  }
  host.innerHTML = steps.map(function (s, i) {
    if (s.kind === 'wait') {
      return `<div class="pb-step" style="display:flex;gap:8px;align-items:center;margin-bottom:8px">
        <span class="badge badge-blue">Wait</span>
        <input class="input" type="number" min="0" max="43200" data-f="minutes" value="${x(s.minutes == null ? 0 : s.minutes)}" style="max-width:110px" aria-label="Wait minutes">
        <span style="font-size:12px;color:var(--muted)">minutes</span>
        <button type="button" class="btn btn-secondary btn-xs" onclick="window._pbRemoveStep(${i})">Remove</button>
      </div>`;
    }
    return `<div class="pb-step" style="display:flex;gap:8px;align-items:center;margin-bottom:8px;flex-wrap:wrap">
      <span class="badge badge-green">Send</span>
      <select class="input" data-f="channel" style="max-width:120px" aria-label="Channel">
        <option value="email"${s.channel === 'email' ? ' selected' : ''}>Email</option>
        <option value="sms"${s.channel === 'sms' ? ' selected' : ''}>SMS</option>
      </select>
      <input class="input" data-f="template" value="${x(s.template || '')}" placeholder="template key, e.g. playbook_recovery" style="max-width:230px" aria-label="Template">
      <button type="button" class="btn btn-secondary btn-xs" onclick="window._pbRemoveStep(${i})">Remove</button>
    </div>`;
  }).join('');
}

window._pbAddWait = function () { const s = pbCollectSteps(); s.push({ kind: 'wait', minutes: 60 }); pbRenderSteps(s); };
window._pbAddSend = function () { const s = pbCollectSteps(); s.push({ kind: 'send', channel: 'email', template: '' }); pbRenderSteps(s); };
window._pbRemoveStep = function (i) { const s = pbCollectSteps(); s.splice(i, 1); pbRenderSteps(s); };

window._newPlaybook = function () { openPlaybookModal(null); };
window._editPlaybook = function (id) { openPlaybookModal(id); };

function openPlaybookModal(id) {
  PB_EDITING = null;
  STATE.modal = { title: id ? 'Edit playbook' : 'New playbook', content: '<div class="empty"><div class="icon">⏳</div></div>', wide: true };
  renderApp();
  setTimeout(async function () {
    let doc = {};
    if (id) {
      const hit = (LIB_PLAYBOOKS.items || []).find(function (p) { return String(p.id) === String(id); });
      if (hit) { PB_EDITING = hit; doc = hit.doc || {}; }
      else {
        try { PB_EDITING = await api('/playbooks/' + id); doc = PB_EDITING.doc || {}; }
        catch (e) { showToast('Could not load the playbook: ' + (e.message || 'error'), 'error'); STATE.modal = null; renderApp(); return; }
      }
    }
    const body = document.getElementById('modal-body');
    if (!body) return;

    const goal = doc.goal || {};
    const audience = doc.audience || {};
    const cond = ((Array.isArray(audience.all) && audience.all[0]) || (Array.isArray(audience.any) && audience.any[0]) || {});
    const metric = goal.metric || 'recovered_revenue_cents';
    const metricOpts = Object.keys(PB_METRIC_LABELS).map(function (m) {
      return '<option value="' + m + '"' + (metric === m ? ' selected' : '') + '>' + x(PB_METRIC_LABELS[m]) + '</option>';
    }).join('');

    body.innerHTML = `<form id="pb-form">
      <div class="form-group">
        <label class="form-label">Name</label>
        <input class="input" id="pb-name" value="${x(doc.name || '')}" placeholder="Checkout recovery" aria-label="Name">
      </div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div class="form-group">
          <label class="form-label">Goal metric</label>
          <select class="input" id="pb-metric" aria-label="Goal metric">${metricOpts}</select>
        </div>
        <div class="form-group">
          <label class="form-label">Goal target</label>
          <input class="input" id="pb-target" type="number" min="0" step="any" value="${goal.target == null ? 1000 : goal.target}" aria-label="Goal target">
        </div>
      </div>
      <div class="form-group">
        <label class="form-label">Trigger event</label>
        <input class="input" id="pb-trigger" value="${x((doc.trigger && doc.trigger.event) || '')}" placeholder="checkout.abandoned" aria-label="Trigger event">
      </div>
      <div class="form-group">
        <label class="form-label">Audience rule</label>
        <div style="display:grid;grid-template-columns:1fr 1fr 1.4fr;gap:8px">
          <select class="input" id="pb-aud-field" aria-label="Audience field">
            ${['source', 'event', 'tag', 'email_domain', 'has_email', 'has_phone', 'name'].map(function (f) {
              return '<option value="' + f + '"' + ((cond.field === f) ? ' selected' : '') + '>' + f + '</option>';
            }).join('')}
          </select>
          <select class="input" id="pb-aud-op" aria-label="Audience operator">
            ${['eq', 'ne', 'contains', 'has', 'missing', 'gte', 'lte'].map(function (o) {
              return '<option value="' + o + '"' + ((cond.op === o) ? ' selected' : '') + '>' + o + '</option>';
            }).join('')}
          </select>
          <input class="input" id="pb-aud-value" value="${x(cond.value == null ? '' : cond.value)}" placeholder="value, e.g. poplinks or true" aria-label="Audience value">
        </div>
        <div style="font-size:11px;color:var(--muted);margin-top:4px">The audience is a rule, never a pasted list. Use <code>has_email</code> / <code>has_phone</code> (value <code>true</code>) to match people by what they gave you.</div>
      </div>
      <div class="form-group">
        <label class="form-label">Steps</label>
        <div id="pb-steps"></div>
        <div style="display:flex;gap:8px;margin-top:6px">
          <button type="button" class="btn btn-secondary btn-xs" onclick="window._pbAddWait()">+ Wait</button>
          <button type="button" class="btn btn-secondary btn-xs" onclick="window._pbAddSend()">+ Send</button>
        </div>
      </div>
      <div style="font-size:12px;color:var(--muted);margin-bottom:14px">Stop conditions are mandatory and always on: a playbook stops on <strong>purchase</strong>, <strong>opt-out</strong>, <strong>reply</strong> and <strong>manual exit</strong>.</div>
      <div style="display:flex;gap:8px;justify-content:flex-end">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id ? 'Save (new version)' : 'Create'}</button>
      </div>
    </form>`;

    // Seed the steps list with the document's steps (or a blank starter send).
    const initial = pbStepsFromDoc(doc);
    pbRenderSteps(initial.length ? initial : [{ kind: 'send', channel: 'email', template: '' }]);

    document.getElementById('pb-form').addEventListener('submit', async function (e) {
      e.preventDefault();
      const docOut = pbBuildDoc(doc);
      try {
        if (id) await api('/playbooks/' + id, { method: 'PUT', body: JSON.stringify({ doc: docOut, note: 'edited from the console Library' }) });
        else await api('/playbooks', { method: 'POST', body: JSON.stringify(docOut) });
        showToast(id ? 'Playbook saved (new version).' : 'Playbook created.', 'success');
        STATE.modal = null; renderApp();
      } catch (err) { showToast(err.message, 'error'); }
    });
  }, 0);
}

function pbBuildDoc(origDoc) {
  const name = (document.getElementById('pb-name').value || '').trim();
  const metric = document.getElementById('pb-metric').value;
  const target = parseFloat(document.getElementById('pb-target').value || '0');
  const trigger = (document.getElementById('pb-trigger').value || '').trim();
  const audField = document.getElementById('pb-aud-field').value;
  const audOp = document.getElementById('pb-aud-op').value;
  const audValue = (document.getElementById('pb-aud-value').value || '').trim();
  const steps = pbCollectSteps();
  // Preserve per-step extras (key/when/variant) from the original when the kind is unchanged.
  const origSteps = (origDoc && Array.isArray(origDoc.steps)) ? origDoc.steps : [];
  const finalSteps = steps.map(function (s, i) {
    const o = origSteps[i];
    if (o && o.kind === s.kind) {
      if (o.key) s.key = o.key;
      if (o.when) s.when = o.when;
      if (o.variant) s.variant = o.variant;
    } else {
      s.key = (s.kind === 'wait' ? 'w' : 's') + (i + 1);
    }
    return s;
  });
  return {
    schema_version: (origDoc && origDoc.schema_version) || 1,
    name: name,
    goal: { metric: metric, target: target },
    audience: { all: [{ field: audField, op: audOp, value: audValue }] },
    trigger: { event: trigger },
    steps: finalSteps,
    stop_conditions: ['purchase', 'opt_out', 'reply', 'manual'],
    variants: (origDoc && Array.isArray(origDoc.variants)) ? origDoc.variants : [],
    learnings: (origDoc && origDoc.learnings) ? origDoc.learnings : {},
  };
}

// ── MEDIA TAB (Cloudflare R2, kanban t_08f6049c) ────────────────────────────────────
let LIB_MEDIA = { items: [], r2_configured: true };

function mediaSize(n) {
  n = Number(n) || 0;
  if (n >= 1024 * 1024) return (n / (1024 * 1024)).toFixed(2) + ' MB';
  if (n >= 1024) return (n / 1024).toFixed(1) + ' KB';
  return n + ' B';
}

async function libraryMediaBody() {
  let data = { items: [], r2_configured: true };
  try { data = await api('/media'); } catch (e) {
    return '<div class="empty"><div class="icon">⚠️</div><div class="title">Could not load Media</div><div class="desc">' + x(e.message || '') + '</div></div>';
  }
  const items = Array.isArray(data.items) ? data.items : [];
  LIB_MEDIA.items = items;
  LIB_MEDIA.r2_configured = data.r2_configured !== false;
  const canEdit = canEditAccountDefault();

  const uploadRow = canEdit
    ? `<div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
        <input type="file" id="media-file" accept="image/png,image/jpeg,image/webp,image/gif,video/mp4,video/webm" style="display:none">
        <button class="btn btn-primary btn-sm" onclick="document.getElementById('media-file').click()">+ Upload media</button>
        <span style="font-size:12px;color:var(--muted)">PNG, JPEG, WebP or GIF (≤ 10 MB) · MP4/WebM (≤ 25 MB). Stored in Cloudflare R2 — never on this server.</span>
      </div>`
    : '<div style="font-size:12px;color:var(--muted)">Only the account owner or an admin can add or remove media.</div>';

  if (!LIB_MEDIA.r2_configured) {
    return `<div style="font-size:12px;color:var(--muted);margin-bottom:14px">${uploadRow}</div>
      <div class="empty"><div class="icon">☁️</div><div class="title">Cloud storage is not configured</div><div class="desc">This install has no R2 bucket wired, so uploads are refused. Nothing is stored locally.</div></div>`;
  }

  const grid = items.length === 0
    ? '<div class="empty"><div class="icon">🖼️</div><div class="title">No media yet</div><div class="desc">Upload an image or a short clip. Every asset lives in Cloudflare R2 and is referenced by your pages — never copied per item.</div></div>'
    : `<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:14px">${items.map(function (m) {
        const isVideo = m.kind === 'video';
        const preview = isVideo
          ? '<div style="width:100%;height:120px;background:#0f172a;border-radius:8px 8px 0 0;display:flex;align-items:center;justify-content:center;color:#64748b;font-size:26px">🎬</div>'
          : '<img src="' + x(m.url || '') + '" alt="' + x(m.filename || m.id) + '" loading="lazy" style="width:100%;height:120px;object-fit:cover;border-radius:8px 8px 0 0;background:#0f172a">';
        return `<div class="card" style="padding:0;overflow:hidden;display:flex;flex-direction:column">
          ${preview}
          <div style="padding:10px 12px 12px">
            <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;margin-bottom:6px">
              <span class="badge badge-${isVideo ? 'purple' : 'blue'}">${isVideo ? 'video' : 'image'}</span>
              <span style="font-size:11px;color:var(--muted)">${mediaSize(m.byte_size)}</span>
            </div>
            <div style="font-size:12px;font-weight:600;word-break:break-all;margin-bottom:4px" title="${x(m.filename || '')}">${x(m.filename || m.mime)}</div>
            <div style="font-size:10px;color:var(--muted);font-family:monospace;word-break:break-all;margin-bottom:8px" title="${x(m.r2_key)}">${x(m.r2_key)}</div>
            <div style="display:flex;gap:6px;flex-wrap:wrap">
              <a class="btn btn-secondary btn-xs" href="${x(m.url || '')}" target="_blank" rel="noopener">Open ↗</a>
              ${canEdit ? '<button class="btn btn-danger btn-xs" onclick="window._mediaDelete(\'' + x(m.id) + '\')">Delete</button>' : ''}
            </div>
          </div>
        </div>`;
      }).join('')}</div>`;

  return `<div style="font-size:12px;color:var(--muted);margin-bottom:14px">Account media, stored once in Cloudflare R2 (key <code>funnelswift/&lt;account&gt;/&lt;asset&gt;</code>) and referenced by items by id. Deleting removes the bucket object and the row — nothing is left on this server.</div>
    ${uploadRow}
    <div style="margin-top:14px">${grid}</div>`;
}

function bindMediaTab() {
  const input = document.getElementById('media-file');
  if (input) {
    input.addEventListener('change', function () { window._mediaUpload(); });
  }
}

window._mediaUpload = async function () {
  const f = document.getElementById('media-file');
  const file = f && f.files ? f.files[0] : null;
  if (!file) return;
  const isVideo = /^video\//.test(file.type);
  const cap = isVideo ? 25 * 1024 * 1024 : 10 * 1024 * 1024;
  if (file.size > cap) { showToast('That file is too large — ' + (isVideo ? '25 MB' : '10 MB') + ' maximum.', 'error'); f.value = ''; return; }
  // Multipart, so NOT through api(): that helper pins Content-Type: application/json.
  const fd = new FormData();
  fd.append('file', file, file.name || (isVideo ? 'clip' : 'image'));
  try {
    const r = await fetch(API_BASE + '/media', {
      method: 'POST',
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {},
      body: fd,
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    showToast('Media stored in Cloudflare R2.', 'success');
    f.value = '';
    renderView();
  } catch (e) { showToast(e.message || 'Upload failed', 'error'); f.value = ''; }
};

window._mediaDelete = async function (id) {
  if (!confirm('Delete this media? The Cloudflare R2 object and the record are both removed.')) return;
  try {
    await api('/media/' + id, { method: 'DELETE' });
    showToast('Media deleted (R2 object + record).', 'success');
    renderView();
  } catch (e) { showToast(e.message || 'Delete failed', 'error'); }
};
