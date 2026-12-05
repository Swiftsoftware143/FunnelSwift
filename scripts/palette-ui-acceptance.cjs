#!/usr/bin/env node
// t_7c994230 — the kinetic card palette's FOURTH door, proved in real Chromium.
//
// The card carried a wrong diagnosis: it said the palette UI lived in a module called
// `card-scheme.js` that the shell never requested. There is no such file and never was — the
// palette builder is part of `www-app/modules/cards.js`, which the shell loads as
// `cards.min.js` on every console page. What had actually been stale was the SERVED copy of that
// module under /opt/swift/nginx/www-app/funnelswift/modules (nginx serves the console; the binary
// does not), so the editor on the live host had no palette until the served copy was synced.
//
// This proof therefore asserts the real gate, not a filename:
//   1. the served shell's resource list contains the module that carries the palette
//      (/modules/cards.min.js) AND the palette functions are live in the page;
//   2. the card editor's Look & Feel tab SHOWS the palette box (Scheme select, Base Colour,
//      Apply scheme) in a logged-in browser;
//   3. pressing Apply scheme SAVES through POST /api/v1/kinetic/cards/:id/palette and the row in
//      `kinetic_cards` holds exactly the values the form received (no cosmetic control);
//   4. the inline guide entry for the Kinetic Cards screen names the colour scheme and the MCP
//      tool, and it is rendered by the served widget.
//
// A probe workspace (tenants.probe_harness = TAG, email @example.invalid) is created for the run
// and deleted at the end, so no real workspace is touched.
//
// Run: node scripts/palette-ui-acceptance.cjs [--origin https://app.funnelswift.net]

const puppeteer = require('/opt/swift/browser-run/node_modules/puppeteer');
const { execSync } = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');

const TAG = 't_7c994230-palette-ui';
const ENV_FILE = '/etc/swift/env/funnelswift.env';
const ADMIN_PW_FILE = '/root/.swift_admin_pw';
const OUT = '/opt/swift/audits/kinetic-palette-ui-20261205';

const argOrigin = process.argv.indexOf('--origin');
const ORIGIN = argOrigin > -1 ? process.argv[argOrigin + 1] : 'https://app.funnelswift.net';

function envValue(name) {
  const line = fs.readFileSync(ENV_FILE, 'utf8').split('\n').find((l) => l.startsWith(name + '='));
  if (!line) throw new Error(name + ' missing from ' + ENV_FILE);
  return line.slice(name.length + 1).trim();
}
const DB = envValue('DATABASE_URL');

const psql = (sql) =>
  execSync(`psql ${JSON.stringify(DB)} -q -v ON_ERROR_STOP=1 -tAc ${JSON.stringify(sql)}`).toString().trim();
const q = (v) => "'" + String(v).replace(/'/g, "''") + "'";

const checks = [];
function ck(name, ok, detail = '') {
  checks.push({ check: name, ok: !!ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? '  — ' + detail : ''}`);
}

(async () => {
  fs.mkdirSync(OUT, { recursive: true });
  const stamp = crypto.randomBytes(4).toString('hex');
  const tenant = crypto.randomUUID();
  const user = crypto.randomUUID();
  const card = crypto.randomUUID();
  const email = `probe-palette-ui-${stamp}@example.invalid`;
  const password = fs.readFileSync(ADMIN_PW_FILE, 'utf8').trim();
  const slug = `probe-palette-ui-${stamp}`;
  let browser = null;

  const report = { tag: TAG, origin: ORIGIN, stamp, tenant, card, checks, resources: [], fields: {}, row: {} };

  try {
    // ── fixture: a probe workspace whose login is the operator password (hash copied), one card ──
    psql(
      `INSERT INTO tenants (id, name, slug, email, status, probe_harness) VALUES ` +
        `(${q(tenant)}, ${q('Palette UI proof ' + stamp)}, ${q(slug)}, ${q(email)}, 'active', ${q(TAG)});`
    );
    psql(
      `INSERT INTO users (id, tenant_id, email, password_hash, name, role, is_active) VALUES (` +
        `${q(user)}, ${q(tenant)}, ${q(email)}, ` +
        `(SELECT password_hash FROM users WHERE lower(email) = 'swiftsoftware143@yahoo.com' LIMIT 1), ` +
        `'Palette UI proof', 'user', true);`
    );
    psql(
      `INSERT INTO tenant_plan_subscriptions (id, tenant_id, plan_id, status) VALUES ` +
        `(gen_random_uuid(), ${q(tenant)}, (SELECT id FROM plans WHERE slug = 'kinetic-free'), 'active');`
    );
    psql(
      `INSERT INTO kinetic_cards (id, user_id, tenant_id, slug, title, bg_color, accent_color, text_color) VALUES (` +
        `${q(card)}, ${q(user)}, ${q(tenant)}, ${q('proof-ui-' + stamp)}, 'Palette UI proof', '#0f172a', '#8b5cf6', '#ffffff');`
    );

    browser = await puppeteer.launch({
      headless: true,
      executablePath: process.env.FS_CHROME || '/usr/bin/chromium',
      args: ['--no-sandbox', '--disable-dev-shm-usage', '--disable-gpu'],
    });
    const page = await browser.newPage();
    await page.setViewport({ width: 1500, height: 1100 });
    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors = (report.consoleErrors || []).concat([m.text().slice(0, 200)]);
    });

    // ── 0. the real login form ────────────────────────────────────────────────────────────────
    await page.goto(ORIGIN + '/login', { waitUntil: 'networkidle2', timeout: 60000 });
    await page.type('#e', email);
    await page.type('#p', password);
    await Promise.all([
      page.waitForNavigation({ waitUntil: 'networkidle2', timeout: 60000 }).catch(() => {}),
      page.click('#b'),
    ]);
    await page.waitForFunction(() => !!localStorage.getItem('ws_fs_token'), { timeout: 30000 });
    ck('signed in through the served /login form', true, 'ws_fs_token stored on ' + ORIGIN);
    await page.waitForSelector('#sidebar', { timeout: 30000 });

    // ── 1. the shell's own resource list carries the palette module ───────────────────────────
    const resources = await page.evaluate(() =>
      performance.getEntriesByType('resource').map((e) => e.name).filter((n) => /\/modules\/|\.js(\?|$)/.test(n))
    );
    report.resources = resources;
    const modules = resources.filter((n) => n.includes('/modules/'));
    const paletteModule = modules.find((n) => /\/modules\/cards(\.min)?\.js/.test(n));
    ck(
      'resource list contains /modules/cards.min.js (the module that carries the palette UI)',
      !!paletteModule,
      `${modules.length} modules requested: ${modules.map((n) => n.split('/').pop()).join(', ')}`
    );
    const live = await page.evaluate(() => ({
      derive: typeof window.kcDeriveScheme,
      apply: typeof window.KCApplyScheme,
      contrast: typeof window.KCContrast,
    }));
    ck(
      'the palette code is live in the page (kcDeriveScheme + KCApplyScheme + KCContrast)',
      live.derive === 'function' && live.apply === 'function' && live.contrast === 'function',
      JSON.stringify(live)
    );

    // ── 2. the card editor SHOWS the palette box in the Look & Feel tab ──────────────────────
    await page.evaluate(() => window.S && window.S('cards'));
    await page.waitForFunction(
      () => [...document.querySelectorAll('#ct button')].some((b) => b.textContent.trim() === 'Edit'),
      { timeout: 30000 }
    );
    await page.evaluate(() => {
      [...document.querySelectorAll('#ct button')].find((b) => b.textContent.trim() === 'Edit').click();
    });
    await page.waitForFunction(() => document.getElementById('mt') && document.getElementById('mt').textContent === 'Edit Card', { timeout: 20000 });
    await page.evaluate(() => {
      const tab = [...document.querySelectorAll('#mb span')].find((s) => s.textContent.trim() === 'Look & Feel');
      tab.click();
    });
    const box = await page.evaluate(() => {
      const vis = (el) => {
        if (!el) return null;
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        return { w: Math.round(r.width), h: Math.round(r.height), display: cs.display, visibility: cs.visibility };
      };
      const btn = [...document.querySelectorAll('#mb button')].find((b) => b.textContent.trim() === 'Apply scheme');
      return {
        cardId: window.__mcCardId || '',
        scheme: vis(document.getElementById('mc-scheme')),
        base: vis(document.getElementById('mc-base')),
        applyButton: vis(btn),
        tabVisible: (() => {
          const pane = document.getElementById('mc-scheme');
          return !!pane && pane.closest('.mc-tab-pane').style.display !== 'none';
        })(),
      };
    });
    report.box = box;
    const visible = (v) => !!v && v.w > 0 && v.h > 0 && v.display !== 'none' && v.visibility !== 'hidden';
    ck('editor opened for the probe card', box.cardId === card, `__mcCardId=${box.cardId}`);
    ck(
      'Look & Feel tab shows the palette box (Scheme select, Base Colour, Apply scheme)',
      visible(box.scheme) && visible(box.base) && visible(box.applyButton) && box.tabVisible,
      JSON.stringify(box)
    );

    await page.screenshot({ path: path.join(OUT, 'palette-box-visible.png'), fullPage: false });

    // ── 3. pressing Apply scheme SAVES through the endpoint and the row holds those values ───
    await page.select('#mc-scheme', 'monochromatic');
    await page.evaluate(() => {
      const b = document.getElementById('mc-base');
      b.value = '#0ea5e9';
      b.dispatchEvent(new Event('input', { bubbles: true }));
      b.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await page.evaluate(() => {
      [...document.querySelectorAll('#mb button')].find((b) => b.textContent.trim() === 'Apply scheme').click();
    });
    await page.waitForFunction(
      () => {
        const m = document.getElementById('mm');
        return m && /saved/i.test(m.textContent);
      },
      { timeout: 30000 }
    );
    const msg = await page.evaluate(() => document.getElementById('mm').textContent);
    ck('Apply scheme answered "saved" with the contrast figures', /saved/i.test(msg), msg.slice(0, 160));
    report.message = msg;

    const fields = await page.evaluate(() => ({
      bg_color: document.getElementById('mc-bg').value,
      accent_color: document.getElementById('mc-accent').value,
      text_color: document.getElementById('mc-tc').value,
      button_bg_color: document.getElementById('mc-bbg').value,
      button_text_color: document.getElementById('mc-btc').value,
      gradient_from: document.getElementById('mc-grad-from').value,
      gradient_to: document.getElementById('mc-grad-to').value,
    }));
    report.fields = fields;
    const row = JSON.parse(
      psql(
        `SELECT json_build_object('bg_color', bg_color, 'accent_color', accent_color, 'text_color', text_color, ` +
          `'button_bg_color', button_bg_color, 'button_text_color', button_text_color, ` +
          `'gradient_from', gradient_from, 'gradient_to', gradient_to, 'scheme', scheme, 'base_color', base_color)::text ` +
          `FROM kinetic_cards WHERE id = ${q(card)};`
      )
    );
    report.row = row;
    const keys = Object.keys(fields);
    const same = keys.every((k) => String(row[k] || '').toLowerCase() === String(fields[k] || '').toLowerCase());
    ck('the SAVED row holds exactly the five colours the form shows', same, JSON.stringify(row));
    ck(
      'the palette actually moved the card off its seeded colours (no cosmetic control)',
      row.bg_color.toLowerCase() !== '#0f172a' && !!row.scheme,
      `scheme=${row.scheme} base=${row.base_color} bg ${'#0f172a'} -> ${row.bg_color}`
    );
    await page.screenshot({ path: path.join(OUT, 'palette-applied.png'), fullPage: false });

    // ── 4. the inline guide entry on the cards screen names the scheme AND the MCP tool ──────
    const guide = await page.evaluate(() => {
      const entry = (window.appGuidePages || {}).cards || null;
      const desc = entry ? entry.desc : '';
      return {
        hasEntry: !!entry,
        namesScheme: /colour scheme/i.test(desc),
        namesApply: /apply scheme/i.test(desc),
        namesMcp: /apply_card_palette/.test(desc),
      };
    });
    const widget = await (async () => {
      const toggle = await page.$('#ig-toggle');
      if (!toggle) return { rendered: false };
      // the modal covers the page; close it first so the widget is clickable
      await page.evaluate(() => {
        const m = document.getElementById('mod');
        if (m) m.classList.remove('sh');
      });
      await toggle.click();
      await new Promise((r) => setTimeout(r, 400));
      const text = await page.evaluate(() => {
        const d = document.getElementById('ig-desc');
        return d ? d.textContent : '';
      });
      return { rendered: true, text };
    })();
    report.guide = { ...guide, widget };
    ck(
      'inline guide entry on the cards screen names the colour scheme, Apply scheme and apply_card_palette',
      guide.hasEntry && guide.namesScheme && guide.namesApply && guide.namesMcp,
      JSON.stringify(guide)
    );
    ck(
      'the served inline-guide widget RENDERS that entry',
      widget.rendered && /colour scheme/i.test(widget.text || ''),
      (widget.text || '').slice(0, 120)
    );
    if (widget.rendered) await page.screenshot({ path: path.join(OUT, 'inline-guide.png'), fullPage: false });
  } catch (error) {
    ck('proof ran to completion', false, error && error.message ? error.message.slice(0, 300) : String(error));
    report.error = String(error && error.stack ? error.stack : error).slice(0, 2000);
  } finally {
    if (browser) await browser.close().catch(() => {});
    try {
      // probe rows only: tenant cascade removes users, subscriptions, cards
      psql(`DELETE FROM tenants WHERE id = ${q(tenant)} AND probe_harness = ${q(TAG)};`);
      const left = psql(
        `SELECT count(*) FROM tenants WHERE (id = ${q(tenant)} OR probe_harness = ${q(TAG)}) ` +
          `OR EXISTS (SELECT 1 FROM kinetic_cards k WHERE k.id = ${q(card)}) OR EXISTS (SELECT 1 FROM users u WHERE u.id = ${q(user)});`
      );
      ck('probe workspace and card removed', left === '0', `rows left=${left}`);
    } catch (e) {
      ck('probe workspace and card removed', false, String(e.message || e).slice(0, 200));
    }
    const ok = checks.every((c) => c.ok);
    report.ok = ok;
    fs.writeFileSync(path.join(OUT, 'report.json'), JSON.stringify(report, null, 2));
    console.log(`\n${ok ? 'ALL CHECKS PASSED' : 'CHECKS FAILED'} — report ${path.join(OUT, 'report.json')}`);
    process.exit(ok ? 0 : 1);
  }
})();
