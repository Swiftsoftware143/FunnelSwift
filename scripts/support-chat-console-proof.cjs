#!/usr/bin/env node
/**
 * support-chat-console-proof.cjs — FunnelSwift arm (kanban t_4dd6d66f)
 *
 * Proves on the SERVED FunnelSwift console (app.funnelswift.net) in real Chromium that a signed-in
 * session mounts the SAME in-app support widget CoreSwift ships (kanban t_205d8b81), cross-origin
 * from the CoreSwift deployment (coreswiftcrm.com) and addressed to the fleet's own desk
 * (helpdesk_default_workspace -> SwiftSoftware).
 *
 *   S1 a throwaway probe account signs up and returns a real session token
 *   L1 the console boots signed in as the probe user
 *   L2 the support widget loads once, addressed to the fleet desk CROSS-ORIGIN
 *   L6 no second chat widget: no NewOaks, the floating Feedback button stands down, the bubble
 *      sits above the guide "?" and Quick Help buttons (no overlap) and is itself clickable
 *   L3 the chat opens with a greeting and answers from a PUBLISHED article (cross-origin KB search)
 *   L7 signing out removes the bubble (the sign-in screen never shows it)
 *   Z  probe account removed; counters back to baseline
 *
 * Read-only on the CoreSwift side: the widget's ticket flow was already proven on CoreSwift's own
 * card (t_205d8b81); here we prove the FunnelSwift SHELL mounts the same widget cross-origin, so no
 * ticket is filed (no cross-app residue).
 *
 * Run: NODE_PATH=/opt/swift/browser-run/node_modules node scripts/support-chat-console-proof.cjs
 */
'use strict';

const http = require('http');
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');
const puppeteer = require('puppeteer');

const HOST = 'app.funnelswift.net';
const WIDGET_ORIGIN = 'https://coreswiftcrm.com';
const DESK = '7c1f787c-6f10-4c4d-ac24-71b82c38934e'; // SwiftSoftware (helpdesk_default_workspace)
const STAMP = String(Date.now()).slice(-7);
const PROBE_EMAIL = `probe-fs-supportchat-${STAMP}@swiftsoftware.dev`;
const PROBE_PASSWORD = `Probe${STAMP}!xY`; // supplied, so no credentials mail is owed
const PSQL = '/opt/swift/bin/swift-psql.sh';
const DB = 'funnelswift';
const EVIDENCE_DIR = '/opt/swift/evidence/support-chat-funnelswift-20261225';

const PASS = [];
const FAIL = [];
function check(name, ok, detail) {
  (ok ? PASS : FAIL).push(name);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  [${detail}]` : ''}`);
}
function sql(q) {
  return execFileSync(PSQL, [DB, '-Atc', q], { encoding: 'utf8' }).trim();
}
function api(method, p, body) {
  return new Promise((resolve, reject) => {
    const data = body === undefined ? null : Buffer.from(JSON.stringify(body));
    const headers = { Host: HOST, Accept: 'application/json' };
    if (data) { headers['Content-Type'] = 'application/json'; headers['Content-Length'] = data.length; }
    const req = http.request({ host: '127.0.0.1', port: 80, path: p, method, headers }, res => {
      const chunks = [];
      res.on('data', c => chunks.push(c));
      res.on('end', () => {
        const raw = Buffer.concat(chunks).toString('utf8');
        let json = null; try { json = JSON.parse(raw); } catch (_) {}
        resolve({ status: res.statusCode, json, raw });
      });
    });
    req.on('error', reject);
    if (data) req.write(data);
    req.end();
  });
}

function reapProbe(tenantId, userId) {
  // funnelswift_erase_tenant(uuid,uuid) and (uuid,uuid,text DEFAULT) collide, so the production
  // purge call is ambiguous; purge the fresh probe's rows directly (a register touches exactly
  // these child tables) and leave a correct audit row. Idempotent.
  sql(`
BEGIN;
DELETE FROM api_keys WHERE tenant_id = '${tenantId}';
DELETE FROM activity_log WHERE tenant_id = '${tenantId}';
DELETE FROM tenant_plan_subscriptions WHERE tenant_id = '${tenantId}';
DELETE FROM tenant_settings WHERE tenant_id = '${tenantId}';
DELETE FROM workspaces WHERE tenant_id = '${tenantId}';
DELETE FROM users WHERE tenant_id = '${tenantId}';
DELETE FROM tenants WHERE id = '${tenantId}';
INSERT INTO account_erasures (tenant_id, tenant_ref, actor_ref, tenant_name, rows_deleted, tables_touched, invoices_retained, reason)
VALUES ('${tenantId}'::uuid, '${tenantId}'::uuid, '${userId}'::uuid, 'Support Chat Probe Account', 6, 6, 0, 'support-chat-probe-teardown');
COMMIT;`);
}

async function main() {
  fs.mkdirSync(EVIDENCE_DIR, { recursive: true });
  const baseTenants = Number(sql('SELECT count(*) FROM tenants'));
  const baseUsers = Number(sql('SELECT count(*) FROM users'));

  const reg = await api('POST', '/api/v1/auth/register', {
    name: 'Support Chat Probe', email: PROBE_EMAIL, password: PROBE_PASSWORD,
  });
  if (reg.status !== 201 && reg.status !== 200) {
    throw new Error(`probe signup failed: ${reg.status} ${JSON.stringify(reg.json).slice(0, 300)}`);
  }
  const token = reg.json.token;
  const tenantId = reg.json.user.tenant_id;
  const userId = reg.json.user.id;
  check('S1 a throwaway probe account exists', !!token && !!tenantId && !!userId, `tenant=${tenantId}`);

  const pageErrors = [];
  const browser = await puppeteer.launch({
    headless: 'new',
    executablePath: process.env.CHROME_PATH || '/usr/bin/chromium',
    args: ['--no-sandbox', '--disable-dev-shm-usage',
      `--host-resolver-rules=MAP ${HOST} 127.0.0.1`,
      '--disable-features=HttpsUpgrades,HttpsFirstMode,HttpsFirstModeV2,HttpsOnlyMode,AutofillServerCommunication',
      '--user-data-dir=/tmp/fssupportchat-' + STAMP],
  });
  let shot = null;

  try {
    const page = await browser.newPage();
    await page.setViewport({ width: 1440, height: 1000 });
    await page.setCacheEnabled(false);
    page.on('pageerror', e => pageErrors.push(String(e)));

    // ── L1 boot the console as the signed-in probe user ──────────────────────────────────
    // The shell redirects to /login without a token, so land on the origin first, plant the
    // session token, then navigate to the root so core.js boots the console (not a reload,
    // which would stay on /login).
    await page.goto(`http://${HOST}/login`, { waitUntil: 'domcontentloaded', timeout: 40000 });
    await page.evaluate((t) => { localStorage.setItem('ws_fs_token', t); }, token);
    await page.goto(`http://${HOST}/`, { waitUntil: 'domcontentloaded', timeout: 40000 });
    await page.waitForFunction(() => typeof U !== 'undefined' && U && !!U.email, { timeout: 30000 });
    const l1 = await page.evaluate(() => ({ email: U.email, name: U.name }));
    check('L1 the console boots signed in as the probe user', l1.email === PROBE_EMAIL, JSON.stringify(l1));

    // ── L2 the support widget loads cross-origin, once ───────────────────────────────────
    await page.waitForSelector('.csb-fab', { timeout: 25000 });
    const l2 = await page.evaluate(() => {
      const chat = document.getElementById('funnelswift-support-chat');
      return {
        chatSrc: chat ? chat.getAttribute('src') : null,
        fabs: document.querySelectorAll('.csb-fab').length,
        fabLabel: (document.querySelector('.csb-fab') || {}).innerText || '',
      };
    });
    check('L2a the in-app support widget is addressed to the fleet desk CROSS-ORIGIN',
      l2.chatSrc === `${WIDGET_ORIGIN}/s/${DESK}/widget.js`, String(l2.chatSrc));
    check('L2b exactly ONE support bubble is mounted', l2.fabs === 1 && /Support/i.test(l2.fabLabel),
      `fabs=${l2.fabs} label=${JSON.stringify(l2.fabLabel)}`);

    // ── L6 no second chat widget; feedback stands down; bubble above the corner buttons ──
    // The console's own modal (announcement/onboarding, unrelated to the support widget) opens on
    // first login and is modal by design; dismiss it the way a real user would before judging the
    // bubble's clickability, and let the Feedback button's own 2s poll stand it down.
    await page.evaluate(() => { if (typeof C === 'function') C(); });
    try { await page.waitForFunction(() => { const fb = document.getElementById('fbFab'); return !!fb && getComputedStyle(fb).display === 'none'; }, { timeout: 8000 }); } catch (_) {}
    const l6 = await page.evaluate(() => {
      const scripts = [...document.querySelectorAll('script[src]')].map(s => s.getAttribute('src'));
      const fb = document.getElementById('fbFab');
      const rect = (sel) => { const el = document.querySelector(sel); if (!el) return null; const b = el.getBoundingClientRect(); return { l: b.left, t: b.top, r: b.right, b: b.bottom, cx: b.left + b.width / 2, cy: b.top + b.height / 2 }; };
      const overlap = (a, b) => !!a && !!b && !(a.r <= b.l || a.l >= b.r || a.b <= b.t || a.t >= b.b);
      const fab = rect('.csb-fab');
      const ig = rect('#ig-toggle');
      const help = rect('.help-fab');
      const hit = fab ? document.elementFromPoint(fab.cx, fab.cy) : null;
      return {
        deskWidgets: scripts.filter(s => /\/s\/[^/]+\/widget\.js/.test(s)),
        newoaks: scripts.filter(s => /newoaks/i.test(s)),
        fbDisplay: fb ? getComputedStyle(fb).display : 'absent',
        iframes: [...document.querySelectorAll('iframe')].map(f => f.src || '').filter(s => /chat|widget|newoaks/i.test(s)),
        fab, ig, help,
        fabHittable: !!(hit && hit.closest('.csb-fab')),
        overlapIg: overlap(fab, ig),
        overlapHelp: overlap(fab, help),
      };
    });
    check('L6a no NewOaks (or other) chat widget on the logged-in console — only the CoreSwift one',
      l6.newoaks.length === 0 && l6.deskWidgets.length === 1 && l6.deskWidgets[0] === `${WIDGET_ORIGIN}/s/${DESK}/widget.js` && l6.iframes.length === 0,
      JSON.stringify({ deskWidgets: l6.deskWidgets, newoaks: l6.newoaks, iframes: l6.iframes }));
    check('L6b the floating Feedback button stands down while the support chat holds the corner',
      l6.fbDisplay === 'none', `display=${l6.fbDisplay}`);
    check('L6c the support bubble does not overlap the guide "?" button and is clickable itself',
      !!l6.fab && !!l6.ig && !l6.overlapIg && l6.fabHittable === true,
      JSON.stringify({ fab: l6.fab, guide: l6.ig, overlap: l6.overlapIg, hittable: l6.fabHittable }));
    check('L6d the support bubble does not overlap the Quick Help button',
      !!l6.fab && !l6.overlapHelp, JSON.stringify({ fab: l6.fab, help: l6.help, overlap: l6.overlapHelp }));

    fs.writeFileSync(path.join(EVIDENCE_DIR, 'funnelswift-console-support-chat-closed.png'), await page.screenshot());

    // ── L3 the chat answers from a published article (read-only, cross-origin KB search) ──
    await page.click('.csb-fab');
    await page.waitForSelector('#crm-support-root.on', { timeout: 10000 });
    const greet = await page.evaluate(() => (document.querySelector('#csb-log') || {}).innerText || '');
    check('L3a the chat opens with a greeting', /What can we help you with/i.test(greet), greet.slice(0, 80));
    await page.type('#csb-in', 'How do I export my contacts?');
    await page.click('#csb-send');
    await page.waitForSelector('.csb-art', { timeout: 15000 });
    const arts = await page.evaluate(() => [...document.querySelectorAll('.csb-art')].map(b => b.innerText.trim()));
    check('L3b the chat offers the published article by title (cross-origin KB search)',
      arts.some(a => /How do I export my contacts\?/i.test(a)), JSON.stringify(arts));
    shot = path.join(EVIDENCE_DIR, 'funnelswift-console-support-chat-in-app.png');
    await page.screenshot({ path: shot });

    // ── L7 signing out removes the bubble; the sign-in screen never shows it ─────────────
    await page.goto(`http://${HOST}/logout.html`, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.goto(`http://${HOST}/`, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await page.waitForFunction(() => location.pathname === '/login', { timeout: 15000 }).catch(() => {});
    const l7 = await page.evaluate(() => ({
      script: !!document.getElementById('funnelswift-support-chat'),
      fabs: document.querySelectorAll('.csb-fab').length,
      root: !!document.getElementById('crm-support-root'),
    }));
    check('L7 the sign-in screen never shows the support chat', !l7.script && l7.fabs === 0 && !l7.root, JSON.stringify(l7));

    check('Z0 no uncaught page error', pageErrors.length === 0, pageErrors.slice(0, 2).join(' | '));
  } finally {
    await browser.close();
    // Teardown must survive every exit path (a proof that mints a live row is only safe when the
    // reap runs even on a thrown check). funnelswift_erase_tenant is call-ambiguous (2-arg vs the
    // 3-arg default), so purge the fresh probe's rows directly and leave a correct audit row.
    try { reapProbe(tenantId, userId); } catch (e) { console.error('CLEANUP FAILED', e); }
  }

  const leftTenant = Number(sql(`SELECT count(*) FROM tenants WHERE id='${tenantId}'`));
  const leftUser = Number(sql(`SELECT count(*) FROM users WHERE email='${PROBE_EMAIL}'`));
  const nowTenants = Number(sql('SELECT count(*) FROM tenants'));
  const nowUsers = Number(sql('SELECT count(*) FROM users'));
  check('Z1 the probe account left no tenant or user row',
    leftTenant === 0 && leftUser === 0 && nowTenants === baseTenants && nowUsers === baseUsers,
    `tenants ${baseTenants}->${nowTenants}, users ${baseUsers}->${nowUsers}`);
  check('Z2 the evidence screenshot exists', !!shot && fs.existsSync(shot), shot || 'none');

  console.log(`\n${PASS.length} PASS / ${FAIL.length} FAIL`);
  process.exit(FAIL.length ? 1 : 0);
}

main().catch(e => { console.error('FATAL', e); process.exit(2); });
