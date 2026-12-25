// ── IN-APP SUPPORT CHAT (FunnelSwift, 2026-12-25) ─────────────────────────────────────────────
// The same in-app support widget CoreSwift ships (kanban t_205d8b81): the SwiftSoftware support
// desk lives INSIDE the logged-in FunnelSwift console, NewOaks stays on the public marketing sites
// only, and no page carries both widgets.
//
// FunnelSwift has no helpdesk of its own, so the widget is loaded from the CoreSwift deployment
// (coreswiftcrm.com), addressed to the fleet's own desk. The desk id is NOT hardcoded here: it is
// read from the public help-centre index (admin_settings.helpdesk_default_workspace -> SwiftSoftware,
// the very value the help centre embeds), so a different deployment resolves its own desk.
//
// Loaded by the console boot only while a session is live. FunnelSwift signs out by navigating to
// /logout.html, so the next page load (login) never calls this and the bubble never sits on the
// sign-in screen. One widget per page: the script-tag id makes a second load a no-op.

function fsSupportChatStyle() {
  // The console already keeps the per-screen guide "?" button (inline-guide-widget.js, 48px at
  // bottom 24 / right 24) plus the Quick Help button (48px at bottom 20 / right 20) in the
  // bottom-right corner. One corner, no overlap: the support bubble sits directly ABOVE those
  // buttons, never on top of them.
  if (document.getElementById('funnelswift-support-chat-style')) return;
  var st = document.createElement('style');
  st.id = 'funnelswift-support-chat-style';
  st.textContent = '.csb-fab{bottom:84px !important}';
  document.head.appendChild(st);
}

function fsSupportChatLoad() {
  if (typeof T === 'undefined' || !T) return;
  if (document.getElementById('funnelswift-support-chat')) return;
  function inject(tid) {
    if (typeof T === 'undefined' || !T || !tid || document.getElementById('funnelswift-support-chat')) return;
    fsSupportChatStyle();
    var s = document.createElement('script');
    s.id = 'funnelswift-support-chat';
    s.src = 'https://coreswiftcrm.com/s/' + encodeURIComponent(tid) + '/widget.js';
    s.async = true;
    document.body.appendChild(s);
  }
  if (fsSupportChatLoad.tid) { inject(fsSupportChatLoad.tid); return; }
  fetch('https://coreswiftcrm.com/api/public/helpdesk/kb/index')
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (d) {
      var tid = d && d.tenant_id ? String(d.tenant_id) : '';
      if (!tid) return;
      fsSupportChatLoad.tid = tid;
      inject(tid);
    })
    .catch(function () { /* the console works without the bubble */ });
}

function fsSupportChatUnload() {
  var s = document.getElementById('funnelswift-support-chat');
  if (s) s.remove();
  var st = document.getElementById('funnelswift-support-chat-style');
  if (st) st.remove();
  var leftovers = document.querySelectorAll('.csb-fab, #crm-support-root');
  for (var i = 0; i < leftovers.length; i++) leftovers[i].remove();
}
