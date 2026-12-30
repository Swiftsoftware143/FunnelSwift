/* view-switch widget: My Workspace / Admin toggle + grouped sidebar menu.
 * Usage:
 *   <link rel="stylesheet" href="/api/view-switch/assets/view-switch.css">
 *   <aside id="sidebar"></aside> <div id="vs-banner"></div>
 *   <script src="/api/view-switch/assets/view-switch.js"></script>
 *   <script>ViewSwitch.mount(document.getElementById('sidebar'), {
 *     banner: document.getElementById('vs-banner'),   // optional
 *     match: 'path',            // 'path' (default) or 'hash' for hash-routed apps
 *     onNavigate: null,         // optional (href, event) => handled? ; return true to stop the default link
 *     onUnview: null            // optional () => {} for the "Switch back" button when viewing an account
 *   });</script>
 * Data comes from GET {base}/nav; switching posts to {base}/mode and then opens the new home.
 */
(function () {
  'use strict';
  var ICON = {
    home: 'M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z',
    inbox: 'M3 13h5l1.5 3h5L16 13h5M5 5h14l2 8v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6z',
    funnel: 'M3 4h18l-7 8.5V20l-4-2v-5.5z',
    card: 'M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM14.5 10h4M14.5 13.5h3M6 16c.8-1.4 1.8-2 3-2s2.2.6 3 2',
    form: 'M6 3h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8 8h8M8 12h8M8 16h5',
    scan: 'M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3M7 12h10',
    users: 'M9 11.2A3.2 3.2 0 1 0 9 4.8a3.2 3.2 0 0 0 0 6.4zM3.5 19c.8-3 3-4.6 5.5-4.6S13.7 16 14.5 19M16 5.2a3 3 0 0 1 0 5.6M17.5 14.6c1.6.6 2.6 2 3 4.4',
    tag: 'M3 12V4a1 1 0 0 1 1-1h8l9 9-9 9z',
    mega: 'M3 10v4a1 1 0 0 0 1 1h2l4 4V5L6 9H4a1 1 0 0 0-1 1zM14 8.5a4 4 0 0 1 0 7',
    link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
    box: 'M3.5 7.5 12 3l8.5 4.5v9L12 21l-8.5-4.5zM3.5 7.5 12 12l8.5-4.5M12 12v9',
    book: 'M4 5a2 2 0 0 1 2-2h13v15H6a2 2 0 0 0-2 2zM4 20a2 2 0 0 0 2 2h13v-4',
    shield: 'M12 3 4.5 6v6c0 4.5 3.2 7.8 7.5 9 4.3-1.2 7.5-4.5 7.5-9V6zM9 12l2 2 4-4',
    layers: 'm12 3 9 5-9 5-9-5zM3 13l9 5 9-5',
    plug: 'M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0zM12 17v4',
    credit: 'M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM3 10h18M7 15h4',
    cog: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19 12h2M3 12h2M12 3v2M12 19v2M17 7l1.4-1.4M5.6 18.4 7 17M17 17l1.4 1.4M5.6 5.6 7 7',
    help: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM9.5 9.3a2.6 2.6 0 0 1 5 .9c0 1.7-2.5 2.2-2.5 3.8M12 17.2v.1',
    chart: 'M4 20V4M4 20h16M7 15l4-4 3 3 5-6',
    pulse: 'M3 12h4l2-6 4 12 2-6h6',
    building: 'M5 3h9a1 1 0 0 1 1 1v17H4V4a1 1 0 0 1 1-1zM15 9h4a1 1 0 0 1 1 1v11M8 7h3M8 11h3M8 15h3',
    gift: 'M4 8h16a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1zM5 13v7h14v-7M12 8v12',
    mail: 'M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM4 7l8 6 8-6',
    lock: 'M6.5 10.5h11a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2zM8 10.5V7.5a4 4 0 0 1 8 0v3',
    chat: 'M4 5h16v11H9l-5 4z',
    log: 'M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7',
    grid: 'M4 4h6.5v6.5H4zM13.5 4H20v6.5h-6.5zM4 13.5h6.5V20H4zM13.5 13.5H20V20h-6.5z',
    key: 'M14 10a4 4 0 1 0-3.5 4L13 16.5h2v2h2v2h3v-3l-6.5-6.5',
    bot: 'M6 8h12a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM12 4v4M9 13h.01M15 13h.01',
    chev: 'm6 9 6 6 6-6',
    plus: 'M12 5v14M5 12h14',
    dot: 'M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2z'
  };
  function icon(name, cls) {
    var d = ICON[name] || ICON.dot;
    return '<svg class="' + (cls || 'vs-i') + '" viewBox="0 0 24 24" aria-hidden="true"><path d="' + d + '"/></svg>';
  }
  function esc(s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }
  function safeHref(h) {
    h = String(h || '');
    return /^(\/|#|https:\/\/)/.test(h) && !/^\/\//.test(h) ? h : '#';
  }

  function mount(el, opts) {
    opts = opts || {};
    var base = (opts.base || '/api/view-switch').replace(/\/$/, '');
    var data = null;
    var store = (function () { try { return window.localStorage; } catch (e) { return null; } })();
    var key = 'vs-closed:' + base;
    var closed = {};
    try { closed = JSON.parse((store && store.getItem(key)) || '{}'); } catch (e) { closed = {}; }
    var helpOpen = false;
    var scrim = document.createElement('div');
    scrim.className = 'vs-scrim';
    scrim.addEventListener('click', close);
    el.classList.add('vs-side');
    el.setAttribute('aria-label', el.getAttribute('aria-label') || 'Main menu');
    el.parentNode.insertBefore(scrim, el.nextSibling);

    function here() {
      return opts.match === 'hash' ? (location.hash || '#/') : location.pathname;
    }
    // Extra headers for every fetch. FunnelSwift (and any JWT-in-localStorage app) passes a
    // bearer here; cookie-session apps leave `auth` unset and the browser's cookie rides along.
    function authHeaders() { return (typeof opts.auth === 'function' ? opts.auth() : null) || {}; }
    function activeId() {
      var cur = (typeof opts.activeHref === 'function' ? opts.activeHref(data) : here()), best = null, len = -1;
      (data.groups || []).forEach(function (g) {
        g.items.forEach(function (it) {
          var h = it.href.split('?')[0];
          if (cur === h || cur.indexOf(h.replace(/\/$/, '') + '/') === 0) {
            if (h.length > len) { best = it.id; len = h.length; }
          }
        });
      });
      return best;
    }
    function render() {
      if (!data) return;
      var admin = data.mode === 'admin';
      document.documentElement.classList.toggle('vs-admin', admin);
      var act = activeId();
      var h = '<div class="vs-brand"><span class="vs-logo">' + esc((data.brand || 'A').charAt(0)) + '</span><span><b>' + esc(data.brand) + '</b><small>' + (admin ? 'Admin console' : 'My Workspace') + '</small></span></div>';
      if (data.can_admin) {
        h += '<div class="vs-toggle" role="group" aria-label="View">' +
          '<button type="button" data-vs-mode="workspace" aria-pressed="' + !admin + '">My Workspace</button>' +
          '<button type="button" data-vs-mode="admin" aria-pressed="' + admin + '">Admin</button></div>';
      }
      h += '<nav class="vs-nav">';
      (data.groups || []).forEach(function (g) {
        var ck = data.mode + ':' + g.id;
        var isClosed = ck in closed ? closed[ck] : !!g.collapsed;
        h += '<div class="vs-grp' + (isClosed ? ' vs-closed' : '') + '"><button type="button" class="vs-gh" data-vs-grp="' + esc(ck) + '" aria-expanded="' + !isClosed + '">' + esc(g.label) + icon('chev', 'vs-i vs-chev') + '</button><ul>';
        g.items.forEach(function (it) {
          h += '<li><a class="vs-it' + (it.style === 'button' ? ' vs-cta' : '') + '" href="' + esc(safeHref(it.href)) + '"' + (it.id === act ? ' aria-current="page"' : '') + '>' + icon(it.icon) + '<span>' + esc(it.label) + '</span>' +
            (it.badge ? '<span class="vs-badge" data-vs-badge="' + esc(it.badge) + '" hidden></span>' : '') + '</a></li>';
        });
        h += '</ul></div>';
      });
      h += '</nav>';
      if (data.help && data.help.length) {
        h += '<div class="vs-foot"><div class="vs-help' + (helpOpen ? ' vs-open' : '') + '" role="menu">';
        data.help.forEach(function (it) { h += '<a role="menuitem" href="' + esc(safeHref(it.href)) + '">' + esc(it.label) + '</a>'; });
        h += '</div><button type="button" class="vs-it" data-vs-help aria-expanded="' + helpOpen + '">' + icon('help') + '<span>Help &amp; guides</span></button></div>';
      }
      el.innerHTML = h;
      if (opts.banner) {
        var b = '';
        if (data.viewing_as) b = '<div class="vs-banner vs-viewing"><span>You\'re viewing ' + esc(data.viewing_as) + '\'s workspace</span><button type="button" data-vs-unview>Switch back</button></div>';
        else if (admin) b = '<div class="vs-banner vs-adminbar"><span>Admin view: numbers across every account</span><button type="button" data-vs-mode="workspace">Back to my workspace</button></div>';
        opts.banner.innerHTML = b;
      }
    }
    function load() {
      return fetch(base + '/nav', { credentials: 'same-origin', headers: Object.assign({ Accept: 'application/json' }, authHeaders()) })
        .then(function (r) { if (!r.ok) throw new Error('nav ' + r.status); return r.json(); })
        .then(function (j) { data = j; render(); return j; });
    }
    function setMode(m) {
      return fetch(base + '/mode', {
        method: 'POST', credentials: 'same-origin',
        headers: Object.assign({ 'Content-Type': 'application/json', Accept: 'application/json' }, authHeaders()),
        body: JSON.stringify({ mode: m })
      }).then(function (r) { return r.json().then(function (j) { if (!r.ok) throw new Error(j.error || 'switch failed'); return j; }); })
        .then(function (j) {
          close();
          if (opts.onSwitch) { opts.onSwitch(j); return load(); }
          window.location.assign(j.home);
        });
    }
    function open() { el.classList.add('vs-open'); scrim.classList.add('vs-on'); }
    function close() { el.classList.remove('vs-open'); scrim.classList.remove('vs-on'); }

    function onClick(e) {
      var t = e.target.closest('[data-vs-mode],[data-vs-grp],[data-vs-help],[data-vs-unview],a.vs-it');
      if (!t) return;
      if (t.hasAttribute('data-vs-mode')) { e.preventDefault(); if (data && t.getAttribute('data-vs-mode') !== data.mode) setMode(t.getAttribute('data-vs-mode')); return; }
      if (t.hasAttribute('data-vs-grp')) { var k = t.getAttribute('data-vs-grp'); var g = t.parentNode; closed[k] = !g.classList.contains('vs-closed'); try { store && store.setItem(key, JSON.stringify(closed)); } catch (er) {} render(); return; }
      if (t.hasAttribute('data-vs-help')) { helpOpen = !helpOpen; render(); return; }
      if (t.hasAttribute('data-vs-unview')) { if (opts.onUnview) opts.onUnview(); return; }
      if (t.matches('a.vs-it')) {
        if (opts.onNavigate && opts.onNavigate(t.getAttribute('href'), e) === true) e.preventDefault();
        close();
        setTimeout(render, 0);
      }
    }
    el.addEventListener('click', onClick);
    if (opts.banner) opts.banner.addEventListener('click', onClick);
    document.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') close();
      if (e.altKey && e.shiftKey && (e.key === 'A' || e.key === 'a') && data && data.can_admin) {
        e.preventDefault(); setMode(data.mode === 'admin' ? 'workspace' : 'admin');
      }
    });
    window.addEventListener('popstate', render);
    window.addEventListener('hashchange', render);
    load().catch(function (err) { el.innerHTML = '<p class="vs-err">Menu didn\'t load. Refresh to try again.</p>'; if (window.console) console.warn(err); });

    return {
      reload: load, open: open, close: close, setMode: setMode, refresh: render,
      setBadge: function (k, n) { var b = el.querySelector('[data-vs-badge="' + k + '"]'); if (b) { b.textContent = n; b.hidden = !n; } },
      state: function () { return data; }
    };
  }
  window.ViewSwitch = { mount: mount };
})();
