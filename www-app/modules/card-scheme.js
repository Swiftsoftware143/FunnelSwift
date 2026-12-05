// ---- Scheme studio (2026-12-05) ------------------------------------------------------------
// One brand colour in, a whole legible palette out. Additive: it only FILLS the five existing
// colour inputs, so save/submit paths are unchanged. Includes a contrast meter so a user cannot
// walk away with a card that reads white-on-white.
(function () {
  function hexToRgb(h) {
    h = (h || '').replace('#', '');
    if (h.length === 3) h = h.split('').map(function (c) { return c + c; }).join('');
    var n = parseInt(h, 16);
    return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
  }
  function rgbToHex(c) {
    return '#' + [c.r, c.g, c.b].map(function (v) {
      v = Math.max(0, Math.min(255, Math.round(v)));
      return ('0' + v.toString(16)).slice(-2);
    }).join('');
  }
  function rgbToHsl(c) {
    var r = c.r / 255, g = c.g / 255, b = c.b / 255;
    var max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
    var h = 0, s = 0, l = (max + min) / 2;
    if (d) {
      s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
      if (max === r) h = ((g - b) / d + (g < b ? 6 : 0));
      else if (max === g) h = (b - r) / d + 2;
      else h = (r - g) / d + 4;
      h *= 60;
    }
    return { h: h, s: s, l: l };
  }
  function hslToHex(h, s, l) {
    h = ((h % 360) + 360) % 360;
    var c = (1 - Math.abs(2 * l - 1)) * s;
    var x = c * (1 - Math.abs(((h / 60) % 2) - 1));
    var m = l - c / 2, r = 0, g = 0, b = 0;
    if (h < 60) { r = c; g = x; } else if (h < 120) { r = x; g = c; }
    else if (h < 180) { g = c; b = x; } else if (h < 240) { g = x; b = c; }
    else if (h < 300) { r = x; b = c; } else { r = c; b = x; }
    return rgbToHex({ r: (r + m) * 255, g: (g + m) * 255, b: (b + m) * 255 });
  }
  function lum(c) {
    var a = [c.r, c.g, c.b].map(function (v) {
      v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2];
  }
  function contrast(a, b) {
    var l1 = lum(hexToRgb(a)), l2 = lum(hexToRgb(b));
    var hi = Math.max(l1, l2), lo = Math.min(l1, l2);
    return (hi + 0.05) / (lo + 0.05);
  }
  function setVal(id, v) {
    var el = document.getElementById(id);
    if (el) { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); }
  }
  function applyScheme(mode) {
    var base = (document.getElementById('kc-scheme-base') || {}).value || '#de0a07';
    var hsl = rgbToHsl(hexToRgb(base));
    var dark = hslToHex(hsl.h, Math.min(0.5, hsl.s * 0.55), 0.08);
    var accent, btnBg;
    if (mode === 'analogous') {
      accent = hslToHex(hsl.h + 28, hsl.s, Math.max(0.45, hsl.l));
      btnBg = hslToHex(hsl.h - 24, hsl.s, Math.max(0.34, hsl.l * 0.8));
    } else {
      accent = base;                       // monochromatic: same hue, stepped lightness
      btnBg = hslToHex(hsl.h, hsl.s, Math.max(0.3, hsl.l * 0.72));
    }
    setVal('mc-bg', dark);
    setVal('mc-text', '#ffffff');
    setVal('mc-accent', accent);
    setVal('mc-bbg', btnBg);
    setVal('mc-btc', contrast('#ffffff', btnBg) >= 3 ? '#ffffff' : '#0a0a0b');
    meter();
  }
  function meter() {
    var box = document.getElementById('kc-contrast');
    if (!box) return;
    var bg = (document.getElementById('mc-bbg') || {}).value || '#000';
    var tx = (document.getElementById('mc-btc') || {}).value || '#fff';
    var body = (document.getElementById('mc-bg') || {}).value || '#000';
    var t = (document.getElementById('mc-tc') || {}).value || '#fff';
    var r1 = contrast(tx, bg), r2 = contrast(t, body);
    var bad = r1 < 3 || r2 < 2.5;
    box.style.color = bad ? '#b91c1c' : '#166534';
    box.textContent = 'Button ' + r1.toFixed(1) + ':1 · Text ' + r2.toFixed(1) + ':1' +
      (bad ? ' — too low, this will be hard to read' : ' — readable');
  }
  // Self-installing: the card editor is built by the minified bundle, so we watch for its colour
  // field to appear and attach the palette builder then. No changes needed to cards.min.js.
  var tries = 0;
  var timer = setInterval(function () {
    tries++;
    if (window.KCScheme) window.KCScheme();
    if (document.getElementById('kc-scheme-box') || tries > 400) clearInterval(timer);
  }, 250);

  window.KCScheme = function () {
    if (document.getElementById('kc-scheme-box')) return;
    var anchor = document.getElementById('mc-accent');
    if (!anchor) return;
    var field = anchor.closest('div');
    if (!field || !field.parentNode) return;
    var box = document.createElement('div');
    box.id = 'kc-scheme-box';
    box.style.cssText = 'margin:10px 0 4px;padding:12px;border:1px solid #e2e8f0;border-radius:10px;background:#f8fafc';
    box.innerHTML =
      '<label style="font-size:11px;font-weight:700;color:#475569;display:block;margin-bottom:6px">BUILD A PALETTE FROM ONE COLOUR</label>' +
      '<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">' +
      '<input id="kc-scheme-base" type="color" value="#de0a07" style="width:44px;height:34px;border:1px solid #cbd5e1;border-radius:8px;background:#fff;padding:2px">' +
      '<button type="button" id="kc-mono" style="padding:8px 12px;border-radius:8px;border:1px solid #cbd5e1;background:#fff;font-weight:600;font-size:12px;cursor:pointer">Monochromatic</button>' +
      '<button type="button" id="kc-analog" style="padding:8px 12px;border-radius:8px;border:1px solid #cbd5e1;background:#fff;font-weight:600;font-size:12px;cursor:pointer">Analogous</button>' +
      '</div>' +
      '<div id="kc-contrast" style="margin-top:8px;font-size:11.5px;font-weight:600"></div>';
    field.parentNode.insertBefore(box, field);
    document.getElementById('kc-mono').onclick = function () { applyScheme('mono'); };
    document.getElementById('kc-analog').onclick = function () { applyScheme('analogous'); };
    ['mc-bbg', 'mc-btc', 'mc-bg', 'mc-tc'].forEach(function (id) {
      var el = document.getElementById(id);
      if (el) el.addEventListener('input', meter);
    });
    meter();
  };
})();
