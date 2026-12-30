
/* === DASHBOARD === */
var ST=null;
/* cron 2026-10-27 — a brand-new workspace landed on a dashboard of zeros with no next step:
   Total Leads 0, Cards 0, Recent Activity empty, and the three things a customer has to do first
   only discoverable by reading the sidebar. This card names them and links each to the screen that
   does it. It paints ONLY for a workspace with no cards, no leads and no lead forms — BOTH reads
   it depends on (/dashboard/stats and /me/usage) must have answered, so a failed read cannot make a
   busy workspace look new — and it removes itself the moment any of the three exists, so it never
   becomes permanent furniture. */
var paintStart=function(){
  var gs=$("gs"); if(!gs||!gs.parentNode) return;
  if(!ST) return;
  /* 2026-11-12 — the workspace's OWN plan decides which first step is real. Measured live on a
     Capture Free workspace: the plan strip one line above read "Cards not on this plan", while this
     card's first step was "Create a Kinetic Card" — "the fastest way to have a link" — and pressing
     it landed on the paywall. A step whose allowance is 0 is never offered as a to-do now; the paid
     capability is NAMED as an upgrade instead. The allowances are the same `current_plan` fields the
     strip reads, so the two cannot disagree. If the plan has not been read yet (`U` absent) this card
     keeps its old, complete list rather than hiding a step the workspace can really take. */
  if(!U){ api("/api/v1/auth/me").then(function(u){ if(u&&!u.error){U=u; paintStart();} }); }
  var forms=(USG&&USG.forms!=null)?Number(USG.forms):null;
  if(forms===null) return;                       /* /me/usage has not answered yet */
  var leads=Number(ST.total_leads||0), cards=Number(ST.cards_total||0);
  if(leads>0||cards>0||forms>0){ gs.innerHTML=''; return; }
  var cp=(U&&U.current_plan)||null;
  var allows=function(k){ if(!cp) return true; var v=cp[k]; return !(typeof v==="number"&&v===0); };
  var steps=[];
  if(allows("max_cards")) steps.push(["Create a Kinetic Card","One shareable page for your business — the fastest way to have a link to send people.","cards"]);
  steps.push(["Build a funnel page","A single page with a form; everyone who submits it becomes a lead in this workspace.","funnels"]);
  if(allows("max_forms")) steps.push(["Put a lead form on your own site","Paste the snippet from Lead Forms into your website; every form fill arrives in Leads with the tag you pick.","wtl"]);
  var paid=[];
  if(!allows("max_cards")) paid.push("Kinetic Cards");
  if(!allows("max_forms")) paid.push("Lead Forms");
  var words=["","One","Two","Three","Four"][steps.length]||String(steps.length);
  var h='<div class="card" data-first-steps="1" style="margin-bottom:16px">';
  h+='<h3 style="margin:0 0 2px">Get started</h3>';
  h+='<p style="color:#64748b;font-size:13px;margin:0 0 12px">'+words+' step'+(steps.length===1?'':'s')+' and this workspace is collecting leads. This card goes away once you have done any one of them.</p>';
  for(var i=0;i<steps.length;i++){
    h+='<div style="display:flex;gap:12px;align-items:flex-start;padding:10px 0'+(i?';border-top:1px solid #e2e8f0':'')+'">';
    h+='<div style="flex:0 0 24px;height:24px;border-radius:50%;background:#eef2ff;color:#4338ca;font-weight:700;font-size:12px;display:flex;align-items:center;justify-content:center">'+(i+1)+'</div>';
    h+='<div style="flex:1"><div style="font-weight:600;font-size:14px">'+X(steps[i][0])+'</div>';
    h+='<div style="color:#64748b;font-size:12px;margin:2px 0 6px;max-width:60ch">'+X(steps[i][1])+'</div>';
    h+='<button type="button" class="btn btn-sm" data-first-step="'+X(steps[i][2])+'" onclick="S(\''+steps[i][2]+'\')">'+X(steps[i][0])+'</button></div></div>';
  }
  if(paid.length){
    var pname=(U&&U.plan_name)||"your current plan";
    h+='<div style="border-top:1px solid #e2e8f0;padding-top:10px;font-size:12px;color:#64748b">'
      +X(paid.join(" and "))+(paid.length===1?' is':' are')+' not on '+X(pname)+'. '
      +'<a href="#" onclick="S(\'upgrade\');return false" style="color:#4338ca;font-weight:700">See the plans</a>.</div>';
  }
  h+='</div>';
  gs.innerHTML=h;
};
function D(){
  /* The workspace dashboard is FOUR tabs now (David, Dec 29): Overview (the analytics home with the
     plan strip, stat tiles, plan request, payments and invoices), Kinetic Cards, Funnels & forms,
     and Insights. Each tab reads its own real endpoints — no tab invents a number. The chosen tab is
     remembered in a session-global so an edit → save → S("cards") round-trip and back lands on the
     same tab. */
  var DASHTABS=[["overview","Overview"],["cards","Kinetic Cards"],["funnel","Funnels & forms"],["insights","Insights"]];
  var cur=window.__dashTab||"overview";
  var h='<div id="dash-tabs" style="display:flex;gap:6px;flex-wrap:wrap;margin:0 0 14px;border-bottom:2px solid #e2e8f0">';
  for(var ti=0;ti<DASHTABS.length;ti++){
    var k=DASHTABS[ti][0];
    h+='<button type="button" class="btn btn-sm'+(k===cur?'':' btn-o')+'" data-dash-tab="'+k+'" style="border-radius:8px 8px 0 0;border-bottom:none">'+DASHTABS[ti][1]+'</button>';
  }
  h+='</div><div id="dash-body"></div>';
  $("ct").innerHTML=h;
  var tbs=document.querySelectorAll("#dash-tabs [data-dash-tab]");
  for(var bi=0;bi<tbs.length;bi++){ (function(el,key){ el.onclick=function(){ window.__dashTab=key; D(); }; })(tbs[bi],DASHTABS[bi][0]); }
  var body=$("dash-body");
  if(cur==="cards") DCARDS(body);
  else if(cur==="funnel") DFUNNEL(body);
  else if(cur==="insights") DINSIGHTS(body);
  else DOVERVIEW(body);
}
function DOVERVIEW(body){
  body.innerHTML='<div id="pl"></div><div id="crm"></div><div id="whh"></div><div id="gs"></div><div id="prq"></div><div id="ph"></div><div id="inv"></div><div id="sr"></div><div id="da"></div>';
  /* kanban cron-1015 — this console's own help text promises "Your current plan is shown on the
     dashboard", and the dashboard showed only lead/card counts (the "Plans" tile is the tenant's
     own funnel-plan count, `d.plans_total`). The subscription plan is already in this page: the
     shell holds the /api/v1/auth/me payload in `U` (`plan_name` + `current_plan`, the row the
     account is actually subscribed to). So this strip quotes the server, and if no plan was read it
     renders NOTHING rather than inventing one. `U` may not have resolved when this tab paints, so an
     absent `U` re-reads /auth/me and paints when it lands. */
  var pl=$("pl");
  var paintPlan=function(u){
    if(!pl||!pl.parentNode) return;
    var cp=(u&&u.current_plan)||null;
    var pn=(u&&u.plan_name)||(cp&&cp.name)||'';
    /* A workspace with NO active subscription used to be told it was on a tier called "Free" — a
       name this install's catalogue does not contain (its price-0 rows are Capture Free and Kinetic
       Free), and one the gates do not enforce either. `/auth/me` now answers plan_name:null plus
       plan_assigned:false for that state, and this card says so in the same words the operator's
       Tenants list uses, instead of inventing a level (measured live 2026-10-28: 7 of 13
       workspaces were in that state). A workspace on a real free tier still reads its own tier. */
    var unassigned=(!pn && !!u && u.plan_assigned===false);
    if(!pn && !unassigned) return;
    var q=function(v){return (v===null||v===undefined)?"\u221e":v;};
    var h='<div class="card" style="margin-bottom:16px;display:flex;align-items:center;justify-content:space-between;gap:14px;flex-wrap:wrap">';
    h+='<div><h3 style="margin:0 0 2px">Your Plan</h3>';
    h+='<div style="font-size:20px;font-weight:800">'+X(unassigned?"No plan assigned":pn)+'</div>';
    /* THE TERM THIS WORKSPACE IS BILLED ON (2026-11-10). `/auth/me` now carries the subscription's OWN
       term (`tenant_plan_subscriptions.billing_cycle`, migration 125) inside `current_plan`, because
       until this the customer had to INFER their term from the price and the operator's queue was the
       only place it was written down. Rendered only for a PAID row: the free tiers' 'month' default
       would otherwise tell a non-paying workspace it is billed monthly, which is the same class of
       lie as calling it "Free". A missing or unknown term renders nothing. */
    if(cp&&Number(cp.price)>0){
      var cyc=String(cp.billing_cycle||'');
      if(cyc==='year'||cyc==='month'){
        var cycAmt=(cyc==='year'?(cp.annual_price||cp.price):cp.price);
        h+='<div data-plan-term="'+X(cyc)+'" style="color:#475569;font-size:13px;margin-top:2px">Billed '
          +(cyc==='year'?'yearly':'monthly')
          +(Number(cycAmt)>0?(' \u2014 $'+Number(cycAmt).toFixed(2)+(cyc==='year'?' / year':' / month')):'')
          +'</div>';
      }
    }
    if(unassigned){h+='<div style="color:#92400e;font-size:12px;margin-top:4px;max-width:52ch">'+(u&&u.plan_effective_name?('This workspace has no plan chosen yet, so it runs on '+X(u.plan_effective_name)+' \u2014 the tier this app applies to a workspace without a plan. '):('This workspace has no plan chosen yet, so its limits are not set. '))+'Choose a plan and our team puts it on your workspace \u2014 nothing is charged until you ask.</div>';}
    if(cp){
      /* kanban cron-1016 — GET /api/v1/me/usage answered this workspace's own live counts and had
         NO caller on any served page (measured 2026-10-16, grep over every served root), while this
         card already named the allowances. Each figure is now the server's own count beside the
         allowance THIS plan row carries (`current_plan`), so what a tenant reads here and what the
         gate compares come from one pair of reads. Every counter this card names now has a usage
         key — QR codes joined last, once `/me/usage` grew the arm the gate already used — and an
         unread usage payload still renders the allowance exactly as before. */
      var pairs=[["Leads","max_leads","leads"],["Cards","max_cards","cards"],["Forms","max_forms","forms"],["QR codes","max_qr_codes","qr_codes"],["Card scans","max_ocr_scans","ocr_scans"],["Tags","max_tags","tags"],["Domains","max_custom_domains","domains"],["Team","max_team_members","team"]];
      var bits=[];
      for(var pi=0;pi<pairs.length;pi++){var lim=cp[pairs[pi][1]],uk=pairs[pi][2],uu=(uk&&USG&&USG[uk]!==undefined)?USG[uk]:null;
        // `-1` is this app's storage convention for "unlimited" (kinetic-pro's max_leads / max_tags).
        // A zero allowance is words, not "0/0": the plan does not grant the thing at all. A negative
        // one is the SAME thing the NULL case means, so it renders the same glyph instead of a
        // literal "-1" on the customer's own dashboard (kanban t_8724c2bf).
        var limTxt=(lim===null||lim===undefined)?"\u221e":(Number(lim)<0?"\u221e":(lim===0?"not on this plan":String(lim)));
        var over=(uu!==null&&typeof lim==="number"&&lim>0&&uu>lim)?" \u26a0":"";
        var zeroAllow=(lim!==null&&lim!==undefined&&Number(lim)===0);bits.push(X(pairs[pi][0])+" "+((zeroAllow||uu===null)?limTxt:(uu+" / "+limTxt))+over);}
      h+='<div style="color:#64748b;font-size:12px;margin-top:4px">'+bits.join(" \u00b7 ")+'</div>';
      /* 2026-11-18 — the ACTION-BUTTON allowance is a live gate on this app
         (`features::enforce_action_button_limit`, which refuses with "Action buttons are not
         included in your plan" / "Action buttons limit reached (n/m)"), yet this strip never
         named it, so the one screen that sells an upgrade was silent about the limit a Capture
         customer meets first: capture-free and capture-starter both carry
         `max_action_buttons = 0`, and the console never said so. The figure is read from the SAME
         `current_plan` row the gate resolves, so the words here and the refusal cannot disagree.
         `-1` is unlimited and `0` is "not on this plan" — the same convention the strip uses; a
         NULL means this plan sets no action-button limit, so no claim is made. */
      var abt=cp.max_action_buttons;
      if(abt!==null&&abt!==undefined){
        var abtTxt=(Number(abt)<0)?'unlimited':(Number(abt)===0?'not on this plan':'up to '+abt+' per card');
        h+='<div data-plan-action-buttons="'+X(String(abt))+'" style="color:#64748b;font-size:12px;margin-top:2px">Action buttons '+X(abtTxt)+'</div>';
      }
      /* 2026-11-08 — an allowance the customer has USED UP was only ever a fraction in the strip
         above ("Tags 2 / 2"), so the one screen that decides whether they buy made them read a
         number and guess. This names it in the same words the refusal uses and offers the plans.
         Every figure is the pair already read for the strip; nothing is computed here. */
      var usedUp=[];
      for(var pi2=0;pi2<pairs.length;pi2++){var lim2=cp[pairs[pi2][1]],uu2=(USG&&USG[pairs[pi2][2]]!==undefined)?USG[pairs[pi2][2]]:null;
        if(pairs[pi2][1]!=="max_team_members"&&uu2!==null&&typeof lim2==="number"&&lim2>0&&uu2>=lim2) usedUp.push(pairs[pi2][0].toLowerCase()+" ("+uu2+"/"+lim2+")");}
      if(usedUp.length){h+='<div style="color:#92400e;background:#fffbeb;border:1px solid #fde68a;border-radius:8px;padding:8px 10px;font-size:12px;margin-top:8px;max-width:60ch">You have used all of your '+X(usedUp.join(", "))+' on '+X(pn)+'. Removing one frees a slot \u2014 or <a href="#" onclick="S(\'upgrade\');return false;" style="color:#92400e;font-weight:700">see the plans that include more</a>.</div>';}
    }
    /* Tell the truth BEFORE the press when the install cannot take money. `configured === false` is
       the same ladder arm that answers the sale 503, so this sentence and the refusal cannot
       disagree; when the operator adds a provider key the sentence (and the button label) revert on
       the next load with no deploy. */
    /* 2026-11-16 — `configured === false` is ONE arm of the ladder, not the whole answer. A plan can
       carry its own hosted payment page (`plans.purchase_url`), and the till hands the buyer straight
       to it with no provider key at all, so an install that answers `configured:false` can still SELL.
       Reading `configured` alone told the customer "upgrades are not switched on … no charge is made"
       while a working payment page sat on the plan — a strip that talked the buyer out of a purchase
       this install could complete. The server now answers `upgrade_path` (checkout | payment_link |
       request) and only `request` means nothing can take money. The fallback keeps an older server's
       answer honest. */
    var payOff=(PAYCFG&&(PAYCFG.upgrade_path?PAYCFG.upgrade_path==='request':PAYCFG.configured===false));
    if(payOff){h+='<div style="color:#92400e;font-size:12px;margin-top:6px;max-width:52ch">Plan changes are switched on by our team for now. Pick a plan and we\'ll set it up for you. Nothing is charged until then.</div>';}
    h+='</div><button class="btn" onclick="S(\'upgrade\')" style="padding:10px 16px">'+(payOff?'Choose a plan &amp; request it':'View plans &amp; upgrade')+'</button></div>';
    pl.innerHTML=h;
  };
  if(U) paintPlan(U); else api("/api/v1/auth/me").then(function(u){ if(u&&!u.error){U=u; paintPlan(u);} });
  // The usage half of the same strip: fetched on every dashboard load, and the card repaints when
  // it lands (paintPlan guards on the node still being attached, so a tab switch is safe).
  api("/api/v1/me/usage").then(function(d){ if(d&&!d.error){USG=d; paintPlan(U); paintStart();} });
  /* The money half: whether a press on this card would actually reach a provider. Read once per
     load, repaint when it lands (paintPlan guards on the node still being attached). */
  api("/api/v1/checkout/status").then(function(c){ if(c&&!c.error){PAYCFG=c; paintPlan(U);} });
  /* cron 2026-10-19 — the ask a workspace filed on the Upgrade screen was invisible here. A customer
     who requested a paid plan saw the SAME "Your Plan / Free" strip on their home screen, with no
     sign that anything was waiting on our side, while the row the operator acts on sat in a queue
     only the operator could see. This paints the newest ask: an unanswered one carries the status
     and the way to take it back (DELETE /plan-requests/:id), and an answered one carries the
     operator's note, so the answer reaches the screen the customer actually lands on. Nothing is
     invented when the read fails or the workspace has never asked. */
  api("/api/v1/plan-requests").then(function(d){
    var box=$("prq"); if(!box||!box.parentNode) return;
    var rows=(d&&Array.isArray(d.requests))?d.requests:[];
    if(!rows.length) return;
    var q=rows[0];
    var st=String(q.status||'open');
    var label={open:'With our team',contacted:'We have contacted you',closed:'Closed',done:'Closed',declined:'Closed',withdrawn:'Withdrawn by you'}[st]||st;
    var chipBg=(st==='closed'||st==='done'||st==='declined'||st==='withdrawn')?'#f1f5f9':(st==='contacted'?'#dbeafe':'#fef3c7');
    var chipFg=(st==='closed'||st==='done'||st==='declined'||st==='withdrawn')?'#475569':(st==='contacted'?'#1e40af':'#92400e');
    var h='<div class="card" data-plan-request-card="'+X(q.id)+'" style="margin-bottom:16px">';
    h+='<div style="display:flex;justify-content:space-between;gap:12px;align-items:center;flex-wrap:wrap">';
    h+='<div><h3 style="margin:0 0 2px">Your plan request</h3><div style="font-size:16px;font-weight:700">'+X(q.plan_name||q.plan_slug||'')+(q.billing_cycle?' <span data-plan-request-term="'+X(q.billing_cycle)+'" style="font-size:10px;font-weight:700;padding:1px 6px;border-radius:4px;background:'+(q.billing_cycle==='yearly'?'#dcfce7':'#f1f5f9')+';color:'+(q.billing_cycle==='yearly'?'#166534':'#475569')+'">'+X(q.billing_cycle==='yearly'?'Yearly':'Monthly')+'</span>':'')+'</div>';
    h+='<div style="color:#64748b;font-size:12px;margin-top:2px">Filed '+TSFMT(q.created_at,0)+'</div></div>';
    h+='<span data-plan-request-state="'+X(st)+'" style="background:'+chipBg+';color:'+chipFg+';padding:3px 10px;border-radius:10px;font-size:11px;font-weight:600">'+X(label)+'</span></div>';
    if(q.reply){h+='<div style="margin-top:10px;background:#f8fafc;border-left:3px solid #4f46e5;padding:8px 10px;border-radius:0 6px 6px 0;font-size:13px;color:#334155;white-space:pre-wrap"><strong style="display:block;font-size:11px;color:#64748b;margin-bottom:2px">Note from our team</strong>'+X(q.reply)+'</div>';}
    h+='<div style="margin-top:10px;display:flex;gap:8px;flex-wrap:wrap">';
    if(st==='open'||st==='contacted'){
      h+='<button class="btn" data-withdraw-plan-request="'+X(q.id)+'" onclick="withdrawPlanRequest(\''+X(q.id)+'\')">Withdraw this request</button>';
    }
    h+='<button class="btn btn-o" onclick="S(\'upgrade\')">Open the Upgrade screen</button></div>';
    /* WHERE TO SEND THE MONEY, on the home screen too (2026-11-16). The same words the Upgrade
       screen paints, from the same answer (GET /plan-requests now carries them): a customer who
       lands here after asking to buy must not have to hunt the Upgrade tab - or an email - for
       them. Absent/empty = nothing is painted and the card is exactly what it was. */
    var pay=String((d&&d.payment_instructions)||'').trim();
    if(pay){
      h+='<div data-how-to-pay="1" style="margin-top:10px;border:1px solid #bfdbfe;background:#eff6ff;border-radius:10px;padding:12px 14px">'
        +'<div style="font-weight:700;color:#1e3a8a;margin:0 0 6px;font-size:13px">How to pay now</div>'
        +'<div data-how-to-pay-text="1" style="white-space:pre-wrap;font-size:13px;line-height:1.5;color:#1e293b">'+X(pay)+'</div></div>';
    }
    h+='</div>';
    box.innerHTML=h;
  });
  /* The dashboard's own withdraw control. It calls the SAME endpoint the Upgrade screen's control
     calls (one write path, so the two screens cannot disagree) and repaints this tab from the server
     afterwards, so what is shown is the row that is now stored. */
  /* ── PAYMENT HISTORY (2026-11-18) ────────────────────────────────────────────────────────────
     GET /api/v1/checkout/sessions is this app's own read of what the workspace has tried to buy
     (tenant-scoped on the server, so it can only ever return our own rows). It had NO caller on
     any page a CUSTOMER sees: only the operator's console listed those rows, so a workspace whose
     press never reached a till — or whose plan was bought through the operator's own payment page —
     had no screen that said so, and the only trace was a queue the customer cannot open. This is
     the same read, with the same honesty: nothing is computed here (the amount, its currency and
     the outcome are the row's own values), an unknown outcome is printed rather than guessed at,
     and a FAILED read paints NOTHING so an error is never dressed up as "no payments yet". */
  var PAY_MONTHS=['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'];
  /* Dates in the payment table on ONE line, named like the mockup wants: "Nov 20, 2026". */
  var payDate=function(v){var d=_tsft(v);if(!d)return v?String(v):'\u2014';return PAY_MONTHS[d.getMonth()]+' '+d.getDate()+', '+d.getFullYear();};
  var payMoney=function(r){
    var amt=r&&r.amount, cur=String((r&&r.currency)||'').toUpperCase();
    if(amt===null||amt===undefined||amt==='') return '\u2014';
    var n=Number(amt);
    if(isNaN(n)) return String(amt)+(cur&&cur!=='USD'?(' '+cur):'');
    return (cur&&cur!=='USD')?(n.toFixed(2)+' '+cur):('$'+n.toFixed(2));
  };
  var payWhat=function(r){
    var n=String((r&&r.plan_name)||'').trim();
    if(n) return n;
    // A session recorded before (or without) a catalogue row still names the plan it asked for.
    var sl=String((r&&r.plan_slug)||'').trim();
    if(sl) return sl;
    var t=String((r&&r.purchasable_type)||'').trim();
    if(t&&t!=='plan') return 'Your '+t;
    // Nothing on the row identifies what was bought. Say that, rather than "Your plan" next to 0.00.
    return 'Plan not named';
  };
  var payState=function(r){
    var st=String((r&&r.status)||'').trim().toLowerCase();
    var m={completed:'Paid',paid:'Paid',succeeded:'Paid',
           pending:'Waiting for payment',payment_link:'Payment page opened',
           provider_missing:'Could not start \u2014 payments are not switched on yet',
           provider_error:'Could not start \u2014 the payment provider refused the request',
           expired:'Payment link expired',failed:'Did not go through',
           refunded:'Refunded',cancelled:'Cancelled',canceled:'Cancelled'};
    return m[st]||(st?st.replace(/_/g,' '):'\u2014');
  };
  api("/api/v1/checkout/sessions").then(function(d){
    var box=$("ph"); if(!box||!box.parentNode) return;
    var rows=(d&&Array.isArray(d.sessions))?d.sessions:[];
    var good=[], failed=[];
    rows.forEach(function(r){ (String((r&&r.status)||'').trim().toLowerCase()==='failed'?failed:good).push(r); });
    var PER=10;
    /* Failed attempts fold behind ONE summary line (David, Dec 29) — a workspace that tried and
       failed to pay eleven times must not look like eleven unpaid bills; it is one collapsed
       "didn't go through" line that expands to the individual attempts. The rows that DID clear
       (or are still pending) are paged ten at a time. */
    function failedRow(){
      if(!failed.length) return '';
      var rh='';
      for(var i=0;i<failed.length;i++){
        var r=failed[i]||{};
        rh+='<tr data-payment-row="'+X(r.id||'')+'"><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payDate(r.created_at))+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payWhat(r))+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payMoney(r))+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payState(r))+'</td></tr>';
      }
      return '<details style="margin:0 0 10px;border:1px solid #fde68a;background:#fffbeb;border-radius:8px;padding:8px 10px">'
        +'<summary style="cursor:pointer;font-size:13px;color:#92400e">'+failed.length+' checkout attempt'+(failed.length===1?'':'s')+' didn\u2019t go through \u2014 nothing was charged</summary>'
        +'<div style="overflow-x:auto;margin-top:8px"><table style="width:100%;border-collapse:collapse;font-size:13px"><tbody>'+rh+'</tbody></table></div></details>';
    }
    function paintPayments(){
      if(!box||!box.parentNode) return;
      var page=window.__payPage||0;
      var pages=Math.max(1,Math.ceil(good.length/PER));
      if(page>=pages) page=pages-1; if(page<0) page=0;
      var h='<div class="card" data-payment-history="1" style="margin-bottom:16px">';
      h+='<h3 style="margin:0 0 2px">Payment history</h3>';
      if(!rows.length){
        h+='<p style="color:#64748b;font-size:13px;margin:0">Nothing has been charged on this workspace yet. When a plan is bought \u2014 or a payment is attempted \u2014 it appears here with its date, amount and outcome.</p>';
        box.innerHTML=h+'</div>'; return;
      }
      h+='<p style="color:#64748b;font-size:13px;margin:0 0 10px">Newest first. The amount and the outcome are the ones the payment record carries.</p>';
      h+=failedRow();
      if(good.length){
        var slice=good.slice(page*PER,page*PER+PER);
        h+='<div style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:13px"><thead><tr>';
        var cols=['Date','What for','Amount','What happened'];
        for(var ci=0;ci<cols.length;ci++){h+='<th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">'+X(cols[ci])+'</th>';}
        h+='</tr></thead><tbody>';
        for(var ri=0;ri<slice.length;ri++){
          var r=slice[ri]||{};
          h+='<tr data-payment-row="'+X(r.id||'')+'">';
          h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payDate(r.created_at))+'</td>';
          h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payWhat(r))+'</td>';
          h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payMoney(r))+'</td>';
          h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payState(r))+'</td>';
          h+='</tr>';
        }
        h+='</tbody></table></div>';
        if(pages>1){
          h+='<div style="display:flex;gap:8px;align-items:center;margin-top:10px;font-size:12px;color:#475569">'
            +'<button type="button" class="btn btn-sm btn-o"'+(page===0?' disabled':'')+' onclick="window.__payPage=Math.max(0,(window.__payPage||0)-1);window.__paintPayments()">Previous</button>'
            +'<span>Page '+(page+1)+' of '+pages+'</span>'
            +'<button type="button" class="btn btn-sm btn-o"'+(page>=pages-1?' disabled':'')+' onclick="window.__payPage=(window.__payPage||0)+1;window.__paintPayments()">Next</button>'
            +'</div>';
        }
      }
      box.innerHTML=h+'</div>';
    }
    window.__paintPayments=paintPayments;
    window.__payPage=0;
    paintPayments();
  }).catch(function(){ /* a failed read paints nothing — never an invented "no payments" */ });
  /* ── INVOICES FROM OUR TEAM (2026-11-23) ─────────────────────────────────────────────────────
     GET /api/v1/invoices is the workspace's own copy of the operator's invoice book (the server
     scopes it to the caller's tenant, so it can only ever return our own rows). The operator's
     console has raised invoices since 2026-11-23 and the Upgrade screen's help text already
     promises "every bill appears here … an unpaid bill is marked Unpaid" — but no page a CUSTOMER
     sees called the route, so a workspace that had been billed had nothing to look at and no way
     to know a bill existed. Same honesty as the payment strip above: every value is the row's own,
     an unknown status is printed rather than guessed at, and a FAILED read paints NOTHING so an
     error is never dressed up as "no invoices". */
  api("/api/v1/invoices").then(function(d){
    var box=$("inv"); if(!box||!box.parentNode) return;
    var rows=(d&&Array.isArray(d.invoices))?d.invoices:((d&&Array.isArray(d.items))?d.items:[]);
    var invMoney=function(r){
      var amt=(r&&r.amount);
      if(amt===null||amt===undefined||amt==='') return '\u2014';
      var n=Number(amt);
      return isNaN(n)?String(amt):('$'+n.toFixed(2));
    };
    var h='<div class="card" data-invoices="1" style="margin-bottom:16px">';
    h+='<h3 style="margin:0 0 2px">Invoices</h3>';
    if(!rows.length){
      h+='<p style="color:#64748b;font-size:13px;margin:0">Nothing has been billed on this workspace yet. When our team raises an invoice for a plan or a service it appears here with what it covers, the amount, the date it is due and whether it has been paid.</p>';
      box.innerHTML=h+'</div>'; return;
    }
    h+='<p style="color:#64748b;font-size:13px;margin:0 0 10px">What our team has billed this workspace, newest first. Nothing here is charged automatically \u2014 a paid invoice stays as your record.</p>';
    h+='<div style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:13px"><thead><tr>';
    var cols=['Raised','Plan','Amount','Due','Status'];
    for(var ci=0;ci<cols.length;ci++){h+='<th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">'+cols[ci]+'</th>';}
    h+='</tr></thead><tbody>';
    for(var ri=0;ri<rows.length;ri++){
      var r=rows[ri]||{};
      var st=String(r.status||'').trim().toLowerCase();
      var word=(st==='paid')?('Paid'+(r.paid_at?' '+TSFMT(r.paid_at,0):''))
        :((st==='void')?'Cancelled':(st==='pending'?'Awaiting payment':(st?st.replace(/_/g,' '):'\u2014')));
      var color=(st==='paid')?'#047857':((st==='pending')?'#b45309':((st==='void')?'#64748b':'#334155'));
      h+='<tr data-invoice-row="'+X(r.id||'')+'">';
      h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(payDate(r.created_at))+'</td>';
      h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(r.plan_name||'Your plan')+'</td>';
      h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(invMoney(r))+'</td>';
      h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(r.due_date?TSFMT(r.due_date,0):'\u2014')+'</td>';
      h+='<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9;color:'+color+'">'+X(word)+'</td>';
      h+='</tr>';
    }
    box.innerHTML=h+'</tbody></table></div></div>';
  }).catch(function(){ /* a failed read paints nothing — never an invented "no invoices" */ });
  window.withdrawPlanRequest=function(id){
    if(!confirm('Withdraw your plan request? Nothing has been charged, and you can ask again later.')) return;
    fetch("/api/v1/plan-requests/"+encodeURIComponent(id),{method:"DELETE",headers:{"Authorization":"Bearer "+T}})
      .then(function(r){return r.json().catch(function(){return {};}).then(function(d){return {ok:r.ok,status:r.status,d:d};});})
      .then(function(res){
        if(!res.ok && res.status!==409){alert((res.d&&(res.d.message||res.d.error))||('The request could not be withdrawn (server answered '+res.status+').'));return;}
        if(res.status===409){alert((res.d&&res.d.message)||'That request has already been answered, so it cannot be withdrawn.');}
        D();
      });
  };
  // kanban t_a493e3f2: this loader paints two of its OWN panels from async callbacks, and S(<tab>)
  // replaces #ct wholesale — a tab switch between the request and its callback detaches #sr/#da, so a
  // late response ran $("sr").innerHTML=h on null and threw an UNCAUGHT TypeError inside the page.
  // Keep the nodes THIS load created and write to them only while they are still attached (the same
  // `if(old&&old.parentNode)` shape this shell already uses for a removed node).
  var sr=$("sr"), da=$("da");
  api("/api/v1/dashboard/stats").then(function(d){
    // kanban t_ff948669 — these tiles are `<div class="card">` again now that `.card` has a rule
    // (they were bare stacked text), laid out in a grid so four numbers read as four tiles.
    var h='<div class="stat-grid">';
    // The tile reads `total_leads`, the name GET /api/v1/dashboard/stats actually emits (the same
    // key the tenant admin console's Total Leads tile reads). It used to read `leads_total`, a name
    // that has no producer anywhere in the handler, so the `||0` fallback painted a hard zero for
    // EVERY workspace however many leads it held — measured 2026-10-22 on a fresh account holding
    // one real captured lead: the plan strip said "Leads 1 / 100" while this tile said 0.
    h+='<div class="card"><h3>Total Leads</h3><div class="val">'+(d&&d.total_leads!=null?d.total_leads:0)+'</div></div>';
    h+='<div class="card"><h3>Conv. Rate</h3><div class="val">'+((d&&Number(d.total_leads)>0)?(((Number(d.conversion_rate)||0)*100).toFixed(1)+"%"):"\u2014")+'</div></div>';
    h+='<div class="card"><h3>Cards</h3><div class="val">'+(d&&d.cards_total?d.cards_total:0)+'</div></div>';
    h+='<div class="card"><h3>Plans</h3><div class="val">'+(d&&d.plans_total?d.plans_total:0)+'</div></div>';
    h+='</div>';
    if(!sr||!sr.parentNode) return;
    sr.innerHTML=h;
    ST=d; paintStart();
    /* LEADS THE CRM REFUSED, ON THE SCREEN THE CUSTOMER OPENS (2026-11-28). The Leads table now
       carries the outcome of every push (coreswift_sync_status), but a customer who never opens that
       table would still not know their captures are not reaching CoreSwift. This paints ONLY from the
       count the server derived from recorded outcomes, so a workspace with the sync switched off —
       where no outcome is ever written — reads 0 and sees nothing. A failed stats read paints
       nothing either: the card can never invent a failure. */
    var crmEl=$("crm");
    if(crmEl&&crmEl.parentNode){
      var cn=Number((d&&d.crm_sync_failed)||0);
      if(!cn){ crmEl.innerHTML=""; }
      else{
        var why=String((d&&d.crm_sync_failed_reason)||"").slice(0,180);
        /* The recorded detail is the HUB'S OWN sentence — sometimes a raw provider reply
           (`{"code":401,...}`). A customer card must not read like a stack trace, so the three
           causes a person can act on are said in plain words and the raw text is kept in the
           tooltip (hover) and in the Leads CRM column, where support can quote it. */
        var plain=why;
        if(/401|unauthor|authentication required/i.test(why))
          plain="CoreSwift did not accept the connection \u2014 open the Integration Center and check your CoreSwift key.";
        else if(/timeout|timed out|503|502|timed out|unreachable/i.test(why))
          plain="CoreSwift could not be reached when this lead was captured; the sync retries on its own.";
        crmEl.innerHTML='<div class="card" data-crm-failing="'+cn+'" style="margin-bottom:16px;border-left:4px solid #dc2626">'
          +'<h3 style="margin:0 0 4px">'+(cn===1?'A lead did not reach CoreSwift':'Leads did not reach CoreSwift')+'</h3>'
          +'<p style="margin:0;color:#334155;font-size:13px;max-width:80ch">'
          +'<strong>'+cn+'</strong> lead'+(cn===1?' was':'s were')+' saved here and NOT handed to your CoreSwift CRM.'
          +(plain?' <span title="'+X(why)+'">'+X(plain)+'</span>':'')
          +' <a href="#" onclick="S(\'leads\');return false" style="font-weight:700">Open Leads</a> \u2014 the CRM column says which ones, and why.</p></div>';
      }
    }
  });
  /* RECENT ACTIVITY: the label and the sentence (2026-11-16). This table used to print
     `r.description`, a field GET /api/v1/dashboard/activity has NEVER returned — the route answers
     ActivityLog rows (action, entity_type, entity_id, metadata), so every Description cell on the
     customer dashboard showed blank whatever had happened. Both cells are now built from the fields
     that exist, and the `lead.created` / `leads.imported` events the capture doors record today read
     in plain English with the lead's name beside them. */
  var ACT_LABELS={"lead.created":"👤 New lead","stage_change":"↔ Stage changed","leads.imported":"📥 Leads imported","api_key_created":"🔑 API key created","api_key_revealed":"🔑 API key revealed","api_key_regenerated":"🔑 API key regenerated","api_key_revoked":"🔑 API key revoked","admin_impersonate":"🕵 Support signed in"};
  function actLabel(a){return ACT_LABELS[a]||a;}
  function actDesc(r){
    var m=(r&&r.metadata&&typeof r.metadata==='object')?r.metadata:{};
    if(r.action==='lead.created') return (m.name?m.name:'A lead')+(m.source?' — from '+String(m.source).replace(/_/g,' '):'');
    if(r.action==='stage_change') return m.new_stage?('Moved to '+m.new_stage):'';
    if(r.action==='leads.imported') return (m.count||0)+' lead'+(Number(m.count)===1?'':'s')+' added from a file';
    var parts=[];
    if(r.entity_type) parts.push(String(r.entity_type).replace(/_/g,' '));
    Object.keys(m).forEach(function(k){var v=m[k];if(v!==null&&v!==undefined&&typeof v!=='object')parts.push(k.replace(/_/g,' ')+': '+v);});
    if(parts.length) return parts.join(' — ');
    return r.entity_id?('id '+String(r.entity_id).slice(0,8)):'';
  }
  api("/api/v1/dashboard/activity").then(function(d){
    var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    var h='<div class="card"><h3>Recent Activity</h3>';
    if(!a.length) h+='<p style="color:#64748b;font-size:13px">No recent activity.</p>';
    else{
      h+='<table><tr><th>Action</th><th>Description</th></tr>';
      a.slice(0,10).forEach(function(r){h+='<tr><td style="color:#4f46e5;font-weight:600">'+X(actLabel(r.action))+'</td><td>'+X(actDesc(r))+'</td></tr>';});
      h+="</table>";
    }
    h+="</div>";
    if(!da||!da.parentNode) return;
    da.innerHTML=h;
  });
  /* A WEBHOOK THAT IS NOT REACHING ITS ENDPOINT IS INVISIBLE FROM THIS SCREEN (2026-11-28). The
     Webhooks screen prints each row's newest delivery state, but the dashboard — the screen a customer
     actually opens — said nothing, so leads that were saved here and NOT handed to the customer's own
     CRM looked exactly like leads that arrived. Measured on this install the same day: one webhook
     recorded 24 failed attempts in 24 hours, every one a 404 from the receiving endpoint, while the
     Status column read "Active".
     Painted ONLY from a read that SUCCEEDED and found a FAILED newest attempt inside the last day: a
     failed read, an empty list, a healthy webhook or an INACTIVE one paints nothing (an error is never
     dressed up as "no webhooks", and switching an endpoint off is the customer's own choice). The
     timestamp is treated as UTC unless it carries a zone, because the server stores UTC. */
  var whh=$("whh");
  if(whh){
    api("/api/v1/webhooks").then(function(d){
      if(!whh||!whh.parentNode) return;
      var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
      if(!Array.isArray(a)) return;
      var now=Date.now(), bad=[];
      a.forEach(function(w){
        if(!w||w.is_active===false) return;
        var l=w.last_delivery||null;
        if(!l||String(l.status||"")!=="failed") return;
        var iso=String(l.delivered_at||"");
        if(iso&&!/[Zz]|[+-][0-9][0-9]:?[0-9][0-9]$/.test(iso)) iso+="Z";
        var at=iso?Date.parse(iso):NaN;
        if(!isNaN(at)&&(now-at)>86400000) return;
        bad.push({name:w.name||w.url||"a webhook",code:l.status_code,at:iso});
      });
      if(!bad.length) return;
      var f=bad[0];
      var code=(f.code!==null&&f.code!==undefined)?(' with HTTP '+X(String(f.code))):' with an error';
      var when=f.at?(' on '+TSFMT(f.at,0)):'';
      whh.innerHTML='<div class="card" data-webhook-failing="'+bad.length+'" style="margin-bottom:16px;border-left:4px solid #dc2626">'
        +'<h3 style="margin:0 0 4px">'+(bad.length===1?'A webhook is not receiving your leads':'More than one webhook is not receiving your leads')+'</h3>'
        +'<p style="margin:0;color:#334155;font-size:13px;max-width:80ch">'
        +X(bad.length===1?('"'+f.name+'"'):(bad.length+' of your webhooks'))
        +' could not deliver the newest event — the endpoint answered'+code+when+'. '
        +'Your leads are still saved here; the other system is not being told about them. '
        +'<a href="#" onclick="S(\'webhooks\');return false" style="font-weight:700">Open Webhooks</a> to check the address, or press Test there.</p></div>';
    }).catch(function(){ /* a failed read paints nothing — never an invented failure */ });
  }
}

/* === DASHBOARD TAB: KINETIC CARDS (compact) === */
/* Reads the SAME /api/v1/kinetic/cards the full Cards screen reads, so the numbers shown here are
   the workspace's real cards — never a guess. It is a summary with a button through to the screen
   where cards are created and edited. */
function DCARDS(body){
  body.innerHTML='<div class="card" style="margin-bottom:16px"><div style="display:flex;justify-content:space-between;align-items:center;gap:8px"><h3 style="margin:0 0 2px">Kinetic Cards</h3><button class="btn btn-sm btn-o" onclick="S(\'cards\')">Open Cards</button></div><p style="color:#64748b;font-size:13px;margin:0">Your card pages, newest first. Every card is one shareable page for this workspace.</p></div><div id="dcards-list" style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:12px"></div>';
  api("/api/v1/kinetic/cards").then(function(d){
    var box=$("dcards-list"); if(!box||!box.parentNode) return;
    var cards=(d&&Array.isArray(d.cards))?d.cards:(Array.isArray(d)?d:[]);
    if(!cards.length){
      box.innerHTML='<div class="card" style="margin:0;grid-column:1/-1;text-align:center;padding:24px"><p style="color:#64748b;font-size:13px;margin:0 0 10px">No cards yet.</p><button class="btn" onclick="S(\'create\')">Create your first card</button></div>';
      return;
    }
    var h='';
    cards.forEach(function(c){
      var tc=c.template_type||c.card_type||"default";
      h+='<div class="card" style="margin:0"><div style="display:flex;justify-content:space-between;gap:8px;align-items:flex-start"><strong style="font-size:14px">'+X(c.title||"Untitled")+'</strong><span style="font-size:10px;padding:2px 6px;border-radius:4px;background:#eef2ff;color:#4338ca;font-weight:600">'+X(tc)+'</span></div>';
      h+='<div style="color:#94a3b8;font-size:11px;margin-top:2px">/'+X(c.slug||"")+'</div>';
      h+='<div style="color:#64748b;font-size:12px;margin-top:6px">'+X(String(c.view_count||0))+' views</div>';
      h+='<div style="margin-top:8px"><button class="btn btn-sm" onclick="S(\'cards\')">Manage</button></div></div>';
    });
    box.innerHTML=h;
  }).catch(function(){ /* a failed read leaves the empty summary — never an invented card list */ });
}

/* === DASHBOARD TAB: FUNNELS & FORMS (compact) === */
/* Funnels from /api/v1/funnels, lead forms from /api/v1/web-to-lead/configs — the same two
   endpoints the Funnels and Lead Forms screens read. Each list links through to the full screen. */
function DFUNNEL(body){
  body.innerHTML='<div class="card" style="margin-bottom:16px"><div style="display:flex;justify-content:space-between;align-items:center;gap:8px"><h3 style="margin:0 0 2px">Funnels</h3><button class="btn btn-sm btn-o" onclick="S(\'funnels\')">Open Funnels</button></div><p style="color:#64748b;font-size:13px;margin:0">The public pages you send people to, with a form that captures leads.</p><div id="dfn-list" style="margin-top:10px"></div></div>'
    +'<div class="card"><div style="display:flex;justify-content:space-between;align-items:center;gap:8px"><h3 style="margin:0 0 2px">Lead forms</h3><button class="btn btn-sm btn-o" onclick="S(\'wtl\')">Open Lead Forms</button></div><p style="color:#64748b;font-size:13px;margin:0">Forms you paste onto your own site; every fill lands in Leads.</p><div id="dwtl-list" style="margin-top:10px"></div></div>';
  api("/api/v1/funnels").then(function(d){
    var box=$("dfn-list"); if(!box||!box.parentNode) return;
    var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    if(!a.length){ box.innerHTML='<p style="color:#64748b;font-size:13px;padding:10px 0">No funnels yet.</p>'; return; }
    var h='';
    a.forEach(function(f){
      var leads=null; if(typeof f.leads==="number") leads=f.leads; else if(typeof f.lead_count==="number") leads=f.lead_count;
      h+='<div style="display:flex;justify-content:space-between;gap:8px;align-items:center;padding:8px 0;border-top:1px solid #f1f5f9"><div><strong>'+X(f.name||"Untitled funnel")+'</strong><span style="color:#94a3b8;font-size:11px"> · /'+X(f.slug||"")+'</span></div><span style="font-size:12px;color:#64748b">'+(leads===null?'—':(leads+' leads'))+'</span></div>';
    });
    box.innerHTML=h;
  }).catch(function(){ /* a failed read paints nothing */ });
  api("/api/v1/web-to-lead/configs").then(function(d){
    var box=$("dwtl-list"); if(!box||!box.parentNode) return;
    var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    if(!a.length){ box.innerHTML='<p style="color:#64748b;font-size:13px;padding:10px 0">No lead forms yet.</p>'; return; }
    var h='';
    a.forEach(function(f){
      h+='<div style="display:flex;justify-content:space-between;gap:8px;align-items:center;padding:8px 0;border-top:1px solid #f1f5f9"><div><strong>'+X(f.name||"Untitled form")+'</strong><span style="color:#94a3b8;font-size:11px"> · '+X(f.mode==="reader"?"reader":"form")+'</span></div><span style="font-size:12px;color:'+(f.is_active===false?'#64748b':'#16a34a')+'">'+(f.is_active===false?'Off':'Live')+'</span></div>';
    });
    box.innerHTML=h;
  }).catch(function(){ /* a failed read paints nothing */ });
}

/* === DASHBOARD TAB: INSIGHTS (compact) === */
/* GET /api/v1/insights?days=30 is the same endpoint the full Insights screen reads; this tab shows
   the window totals and the per-source table compactly and links through to the full screen. */
function DINSIGHTS(body){
  body.innerHTML='<div class="card"><div style="display:flex;justify-content:space-between;align-items:center;gap:8px"><h3 style="margin:0 0 2px">Insights</h3><button class="btn btn-sm btn-o" onclick="S(\'insights\')">Open full Insights</button></div><p style="color:#64748b;font-size:13px;margin:0">Which traffic source actually converts, over the last 30 days.</p><div id="dins-body" style="margin-top:10px"></div></div>';
  api("/api/v1/insights?days=30").then(function(d){
    var box=$("dins-body"); if(!box||!box.parentNode) return;
    d=d||{};
    function n(v){ return (typeof v==="number")?v:(parseInt(v,10)||0); }
    var src=Array.isArray(d.sources)?d.sources:[];
    var rows='';
    src.forEach(function(s){
      rows+='<tr><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(s.source||"(direct)")+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9;text-align:right">'+n(s.leads)+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9;text-align:right">'+n(s.converted)+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9;text-align:right">'+n(s.conversion_rate)+'%</td></tr>';
    });
    var h='<div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:12px">'
      +'<div class="card" style="flex:1;min-width:120px;margin:0"><p style="margin:0;color:#64748b;font-size:12px">Leads (30 days)</p><p style="margin:6px 0 0;font-size:22px;font-weight:700">'+n(d.window_leads)+'</p></div>'
      +'<div class="card" style="flex:1;min-width:120px;margin:0"><p style="margin:0;color:#64748b;font-size:12px">Converted</p><p style="margin:6px 0 0;font-size:22px;font-weight:700">'+n(d.converted)+'</p></div>'
      +'<div class="card" style="flex:1;min-width:120px;margin:0"><p style="margin:0;color:#64748b;font-size:12px">Conversion rate</p><p style="margin:6px 0 0;font-size:22px;font-weight:700">'+n(d.conversion_rate)+'%</p></div>'
      +'</div>';
    h+=(rows?'<table style="width:100%;border-collapse:collapse;font-size:13px"><tr><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Source</th><th style="text-align:right;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Leads</th><th style="text-align:right;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Converted</th><th style="text-align:right;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Rate</th></tr>'+rows+'</table>':'<p style="color:#64748b;padding:14px;text-align:center">No leads captured in the last 30 days.</p>');
    box.innerHTML=h;
  }).catch(function(){ var box=$("dins-body"); if(box&&box.parentNode) box.innerHTML='<p style="color:#dc2626;font-size:13px">Could not read your insights.</p>'; });
}

/* === ADMIN: COMPANY DASHBOARD (analytics home, Sister companies + Tenants tabs) === */
/* The admin home. Two tabs, each a READ-ONLY listing of what the server holds: Sister companies
   (GET /api/v1/portfolio-companies) and Tenants (GET /api/v1/tenants). NO per-tenant analytics —
   the mockup names these two tabs and nothing deeper; a tenant is worked inside via Manage tenants. */
function LCOMP(){
  var cur=window.__compTab||"sisters";
  var h='<div id="comp-tabs" style="display:flex;gap:6px;flex-wrap:wrap;margin:0 0 14px;border-bottom:2px solid #e2e8f0">'
    +'<button type="button" class="btn btn-sm'+(cur==="sisters"?'':' btn-o')+'" data-comp-tab="sisters" style="border-radius:8px 8px 0 0;border-bottom:none">Sister companies</button>'
    +'<button type="button" class="btn btn-sm'+(cur==="tenants"?'':' btn-o')+'" data-comp-tab="tenants" style="border-radius:8px 8px 0 0;border-bottom:none">Tenants</button>'
    +'</div><div id="comp-body"></div>';
  $("ct").innerHTML='<div class="cc"><h3>Company dashboard</h3><p style="color:#64748b;font-size:13px;margin:0 0 12px">The companies registered on this install and the workspaces under them.</p>'+h+'</div>';
  var tbs=document.querySelectorAll("#comp-tabs [data-comp-tab]");
  for(var i=0;i<tbs.length;i++){ (function(el,k){ el.onclick=function(){ window.__compTab=k; LCOMP(); }; })(tbs[i],tbs[i].getAttribute("data-comp-tab")); }
  if(cur==="tenants") COMP_TENANTS($("comp-body")); else COMP_SISTERS($("comp-body"));
}
function COMP_SISTERS(body){
  body.innerHTML='<p style="color:#64748b;font-size:13px">Loading sister companies\u2026</p>';
  api("/api/v1/portfolio-companies").then(function(d){
    if(!body||!body.parentNode) return;
    var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    if(!a.length){ body.innerHTML='<p style="color:#64748b;font-size:13px">No sister companies are registered on this install yet.</p>'; return; }
    var h='<table style="width:100%;border-collapse:collapse;font-size:13px"><tr><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Name</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Slug</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Email</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Linked account</th></tr>';
    a.forEach(function(c){
      h+='<tr><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9"><strong>'+X(c.name||"Unnamed")+'</strong></td>'
        +'<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(c.slug||"\u2014")+'</td>'
        +'<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(c.email||"\u2014")+'</td>'
        +'<td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+(c.has_account?('<strong>'+X(c.account_name||c.account_slug||"linked")+'</strong>'):'<span style="color:#92400e">No account yet</span>')+'</td></tr>';
    });
    body.innerHTML=h+'</table>';
  }).catch(function(e){ if(body&&body.parentNode) body.innerHTML='<p style="color:#dc2626;font-size:13px">Could not read sister companies: '+X((e&&e.message)||"unknown error")+'</p>'; });
}
function COMP_TENANTS(body){
  body.innerHTML='<p style="color:#64748b;font-size:13px">Loading tenants\u2026</p>';
  api("/api/v1/tenants").then(function(d){
    if(!body||!body.parentNode) return;
    var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    if(!a.length){ body.innerHTML='<p style="color:#64748b;font-size:13px">No tenants.</p>'; return; }
    var h='<table style="width:100%;border-collapse:collapse;font-size:13px"><tr><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Name</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Email</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Plan</th><th style="text-align:left;padding:6px 8px;border-bottom:1px solid #e2e8f0;color:#475569;font-weight:600">Status</th></tr>';
    a.forEach(function(t){
      var pn=""; if(t.plan&&typeof t.plan==="object") pn=t.plan.plan_name||""; else if(t.plan) pn=String(t.plan);
      pn=String(pn||"").trim();
      if(!pn) pn="No plan assigned";
      h+='<tr><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9"><strong>'+X(t.name||"Unnamed")+'</strong></td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(t.owner_email||t.email||"-")+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9">'+X(pn)+'</td><td style="padding:6px 8px;border-bottom:1px solid #f1f5f9"><span style="color:'+(t.status==="active"?"#16a34a":"#64748b")+'">'+X(t.status||"active")+'</span></td></tr>';
    });
    body.innerHTML=h+'</table><div style="margin-top:10px"><button class="btn btn-sm" onclick="S(\'tenants\')">Manage tenants</button></div>';
  }).catch(function(e){ if(body&&body.parentNode) body.innerHTML='<p style="color:#dc2626;font-size:13px">Could not read tenants: '+X((e&&e.message)||"unknown error")+'</p>'; });
}

/* === LEADS (DOM-based) === */
/* THE FUNNEL THE LEADS SCREEN IS FILTERED TO (cron 2026-10-24). NULL = the whole workspace.
   A funnel's "Leads" number is derived server-side from `custom_fields.funnel_id`
   (funnel_handler.rs::list_funnels), so the list behind that number asks for THE SAME KEY via
   GET /api/v1/leads?funnel_id=...: clicking 12 shows exactly those 12, whatever the funnel is
   called and however many other pages the workspace has. The previous version typed the funnel's
   NAME into the search box, which matched any lead whose text mentioned it and only ever filtered
   the single page of rows the console had already loaded. */
