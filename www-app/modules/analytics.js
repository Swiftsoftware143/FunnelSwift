function LWGate(){
  var p=U&&U.current_plan;
  if(!p) return true;
  var f=p.features,v=(f&&f.webhooks!==undefined&&f.webhooks!==null)?f.webhooks:p.has_webhooks;
  return v===true||v==="true"||v===1||v==="1";
}
/* === ANALYTICS — the workspace's OWN card performance =====================================
   `GET /api/v1/analytics/overview` (card_analytics_handler::get_tenant_analytics) has existed
   with NO screen: the operator console reads it, and a workspace could not see its own views,
   clicks or shares anywhere. A backend route with no UI is a defect; this is the screen.
   The route is plan-gated (`has_analytics`), so the plan is read FIRST and a workspace without
   the feature gets an honest upgrade pane instead of a call the middleware refuses. */
function HASAN(){
  var p=U&&U.current_plan;
  if(!p) return true;                       // unknown plan: let the API be the judge
  var f=p.features,v=(f&&f.analytics!==undefined&&f.analytics!==null)?f.analytics:p.has_analytics;
  return v===true||v==="true"||v===1||v==="1";
}
function ANUP(){
  /* The refusal pane, reached two ways: the plan pre-check below, and a 402 from the route itself.
     The second way is the ONLY one a workspace with no plan row ever takes — HASAN() has no
     feature map to read and lets the API judge — and until 2026-10-30 the catch returned early
     leaving `#ct` on `<div class="loading">Loading...</div>` for ever once the upgrade dialog
     api() opens was dismissed (measured live on a workspace with no plan row). Both paths render
     here, and the sentence names the tier the SERVER says this workspace runs on
     (`/auth/me.plan_effective_name`, the same field the Upgrade view quotes) rather than guessing
     "Free": a tenant with no plan assigned is told exactly that, and which tier applies meanwhile. */
  var p=U&&U.current_plan, eff=U&&(U.plan_effective_name||U.plan_name);
  var who=(p&&p.name)?('This workspace is on <strong>'+X(p.name)+'</strong>.')
    :(eff?('This workspace has no plan chosen yet, so it runs on <strong>'+X(eff)+'</strong> — the tier this app applies to a workspace without a plan.')
         :'This workspace has no plan chosen yet.');
  var ct=$("ct"); if(!ct) return;
  ct.innerHTML='<div class="cc"><h3>Analytics</h3>'
    +'<p style="color:#64748b;font-size:13px;padding:4px 0">Views, clicks and the cards that earn them are part of the paid plans. '+who+'</p>'
    +'<button class="btn btn-p" onclick="S(\'upgrade\')" style="margin-top:8px">See the plans</button></div>';
}
function LAAN(){
  if(!HASAN()){ ANUP(); return; }
  function stat(label,val){
    return '<div class="cc" style="flex:1;min-width:130px;margin:0">'
      +'<p style="margin:0;color:#64748b;font-size:12px;text-transform:uppercase;letter-spacing:.04em">'+label+'</p>'
      +'<p style="margin:6px 0 0;font-size:24px;font-weight:700">'+val+'</p></div>';
  }
  api("/api/v1/analytics/overview").then(function(d){
    d=d||{};
    function n(v){return (typeof v==="number")?v:(parseInt(v,10)||0);}
    var cards=Array.isArray(d.top_cards)?d.top_cards:[];
    var rows=cards.map(function(c){
      return '<tr><td>'+X(c.card_title||"—")+'</td><td>'+(c.card_type?X(c.card_type):"—")+'</td>'
        +'<td style="text-align:right">'+n(c.views)+'</td>'
        +'<td style="text-align:right">'+n(c.clicks)+'</td>'
        +'<td style="text-align:right">'+n(c.shares)+'</td></tr>';
    }).join("");
    $("ct").innerHTML='<div class="cc"><h3>Analytics</h3>'
      +'<p style="color:#64748b;font-size:13px;margin-bottom:12px">How your cards performed — every view, click, share and exit recorded against this workspace.</p>'
      +'<div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:16px">'
      +stat("Cards",n(d.total_cards))+stat("Active cards",n(d.active_cards))
      +stat("Views",n(d.total_views))+stat("Clicks",n(d.total_clicks))
      +stat("Shares",n(d.total_shares))+stat("Exits",n(d.total_leaves))
      +stat("Unique visitors",n(d.unique_visitors))
      +'</div>'
      +(rows?'<table><tr><th>Card</th><th>Type</th><th style="text-align:right">Views</th>'
             +'<th style="text-align:right">Clicks</th><th style="text-align:right">Shares</th></tr>'+rows+'</table>'
            :'<p style="color:#64748b;padding:18px;text-align:center">No card traffic recorded yet. Share a card and its views appear here.</p>')
      +'</div>';
  }).catch(function(e){
    /* A 402 here is the plan gate refusing the route, not a read failure: api() has already opened
       the upgrade dialog, and the pane lands BEHIND it so the screen still explains itself once the
       dialog is dismissed (it used to return early and sit on "Loading..." for ever). */
    if(String((e&&e.message)||"")==="upgrade_required"){ ANUP(); return; }
    $("ct").innerHTML='<div class="cc"><h3>Analytics</h3><p style="color:#dc2626">Could not read your analytics: '
      +X((e&&e.message)||"unknown error")+'</p></div>';
  });
}
/* ── Insights: WHICH SOURCE CONVERTS (cron 2026-11-01) ─────────────────────────────────────────
   GET /api/v1/insights answered one number and no console called it, while the user guide tells a
   customer to compare traffic sources "via Insights". This renders the measurement that route now
   returns: every source with its leads, converted count and rate, the daily trend and the status
   mix. No number here is computed in the browser — the server's figure is what is shown. */
function LINS(days){
  var win=days||30;
  function n(v){return (typeof v==="number")?v:(parseInt(v,10)||0);}
  function stat(label,val){
    return '<div class="cc" style="flex:1;min-width:130px;margin:0">'
      +'<p style="margin:0;color:#64748b;font-size:12px;text-transform:uppercase;letter-spacing:.04em">'+label+'</p>'
      +'<p style="margin:6px 0 0;font-size:24px;font-weight:700">'+val+'</p></div>';
  }
  function winbtn(k,l){return '<button class="btn btn-sm'+(k===win?'':' btn-ghost')+'" onclick="LINS('+k+')">'+l+'</button>';}
  api("/api/v1/insights?days="+win).then(function(d){
    d=d||{};
    var src=Array.isArray(d.sources)?d.sources:[];
    var rows=src.map(function(s){
      return '<tr><td>'+X(s.source||"(direct)")+'</td>'
        +'<td style="text-align:right">'+n(s.leads)+'</td>'
        +'<td style="text-align:right">'+n(s.converted)+'</td>'
        +'<td style="text-align:right">'+n(s.conversion_rate)+'%</td>'
        +'<td>'+(s.last_lead_at?TSFMT(s.last_lead_at,1):'&mdash;')+'</td></tr>';
    }).join("");
    var dd=Array.isArray(d.by_day)?d.by_day:[];
    var drows=dd.map(function(x){
      return '<tr><td>'+X(x.day||"")+'</td><td style="text-align:right">'+n(x.leads)+'</td></tr>';
    }).join("");
    var st=Array.isArray(d.statuses)?d.statuses:[];
    var srows=st.map(function(x){
      return '<tr><td>'+X(x.status||"(unset)")+'</td><td style="text-align:right">'+n(x.leads)+'</td></tr>';
    }).join("");
    $("ct").innerHTML='<div class="cc"><h3>Insights</h3>'
      +'<p style="color:#64748b;font-size:13px;margin-bottom:10px">Which traffic source actually converts. Every lead counts under the source recorded when it was captured &mdash; give each channel its own link slug and the comparison is per channel.</p>'
      +'<div style="display:flex;gap:8px;margin-bottom:14px">'+winbtn(7,'7 days')+winbtn(30,'30 days')+winbtn(90,'90 days')+'</div>'
      +'<div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:16px">'
      +stat('Leads in window',n(d.window_leads))+stat('Converted',n(d.converted))
      +stat('Conversion rate',n(d.conversion_rate)+'%')+stat('All-time leads',n(d.total_leads))
      +'</div>'
      +(rows?'<h4 style="margin:0 0 8px">By source</h4><table><tr><th>Source</th><th style="text-align:right">Leads</th><th style="text-align:right">Converted</th><th style="text-align:right">Rate</th><th>Last lead</th></tr>'+rows+'</table>'
            :'<p style="color:#64748b;padding:18px;text-align:center">No leads captured in the last '+win+' days. Share a card or a lead form and the source it came from appears here.</p>')
      +(drows?'<h4 style="margin:18px 0 8px">Day by day</h4><table><tr><th>Day</th><th style="text-align:right">Leads</th></tr>'+drows+'</table>':'')
      +(srows?'<h4 style="margin:18px 0 8px">Where they stand</h4><table><tr><th>Status</th><th style="text-align:right">Leads</th></tr>'+srows+'</table>':'')
      +'</div>';
  }).catch(function(e){
    $("ct").innerHTML='<div class="cc"><h3>Insights</h3><p style="color:#dc2626">Could not read your insights: '+X((e&&e.message)||"unknown error")+'</p></div>';
  });
}
/* THE STATUS COLUMN TELLS THE TRUTH ABOUT DELIVERY (2026-11-28). It used to print Active/Inactive and
   nothing else, so a webhook whose every delivery its own endpoint refused looked exactly as healthy as
   one that works: measured on this install, 24 failed attempts in 24 hours (404 from the receiving
   workflow) while the row read "Active", and the failures were visible only inside the Log drawer.
   `last_delivery` is the newest attempt the app recorded for this webhook (GET /api/v1/webhooks);
   absent or null means nothing has ever been attempted, and then nothing is claimed. */
function deliveryChip(d){
  if(!d||!d.status)return '';
  var when=d.delivered_at?(' · '+TSFMT(d.delivered_at,0)):'';
  var code=(d.status_code!==null&&d.status_code!==undefined)?(' ('+d.status_code+')'):'';
  if(d.status==='failed')
    return '<div style="margin-top:4px"><span class="badge br" data-webhook-delivery="failed">Last delivery failed'+code+when+'</span></div>';
  if(d.status==='success')
    return '<div style="margin-top:4px"><span class="badge bg" data-webhook-delivery="success">Last delivery ok'+when+'</span></div>';
  return '<div style="margin-top:4px"><span class="badge bb" data-webhook-delivery="'+X(d.status)+'">Delivery '+X(d.status)+when+'</span></div>';
}
