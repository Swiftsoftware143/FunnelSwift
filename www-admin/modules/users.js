"use strict";

// ── MY ACCOUNT ──
async function renderMyAccount() {
  const plan = USER.planObj || {};
  const av = USER.avatar_url || '';
  const initial = ((USER.name || USER.email || '?') + '?').charAt(0).toUpperCase();
  // YOUR WORKSPACE (2026-11-10). `tenants.name` had exactly ONE writer — the admin-gated
  // `PUT /api/v1/tenants/:id` — so the name signup derived from the person ("Dana's Workspace")
  // was permanent, and no screen in this console ever showed it. `PATCH /api/v1/workspace` is the
  // owner's own door; the public address under it is READ-ONLY because the slug is the workspace's
  // funnel link and a rename must never move it. A teammate sees the same name, not an editor.
  // `is_workspace_owner` is the SERVER's own answer (creator / appointed company_admin / platform
  // operator). A role guess is wrong here: signup writes role "user" for the person who created the
  // workspace, so checking roles would hide the control from the only person allowed to use it.
  const canRenameWs = isSuperAdmin() || USER.is_workspace_owner === true;
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:20px">My Account</h1>
    <div class="card">
      <div class="card-header"><span class="card-title">🖼️ Profile picture</span></div>
      <div style="display:flex;gap:16px;align-items:center;flex-wrap:wrap">
        <img id="fsac-av" alt="Your profile picture" style="width:72px;height:72px;border-radius:50%;object-fit:cover;background:var(--bg-secondary);display:${av?'':'none'}"${av?` src="${x(av)}"`:''}>
        <span id="fsac-avph" style="width:72px;height:72px;border-radius:50%;background:var(--primary);color:#fff;display:${av?'none':'flex'};align-items:center;justify-content:center;font-size:28px;font-weight:700">${x(initial)}</span>
        <div>
          <input type="file" id="fsac-file" aria-label="Choose a profile picture to upload" accept="image/png,image/jpeg,image/gif,image/webp" style="font-size:12px">
          <p style="font-size:11px;color:var(--muted);margin:4px 0 6px">PNG, JPEG, GIF or WebP, up to 2 MB.</p>
          <button class="btn btn-primary btn-sm" onclick="window._fsAvatarUpload()">Upload picture</button>
          <button class="btn btn-sm" id="fsac-avdel" style="${av?'':'display:none'};margin-left:6px" onclick="window._fsAvatarRemove()">Remove picture</button>
          <span id="fsac-avmsg" style="font-size:12px;margin-left:8px"></span>
        </div>
      </div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">✏️ Your details</span></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">Name</div><input aria-label="Name" class="input" id="fsac-name" maxlength="243" value="${x(USER.name||'')}" placeholder="Your name"></div>
        <div><div class="form-label">Username</div><input aria-label="Username" class="input" id="fsac-user" maxlength="255" value="${x(USER.username||'')}" placeholder="Optional"></div>
        <div><div class="form-label">Company</div><input aria-label="Company" class="input" id="fsac-co" maxlength="255" value="${x(USER.company||'')}" placeholder="Your company"></div>
      </div>
      <div style="margin-top:12px"><button class="btn btn-primary btn-sm" onclick="window._fsProfileSave()">Save</button><span id="fsac-pmsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">🏷️ Your workspace</span></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">Workspace name</div><input aria-label="Workspace name" class="input" id="fsac-ws" maxlength="255" value="${x(USER.tenant_name||'')}" placeholder="Your business name" ${canRenameWs?'':'disabled'}></div>
        <div><div class="form-label">Public address</div><input aria-label="Public address" class="input" id="fsac-wsslug" value="${x(USER.tenant_slug||'')}" disabled></div>
      </div>
      ${canRenameWs
        ? `<div style="margin-top:12px"><button class="btn btn-primary btn-sm" onclick="window._fsWorkspaceSave()">Save</button><span id="fsac-wsmsg" style="font-size:12px;margin-left:8px"></span></div>
           <p style="font-size:11px;color:var(--muted);margin:8px 0 0">The name this workspace is known by in the console and on the mail sent for it. Changing it never changes your public address, so no link moves.</p>`
        : `<p style="font-size:11px;color:var(--muted);margin:8px 0 0">The workspace owner can rename this.</p>`}
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">🔒 Change Password</span></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">New password</div><input aria-label="New password" class="input" type="password" id="fsac-np" autocomplete="new-password" placeholder="At least 8 characters"></div>
        <div><div class="form-label">Confirm new password</div><input aria-label="Confirm new password" class="input" type="password" id="fsac-np2" autocomplete="new-password"></div>
        <div><div class="form-label">Current password (verifies it is you)</div><input aria-label="Current password (verifies it is you)" class="input" type="password" id="fsac-cp" autocomplete="current-password"></div>
      </div>
      <div style="margin-top:12px"><button class="btn btn-primary btn-sm" onclick="window._fsPasswordSave()">Save</button><span id="fsac-pwmsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>
    <!-- SIGNED-IN DEVICES (2026-11-04). POST /api/v1/auth/logout-all has been mounted and reachable
         from the customer app since 2026-11-01, and this operator console had no way to press it: an
         operator who thinks their password leaked could change the password (which moves the same
         session line) but could not END a session sitting on a device they no longer hold. The route
         answers a FRESH token for the calling tab, so the press must adopt it or it would sign the
         operator out of the screen they are looking at. Hidden while impersonating a tenant: the
         route acts on the CALLER, and there it is the customer's account, so pressing it would kick
         that customer off every device they own. -->
    ${localStorage.getItem(IMP_ORIGINAL_KEY) ? '' : `
    <div class="card">
      <div class="card-header"><span class="card-title">📱 Signed-in devices</span></div>
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">Signed in somewhere you no longer
        control — an old phone, a shared laptop? This ends every other session on the account. This
        screen stays signed in.</p>
      <div><button class="btn btn-sm" id="fsac-so-btn" onclick="window._fsSignOutOthers()">Sign out every other device</button><span id="fsac-somsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>`}
    <div class="card">
      <div class="card-header"><span class="card-title">✉️ Sign-in email</span></div>
      <!-- (cron 2026-10-20) The address printed in the Profile card below was read-only: the
           email-change route pair existed but nothing in this console could reach it. This card only
           ASKS - the server writes one pending row and mails the NEW address, and the account
           address does not move until that link is opened (which is what makes a typo harmless).
           It must never claim the change happened. -->
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">
        Your sign-in address is <strong id="fsac-ec-cur">${x(USER.email||'')}</strong>. To move it, enter the new address
        and we will email a confirmation link to it. Your current address keeps working until you open
        that link, and the link expires in two hours.
      </p>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">New email address</div><input aria-label="New email address" class="input" id="fsac-ec" type="email" maxlength="254" autocomplete="email" placeholder="you@yourbusiness.com"></div>
      </div>
      <div style="margin-top:12px"><button class="btn btn-primary btn-sm" id="fsac-ec-btn" onclick="window._fsEmailChangeSend()">Send confirmation link</button><span id="fsac-ecmsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">👤 Profile</span></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">Email</div><div style="font-size:14px;font-weight:500">${x(USER.email)}</div></div>
        <div><div class="form-label">Role</div><div class="badge ${isSuperAdmin()?'badge-purple':'badge-blue'}">${x(roleLabel(USER.role))}</div></div>
        <!-- kanban (2026-10-13): the raw workspace-id and user-id rows are RETIRED from this
             panel. This card is customer-visible (My Account, both roles) and the two rows
             printed internal UUIDs in a place no guide explains — the other four apps surface no
             such identifier in the customer's own account panel, and support can read the ids in
             the Operator Console instead. The ids themselves are still used by the console's own
             logic (see MINE below). -->
      </div>
    </div>
    <div class="card">
      <div class="card-header">
        <span class="card-title">💳 My Plan</span>
        <span class="badge badge-green">Active</span>
      </div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">Plan Name</div><div style="font-size:15px;font-weight:600">${x(plan.name||'Free')}</div></div>
        <div><div class="form-label">Price</div><div style="font-size:15px;font-weight:600">${plan.price?formatCurrency(plan.price)+'/'+(plan.billing_cycle||'month'):'Free'}</div></div>
        <div><div class="form-label">Cards Limit</div><div>${fmtPlanLimit(plan.max_cards)}</div></div>
        <div><div class="form-label">Leads Limit</div><div>${fmtPlanLimit(plan.max_leads)}</div></div>
        <div><div class="form-label">Webhooks</div><div>${plan.has_webhooks?'✅':'❌'}</div></div>
        <!-- (cron 2026-10-20) The four entitlements BELOW are paid features the customer bought and
             could not see: the plans row carries max_forms, max_custom_domains, has_analytics and
             has_white_label, the gates enforce them, and this card listed only cards/leads/webhooks.
             GET /api/v1/auth/me already serves the whole plans row as current_plan
             (row_to_json(p.*)), so these are render-only - no route change. fmtPlanLimit maps
             NULL/-1 to "∞" and 0 to "None", the same reading the gates use. NOTE: this comment
             lives inside a JS template literal, so it must never contain a backtick — one closes
             the template and the whole console stops parsing (measured 2026-10-21). -->
        <div><div class="form-label">Forms</div><div>${fmtPlanLimit(plan.max_forms)}</div></div>
        <div><div class="form-label">Custom Domains</div><div>${fmtPlanLimit(plan.max_custom_domains)}</div></div>
        <div><div class="form-label">Team Members</div><div>${fmtPlanLimit(plan.max_team_members)}</div></div>
        <div><div class="form-label">QR codes</div><div>${fmtPlanLimit(plan.max_qr_codes)}</div></div>
        <!-- (2026-11-18) Action buttons are a LIVE per-card gate (features::enforce_action_button_limit
             refuses with "Action buttons are not included in your plan" and "Action buttons limit
             reached (n/m)"), and this card never showed the allowance it enforces. Read-only row:
             current_plan already carries the column (row_to_json(p.*)), so no route changed. -->
        <div><div class="form-label">Action buttons</div><div>${fmtPlanLimit(plan.max_action_buttons)}</div></div>
        <div><div class="form-label">Analytics</div><div>${plan.has_analytics?'✅':'❌'}</div></div>
        <div><div class="form-label">Remove our branding</div><div>${plan.has_white_label?'✅':'❌'}</div></div>
        <!-- (kanban t_726416be) "API Access" was RETIRED here with the api-key surface: POST
             /api/v1/api-keys answers 404, and the key left the plan feature registry, so a plan
             can no longer be shown as granting it. The plans.has_api COLUMN values on the three
             paid plans are left untouched as plan/billing data (a pricing call). -->
      </div>
      <div style="margin-top:16px">
        <button class="btn btn-primary btn-sm" onclick="window._navTo('plans')">Upgrade Plan</button>
      </div>
    </div>
    <!-- (kanban t_5a3c2d9c) The "API Key" card and its Generate button were RETIRED with the
         credential surface: its routes now answer 404. -->
    <!-- DOWNLOAD MY DATA (2026-11-19). GET /api/v1/account/export has answered the caller's own
         workspace as one JSON file since it was mounted, and THIS console had no control that
         reached it — a backend route with no UI is a defect. Sits outside the impersonation guard
         on purpose: an export is a READ of the workspace being acted for, which is what
         impersonation is for. Fetched directly rather than through api(), whose 401 arm would sign
         the console out over a transient answer and whose JSON parse is not a document. -->
    <div class="card">
      <div class="card-header"><span class="card-title">Download my data</span></div>
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">
        Get your own copy of everything this workspace holds — your account and plan, workspaces,
        funnels and their steps, leads, tags, campaigns, kinetic cards, team, support requests,
        webhooks and API key names — in one file you keep.</p>
      <p style="font-size:12px;color:#94a3b8;margin:0 0 10px">
        Nothing that could be replayed to sign in as somebody is included: no stored password
        hashes, no API-key secrets (each key's prefix and its dates are here), no provider
        credentials and no webhook signing secrets. The file itself says exactly what was left out.</p>
      <button class="btn btn-sm" id="fsdl-btn" onclick="window._fsDownloadMyData()">Download my data</button><span id="fsdl-msg" style="font-size:12px;margin-left:8px"></span>
    </div>
    <!-- CLOSE MY ACCOUNT (2026-11-16). POST /api/v1/auth/close-account has been mounted since
         2026-11-13 (it records closed_at, revokes every session and every API key, and mails the
         customer and the operator) and THIS console had no way to press it: the only door out of
         the app was asking support to delete the user row. A backend route with no UI is a defect.
         Hidden while impersonating: the route acts on the CALLER, so there it would close the
         customer's account, not the operator's own. The server re-checks the password AND the word
         CLOSE, so this screen cannot close anything on one careless click. -->
    ${localStorage.getItem(IMP_ORIGINAL_KEY) ? '' : `
    <div class="card">
      <div class="card-header"><span class="card-title">Closing your account</span></div>
      <p style="font-size:13px;color:#64748b;margin:0 0 10px">
        Closing stops new sign-ins and switches off every connected device and integration. Your
        workspace and its leads stay with us as a record, so nothing you collected is destroyed, and
        support can reopen the account if you change your mind. This cannot be undone from this
        screen, so type CLOSE to confirm.</p>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div><div class="form-label">Current password</div><input aria-label="Current password to close the account" class="input" type="password" id="fsac-cl-pw" autocomplete="current-password"></div>
        <div><div class="form-label">Type CLOSE to confirm</div><input aria-label="Type CLOSE to confirm" class="input" id="fsac-cl-word" placeholder="CLOSE" autocomplete="off"></div>
      </div>
      <div style="margin-top:12px"><button class="btn btn-sm" id="fsac-cl-btn" onclick="window._fsCloseAccount()">Close my account</button><span id="fsac-clmsg" style="font-size:12px;margin-left:8px"></span></div>
    </div>`}
  </div>`;
}
// (kanban t_5a3c2d9c) bindMyAccount used to bind the "Generate New API Key" button; the card and
// the mint route are gone. The My Account screen's own controls are bound through the console's
// existing window._* entry-point pattern (see the note above window._setState): an inline on*
// attribute is compiled in GLOBAL scope and can never see this module's bindings.
function bindMyAccount() {}

// The profile surface. The backend has carried all four calls since kanban t_ff948669
// (PUT /auth/profile for name+company, POST /auth/avatar for the multipart picture, PUT
// /auth/password for the credential) and the APP console exercises them, but THIS console had no
// screen for any of them: the picture route, the company field and the password box had no way in.
function fsMsg(id, text, ok) {
  const m = document.getElementById(id);
  if (!m) return;
  m.style.color = ok === true ? '#16a34a' : (ok === false ? '#dc2626' : 'var(--muted)');
  m.textContent = text || '';
}
window._fsAvatarUpload = async function () {
  const f = document.getElementById('fsac-file');
  const file = f && f.files ? f.files[0] : null;
  if (!file) { fsMsg('fsac-avmsg', 'Choose an image first', false); return; }
  if (file.size > 2 * 1024 * 1024) { fsMsg('fsac-avmsg', 'That image is too large \u2014 2 MB maximum', false); return; }
  fsMsg('fsac-avmsg', 'Uploading\u2026', null);
  // Multipart, so NOT through api(): that helper pins Content-Type: application/json, which would
  // destroy the multipart boundary the browser generates for a FormData body.
  const fd = new FormData();
  fd.append('file', file, file.name || 'picture');
  try {
    const r = await fetch(API_BASE + '/auth/avatar', {
      method: 'POST',
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {},
      body: fd
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    if (d.avatar_url) USER.avatar_url = d.avatar_url;
    const im = document.getElementById('fsac-av'), ph = document.getElementById('fsac-avph');
    const del = document.getElementById('fsac-avdel');
    if (im && USER.avatar_url) { im.src = USER.avatar_url; im.style.display = ''; }
    if (ph) ph.style.display = 'none';
    // The screen was painted when there was NO picture, so the Remove control came out hidden.
    // Without this the operator had to leave the tab and come back before it appeared (measured in
    // the browser: image visible, Remove still not offered right after an upload).
    if (del) del.style.display = '';
    if (f) f.value = '';
    // Repaint the sidebar chip in place too — a full renderApp() here would rebuild the screen and
    // throw away the confirmation this very message is.
    const chip = document.querySelector('.nav-user .avatar');
    if (chip && USER.avatar_url) {
      chip.textContent = '';
      chip.style.backgroundImage = "url('" + USER.avatar_url + "')";
      chip.style.backgroundSize = 'cover';
      chip.style.backgroundPosition = 'center';
    }
    fsMsg('fsac-avmsg', 'Picture updated', true);
  } catch (e) { fsMsg('fsac-avmsg', (e && e.message) || 'Upload failed', false); }
};
// The REMOVAL twin. The email-branding logo has had its own DELETE since it shipped, but the
// profile picture could only ever be REPLACED: an operator who wanted their initials back had no
// way to ask, because the upload upserts and no route deleted the row. An authenticated DELETE on
// the caller's OWN picture (no path id to spoof). The button is shown only while a picture exists.
window._fsAvatarRemove = async function () {
  if (!USER.avatar_url) { fsMsg('fsac-avmsg', 'There is no picture to remove', false); return; }
  if (!window.confirm('Remove your profile picture?')) return;
  fsMsg('fsac-avmsg', 'Removing\u2026', null);
  try {
    const r = await fetch(API_BASE + '/auth/avatar', {
      method: 'DELETE',
      headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    USER.avatar_url = '';
    showToast('Profile picture removed', 'success');
    renderApp();
  } catch (e) { fsMsg('fsac-avmsg', (e && e.message) || 'Remove failed', false); }
};
window._fsProfileSave = async function () {
  const nEl = document.getElementById('fsac-name'), cEl = document.getElementById('fsac-co'),
        uEl = document.getElementById('fsac-user');
  const n = nEl ? nEl.value : '', c = cEl ? cEl.value : '', un = uEl ? uEl.value : '';
  if (!n.trim()) { fsMsg('fsac-pmsg', 'Enter your name', false); return; }
  fsMsg('fsac-pmsg', 'Saving\u2026', null);
  try {
    // Username rides with the same PUT (the backend has accepted it, COALESCE'd so a blank CLEARS
    // it, since the fleet profile contract; /auth/me returns it). The console had no field for it.
    await api('/auth/profile', { method: 'PUT', body: JSON.stringify({ name: n.trim(), company: c.trim(), username: un.trim() }) });
    USER.name = n.trim(); USER.company = c.trim(); USER.username = un.trim();
    fsMsg('fsac-pmsg', 'Saved', true);
  } catch (e) { fsMsg('fsac-pmsg', (e && e.message) || 'Could not save', false); }
};
window._fsWorkspaceSave = async function () {
  const el = document.getElementById('fsac-ws');
  const name = el ? el.value.trim() : '';
  if (name.length < 2) { fsMsg('fsac-wsmsg', 'Enter a workspace name of at least 2 characters', false); return; }
  fsMsg('fsac-wsmsg', 'Saving\u2026', null);
  try {
    // PATCH /api/v1/workspace (2026-11-10): the owner's own rename door. The slug is untouched by
    // the server, so the public funnel address this workspace already published keeps working.
    const d = await api('/workspace', { method: 'PATCH', body: JSON.stringify({ name }) });
    if (d && d.name) { USER.tenant_name = d.name; }
    fsMsg('fsac-wsmsg', 'Saved', true);
  } catch (e) { fsMsg('fsac-wsmsg', (e && e.message) || 'Could not save', false); }
};
window._fsPasswordSave = async function () {
  const g = id => { const el = document.getElementById(id); return el ? el.value : ''; };
  const np = g('fsac-np'), np2 = g('fsac-np2'), cp = g('fsac-cp');
  if (np.length < 8) { fsMsg('fsac-pwmsg', 'The new password must be at least 8 characters', false); return; }
  if (np !== np2) { fsMsg('fsac-pwmsg', 'The two new passwords do not match', false); return; }
  if (!cp) { fsMsg('fsac-pwmsg', 'Enter your current password to confirm', false); return; }
  fsMsg('fsac-pwmsg', 'Saving\u2026', null);
  // A wrong CURRENT password is a FIELD-level answer (the API replies 401 "Current password is
  // incorrect"), NOT an expired session. Posting through api() would hit that helper's 401 arm,
  // which clears the token and bounces to /login, so a mistyped character logged the operator out
  // with nothing explained. This posts directly (kanban t_fsprofile20261009, the app-console twin).
  try {
    const r = await fetch(API_BASE + '/auth/password', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json', ...(TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}) },
      body: JSON.stringify({ current_password: cp, new_password: np })
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    // The route moves users.sessions_valid_from past the token this tab is holding and re-mints a
    // fresh one for the tab that pressed the button. Adopting it is what keeps the operator on the
    // screen in front of them; measured 2026-11-07 on the sibling ADASwift console — without this
    // the next request answered 401, the helper cleared the token and the operator landed on the
    // sign-in form seconds after setting their password. A 200 with no token means the old
    // credential is dead, so it is reported as a failure rather than a success the next click
    // would contradict.
    if (!d.token) throw new Error('The password was changed but no session was returned — sign in again.');
    TOKEN = d.token;
    try { localStorage.setItem('ws_fs_token', TOKEN); } catch (e) {}
    ['fsac-np', 'fsac-np2', 'fsac-cp'].forEach(id => { const el = document.getElementById(id); if (el) el.value = ''; });
    fsMsg('fsac-pwmsg', 'Password changed', true);
  } catch (e) { fsMsg('fsac-pwmsg', (e && e.message) || 'Could not change the password', false); }
};
/* Download my data (2026-11-19). GET /api/v1/account/export returns the caller's own workspace as
   one JSON document and carries its own "excluded" sentence naming what it leaves out; this console
   had no control that reached it, so a customer who wanted a copy had to open a support ticket.
   Fetched DIRECTLY, not through api(): that helper parses JSON (this response is a document to hand
   to the browser's download) and its 401 arm clears the token and bounces to /login, which a
   transient answer must not do. The file is written by the browser's own download, so the console
   never holds the whole document in memory. */
window._fsDownloadMyData = async function () {
  const btn = document.getElementById('fsdl-btn');
  if (btn) { btn.disabled = true; btn.textContent = 'Preparing…'; }
  fsMsg('fsdl-msg', 'Preparing your file…', null);
  try {
    const r = await fetch(API_BASE + '/account/export', {
      headers: Object.assign({ 'Accept': 'application/json' }, TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {})
    });
    if (!r.ok) {
      let said = '';
      try { const d = await r.json(); said = d && typeof d.message === 'string' ? d.message : ''; } catch (e) {}
      throw new Error(said || 'The file could not be prepared. Please try again.');
    }
    const blob = await r.blob();
    const stamp = new Date().toISOString().slice(0, 10);
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'funnelswift-export-' + stamp + '.json';
    document.body.appendChild(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 4000);
    fsMsg('fsdl-msg', 'Your file is downloading', true);
  } catch (e) {
    fsMsg('fsdl-msg', (e && e.message) || 'The file could not be prepared', false);
  } finally {
    if (btn) { btn.disabled = false; btn.textContent = 'Download my data'; }
  }
};
/* Close my account (2026-11-16). POST /auth/close-account has carried the whole flow since
   2026-11-13 — closed_at, the session line moved a second into the future, every API key revoked,
   and a mail to the customer and the operator — and no screen in this console could reach it.
   Posted DIRECTLY, not through api(): a wrong password is a FIELD answer (401 "Your password is
   incorrect"), while api()'s 401 arm clears the token and bounces to /login, which would read as
   "the account closed" to anyone watching. On success the credential really is dead (that is the
   point of the closure), so the tab drops its own token and returns to the sign-in screen. */
window._fsCloseAccount = async function () {
  if (localStorage.getItem(IMP_ORIGINAL_KEY)) { fsMsg('fsac-clmsg', 'Stop impersonating first', false); return; }
  const pw = (document.getElementById('fsac-cl-pw') || {}).value || '';
  const word = ((document.getElementById('fsac-cl-word') || {}).value || '').trim();
  if (!pw) { fsMsg('fsac-clmsg', 'Enter your current password', false); return; }
  if (word.toUpperCase() !== 'CLOSE') { fsMsg('fsac-clmsg', 'Type CLOSE to confirm', false); return; }
  const btn = document.getElementById('fsac-cl-btn');
  if (btn) { btn.disabled = true; btn.textContent = 'Closing…'; }
  fsMsg('fsac-clmsg', 'Closing your account…', null);
  try {
    const r = await fetch(API_BASE + '/auth/close-account', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...(TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}) },
      body: JSON.stringify({ password: pw, confirm: word })
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    fsMsg('fsac-clmsg', 'Your account is closed. You will be signed out now.', true);
    TOKEN = '';
    try { localStorage.removeItem('ws_fs_token'); } catch (e) {}
    setTimeout(() => { try { window._logout(); } catch (e) { location.reload(); } }, 1200);
  } catch (e) {
    if (btn) { btn.disabled = false; btn.textContent = 'Close my account'; }
    fsMsg('fsac-clmsg', (e && e.message) || 'Could not close the account', false);
  }
};
/* "Sign out every other device" (2026-11-04). POST /auth/logout-all bumps users.sessions_valid_from
   and answers a FRESH token for this tab, because the caller's own old token dies with the others —
   adopting it is what keeps the operator on the screen they are looking at. Posted directly, not
   through api(): that helper pins Content-Type: application/json for a GET-shaped body and, more to
   the point, its 401 arm clears the token and bounces to /login, which is the exact outcome this
   control is supposed to AVOID for the current tab. */
window._fsSignOutOthers = async function () {
  if (localStorage.getItem(IMP_ORIGINAL_KEY)) { fsMsg('fsac-somsg', 'Stop impersonating first', false); return; }
  if (!window.confirm('Sign out every other device signed into this account? This screen stays signed in.')) return;
  fsMsg('fsac-somsg', 'Signing out\u2026', null);
  try {
    const r = await fetch(API_BASE + '/auth/logout-all', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...(TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}) }
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    // No fresh session means the server did NOT move the session line: claiming success would be the
    // trap this whole card exists to avoid, so it is reported as a failure and the token is untouched.
    if (!d.token) throw new Error('The server did not return a new session, so nothing was changed.');
    TOKEN = d.token;
    localStorage.setItem('ws_fs_token', TOKEN);
    fsMsg('fsac-somsg', d.message || 'Every other device has been signed out. This one stays signed in.', true);
  } catch (e) { fsMsg('fsac-somsg', (e && e.message) || 'Could not sign the other devices out', false); }
};
/* Change of the operator's OWN sign-in address (cron 2026-10-20). The route pair shipped in the app
   console with no operator surface: the address in the Profile card was read-only. This only ASKS -
   POST /auth/email-change writes one pending row and mails the NEW address, and users.email does not
   move until that link is opened. The two server answers are shown verbatim: a reserved test address
   answers delivered:false ("no mail was sent, nothing has changed") and a clash arrives as a 400
   carrying its own sentence, so a mistyped or taken address never looks like a successful save. */
window._fsEmailChangeSend = async function () {
  const el = document.getElementById('fsac-ec');
  const v = ((el && el.value) || '').trim();
  if (!v) { fsMsg('fsac-ecmsg', 'Enter the new email address first', false); return; }
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(v)) { fsMsg('fsac-ecmsg', 'That does not look like an email address', false); return; }
  const btn = document.getElementById('fsac-ec-btn');
  if (btn) btn.disabled = true;
  fsMsg('fsac-ecmsg', 'Sending\u2026', null);
  try {
    const r = await fetch(API_BASE + '/auth/email-change', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...(TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}) },
      body: JSON.stringify({ new_email: v })
    });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) throw new Error(d.message || (typeof d.error === 'string' ? d.error : '') || ('Error ' + r.status));
    if (d && d.delivered === false) {
      fsMsg('fsac-ecmsg', d.message || 'That address cannot receive mail, so nothing was sent.', false);
    } else {
      if (el) el.value = '';
      fsMsg('fsac-ecmsg', 'Confirmation link sent to ' + v + '. Your sign-in address stays as it is until you open it.', true);
    }
  } catch (e) { fsMsg('fsac-ecmsg', (e && e.message) || 'Could not start the change', false); }
  if (btn) btn.disabled = false;
};
/* kanban t_9ef0b460: an inline on* attribute is compiled in GLOBAL scope and can never see this
   module's bindings. Eight of them named STATE/renderApp directly (census:
   /opt/swift/audits/t_9ef0b460/10-census-before.txt), so the Total Cards card that opens the
   All Cards list -- and that list's own Stats / UTM / Close controls -- threw
   "ReferenceError: STATE is not defined" and fired no request. This is the console's existing
   window._* entry-point pattern (see window._navTo right above) applied to the one panel that
   skipped it. It sets ONLY the keys the old expressions set: no behaviour change beyond the fix. */

// ── PORTFOLIO COMPANIES ──
// Your own companies, kept apart from customers (David, 2026-11-20). Every row carries TWO account
// references and they are NOT interchangeable: `tenant_id` is the account that OWNS the row (this
// one, shared by all of them) and `account_tenant_id` is the COMPANY'S OWN account. Open must use
// the second — opening the first re-enters the account the operator is already in, which looks
// like a button that does nothing. A company with no account (or no usable login in it) says
// "No account" instead of offering a dead control.
async function renderPortfolio() {
  let items = [];
  try { items = await api('/portfolio-companies'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.items || [];

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Portfolio Companies</h1>
      <button class="btn btn-primary btn-sm" id="add-portfolio-btn">+ Add Company</button>
    </div>
    <p style="font-size:12px;color:var(--muted);margin:-8px 0 16px">Your own businesses — not customers. <strong>Open</strong> enters that company's own account. These accounts are left out of the Accounts list unless you tick “Include portfolio companies” there.</p>
    ${items.length === 0 ? `<div class="empty"><div class="icon">🏢</div><div class="title">No companies yet</div><div class="desc">Add your first portfolio company</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Company</th><th>Account</th><th>Email</th><th>Description</th><th>Added</th><th>Actions</th></tr></thead>
      <tbody>${items.map(c=>`<tr data-portfolio-row="${x(String(c.id||''))}">
        <td><strong>${x(c.name)}</strong>${c.slug?`<div style="font-size:11px;color:var(--muted)">${x(c.slug)}</div>`:''}</td>
        <td>${c.has_account
          ? `<span class="badge badge-green" title="This company has its own account — Open enters it">${x(c.account_name||'own account')}</span>`
          : `<span class="badge badge-yellow" title="This company has no account here yet, so there is nothing to open">No account</span>`}</td>
        <td>${c.email?`<a href="mailto:${x(c.email)}" style="color:var(--primary)">${x(c.email)}</a>`:'-'}</td>
        <td>${c.description?x(c.description):'<span style="color:var(--muted)">-</span>'}</td>
        <td>${formatDate(c.created_at)}</td>
        <td>
          ${c.has_account
            ? `<button class="btn btn-primary btn-xs" data-ops="portfolio-open" onclick="window._impersonate('${x(String(c.account_tenant_id||''))}')">Open</button> `
            : `<button class="btn btn-ghost btn-xs" disabled title="This company has no account yet">No account</button> `}
          <button class="btn btn-secondary btn-xs" onclick="window._editPortfolio('${c.id}')">Edit</button>
          <button class="btn btn-danger btn-xs" onclick="window._deletePortfolio('${c.id}')">Delete</button>
        </td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindPortfolio() {
  document.getElementById('add-portfolio-btn')?.addEventListener('click', () => openPortfolioModal());
}
window._editPortfolio = function(id) { openPortfolioModal(id); };

window._impersonate = async function(tenantId) {
  try {
    // POST /api/v1/admin/impersonate (handlers::admin_handler::impersonate) — body {account_id:<tenant>}.
    // The served console used to call `GET /portfolio-companies/<id>/impersonate`, a route registered
    // NOWHERE (measured live 404), and a portfolio-company id is not a tenant. Impersonation targets a
    // TENANT, so the control lives on the Tenants list (renderTenants), not on Portfolio Companies.
    const res = await api('/admin/impersonate', { method: 'POST', body: JSON.stringify({ account_id: tenantId }) });
    const token = res.token || res.access_token;
    if (!token) { showToast('No impersonation token was returned', 'error'); return; }
    // Keep the operator's OWN session before it is replaced, so Stop puts them back exactly here.
    localStorage.setItem(IMP_ORIGINAL_KEY, TOKEN);
    TOKEN = token;
    localStorage.setItem('ws_fs_token', TOKEN);
    await loadUser();
    STATE.view = 'dashboard';
    showToast('Impersonating company...', 'info');
    renderApp();
    showImpBanner(USER && (USER.name || USER.company || USER.email));
  } catch(e) { showToast(e.message, 'error'); }
};

function openPortfolioModal(id) {
  // "Add Company" used to open an EMPTY dialog: this function set only a title, so the modal body
  // was blank and the create/edit path the API already supported was unreachable from the screen.
  // The form below posts the same four fields the row has real columns for (name, slug, email,
  // description) -- no Plan and no Status, because portfolio_companies has neither.
  STATE.modal = { title: id ? 'Edit Company' : 'Add Company', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    let co = {};
    if (id) {
      try { co = await api('/portfolio-companies/' + id); }
      catch (e) { showToast('Could not load the company: ' + e.message, 'error'); STATE.modal = null; renderApp(); return; }
    }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="portfolio-form">
      <div class="form-group"><label class="form-label">Company name</label>
        <input aria-label="Company name" class="input" name="name" value="${x(co.name||'')}" maxlength="120" required></div>
      <div class="form-row">
        <div class="form-group"><label class="form-label">Short name (in the URL)</label>
          <input aria-label="Short name (in the URL)" class="input" name="slug" value="${x(co.slug||'')}" pattern="[a-z0-9-]+" maxlength="60" required>
          <div style="font-size:11px;color:var(--muted)">lowercase letters, numbers and dashes only</div></div>
        <div class="form-group"><label class="form-label">Contact email</label>
          <input aria-label="Contact email" class="input" name="email" type="email" value="${x(co.email||'')}" placeholder="name@company.com"></div>
      </div>
      <div class="form-group"><label class="form-label">Description</label>
        <textarea aria-label="Description" class="input" name="description" rows="3" maxlength="500" placeholder="What this company does">${x(co.description||'')}</textarea></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        ${id?`<button type="button" class="btn btn-danger" onclick="window._deletePortfolio('${id}')">Delete</button>`:''}
        <button type="submit" class="btn btn-primary">${id?'Save changes':'Add company'}</button>
      </div>
    </form>`;
    document.getElementById('portfolio-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const data = Object.fromEntries(new FormData(e.target));
      // an empty box is "no value", not the literal empty string: the column is nullable
      ['email','description'].forEach(k => { if (!String(data[k]||'').trim()) data[k] = null; });
      data.name = String(data.name||'').trim();
      data.slug = String(data.slug||'').trim().toLowerCase().replace(/[^a-z0-9-]+/g,'-').replace(/^-+|-+$/g,'');
      if (!data.name || !data.slug) { showToast('A company needs a name and a short name', 'error'); return; }
      try {
        if (id) await api('/portfolio-companies/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/portfolio-companies', { method: 'POST', body: JSON.stringify(data) });
        showToast(id?'Company updated':'Company added', 'success');
        STATE.modal = null; STATE.modalData = null; renderApp();
      } catch (e) { showToast(e.message, 'error'); }
    });
  }, 100);
}
window._deletePortfolio = async function(id) {
  if (!confirm('Delete this company? Its record is removed; nothing else in your account changes.')) return;
  try {
    await api('/portfolio-companies/'+id, { method: 'DELETE' });
    showToast('Company deleted', 'success');
    STATE.modal = null; STATE.modalData = null; renderApp();
  } catch (e) { showToast(e.message, 'error'); }
};

// ── TEAM ──
// The customer's own people. `POST /api/v1/team/invite` (2026-10-31) is the door that lets a
// workspace grow without the platform operator, and `GET /api/v1/team/members` answers the people
// AND the seat allowance (`seats: {used, limit, best_limit}`) — both shipped with no screen, so the
// only caller of the list was the lead owner picker and nobody could add a colleague at all.
// Every role the API can hand back, spelled the way a person reads it. `owner` is not a stored
// value — `GET /team/members` names the workspace's creator with it — but it reaches this table all
// the same, and a role cell reading the raw word "owner" (or "team member", or "client admin") is a
// database value shown to a customer. Anything genuinely unknown is title-cased rather than dropped.
const TEAM_ROLE_LABEL = {
  owner: 'Owner',
  user: 'Member',
  member: 'Member',
  business_user: 'Business user',
  company_admin: 'Company admin',
  client_admin: 'Client admin',
  agency_admin: 'Agency admin',
  team_member: 'Team member',
  admin: 'Platform admin',
};
// The three roles a workspace administrator may hand out. Anything else on an existing row is shown
// as read-only, because a select that does not contain the value would paint "Member" over somebody
// who is not one and the next Save would quietly change their access.
const TEAM_ASSIGNABLE_ROLES = ['user', 'business_user', 'company_admin'];
function teamRoleLabel(r) {
  const k = String(r || '').toLowerCase();
  if (!k) return 'Member';
  if (TEAM_ROLE_LABEL[k]) return TEAM_ROLE_LABEL[k];
  return k.split(/[_\s]+/).filter(Boolean).map(function (w) {
    return w.charAt(0).toUpperCase() + w.slice(1);
  }).join(' ');
}
// The seat sentence says what is TRUE for this install. `best_limit` is the largest seat count any
// plan on this installation sells: when it is no bigger than what the workspace already has,
// "upgrade to add a teammate" is a dead end and must not be said (measured 2026-11-05 — every plan
// carried max_team_members = 1, so a customer on the top plan was told to upgrade to nothing).
function teamSeatSentence(seats, fallbackUsed, err) {
  if (err) return 'The seat allowance could not be read just now — reload this screen to try again.';
  const used = (seats && seats.used != null) ? seats.used : fallbackUsed;
  const limit = (seats && seats.limit != null) ? seats.limit : null;
  const best = (seats && seats.best_limit != null) ? seats.best_limit : null;
  const people = n => n + (n === 1 ? ' person' : ' people');
  if (limit == null) return people(used) + ' can sign in to this workspace. Your plan sets no seat limit.';
  if (used < limit) return people(used) + ' of ' + limit + ' seats in use — ' + (limit - used) + ' free.';
  let s = 'Every seat your plan includes is in use (' + used + ' of ' + limit + ').';
  if (best != null && best > limit) s += ' A bigger plan includes more seats — open Upgrade to move to one.';
  else s += ' No plan on this installation includes more seats than that, so send us a message and we will add them for you.';
  return s;
}
async function renderTeam() {
  let data = null, err = '';
  try { data = await api('/team/members'); } catch (e) { err = e.message || 'Could not read the team'; }
  const members = Array.isArray(data) ? data : ((data && data.members) || []);
  const seats = (data && data.seats) || null;
  const planName = (USER && USER.planObj && (USER.planObj.name || USER.planObj.plan_name)) || '';
  const rows = members.length
    ? members.map(m => {
        const id = x(m.id || '');
        const mine = !!(USER && USER.user_id && m.id && String(m.id) === String(USER.user_id));
        const bits = [];
        bits.push('<td><strong>' + x(m.name || m.email || 'Teammate') + '</strong>' + (m.is_owner ? ' <span style="background:var(--primary);color:#fff;font-size:10px;padding:1px 6px;border-radius:8px;margin-left:6px">Owner</span>' : '') + '</td>');
        bits.push('<td>' + x(m.email || '') + '</td>');
        bits.push('<td>' + x(teamRoleLabel(m.role)) + '</td>');
        if (m.is_owner) {
          bits.push('<td style="font-size:12px;color:var(--muted)">Owner — keeps owner access; not changed here</td>');
        } else if (mine) {
          bits.push('<td style="font-size:12px;color:var(--muted)">Your own login — change your password on Profile</td>');
        } else {
          const cur = String(m.role || 'user');
          const opt = (v, l) => '<option value="' + v + '"' + (cur === v ? ' selected' : '') + '>' + l + '</option>';
          if (TEAM_ASSIGNABLE_ROLES.indexOf(cur) === -1) {
            // A role this screen cannot hand out (a platform role on a customer row, or a value a
            // later release adds): name it truthfully and leave the seat alone, rather than showing
            // a select whose first option says "Member" about somebody who is not one.
            bits.push('<td style="font-size:12px">' + x(teamRoleLabel(cur))
              + ' <span style="color:var(--muted)">— set by the platform, not changed here</span></td>');
          } else {
            bits.push('<td><div style="display:flex;flex-wrap:wrap;gap:6px;align-items:center">'
              + '<select class="input" data-team-role="' + id + '" aria-label="Role for ' + x(m.email || '') + '" style="width:auto;padding:4px 8px;font-size:12px">'
              + opt('user', 'Member') + opt('business_user', 'Business user') + opt('company_admin', 'Company admin')
              + '</select>'
              + '<button class="btn btn-secondary btn-xs" type="button" data-team-role-save data-id="' + id + '">Save role</button>'
              + '<button class="btn btn-secondary btn-xs" type="button" data-team-reissue data-id="' + id + '" data-email="' + x(m.email || '') + '" title="Generate a fresh temporary password and email it to this teammate — their leads stay theirs">Send login details</button>'
              + '<button class="btn btn-secondary btn-xs" type="button" data-team-remove data-id="' + id + '" data-email="' + x(m.email || '') + '" title="Deactivate this login and free the seat; their leads stay in the workspace">Remove</button>'
              + '</div></td>');
          }
        }
        return '<tr>' + bits.join('') + '</tr>';
      }).join('')
    : `<tr><td colspan="4" class="empty">${err ? x(err) : 'Only you are in this workspace so far.'}</td></tr>`;
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Team</h1>
    <p style="color:var(--muted);font-size:13px;margin:0 0 14px">The people who can sign in to this workspace, and the seats your plan includes${planName ? ' — you are on ' + x(planName) : ''}.</p>
    <div class="card">
      <div class="card-header"><span class="card-title">👥 Seats</span></div>
      <p style="font-size:13px;margin:0;color:var(--text)">${x(teamSeatSentence(seats, members.length, err))}</p>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">People in this workspace</span></div>
      <p id="team-actions-msg" role="status" aria-live="polite" style="font-size:12px;margin:0 0 8px;color:var(--muted)"></p>
      <div class="table-wrap">
        <table class="table">
          <thead><tr><th>Name</th><th>Email</th><th>Role</th><th>Actions</th></tr></thead>
          <tbody>${rows}</tbody>
        </table>
      </div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">➕ Add a teammate</span></div>
      <p style="font-size:12px;color:var(--muted);margin:0 0 10px">They get their own sign-in. We email a temporary password, and they change it after signing in. Only the workspace owner or a company admin can add people.</p>
      <div style="display:grid;grid-template-columns:1fr 1fr 160px;gap:12px">
        <div><div class="form-label">Name</div><input aria-label="Name" class="input" id="team-name" maxlength="243" placeholder="Their name"></div>
        <div><div class="form-label">Email</div><input aria-label="Email" class="input" id="team-email" type="email" maxlength="254" placeholder="name@company.com"></div>
        <div><div class="form-label">Role</div>
          <select aria-label="Role" class="input" id="team-role">
            <option value="user">Member</option>
            <option value="business_user">Business user</option>
            <option value="company_admin">Company admin</option>
          </select>
        </div>
      </div>
      <div style="margin-top:12px">
        <button class="btn btn-primary btn-sm" id="team-invite-btn" type="button">Add teammate</button>
        <span id="team-msg" role="status" aria-live="polite" style="font-size:12px;margin-left:8px"></span>
      </div>
    </div>
  </div>`;
}
function bindTeam() {
  const btn = document.getElementById('team-invite-btn');
  if (!btn) return;
  const msg = () => document.getElementById('team-msg');
  const say = (text, bad) => {
    const el = msg();
    if (!el) return;
    el.textContent = text;
    el.style.color = bad ? '#b91c1c' : '#047857';
  };
  btn.onclick = async () => {
    const nameEl = document.getElementById('team-name');
    const emailEl = document.getElementById('team-email');
    const roleEl = document.getElementById('team-role');
    const name = (nameEl && nameEl.value || '').trim();
    const email = (emailEl && emailEl.value || '').trim();
    const role = (roleEl && roleEl.value) || 'user';
    if (!email) { say('Enter the address to send the invitation to.', true); return; }
    btn.disabled = true;
    say('Adding…', false);
    try {
      // Deliberately NOT the shared api() helper: it turns every 402 into the generic
      // "Upgrade required" toast, and the seat refusal's own sentence is the whole point here
      // (it names the allowance and, where true, that no plan sells more seats).
      const res = await fetch(API_BASE + '/team/invite', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer ' + TOKEN },
        body: JSON.stringify({ name: name, email: email, role: role }),
      });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) {
        say(body.message || (typeof body.error === 'string' ? body.error : '') || ('Could not add that teammate (' + res.status + ')'), true);
      } else if (body.withheld) {
        say('Added. Mail to that address is withheld here; the temporary password is ' + (body.handover_password || '(none)') + '.', false);
      } else if (body.credentials_emailed) {
        say('Added — we emailed a temporary password to ' + email + '.', false);
      } else {
        say('Added, but the email did not go out' + (body.detail ? ' (' + body.detail + ')' : '') + '. The temporary password is ' + (body.handover_password || '(none)') + '.', true);
      }
      if (res.ok) { if (emailEl) emailEl.value = ''; if (nameEl) nameEl.value = ''; setTimeout(renderApp, 1200); }
    } catch (e) {
      say('Could not add that teammate: ' + (e.message || 'the request failed'), true);
    }
    btn.disabled = false;
  };

  // ROW ACTIONS (2026-11-23). The API has carried three doors the screen never offered:
  // PATCH|DELETE /api/v1/team/members/:id (2026-11-10) and POST /api/v1/team/members/:id/reissue
  // (2026-11-16). Without them an owner could only ADD people: a promotion meant removing and
  // re-inviting (which throws away the leads the person owns), a colleague whose credentials mail
  // never arrived had to ask the platform operator, and a wrong invite could not be undone at all.
  // Every press is addressed BY ROW ID from the list, never by position, and the API's own sentence
  // is shown verbatim when it refuses — so an owner who presses their own row learns why.
  const rowMsg = () => document.getElementById('team-actions-msg');
  const sayRow = (text, bad) => {
    const el = rowMsg();
    if (!el) return;
    el.textContent = text;
    el.style.color = bad ? '#b91c1c' : '#047857';
  };
  const rawCall = async (path, method, body) => {
    const res = await fetch(API_BASE + path, {
      method: method,
      headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer ' + TOKEN },
      body: body ? JSON.stringify(body) : undefined,
    });
    const data = await res.json().catch(() => ({}));
    return { res: res, data: data };
  };
  document.querySelectorAll('[data-team-role-save]').forEach(b => {
    b.onclick = async () => {
      const id = b.getAttribute('data-id');
      const sel = document.querySelector('[data-team-role="' + id + '"]');
      const role = sel ? sel.value : '';
      b.disabled = true;
      try {
        const r = await rawCall('/team/members/' + id, 'PATCH', { role: role });
        if (!r.res.ok) sayRow(r.data.message || (typeof r.data.error === 'string' ? r.data.error : '') || ('Could not change that role (' + r.res.status + ')'), true);
        else if (r.data.unchanged) sayRow('That person already has that role.', false);
        else { sayRow('Role updated for ' + (r.data.email || 'that teammate') + (r.data.sessions_revoked ? ' \u2014 their open sessions are ended, so ask them to sign in again and they will have the new role.' : '.')); setTimeout(renderApp, 900); }
      } catch (e) {
        sayRow('Could not change that role: ' + (e.message || 'the request failed'), true);
      }
      b.disabled = false;
    };
  });
  document.querySelectorAll('[data-team-reissue]').forEach(b => {
    b.onclick = async () => {
      const id = b.getAttribute('data-id');
      const who = b.getAttribute('data-email') || 'that teammate';
      if (!confirm('Send fresh login details to ' + who + '? Their current password stops working immediately.')) return;
      b.disabled = true;
      sayRow('Sending…', false);
      try {
        const r = await rawCall('/team/members/' + id + '/reissue', 'POST', {});
        if (!r.res.ok) {
          sayRow(r.data.message || (typeof r.data.error === 'string' ? r.data.error : '') || ('Could not send login details (' + r.res.status + ')'), true);
        } else if (r.data.withheld) {
          sayRow('No email was sent: ' + (r.data.email || 'that address') + ' is a reserved test address. The temporary password is ' + (r.data.handover_password || '(none)') + '.', false);
        } else if (r.data.credentials_emailed) {
          sayRow('New login details emailed to ' + (r.data.email || 'that teammate') + '. Their old password no longer works.', false);
        } else {
          sayRow('The email did not go out' + (r.data.detail ? ' (' + r.data.detail + ')' : '') + '. The temporary password is ' + (r.data.handover_password || '(none)') + '.', true);
        }
      } catch (e) {
        sayRow('Could not send login details: ' + (e.message || 'the request failed'), true);
      }
      b.disabled = false;
    };
  });
  document.querySelectorAll('[data-team-remove]').forEach(b => {
    b.onclick = async () => {
      const id = b.getAttribute('data-id');
      const who = b.getAttribute('data-email') || 'this teammate';
      if (!confirm('Remove ' + who + ' from this workspace? Their login stops working immediately and the seat is freed. Their leads stay in the workspace.')) return;
      b.disabled = true;
      try {
        const r = await rawCall('/team/members/' + id, 'DELETE');
        if (!r.res.ok) sayRow(r.data.message || (typeof r.data.error === 'string' ? r.data.error : '') || ('Could not remove that teammate (' + r.res.status + ')'), true);
        else { sayRow('Removed ' + (r.data.email || who) + '. The seat is free again.'); setTimeout(renderApp, 900); }
      } catch (e) {
        sayRow('Could not remove that teammate: ' + (e.message || 'the request failed'), true);
      }
      b.disabled = false;
    };
  });
}

// ── LEADS ──
// ── LEAD PIPELINE ──
// The pipeline has lived in the database since the app shipped: `leads.stage` (VARCHAR(100),
// DEFAULT 'New'), the dashboard's `leads_by_stage`, and the conversion rate that counts
// stage='Closed Won'. Three writable routes have existed just as long — POST /leads/:id/stage,
// PUT /leads/:id/status and POST /leads/:id/tags — and NOTHING in either console ever called the
// stage or tag writer, so a lead could be created and then never advanced: the operator saw a
// tag column it could not fill and a pipeline its own guide told it to filter by. These are the
// missing callers. The vocabulary is the tenant's `lead_stages` setting (title-case, edited on the
// customer's Lead Stages screen) with the same default the backend seeds.
const DEFAULT_LEAD_STAGES = ['New', 'Contacted', 'Qualified', 'Proposal', 'Negotiation', 'Closed Won', 'Closed Lost'];
let LEAD_STAGES = DEFAULT_LEAD_STAGES.slice();
// The people in this workspace, for the lead owner picker (cron 2026-10-21). `null` means "not
// loaded yet", which is different from "loaded and there is nobody else here": the picker says so
// instead of showing an empty list that looks broken.
let LEAD_TEAM = null;
async function loadLeadTeam() {
  try {
    const r = await api('/team/members');
    const rows = Array.isArray(r) ? r : ((r && r.members) || []);
    LEAD_TEAM = Array.isArray(rows) ? rows : [];
  } catch (e) { LEAD_TEAM = []; }
  return LEAD_TEAM;
}
// One row's owner control. The current owner is written into the option list even when it is not
// in LEAD_TEAM (a person removed from the workspace still owns their leads), so the row shows the
// truth instead of silently reading "Unassigned".
function leadOwnerCell(l) {
  const cur = String(l.assigned_to || '');
  const people = (LEAD_TEAM || []).slice();
  if (cur && !people.some(p => String(p.id) === cur)) people.push({ id: cur, name: 'Former teammate' });
  const opts = [`<option value=""${cur === '' ? ' selected' : ''}>Unassigned</option>`].concat(
    people.map(p => `<option value="${x(p.id)}"${String(p.id) === cur ? ' selected' : ''}>${x(p.name || p.email || 'Teammate')}</option>`));
  const title = LEAD_TEAM === null ? 'Loading the people in this workspace…'
    : (people.length ? 'Give this lead to a teammate' : 'Nobody else is in this workspace yet — add a teammate first');
  return `<select class="input lead-owner-sel" data-lead="${x(l.id)}" data-current="${x(cur)}"
            style="padding:4px 6px;font-size:12px;min-width:130px" title="${x(title)}">${opts.join('')}</select>`;
}
async function loadLeadStages() {
  try {
    const st = await api('/settings');
    const rows = Array.isArray(st) ? st : (st.data || []);
    rows.forEach(s => {
      if (s.key === 'lead_stages' && Array.isArray(s.value) && s.value.length) LEAD_STAGES = s.value.map(String);
    });
  } catch (e) { /* keep the default vocabulary */ }
  return LEAD_STAGES;
}
// A row's own value is appended when it is not in the vocabulary, so a stage renamed after the
// lead was written still shows what the lead actually says instead of silently reading "New".
function leadStageOptions(current) {
  const list = LEAD_STAGES.slice();
  const cur = String(current || 'New');
  if (!list.includes(cur)) list.push(cur);
  return list.map(s => `<option value="${x(s)}"${s === cur ? ' selected' : ''}>${x(s)}</option>`).join('');
}
function leadStageCell(l) {
  const cur = String(l.stage || 'New');
  return `<select class="input lead-stage-sel" data-lead="${x(l.id)}" data-current="${x(cur)}"
            style="padding:4px 6px;font-size:12px;min-width:120px" title="Move this lead to another stage">${leadStageOptions(cur)}</select>`;
}

async function renderLeads() {
  // PAGED, SERVER-SEARCHED (2026-10-18). GET /leads has always answered {data,total,page,per_page}, but
  // this screen called it with no parameters and kept `data` only — so a workspace with more than 20
  // leads showed the newest 20 and nothing else, and the search box filtered just those 20. After a CSV
  // import that was the difference between "my file worked" and "where did my file go". The page and
  // the term now go to the server, and the footer says which slice is on screen.
  const per = 50;
  const page = Math.max(1, STATE.leadsPage || 1);
  const term = (STATE.leadsSearch || '').trim();
  // WHICH FUNNEL BROUGHT THIS LEAD (cron default, 2026-11-27). A lead captured on a funnel page
  // stores `custom_fields.funnel_id`, and `GET /leads?funnel_id=` has filtered on it since that
  // filter shipped — but this console sent neither, so every funnel-captured lead read "funnel" as
  // its Source and an operator with more than one page could not tell which page earned the lead.
  // The funnel list is already served (`GET /funnels`, the same call the Funnels screen makes), so
  // the names cost one request and no schema change.
  const funnelFilter = (STATE.leadsFunnel || '').trim();
  // LEAD BANK (t_c9efd489): the affiliate badge filter, the source filter and the interest (tag)
  // filter — all server-side like the funnel picker.
  const affFilter = (STATE.leadsAffiliate || '').trim();
  const srcFilter = (STATE.leadsSource || '').trim();
  const tagFilter = (STATE.leadsTag || '').trim();
  let funnels = [];
  try {
    const fr = await api('/funnels');
    funnels = Array.isArray(fr) ? fr : ((fr && (fr.data || fr.funnels)) || []);
  } catch (e) { funnels = []; }
  const funnelName = {};
  funnels.forEach(function (f) { if (f && f.id) funnelName[f.id] = f.name || 'Funnel'; });
  let payload = { data: [], total: 0 };
  try {
    payload = await api('/leads?per_page=' + per + '&page=' + page +
      (term ? '&search=' + encodeURIComponent(term) : '') +
      (funnelFilter ? '&funnel_id=' + encodeURIComponent(funnelFilter) : '') +
      (affFilter ? '&affiliate=' + (affFilter === 'yes' ? 'true' : 'false') : '') +
      (srcFilter ? '&source=' + encodeURIComponent(srcFilter) : '') +
      (tagFilter ? '&tag=' + encodeURIComponent(tagFilter) : ''));
  } catch (e) { payload = { data: [], total: 0 }; }
  let leads = Array.isArray(payload) ? payload : (payload.data || payload.leads || []);
  // LEAD BANK (t_c9efd489): the three live bank sizes, answered by the list endpoint.
  const summary = (payload && payload.summary) || {};
  // THE CRM OUTCOME IS ON THE ROW (2026-11-28). `coreswift::record_sync` has written
  // `leads.coreswift_sync_status` / `_detail` / `_synced_at` since migration 152 with the note "the
  // customer opens the lead, not the app log", and this console read none of them — so the dashboard
  // card's "See the leads" door landed on a table that could not say WHICH lead the CRM refused.
  // The column appears only when some row on this page actually carries an outcome, so a workspace
  // that never switched the sync on keeps the table it has always seen.
  const anySync = leads.some(l => !!(l && l.coreswift_sync_status));
  const crmCell = (l) => {
    const cs = String((l && l.coreswift_sync_status) || '');
    const why = String((l && l.coreswift_sync_detail) || '');
    if (cs === 'pushed') return `<span class="badge badge-green" title="Sent to CoreSwift${l.coreswift_synced_at ? ' on ' + x(formatDate(l.coreswift_synced_at)) : ''}">sent</span>`;
    if (cs === 'failed') return `<span class="badge badge-red" title="${x(why || 'CoreSwift refused this lead')}">not sent</span>`;
    if (cs === 'skipped') return `<span class="badge" title="${x(why || 'nothing to identify this lead')}">skipped</span>`;
    return '<span style="color:var(--muted);font-size:11px">—</span>';
  };
  const total = Array.isArray(payload) ? leads.length : (payload.total || leads.length);
  const from = total === 0 ? 0 : (page - 1) * per + 1;
  const to = Math.min(page * per, total);
  await loadLeadStages();
  await loadLeadTeam();

  return `<div>
    <div style="display:flex;gap:12px;margin-bottom:16px;flex-wrap:wrap">
      <div class="stat-card"><div class="stat-value">${x(summary.total_leads ?? total)}</div><div class="stat-label">Leads</div></div>
      <div class="stat-card"><div class="stat-value">${x(summary.total_affiliates ?? 0)}</div><div class="stat-label">Affiliates</div></div>
      <div class="stat-card"><div class="stat-value">${x(summary.overlap ?? 0)}</div><div class="stat-label">Affiliate leads (overlap)</div></div>
    </div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Leads</h1>
      <div class="btn-group">
        <div class="search-bar"><span class="search-icon">🔍</span><input class="input" id="lead-search" aria-label="Search all leads" placeholder="Search all leads..." style="width:200px" value="${x(term)}"></div>
        <input type="file" id="import-leads-file" accept=".csv,text/csv" style="display:none">
        <button class="btn btn-secondary btn-sm" id="import-leads-btn">📤 Import CSV</button>
        <button class="btn btn-secondary btn-sm" id="export-leads-btn">📥 Export CSV</button>
        <select class="input" id="lead-aff-filter" aria-label="Filter leads by affiliate status" title="Show only affiliates, or only non-affiliates" style="width:170px"><option value="">All leads</option><option value="yes"${affFilter === 'yes' ? ' selected' : ''}>🤝 Affiliates only</option><option value="no"${affFilter === 'no' ? ' selected' : ''}>Non-affiliates</option></select>
        <input class="input" id="lead-source-filter" aria-label="Filter leads by source" placeholder="Source…" title="Show only leads from one source" style="width:140px" value="${x(srcFilter)}">
        <input class="input" id="lead-tag-filter" aria-label="Filter leads by interest" placeholder="Interest (tag)…" title="Show only leads interested in one tag" style="width:150px" value="${x(tagFilter)}">
        ${funnels.length ? `<select class="input" id="lead-funnel-filter" aria-label="Filter leads by funnel" title="Show only the leads one funnel captured" style="width:190px"><option value="">All funnels</option>${funnels.map(function (f) { return `<option value="${x(f.id)}"${funnelFilter === f.id ? ' selected' : ''}>${x(f.name || 'Funnel')}</option>`; }).join('')}</select>` : ''}
        <button class="btn btn-primary btn-sm" id="add-lead-btn">+ Add Lead</button>
      </div>
    </div>
    <div class="card">
      <div class="table-wrap"><table class="table">
        <thead><tr><th>Name</th><th>Email</th><th>Source</th><th>Affiliate</th><th>Stage</th><th>Owner</th><th>Tags</th>${anySync ? '<th title="Whether this lead reached CoreSwift CRM">CRM</th>' : ''}<th>Created</th><th>Actions</th></tr></thead>
        <tbody id="leads-tbody">${leads.map(l=>`<tr>
          <td><strong>${x(l.name||l.full_name||'-')}</strong></td>
          <td>${x(l.email||'-')}</td>
          <td>${(() => { const fid = l.custom_fields && l.custom_fields.funnel_id; const nm = fid && funnelName[fid]; return nm ? `<span class="badge badge-blue" title="Captured on this funnel's public page">🧲 ${x(nm)}</span>` : `<span class="badge badge-blue">${x(l.source||'direct')}</span>`; })()}</td>
          <td>${l.is_affiliate ? '<span class="badge badge-purple" title="This lead is an approved affiliate">🤝 Affiliate</span>' : '<span style="color:var(--muted);font-size:11px">—</span>'}</td>
          <td>${leadStageCell(l)}</td>
          <td>${leadOwnerCell(l)}</td>
          <td>${(l.tags||[]).map(t=>`<span class="badge badge-green">${x(t.name||t)}</span>`).join(' ')}</td>
          ${anySync ? `<td>${crmCell(l)}</td>` : ''}
          <td>${formatDate(l.created_at)}</td>
          <td><button class="btn btn-secondary btn-xs" onclick="window._editLead('${l.id}')">Edit</button></td>
        </tr>`).join('') || `<tr><td colspan="${anySync ? 10 : 9}" style="text-align:center;color:var(--muted)">${term || affFilter || srcFilter || tagFilter || funnelFilter ? 'No lead matches those filters.' : 'No leads yet — add one, or import a CSV.'}</td></tr>`}</tbody>
      </table></div>
      <div style="display:flex;justify-content:space-between;align-items:center;padding:12px 4px">
        <span style="font-size:13px;color:var(--muted)">Showing ${from}–${to} of ${total}${term ? ' matching "' + x(term) + '"' : ''}${funnelFilter ? ' in “' + x(funnelName[funnelFilter] || 'this funnel') + '” — the picker above clears it' : ''}</span>
        <div class="btn-group">
          <button class="btn btn-secondary btn-sm" id="leads-prev" ${page <= 1 ? 'disabled' : ''}>← Previous</button>
          <button class="btn btn-secondary btn-sm" id="leads-next" ${to >= total ? 'disabled' : ''}>Next →</button>
        </div>
      </div>
    </div>
  </div>`;
}
function bindLeads() {
  // The stage writer. One listener on the container, so a re-render never leaves a
  // dead control behind; a refusal restores the select to the value the row still has.
  document.querySelectorAll('.lead-stage-sel').forEach(sel => sel.addEventListener('change', async () => {
    const id = sel.getAttribute('data-lead');
    const prev = sel.getAttribute('data-current') || '';
    const stage = sel.value;
    if (!id || stage === prev) return;
    sel.disabled = true;
    try {
      await api('/leads/' + id + '/stage', { method: 'POST', body: JSON.stringify({ stage }) });
      sel.setAttribute('data-current', stage);
      showToast('Moved to ' + stage, 'success');
    } catch (e) {
      sel.value = prev;
      showToast((e && e.message) || 'Could not change the stage', 'error');
    } finally { sel.disabled = false; }
  }));
  document.getElementById('add-lead-btn')?.addEventListener('click', () => openLeadModal());
  // The OWNER writer (cron 2026-10-21). `POST /leads/:id/assign` has been in the router since the
  // leads table did and nothing in this console ever called it, so a lead could not be given to a
  // teammate from the UI at all. Same shape as the stage picker beside it: one listener, the refusal
  // restores the previous value, and a blank option means "put it back in the shared pool".
  document.querySelectorAll('.lead-owner-sel').forEach(sel => sel.addEventListener('change', async () => {
    const id = sel.getAttribute('data-lead');
    const prev = sel.getAttribute('data-current') || '';
    const owner = sel.value || '';
    if (!id || owner === prev) return;
    sel.disabled = true;
    try {
      await api('/leads/' + id + '/assign', { method: 'POST', body: JSON.stringify({ assigned_to: owner || null }) });
      sel.setAttribute('data-current', owner);
      const who = owner ? (sel.options[sel.selectedIndex] || {}).text : '';
      showToast(owner ? ('Lead assigned to ' + who) : 'Lead put back in the shared pool', 'success');
    } catch (e) {
      sel.value = prev;
      showToast((e && e.message) || 'Could not change the owner', 'error');
    } finally { sel.disabled = false; }
  }));
  // The server has had GET /leads/export since it shipped, but nothing in this console ever
  // called it — so an operator with a few hundred leads had no way to get them out, and the
  // route answered JSON even when `format=csv` was asked for. This button is the missing caller:
  // it asks for the CSV form and saves the response as a file, and it shows the PLAN REFUSAL when
  // the workspace's tier has no import/export rather than a silent no-op.
  // CSV IMPORT — the other half of the plan's `import_export` entitlement. The server has had
  // GET /leads/export for months; nothing accepted a FILE until now, so a customer who bought the
  // plan for "import/export" could only get data out. The file is read here and posted as text, so
  // the browser does the file handling and the server keeps one validation path (the same
  // name/email/storable checks the Add-lead form goes through), one plan gate, and ONE transaction:
  // either the whole file lands or none of it does.
  document.getElementById('import-leads-btn')?.addEventListener('click', () => {
    document.getElementById('import-leads-file')?.click();
  });
  document.getElementById('import-leads-file')?.addEventListener('change', async function () {
    const file = this.files && this.files[0];
    if (!file) return;
    const btn = document.getElementById('import-leads-btn');
    const label = btn ? btn.textContent : '';
    if (btn) { btn.disabled = true; btn.textContent = 'Importing…'; }
    try {
      const text = await file.text();
      const headers = { 'Content-Type': 'application/json' };
      if (TOKEN) headers['Authorization'] = 'Bearer ' + TOKEN;
      const r = await fetch(API_BASE + '/leads/import', {
        method: 'POST', headers: headers, body: JSON.stringify({ csv: text })
      });
      const d = await r.json().catch(() => ({}));
      if (!r.ok) {
        showToast((d && (d.message || (typeof d.error === 'string' ? d.error : ''))) || ('Import failed (' + r.status + ')'), 'error');
        return;
      }
      const first = (d.errors && d.errors[0]);
      showToast((d.message || 'Leads imported') +
        (first ? ' — line ' + first.line + ': ' + first.reason : ''), 'success');
      STATE.modal = null;
      STATE.leadsPage = 1;
      STATE.leadsSearch = '';
      renderApp();
    } catch (e) {
      showToast('Import failed: ' + ((e && e.message) || 'request failed'), 'error');
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = label || '📤 Import CSV'; }
      this.value = '';
    }
  });
  document.getElementById('export-leads-btn')?.addEventListener('click', async () => {
    const btn = document.getElementById('export-leads-btn');
    if (btn) { btn.disabled = true; btn.textContent = 'Exporting…'; }
    try {
      const term = (document.getElementById('lead-search')?.value || '').trim();
      const r = await fetch(API_BASE + '/leads/export?format=csv' +
        (term ? '&q=' + encodeURIComponent(term) : ''), {
        headers: TOKEN ? { 'Authorization': 'Bearer ' + TOKEN } : {}
      });
      if (!r.ok) {
        const d = await r.json().catch(() => ({}));
        showToast((d && (d.message || (typeof d.error === 'string' ? d.error : ''))) || ('Export failed (' + r.status + ')'), 'error');
        return;
      }
      const blob = await r.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'leads-' + new Date().toISOString().slice(0, 10) + '.csv';
      document.body.appendChild(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      showToast('Leads exported', 'success');
    } catch (e) {
      showToast('Export failed: ' + ((e && e.message) || 'request failed'), 'error');
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = '📥 Export CSV'; }
    }
  });
  // Server-side search: the box used to hide rows in the 20 it had already loaded, so a lead older
  // than page one could not be found at all. Debounced, and it goes back to page 1 with each new term.
  let leadSearchTimer = null;
  document.getElementById('lead-search')?.addEventListener('input', function () {
    const v = this.value;
    clearTimeout(leadSearchTimer);
    leadSearchTimer = setTimeout(() => {
      STATE.leadsSearch = v;
      STATE.leadsPage = 1;
      renderApp();
    }, 350);
  });
  // The funnel picker. Server-side like the search box, and it returns to page 1 so a filter can
  // never strand the operator on an empty page 3 of a narrower list.
  document.getElementById('lead-funnel-filter')?.addEventListener('change', function () {
    STATE.leadsFunnel = this.value || '';
    STATE.leadsPage = 1;
    renderApp();
  });
  // LEAD BANK (t_c9efd489): the three bank filters (affiliate badge, source, interest) — server-side
  // like the funnel picker, debounced for the two text boxes, and each returns to page 1.
  document.getElementById('lead-aff-filter')?.addEventListener('change', function () {
    STATE.leadsAffiliate = this.value || '';
    STATE.leadsPage = 1;
    renderApp();
  });
  let srcTimer = null;
  document.getElementById('lead-source-filter')?.addEventListener('input', function () {
    const v = this.value;
    clearTimeout(srcTimer);
    srcTimer = setTimeout(() => { STATE.leadsSource = v; STATE.leadsPage = 1; renderApp(); }, 350);
  });
  let tagTimer = null;
  document.getElementById('lead-tag-filter')?.addEventListener('input', function () {
    const v = this.value;
    clearTimeout(tagTimer);
    tagTimer = setTimeout(() => { STATE.leadsTag = v; STATE.leadsPage = 1; renderApp(); }, 350);
  });
  document.getElementById('leads-prev')?.addEventListener('click', () => {
    STATE.leadsPage = Math.max(1, (STATE.leadsPage || 1) - 1);
    renderApp();
  });
  document.getElementById('leads-next')?.addEventListener('click', () => {
    STATE.leadsPage = (STATE.leadsPage || 1) + 1;
    renderApp();
  });
}
window._editLead = function(id) { openLeadModal(id); };
function openLeadModal(id) {
  STATE.modalData = { id };
  STATE.modal = { title: id ? 'Edit Lead' : 'Add Lead', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let lead = {};
    if (id) { try { lead = await rowForEdit(id, null, (i) => api('/leads/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the lead'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="lead-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(lead.name||'')}"></div>
      <div class="form-group"><label class="form-label">Email</label><input aria-label="Email" class="input" name="email" type="email" value="${x(lead.email||'')}"></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Phone</label><input aria-label="Phone" class="input" name="phone" value="${x(lead.phone||'')}"></div><div class="form-group"><label class="form-label">Source</label><input aria-label="Source" class="input" name="source" value="${x(lead.source||'')}"></div></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Stage</label><select aria-label="Stage" class="input" name="stage">${leadStageOptions(lead.stage || 'New')}</select></div><div class="form-group"><label class="form-label">Tags</label><div id="lead-tag-picker" style="max-height:110px;overflow:auto;border:1px solid var(--border);border-radius:6px;padding:8px;font-size:13px"><span style="color:var(--muted)">Loading tags…</span></div></div></div>
      <div class="form-group"><label class="form-label">Notes</label><textarea aria-label="Notes" class="input" name="notes" rows="3" style="resize:vertical">${x(lead.notes||'')}</textarea></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Lead</button>
      </div>
    </form>`;
    // Tag picker: the tenant's own tags, with the lead's current ones ticked. Tag NAMES are
    // what POST /leads/:id/tags takes, and it diffs an add list and a remove list, so an
    // untick really takes the tag off (a mis-tag used to be permanent from the UI).
    const currentTagNames = (lead.tags || []).map(t => String(t && t.name ? t.name : t));
    (async () => {
      const box = document.getElementById('lead-tag-picker');
      if (!box) return;
      let tags = [];
      try { tags = await api('/tags'); } catch (e) { tags = []; }
      if (!Array.isArray(tags)) tags = tags.data || tags.tags || [];
      box.innerHTML = tags.length ? tags.map(t => {
        const name = String(t.name || t);
        const on = currentTagNames.includes(name) ? ' checked' : '';
        return `<label style="display:block;padding:2px 0"><input type="checkbox" class="lead-tag-chk" value="${x(name)}"${on}> ${x(name)}</label>`;
      }).join('') : '<span style="color:var(--muted)">No tags yet — create one on the Tags screen.</span>';
    })();
    document.getElementById('lead-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      const pickedStage = data.stage || '';
      const pickedTags = Array.from(document.querySelectorAll('.lead-tag-chk:checked')).map(c => c.value);
      delete data.stage;
      try {
        let leadId = id;
        if (id) await api('/leads/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else {
          const made = await api('/leads', { method: 'POST', body: JSON.stringify(data) });
          leadId = (made && (made.id || (made.data && made.data.id))) || null;
        }
        // The two writers the modal never had. One refusal must not lose the other's work,
        // so each is reported on its own and the lead itself is already saved above.
        if (leadId && pickedStage && pickedStage !== String(lead.stage || 'New')) {
          try { await api('/leads/' + leadId + '/stage', { method: 'POST', body: JSON.stringify({ stage: pickedStage }) }); }
          catch (e) { showToast('Saved, but the stage was refused: ' + ((e && e.message) || 'error'), 'error'); }
        }
        if (leadId) {
          const add = pickedTags.filter(n => !currentTagNames.includes(n));
          const remove = currentTagNames.filter(n => !pickedTags.includes(n));
          if (add.length || remove.length) {
            try { await api('/leads/' + leadId + '/tags', { method: 'POST', body: JSON.stringify({ tags: add, remove }) }); }
            catch (e) { showToast('Saved, but the tags were refused: ' + ((e && e.message) || 'error'), 'error'); }
          }
        }
        showToast(id?'Lead updated':'Lead created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── TAGS ──
async function renderTags() {
  let tags = [];
  try { tags = await api('/tags'); } catch(e) { tags = []; }
  if (!Array.isArray(tags)) tags = tags.data || tags.tags || [];
  EDIT_ROWS.tags = {};
  tags.forEach(t => { EDIT_ROWS.tags[String(t.id)] = t; });
  await loadTagGroups();

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Tags</h1>
      <button class="btn btn-primary btn-sm" id="add-tag-btn">+ Add Tag</button>
    </div>
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Group</th><th>Type</th><th>Actions</th></tr></thead>
      <tbody>${tags.map(t=>`<tr>
        <td><span style="display:inline-block;width:12px;height:12px;border-radius:3px;background:${x(t.color||'#6366f1')};margin-right:8px;vertical-align:middle"></span><strong>${x(t.name)}</strong></td>
        <td>${tagGroupCell(t)}</td>
        <td>${t.is_system?`<span class="badge badge-purple">🔒 System</span>`:`<span class="badge badge-green">Custom</span>`}</td>
        <td>${!t.is_system?`<button class="btn btn-secondary btn-xs" onclick="window._editTag('${t.id}')">Edit</button>`:`<span style="font-size:11px;color:var(--muted)">System managed</span>`}</td>
      </tr>`).join('')}</tbody>
    </table></div></div>
  </div>`;
}
function bindTags() {
  document.getElementById('add-tag-btn')?.addEventListener('click', () => openTagModal());
}
window._editTag = function(id) { openTagModal(id); };
function openTagModal(id) {
  STATE.modal = { title: id ? 'Edit Tag' : 'Add Tag', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  STATE.modalData = { id };
  renderApp();
  setTimeout(async () => {
    let tag = {};
    if (id) { try { tag = await rowForEdit(id, EDIT_ROWS.tags, (i) => api('/tags/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the tag'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="tag-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(tag.name||'')}" required></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Color</label><input aria-label="Color" class="input" name="color" type="color" value="${x(tag.color||'#6366f1')}"></div><div class="form-group"><label class="form-label">Group</label><select aria-label="Group" class="input" name="group_id">${tagGroupOptions(tag.group_id)}</select></div></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        ${id?`<button type="button" class="btn btn-danger" onclick="window._deleteTag('${id}')">Delete</button>`:''}
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} Tag</button>
      </div>
    </form>`;
    document.getElementById('tag-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      data.group_id = data.group_id || null;   // kanban t_5289fd7b: "" from the select is not a uuid (axum 422); null = no group
      // kanban t_f94a8a00: "" (the "— No group —" choice) on an UPDATE is an explicit CLEAR -- a null
      // group_id alone means "keep the stored one" server-side. Only sent when the row HAS a group to
      // clear, so an untouched tag that was already ungrouped still sends the old body (null = keep).
      if (id && !data.group_id && tag.group_id) data.clear_group = true;
      try {
        if (id) await api('/tags/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/tags', { method: 'POST', body: JSON.stringify(data) });
        showToast(id?'Tag updated':'Tag created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}
window._deleteTag = async function(id) {
  if (!confirm('Delete this tag?')) return;
  try { await api('/tags/'+id, { method: 'DELETE' }); showToast('Tag deleted', 'success'); STATE.modal = null; renderApp(); }
  catch(e) { showToast(e.message, 'error'); }
};

// ── CAMPAIGNS ──
async function renderCampaigns() {
  let items = [];
  try { items = await api('/campaigns'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.campaigns || [];

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">Campaigns</h1>
      <button class="btn btn-primary btn-sm" id="add-campaign-btn">+ Add Campaign</button>
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">📢</div><div class="title">No campaigns yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Type</th><th>Status</th><th>Created</th><th>Actions</th></tr></thead>
      <tbody>${items.map(c=>`<tr>
        <td><strong>${x(c.name||c.campaign_name)}</strong></td>
        <td><span class="badge badge-blue">${x(c.type||c.campaign_type||'email')}</span></td>
        <td><span class="badge ${c.status==='active'?'badge-green':'badge-yellow'}">${x(c.status||'draft')}</span></td>
        <td>${formatDate(c.created_at)}</td>
        <td><button class="btn btn-secondary btn-xs" onclick="window._editCampaign('${c.id}')">Edit</button></td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindCampaigns() {
  document.getElementById('add-campaign-btn')?.addEventListener('click', () => openCampaignModal());
}
window._editCampaign = function(id) { openCampaignModal(id); };
function openCampaignModal(id) {
  STATE.modal = { title: id ? 'Edit Campaign' : 'Add Campaign', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let c = {};
    if (id) { try { c = await rowForEdit(id, null, (i) => api('/campaigns/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the campaign'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="campaign-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(c.name||'')}" required></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Type</label><select aria-label="Type" class="input" name="type"><option value="email" ${(c.type||c.campaign_type||'email')==='email'?'selected':''}>Email</option><option value="sms" ${(c.type||c.campaign_type)==='sms'?'selected':''}>SMS</option></select></div><div class="form-group"><label class="form-label">Status</label><select aria-label="Status" class="input" name="status"><option value="draft" ${(c.status||'draft')==='draft'?'selected':''}>Draft</option><option value="active" ${c.status==='active'?'selected':''}>Active</option><option value="paused" ${c.status==='paused'?'selected':''}>Paused</option></select></div></div>
      <div class="form-group"><label class="form-label">Lead tag</label><div id="campaign-tag-picker" style="max-height:130px;overflow:auto;border:1px solid var(--border);border-radius:6px;padding:8px;font-size:13px"><span style="color:var(--muted)">Loading tags…</span></div><div style="font-size:11px;color:var(--muted);margin-top:4px">Stamped on every lead this campaign captures. Tick none to leave leads untagged.</div></div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'}</button>
      </div>
    </form>`;
    // Lead-tag picker (kanban t_ab180571): the workspace's tags, the campaign's current ones
    // ticked. The API writes `tag_ids` BY ID (a present key REPLACES the list, [] clears it), so
    // ids — never names — are what we collect and send (names would create-if-missing).
    const currentTagIds = (c.tag_ids || []).map(t => String(t));
    let tagPickerLoaded = false;
    (async () => {
      const box = document.getElementById('campaign-tag-picker');
      if (!box) return;
      let tags = [];
      try { tags = await api('/tags'); tagPickerLoaded = true; } catch (e) { tags = []; }
      if (!Array.isArray(tags)) tags = tags.data || tags.tags || [];
      box.innerHTML = tags.length ? tags.map(t => {
        const name = String(t.name || t);
        const tid = String(t.id);
        const on = currentTagIds.includes(tid) ? ' checked' : '';
        return `<label style="display:block;padding:2px 0"><input type="checkbox" class="campaign-tag-chk" value="${x(tid)}"${on}> ${x(name)}</label>`;
      }).join('') : '<span style="color:var(--muted)">No tags yet — create one on the Tags screen.</span>';
    })();
    document.getElementById('campaign-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      // Only overwrite the tag list when the picker actually loaded; a failed /tags read must
      // never masquerade as "operator unticked everything" and clear the stored tags.
      if (tagPickerLoaded) {
        data.tag_ids = Array.from(document.querySelectorAll('.campaign-tag-chk:checked')).map(cb => cb.value);
      }
      try {
        if (id) await api('/campaigns/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/campaigns', { method: 'POST', body: JSON.stringify(data) });
        showToast('Saved!', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── SYSTEM TAGS (Super Admin only) ──
async function renderSystemTags() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;

  let items = [];
  try { items = await api('/tags?system=true'); } catch(e) { items = []; }
  if (!Array.isArray(items)) items = items.data || items.tags || [];
  items = items.filter(t => t.is_system === true);
  EDIT_ROWS.sysTags = {};
  items.forEach(t => { EDIT_ROWS.sysTags[String(t.id)] = t; });
  await loadTagGroups();

  // Provisioning log — every tag-driven free-account attempt, newest first. The admin guide tells
  // the operator these are visible in the provisioning log; until this view the backing table had
  // a writer and NO reader in the console (only the probe harness could read it).
  let plog = [];
  try { const r = await api('/admin/provisioning-log?limit=25'); plog = (r && r.attempts) || []; } catch(e) { plog = []; }
  const plogBadge = (s) => {
    const m = { provisioned:'badge-green', already_exists:'badge-green', pending:'badge-yellow',
                refused:'badge-yellow', invalid:'badge-red', failed:'badge-red', unknown_app:'badge-red' };
    return `<span class="badge ${m[s]||'badge-yellow'}">${x(s)}</span>`;
  };
  // The Detail column used to print the receiver's raw reason code, which tells an operator
  // nothing they can act on. Map the codes the receivers actually emit to a sentence that says
  // what happened and what to do next; anything unrecognised still shows verbatim, so nothing
  // is ever hidden.
  const plogDetail = (a) => {
    const names = { adaswift: 'ADASwift', coreswift: 'CoreSwift', funnelswift: 'FunnelSwift',
                    incentiveswift: 'IncentiveSwift', missedcallrespondr: 'MissedCall Respondr',
                    workflowswift: 'WorkflowSwift' };
    const app = a.source_app ? (names[a.source_app] || a.source_app) : 'That app';
    const m = {
      placeholder_email: `${app} refused the lead's email: it is a placeholder or a reserved test address, so no account was made. Give the lead a real address, then tag it again.`,
      provisioning_disabled: `${app} has tag-driven account creation switched off. Turn it on in ${app}'s admin console under Settings, then tag the lead again.`,
      no_free_plan: `${app} has no free plan to hand out, so the account was not made. Choose the free plan a provisioned account starts on in ${app}'s admin console under Settings.`,
      source_tag_disabled: `${app} is not accepting accounts from FunnelSwift tags right now. Turn the FunnelSwift source on in ${app}'s admin console, then tag the lead again.`
    };
    if (a.error_message && m[a.error_message]) return m[a.error_message];
    if (a.error_message) return a.error_message;
    if (a.http_status) return 'HTTP ' + a.http_status;
    return '-';
  };
  const provisionLogCard = `
    <div class="card" style="margin-top:20px">
      <div style="margin-bottom:12px"><h3 style="font-size:16px;font-weight:700;margin:0">Recent provisioning attempts</h3>
      <p style="font-size:12px;color:var(--muted);margin:4px 0 0">Every attempt to create a free account from a tag, newest first. A refusal or a failed call is recorded as exactly that &mdash; never shown as a success.</p></div>
      ${plog.length === 0
        ? `<div class="empty"><div class="icon">📭</div><div class="title">No provisioning attempts yet</div><p style="font-size:12px;color:var(--muted);margin-top:6px">An attempt appears here when a lead is given a tag that provisions a free account.</p></div>`
        : `<div class="table-wrap"><table class="table">
            <thead><tr><th>When</th><th>Target app</th><th>Plan</th><th>Result</th><th>Detail</th></tr></thead>
            <tbody>${plog.map(a => {
              const when = a.created_at ? new Date(a.created_at).toLocaleString() : '-';
              const detail = x(plogDetail(a));
              return `<tr>
                <td style="white-space:nowrap;font-size:12px;color:var(--muted)">${x(when)}</td>
                <td>${x(a.source_app||'-')}</td>
                <td>${a.plan_slug?`<span class="badge badge-yellow">${x(a.plan_slug)}</span>`:'-'}</td>
                <td>${plogBadge(a.status)}</td>
                <td style="font-size:12px;color:var(--muted);max-width:340px">${detail}</td>
              </tr>`;
            }).join('')}</tbody>
          </table></div>`}
    </div>`;

  // A tag that FunnelSwift ITSELF reads cannot be deleted or renamed (migration 121 +
  // tag_logic::is_platform_reserved; the API refuses both with a 409). The two lifecycle ids are the
  // crate's own constants, and a tag carrying a Free plan mapping is resolved BY NAME by the
  // tag -> free-account executor. The badge is what tells an operator which rows those are before
  // they reach for Edit.
  const APP_READ_IDS = ['3b008e4a-dbc8-5558-8762-2e1787ec7c2c', '15698a9a-67fe-5bf1-9aac-1dcd7a1ccd9e'];
  const isAppRead = (t) => APP_READ_IDS.indexOf(String(t.id)) >= 0 || !!t.provisions_account;
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <div><h1 style="font-size:22px;font-weight:700">🔖 System Tags</h1><p style="font-size:13px;color:var(--muted)">These tags appear to all users. Users cannot edit or delete them. A tag marked "Used by the app" is read by FunnelSwift itself — recolour it or clear its plan mapping, but it cannot be renamed or deleted.</p></div>
      <button class="btn btn-primary btn-sm" id="add-sys-tag-btn">+ Add System Tag</button>
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">🔖</div><div class="title">No system tags yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <thead><tr><th>Name</th><th>Group</th><th>Color</th><th>Plan Mapping</th><th>Free Account</th><th>Actions</th></tr></thead>
      <tbody>${items.map(t=>`<tr>
        <td><span style="display:inline-block;width:12px;height:12px;border-radius:3px;background:${x(t.color||'#6366f1')};margin-right:8px"></span><strong>${x(t.name)}</strong> <span class="badge badge-purple">System</span>${isAppRead(t)?' <span class="badge badge-yellow" title="FunnelSwift reads this tag itself: a paid upgrade marks leads with Sold, and a tag with a Free plan mapping signs a lead up in another app. It can be recoloured or un-mapped, but not deleted or renamed.">Used by the app</span>':''}</td>
        <td>${tagGroupCell(t)}</td>
        <td><div style="width:20px;height:20px;border-radius:4px;background:${x(t.color||'#6366f1')};border:1px solid #e2e8f0"></div></td>
        <td>${t.plan_slug?`<span class="badge badge-yellow">${x(t.source_app?t.source_app+' / ':'')}${x(t.plan_slug)}</span>`:'-'}</td>
        <td>${t.provisions_account
              ? (t.source_app==='funnelswift'
                  ? `<span class="badge badge-green" title="Applying this tag needs no new account - the lead's own workspace is the FunnelSwift account">✅ Own app</span>`
                  : `<span class="badge badge-green" title="Applying this tag creates a FREE ACCOUNT in ${x(t.source_app||'?')}">✅ Auto-provision</span>`)
              : `<span style="font-size:11px;color:var(--muted)">Off</span>`}</td>
        <td><button class="btn btn-secondary btn-xs" onclick="window._editSysTag('${t.id}')">Edit</button></td>
      </tr>`).join('')}</tbody>
    </table></div></div>`}
    ${provisionLogCard}
  </div>`;
}
function bindSystemTags() {
  document.getElementById('add-sys-tag-btn')?.addEventListener('click', () => openSysTagModal());
}
window._editSysTag = function(id) { openSysTagModal(id); };
function openSysTagModal(id) {
  STATE.modal = { title: id ? 'Edit System Tag' : 'Add System Tag', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let t = {};
    if (id) { try { t = await rowForEdit(id, EDIT_ROWS.sysTags, (i) => api('/tags/'+i)); }
              catch(e) { return failEdit(e, 'Could not load the system tag'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="systag-form">
      <input type="hidden" name="is_system" value="true">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(t.name||'')}" required></div>
      <div class="form-row"><div class="form-group"><label class="form-label">Color</label><input aria-label="Color" class="input" name="color" type="color" value="${x(t.color||'#6366f1')}"></div><div class="form-group"><label class="form-label">Group</label><select aria-label="Group" class="input" name="group_id">${tagGroupOptions(t.group_id)}</select></div></div>
      <!-- kanban t_847f9d63: the tag -> FREE ACCOUNT mapping, editable here instead of seed-only.
           Target app is the app slug the tag names; Free plan slug is the plan seated there when a
           lead is tagged with this tag. Leaving either empty clears the mapping. -->
      <div class="form-row">
        <div class="form-group"><label class="form-label">Target app</label>
          <select aria-label="Target app" class="input" name="source_app"><option value="">— none —</option>${['coreswift','incentiveswift','workflowswift','adaswift','missedcallrespondr','funnelswift'].map(s=>`<option value="${s}" ${(t.source_app||'').toLowerCase()===s?'selected':''}>${s}</option>`).join('')}</select>
          <div style="font-size:11px;color:var(--muted);margin-top:4px">The software this tag signs a lead up for.</div></div>
        <div class="form-group"><label class="form-label">Free plan slug</label>
          <input aria-label="Free plan slug" class="input" name="plan_slug" value="${x(t.plan_slug||'')}" placeholder="free">
          <div style="font-size:11px;color:var(--muted);margin-top:4px">The plan that app seats the new account on.</div></div>
      </div>
      <div class="form-group">
        <label class="form-label" style="display:flex;align-items:center;gap:8px;cursor:pointer">
          <input type="checkbox" name="provisions_account" ${t.provisions_account?'checked':''}>
          Auto-provision a free account when this tag is applied to a lead
        </label>
        <div style="font-size:11px;color:var(--muted);margin-top:4px">
          Applying this tag creates a free account in the Target app for the lead's email address, which
          the business can then upgrade from inside that app. Taking the tag off the lead never deletes an
          account. FunnelSwift's own "Capture Free"/"Kinetic Free" tags need no new account - the lead's
          workspace already is the FunnelSwift account. Each target app must have its own
          "provision from tags" switch turned on, or the attempt is recorded as refused.
        </div>
      </div>
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'} System Tag</button>
      </div>
    </form>`;
    document.getElementById('systag-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      data.group_id = data.group_id || null;   // kanban t_5289fd7b: "" from the select is not a uuid (axum 422); null = keep/no group
      // kanban t_f94a8a00: see the Tags editor -- "" means CLEAR on an update; only sent when the row
      // actually has a group, so a no-touch save of an ungrouped tag keeps the pre-existing body.
      if (id && !data.group_id && t.group_id) data.clear_group = true;
      data.is_system = true;
      // kanban t_847f9d63: an unchecked box is ABSENT from FormData, and the server reads an absent
      // key as "keep the stored value" -- so turning the switch OFF must send an explicit false, or
      // the shipped-ON mapping could never be turned off from this panel.
      data.provisions_account = !!fd.get('provisions_account');
      // "" in either field is the operator emptying the box: the server stores NULL (clears the
      // mapping). Sent explicitly for both create and update so the two doors agree.
      data.source_app = (data.source_app || '').trim();
      data.plan_slug  = (data.plan_slug  || '').trim();
      try {
        if (id) await api('/tags/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/tags', { method: 'POST', body: JSON.stringify(data) });
        showToast(id?'Updated':'Created', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── TAG GROUPS (Super Admin only) ──
async function renderTagGroups() {
  if (!isSuperAdmin()) return `<div class="empty"><div class="icon">🔒</div><div class="title">Access Denied</div></div>`;

  let items = [];
  try { items = await api('/admin/tag-groups'); }
  catch(e) { try { items = await api('/tag-groups'); } catch(e2) { items = []; } }
  if (!Array.isArray(items)) items = items.data || items.groups || [];
  EDIT_ROWS.groups = {};
  items.forEach(g => { EDIT_ROWS.groups[String(g.id)] = g; });
  /* kanban t_968c2b09: the admin read is a superset -- it also carries the shared taxonomy's
     groups, which belong to the SYSTEM tenant. PUT/DELETE /tag-groups/:id are `WHERE tenant_id =
     $1`, so an Edit button on one of those rows could only ever 404. The row is real and is shown;
     the control is offered only where it can save, and the Scope column says which is which. */
  const MINE = String((USER && USER.tenant_id) || '');

  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:20px">
      <h1 style="font-size:22px;font-weight:700">📁 Tag Groups</h1>
      <button class="btn btn-primary btn-sm" id="add-group-btn">+ Add Group</button>
    </div>
    ${items.length === 0 ? `<div class="empty"><div class="icon">📁</div><div class="title">No tag groups yet</div></div>` : `
    <div class="card"><div class="table-wrap"><table class="table">
      <!-- kanban t_02f8fd6d: both of the old cells were fabricated. tag_groups has no
           description column (so it could only ever print '-') and GET /tag-groups returns
           TagGroup rows — no tag_count/count — so the count could only ever print 0. The two
           cells below read columns the row really carries. (No backticks in here: this comment
           lives inside a JS template literal.) -->
      <thead><tr><th>Name</th><th>Collapsible</th><th>Sort</th><th>Scope</th><th>Actions</th></tr></thead>
      <tbody>${items.map(g=>{ const own = String(g.tenant_id||'') === MINE; return `<tr>
        <td><strong>${x(g.name)}</strong></td>
        <td>${g.is_collapsible?'Yes':'No'}</td>
        <td>${g.sort_order||0}</td>
        <td>${own ? '<span class="badge badge-green">yours</span>' : `<span class="badge badge-blue" title="owned by tenant ${x(g.tenant_id||'')} - the shared taxonomy; rename/delete is tenant-scoped and this console does not own it">shared</span>`}</td>
        <td>${own ? `<button class="btn btn-secondary btn-xs" onclick="window._editTagGroup('${g.id}')">Edit</button> <button class="btn btn-danger btn-xs" data-del-group="${x(g.id)}" data-del-name="${x(g.name||'')}" onclick="window._deleteTagGroup(this)">Delete</button>` : '<span style="color:var(--muted)">—</span>'}</td>
      </tr>`; }).join('')}</tbody>
    </table></div></div>`}
  </div>`;
}
function bindTagGroups() {
  document.getElementById('add-group-btn')?.addEventListener('click', () => openTagGroupModal());
}
window._editTagGroup = function(id) { openTagGroupModal(id); };
// Delete a tag group the caller's tenant owns (kanban 2026-11-19, cron `default`). The backend has
// carried `DELETE /api/v1/tag-groups/:id` since the screen was built, and the console never reached
// it: the only control was Edit, so a group made by mistake could not be removed from the product at
// all — "a backend route with no UI is a defect". The handler ungroups its tags (they survive with
// group_id NULL) and deletes only a row WHERE tenant_id = the caller's, so a shared/system group
// answers 404 rather than deleting someone else's taxonomy; the button is offered only on `own` rows.
window._deleteTagGroup = async function(btn) {
  const id = btn && btn.getAttribute('data-del-group');
  const name = (btn && btn.getAttribute('data-del-name')) || 'this group';
  if (!id) return;
  if (!confirm('Delete the tag group "' + name + '"? Its tags stay — they simply stop being grouped.')) return;
  btn.disabled = true;
  try {
    await api('/tag-groups/' + id, { method: 'DELETE' });
    showToast('Tag group deleted', 'success');
    STATE.modal = null; renderApp();
  } catch (e) { btn.disabled = false; showToast(e.message, 'error'); }
};
function openTagGroupModal(id) {
  STATE.modal = { title: id ? 'Edit Tag Group' : 'Add Tag Group', content: `<div class="empty"><div class="icon">⏳</div></div>` };
  renderApp();
  setTimeout(async () => {
    let g = {};
    if (id) { try { g = await rowForEdit(id, EDIT_ROWS.groups, loadTagGroupById); }
              catch(e) { return failEdit(e, 'Could not load the tag group'); } }
    const body = document.getElementById('modal-body');
    if (!body) return;
    body.innerHTML = `<form id="group-form">
      <div class="form-group"><label class="form-label">Name</label><input aria-label="Name" class="input" name="name" value="${x(g.name||'')}" required></div>
      <!-- kanban t_02f8fd6d: no Description field. The tag_groups table has no such column
           (id, tenant_id, name, is_collapsible, sort_order, created_at — migrations/000001_initial.sql)
           and the update request struct has no such field, so the textarea wrote a key PUT
           /tag-groups/:id ignores: the operator's only possible outcome was losing what they typed.
           Removed rather than adding a column — the tenant shell (the customer surface) has no
           description field and no reader exists, so a column only this panel could write would
           just be the same lie one layer down. (No backticks in here: inside a JS template literal.) -->
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:12px">
        <button type="button" class="btn btn-secondary" onclick="window._closeModal()">Cancel</button>
        <button type="submit" class="btn btn-primary">${id?'Update':'Create'}</button>
      </div>
    </form>`;
    document.getElementById('group-form')?.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const data = Object.fromEntries(fd);
      try {
        if (id) await api('/tag-groups/'+id, { method: 'PUT', body: JSON.stringify(data) });
        else await api('/tag-groups', { method: 'POST', body: JSON.stringify(data) });
        showToast('Saved!', 'success');
        STATE.modal = null; renderApp();
      } catch(e) { showToast(e.message, 'error'); }
    });
  }, 100);
}

// ── EMAIL BRANDING (per-tenant identity on transactional email) ─────────────────────
// Backend (kanban t_c06a32eb) had NO screen: brand_name / brand_color live in this tenant's
// `tenant_settings` row under key `email_branding` (GET / PUT /api/v1/settings), and the logo
// BYTES live in `tenant_logos` (POST|DELETE /api/v1/settings/branding/logo, served by the public
// GET /api/v1/branding/logo/:tenant_id). Every rendered mail opens with the header block, so a
// tenant that sets nothing here simply sends with the app's own identity.
// ── LEAD CAPTURE (web-to-lead forms) ──
// The backend shipped complete — GET|POST /api/v1/web-to-lead/configs, PUT|DELETE /:id and
// GET /:id/embed — with no screen anywhere in this console, so a customer could not create a
// capture form or copy its snippet. David's rule: a backend route with no UI is a defect.
async function renderLeadCapture() {
  let rows = [];
  try { const r = await api('/web-to-lead/configs'); rows = Array.isArray(r) ? r : ((r && r.data) || []); }
  catch (e) { rows = []; }
  let tags = [];
  try { const t = await api('/tags'); tags = Array.isArray(t) ? t : ((t && t.data) || []); }
  catch (e) { tags = []; }
  const list = rows.length ? rows.map(f => `<tr>
      <td><div style="font-weight:600">${x(f.name)}</div><div style="font-size:11px;color:#94a3b8">${x(f.form_title || '')}</div></td>
      <td><span class="badge ${f.is_active?'badge-green':'badge-yellow'}">${f.is_active?'active':'paused'}</span></td>
      <td style="font-size:11px;color:#64748b">${x((f.fields||[]).join(', ') || 'name, email')}</td>
      <td style="text-align:right;white-space:nowrap">
        <button class="btn btn-secondary btn-sm" data-embed="${x(f.id)}">Get code</button>
        <button class="btn btn-secondary btn-sm" data-toggle="${x(f.id)}" data-on="${f.is_active?'1':'0'}">${f.is_active?'Pause':'Activate'}</button>
        <button class="btn btn-secondary btn-sm" data-del="${x(f.id)}">Delete</button>
      </td></tr>`).join('')
    : `<tr><td colspan="4" style="padding:18px;color:#94a3b8;font-size:13px">No capture form yet. Create one above and its snippet will appear here.</td></tr>`;
  const tagOpts = tags.map(t => `<option value="${x(t.id)}">${x(t.name)}</option>`).join('');
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">🧲 Lead Capture</h1>
    <div style="font-size:13px;color:#64748b;margin-bottom:20px">Every form you make here gets a snippet you paste on any website. A visitor who fills it becomes a lead in this account, stamped with the tag you choose.</div>
    <div class="card" style="margin-bottom:20px">
      <div class="card-header"><span class="card-title">New capture form</span></div>
      <div style="padding:16px">
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:16px">
          <div class="form-group"><label class="form-label">Form name (internal)</label><input aria-label="Form name (internal)" class="input" id="wtl-name" maxlength="80" placeholder="e.g. Website sidebar"></div>
          <div class="form-group"><label class="form-label">Headline on the form</label><input aria-label="Headline on the form" class="input" id="wtl-title" maxlength="80" placeholder="Get Started"></div>
        </div>
        <div class="form-group" style="margin-top:6px"><label class="form-label">Fields shown</label>
          <div style="display:flex;gap:14px;flex-wrap:wrap;font-size:13px">
            <label><input type="checkbox" id="wtl-f-name" checked> Name</label>
            <label><input type="checkbox" id="wtl-f-email" checked> Email</label>
            <label><input type="checkbox" id="wtl-f-phone"> Phone</label>
            <label><input type="checkbox" id="wtl-f-company"> Company</label>
          </div></div>
        <div class="form-group"><label class="form-label">Tag every captured lead with</label>
          <select aria-label="Tag every captured lead with" class="input" id="wtl-tag"><option value="">— no tag —</option>${tagOpts}</select></div>
        <button class="btn btn-primary btn-sm" id="wtl-create">Create form</button>
      </div>
    </div>
    <div class="card">
      <div class="card-header"><span class="card-title">Your capture forms</span><span class="badge">${rows.length}</span></div>
      <div class="table-wrap"><table class="table"><thead><tr><th style="text-align:left">Form</th><th style="text-align:left">Status</th><th style="text-align:left">Fields</th><th></th></tr></thead><tbody>${list}</tbody></table></div>
    </div>
    <div id="wtl-embed-box" style="display:none;margin-top:20px" class="card">
      <div class="card-header"><span class="card-title">Paste this on your site</span><button class="btn btn-secondary btn-sm" id="wtl-copy">Copy code</button></div>
      <div style="padding:16px"><pre id="wtl-embed" style="white-space:pre-wrap;word-break:break-word;font-size:12px;background:#0f172a;color:#e2e8f0;padding:14px;border-radius:8px;max-height:340px;overflow:auto"></pre>
      <div style="font-size:11px;color:#94a3b8;margin-top:8px">The snippet carries your form's public key, so submissions land in this account without exposing anything in the page URL.</div></div>
    </div>
  </div>`;
}

function bindLeadCapture() {
  document.getElementById('wtl-create')?.addEventListener('click', async () => {
    const name = ((document.getElementById('wtl-name')||{}).value||'').trim();
    const form_title = ((document.getElementById('wtl-title')||{}).value||'').trim();
    if (!name) { showToast('Give the form a name first', 'error'); return; }
    const fields = ['name','email','phone','company'].filter(f => { const el = document.getElementById('wtl-f-'+f); return el && el.checked; });
    const tag = ((document.getElementById('wtl-tag')||{}).value||'').trim();
    try {
      await api('/web-to-lead/configs', { method: 'POST', body: JSON.stringify({ name: name, form_title: form_title || undefined, fields: fields, tag_ids: tag ? [tag] : [] }) });
      showToast('Capture form created', 'success');
    } catch (e) { showToast('Could not create the form: ' + e.message, 'error'); }
  });
  document.querySelectorAll('[data-toggle]').forEach(b => b.addEventListener('click', async () => {
    try {
      await api('/web-to-lead/configs/' + b.dataset.toggle, { method: 'PUT', body: JSON.stringify({ is_active: b.dataset.on !== '1' }) });
      showToast(b.dataset.on === '1' ? 'Form paused' : 'Form activated', 'success');
    } catch (e) { showToast('Could not update the form: ' + e.message, 'error'); }
  }));
  document.querySelectorAll('[data-del]').forEach(b => b.addEventListener('click', async () => {
    if (!confirm('Delete this capture form? Any site still showing its snippet will stop capturing leads.')) return;
    try { await api('/web-to-lead/configs/' + b.dataset.del, { method: 'DELETE' }); showToast('Capture form deleted', 'success'); }
    catch (e) { showToast('Could not delete the form: ' + e.message, 'error'); }
  }));
  document.querySelectorAll('[data-embed]').forEach(b => b.addEventListener('click', async () => {
    try {
      const r = await api('/web-to-lead/configs/' + b.dataset.embed + '/embed');
      const box = document.getElementById('wtl-embed-box');
      const pre = document.getElementById('wtl-embed');
      if (pre) pre.textContent = (r && r.embed_code) || '';
      if (box) { box.style.display = ''; box.scrollIntoView({ behavior: 'smooth', block: 'nearest' }); }
    } catch (e) { showToast('Could not load the snippet: ' + e.message, 'error'); }
  }));
  document.getElementById('wtl-copy')?.addEventListener('click', async () => {
    const pre = document.getElementById('wtl-embed');
    if (!pre) return;
    try { await navigator.clipboard.writeText(pre.textContent || ''); showToast('Snippet copied', 'success'); }
    catch (e) { showToast('Select the snippet and copy it manually', 'error'); }
  });
}
function doNotMailCardHtml() {
  return `<div class="card" style="margin-top:20px" data-ops="email-do-not-mail">
      <div class="card-header">
        <span class="card-title">Do not mail</span>
        <span class="badge" id="dnm-count">0</span>
      </div>
      <div style="padding:16px">
        <div style="font-size:12px;color:#64748b;margin-bottom:12px">
          People who asked this workspace to stop sending notices. Every notice email carries an
          unsubscribe link and a click records the address here; add one yourself for a request made
          by phone, or for an address that keeps bouncing. Account mail — sign-in details, password
          resets, receipts — is never stopped, because they may need it to get back in.
        </div>
        <div style="display:grid;grid-template-columns:2fr 1fr;gap:10px">
          <div class="form-group" style="margin:0"><label class="form-label">Email address</label>
            <input class="input" id="dnm-address" placeholder="person@example.com" maxlength="254" aria-label="Address to stop mailing"></div>
          <div class="form-group" style="margin:0"><label class="form-label">Stop</label>
            <select class="input" id="dnm-class" aria-label="What to stop">
              <option value="notification">Notices only</option>
              <option value="all">Everything</option>
            </select></div>
        </div>
        <div class="form-group" style="margin:10px 0 0"><label class="form-label">Why (optional)</label>
          <input class="input" id="dnm-reason" placeholder="e.g. asked by phone on 21 Nov" maxlength="200" aria-label="Why this address is on the list"></div>
        <div style="margin-top:12px;display:flex;gap:10px;flex-wrap:wrap;align-items:center">
          <button type="button" class="btn btn-primary btn-sm" id="dnm-add">Add address</button>
          <button type="button" class="btn btn-secondary btn-sm" id="dnm-export">Download the list (CSV)</button>
          <span id="dnm-msg" style="font-size:12px;color:#64748b"></span>
        </div>
        <div style="margin-top:14px;padding-top:12px;border-top:1px solid var(--border);font-size:12px;color:#64748b">
          <span id="dnm-hook-intro">The mail provider tells this workspace when a message hard-bounces or is marked as spam, and
          each of those addresses is added to the list above automatically. Paste this address into the
          provider's webhook settings for the sending domain (events: permanent failures, complaints,
          unsubscribes) — it is the only place that address is needed.</span>
          <div id="dnm-hook-row" style="margin-top:6px;display:flex;gap:8px;align-items:center;flex-wrap:wrap">
            <code id="dnm-hook" style="font-size:11px;word-break:break-all;color:#334155">Reading…</code>
            <button type="button" class="btn btn-secondary btn-sm" id="dnm-hook-copy">Copy</button>
          </div>
          <span id="dnm-hook-msg" style="font-size:12px"></span>
          <div id="dnm-events-state" data-dnm-events="waiting" style="margin-top:6px;font-size:12px"></div>
        </div>
        <div id="dnm-list" style="margin-top:14px;font-size:13px;color:#64748b">Loading…</div>
      </div>
    </div>`;
}

async function renderDoNotMail() {
  return `<div>
    <div class="card-header" style="padding:0;margin-bottom:16px">
      <h1 style="font-size:22px;font-weight:700">Do not mail</h1>
    </div>
    <p style="color:var(--muted);font-size:13px;margin-bottom:16px">Who has asked this workspace to
    stop sending notices, and the one address to paste into the mail provider so hard bounces and spam
    complaints add themselves. Account mail (sign-in details, password resets, receipts) is never
    stopped.</p>
    ${doNotMailCardHtml()}
  </div>`;
}

function bindDoNotMail() {
  document.getElementById('dnm-add')?.addEventListener('click', window._dnmAdd);
  document.getElementById('dnm-export')?.addEventListener('click', window._dnmExport);
  document.getElementById('dnm-hook-copy')?.addEventListener('click', window._dnmHookCopy);
  window._dnmLoad();
  window._dnmHook();
}
function dnmRender(rows) {
  const box = document.getElementById('dnm-list');
  const count = document.getElementById('dnm-count');
  if (count) count.textContent = String(rows.length);
  if (!box) return;
  if (!rows.length) {
    box.innerHTML = '<p style="margin:0">Nobody has opted out. When someone clicks the unsubscribe link in a notice, their address appears here.</p>';
    return;
  }
  box.innerHTML = '<table style="width:100%;border-collapse:collapse"><thead><tr style="text-align:left;color:#94a3b8;font-size:11px;text-transform:uppercase"><th style="padding:6px 4px">Address</th><th style="padding:6px 4px">Stopped</th><th style="padding:6px 4px">Why</th><th style="padding:6px 4px">Added</th><th></th></tr></thead><tbody>' +
    rows.map(function(r) {
      return '<tr style="border-top:1px solid var(--border)">' +
        '<td style="padding:6px 4px">' + x(r.address) + '</td>' +
        '<td style="padding:6px 4px">' + (r.mail_class === 'all' ? 'Everything' : 'Notices') + '</td>' +
        '<td style="padding:6px 4px">' + x(r.reason || '') + '</td>' +
        '<td style="padding:6px 4px">' + x(String(r.created_at || '').slice(0, 10)) + ' · ' + x(r.source || '') + '</td>' +
        '<td style="padding:6px 4px;text-align:right"><button type="button" class="btn btn-secondary btn-sm" onclick="window._dnmRemove(\'' + r.id + '\')">Allow again</button></td>' +
      '</tr>';
    }).join('') + '</tbody></table>';
}

window._dnmLoad = async function() {
  const box = document.getElementById('dnm-list');
  try {
    const r = await api('/settings/suppressions');
    dnmRender((r && r.suppressions) || []);
  } catch (e) {
    if (box) box.innerHTML = '<p style="margin:0;color:#b91c1c">Could not read the list: ' + x(e.message || '') + '</p>';
  }
};

window._dnmRemove = async function(id) {
  try {
    await api('/settings/suppressions/' + encodeURIComponent(id), { method: 'DELETE' });
    await window._dnmLoad();
    showToast('That address can receive notices again', 'success', false);
  } catch (e) {
    showToast(e.message || 'Could not remove it', 'error', false);
  }
};

window._dnmAdd = async function() {
  const a = document.getElementById('dnm-address');
  const c = document.getElementById('dnm-class');
  const rsn = document.getElementById('dnm-reason');
  const msg = document.getElementById('dnm-msg');
  const address = ((a && a.value) || '').trim();
  if (!address || address.indexOf('@') < 1) {
    if (msg) { msg.textContent = 'Type the full email address first.'; msg.style.color = '#b91c1c'; }
    return;
  }
  try {
    await api('/settings/suppressions', {
      method: 'POST',
      body: JSON.stringify({ address: address, mail_class: (c && c.value) || 'notification', reason: (rsn && rsn.value) || '' })
    });
    if (a) a.value = '';
    if (rsn) rsn.value = '';
    if (msg) { msg.textContent = 'Added — that address will not receive notices.'; msg.style.color = '#166534'; }
    await window._dnmLoad();
  } catch (e) {
    if (msg) { msg.textContent = e.message || 'Could not add it'; msg.style.color = '#b91c1c'; }
  }
};

window._dnmExport = async function() {
  try {
    const res = await fetch(API_BASE + '/settings/suppressions.csv', { headers: TOKEN ? { Authorization: 'Bearer ' + TOKEN } : {} });
    if (!res.ok) throw new Error('Could not build the file');
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'do-not-mail.csv';
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(function() { URL.revokeObjectURL(url); }, 4000);
  } catch (e) {
    showToast(e.message || 'Could not build the file', 'error', false);
  }
};

/* The provider's delivery-events address (2026-11-22). A hard bounce or a spam complaint arrives
   here and the address lands on the list above with no human in the loop; the operator only needs
   this URL once when a tenant sends through their OWN provider domain; when the app sends through its
   own domain the safety net is wired fleet-side. Read from the app, never composed in the page, so the
   screen cannot show a URL the server would refuse. */
window._dnmHook = async function() {
  const code = document.getElementById('dnm-hook');
  if (!code) return;
  /* WHETHER THE SAFETY NET IS ACTUALLY ON (2026-11-23). The address alone is a promise: nothing in
     this console told the operator whether the provider had ever reported a bounce, complaint or
     unsubscribe, so a pasted-but-wrong address looked exactly like a working one and the list only
     filled by hand. The server answers WHEN the last report arrived; this renders it as a sentence. */
  const state = document.getElementById('dnm-events-state');
  const say = (text, colour) => { if (!state) return; state.textContent = text; state.style.color = colour; };
  try {
    const r = await api('/settings/do-not-mail/webhook');
    /* A MEMBER WHO DOES NOT RUN THE WORKSPACE still gets the answer to the question this block
       exists for — are the reports arriving? — and only the address itself is withheld (a POST to it
       suppresses an address, so it belongs to the owner). Before this, the route refused a member
       outright and this catch painted a red "could not read whether the reports are arriving" for a
       refusal that was about the address alone. */
    const owner = !!(r && r.url);
    const row = document.getElementById('dnm-hook-row');
    if (row) row.style.display = owner ? 'flex' : 'none';
    const intro = document.getElementById('dnm-hook-intro');
    if (intro && !owner) {
      intro.textContent = 'The mail provider tells this workspace when a message hard-bounces or is marked as spam, and each of those addresses is added to the list above automatically. Nothing needs to be set up: the reports arrive on this side of the service. Only the workspace owner is shown the address they are posted to.';
    }
    code.textContent = (r && r.url) || '—';
    const at = r && r.last_event_at;
    if (state) state.setAttribute('data-dnm-events', at ? 'connected' : 'waiting');
    if (at) {
      const stamp = String(at).slice(0, 16).replace('T', ' ');
      say('\u2705 Connected \u2014 the provider\u2019s last report arrived ' + stamp + ' UTC. Hard bounces, spam complaints and unsubscribes have been adding themselves since then.', '#15803d');
    } else {
      say('Connected, waiting for its first report \u2014 nothing has arrived yet. If this app sends through its own mail domain the safety net is already wired and there is nothing to paste; if you send through your own mail provider domain, ' + (owner ? 'copy the address above into that provider\u2019s webhook settings once.' : 'ask the workspace owner for the address to paste into that provider\u2019s webhook settings once.') + ' Until a report lands, addresses reach this list only when you add them or someone clicks unsubscribe.', '#b45309');
    }
  } catch (e) {
    code.textContent = 'Could not read the address: ' + (e.message || '');
    if (state) state.setAttribute('data-dnm-events', 'unknown');
    say('Could not read whether the provider\u2019s reports are arriving: ' + (e.message || 'unknown error'), '#b91c1c');
  }
};

window._dnmHookCopy = async function() {
  const code = document.getElementById('dnm-hook');
  const msg = document.getElementById('dnm-hook-msg');
  const url = code ? code.textContent : '';
  if (!url || url === '—') return;
  try {
    await navigator.clipboard.writeText(url);
    if (msg) { msg.textContent = 'Copied.'; msg.style.color = '#166534'; }
  } catch (e) {
    if (msg) { msg.textContent = 'Select the address and copy it.'; msg.style.color = '#64748b'; }
  }
};

window._brandPreview = function() {
  const box = document.getElementById('brand-preview');
  if (!box) return;
  const nameEl = document.getElementById('bp-name');
  const rule = document.getElementById('bp-rule');
  const logoWrap = document.getElementById('bp-logo');
  const logoImg = document.getElementById('brand-logo-img');
  const nameInput = document.getElementById('brand-name');
  const hexInput = document.getElementById('brand-color');
  const picked = document.getElementById('brand-color-picker');
  const name = ((nameInput && nameInput.value) || '').trim();
  let color = ((hexInput && hexInput.value) || '').trim();
  if (!/^#[0-9a-fA-F]{6}$/.test(color)) color = (picked && picked.value) || '#4f46e5';
  const logo = (logoImg && logoImg.getAttribute) ? (logoImg.getAttribute('src') || '') : '';
  if (nameEl) { nameEl.textContent = name || 'FunnelSwift'; nameEl.style.color = color; }
  if (rule) rule.style.background = color;
  const wrap = document.getElementById('bp-logo');
  const img = document.getElementById('bp-logo-img');
  if (wrap && img) {
    if (logo) { img.setAttribute('src', logo); wrap.style.display = 'block'; }
    else { wrap.style.display = 'none'; }
  }
};

// ═══ SIDEBAR VIEW: Lead Routing — RETIRED (kanban t_0aaf0bc5) ═════════════════════════════════
// The view read GET /api/v1/target-software (0 rows) and the routing-log route, whose table had NO
// writer anywhere in the crate — so its "Recent routing log (100)" table was empty by construction.
// `routing_log` and `target_software` are dropped by migration 088; the delivery surface is the
// Webhooks view.

// ═══ SIDEBAR VIEW: Tag Rules ═════════════════════════════════════════════════
async function renderTagRules() {
  let rules = [], tags = [], log = [];
  try { rules = await api('/tag-rules') || []; } catch (e) { }
  try { tags = await api('/tags?system=true') || []; } catch (e) { }
  // GET /api/v1/tag-change-log (card t_1982e9d5): every tag the app added to or took off a lead in
  // this workspace, newest first. The route existed but answered a constant [] with no screen.
  try { log = await api('/tag-change-log') || []; } catch (e) { }
  if (!Array.isArray(rules)) rules = rules.data || [];
  if (!Array.isArray(tags)) tags = tags.data || [];
  if (!Array.isArray(log)) log = log.data || [];
  const tagOpts = id => '<option value="">—</option>' + tags.map(t => `<option value="${x(t.id)}">${x(t.name || t.id)}</option>`).join('');
  const tagChips = (arr, dir) => {
    const list = Array.isArray(arr) ? arr : [];
    if (!list.length) return '<span style="color:var(--muted)">—</span>';
    const bg = dir === 'add' ? 'rgba(16,185,129,.15)' : 'rgba(239,68,68,.15)';
    const fg = dir === 'add' ? '#10b981' : '#ef4444';
    const sign = dir === 'add' ? '+' : '−';
    return list.map(t => `<span style="display:inline-block;padding:1px 7px;border-radius:10px;background:${bg};color:${fg};font-size:11px;margin:1px 3px 1px 0;white-space:nowrap">${sign}${x(t)}</span>`).join('');
  };
  const logWhen = d => { if (!d) return '—'; try { return new Date(asUtc(d)).toLocaleString('en-US', { month:'short', day:'numeric', hour:'2-digit', minute:'2-digit' }); } catch (e) { return '—'; } };
  const logRows = log.map(e => `<tr>
      <td style="white-space:nowrap">${x(logWhen(e.created_at))}</td>
      <td>${x(e.lead_name || e.lead_email || 'Lead removed')}${e.lead_name && e.lead_email ? `<div style="font-size:11px;color:var(--muted)">${x(e.lead_email)}</div>` : ''}</td>
      <td>${tagChips(e.added_tags, 'add')}</td>
      <td>${tagChips(e.removed_tags, 'remove')}</td>
      <td>${x(e.triggered_by || '—')}</td>
    </tr>`);
  return `<div>
    <h1 style="font-size:22px;font-weight:700;margin-bottom:6px">Tag Rules</h1>
    <!-- routes: GET|POST /api/v1/tag-rules · PUT|DELETE /api/v1/tag-rules/:id · GET /api/v1/tag-change-log -->
    <div style="font-size:12px;color:var(--muted);margin-bottom:18px">When the trigger tag is applied to a lead, the chosen action runs automatically.</div>
    <div class="card">
      <div class="card-header"><span class="card-title">Rules</span></div>
      <div id="wired-tr-list">${wiredTable(['Name', 'Created', ''], rules.map(r => `<tr><td>${x(r.name)}</td><td>${formatDate(r.created_at)}</td><td><button class="btn" data-rule-toggle="${x(r.id)}">Deactivate</button> <button class="btn" data-rule-del="${x(r.id)}">Delete</button></td></tr>`), 'No tag rules')}</div>
      <div style="margin-top:12px;display:flex;gap:8px;flex-wrap:wrap;align-items:center">
        ${wiredInput('wired-tr-name', 'Rule name')}
        <select class="input" id="wired-tr-trigger" aria-label="Tag that triggers the rule" style="max-width:220px">${'<option value="">Trigger tag…</option>' + tags.map(t => `<option value="${x(t.id)}">${x(t.name || t.id)}</option>`).join('')}</select>
        <select class="input" id="wired-tr-action" aria-label="What the rule does" style="max-width:200px">
          <option value="">Action…</option><option value="add_tag">add_tag</option><option value="remove_tag">remove_tag</option><option value="route_lead">route_lead</option><option value="notify">notify</option>
        </select>
        <select class="input" id="wired-tr-actiontag" aria-label="Tag the rule adds or removes (optional)" style="max-width:220px"><option value="">Action tag (optional)…</option>${tagOpts()}</select>
        <select class="input" id="wired-tr-app" aria-label="App the rule applies to" style="max-width:200px"><option value="funnelswift">funnelswift</option><option value="coreswift">coreswift</option><option value="incentiveswift">incentiveswift</option></select>
        <button class="btn btn-primary" id="wired-tr-add">Create rule</button><span id="wired-tr-msg" style="font-size:12px"></span>
      </div>
    </div>
    <div class="card" style="margin-top:16px">
      <div class="card-header"><span class="card-title">Tag change log</span></div>
      <div style="font-size:12px;color:var(--muted);margin-bottom:10px">Every tag this workspace added to or took off a lead, newest first (200 most recent). Recorded automatically by the app — leads, tag rules and system-tag deletes all write here.</div>
      <div id="wired-tr-log">${wiredTable(['When', 'Lead', 'Added', 'Removed', 'Triggered by'], logRows, 'No tag changes recorded yet')}</div>
    </div>
  </div>`;
}

function bindTagRules() {
  const add = document.getElementById('wired-tr-add');
  if (add) add.onclick = async () => {
    const msg = document.getElementById('wired-tr-msg');
    const body = {
      name: document.getElementById('wired-tr-name').value.trim(),
      trigger_tag_id: document.getElementById('wired-tr-trigger').value,
      action_type: document.getElementById('wired-tr-action').value,
      target_app: document.getElementById('wired-tr-app').value,
      is_active: true,
    };
    const atag = document.getElementById('wired-tr-actiontag').value;
    if (atag) body.action_tag_id = atag;
    if (!body.name || !body.trigger_tag_id || !body.action_type) { msg.textContent = '✗ name, trigger tag and action are required'; return; }
    add.disabled = true; msg.textContent = 'Saving…';
    try {
      await api('/tag-rules', { method: 'POST', body: JSON.stringify(body) });
      showToast('Tag rule created', 'success');
      renderView();
    } catch (e) { msg.textContent = '✗ ' + e.message; add.disabled = false; }
  };
  document.querySelectorAll('button[data-rule-del]').forEach(b => {
    b.onclick = async () => {
      b.disabled = true;
      try { await api('/tag-rules/' + b.dataset.ruleDel, { method: 'DELETE' }); showToast('Tag rule deleted', 'success'); renderView(); }
      catch (e) { showToast(e.message, 'error'); b.disabled = false; }
    };
  });
  document.querySelectorAll('button[data-rule-toggle]').forEach(b => {
    b.onclick = async () => {
      b.disabled = true;
      try { await api('/tag-rules/' + b.dataset.ruleToggle, { method: 'PUT', body: JSON.stringify({ is_active: false }) }); showToast('Tag rule updated', 'success'); renderView(); }
      catch (e) { showToast(e.message, 'error'); b.disabled = false; }
    };
  });
}
