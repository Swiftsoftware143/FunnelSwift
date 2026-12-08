/* Playbooks — the strategy-as-data screen (kanban t_8d827f42).
 *
 * One screen for the whole library: every playbook with its ONE goal, its last-30-days result,
 * its version history, and its on/off switch. Opening one shows the full record as editable JSON —
 * saving writes a NEW VERSION, no deploy — plus who is enrolled and what happened to each message.
 *
 * The screen also carries the two things a person needs to trust the pipe: the ingest address to
 * hand to whoever owns the checkout, and a Test event button that posts a real event through the
 * real door. Nothing here invents data: every number is read back from the API.
 */
var PB_METRICS = {
  recovered_revenue_cents: "Recovered revenue",
  recovered_orders: "Recovered orders",
  purchases: "Purchases",
  bookings: "Bookings",
  replies: "Replies"
};

function pbMoney(c){
  var n = Number(c || 0);
  return "$" + (n / 100).toFixed(2);
}

function pbGoalText(g, r){
  if(!g) return "—";
  var label = PB_METRICS[g.metric] || g.metric;
  if(g.metric === "recovered_revenue_cents"){
    return label + ": " + pbMoney(r ? r.achieved : 0) + " of " + pbMoney(g.target);
  }
  return label + ": " + (r ? r.achieved : 0) + " of " + g.target;
}

function pbStatus(s){
  var bg = s === "active" ? "#dcfce7" : (s === "stopped" ? "#fee2e2" : "#f1f5f9");
  var fg = s === "active" ? "#166534" : (s === "stopped" ? "#991b1b" : "#475569");
  return '<span style="background:' + bg + ';color:' + fg + ';padding:2px 9px;border-radius:10px;font-size:11px;font-weight:600">' + X(s) + "</span>";
}

function LPB(){
  var c = $("ct");
  c.innerHTML = '<div class="cc">'
    + '<div style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap">'
    + '<div><h3 style="margin:0">Playbooks</h3>'
    + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">A playbook is a standing strategy this workspace runs: one goal, an audience rule, a sequence of steps, and the conditions that stop it. Editing one saves a new version — nothing needs a deploy.</p></div>'
    + '<button class="btn btn-o" id="pb-refresh">Refresh</button></div>'
    + '<div id="pb-msg" style="display:none;margin-top:12px;font-size:13px"></div>'
    + '<div id="pb-list" style="margin-top:16px"><div class="loading">Loading...</div></div>'
    + '<div id="pb-detail" style="margin-top:18px"></div>'
    + '</div>';

  var msg = function(t, ok){
    var m = $("pb-msg");
    if(!m) return;
    m.style.display = t ? "block" : "none";
    m.style.color = ok ? "#166534" : "#b91c1c";
    m.textContent = t || "";
  };

  function ingestBox(url, contract){
    var h = '<div class="card" style="margin-top:16px"><h3 style="margin:0 0 8px">Incoming events</h3>'
      + '<p style="color:#64748b;font-size:13px;margin:0 0 8px">Give this address to whoever owns your checkout or call system (Mintbird, PopLinks, PageSprout, MissedCall). One JSON event per post; the event id they send is the idempotency key, so a provider retry never sends a second message.</p>'
      + '<input class="input" id="pb-ingest-url" style="width:100%" readonly value="' + X(url || "") + '">'
      + '<p style="color:#64748b;font-size:12px;margin:8px 0 0">Stop events use the same address and the same shape — for example <code>{ "event": "purchase.completed", "event_id": "ord_1042", "source": "poplinks", "subject": { "email": "buyer@example.com" }, "payload": { "amount_cents": 12500 } }</code>.</p>';
    if(contract && contract.stop_example){
      h += '<p style="color:#64748b;font-size:12px;margin:4px 0 0">An abandoned checkout looks like: <code>' + X(JSON.stringify(contract)) + "</code></p>";
    }
    return h + "</div>";
  }

  function testBox(first){
    if(!first) return "";
    return '<div class="card" style="margin-top:16px"><h3 style="margin:0 0 8px">Send a test event</h3>'
      + '<p style="color:#64748b;font-size:13px;margin:0 0 8px">Posts a real event through the same door a partner uses. It is recorded in the inbox, the runner picks it up within 30 seconds, and any playbook joined to that event type starts. Use an address you control.</p>'
      + '<div style="display:flex;gap:8px;flex-wrap:wrap">'
      + '<input class="input" id="pb-ev-type" style="flex:1;min-width:180px" placeholder="event type (for example checkout.abandoned)">'
      + '<input class="input" id="pb-ev-email" style="flex:1;min-width:180px" placeholder="person\'s email">'
      + '<button class="btn" id="pb-ev-send">Send event</button></div></div>';
  }

  function load(){
    api("/api/v1/playbooks").then(function(d){
      var box = $("pb-list");
      if(!box || !box.parentNode) return;
      var rows = (d && Array.isArray(d.items)) ? d.items : [];
      if(!rows.length){
        box.innerHTML = '<div class="card"><p style="color:#64748b;font-size:13px;margin:0">No playbooks in this workspace yet.</p></div>';
        return;
      }
      var h = '<div class="card" style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:13px">'
        + '<thead><tr>'
        + '<th style="text-align:left;padding:8px 6px">Playbook</th>'
        + '<th style="text-align:left;padding:8px 6px">Goal</th>'
        + '<th style="text-align:left;padding:8px 6px">Last 30 days</th>'
        + '<th style="text-align:left;padding:8px 6px">Sent</th>'
        + '<th style="text-align:left;padding:8px 6px">Version</th>'
        + '<th style="text-align:left;padding:8px 6px">State</th>'
        + '<th style="text-align:left;padding:8px 6px"></th></tr></thead><tbody>';
      rows.forEach(function(r, i){
        var goal = r.goal || {};
        var res = r.result || {};
        var pct = (res.percent_of_target === null || res.percent_of_target === undefined) ? "" : " (" + res.percent_of_target + "% of target)";
        h += '<tr data-playbook="' + X(r.id) + '">'
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0"><div style="font-weight:600">' + X(r.name) + "</div>"
          + '<div style="color:#64748b;font-size:12px">' + X(r.slug || "") + "</div></td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0">' + X(pbGoalText(goal, res)) + "</td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0">' + X(((res.runs || 0) + " enrolled, " + (res.active_runs || 0) + " running, " + (res.stopped_runs || 0) + " stopped" + pct)) + "</td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0">' + X(String(res.messages_sent || 0)) + "</td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0">v' + X(String(r.version || 1)) + "</td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0">' + (r.enabled ? pbStatus("active") : pbStatus("off")) + "</td>"
          + '<td style="padding:8px 6px;border-top:1px solid #e2e8f0;white-space:nowrap">'
          + '<button class="btn btn-o" data-pb-toggle="' + i + '">' + (r.enabled ? "Switch off" : "Switch on") + "</button> "
          + '<button class="btn btn-o" data-pb-open="' + i + '">Open</button></td>'
          + "</tr>";
      });
      h += "</tbody></table></div>";
      h += ingestBox(d.ingest_url, d.inbox && d.inbox.length ? null : null);
      h += testBox(true);
      box.innerHTML = h;

      Array.prototype.forEach.call(box.querySelectorAll("[data-pb-toggle]"), function(b){
        b.onclick = function(){
          var r = rows[parseInt(b.getAttribute("data-pb-toggle"), 10)];
          if(!r) return;
          b.disabled = true;
          api("/api/v1/playbooks/" + encodeURIComponent(r.id) + "/enabled", {
            method: "POST",
            body: JSON.stringify({ enabled: !r.enabled })
          }).then(function(out){
            if(out && out.error){ msg(out.message || out.error, false); b.disabled = false; return; }
            msg(!r.enabled ? "Playbook switched on — new events will enrol." : "Playbook switched off — nobody new will be enrolled.", true);
            load();
          }).catch(function(e){
            msg("The switch could not be saved" + (e && e.message ? " — " + e.message : "") + ".", false);
            b.disabled = false;
          });
        };
      });
      Array.prototype.forEach.call(box.querySelectorAll("[data-pb-open]"), function(b){
        b.onclick = function(){ open(rows[parseInt(b.getAttribute("data-pb-open"), 10)].id); };
      });

      var send = $("pb-ev-send");
      if(send){
        send.onclick = function(){
          var t = ($("pb-ev-type").value || "").trim();
          var e = ($("pb-ev-email").value || "").trim();
          if(!t || !e){ msg("Give the event type and the person's email.", false); return; }
          send.disabled = true;
          api("/api/v1/playbook-events", {
            method: "POST",
            body: JSON.stringify({
              event: t,
              event_id: "console-" + Date.now(),
              source: "funnelswift-console",
              subject: { email: e, name: e.split("@")[0] },
              payload: { order_value_cents: 12500, product: "Test item" }
            })
          }).then(function(out){
            if(out && out.error){ msg(out.message || out.error, false); send.disabled = false; return; }
            msg(out.status === "duplicate" ? "That event was already received — nothing was queued twice." : "Event recorded. The runner picks it up within 30 seconds.", true);
            send.disabled = false;
          }).catch(function(err){
            msg("The event could not be recorded" + (err && err.message ? " — " + err.message : "") + ".", false);
            send.disabled = false;
          });
        };
      }
    }).catch(function(e){
      var box = $("pb-list");
      if(box) box.innerHTML = '<div class="card"><p style="color:#b91c1c;font-size:13px;margin:0">The playbooks could not be loaded' + (e && e.message ? " — " + e.message : "") + ".</p></div>";
    });
  }

  function open(id){
    var d = $("pb-detail");
    if(!d) return;
    d.innerHTML = '<div class="loading">Loading...</div>';
    api("/api/v1/playbooks/" + encodeURIComponent(id)).then(function(p){
      if(!p || p.error){ d.innerHTML = ""; msg(p && (p.message || p.error), false); return; }
      var res = p.result || {};
      var h = '<div class="card"><div style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap">'
        + '<div><h3 style="margin:0">' + X(p.name) + " <span style=\"color:#64748b;font-size:13px;font-weight:400\">v" + X(String(p.version)) + "</span></h3>"
        + '<p style="color:#64748b;font-size:13px;margin:6px 0 0">' + X(pbGoalText(p.goal, res)) + " over the last 30 days"
        + (res.percent_of_target !== null && res.percent_of_target !== undefined ? " — " + X(String(res.percent_of_target)) + "% of target" : "") + ".</p></div>"
        + '<button class="btn btn-o" id="pb-close">Close</button></div>'
        + '<div style="display:flex;gap:18px;flex-wrap:wrap;margin-top:12px;font-size:13px;color:#334155">'
        + "<div><strong>" + X(String(res.runs || 0)) + "</strong> enrolled</div>"
        + "<div><strong>" + X(String(res.active_runs || 0)) + "</strong> running</div>"
        + "<div><strong>" + X(String(res.stopped_runs || 0)) + "</strong> stopped by a stop condition</div>"
        + "<div><strong>" + X(String(res.messages_sent || 0)) + "</strong> messages sent</div>"
        + "<div><strong>" + X(String(res.messages_failed || 0)) + "</strong> failed</div>"
        + "</div></div>";

      // The record itself, editable. Saving writes a version; the old one stays in the history.
      h += '<div class="card" style="margin-top:14px"><h3 style="margin:0 0 8px">The record</h3>'
        + '<p style="color:#64748b;font-size:13px;margin:0 0 8px">Goal, audience rule, steps, stop conditions, variants. Save writes a new version — the running sequence keeps the version it started on, and nobody has to deploy anything.</p>'
        + '<textarea class="input" id="pb-doc" style="width:100%;min-height:300px;font-family:ui-monospace,Menlo,monospace;font-size:12px">' + X(JSON.stringify(p.doc, null, 2)) + "</textarea>"
        + '<div style="display:flex;gap:8px;margin-top:8px;flex-wrap:wrap">'
        + '<input class="input" id="pb-note" style="flex:1;min-width:200px" placeholder="what changed (shown in the version history)">'
        + '<button class="btn" id="pb-save">Save as new version</button></div>'
        + '<div id="pb-save-msg" style="display:none;margin-top:8px;font-size:13px"></div></div>';

      // Version history.
      var vs = Array.isArray(p.versions) ? p.versions : [];
      h += '<div class="card" style="margin-top:14px"><h3 style="margin:0 0 8px">Version history</h3>';
      if(!vs.length){
        h += '<p style="color:#64748b;font-size:13px;margin:0">No versions recorded.</p>';
      } else {
        h += '<table style="width:100%;border-collapse:collapse;font-size:13px"><thead><tr>'
          + '<th style="text-align:left;padding:6px">Version</th><th style="text-align:left;padding:6px">Changed</th>'
          + '<th style="text-align:left;padding:6px">By</th><th style="text-align:left;padding:6px">Note</th></tr></thead><tbody>';
        vs.forEach(function(v){
          h += '<tr><td style="padding:6px;border-top:1px solid #e2e8f0">v' + X(String(v.version)) + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + TSFMT(v.created_at, 0) + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + X(v.changed_by || "—") + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + X(v.note || "") + "</td></tr>";
        });
        h += "</tbody></table>";
      }
      h += "</div>";

      // Who is enrolled.
      h += '<div class="card" style="margin-top:14px"><h3 style="margin:0 0 8px">People in this playbook</h3>'
        + '<div id="pb-runs"><div class="loading">Loading...</div></div></div>';

      d.innerHTML = h;
      $("pb-close").onclick = function(){ d.innerHTML = ""; };
      var sm = function(t, ok){
        var m = $("pb-save-msg");
        if(!m) return;
        m.style.display = "block";
        m.style.color = ok ? "#166534" : "#b91c1c";
        m.textContent = t;
      };
      $("pb-save").onclick = function(){
        var raw = $("pb-doc").value;
        var parsed;
        try { parsed = JSON.parse(raw); }
        catch(e){ sm("That is not valid JSON — " + e.message, false); return; }
        $("pb-save").disabled = true;
        api("/api/v1/playbooks/" + encodeURIComponent(p.id), {
          method: "PUT",
          body: JSON.stringify({ doc: parsed, note: ($("pb-note").value || "").trim() })
        }).then(function(out){
          if(out && out.error){ sm(out.message || out.error, false); $("pb-save").disabled = false; return; }
          sm("Saved as version " + (out.version || "") + ".", true);
          load();
          open(p.id);
        }).catch(function(e){
          sm("The version could not be saved" + (e && e.message ? " — " + e.message : "") + ".", false);
          $("pb-save").disabled = false;
        });
      };

      api("/api/v1/playbooks/" + encodeURIComponent(p.id) + "/runs").then(function(r){
        var box = $("pb-runs");
        if(!box) return;
        var items = (r && Array.isArray(r.items)) ? r.items : [];
        if(!items.length){
          box.innerHTML = '<p style="color:#64748b;font-size:13px;margin:0">Nobody has been enrolled yet. An enrolment starts when an event of the trigger type arrives for somebody the audience rule matches.</p>';
          return;
        }
        var t = '<table style="width:100%;border-collapse:collapse;font-size:13px"><thead><tr>'
          + '<th style="text-align:left;padding:6px">Person</th><th style="text-align:left;padding:6px">State</th>'
          + '<th style="text-align:left;padding:6px">Stop reason</th><th style="text-align:left;padding:6px">Steps</th>'
          + '<th style="text-align:left;padding:6px">Started</th></tr></thead><tbody>';
        items.forEach(function(x){
          t += '<tr><td style="padding:6px;border-top:1px solid #e2e8f0">' + X(x.subject_key) + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + pbStatus(x.status) + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + X(x.stop_reason || "—") + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + X(String(x.sent || 0) + " of " + String(x.steps || 0) + " sent") + "</td>"
            + '<td style="padding:6px;border-top:1px solid #e2e8f0">' + TSFMT(x.started_at, 0) + "</td></tr>";
        });
        box.innerHTML = t + "</tbody></table>";
      }).catch(function(){
        var box = $("pb-runs");
        if(box) box.innerHTML = '<p style="color:#b91c1c;font-size:13px;margin:0">The enrolments could not be read.</p>';
      });

      if(d.scrollIntoView) d.scrollIntoView({ behavior: "smooth", block: "start" });
    }).catch(function(e){
      d.innerHTML = "";
      msg("That playbook could not be opened" + (e && e.message ? " — " + e.message : "") + ".", false);
    });
  }

  $("pb-refresh").onclick = function(){ load(); };
  load();
}
