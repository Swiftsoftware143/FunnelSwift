/* Kinetic cards v2: the section list for the card editor. No framework.
 *
 *   KineticSections.mount(el, {
 *     sections: [{ key: "buttons", label: "Buttons" }, ...],   // current order (section_sequence)
 *     addable:  [{ key: "gallery", label: "Gallery" }, ...],   // blocks the template allows
 *     onChange: function (order, change) { ... },              // order = section_order to save
 *     beforeAdd: function (section, add) { ... }               // optional; return false to hold
 *   });                                                         // the add, then call add() later
 *
 * The "+ Add" picker: pass `picker` (the `groups` from POST {api}/picker) and `onPick`:
 *   picker: [{ label: "Contact", items: [{ key, label, help, ask, asks_title, available, why_not }] }],
 *   onPick: function (item) { KineticSections.pickForm(el, item, ctx, function (pick) {
 *     // POST {api}/picker/apply { content, pick } -> new content + the section it landed in
 *   }); },
 *   saveContact: true | false,   // shows Save contact in the pinned bottom group, with Remove
 * Save contact stays pinned at the bottom; once removed, the picker can bring it back.
 *
 * Claim reward: before adding it, GET {api}/integrations/incentiveswift and call
 *   KineticSections.rewardPicker(el, reply, function (campaignId) { ... })
 * Connected: a dropdown of the account's IncentiveSwift campaigns. Not connected: "Connect
 * IncentiveSwift first" with links to the Integration Center and the free sign-up.
 *
 * The header stays pinned at the top and Save contact + footer at the bottom. Everything in
 * between moves with the up/down arrows (phones and keyboards) or by dragging (desktop).
 * "+ Add section" puts the new section at the bottom; the owner moves it from there.
 * Save `order` as the card's `section_order` (PUT /api/kinetic/cards/{id}/content). */
(function (root) {
  "use strict";

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function btn(cls, label, text) {
    var b = el("button", cls, text);
    b.type = "button";
    b.setAttribute("aria-label", label);
    b.title = label;
    return b;
  }

  function mount(host, opts) {
    var items = (opts.sections || []).slice();
    var addable = opts.addable || [];
    var dragKey = null;
    var menuOpen = false;
    var saveContact = opts.saveContact == null ? null : !!opts.saveContact;

    function emit(change) {
      if (opts.onChange) opts.onChange(items.map(function (s) { return s.key; }), change);
    }

    function move(i, d) {
      var j = i + d;
      if (j < 0 || j >= items.length) return;
      var t = items[i]; items[i] = items[j]; items[j] = t;
      draw(items[j].key);
      emit({ type: "move", key: items[j].key, to: j });
    }

    function add(a) {
      if (items.some(function (s) { return s.key === a.key; })) return;
      items.push(a);
      draw(a.key);
      emit({ type: "add", key: a.key });
    }

    function draw(focusKey) {
      host.innerHTML = "";
      host.classList.add("ked");
      var top = el("div", "ked-pin");
      top.appendChild(el("span", "ked-lock", "Pinned"));
      top.appendChild(el("span", "ked-name", opts.topLabel || "Header: photo, name, one line"));
      host.appendChild(top);

      var list = el("ol", "ked-list");
      list.setAttribute("aria-label", "Card sections, top to bottom");
      items.forEach(function (s, i) {
        var li = el("li", "ked-item");
        li.draggable = true;
        li.dataset.key = s.key;
        li.appendChild(el("span", "ked-grip", "\u2261"));
        if (s.edit && opts.onEdit) {
          var nm = btn("ked-name ked-name--edit", "Edit " + s.label, s.label);
          nm.addEventListener("click", function () { opts.onEdit(s); });
          li.appendChild(nm);
        } else {
          li.appendChild(el("span", "ked-name", s.label));
        }
        if (s.badge) li.querySelector(".ked-name").appendChild(el("small", "ked-badge", s.badge));
        var up = btn("ked-btn", "Move " + s.label + " up", "\u2191");
        var down = btn("ked-btn", "Move " + s.label + " down", "\u2193");
        var del = btn("ked-btn ked-del", "Remove " + s.label, "\u00d7");
        up.disabled = i === 0;
        down.disabled = i === items.length - 1;
        up.addEventListener("click", function () { move(i, -1); });
        down.addEventListener("click", function () { move(i, 1); });
        del.addEventListener("click", function () {
          items.splice(i, 1);
          draw();
          emit({ type: "remove", key: s.key });
        });
        li.appendChild(up); li.appendChild(down); li.appendChild(del);
        li.addEventListener("dragstart", function (e) { dragKey = s.key; li.classList.add("is-drag"); e.dataTransfer.effectAllowed = "move"; try { e.dataTransfer.setData("text/plain", s.key); } catch (x) {} });
        li.addEventListener("dragend", function () { dragKey = null; li.classList.remove("is-drag"); });
        li.addEventListener("dragover", function (e) { if (dragKey && dragKey !== s.key) { e.preventDefault(); li.classList.add("is-over"); } });
        li.addEventListener("dragleave", function () { li.classList.remove("is-over"); });
        li.addEventListener("drop", function (e) {
          e.preventDefault();
          li.classList.remove("is-over");
          var from = items.findIndex(function (x) { return x.key === dragKey; });
          var to = items.findIndex(function (x) { return x.key === s.key; });
          if (from < 0 || to < 0 || from === to) return;
          var moved = items.splice(from, 1)[0];
          items.splice(to, 0, moved);
          draw(moved.key);
          emit({ type: "move", key: moved.key, to: to });
        });
        list.appendChild(li);
      });
      host.appendChild(list);

      var left = addable.filter(function (a) { return !items.some(function (s) { return s.key === a.key; }); });
      var add = el("div", "ked-add");
      var plus = btn("ked-plus", "Add something at the bottom", opts.picker ? "+ Add a button or section" : "+ Add section");
      plus.disabled = !opts.picker && left.length === 0;
      var menu = el("div", opts.picker ? "ked-menu ked-menu--groups" : "ked-menu");
      menu.hidden = !menuOpen;
      if (opts.picker) {
        opts.picker.forEach(function (g) {
          var box = el("div", "ked-group");
          box.appendChild(el("p", "ked-group-name", g.label));
          var grid = el("div", "ked-group-items");
          g.items.forEach(function (it) {
            var b = btn("ked-pick" + (it.available === false ? " is-off" : ""), it.available === false ? it.label + ": " + (it.why_not || "not available") : "Add " + it.label, null);
            b.appendChild(el("b", null, it.label));
            b.appendChild(el("span", null, it.available === false ? (it.why_not || "Not available") : it.help));
            b.setAttribute("aria-disabled", it.available === false ? "true" : "false");
            b.addEventListener("click", function () {
              if (it.available === false) return;
              menuOpen = false;
              menu.hidden = true;
              if (opts.onPick) opts.onPick(it);
            });
            grid.appendChild(b);
          });
          box.appendChild(grid);
          menu.appendChild(box);
        });
      }
      if (!opts.picker) left.forEach(function (a) {
        var b = btn("ked-opt", "Add " + a.label, a.label);
        b.addEventListener("click", function () {
          if (opts.beforeAdd && opts.beforeAdd(a, function () { add(a); }) === false) { menu.hidden = true; return; }
          add(a);
        });
        menu.appendChild(b);
      });
      plus.addEventListener("click", function () { menuOpen = menu.hidden; menu.hidden = !menu.hidden; });
      add.appendChild(plus); add.appendChild(menu);
      host.appendChild(add);

      var bottom = el("div", "ked-pin");
      bottom.appendChild(el("span", "ked-lock", "Pinned"));
      if (saveContact == null) {
        bottom.appendChild(el("span", "ked-name", opts.bottomLabel || "Save contact, legal line, badge"));
      } else {
        bottom.appendChild(el("span", "ked-name", saveContact ? "Save contact, legal line, badge" : "Legal line, badge (Save contact removed)"));
        if (saveContact) {
          var rm = btn("ked-link ked-link--small", "Remove Save contact", "Remove Save contact");
          rm.addEventListener("click", function () { saveContact = false; draw(); if (opts.onChange) opts.onChange(items.map(function (s) { return s.key; }), { type: "save_contact", on: false }); });
          bottom.appendChild(rm);
        }
      }
      host.appendChild(bottom);

      if (focusKey) {
        var f = host.querySelector('.ked-item[data-key="' + focusKey + '"] .ked-name');
        if (f && f.parentElement) f.parentElement.classList.add("is-new");
      }
    }

    draw();
    return {
      order: function () { return items.map(function (s) { return s.key; }); },
      set: function (sections, focusKey, save) { items = sections.slice(); if (save !== undefined && saveContact !== null) saveContact = !!save; draw(focusKey); },
      add: add,
      // After POST picker/apply: show the section it landed in (adds it at the bottom if new).
      landed: function (section) {
        if (section === "save_contact") { saveContact = true; draw(); return; }
        if (!items.some(function (s) { return s.key === section.key; })) { items.push(section); draw(section.key); emit({ type: "add", key: section.key }); }
        else draw(section.key);
      },
      setPicker: function (groups) { opts.picker = groups; draw(); },
      saveContact: function () { return saveContact; }
    };
  }

  // The Claim reward picker. `reply` is GET {api}/integrations/incentiveswift.
  function rewardPicker(host, reply, onPick) {
    host.innerHTML = "";
    host.classList.add("ked-reward");
    reply = reply || {};
    if (!reply.connected) {
      host.classList.add("is-off");
      host.appendChild(el("p", "ked-reward-msg", "Connect IncentiveSwift first"));
      host.appendChild(el("p", "ked-reward-sub", "Claim reward sends people to your IncentiveSwift campaign, so they fill in one form. Connect it in the Integration Center, or make a free IncentiveSwift account."));
      var row = el("div", "ked-reward-links");
      if (reply.integration_center_url) {
        var a1 = el("a", "ked-link ked-link--main", "Open Integration Center");
        a1.href = reply.integration_center_url;
        row.appendChild(a1);
      }
      if (reply.signup_url) {
        var a2 = el("a", "ked-link", "Make a free IncentiveSwift account");
        a2.href = reply.signup_url;
        a2.target = "_blank";
        a2.rel = "noopener";
        row.appendChild(a2);
      }
      host.appendChild(row);
      return;
    }
    host.classList.remove("is-off");
    var campaigns = reply.campaigns || [];
    var lab = el("label", "ked-field");
    lab.appendChild(el("span", null, "IncentiveSwift campaign"));
    var sel = el("select", "ked-select");
    if (!campaigns.length) {
      var none = el("option", null, "No campaigns yet. Make one in IncentiveSwift.");
      none.value = "";
      sel.appendChild(none);
      sel.disabled = true;
    }
    campaigns.forEach(function (c) {
      var o = el("option", null, c.name);
      o.value = c.id;
      sel.appendChild(o);
    });
    lab.appendChild(sel);
    host.appendChild(lab);
    var use = btn("ked-plus", "Use this campaign", "Use this campaign");
    use.disabled = !campaigns.length;
    use.addEventListener("click", function () { if (sel.value && onPick) onPick(sel.value, sel.options[sel.selectedIndex].text); });
    host.appendChild(use);
  }

  var NETWORKS = [["instagram", "Instagram"], ["facebook", "Facebook"], ["linkedin", "LinkedIn"], ["x", "X"], ["tiktok", "TikTok"], ["youtube", "YouTube"], ["threads", "Threads"], ["pinterest", "Pinterest"], ["spotify", "Spotify"], ["github", "GitHub"], ["discord", "Discord"], ["telegram", "Telegram"]];

  function input(labelText, type, name, value, hint) {
    var lab = el("label", "ked-field");
    lab.appendChild(el("span", null, labelText));
    var i = el("input", "ked-select");
    i.type = type;
    i.name = name;
    if (type === "tel") i.inputMode = "tel";
    if (type === "email") i.inputMode = "email";
    if (type === "url") { i.inputMode = "url"; i.placeholder = "https://"; }
    if (type === "tel") i.placeholder = "(407) 555-0134";
    if (type === "email") i.placeholder = "you@yourbusiness.com";
    if (type === "text" && name === "title") i.placeholder = "What the button says";
    if (value) i.value = value;
    lab.appendChild(i);
    if (hint) lab.appendChild(el("small", "ked-hint", hint));
    return lab;
  }

  function select(labelText, name, options, value) {
    var lab = el("label", "ked-field");
    lab.appendChild(el("span", null, labelText));
    var s = el("select", "ked-select");
    s.name = name;
    options.forEach(function (o) { var op = el("option", null, o[1]); op.value = o[0]; if (o[0] === value) op.selected = true; s.appendChild(op); });
    if (!options.length) { var none = el("option", null, "Nothing to pick yet"); none.value = ""; s.appendChild(none); s.disabled = true; }
    lab.appendChild(s);
    return lab;
  }

  // The short form shown after picking an item. ctx: { cards: [{id,name}], incentive: reply of
  // GET integrations/incentiveswift, prefill: { item_key: { title, value, network } } }.
  // onSubmit gets the `pick` to send to POST {api}/picker/apply.
  function pickForm(host, item, ctx, onSubmit, onCancel) {
    ctx = ctx || {};
    var pre = ctx.edit || (ctx.prefill || {})[item.key] || {};
    var editing = !!ctx.edit;
    host.innerHTML = "";
    host.classList.remove("ked-reward", "is-off");
    if (item.ask === "campaign" && !(ctx.incentive && ctx.incentive.connected)) {
      rewardPicker(host, ctx.incentive || { connected: false }, null);
      return;
    }
    var f = el("form", "ked-form");
    f.appendChild(el("p", "ked-reward-msg", (editing ? "Edit " : "Add ") + item.label));
    f.appendChild(el("p", "ked-reward-sub", item.help));
    var titleLabel = item.key === "claim_reward" ? "What's the reward?" : "Title on the card";
    if (item.asks_title) f.appendChild(input(titleLabel, "text", "title", pre.title));
    var cards = (ctx.cards || []).map(function (c) { return [c.id, c.name]; });
    switch (item.ask) {
      case "phone": f.appendChild(input("Phone number", "tel", "value", pre.value)); break;
      case "email": f.appendChild(input("Email address", "email", "value", pre.value)); break;
      case "url": f.appendChild(input("Link", "url", "value", pre.value)); break;
      case "media_url": f.appendChild(input("Video or audio link", "url", "value", pre.value, "YouTube, Vimeo, Spotify, SoundCloud, Apple, or an uploaded .mp4 or .mp3 link.")); break;
      case "map_url": f.appendChild(input("Map link", "url", "value", pre.value, "Paste a Google Maps or Apple Maps link to the meeting spot. No street addresses.")); break;
      case "card": f.appendChild(select("Which card", "value", cards, pre.value)); f.appendChild(select("Opens as", "open", [["popup", "Pop-up over this card"], ["page", "Full page"]], "popup")); break;
      case "review_card": f.appendChild(select("Your review request card", "value", cards, pre.value)); break;
      case "calendar": f.appendChild((ctx.calendars && ctx.calendars.length) ? select("CoreSwift calendar", "value", ctx.calendars.map(function (c) { return [c.id, c.name]; }), pre.value) : input("CoreSwift calendar id", "text", "value", pre.value)); break;
      case "campaign": f.appendChild(select("IncentiveSwift campaign", "value", (ctx.incentive.campaigns || []).map(function (c) { return [c.id, c.name]; }), pre.value)); break;
      case "social": f.appendChild(select("Network", "network", NETWORKS, pre.network || "instagram")); f.appendChild(input("Profile link", "url", "value", pre.value)); break;
    }
    var LINKY = ["website", "file_download", "buy_or_pay", "open_card", "leave_review"];
    var finalOut = null;
    if (LINKY.indexOf(item.key) >= 0) {
      var more = el("details", "ked-more");
      var sum = el("summary", null, "Show only between dates, UTM tags");
      more.appendChild(sum);
      var sch = pre.schedule || {};
      var dates = el("div", "ked-two");
      dates.appendChild(input("Show from", "date", "from", sch.from ? sch.from.slice(0, 10) : ""));
      dates.appendChild(input("Show until", "date", "until", sch.until ? sch.until.slice(0, 10) : ""));
      more.appendChild(dates);
      if (item.ask === "url") {
        var u = pre.utm || {};
        var base = ctx.utm || {};
        more.appendChild(el("small", "ked-hint", "Leave a tag empty to use the card's default" + (base.source ? " (" + base.source + "/" + (base.medium || "") + "/" + (base.campaign || "") + ")" : "") + "."));
        var g = el("div", "ked-two");
        [["source", "utm_source"], ["medium", "utm_medium"], ["campaign", "utm_campaign"], ["term", "utm_term"], ["content", "utm_content"]].forEach(function (x) { g.appendChild(input(x[1], "text", "utm_" + x[0], u[x[0]] || "")); });
        more.appendChild(g);
        finalOut = el("p", "ked-final");
        more.appendChild(finalOut);
      }
      if (pre.schedule || pre.utm) more.open = true;
      f.appendChild(more);
    }
    if (ctx.note) f.appendChild(el("small", "ked-hint", ctx.note));
    var row = el("div", "ked-reward-links");
    var ok = el("button", "ked-plus", editing ? "Done" : "Add to the card");
    ok.type = "submit";
    var no = btn("ked-link", "Cancel", "Cancel");
    no.addEventListener("click", function () { host.innerHTML = ""; if (onCancel) onCancel(); });
    row.appendChild(ok); row.appendChild(no);
    f.appendChild(row);
    function collect() {
      var v = function (n) { var x = f.elements[n]; return x && x.value ? x.value.trim() : undefined; };
      var pick = { item: item.key };
      if (v("title")) pick.title = v("title");
      if (v("value")) pick.value = v("value");
      if (v("network")) pick.network = v("network");
      if (v("open")) pick.open = v("open");
      if (v("from") || v("until")) { pick.schedule = {}; if (v("from")) pick.schedule.from = v("from"); if (v("until")) pick.schedule.until = v("until"); }
      var utm = {};
      ["source", "medium", "campaign", "term", "content"].forEach(function (k) { if (v("utm_" + k)) utm[k] = v("utm_" + k); });
      if (Object.keys(utm).length) pick.utm = utm;
      return pick;
    }
    function showFinal() {
      if (!finalOut) return;
      var p = collect();
      finalOut.textContent = p.value ? "Final link: " + withUtm(p.value, Object.assign({}, ctx.utm || {}, p.utm || {})) : "";
    }
    f.addEventListener("input", function () {
      showFinal();
      if (editing && ctx.live) ctx.live(collect());
    });
    showFinal();
    f.addEventListener("submit", function (e) {
      e.preventDefault();
      onSubmit(collect());
    });
    host.appendChild(f);
    var first = f.querySelector("input, select");
    if (first && first.focus) first.focus();
  }

  // Same rule as render::add_utm: web links only, never over a tag already in the link.
  function withUtm(url, u) {
    if (!/^https?:\/\//i.test(url) && !/^[a-z0-9-]+\.[a-z]{2,}/i.test(url)) return url;
    if (!/^https?:\/\//i.test(url)) url = "https://" + url;
    var hash = "", i = url.indexOf("#");
    if (i >= 0) { hash = url.slice(i); url = url.slice(0, i); }
    var have = (url.split("?")[1] || "").split("&").map(function (kv) { return kv.split("=")[0].toLowerCase(); });
    var add = ["source", "medium", "campaign", "term", "content"].filter(function (k) { return u[k] && have.indexOf("utm_" + k) < 0; }).map(function (k) { return "utm_" + k + "=" + encodeURIComponent(u[k]); });
    if (!add.length) return url + hash;
    return url + (url.indexOf("?") >= 0 ? "&" : "?") + add.join("&") + hash;
  }

  // Crop a picked photo in the page: drag to move, slider to zoom, then "Use this".
  // opts: { aspect: 1 | 2 | 1.905, width: output px, round: bool, label }. onDone(dataUrl).
  function cropImage(host, file, opts, onDone, onCancel) {
    host.innerHTML = "";
    var box = el("div", "ked-crop");
    box.appendChild(el("p", "ked-reward-msg", opts.label || "Crop the picture"));
    var view = el("div", "ked-crop-view" + (opts.round ? " is-round" : ""));
    view.style.aspectRatio = String(opts.aspect || 1);
    var img = new Image();
    view.appendChild(img);
    box.appendChild(view);
    var zoomLab = el("label", "ked-field");
    zoomLab.appendChild(el("span", null, "Zoom"));
    var zoom = el("input");
    zoom.type = "range"; zoom.min = "1"; zoom.max = "3"; zoom.step = "0.01"; zoom.value = "1";
    zoomLab.appendChild(zoom);
    box.appendChild(zoomLab);
    var row = el("div", "ked-reward-links");
    var ok = btn("ked-plus", "Use this picture", "Use this");
    var no = btn("ked-link", "Cancel", "Cancel");
    row.appendChild(ok); row.appendChild(no);
    box.appendChild(row);
    host.appendChild(box);
    var st = { x: 0, y: 0, z: 1, w: 0, h: 0 };
    function lay() {
      var vw = view.clientWidth || 300, vh = vw / (opts.aspect || 1);
      var base = Math.max(vw / st.w, vh / st.h);
      var s = base * st.z, iw = st.w * s, ih = st.h * s;
      st.x = Math.min(0, Math.max(vw - iw, st.x));
      st.y = Math.min(0, Math.max(vh - ih, st.y));
      img.style.width = iw + "px"; img.style.height = ih + "px";
      img.style.transform = "translate(" + st.x + "px," + st.y + "px)";
      st.scale = s; st.vw = vw; st.vh = vh;
    }
    var reader = new FileReader();
    reader.onload = function () { img.onload = function () { st.w = img.naturalWidth; st.h = img.naturalHeight; lay(); }; img.src = reader.result; };
    reader.readAsDataURL(file);
    zoom.addEventListener("input", function () {
      var old = st.scale; st.z = parseFloat(zoom.value); lay();
      var k = st.scale / old; st.x = st.vw / 2 - (st.vw / 2 - st.x) * k; st.y = st.vh / 2 - (st.vh / 2 - st.y) * k; lay();
    });
    var drag = null;
    view.addEventListener("pointerdown", function (e) { drag = { x: e.clientX - st.x, y: e.clientY - st.y }; view.setPointerCapture && view.setPointerCapture(e.pointerId); });
    view.addEventListener("pointermove", function (e) { if (!drag) return; st.x = e.clientX - drag.x; st.y = e.clientY - drag.y; lay(); });
    view.addEventListener("pointerup", function () { drag = null; });
    no.addEventListener("click", function () { host.innerHTML = ""; if (onCancel) onCancel(); });
    ok.addEventListener("click", function () {
      var outW = opts.width || 800, outH = Math.round(outW / (opts.aspect || 1));
      var cv = document.createElement("canvas"); cv.width = outW; cv.height = outH;
      var k = outW / st.vw;
      cv.getContext("2d").drawImage(img, st.x * k, st.y * k, st.w * st.scale * k, st.h * st.scale * k);
      host.innerHTML = "";
      onDone(cv.toDataURL("image/jpeg", 0.88));
    });
  }

  // Undo and redo for the editor: push the card after each change.
  function history(limit) {
    var past = [], future = [];
    return {
      push: function (state) { past.push(JSON.stringify(state)); if (past.length > (limit || 100)) past.shift(); future = []; },
      undo: function (now) { if (!past.length) return null; future.push(JSON.stringify(now)); return JSON.parse(past.pop()); },
      redo: function (now) { if (!future.length) return null; past.push(JSON.stringify(now)); return JSON.parse(future.pop()); },
      canUndo: function () { return past.length > 0; },
      canRedo: function () { return future.length > 0; }
    };
  }

  root.KineticSections = { mount: mount, rewardPicker: rewardPicker, pickForm: pickForm, cropImage: cropImage, history: history, withUtm: withUtm };
})(typeof window !== "undefined" ? window : this);
