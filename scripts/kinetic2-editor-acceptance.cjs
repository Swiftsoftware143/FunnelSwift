#!/usr/bin/env node
// t_c491ba07 — the Kinetic 2 template editor, proved in real Chromium end to end.
//
// What this measures (not a compile, not an API call by hand):
//   1. the sidebar carries a "Kinetic 2 editor" entry and it opens /app#kinetic2;
//   2. the template picker is fed by GET /api/kinetic/catalog: 8 type tabs, 60 templates;
//   3. "Use this template" creates a Kinetic 2 card (POST /api/kinetic/cards) and the editor loads
//      the crate's OWN assets: /api/kinetic/assets/kinetic-editor.js, kinetic-editor.css,
//      kinetic-preview.js and kinetic-preview.wasm (all 200);
//   4. the live preview (wasm) shows the card, the section list is mounted, the heading form edits
//      the preview;
//   5. Save draft writes content_draft only; Publish writes content_v2 and clears the draft;
//      Save writes content_v2 + layout_version 2 + mirrors the title;
//   6. the "+ Add" picker adds a Call row through the crate's own pick form (wasm apply);
//   7. Change address sets the slug, and the card's PUBLIC link renders it
//      (200, x-kinetic-layout: 2, the edited name in the page).
// Probe workspace only (tenants.probe_harness = TAG, @example.invalid); deleted at the end.
//
// Run: node scripts/kinetic2-editor-acceptance.cjs [--origin https://app.funnelswift.net]

const puppeteer = require('/opt/swift/browser-run/node_modules/puppeteer');
const { execSync } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const TAG = 't_c491ba07-k2-editor';
const ENV_FILE = '/etc/swift/env/funnelswift.env';
const OUT = '/opt/swift/audits/kinetic2-editor-20270101';

const argOrigin = process.argv.indexOf('--origin');
const ORIGIN = argOrigin > -1 ? process.argv[argOrigin + 1] : 'https://app.funnelswift.net';

function envValue(name) {
  const line = fs.readFileSync(ENV_FILE, 'utf8').split('\n').find((l) => l.startsWith(name + '='));
  if (!line) throw new Error(name + ' missing from ' + ENV_FILE);
  return line.slice(name.length + 1).trim();
}
const DB = envValue('MIGRATION_DATABASE_URL') || envValue('DATABASE_URL');
// SQL goes over STDIN, not as a shell argument: the probe password hash is an argon2id PHC string
// and a double-quoted shell argument expands its `$argon2id$v=19$...` segments to nothing.
const psql = (sql) =>
  execSync(`psql ${JSON.stringify(DB)} -q -v ON_ERROR_STOP=1 -tA`, { input: sql }).toString().trim();
const q = (v) => "'" + String(v).replace(/'/g, "''") + "'";

const checks = [];
function ck(name, ok, detail = '') {
  checks.push({ check: name, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  — ' + detail : ''}`);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const stamp = crypto.randomBytes(4).toString('hex');
  const tenant = crypto.randomUUID();
  const user = crypto.randomUUID();
  const email = `probe-k2-${stamp}@example.invalid`;
  // A probe-only password (argon2id hash generated with the app's own parameters, see
  // /opt/swift/scripts/funnelswift-set-admin-pw.sh) so the proof never depends on an operator login.
  // Probe-only credential: a random password hashed with the app's own argon2id parameters (the
  // same hasher /opt/swift/scripts/funnelswift-set-admin-pw.sh uses), so the proof never depends
  // on an operator login.
  const password = 'K2probe-' + crypto.randomBytes(6).toString('hex');
  const passwordHash = execSync(
    `/root/.hermes/bin/uv run --quiet --with argon2-cffi python3 - ${JSON.stringify(password)} <<'PY'\n` +
      'import sys\nfrom argon2 import PasswordHasher, Type\n' +
      'ph = PasswordHasher(time_cost=2, memory_cost=19456, parallelism=1, hash_len=32, salt_len=16, type=Type.ID)\n' +
      'sys.stdout.write(ph.hash(sys.argv[1]))\nPY',
    { shell: '/bin/bash', stdio: ['ignore', 'pipe', 'ignore'] }
  ).toString().trim();
  if (!/^\$argon2id\$v=19\$m=19456,t=2,p=1\$/.test(passwordHash)) throw new Error('argon2 hash generation failed: ' + passwordHash.slice(0, 40));
  const username = `probe-k2-${stamp}`;
  const cardSlug = `probe-k2-card-${stamp}`;
  const title = `Probe K2 ${stamp}`;
  let url = '';
  let browser = null;
  const report = { tag: TAG, origin: ORIGIN, stamp, tenant, username, checks, resources: [] };

  try {
    // ── fixture: a probe workspace on the free Kinetic plan with its own username ──
    psql(
      `INSERT INTO tenants (id, name, slug, email, status, probe_harness) VALUES (` +
        `${q(tenant)}, ${q('K2 editor proof ' + stamp)}, ${q(username)}, ${q(email)}, 'active', ${q(TAG)});`
    );
    psql(
      `INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active) VALUES (` +
        `${q(user)}, ${q(tenant)}, ${q(email)}, ${q(passwordHash)}, ` +
        `'K2 editor proof', 'user', true);`
    );
    psql(
      `INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status) VALUES (` +
        `gen_random_uuid(), ${q(tenant)}, (SELECT id FROM plans WHERE slug = 'kinetic-free'), 'active');`
    );
    psql(
      `INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES (gen_random_uuid(), ${q(tenant)}, 'subdomain', ${q(JSON.stringify(username))}::jsonb);`
    );

    browser = await puppeteer.launch({
      headless: true,
      executablePath: process.env.FS_CHROME || '/usr/bin/chromium',
      args: ['--no-sandbox', '--disable-dev-shm-usage', '--disable-gpu'],
    });
    const page = await browser.newPage();
    await page.setViewport({ width: 1500, height: 1100 });
    const pageErrors = [];
    page.on('pageerror', (e) => pageErrors.push(String(e && e.message ? e.message : e).slice(0, 300)));
    const failedReq = [];
    page.on('requestfailed', (r) => {
      if (/\/api\/kinetic/.test(r.url())) failedReq.push(r.url().slice(0, 200));
    });
    page.on('response', (r) => {
      if (r.status() >= 400 && /\/api\/kinetic/.test(r.url())) failedReq.push(r.status() + ' ' + r.url().slice(0, 200));
    });

    // ── 0. sign in through the real login form ────────────────────────────────────────────────
    await page.goto(ORIGIN + '/login', { waitUntil: 'networkidle2', timeout: 60000 });
    await page.type('#e', email);
    await page.type('#p', password);
    await Promise.all([
      page.waitForNavigation({ waitUntil: 'networkidle2', timeout: 60000 }).catch(() => {}),
      page.click('#b'),
    ]);
    await page.waitForFunction(() => !!localStorage.getItem('ws_fs_token'), { timeout: 30000 });
    await page.waitForSelector('#sidebar', { timeout: 30000 });
    ck('signed in through the served /login form', true, 'ws_fs_token stored');

    // ── 1. the sidebar link + the screen it opens ─────────────────────────────────────────────
    await page.waitForFunction(
      () => [...document.querySelectorAll('#sidebar a')].some((a) => a.getAttribute('href') === '/app/kinetic2'),
      { timeout: 30000 }
    );
    const navLink = await page.evaluate(() => {
      const a = [...document.querySelectorAll('#sidebar a')].find((x) => x.getAttribute('href') === '/app/kinetic2');
      return a ? a.textContent.trim() : '';
    });
    ck('sidebar carries the Kinetic 2 editor entry', /Kinetic 2 editor/i.test(navLink), navLink);

    // ── 2. open the screen: template picker fed by GET /api/kinetic/catalog ──────────────────
    await page.evaluate(() => {
      const a = [...document.querySelectorAll('#sidebar a')].find((x) => x.getAttribute('href') === '/app/kinetic2');
      a.click();
    });
    await page.waitForFunction(() => document.querySelectorAll('#k2-home .k2-tab').length > 0, { timeout: 30000 });
    const picker = await page.evaluate(() => ({
      types: document.querySelectorAll('#k2-home .k2-tab').length,
      tiles: document.querySelectorAll('#k2-home .k2-tpl').length,
      catalogCount: window.K2HomeCount || 0,
      heading: document.getElementById('pt') ? document.getElementById('pt').textContent : '',
    }));
    report.picker = picker;
    ck('the template picker shows the 8 card types from GET /api/kinetic/catalog', picker.types === 8, JSON.stringify(picker));
    ck('the catalog serves 60 templates and the picker lists the selected type', picker.catalogCount === 60 && picker.tiles > 0, `templates=${picker.catalogCount} tiles=${picker.tiles}`);
    await page.screenshot({ path: path.join(OUT, 'k2-template-picker.png'), fullPage: false });

    // ── 3. create a card from the Executive template (POST /api/kinetic/cards) ───────────────
    await page.evaluate(() => {
      const b = document.querySelector('#k2-home button[data-tpl="biz_executive"]');
      if (!b) throw new Error('biz_executive template tile missing');
      b.click();
    });
    await page.waitForSelector('#k2-new-title', { timeout: 20000 });
    await page.type('#k2-new-title', title);
    await page.evaluate(() => document.getElementById('k2-new-create').click());
    await page.waitForSelector('#k2-prev', { timeout: 40000 });
    await page.waitForFunction(
      () => {
        const f = document.getElementById('k2-prev');
        return f && (f.getAttribute('srcdoc') || '').indexOf(window.K2TITLEPROBE || 'kc-head') >= 0;
      },
      { timeout: 30000 }
    ).catch(() => {});
    const created = JSON.parse(
      psql(`SELECT json_build_object('id', id, 'slug', slug, 'template_type', template_type, 'layout_version', layout_version, ` +
        `'is_active', is_active, 'title', title, 'template', content_v2->>'template', 'name', content_v2->'header'->>'name')::text ` +
        `FROM kinetic_cards WHERE tenant_id = ${q(tenant)} AND content_v2 IS NOT NULL;`)
    );
    report.created = created;
    ck('the console created a Kinetic 2 card row (content_v2 + layout_version 2)', created && created.layout_version === 2 && created.template === 'biz_executive' && created.name === title, JSON.stringify(created));

    // ── 4. the editor loaded the crate's own assets ──────────────────────────────────────────
    const resources = await page.evaluate(() => performance.getEntriesByType('resource').map((e) => e.name));
    report.resources = resources.filter((n) => /\/api\/kinetic\/assets\//.test(n));
    const loaded = (name) => report.resources.some((n) => n.indexOf(name) >= 0);
    ck('the editor loaded the crate assets (kinetic-editor.js/.css, kinetic-preview.js/.wasm)',
      loaded('kinetic-editor.js') && loaded('kinetic-editor.css') && loaded('kinetic-preview.js') && loaded('kinetic-preview.wasm'),
      report.resources.map((n) => n.split('/').pop()).join(', '));
    const mounted = await page.evaluate(() => ({
      sections: document.querySelectorAll('#k2-sections .ked-item').length,
      addBtn: !!document.querySelector('#k2-sections .ked-plus'),
      previewHasName: ((document.getElementById('k2-prev') || {}).getAttribute ? document.getElementById('k2-prev').getAttribute('srcdoc') : '').indexOf('') >= 0,
      doc: document.getElementById('k2-prev') ? document.getElementById('k2-prev').getAttribute('srcdoc').length : 0,
    }));
    report.mounted = mounted;
    ck('the section list is mounted from the crate editor JS and the wasm preview rendered the page', mounted.sections > 0 && mounted.addBtn && mounted.doc > 5000, JSON.stringify(mounted));
    await page.screenshot({ path: path.join(OUT, 'k2-editor-open.png'), fullPage: false });

    // ── 5. edit the heading: the live preview follows ────────────────────────────────────────
    const draftName = `${title} Draft`;
    await page.evaluate((v) => {
      const i = document.getElementById('k2-f-name');
      i.value = v;
      i.dispatchEvent(new Event('input', { bubbles: true }));
    }, draftName);
    await sleep(700);
    const previewHasDraft = await page.evaluate((v) => (document.getElementById('k2-prev').getAttribute('srcdoc') || '').indexOf(v) >= 0, draftName);
    ck('editing the heading updates the live wasm preview', previewHasDraft, draftName);

    // ── 6. Save draft → content_draft only ───────────────────────────────────────────────────
    await page.evaluate(() => document.getElementById('k2-btn-draft').click());
    await page.waitForFunction(() => /draft saved/i.test((document.getElementById('k2-msg') || {}).textContent || ''), { timeout: 20000 });
    const afterDraft = JSON.parse(
      psql(`SELECT json_build_object('draft', content_draft->'header'->>'name', 'live', content_v2->'header'->>'name')::text FROM kinetic_cards WHERE id = ${q(created.id)};`)
    );
    report.afterDraft = afterDraft;
    ck('Save draft writes content_draft and leaves the live content_v2 alone', afterDraft.draft === draftName && afterDraft.live === title, JSON.stringify(afterDraft));

    // ── 7. Publish → content_v2 = draft, draft cleared ───────────────────────────────────────
    await page.evaluate(() => document.getElementById('k2-btn-publish').click());
    await page.waitForFunction(() => /published\./i.test((document.getElementById('k2-msg') || {}).textContent || ''), { timeout: 20000 });
    const afterPublish = JSON.parse(
      psql(`SELECT json_build_object('live', content_v2->'header'->>'name', 'draft_null', content_draft IS NULL)::text FROM kinetic_cards WHERE id = ${q(created.id)};`)
    );
    report.afterPublish = afterPublish;
    ck('Publish sends the draft live and clears the draft', afterPublish.live === draftName && afterPublish.draft_null === true, JSON.stringify(afterPublish));

    // ── 8. + Add picker (crate editor + wasm apply): add a Directions row ────────────────────
    // (The Executive template already carries a Call row, and the checker refuses a duplicate
    // contact row — so the proof adds a kind the template does not have.)
    await page.evaluate(() => {
      const b = document.querySelector('#k2-sections .ked-add .ked-plus');
      if (b) b.click();
    });
    await sleep(300);
    const pickerMenu = await page.evaluate(() => [...document.querySelectorAll('#k2-sections .ked-pick')].map((b) => (b.getAttribute('aria-label') || b.textContent || '').trim()));
    report.pickerMenu = pickerMenu;
    const picked = await page.evaluate(() => {
      const btn = [...document.querySelectorAll('#k2-sections .ked-pick')].find((b) => /Add Directions/i.test(b.getAttribute('aria-label') || b.textContent || ''));
      if (btn && btn.className.indexOf('is-off') < 0) { btn.click(); return true; }
      return false;
    });
    ck('the crate picker menu offers "Add Directions"', picked, pickerMenu.length + ' items');
    await page.waitForSelector('#k2-edit form input[name="value"]', { timeout: 15000 });
    const mapLink = 'https://www.google.com/maps/search/?api=1&query=Orlando+FL';
    await page.evaluate((link) => {
      const form = document.querySelector('#k2-edit form');
      const i = form.querySelector('input[name="value"]');
      i.value = link;
      i.dispatchEvent(new Event('input', { bubbles: true }));
      form.querySelector('button[type="submit"]').click();
    }, mapLink);
    await sleep(700);
    // The pick goes into the editor's working copy (it is saved at step 9); read the wasm-backed
    // working copy + the live preview, and the DB row is asserted after Save.
    const afterAdd = await page.evaluate(() => {
      const c = (window.K2S && window.K2S.content) || {};
      const rows = c.contacts || [];
      return {
        contacts: rows,
        directions: rows.some((x) => x.kind === 'directions' && String(x.value || '').indexOf('google.com/maps') >= 0),
        previewDir: /Directions/.test(document.getElementById('k2-prev').getAttribute('srcdoc') || ''),
        problems: (document.getElementById('k2-problems') || {}).innerText || '',
      };
    });
    report.afterAdd = afterAdd;
    ck('the picker added a Directions row through wasm apply and the preview shows it', afterAdd.directions && afterAdd.previewDir && !afterAdd.problems, JSON.stringify(afterAdd.contacts));

    // ── 9. Save → content_v2 live + layout_version 2 + title mirrored ────────────────────────
    const liveName = `${title} Live`;
    await page.evaluate((v) => {
      const i = document.getElementById('k2-f-name');
      i.value = v;
      i.dispatchEvent(new Event('input', { bubbles: true }));
    }, liveName);
    await sleep(600);
    await page.evaluate(() => document.getElementById('k2-btn-save').click());
    await page.waitForFunction(() => /saved\./i.test((document.getElementById('k2-msg') || {}).textContent || ''), { timeout: 20000 });
    const afterSave = JSON.parse(
      psql(`SELECT json_build_object('live', content_v2->'header'->>'name', 'title', title, 'layout_version', layout_version, ` +
        `'has_directions', EXISTS (SELECT 1 FROM jsonb_array_elements(content_v2->'contacts') c WHERE c->>'kind' = 'directions'))::text ` +
        `FROM kinetic_cards WHERE id = ${q(created.id)};`)
    );
    report.afterSave = afterSave;
    ck('Save writes content_v2 (incl. the picked row), keeps layout_version 2 and mirrors the title column',
      afterSave.live === liveName && afterSave.title === liveName && afterSave.layout_version === 2 && afterSave.has_directions === true,
      JSON.stringify(afterSave));

    // ── 10. Change address → PUT slug ────────────────────────────────────────────────────────
    await page.evaluate((s) => {
      const i = document.getElementById('k2-slug');
      i.value = s;
      document.getElementById('k2-slug-btn').click();
    }, cardSlug);
    await page.waitForFunction(() => /address changed/i.test((document.getElementById('k2-msg') || {}).textContent || ''), { timeout: 20000 });
    url = await page.evaluate(() => (document.getElementById('k2-pub') || {}).href || '');
    report.url = url;
    ck('Change address saves the slug and the public link points at it', url === `https://kntcrd.com/${username}/${cardSlug}`, url);
    await page.screenshot({ path: path.join(OUT, 'k2-editor-saved.png'), fullPage: false });

    // ── 11. the public link renders the v2 card ──────────────────────────────────────────────
    const res = await fetch(url, { redirect: 'follow' });
    const body = await res.text();
    report.public = { status: res.status, layout: res.headers.get('x-kinetic-layout'), bytes: body.length };
    ck('the public link answers 200 as a Kinetic 2 page (x-kinetic-layout: 2)', res.status === 200 && res.headers.get('x-kinetic-layout') === '2', JSON.stringify(report.public));
    ck('the public page shows the edited name and the added Directions row', body.indexOf(liveName) >= 0 && body.indexOf('Directions') >= 0 && body.indexOf('kc-head') >= 0, `name=${body.indexOf(liveName) >= 0} directions=${body.indexOf('Directions') >= 0}`);

    // ── 12. guides: served user guide + inline help entries ──────────────────────────────────
    const g = await fetch('https://funnelswift.net/guide.html').then((r) => r.text());
    ck('the served user guide has the Kinetic 2 editor section', g.indexOf('id="kinetic2"') >= 0 && g.indexOf('Kinetic 2 editor') >= 0, 'guide.html');
    const help = await page.evaluate(() => ({
      page: !!(window.appGuidePages || {}).kinetic2,
      inline: !!(window.helpContent || {}).kinetic2,
      ti: (window.TI || {}).kinetic2 || '',
    }));
    report.help = help;
    ck('inline help / guide entries exist for the Kinetic 2 screen', help.page && help.inline && /Kinetic 2/.test(help.ti), JSON.stringify(help));

    report.pageErrors = pageErrors;
    report.failedRequests = failedReq;
    ck('no failing /api/kinetic request and no page error during the run', failedReq.length === 0 && pageErrors.length === 0, JSON.stringify({ failedReq, pageErrors }));
  } catch (error) {
    ck('proof ran to completion', false, error && error.message ? error.message.slice(0, 300) : String(error));
    report.error = String(error && error.stack ? error.stack : error).slice(0, 3000);
    try { await page.screenshot({ path: path.join(OUT, 'k2-error.png'), fullPage: false }); } catch (e) {}
  } finally {
    if (browser) await browser.close().catch(() => {});
    try {
      psql(`DELETE FROM tenants WHERE id = ${q(tenant)} AND probe_harness = ${q(TAG)};`);
      const left = psql(
        `SELECT count(*) FROM tenants WHERE id = ${q(tenant)} OR probe_harness = ${q(TAG)};`
      );
      ck('probe workspace (and its card, user, settings) removed', left === '0', `tenants left=${left}`);
    } catch (e) {
      ck('probe workspace removed', false, String(e.message || e).slice(0, 200));
    }
    const ok = checks.every((c) => c.ok);
    report.ok = ok;
    report.passed = checks.filter((c) => c.ok).length;
    report.failed = checks.filter((c) => !c.ok).length;
    fs.writeFileSync(path.join(OUT, 'report.json'), JSON.stringify(report, null, 2));
    console.log(`\n${ok ? 'ALL CHECKS PASSED' : 'CHECKS FAILED'} (${report.passed}/${checks.length}) — report ${path.join(OUT, 'report.json')}`);
    process.exit(ok ? 0 : 1);
  }
})();
