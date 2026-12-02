"use strict";

async function renderEmailTemplates() {
  // Defence in depth for the nav gate above: a deep link / stale STATE.view must not reach an
  // operator-only screen either.
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div><div class="desc">Email Templates manage the platform's transactional mail and are available to the operator only.</div></div>`;
  let items = [];
  try { items = await api('/admin/email-templates'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.templates || [];

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Email Templates</h1>
      <button class="btn btn-primary btn-sm" id="add-email-btn">+ Add Template</button>
    </div>
    <div class="card" id="email-provider-card" style="margin-bottom:20px">
      <div class="card-header" style="padding:16px 16px 0;display:flex;align-items:center;gap:10px">
        <h2 style="font-size:16px;font-weight:700;margin:0">Email Provider (System Email)</h2>
        <span class="badge badge-yellow" id="ep-status-badge">loading…</span>
        <span class="badge" id="ep-atrest-badge" style="display:none"></span>
      </div>
      <div style="padding:16px">
        <div style="font-size:12px;color:#64748b;margin-bottom:12px">
          Provider + credentials are stored in this installation's database. Nothing is read from the server environment.
          Choose smtp, mailgun, sendgrid or sendiio and paste that provider's key — the dropdown is served by the API.
        </div>
        <div id="ep-last-send" style="font-size:12px;margin:-4px 0 12px"></div>
        <div id="ep-history" style="margin:0 0 16px"></div>
        <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:12px">
          <div class="form-group"><label class="form-label">Provider</label><select aria-label="Provider" class="input" id="ep-provider"></select></div>
          <div class="form-group"><label class="form-label">From name</label><input aria-label="From name" class="input" id="ep-from-name" placeholder="FunnelSwift"></div>
          <div class="form-group"><label class="form-label">From address</label><input aria-label="From address" class="input" id="ep-from-address" placeholder="you@yourdomain.com"></div>
          <div class="form-group"><label class="form-label">Domain (Mailgun)</label><input aria-label="Domain (Mailgun)" class="input" id="ep-domain" placeholder="mg.yourdomain.com"></div>
          <div class="form-group"><label class="form-label">API URL (optional)</label><input aria-label="API URL (optional)" class="input" id="ep-api-url" placeholder="https://api.mailgun.net/v3/…/messages"></div>
          <div class="form-group"><label class="form-label">API key</label><input aria-label="API key" class="input" id="ep-api-key" placeholder="paste the provider key"></div>
          <div class="form-group"><label class="form-label">SMTP host</label><input aria-label="SMTP host" class="input" id="ep-smtp-host" placeholder="smtp.yourdomain.com"></div>
          <div class="form-group"><label class="form-label">SMTP port</label><input aria-label="SMTP port" class="input" id="ep-smtp-port" placeholder="587"></div>
          <div class="form-group"><label class="form-label">SMTP username</label><input aria-label="SMTP username" class="input" id="ep-smtp-username"></div>
          <div class="form-group"><label class="form-label">SMTP password</label><input aria-label="SMTP password" class="input" type="password" id="ep-smtp-password"></div>
          <div class="form-group"><label class="form-label">SMTP encryption</label><select aria-label="SMTP encryption" class="input" id="ep-smtp-encryption"><option value="">STARTTLS (default)</option><option value="tls">TLS</option><option value="none">None — plain, no TLS (internal relay)</option></select></div>
        </div>
        <div style="margin-top:14px;display:flex;gap:8px">
          <button class="btn btn-primary btn-sm" id="ep-save">Save email provider</button>
          <button class="btn btn-secondary btn-sm" id="ep-test">Send test email</button>
        </div>
      </div>
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">✉️</div><div class="title">No templates yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Subject</th><th>Type</th><th>Updated</th><th>Actions</th></tr></thead>
      <tbody>${items.map(t=>`<tr>
        <td><strong>${x(t.name||t.template_name)}</strong></td>
        <td>${x(t.subject||'-')}</td>
        <td><span class="badge badge-blue">${x(t.template_type||'-')}</span>${t.is_default?' <span class="badge badge-green">default</span>':''}</td>
        <td>${formatDate(t.updated_at)}</td>
        <td><button class="btn btn-secondary btn-xs" onclick="window._editEmailTemplate('${t.id}')">Edit</button></td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindEmailTemplates() {
  document.getElementById('add-email-btn')?.addEventListener('click', () => openEmailTemplateModal());
  bindEmailProvider();
}
window._editEmailTemplate = function(id) { openEmailTemplateModal(id); };

// ── EMAIL PROVIDER (system email — DB-stored, provider is an admin choice) ──
async function bindEmailProvider() {
  const sel = document.getElementById('ep-provider');
  if (!sel) return;
  try {
    const d = await api('/admin/email-config');
    const cfg = d.config || {};
    (d.providers || []).forEach(p => { const o = document.createElement('option'); o.value = p.value; o.textContent = p.label; sel.appendChild(o); });
    sel.value = d.provider || cfg.provider || 'smtp';
    const set = (id, v) => { const el = document.getElementById(id); if (el) el.value = (v === undefined || v === null) ? '' : v; };
    set('ep-from-name', cfg.from_name); set('ep-from-address', cfg.from_address);
    set('ep-domain', cfg.domain); set('ep-api-url', cfg.api_url); set('ep-api-key', cfg.api_key);
    set('ep-smtp-host', cfg.smtp_host); set('ep-smtp-port', cfg.smtp_port);
    set('ep-smtp-username', cfg.smtp_username); set('ep-smtp-password', cfg.smtp_password);
    set('ep-smtp-encryption', cfg.smtp_encryption || '');
    const badge = document.getElementById('ep-status-badge');
    if (badge) {
      badge.textContent = d.configured ? ('configured · ' + (d.provider || '')) : 'not configured';
      badge.className = 'badge ' + (d.configured ? 'badge-green' : 'badge-yellow');
    }
    /* The at-rest posture of the SAVED credential (the rule CoreSwift's panel set, kanban
       t_d1fcda7e). "configured" says the send path has a key; this says whether the DATABASE holds
       it encrypted. A row that arrived from a restored dump, a manual write or a rotation tool
       reads "stored in the clear" until the app's next start seals it, so the panel states the
       measured fact instead of implying that "saved" means "encrypted". */
    const at = document.getElementById('ep-atrest-badge');
    if (at) {
      if (!d.credential_present) { at.style.display = 'none'; at.textContent = ''; }
      else {
        at.style.display = '';
        at.textContent = d.sealed ? '🔒 credential encrypted at rest' : '⚠ credential stored in the clear';
        at.className = 'badge ' + (d.sealed ? 'badge-green' : 'badge-red');
        at.title = d.sealed
          ? 'A copy of the database cannot yield the saved key.'
          : 'The saved key is readable in the database as it stands — restart the app (or save the key again) and it is encrypted at rest.';
      }
    }
    /* The LAST transactional send this installation attempted (the send funnel records it under
       admin_settings.email_last_send). "configured" only says the provider is set up; it says nothing
       about whether the credentials mail of the last real signup actually left. A REFUSAL is shown in
       red with the provider's own reason, so an operator sees that a customer got no password. */
    const ls = document.getElementById('ep-last-send');
    if (ls) {
      const last = d.last_send || null;
      if (!last || typeof last !== 'object') {
        ls.innerHTML = '<span style="color:#64748b">No transactional email attempted yet on this installation.</span>';
      } else {
        const when = last.at ? new Date(last.at).toLocaleString() : 'time not recorded';
        const withheld = /withheld/i.test(String(last.detail || ''));
        ls.innerHTML = (last.ok
          ? '<span style="color:#15803d">✅ Last email accepted by the provider</span>'
          : withheld
          ? '<span style="color:#b45309">⛔ Last email was NOT SENT — the recipient is a reserved/test address, so no customer mail was affected</span>'
          : '<span style="color:#b91c1c">❌ Last email was REFUSED — the customer received nothing</span>')
          + ' <span style="color:#64748b">· ' + x(when) + ' · &quot;' + x(last.subject || '') + '&quot; to ' + x(last.to || '') + '</span>'
          + (last.ok ? '' : '<div style="color:#b91c1c;margin-top:4px">' + x(String(last.detail || 'no reason recorded')) + '</div>');
      }
    }
    /* The HISTORY beside the one-slot "last email" line (GET /admin/email-log, migration 109):
       the slot is overwritten by every later message, so a credentials mail the provider refused at
       signup vanished from the panel as soon as any other mail succeeded. This is the list an
       operator reads to answer "did that customer ever get their password?". */
    const hist = document.getElementById('ep-history');
    if (hist) {
      try {
        const h = await api('/admin/email-log');
        const rows = (h && h.sends) || [];
        /* THE WINDOW, NOT JUST THE TAIL (2026-10-21). The table below lists the last sends, so a
           refusal older than that list has scrolled away — which is exactly the case an operator
           worries about ("did that customer ever get their password?"). The API counts the last
           7 days by outcome, and this line states the verdict in one sentence before the detail. */
        const sm = (h && h.summary) || null;
        const sumLine = !sm ? '' : '<div style="font-size:12px;margin-bottom:8px;padding:8px 10px;border-radius:6px;background:'
          + ((sm.refused > 0) ? '#fef2f2' : '#f0fdf4') + ';color:' + ((sm.refused > 0) ? '#b91c1c' : '#15803d') + '">'
          + ((sm.refused > 0)
              ? '\u274c ' + sm.refused + ' email' + (sm.refused === 1 ? ' was' : 's were') + ' REFUSED in the last '
                + sm.window_days + ' days \u2014 those customers received nothing.'
              : '\u2705 No email was refused in the last ' + sm.window_days + ' days.')
          + ' <span style="color:#475569">\u00b7 ' + sm.sent + ' sent \u00b7 ' + sm.withheld
          + ' not sent (reserved/test addresses)'
          + ((sm.opt_out > 0)
              ? ' \u00b7 ' + sm.opt_out + ' not sent (customer on the do-not-mail list \u2014 listed below)'
              : '')
          + '</span>'
          + (sm.last_refused ? '<div style="margin-top:4px">Last refusal: ' + x(sm.last_refused.to || '')
              + ' \u2014 ' + x(String(sm.last_refused.detail || '')) + '</div>' : '')
          + '</div>';
        if (!rows.length) {
          hist.innerHTML = sumLine + '<div style="color:#64748b;font-size:12px">No email attempts recorded yet.</div>';
        } else {
          const colour = st => st === 'sent' ? '#15803d' : st === 'withheld' ? '#b45309' : '#b91c1c';
          /* A withheld row is one of TWO different things and the word must say which: a reserved
             test address (a probe, nothing to act on) or a recipient who asked not to be mailed
             (the do-not-mail gate, which names itself in the reason). Telling the operator a
             customer's opt-out was "a reserved address" is how a real request gets missed. */
          const word = (st, detail) => st === 'sent' ? 'sent'
            : st === 'withheld' ? (/do-not-mail list/i.test(String(detail || ''))
                ? 'not sent (do-not-mail)' : 'not sent (reserved address)')
            : 'REFUSED';
          hist.innerHTML = sumLine + '<div style="font-weight:600;font-size:12px;margin-bottom:6px">Recent sends (last ' + rows.length + ' rows \u2014 reserved test addresses are not listed; a customer\u2019s opt-out is)</div>'
            + '<table style="width:100%;font-size:12px;border-collapse:collapse"><thead><tr style="text-align:left;color:#64748b">'
            + '<th style="padding:2px 6px">When</th><th style="padding:2px 6px">To</th><th style="padding:2px 6px">Subject</th>'
            + '<th style="padding:2px 6px">Result</th><th style="padding:2px 6px">Reason</th><th style="padding:2px 6px">Sign-in help</th></tr></thead><tbody>'
            + rows.map(r => '<tr style="border-top:1px solid #e2e8f0">'
              + '<td style="padding:2px 6px;color:#64748b">' + x(r.at ? new Date(r.at).toLocaleString() : '') + '</td>'
              + '<td style="padding:2px 6px">' + x(r.to || '') + '</td>'
              + '<td style="padding:2px 6px">' + x(r.subject || '') + '</td>'
              + '<td style="padding:2px 6px;color:' + colour(r.status) + '">' + x(word(r.status, r.detail)) + '</td>'
              + '<td style="padding:2px 6px;color:#b91c1c">' + x(r.detail || '') + '</td>'
              + '<td style="padding:2px 6px"><button type="button" data-reset="' + x(r.to || '') + '" style="font-size:11px;padding:2px 8px;border:1px solid #cbd5e1;border-radius:6px;background:#fff;cursor:pointer">Send reset</button></td></tr>').join('')
            + '</tbody></table>';
          /* THE ACTION BESIDE THE HISTORY (cron 2026-10-31). A refusal in the list above names a
             customer who received nothing; the panel used to leave the operator with no remedy but
             "tell them to click Forgot password" — which a customer receiving no mail from us cannot
             complete either. Each row now mints a fresh one-hour reset token for that address and
             sends the app's own password_reset template (POST /admin/email-log/send-reset). */
          hist.querySelectorAll('button[data-reset]').forEach(btn => {
            btn.addEventListener('click', async () => {
              const addr = btn.getAttribute('data-reset') || '';
              const label = btn.textContent;
              btn.disabled = true; btn.textContent = 'Sending\u2026';
              try {
                const res = await api('/admin/email-log/send-reset', { method: 'POST', body: JSON.stringify({ email: addr }) });
                btn.textContent = (res && res.sent) ? 'Sent \u2713' : 'Not sent';
                showToast((res && res.message) || 'The server sent no answer', (res && res.sent) ? 'success' : 'error', false);
              } catch (e) {
                btn.textContent = label;
                showToast('Could not send sign-in help: ' + e.message, 'error', false);
              }
              btn.disabled = false;
            });
          });
        }
      } catch (e) { hist.innerHTML = '<div style="color:#b91c1c;font-size:12px">Could not load the send history: ' + x(e.message) + '</div>'; }
    }
  } catch (e) {
    showToast('Could not load email provider: ' + e.message, 'error');
  }
  document.getElementById('ep-save')?.addEventListener('click', saveEmailProvider);
  document.getElementById('ep-test')?.addEventListener('click', testEmailProvider);
}

function emailProviderPayload() {
  const v = id => { const el = document.getElementById(id); return el ? el.value : ''; };
  return {
    provider: v('ep-provider'),
    from_name: v('ep-from-name'),
    from_address: v('ep-from-address'),
    domain: v('ep-domain'),
    api_url: v('ep-api-url'),
    api_key: v('ep-api-key'),
    smtp_host: v('ep-smtp-host'),
    smtp_port: parseInt(v('ep-smtp-port') || '0', 10) || 0,
    smtp_username: v('ep-smtp-username'),
    smtp_password: v('ep-smtp-password'),
    smtp_encryption: v('ep-smtp-encryption')
  };
}

async function saveEmailProvider() {
  try {
    await api('/admin/email-config', { method: 'POST', body: JSON.stringify(emailProviderPayload()) });
    showToast('Email provider saved', 'success');
    await bindEmailProvider();
  } catch (e) { showToast('Save failed: ' + e.message, 'error'); }
}

async function testEmailProvider() {
  showToast('Sending test email…', 'info');
  try {
    const r = await api('/admin/email-config/test', { method: 'POST', body: '{}' });
    if (r.success) showToast('Test email sent via ' + r.provider + ' to ' + r.to, 'success');
    else showToast(r.withheld ? 'Nothing was sent — the recipient is a reserved/test address' : 'Provider refused the message: ' + (r.detail || 'unknown error'), 'error');
    // Re-read the panel so the "Last email" line shows the attempt that was just made.
    await bindEmailProvider();
  } catch (e) { showToast('Test failed: ' + e.message, 'error'); }
}

function openEmailTemplateModal(id) {
  STATE.modal = { title: id ? 'Edit Email Template' : 'Add Email Template', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let t = {};
    if (id) { try { t = await rowForEdit(id, null, (i) => api('/admin/email-templates/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the email template'); } }
    /* The API's row field is `template_type` — this table has no `type` column and the create route
       REQUIRES `template_type` (kanban t_052b4c7a): the old form sent `type`, so every POST was a 422
       ("missing field `template_type`", nothing written) and the Type select could never leave its
       default. The type list is the one endpoint that advertises types AND their merge fields. */
    let types = [{ type: 'credentials', merge_fields: ['name', 'email', 'password', 'login_url', 'app_name'] },
                 { type: 'password_reset', merge_fields: ['name', 'token', 'app_name'] },
                 { type: 'welcome', merge_fields: ['name', 'email', 'login_url', 'app_name'] },
                 { type: 'purchase_confirmed', merge_fields: ['name', 'plan_name', 'login_url', 'app_name'] }];
    let rows = [];
    try { const ty = await api('/admin/email-templates/types'); if (Array.isArray(ty) && ty.length) types = ty; } catch(e) {}
    try { const rs = await api('/admin/email-templates'); rows = Array.isArray(rs) ? rs : ((rs && (rs.data || rs.templates)) || []); } catch(e) {}
    const names = types.map(v => v.type).filter(Boolean);
    const cur = t.template_type || names[0] || 'welcome';
    if (names.indexOf(cur) === -1) names.unshift(cur);
    /* The partial unique index allows ONE default per type and the sender only reads
       `template_type = $1 AND (aid = $2 OR is_default = true)`, so a new NON-default row for a type
       that has no default is a row nothing can ever send: a new template therefore starts as that
       type's default, and when the type already has one the box starts unchecked (ticking it
       replaces the incumbent — the API demotes it in the same transaction). */
    const hasDefault = rows.some(r => r.template_type === cur && r.is_default);
    const defOn = id ? !!t.is_default : !hasDefault;
    const body = document.getElementById('modal-body');
    if (!body) return;
    window._etMergeHint = function() {
      const sel = document.querySelector('#email-form [name=template_type]');
      const hit = types.filter(v => v.type === (sel && sel.value))[0];
      const el = document.getElementById('et-merge');
      if (el) el.textContent = 'Merge fields for this type: ' + ((((hit || {}).merge_fields) || []).join(', ') ||
        'none advertised — write placeholders as {{double_braces}}; a single brace is sent literally');
      /* Keep the toggle in step with the CHOSEN type on a new template: ticked when that type has no
         default yet, unticked when it has one (ticking it then replaces the incumbent). Without this
         an admin who switched the type would create a row the sender never reads. An EDIT never moves
         the admin's own choice. */
      if (!id) {
        const box = document.querySelector('#email-form [name=is_default]');
        if (box) box.checked = !rows.some(r => r.template_type === (sel && sel.value) && r.is_default);
      }
    };
    /* FS-10: the inline guide promises "Preview a template", and the recipient's own renderer is the
       only honest oracle — FunnelSwift's `render()` substitutes DOUBLE braces only, so this does the
       same and then NAMES any `{single}` or unknown placeholder that would reach the recipient
       literally (the defect the hint above warns about). */
    window._etPreview = function() {
      const form = document.getElementById('email-form');
      const pane = document.getElementById('et-preview');
      if (!form || !pane) return;
      const sel = form.querySelector('[name=template_type]');
      const hit = types.filter(v => v.type === (sel && sel.value))[0] || {};
      const samples = {
        name: 'Alex Rivera', email: 'alex@example.com', password: 'Temp-Pass-1234',
        login_url: 'https://app.funnelswift.net/login', app_url: 'https://app.funnelswift.net',
        app_name: 'FunnelSwift', brand_name: 'Your Brand', logo_url: '(your uploaded logo)',
        token: 'reset-token-a1b2c3', plan_name: 'Capture Pro', company: 'Acme Co'
      };
      const fields = (hit.merge_fields && hit.merge_fields.length) ? hit.merge_fields.slice() : Object.keys(samples);
      const sub = function(s) {
        let out = String(s || '');
        fields.forEach(function(k) { out = out.split('{{' + k + '}}').join(samples[k] != null ? samples[k] : ('[' + k + ']')); });
        return out;
      };
      const subj = sub(form.querySelector('[name=subject]').value);
      const txt = sub(form.querySelector('[name=body]').value);
      const html = sub(form.querySelector('[name=html_body]').value);
      const shown = html.trim() ? html.replace(/<script[\s\S]*?<\/script>/gi, '') : '';
      const left = ((txt + '\n' + html).match(/\{\{[a-zA-Z0-9_]+\}\}|\{[a-zA-Z0-9_]+\}/g) || []);
      pane.style.display = 'block';
      pane.innerHTML =
        '<div style="font-size:12px;color:var(--muted);margin-bottom:6px">What the recipient sees - sample values filled in for: ' + x(fields.join(', ')) + '</div>' +
        '<div style="font-weight:600;margin-bottom:8px">' + x(subj || '(no subject)') + '</div>' +
        (shown
          ? '<div style="border:1px solid var(--border);border-radius:6px;padding:10px;background:#fff">' + shown + '</div>'
          : '<pre style="white-space:pre-wrap;font-size:12px;margin:0">' + x(txt || '(no body)') + '</pre>') +
        (shown && txt.trim() ? '<details style="margin-top:8px"><summary style="font-size:12px;cursor:pointer">Plain-text version</summary><pre style="white-space:pre-wrap;font-size:12px">' + x(txt) + '</pre></details>' : '') +
        (left.length ? '<div style="margin-top:8px;font-size:12px;color:#b45309">&#9888; These placeholders would be sent LITERALLY: ' + x(Array.from(new Set(left)).join(', ')) + ' - use the double-brace form.</div>' : '');
    };
    body.innerHTML = `<form id="email-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(t.name||'')}" required></div>
      <div class="form-group"><label class="form-label">Subject</label><input aria-label="Subject" class="input" name="subject" value="${x(t.subject||'')}"></div>
      <div class="form-group"><label class="form-label">Type</label><select aria-label="Type" class="input" name="template_type" onchange="window._etMergeHint()">${names.map(n => `<option value="${x(n)}" ${n === cur ? 'selected' : ''}>${x(n)}</option>`).join('')}</select>
        <div id="et-merge" style="font-size:12px;color:var(--muted);margin-top:6px"></div></div>
      <div class="form-group"><label class="form-label">Body (plain text)</label><textarea aria-label="Body (plain text)" class="input" name="body" rows="6" style="font-family:monospace;font-size:12px;resize:vertical">${x(t.body||'')}</textarea></div>
      <div class="form-group"><label class="form-label">HTML body (optional — when non-empty this is what the recipient sees)</label><textarea aria-label="HTML body (optional — when non-empty this is what the recipient sees)" class="input" name="html_body" rows="6" style="font-family:monospace;font-size:12px;resize:vertical">${x(t.html_body||'')}</textarea></div>
      <div class="form-group" style="display:flex;align-items:center;gap:8px"><input type="checkbox" name="is_default" id="et-default" ${defOn ? 'checked' : ''}><label class="form-label" for="et-default" style="margin:0">Default for this type — one default per type, ticking it replaces the current one</label></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._etPreview()">Preview</button>
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'}</button>
      </div>
      <div id="et-preview" data-ops="email-template-preview" style="display:none;margin-top:12px;border:1px solid var(--border);border-radius:8px;padding:12px;background:var(--bg-secondary)"></div>
    </form>`;
    window._etMergeHint();
    document.getElementById('email-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      /* An explicit payload rather than serialising the whole form in one go: the API wants
         `template_type`, the two bodies are separate columns, and an unchecked box must send `false`
         instead of vanishing from the body (the route's `is_default` is Option<bool>). */
      const data = {
        template_type: fd.get('template_type'),
        name: fd.get('name'),
        subject: fd.get('subject'),
        body: fd.get('body'),
        html_body: fd.get('html_body'),
        is_default: e.target.querySelector('[name=is_default]').checked
      };
      try {
        if (id) await api('/admin/email-templates/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/admin/email-templates', { method: 'POST', body: JSON.stringify(data) });
        showToast('Saved!', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// kanban t_2a019b99 — jump from the Provider Keys screen to the real door for the rows whose
// credential is read elsewhere (the four email rows resolve from the Email Provider setting).
window._goEmailProvider = function() {
  STATE.view = 'emailTemplates';
  STATE.subView = null;
  renderApp();
};
async function renderEmailBranding() {
  let brand = {};
  // The workspace signature (kanban cron 2026-11-15): GET|PUT /private-email/signature/workspace is
  // the ONLY writer of the tenant default the send path prints under the logo. The mail client tells
  // a user "Set one in Email Branding" (src/private_email/signature.rs) and this screen never reached
  // the route — a backend route with no UI is a defect.
  let sig = { full_name: '', job_title: '', company: '', phone: '', line: '' };
  try {
    const s = await api('/private-email/signature/workspace');
    const got = (s && s.signature) || {};
    sig = { full_name: got.full_name || '', job_title: got.job_title || '', company: got.company || '',
            phone: got.phone || '', line: got.line || '' };
  } catch (e) { /* the signature is optional — a refusal must never blank the branding screen */ }
  try {
    const rows = await api('/settings');
    const list = Array.isArray(rows) ? rows : ((rows && rows.data) || []);
    const row = list.find(r => r && r.key === 'email_branding');
    if (row && row.value && typeof row.value === 'object') brand = row.value;
  } catch (e) { /* an unreadable settings list still renders an unbranded pane, never an error page */ }
  const name = x(brand.brand_name || '');
  const color = x(brand.brand_color || '#4f46e5');
  const logo = brand.logo_url || '';
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">🎨 Email Branding</h1>
    <div class="card" style="margin-bottom:20px">
      <div class="card-header">
        <span class="card-title">Your branding on transactional email</span>
        <span class="badge ${logo||brand.brand_name?'badge-green':'badge-yellow'}" id="brand-badge">${logo||brand.brand_name?'branded':'not branded'}</span>
      </div>
      <div style="padding:16px">
        <div style="font-size:12px;color:#64748b;margin-bottom:12px">
          This is what your customers see at the top of the signup, password-reset and purchase
          emails sent for your account. Leave it empty to send with the app's default identity.
        </div>
        <div style="display:grid;grid-template-columns:1fr 220px;gap:16px;align-items:start">
          <div>
            <div class="form-group"><label class="form-label">Brand display name</label>
              <input aria-label="Brand display name" class="input" id="brand-name" maxlength="60" value="${name}" placeholder="e.g. Acme Capital"></div>
            <div class="form-group"><label class="form-label">Brand colour</label>
              <div style="display:flex;gap:8px;align-items:center">
                <input aria-label="Brand colour" type="color" id="brand-color-picker" value="${color}" style="width:44px;height:34px;padding:2px;border:1px solid var(--border);border-radius:8px;background:#fff">
                <input class="input" id="brand-color" aria-label="Brand colour hex value" value="${color}" placeholder="#4f46e5">
              </div>
              <div style="font-size:11px;color:#94a3b8;margin-top:4px">A hex colour such as #4f46e5. It draws the rule under your logo.</div>
            </div>
            <div style="margin-top:14px">
              <button class="btn btn-primary btn-sm" id="brand-save">Save branding</button>
            </div>
          </div>
          <div>
            <div class="form-label">Logo</div>
            <div id="brand-logo-box" style="border:1px dashed var(--border);border-radius:10px;height:110px;display:flex;align-items:center;justify-content:center;background:#f8fafc;overflow:hidden">
              ${logo ? `<img id="brand-logo-img" src="${x(logo)}" alt="${name||'Your logo'}" style="max-width:100%;max-height:100%">` : `<span style="font-size:12px;color:#94a3b8">No logo yet</span>`}
            </div>
            <input type="file" id="brand-logo-file" accept="image/png,image/jpeg,image/webp,image/gif" style="display:none">
            <div style="margin-top:8px;display:flex;gap:8px;flex-wrap:wrap">
              <button class="btn btn-secondary btn-sm" id="brand-logo-pick">${logo?'Replace logo':'Upload logo'}</button>
              ${logo ? `<button class="btn btn-secondary btn-sm" id="brand-logo-remove">Remove</button>` : ''}
            </div>
            <div style="font-size:11px;color:#94a3b8;margin-top:6px">PNG, JPEG, WebP or GIF, up to 2 MB.</div>
          </div>
        </div>
      </div>
    </div>
    <div class="card" style="margin-bottom:20px">
      <div class="card-header">
        <span class="card-title">Company signature</span>
        <span class="badge ${(sig.full_name||sig.company)?'badge-green':'badge-yellow'}">${(sig.full_name||sig.company)?'set':'not set'}</span>
      </div>
      <div style="padding:16px">
        <div style="font-size:12px;color:#64748b;margin-bottom:12px">
          Five plain fields that print under your logo on every message this workspace sends. Each
          mailbox can use this default, write its own, or send without one.
        </div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
          <div class="form-group" style="margin:0"><label class="form-label">Full name</label>
            <input class="input" id="sig-full-name" maxlength="120" value="${x(sig.full_name)}" placeholder="e.g. Dana Reed"></div>
          <div class="form-group" style="margin:0"><label class="form-label">Job title</label>
            <input class="input" id="sig-job-title" maxlength="120" value="${x(sig.job_title)}" placeholder="e.g. Owner"></div>
          <div class="form-group" style="margin:0"><label class="form-label">Company</label>
            <input class="input" id="sig-company" maxlength="120" value="${x(sig.company)}" placeholder="e.g. Acme Capital"></div>
          <div class="form-group" style="margin:0"><label class="form-label">Phone</label>
            <input class="input" id="sig-phone" maxlength="120" value="${x(sig.phone)}" placeholder="e.g. +1 555 010 1234"></div>
          <div class="form-group" style="margin:0;grid-column:1 / -1"><label class="form-label">A line</label>
            <input class="input" id="sig-line" maxlength="160" value="${x(sig.line)}" placeholder="e.g. Miami - Mon-Fri"></div>
        </div>
        <div style="margin-top:14px;display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <button class="btn btn-primary btn-sm" id="brand-sig-save">Save signature</button>
        </div>
      </div>
    </div>
    <div class="card">
      <div class="card-header">
        <span class="card-title">How it looks in a mail</span>
        <span class="badge">live preview</span>
      </div>
      <div style="padding:16px">
        <div id="brand-preview" data-ops="email-brand-preview" style="border:1px solid var(--border);border-radius:10px;overflow:hidden;background:#fff;max-width:520px">
          <div style="padding:18px;text-align:center">
            <div id="bp-logo" style="display:none;margin-bottom:8px"><img id="bp-logo-img" alt="" style="max-height:56px;max-width:240px"></div>
            <div id="bp-name" style="font-weight:700;font-size:16px;color:#4f46e5"></div>
          </div>
          <div id="bp-rule" style="height:3px;background:#4f46e5"></div>
          <div style="padding:16px;color:#64748b;font-size:13px">Hello Alex,<br><br>Your account is ready. This is the header every transactional email for your account opens with.</div>
        </div>
        <div style="font-size:11px;color:#94a3b8;margin-top:8px">Shown with sample content. Leave the branding empty to send with the app's own identity.</div>
        <div style="margin-top:12px;display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <button type="button" class="btn btn-outline" id="brand-preview-send">Send me a preview email</button>
          <span style="font-size:11px;color:#94a3b8">Mails this sample, with your logo and colour, to your own address.</span>
        </div>
        <div style="margin-top:10px;display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <button type="button" class="btn btn-secondary" id="brand-exact">Show the exact email</button>
          <span style="font-size:11px;color:#94a3b8">Renders the real mail body here, straight from the server. Nothing is mailed.</span>
        </div>
        <div id="brand-exact-wrap" style="display:none;margin-top:10px">
          <div id="brand-exact-subject" style="font-size:12px;font-weight:600;color:#334155;margin-bottom:6px"></div>
          <iframe id="brand-exact-frame" title="The exact email your customers receive" style="width:100%;max-width:560px;height:420px;border:1px solid var(--border);border-radius:10px;background:#fff"></iframe>
        </div>
        <div id="brand-preview-msg" style="font-size:12px;margin-top:8px;color:#64748b"></div>
      </div>
    </div>
    ${doNotMailCardHtml()}
  </div>`;
}

/* Do not mail — its own screen (2026-11-23). The card below used to exist only inside Email
   Branding, while the admin guide promises a sidebar tab, and every sibling app gives the list its
   own entry: the person who owns the sending domain should not have to hunt through branding to see
   who asked to stop. One builder, both homes, so the two can never drift. */

function bindEmailBranding() {
  const picker = document.getElementById('brand-color-picker');
  const hex = document.getElementById('brand-color');
  if (picker && hex) {
    picker.addEventListener('input', () => { hex.value = picker.value; });
    hex.addEventListener('input', () => { if (/^#[0-9a-fA-F]{6}$/.test(hex.value.trim())) picker.value = hex.value.trim(); });
  }
  document.getElementById('brand-save')?.addEventListener('click', saveEmailBranding);
  document.getElementById('brand-sig-save')?.addEventListener('click', saveWorkspaceSignature);
  /* FS-10: the inline guide promises "Preview how a mail will look" — re-render the mock header on
     every edit (name, colour, logo) so the operator sees the real header before saving. */
  const bpName = document.getElementById('brand-name');
  if (bpName) bpName.addEventListener('input', window._brandPreview);
  if (picker) picker.addEventListener('input', window._brandPreview);
  if (hex) hex.addEventListener('input', window._brandPreview);
  window._brandPreview();
  /* A stored logo_url whose BYTES are gone still paints an <img>, so the pane showed a broken
     picture and a green "branded" badge while every mail was already going out without a logo
     (the send path drops a pointer with no bytes). Measured live 2026-11-28: the Swift Admin
     workspace's settings row pointed at /api/v1/branding/logo/<id>?v=… and the public route
     answered 404. Fail the pane to the truthful unbranded state instead of promising branding. */
  const logoImg = document.getElementById('brand-logo-img');
  if (logoImg) logoImg.addEventListener('error', () => {
    const box = document.getElementById('brand-logo-box');
    if (box) box.innerHTML = '<span style="font-size:12px;color:#94a3b8">No logo yet</span>';
    const nameField = document.getElementById('brand-name');
    const badge = document.getElementById('brand-badge');
    if (badge && !(nameField && nameField.value.trim())) {
      badge.className = 'badge badge-yellow';
      badge.textContent = 'not branded';
    }
    const pickBtn = document.getElementById('brand-logo-pick');
    if (pickBtn) pickBtn.textContent = 'Upload logo';
    /* The mock header reads its src from this very <img>, so it was painted with the dead logo
       too; now the element is gone, re-run it and the preview drops the logo with the pane. */
    try { if (window._brandPreview) window._brandPreview(); } catch (e) {}
  });
  const file = document.getElementById('brand-logo-file');
  document.getElementById('brand-logo-pick')?.addEventListener('click', () => { if (file) file.click(); });
  if (file) file.addEventListener('change', uploadBrandLogo);
  document.getElementById('brand-logo-remove')?.addEventListener('click', removeBrandLogo);
  document.getElementById('brand-preview-send')?.addEventListener('click', sendBrandPreview);
  document.getElementById('brand-exact')?.addEventListener('click', showExactEmail);
  document.getElementById('dnm-add')?.addEventListener('click', window._dnmAdd);
  document.getElementById('dnm-export')?.addEventListener('click', window._dnmExport);
  document.getElementById('dnm-hook-copy')?.addEventListener('click', window._dnmHookCopy);
  window._dnmLoad();
  window._dnmHook();
}

/* ── the operator's do-not-mail list (2026-11-21) ──────────────────────────────────────────────
   The public opt-out page records a refusal; without this screen the one person who owns the
   sending domain could not see who asked to stop, add an address that asked by phone or that keeps
   bouncing, allow one again, or keep the list as a file. All four doors are the app's own
   /settings/suppressions routes, scoped server-side to this workspace. */

async function sendBrandPreview() {
  /* The operator's own inbox proof: the backend mails a sample of THEIR branded mail to their own
     address (no recipient field, so it cannot be a relay) and answers {sent, detail}. A reserved
     test address is reported as NOT sent rather than a false success. */
  const btn = document.getElementById('brand-preview-send');
  const msg = document.getElementById('brand-preview-msg');
  if (btn) btn.disabled = true;
  if (msg) { msg.style.color = '#64748b'; msg.textContent = 'Sending…'; }
  try {
    const res = await fetch(API_BASE + '/settings/branding/preview', {
      method: 'POST',
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}
    });
    if (res.status === 401) { clearSession(); window.location.href = '/login'; return; }
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(body.message || (typeof body.error === 'string' ? body.error : '') || ('Error ' + res.status));
    if (msg) { msg.style.color = body.sent ? '#16a34a' : '#b45309'; msg.textContent = body.detail || (body.sent ? 'Preview sent.' : 'No preview was sent.'); }
  } catch (e) {
    if (msg) { msg.style.color = '#dc2626'; msg.textContent = 'Preview failed: ' + e.message; }
  } finally { if (btn) btn.disabled = false; }
}

async function saveEmailBranding() {
  const name = ((document.getElementById('brand-name') || {}).value || '').trim();
  const color = ((document.getElementById('brand-color') || {}).value || '').trim();
  try {
    await api('/settings', { method: 'PUT', body: JSON.stringify({ key: 'email_branding', value: { brand_name: name, brand_color: color } }) });
    showToast('Email branding saved', 'success');
    renderApp();
  } catch (e) { showToast('Save failed: ' + e.message, 'error'); }
}

// The workspace signature save (kanban cron 2026-11-15). PUT /private-email/signature/workspace is
// the ONLY writer of the tenant default the send path prints under the logo, so this is the one
// control the mail client's "Set one in Email Branding" promise depends on.
async function saveWorkspaceSignature() {
  const g = id => ((document.getElementById(id) || {}).value || '').trim();
  const btn = document.getElementById('brand-sig-save');
  if (btn) btn.disabled = true;
  try {
    const d = await api('/private-email/signature/workspace', { method: 'PUT', body: JSON.stringify({
      full_name: g('sig-full-name'), job_title: g('sig-job-title'), company: g('sig-company'),
      phone: g('sig-phone'), line: g('sig-line') }) });
    // showToast repaints the shell (reRender defaults to true here), which reloads this card from the
    // route — that repaint IS the confirmation. A message painted into a node the repaint replaces is
    // invisible, which is exactly what a live run measured before this comment existed.
    showToast((d && d.detail) || 'Signature saved', 'success');
  } catch (e) {
    showToast('Signature not saved: ' + (e.message || e), 'error');
  } finally { if (btn) btn.disabled = false; }
}

async function uploadBrandLogo() {
  const file = document.getElementById('brand-logo-file');
  const f = file && file.files && file.files[0];
  if (!f) return;
  if (f.size > 2 * 1024 * 1024) { showToast('That image is larger than 2 MB', 'error'); return; }
  const fd = new FormData();
  fd.append('logo', f, f.name);
  try {
    const res = await fetch(API_BASE + '/settings/branding/logo', {
      method: 'POST',
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {},
      body: fd
    });
    if (res.status === 401) { clearSession(); window.location.href = '/login'; return; }
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(body.message || (typeof body.error === 'string' ? body.error : '') || ('Error ' + res.status));
    showToast('Logo uploaded', 'success');
    renderApp();
  } catch (e) { showToast('Upload failed: ' + e.message, 'error'); }
}

async function removeBrandLogo() {
  try {
    await api('/settings/branding/logo', { method: 'DELETE' });
    showToast('Logo removed', 'success');
    renderApp();
  } catch (e) { showToast('Remove failed: ' + e.message, 'error'); }
}
