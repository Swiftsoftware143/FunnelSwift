/* Kinetic cards v2: the only script on a card. No framework, ~3 KB.
 * - opens the lead form (sheet or inline) from any [data-kc-open] button
 * - sends the form in the background and shows the success line
 * - runs countdowns and the ROI calculator
 * Everything works without it: buttons are links, the form posts normally. */
(function () {
  "use strict";
  var d = document;
  // Submit timer (kanban t_78dcb220): stamp the hidden form_ts when the page renders, so the
  // server can tell a person from a script that posts instantly.
  function stampForms() {
    var f = d.querySelectorAll("form [name=form_ts]");
    var now = String(Date.now());
    for (var i = 0; i < f.length; i++) if (!f[i].value) f[i].value = now;
  }
  if (d.readyState === "loading") d.addEventListener("DOMContentLoaded", stampForms); else stampForms();

  function openForm(id) {
    var el = d.getElementById(id);
    if (!el) return false;
    if (el.tagName === "DIALOG" && typeof el.showModal === "function") {
      if (!el.open) el.showModal();
    } else {
      if (el.scrollIntoView) el.scrollIntoView({ behavior: "smooth", block: "start" });
    }
    var first = el.querySelector("input:not([type=hidden]):not(.kc-hp), textarea");
    if (first) setTimeout(function () { first.focus({ preventScroll: true }); }, 60);
    return true;
  }

  function openCard(url) {
    var sheet = d.getElementById("kc-card-sheet");
    if (!sheet || typeof sheet.showModal !== "function") return false;
    var frame = sheet.querySelector("iframe");
    if (frame.getAttribute("src") !== url) frame.setAttribute("src", url);
    sheet.showModal();
    return true;
  }

  d.addEventListener("click", function (e) {
    var t = e.target;
    var rate = t.closest && t.closest(".kc-rate-btn");
    if (rate) { e.preventDefault(); pickRating(rate); return; }
    var card = t.closest && t.closest("[data-kc-card]");
    if (card && openCard(card.getAttribute("data-kc-card"))) { e.preventDefault(); return; }
    var open = t.closest && t.closest("[data-kc-open]");
    if (open && openForm(open.getAttribute("data-kc-open"))) { e.preventDefault(); return; }
    var close = t.closest && t.closest("[data-kc-close]");
    if (close) { var dlg = close.closest("dialog"); if (dlg) dlg.close(); return; }
    if (t.tagName === "DIALOG" && t.classList.contains("kc-sheet")) {
      var r = t.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) t.close();
    }
  });

  d.addEventListener("submit", function (e) {
    var f = e.target;
    if (!f.hasAttribute || !f.hasAttribute("data-kc-form") || !window.fetch) return;
    e.preventDefault();
    var btn = f.querySelector("button[type=submit]");
    var err = f.querySelector(".kc-form-error");
    if (btn) btn.disabled = true;
    if (err) err.hidden = true;
    var body = new URLSearchParams(new FormData(f));
    fetch(f.action, { method: "POST", body: body, headers: { Accept: "application/json" }, credentials: "same-origin" })
      .then(function (r) {
        if (!r.ok) throw new Error(String(r.status));
        return (r.json ? r.json() : Promise.resolve({})).catch(function () { return {}; });
      })
      .then(function (j) {
        j = j || {};
        var next = j.next || f.getAttribute("data-kc-next");
        if (next) { window.location.assign(next); return; }
        var fields = f.querySelector(".kc-form-fields");
        var done = f.querySelector(".kc-form-done");
        if (done && j.message) done.textContent = j.message;
        if (fields) fields.hidden = true;
        if (done) { done.hidden = false; done.focus && done.setAttribute("tabindex", "-1"); done.focus && done.focus(); }
      })
      .catch(function () { if (err) err.hidden = false; })
      .then(function () { if (btn) btn.disabled = false; });
  });

  // Review request: 4-5 stars (or the card's threshold) go to Google first; lower opens the
  // private note, and the Google link stays offered there too.
  function pickRating(btn) {
    var box = btn.closest("[data-kc-review]");
    var v = parseInt(btn.getAttribute("data-v"), 10);
    var min = parseInt(box.getAttribute("data-threshold") || "4", 10);
    box.querySelectorAll(".kc-rate-btn").forEach(function (b) { b.classList.toggle("is-on", parseInt(b.getAttribute("data-v"), 10) <= v); });
    box.querySelector("[data-kc-good]").hidden = v < min;
    box.querySelector("[data-kc-bad]").hidden = v >= min;
    var form = d.querySelector("[data-kc-review-form]");
    if (form) {
      form.hidden = v >= min;
      var hidden = form.querySelector("[data-kc-rating]");
      if (hidden) hidden.value = String(v);
    }
  }

  function pad(n) { return (n < 10 ? "0" : "") + n; }
  var counts = d.querySelectorAll("[data-kc-count]");
  function tick() {
    var now = Date.now();
    for (var i = 0; i < counts.length; i++) {
      var el = counts[i];
      var end = Date.parse(el.getAttribute("data-kc-count"));
      if (isNaN(end)) continue;
      var s = Math.max(0, Math.floor((end - now) / 1000));
      var parts = { d: Math.floor(s / 86400), h: Math.floor(s / 3600) % 24, m: Math.floor(s / 60) % 60, s: s % 60 };
      for (var k in parts) {
        var b = el.querySelector('[data-u="' + k + '"]');
        if (b) b.textContent = k === "d" ? String(parts[k]) : pad(parts[k]);
      }
    }
  }
  if (counts.length) { tick(); setInterval(tick, 1000); }

  var rois = d.querySelectorAll("[data-kc-roi]");
  function money(cur, n) { return cur + Math.round(n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ","); }
  function calc(box) {
    var v = function (n) { var x = parseFloat(box.querySelector('[name="' + n + '"]').value); return isNaN(x) ? 0 : x; };
    var extra = v("leads") * 0.05 * v("value");
    box.querySelector("[data-kc-roi-out]").textContent = money(box.getAttribute("data-currency") || "$", extra);
  }
  for (var j = 0; j < rois.length; j++) {
    (function (box) { box.addEventListener("input", function () { calc(box); }); calc(box); })(rois[j]);
  }

  // Tap counts: one beacon per tap on a button or row (no personal data, just the key).
  var tapUrl = document.body.getAttribute("data-kc-tap-url");
  document.addEventListener("click", function (e) {
    var el = e.target.closest && e.target.closest("[data-kc-tap]");
    if (!el) return;
    var key = el.getAttribute("data-kc-tap");
    if (window.parent !== window) { try { window.parent.postMessage({ kcTap: key }, "*"); } catch (x) {} }
    if (!tapUrl) return;
    try {
      if (navigator.sendBeacon) navigator.sendBeacon(tapUrl, key);
      else fetch(tapUrl, { method: "POST", body: key, keepalive: true });
    } catch (x) {}
  }, true);

  // Age gate: remembered on this device for 30 days. No birth date is kept.
  var gate = document.getElementById("kc-gate");
  if (gate) {
    var gk = "kc-age-" + gate.getAttribute("data-kc-gate") + "-" + location.pathname;
    var ok = false;
    try { ok = Number(localStorage.getItem(gk) || 0) > Date.now(); } catch (x) {}
    if (ok) gate.hidden = true;
    var yes = gate.querySelector("[data-kc-gate-yes]"), no = gate.querySelector("[data-kc-gate-no]");
    yes && yes.addEventListener("click", function (e) {
      e.preventDefault();
      try { localStorage.setItem(gk, String(Date.now() + 30 * 864e5)); } catch (x) {}
      gate.hidden = true;
    });
    no && no.addEventListener("click", function () {
      gate.querySelector(".kc-gate-actions").hidden = true;
      gate.querySelector("[data-kc-gate-bye]").hidden = false;
    });
  }
})();
