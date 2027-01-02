var AFF={};

function affMe(cb){
  api("/api/v1/affiliate/me").then(function(d){AFF=d||{};if(cb)cb(AFF);})
    .catch(function(){AFF={is_affiliate:false};if(cb)cb(AFF);});
}

function affBanner(){
  affMe(function(d){
    // An admin runs the programme, they do not join it. David: "the affiliate sign up doesn't need to
    // be in the admin account just to control center for the affiliate program." Your own account is
    // the control centre, so it must never be pitched at you.
    if(U && U.is_admin) return;
    if(d.is_affiliate) return;                                  // already an affiliate
    if(sessionStorage.getItem("affBannerDismissed")) return;     // X'd out this session
    if($("aff-banner")) return;
    var b=document.createElement("div");
    b.id="aff-banner";
    b.style.cssText="background:linear-gradient(90deg,#1e3a8a,#2563eb);color:#fff;padding:12px 16px;margin:0 0 14px 0;border-radius:10px;display:flex;align-items:center;gap:14px;font-size:14px;line-height:1.4";
    b.innerHTML='<div style="flex:1"><strong>Earn with the SwiftSoftware affiliate program.</strong> Promote FunnelSwift, CoreSwift, WorkflowSwift, IncentiveSwift, ADASwift and the rest. Everyone you bring in starts on a free plan, and you earn when they upgrade.</div>'
      +'<button class="btn btn-sm btn-p" id="aff-join" style="white-space:nowrap">Sign up as an affiliate</button>'
      +'<button id="aff-x" title="Dismiss" style="background:transparent;border:0;color:#fff;font-size:20px;line-height:1;cursor:pointer">\u2715</button>';
    var host=$("ct");
    if(host&&host.parentNode){host.parentNode.insertBefore(b,host);}
    else{document.body.insertBefore(b,document.body.firstChild);}
    $("aff-x").onclick=function(){sessionStorage.setItem("affBannerDismissed","1");b.remove();};
    $("aff-join").onclick=affJoin;
  });
}
function affBannerRemove(){var b=$("aff-banner");if(b)b.remove();}

function affJoin(){
  api("/api/v1/affiliate/signup",{method:"POST",body:"{}"}).then(function(){
    sessionStorage.removeItem("affBannerDismissed");
    affBannerRemove();
    S("myaff");
  }).catch(function(e){alert((e&&e.message)||"Could not sign you up just now.");});
}

/* Copy the affiliate's own tracking link to the clipboard. The input is readonly; on a browser
   without the async clipboard API we fall back to select()+execCommand and, if even that fails,
   say so instead of claiming a copy that did not happen. */
function affCopyLink(){
  var el=$("aff-link"), s=$("aff-copied");
  if(!el) return;
  el.focus(); el.select();
  if(el.setSelectionRange) el.setSelectionRange(0, el.value.length);
  var ok=false;
  try{ if(navigator.clipboard&&navigator.clipboard.writeText){ navigator.clipboard.writeText(el.value); ok=true; } }catch(e){}
  if(!ok){ try{ ok=document.execCommand("copy"); }catch(e){} }
  if(s) s.textContent = ok ? "Copied" : "Press Ctrl+C (or Cmd+C) to copy";
}

/* THE AFFILIATE GUIDE'S ENTRY POINT (kanban t_8a4e4f04).
   `www{,-app}/funnelswift/guide-affiliate.html` documents the whole programme — how you join, how
   tracking works, how your rate is worked out, what Earned/Pending/Reversed mean — and NOTHING on any
   served page linked it: its only caller was the retired standalone portal, and kanban t_6b43b759
   deleted the route `/api/v1/affiliate/guide` on the strength of this page being the guide surface.
   This tab IS the programme's screen, so this is its entry point. Same link on all three branches
   (admin control centre / not yet joined / joined) because the guide covers all three. The href is
   the `.html` form deliberately: on the app vhost the extensionless `/guide-affiliate` falls through
   to the SPA shell (try_files ... /index.html) and would hand back the console, not the guide. */
function affGuideLink(){
  return '<p style="margin-top:14px;font-size:13px"><a id="aff-guide-link" href="/guide-affiliate.html" target="_blank" rel="noopener" style="color:#4f46e5;font-weight:600">\uD83D\uDCD6 Affiliate Guide \u2014 how the programme works, how tracking works, and how your rate is worked out</a></p>';
}

function LMA(){
  var c0=$("ct");
  if(U && U.is_admin){
    // THE CONTROL CENTRE for the affiliate programme: what the admin account is for. Counts plus the
    // tools, instead of a "sign up as an affiliate" button that made no sense here.
    c0.innerHTML='<div class="card"><h3>Affiliate programme \u2014 control centre</h3><p style="opacity:.8">You run the programme from here. Affiliates join it themselves; your account manages it.</p><div id="aff-cc" class="loading">Loading...</div></div>';
    Promise.all([api("/api/v1/affiliates"),api("/api/v1/affiliate-payouts"),api("/api/v1/affiliate-products")])
      .then(function(r){
        function n(x){ if(!x) return 0; if(Array.isArray(x)) return x.length; if(Array.isArray(x.items)) return x.items.length; if(Array.isArray(x.data)) return x.data.length; return 0; }
        var box=$("aff-cc");
        // kanban t_a493e3f2: Promise.all's callback must not paint a container a tab switch removed.
        if(!box||!box.parentNode) return;
        box.className="";
        box.innerHTML='<div id="sr" style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:14px">'
          +'<div class="card" style="flex:1;min-width:130px"><h3>Affiliates</h3><div class="val">'+n(r[0])+'</div></div>'
          +'<div class="card" style="flex:1;min-width:130px"><h3>Payouts</h3><div class="val">'+n(r[1])+'</div></div>'
          +'<div class="card" style="flex:1;min-width:130px"><h3>Products</h3><div class="val">'+n(r[2])+'</div></div>'
          +'</div>'
          +'<div style="display:flex;gap:8px;flex-wrap:wrap">'
          +'<button class="btn btn-p" onclick="S(\'affiliates\')">Manage affiliates</button>'
          
          +'<button class="btn" onclick="S(\'payouts\')">Payouts</button>'
          +'<button class="btn" onclick="S(\'ap\')">Products</button>'
          +'</div>'
          +'<p style="opacity:.75;margin-top:12px;font-size:13px">Affiliates promote the free plan of each SwiftSoftware product; the customer upgrades in app and pays, which is what pays the affiliate. An affiliate can never hand out a paid plan \u2014 the database refuses it.</p>'
          +affGuideLink();
      })
      .catch(function(e){ var b=$("aff-cc"); if(b){b.className=""; b.innerHTML="Could not load the summary: "+X((e&&e.message)||"unknown");} });
    return;
  }
  affMe(function(d){
    var c=$("ct");
    if(!d.is_affiliate){
      c.innerHTML='<div class="card" style="max-width:640px">'
        +'<h3>Affiliate program</h3>'
        +'<p>This tab is for affiliates. Sign up once and this is where you choose what to promote.</p>'
        +'<p style="opacity:.8">Everyone you bring in starts on a free plan. You earn when they upgrade.</p>'
        +'<button class="btn btn-p" onclick="affJoin()">Sign up as an affiliate</button></div>'
        +affGuideLink();
      return;
    }
    api("/api/v1/affiliate/promotable-products").then(function(r){
      var ps=(r&&r.products)||[];
      AFF_PRODUCTS=ps;
      // YOUR TRACKING LINK — the one thing the served affiliate guide promises ("you share your
      // affiliate link") that no served surface showed. The backend builds it from the caller's
      // tenant referral code (`GET /api/v1/affiliate/me` -> tracking_link) and `www/signup.html`
      // captures the ?ref= code at signup. Rendered only when the backend supplies it, so an older
      // binary that predates the field degrades to the previous screen instead of an empty box.
      var h='';
      if(d.tracking_link){
        h+='<div class="card" style="max-width:760px"><h3>Your tracking link</h3>'
          +'<p style="opacity:.8">Share this link anywhere. Anyone who signs up through it is recorded as your referral, and you earn when they upgrade to a paid plan.</p>'
          +'<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-top:8px">'
          +'<input id="aff-link" readonly value="'+X(d.tracking_link)+'" onclick="this.select()" style="flex:1;min-width:260px;padding:8px 10px;border:1px solid #cbd5e1;border-radius:8px;font-size:13px">'
          +'<button type="button" class="btn btn-p" onclick="affCopyLink()">Copy link</button>'
          +'<span id="aff-copied" style="opacity:.8;font-size:12px"></span>'
          +'</div></div>';
      }
      h+='<div class="card" style="margin-top:14px"><h3>What you promote</h3>'
        +'<p style="opacity:.8">Tick the products you want to promote. The badge tells you who pays you: our own software, or a <strong>verified partner</strong> whose sale we record.</p>'
        +'<table class="tbl"><thead><tr><th></th><th>Product</th><th>Who pays</th><th>Customer gets</th><th>Your rate</th><th>Tag</th><th></th></tr></thead><tbody>';
      if(!ps.length){h+='<tr><td colspan="7" style="opacity:.7">No products are available to promote yet.</td></tr>';}
      ps.forEach(function(p){
        var plan=(p.plan_name||p.plan_slug||"\u2014");
        var st=p.selection_status||"";
        var pending=(st==="pending");
        var rejected=(st==="rejected");
        // A pending request reads as a checked-but-disabled tick so it can't be un-ticked while it
        // waits; a rejected request is unchecked with a badge. Both still show the status plainly.
        var tick='<input type="checkbox" class="aff-pick" value="'+X(p.id)+'"'+(p.selected?" checked":"")+(pending?" checked disabled":"")+'>';
        var statusBadge=pending?' <span class="badge" style="background:#f59e0b;color:#fff">pending approval</span>'
          :rejected?' <span class="badge" style="background:#dc2626;color:#fff">rejected</span>':'';
        var note=p.domain_note?'<div style="font-size:12px;color:#64748b;margin-top:3px">'+X(p.domain_note)+'</div>':'';
        // Remove/Cancel: an approved selection can be removed, a pending request can be cancelled.
        var rm=(p.selected||pending)?'<button type="button" class="btn" data-aff-remove="'+X(p.id)+'">'+(pending?"Cancel":"Remove")+'</button>':'';
        h+='<tr><td>'+tick+'</td>'
          +'<td>'+X(p.name)+statusBadge+note+'</td>'
          +'<td>'+shelfBadge(p)+'</td>'
          +'<td>'+X(plan)+(p.connected_to_plan?' <span class="badge bb">free</span>':' <span class="badge" style="background:#7f1d1d;color:#fff">no plan</span>')+'</td>'
          +'<td>'+commissionText(p)+'</td>'
          +'<td>'+(p.has_tag?X(p.tag_name||""):'<em>no tag \u2014 cannot be credited</em>')+'</td>'
          +'<td class="aff-rm" style="text-align:right">'+rm+'</td></tr>';
      });
      h+='</tbody></table><div style="margin-top:12px"><button class="btn btn-p" onclick="affSave()">Save</button> <span id="aff-saved" style="opacity:.8"></span></div></div>';
      h+='<div class="card" style="margin-top:14px"><h3>Product links</h3>'
        +'<p style="opacity:.8">Your main link credits you for any signup. A product link credits you the same way and also records WHICH product the signup came for, so you can see what each link sells.</p>'
        +'<span id="aff-link-msg" style="opacity:.8;font-size:12px"></span>'
        +'<div id="aff-links" class="loading">Loading...</div></div>';
      h+='<div class="card" style="margin-top:14px"><h3>Your rate</h3><p>You earn '+(d.effective_rate!=null?X(d.effective_rate)+"%":"your plan's rate")+' on a referred sale unless a product or group rate says otherwise, and a personal override always wins.</p>'
        +(d.affiliate&&d.affiliate.rate_reason?'<p style="font-size:12px;color:#64748b;margin-top:6px">How your rate was set: '+X(d.affiliate.rate_reason)+'.</p>':'')
        +(d.next_band?'<p style="font-size:12px;color:#64748b;margin-top:6px">Next step: '+X(d.next_band.label)+' at '+X(d.next_band.rate)+'% once you have '+X(d.next_band.min_paying_customers)+' paying customer(s) with '+X(d.next_band.min_apps_per_customer)+' app(s) each &mdash; you have '+X(d.next_band.paying_customers)+' customer(s) across '+X(d.next_band.apps_per_customer)+' app(s).</p>':'')
        +'</div>';
      h+='<div class="card" style="margin-top:14px"><h3>Payout account</h3><p style="font-size:12px;color:#94a3b8">Programme rules: <a href="/affiliate-terms" target="_blank" rel="noopener">Affiliate Terms</a></p><div id="aff-connect" class="loading">Loading...</div></div>';
      h+='<div class="card" style="margin-top:14px"><h3>Earnings</h3><div id="aff-earn" class="loading">Loading...</div></div>';
      // TWO LEDGERS (kanban t_ef7052c9): our own software settles differently from a partner offer, so
      // the money is shown in two books and never added into one number.
      h+='<div class="card" style="margin-top:14px"><h3>Your commissions &mdash; two ledgers</h3>'
        +'<p style="opacity:.8;font-size:13px">Commissions on our own software and commissions on verified partner offers are kept in separate books, because they settle differently.</p>'
        +'<div id="aff-books" class="loading">Loading...</div></div>';
      // MONEY RECONCILIATION (kanban t_379d76d6): the affiliate's own line in the operator's
      // BY AFFILIATE report. The route (/api/v1/affiliate/report) had no caller after the
      // standalone portal retired; it is the affiliate half of the report (their own row only,
      // forced server-side from the session — no id is ever sent).
      h+='<div class="card" style="margin-top:14px"><h3>Money reconciliation</h3>'
        +'<p style="opacity:.8;font-size:13px">Every commission on your account checked against the ledger: what you earned, what has been paid to you, what was reversed, and what is still owed.</p>'
        +'<div id="aff-recon" class="loading">Loading...</div></div>';
      h+=affGuideLink();
      c.innerHTML=h;
      affEarn();
      affBooks();
      affRecon();
      affLinks();
      affConnect();
      // The deselect route had no caller: a promoted product could only be dropped by unticking
      // and re-saving the whole form. One button per promoted row calls the route directly.
      c.querySelectorAll('[data-aff-remove]').forEach(function(b){
        b.onclick=function(){ affRemove(b.getAttribute('data-aff-remove'), b); };
      });
    }).catch(function(e){ c.innerHTML='<div class="card"><p>Could not load products: '+X((e&&e.message)||"unknown")+'</p></div>'; });
  });
}


/* === AFFILIATE PAYOUT ACCOUNT (kanban t_bf3ee1c2) ===
   The rail that actually pays an affiliate is Stripe Connect: they onboard ONCE with Stripe (identity
   and tax), and the operator's transfers land in their own account. This panel is the affiliate's own
   view of that account — never another affiliate's, because the server takes the identity from the
   session. No key, account number or balance of the platform is exposed here: only the tail of the
   connected account id and the state Stripe reports. */
function affConnect(){
  var box=$("aff-connect"); if(!box) return;
  api("/api/v1/affiliate/connect").then(function(d){
    box=$("aff-connect"); if(!box||!box.parentNode) return;
    d=d||{};
    box.className="";
    if(!d.is_affiliate){
      box.innerHTML='<p style="opacity:.8;margin:0">Join the affiliate programme first — then you can connect a payout account.</p>';
      return;
    }
    var h="";
    if(!d.connected){
      h+='<p style="opacity:.85;margin:0 0 8px">'+X(d.message||"Connect a payout account so your commissions can be paid to you.")+'</p>';
      if(d.can_connect){
        h+='<button class="btn btn-p" id="aff-connect-start">Connect payout account</button>';
      } else {
        h+='<p style="opacity:.7;margin:0">Your earnings are recorded and safe. The operator has not switched payouts on yet.</p>';
      }
    } else {
      var badge = d.status==="active" ? '<span class="badge bg">ready</span>'
                : d.status==="restricted" ? '<span class="badge" style="background:#b45309;color:#fff">Stripe needs more information</span>'
                : '<span class="badge bb">onboarding not finished</span>';
      h+='<p style="margin:0 0 6px">'+badge+' <span style="font-size:12px;opacity:.75">account &hellip;'+X(d.account_tail||"")+'</span></p>';
      h+='<p style="opacity:.85;margin:0 0 8px">'+X(d.message||"")+'</p>';
      var due = d.requirements_due||[];
      if(due.length){
        h+='<p style="font-size:12px;opacity:.8;margin:0 0 8px">Still needed by Stripe: '+X(due.join(", "))+'</p>';
      }
      if(d.disabled_reason){ h+='<p style="font-size:12px;color:#b45309;margin:0 0 8px">'+X(d.disabled_reason)+'</p>'; }
      h+='<div style="display:flex;gap:6px;flex-wrap:wrap">'
        +(d.status==="active"?"":'<button class="btn btn-p" id="aff-connect-start">Finish connecting</button>')
        +'<button class="btn btn-o" id="aff-connect-refresh">Refresh status</button>'
        +'<span id="aff-connect-msg" style="font-size:12px;opacity:.8;align-self:center"></span></div>';
    }
    box.innerHTML=h;
    var start=$("aff-connect-start");
    if(start){ start.onclick=function(){
      start.disabled=true;
      api("/api/v1/affiliate/connect",{method:"POST"}).then(function(r){
        if(r&&r.url){ window.location.href=r.url; return; }
        affConnect();
      }).catch(function(e){
        start.disabled=false;
        var m=$("aff-connect-msg")||box;
        m.innerHTML='<span style="color:#b91c1c">'+X((e&&e.message)||"That could not be started.")+'</span>';
      });
    };}
    var rf=$("aff-connect-refresh");
    if(rf){ rf.onclick=function(){
      rf.disabled=true;
      api("/api/v1/affiliate/connect/refresh",{method:"POST"}).then(function(){ affConnect(); })
        .catch(function(e){ rf.disabled=false; var m=$("aff-connect-msg"); if(m) m.innerHTML='<span style="color:#b91c1c">'+X((e&&e.message)||"Could not refresh.")+'</span>'; });
    };}
  }).catch(function(){
    box=$("aff-connect"); if(!box||!box.parentNode) return;
    box.className="";
    box.innerHTML='<p style="color:#b91c1c;margin:0">Could not load your payout account.</p>';
  });
}

/* === AFFILIATE EARNINGS (kanban t_6b43b759) ===
   THE reader for POST /api/v1/affiliate/dashboard. It was the retired standalone portal's private
   endpoint (www-app/funnelswift/affiliate.html, retired by t_4e2d6270) and no shipped screen ever
   called it: this tab rendered only the product picker, so an affiliate could pick what to promote
   and could not see a single referred person or a dollar they had earned. The SERVED affiliate
   guide (www/guide-affiliate.html, "Seeing Who You Referred, and When They Moved") documents this
   exact surface - the plan each referral is on now, the date of their last movement, and what they
   have earned you - so this is the screen that makes that promise true. Everything is read from
   the affiliate's own account on the server (never a body-supplied id). */
function affEarn(){
  var box=$("aff-earn"); if(!box) return;
  api("/api/v1/affiliate/dashboard",{method:"POST",body:"{}"}).then(function(d){
    d=d||{};
    // kanban t_a493e3f2: an async callback must not paint a container a tab switch removed.
    box=$("aff-earn"); if(!box||!box.parentNode) return;
    var h='<div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:12px">'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Earned</div><div style="font-size:20px;font-weight:700">$'+X(d.earned||"0.00")+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Pending</div><div style="font-size:20px;font-weight:700">$'+X(d.pending||"0.00")+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Reversed</div><div style="font-size:20px;font-weight:700">$'+X(d.reversed||"0.00")+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Referred leads</div><div style="font-size:20px;font-weight:700">'+X(String(d.total_leads||0))+'</div></div>'
      +'</div>'
      +'<p style="font-size:12px;opacity:.7;margin-bottom:8px">Earned = customers paying now. Pending = referred, still on a free plan. Reversed = left a paying plan.</p>';
    // A monthly cap on the affiliate's band governs how much can be PAID each calendar month. The
    // numbers are the same ones the operator's payout form shows, so the affiliate reads one rule.
    if(d.monthly_cap!=null){
      var capFmt=function(n){return '$'+Number(n||0).toLocaleString('en-US',{minimumFractionDigits:2,maximumFractionDigits:2});};
      h+='<p style="font-size:12px;margin-bottom:8px;opacity:.85">Monthly cap: '+X(capFmt(d.monthly_cap))+' &middot; paid this month: '+X(capFmt(d.paid_this_month))+' &middot; remaining: '+X(capFmt(d.remaining_cap))+'. The cap resets on the 1st; nothing above it is lost &mdash; it stays owed and is paid from next month.</p>';
    }
    var refs=(d.referrals)||[];
    if(!refs.length){
      h+='<p id="aff-earn-empty" style="opacity:.75">No referred leads yet. Every lead that comes through your account appears here, with the plan they are on and what they have earned you.</p>';
    } else {
      h+='<table class="tbl"><thead><tr><th>Referred lead</th><th>Plan now</th><th>Last movement</th><th>Earned you</th><th>Commission</th></tr></thead><tbody>';
      refs.forEach(function(r){
        var mv=r.last_movement?(X(r.last_movement)+(r.last_movement_date?' '+X(r.last_movement_date):"")):'<span style="opacity:.6">no movement yet</span>';
        h+='<tr><td>'+X(r.name||"Unnamed")+'<br><span style="font-size:11px;opacity:.7">'+X(r.email||"-")+'</span></td>'
          +'<td>'+(r.plan?X(r.plan)+(r.pays?' <span class="badge bb">paid</span>':' <span class="badge">free</span>'):'<span style="opacity:.6">-</span>')+'</td>'
          +'<td>'+mv+'</td><td>$'+X(r.earned||"0.00")+'</td>'
          +'<td>'+(r.commission_status?X(r.commission_status):"-")+'</td></tr>';
      });
      h+='</tbody></table>';
    }
    var mvs=(d.movements)||[];
    if(mvs.length){
      h+='<h3 style="margin-top:14px">Plan movements</h3>'
        +'<table class="tbl"><thead><tr><th>Date</th><th>Movement</th><th>From</th><th>To</th></tr></thead><tbody>';
      mvs.forEach(function(m){
        h+='<tr><td>'+X(m.date||"-")+'</td><td>'+X(m.movement||"-")+'</td><td>'+X(m.from_plan||"-")+'</td><td>'+X(m.to_plan||"-")+'</td></tr>';
      });
      h+='</tbody></table>';
    }
    box.className=""; box.innerHTML=h;
  }).catch(function(e){
    box=$("aff-earn"); if(!box||!box.parentNode) return;
    box.className=""; box.innerHTML='<p id="aff-earn-err" style="color:#b45309">Could not load your earnings: '+X((e&&e.message)||"unknown")+'</p>';
  });
}

/* === MONEY RECONCILIATION (kanban t_379d76d6) ===
   THE reader for GET /api/v1/affiliate/report. The handler returns the signed-in affiliate's OWN
   line in the operator's BY AFFILIATE report (the server resolves the affiliate from the session
   and forces the filter, so another affiliate's row can never be asked for). The totals carry
   earned (the ledger sum), paid, reversed and outstanding side by side plus a `reconciled` flag
   that turns red only when the grouped commission columns disagree with the raw ledger sum. */
function affRecon(){
  var box=$("aff-recon"); if(!box) return;
  api("/api/v1/affiliate/report").then(function(d){
    d=d||{};
    // An async callback must not paint a container a tab switch removed.
    box=$("aff-recon"); if(!box||!box.parentNode) return;
    box.className="";
    if(!d.is_affiliate){
      box.innerHTML='<p style="opacity:.75">'+X(d.message||"Join the programme to see your reconciled totals.")+'</p>';
      return;
    }
    var t=d.totals||{};
    var money=function(v){
      var n=Number(v); if(isNaN(n)) n=0;
      return "$"+n.toLocaleString("en-US",{minimumFractionDigits:2,maximumFractionDigits:2});
    };
    var ok=(t.reconciled!==false);
    var h='<div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:10px">'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Earned (ledger total)</div><div style="font-size:20px;font-weight:700">'+X(money(t.ledger))+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Paid to you</div><div style="font-size:20px;font-weight:700">'+X(money(t.paid))+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Reversed</div><div style="font-size:20px;font-weight:700">'+X(money(t.reversed))+'</div></div>'
      +'<div style="flex:1;min-width:110px"><div style="font-size:12px;opacity:.7">Still owed to you</div><div style="font-size:20px;font-weight:700">'+X(money(t.outstanding))+'</div></div>'
      +'</div>'
      +'<p style="font-size:12px;opacity:.75;margin-bottom:8px">Earned (ledger total) = cleared commissions + held commissions + reversed commissions. Still owed = earned + held &minus; paid to you. '
      +(ok
        ?'<span class="badge bb">balanced</span> Checked against your commission rows &mdash; the totals agree.'
        :'<span class="badge" style="background:#b45309;color:#fff">needs a look</span> These totals do not agree with your commission rows. Nothing is lost &mdash; tell us and we will take a look.')
      +'</p>'
      +'<p style="font-size:12px;opacity:.7;margin:0">'+X(String(t.accounts||0))+' paying account(s) &middot; '+X(String(t.leads||0))+' referred lead(s) &middot; '+X(String(t.purchases||0))+' purchase(s) behind them.</p>';
    box.innerHTML=h;
  }).catch(function(e){
    box=$("aff-recon"); if(!box||!box.parentNode) return;
    box.className="";
    box.innerHTML='<p style="color:#b45309;margin:0">Could not load your reconciled totals: '+X((e&&e.message)||"unknown")+'</p>';
  });
}

/* === PRODUCT LINKS (per-product affiliate credit) ===
   THE reader for GET /api/v1/affiliate-links and the writer for POST /api/v1/affiliate-links. Both
   routes shipped on 2026-09-28 and no served surface ever called either: the Promote tab showed ONE
   main link (the tenant referral code) and the product table, so an affiliate could not mint a link
   that records which product a signup came for, and could not see the codes they already owned.
   The handler resolves the affiliate from the SESSION (never a body affiliate_id), so this screen
   can only ever write the caller's own links. */
/* ── TWO LEDGERS (kanban t_ef7052c9) ─────────────────────────────────────────────────────────────
   Our own software and a verified partner offer are paid on different terms and settle differently, so
   the money is shown in two separate books and is never added together into one figure. The server
   derives which book a commission belongs to from the OFFER it pays on (migration 176's views), so the
   split here is a read model, not a second rule. */
function affBooks(){
  var box=$("aff-books"); if(!box) return;
  api("/api/v1/affiliate/ledger").then(function(d){
    box=$("aff-books"); if(!box||!box.parentNode) return;
    box.className="";
    if(!d||!d.is_affiliate){
      box.innerHTML='<p style="opacity:.75">'+X((d&&d.message)||"Join the programme to see your commissions.")+'</p>';
      return;
    }
    var h="";
    [["third_party",d.third_party],["in_house",d.in_house]].forEach(function(pair){
      var key=pair[0], b=pair[1]||{}, rows=(b.rows||[]), totals=(b.totals||[]);
      var label=b.label || (key==="third_party"?"Verified partner offers":"Official in-house software");
      h+='<div style="margin-bottom:16px"><h4 style="margin:0 0 6px;font-size:14px">'+X(label)
        +' <span style="font-weight:400;color:#64748b;font-size:12px">('+rows.length+' commission'+(rows.length===1?"":"s")+')</span></h4>';
      if(totals.length){
        h+='<div style="font-size:12px;color:#475569;margin-bottom:6px">'+totals.map(function(t){
          return X(t.status)+': <strong>'+X(t.currency)+' '+X(t.total)+'</strong>';
        }).join(" &middot; ")+'</div>';
      } else {
        h+='<p style="font-size:12px;color:#64748b">Nothing in this book yet.</p>';
      }
      if(rows.length){
        h+='<table class="tbl"><thead><tr><th>Offer</th><th>Amount</th><th>Status</th><th>Recorded</th><th>Clears</th></tr></thead><tbody>';
        rows.slice(0,10).forEach(function(r){
          h+='<tr><td>'+X(r.product_name||"Unattributed")+'</td>'
            +'<td>'+X(r.currency||"USD")+' '+X(r.amount)+'</td>'
            +'<td>'+X(r.status)+'</td>'
            +'<td>'+(r.earned_at||r.recorded_at?X(String(r.earned_at||r.recorded_at).slice(0,10)):"\u2014")+'</td>'
            +'<td>'+(r.clears_at?X(String(r.clears_at).slice(0,10)):"\u2014")+'</td></tr>';
        });
        h+='</tbody></table>';
      }
      h+='</div>';
    });
    box.innerHTML=h;
  }).catch(function(e){
    box=$("aff-books"); if(!box||!box.parentNode) return;
    box.className=""; box.innerHTML='<p style="opacity:.8">Could not load your commissions: '+X((e&&e.message)||"unknown")+'</p>';
  });
}

var AFF_PRODUCTS=[];
function affLinks(){
  var box=$("aff-links"); if(!box) return;
  api("/api/v1/affiliate-links").then(function(rows){
    box=$("aff-links"); if(!box||!box.parentNode) return;
    rows=Array.isArray(rows)?rows:((rows&&rows.data)||[]);
    var base=(AFF&&AFF.tracking_link)?String(AFF.tracking_link).split("?")[0]:"";
    var h;
    if(!rows.length){
      h='<p id="aff-links-empty" style="opacity:.75">No product links yet. Pick a product below and create one \u2014 it credits you exactly like your main link and tells you which product the customer wanted.</p>';
    } else {
      h='<table class="tbl"><thead><tr><th>Product</th><th>Code</th><th>Share link</th><th>Created</th><th></th></tr></thead><tbody>';
      rows.forEach(function(l){
        // A partner offer's link is the partner's OWN destination (server-built from the offer's
        // tracking template); an in-house link is this app's own signup door (kanban t_ef7052c9).
        var url = l.share_url || (base?(base+"?ref="+l.tracking_code):("?ref="+l.tracking_code));
        h+='<tr data-aff-link="'+X(l.id||"")+'"><td>'+X(l.target_software||"\u2014")+(l.product_origin==="third_party"?' <span class="badge" style="background:#7c3aed;color:#fff">Verified partner offer</span>':'')+'</td>'
          +'<td><code>'+X(l.tracking_code||"")+'</code></td>'
          +'<td style="word-break:break-all;font-size:12px">'+X(url)+'</td>'
          +'<td>'+(l.created_at?TSFMT(l.created_at,0):"\u2014")+'</td>'
          +'<td><button type="button" class="btn" data-copy="'+X(url)+'" onclick="affCopyText(this)">Copy</button></td></tr>';
      });
      h+='</tbody></table>';
    }
    h+='<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-top:12px">'
      +'<select id="aff-link-product" class="input" style="min-width:220px"></select>'
      +'<button type="button" class="btn btn-p" id="aff-link-create" onclick="affCreateLink()">Create product link</button></div>';
    box.className=""; box.innerHTML=h;
    var sel=$("aff-link-product");
    if(sel){
      var ps=AFF_PRODUCTS||[];
      // The OPTION VALUE is the product id: a link records WHICH offer it sells (`product_id`), and a
      // name is only a label (kanban t_ef7052c9). Three offers could one day share a name.
      sel.innerHTML=ps.length?ps.map(function(p){
        var who=(p.product_origin==="third_party")?" — verified partner":"";
        return '<option value="'+X(p.id)+'" data-name="'+X(p.name)+'">'+X(p.name)+who+'</option>';
      }).join(""):'<option value="">No products available</option>';
    }
  }).catch(function(e){
    box=$("aff-links"); if(!box||!box.parentNode) return;
    box.className=""; box.innerHTML='<p id="aff-links-err" style="color:#b45309">Could not load your product links: '+X((e&&e.message)||"unknown")+'</p>';
  });
}
function affCopyText(b){
  var t=b.getAttribute("data-copy")||"";
  function done(){b.textContent="Copied"; setTimeout(function(){b.textContent="Copy";},1500);}
  try{
    if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(t).then(done,function(){done()});}
    else{var i=document.createElement("textarea");i.value=t;document.body.appendChild(i);i.select();document.execCommand("copy");i.remove();done();}
  }catch(e){alert("Copy failed \u2014 select the link text instead.");}
}
function affCreateLink(){
  var sel=$("aff-link-product"), msg=$("aff-link-msg");
  var pid=sel?String(sel.value||""):"";
  if(!pid){ if(msg) msg.textContent="Pick a product first."; return; }
  var opt=sel.options[sel.selectedIndex];
  var name=opt?String(opt.getAttribute("data-name")||opt.textContent||""):"";
  if(msg) msg.textContent="Creating...";
  // The id is the handle; the name travels too so an older binary (and the operator's list) still
  // reads what the link sells.
  api("/api/v1/affiliate-links",{method:"POST",body:JSON.stringify({product_id:pid,target_software:name})})
    .then(function(r){
      if(msg) msg.textContent="Created"+(r&&r.tracking_code?" "+r.tracking_code:"")+" — it is in the list above.";
      affLinks();
    })
    .catch(function(e){ if(msg) msg.textContent="Could not create: "+((e&&e.message)||"unknown"); });
}

function affRemove(id, btn){
  if(!btn) return;
  btn.disabled=true; var was=btn.textContent; btn.textContent="Removing...";
  api("/api/v1/affiliate/promotable-products/"+encodeURIComponent(id)+"/deselect",{method:"POST",body:"{}"})
    .then(function(r){
      var cb=document.querySelector('.aff-pick[value="'+id+'"]'); if(cb) cb.checked=false;
      btn.textContent="Removed"; btn.disabled=true;
      var s=$("aff-saved"); if(s) s.textContent="Removed from what you promote.";
    })
    .catch(function(e){
      btn.disabled=false; btn.textContent=was;
      alert((e&&e.message)||"Could not remove that product.");
    });
}

function affSave(){
  var ids=[]; document.querySelectorAll(".aff-pick").forEach(function(cb){if(cb.checked)ids.push(cb.value);});
  api("/api/v1/affiliate/promotable-products/select",{method:"POST",body:JSON.stringify({product_ids:ids})})
    .then(function(r){
      var s=$("aff-saved");if(s)s.textContent=(r&&r.message)?r.message:"Saved.";
      // Manual approval: re-render so the just-submitted products show their "pending approval" badge.
      if(r&&r.pending&&r.pending>0&&typeof LMA==="function"){LMA();}
    })
    .catch(function(e){alert((e&&e.message)||"Could not save.");});
}
// (kanban t_5a3c2d9c) RK()/CK()/GK() were the "Your API Key" Show / Copy / Generate controls.
// They are deleted with the retired credential surface.
function CA(id){navigator.clipboard.writeText(window.location.origin+"/ref/"+id).then(function(){alert("Link copied!");});}


/* === AFFILIATE PRODUCTS (platform CRUD — the tenant catalogue is LPR below) === */function LP(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/affiliate-products").then(function(d){
    var all=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Affiliate Products ('+all.length+') <span id="lap-add-btn"></span></h3><p style="color:#64748b;font-size:12px;margin-bottom:8px">Products affiliates can promote and earn commission on.</p><div id="lap-search-wrap" style="margin-bottom:12px"></div><div id="lap-list"></div></div>';
    $("lap-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){LPAF()}},"+ New product"));
    
    var search=El("input",{style:"width:100%;padding:6px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search products by name, category, system tag..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".ap-row").forEach(function(r){
        var n=(r.getAttribute("data-search")||"").toLowerCase();
        r.style.display=n.indexOf(q)>=0?"":"none";
      });
    };
    $("lap-search-wrap").appendChild(search);
    
    if(!all.length){$("lap-list").innerHTML='<p style="color:#64748b;padding:20px">No products. Add one to let affiliates promote it.</p>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Product</th><th>Category</th><th>Price</th><th>Commission</th><th>System Tag</th><th>Active</th><th></th></tr>';
    all.forEach(function(p){
      var tr=El("tr",{"class":"ap-row"});
      tr.setAttribute("data-search",(p.name||"")+" "+(p.category_name||"")+" "+(p.system_tag_name||"")+" "+(p.description||""));
      tr.innerHTML='<td><strong>'+X(p.name||"Product")+'</strong>'+ (p.description?'<br><span style="font-size:10px;color:#94a3b8">'+X(p.description)+'</span>':'') +'</td><td>'+X(p.category_name||"-")+'</td><td>$'+(p.price||"0")+'</td><td>'+(p.default_commission_rate?p.default_commission_rate+"%":"-")+'</td><td><span class="badge" style="background:'+(p.is_active?"#dcfce7;color:#166534":"#fee2e2;color:#991b1b")+'">'+(p.is_active?"Active":"Inactive")+'</span></td><td></td>';
      /* Kanban t_2b82d8f0: the System Tag cell — the list route has always returned it as
         `system_tag_name` (LEFT JOIN `tags`), it was simply never rendered, so an admin could not see
         which product carried which attribution tag. Built by DOM insert rather than by rewriting the
         row template literal above, and the actions cell index moves 5 -> 6 accordingly. */
      var tagTd=El("td"); tagTd.appendChild(document.createTextNode(p.system_tag_name||"-"));
      tr.insertBefore(tagTd,tr.lastElementChild);
      var td=tr.querySelectorAll("td")[6];
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){LPAF(p.id)}},"Edit"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete \""+X(p.name)+"\"?")) api("/api/v1/affiliate-products/"+p.id,{method:"DELETE"}).then(function(){S("ap")});}},"Del"));
      tbl.appendChild(tr);
    });
    $("lap-list").appendChild(tbl);
  });
}

/* Affiliate Product Form (Admin CRUD) */
/* Create a product category from the Affiliate Product form (kanban t_d68d95d2) — the caller for
   POST /api/v1/product-categories, which no shipped surface had. On success the row the API names is
   appended to the select AND SELECTED, so the product being edited lands on it at the next Save (a
   category is useless until something carries it). Errors are SAID with the API's own message: api()
   already turns an unrouted path or an empty body into "Error <status> ...", so a failure can never
   read as "the button did nothing". The response carries {id, message}; the select needs the id, so a
   body without one is reported instead of appearing to work. */
function ACAT(fac){
  var inp=$("fac-new-name");
  var nm=((inp&&inp.value)||"").trim();
  if(!nm){showMsg("Category name is required","me");return;}
  showMsg("Adding category...","mi");
  api("/api/v1/product-categories",{method:"POST",body:JSON.stringify({name:nm})}).then(function(r){
    var id=r&&r.id;
    if(!id){showMsg("The API answered without a category id","me");return;}
    fac.appendChild(El("option",{value:id},X(nm)));
    fac.value=id;
    if(inp) inp.value="";
    showMsg("Category "+nm+" added and selected. Press Save to put this product in it.","mk");
  }).catch(function(e){showMsg(e.message||"Could not add the category","me");});
}

/* Rename the selected product category (2026-11-19). The id comes from the select, which offers the
   workspace's own categories plus the fleet's shared ones; PUT /api/v1/product-categories/:id is
   tenant-scoped, so a shared row answers 404 "Category not found" and the message says exactly that
   instead of a generic failure. The option's label is updated in place, so the product form stays on
   the row the user was editing. */
function RCAT(fac){
  if(!fac||!fac.value){showMsg("Pick a category in the list first, then press Rename.","me");return;}
  var cur=fac.options[fac.selectedIndex]?fac.options[fac.selectedIndex].text:"";
  var nm=window.prompt("New name for this category:",cur||"");
  if(nm===null) return;
  nm=(nm||"").trim();
  if(!nm){showMsg("A category name is required.","me");return;}
  if(nm===cur){showMsg("That is already the category's name.","mi");return;}
  api("/api/v1/product-categories/"+fac.value,{method:"PUT",body:JSON.stringify({name:nm})}).then(function(){
    if(fac.options[fac.selectedIndex]) fac.options[fac.selectedIndex].text=nm;
    showMsg("Category renamed to "+nm+".","mk");
  }).catch(function(e){
    var m=(e&&e.message)||"Could not rename the category";
    if(/not found/i.test(m)) m=m+" — only a category your own workspace created can be renamed; the shared ones are managed by the fleet.";
    showMsg(m,"me");
  });
}

/* Delete the selected product category (2026-11-19). Products in it keep their rows and become
   uncategorised (the API unlinks them first); the select drops the option and falls back to "(None)"
   when nothing is left to carry. Same 404 story as the rename for a shared category. */
function DCAT(fac){
  if(!fac||!fac.value){showMsg("Pick a category in the list first, then press Delete.","me");return;}
  var cur=fac.options[fac.selectedIndex]?fac.options[fac.selectedIndex].text:"this category";
  if(!window.confirm("Delete the category \""+cur+"\"? Products in it keep their row and become uncategorised.")) return;
  api("/api/v1/product-categories/"+fac.value,{method:"DELETE"}).then(function(){
    var idx=fac.selectedIndex;
    if(idx>=0) fac.remove(idx);
    if(!fac.options.length) fac.appendChild(El("option",{value:""},"(None)"));
    showMsg("Category \""+cur+"\" deleted.","mk");
  }).catch(function(e){
    var m=(e&&e.message)||"Could not delete the category";
    if(/not found/i.test(m)) m=m+" — only a category your own workspace created can be deleted; the shared ones are managed by the fleet.";
    showMsg(m,"me");
  });
}

function LPAF(id){
  if(id) api("/api/v1/affiliate-products").then(function(d){
    var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    var p=a.find(function(x){return x.id===id});
    LPAFS(p||{id:id});
  });
  else LPAFS({is_active:true,default_commission_rate:10});
}
function LPAFS(p){
  O(p.id?"Edit Product":"Add Product",function(){
    var mb=$("mb"); mb.innerHTML=""; $("mf").innerHTML="";
    mb.appendChild(ff("Name", El("input",{id:"fan",value:p.name||""})));
    /* Category (kanban t_a0214025): this control used to be a free-text input whose value went out as
       `category_name` — a field NO request struct has (CreateProductRequest/UpdateProductRequest take
       `category_id`), so serde dropped it silently: POST answered 201 and the row's category_id stayed
       NULL, and the list's `p.category_name||"-"` cell therefore read "-" for every row whatever it
       held (the same silent-drop class as `is_active` in t_db6fa3c0). It is now a select over the
       categories a product can actually CARRY (`GET /api/v1/product-categories`, which offers the
       workspace's own categories plus the fleet's system-tenant ones — the same scope the product list
       itself uses) writing the real `category_id`. An empty choice sends null, which the API treats as
       "leave the stored value alone", so a no-touch save can never move the product off its category.
       An id that the route does not offer (a category deleted behind the product's back — the column
       carries no FK) falls back to "None" on screen; the stored value is still preserved on save. */
    var fac=El("select",{id:"fac"});
    mb.appendChild(ff("Category", fac));
    /* New category (kanban t_d68d95d2): POST /api/v1/product-categories had ZERO callers in any
       served tree (census: grep -c product-categories www-app/index.html = 2, both the GET above), so
       a workspace could only ever pick from the fleet's 7 system-tenant rows and had to call the API
       by hand to add one of its own. The route IS tenant-scoped — create_category binds the caller's
       auth.tenant_id — so a workspace OWNS the category it creates here, and the row the response
       names is immediately offered by the select beside it. Name only: the route derives the slug from
       the name when the request sends none, and product_categories has no unique index on name or
       slug, so this control invents no rule the API does not enforce. */
    var fcw=El("div",{style:"display:flex;gap:6px;margin-top:6px"});
    fcw.appendChild(El("input",{id:"fac-new-name",placeholder:"New category name",style:"flex:1;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px"}));
    fcw.appendChild(El("button",{"class":"btn btn-sm btn-o",id:"fac-new-btn",onclick:function(){ACAT(fac);}},"+ Add category"));
    /* Rename / Delete the category currently selected (2026-11-19). PUT and DELETE
       /api/v1/product-categories/:id have existed since this control was built and NO shipped surface
       called either: a workspace that typed a category name wrong could not fix it, and one it no
       longer wanted could not be removed (a backend route with no UI is a defect). Both handlers are
       tenant-scoped, so the fleet's shared/system categories answer 404 "Category not found" — the
       toast says that plainly rather than pretending. Delete unlinks the workspace's own products
       first (the column has no foreign key), so they keep their rows and become uncategorised. */
    fcw.appendChild(El("button",{"class":"btn btn-sm btn-o",id:"fac-ren-btn",title:"Rename the category selected above. Only a category your own workspace created can be changed.",onclick:function(){RCAT(fac);}},"Rename"));
    fcw.appendChild(El("button",{"class":"btn btn-sm btn-o",id:"fac-del-btn",title:"Delete the category selected above. Products in it keep their row and become uncategorised. Only your own workspace's categories can be deleted.",onclick:function(){DCAT(fac);}},"Delete"));
    mb.appendChild(fcw);
    api("/api/v1/product-categories").then(function(d){
      var cats=Array.isArray(d)?d:(d&&d.data?d.data:[]);
      /* "(None)" is offered ONLY while the product carries no category (the Add form, or an edit of an
         uncategorised product). The API has no way to CLEAR a stored category — `update_affiliate_product`
         keeps the stored value when the key is null or absent, exactly like `is_active` — so an option
         that pretended to remove one would be the very kind of decorative control this card deletes. */
      if(!p.category_id) fac.appendChild(El("option",{value:""},"(None)"));
      cats.forEach(function(c){fac.appendChild(El("option",{value:c.id},X(c.name||"")));});
      /* A stored id the route does not offer (its category was deleted behind the product's back — the
         column carries no FK) still gets its own option, so the select shows what the row HOLDS and a
         no-touch save leaves it where it is. */
      if(p.category_id&&!cats.some(function(c){return c.id===p.category_id;})){
        fac.appendChild(El("option",{value:p.category_id},X(p.category_name||"Unknown category")));}
      fac.value=p.category_id||"";
    }).catch(function(){if(!p.category_id) fac.appendChild(El("option",{value:""},"(None)"));});
    /* System Tag (kanban t_2b82d8f0) — the affiliate-attribution link. `tag_logic::attribute_affiliate_on_tags`
       (src/tag_logic.rs:319) turns "a lead carries this tag" into a pending `affiliate_commissions` row for
       the affiliate who brought the lead, resolved through every product whose `system_tag_id` equals the
       tag: a product with NO tag can be promoted but never attributed. That link was API-only — this form
       sent no `system_tag_id` at all, and `GET /api/v1/admin/system-tags` (admin-only, rows {id,name,color},
       built for exactly this dropdown) had no caller in any shipped surface. This select is that caller.
       "(No system tag)" is a real choice, not decoration: a bare `system_tag_id:null` KEEPS the stored tag
       (measured on the deployed binary), so the reversal goes out as the API's additive
       `clear_system_tag` flag — otherwise an admin could attach a tag to a commission path for ever. */
    var fas=El("select",{id:"fass"});
    mb.appendChild(ff("System Tag", fas));
    fas.appendChild(El("option",{value:""},"(No system tag)"));
    /* The row's own tag first, so the select shows what the product HOLDS even after the tag stops being
       offered (a deleted tag leaves a dangling id — the column carries no FK, exactly like category_id). */
    if(p.system_tag_id) fas.appendChild(El("option",{value:p.system_tag_id},X(p.system_tag_name||"Current system tag")));
    api("/api/v1/admin/system-tags").then(function(d){
      var sts=Array.isArray(d)?d:(d&&d.data?d.data:[]);
      sts.forEach(function(t){ if(t.id===p.system_tag_id) return; fas.appendChild(El("option",{value:t.id},X(t.name||""))); });
    }).catch(function(){});
    fas.value=p.system_tag_id||"";
    mb.appendChild(ff("Price ($)", El("input",{id:"fap",type:"number",step:"any",inputmode:"decimal",value:p.price||""})));
    /* kanban t_5c2a9bde: a plan-derived product (`plan_stated` → plan_id IS NOT NULL) has no rate of its
       own — the plan's commission_rate IS its rate (kanban t_92bd5eb6) and the API now refuses a change
       with a 409 naming the plan. Lock the field and say where the number comes from. */
    var cr=ff("Commission %", El("input",{id:"far",type:"number",step:"any",inputmode:"decimal",value:p.default_commission_rate||""}));
    if(p.plan_stated){
      var cri=cr.querySelector("input"); if(cri) cri.readOnly=true;
      cr.appendChild(El("div",{style:"font-size:11px;color:#64748b"},"Comes from its plan"+(p.plan_name?" "+p.plan_name:"")+" — edit the plan to change it."));
    }
    mb.appendChild(cr);
    mb.appendChild(ff("URL", El("input",{id:"fau",value:p.url||"",placeholder:"Product page URL"})));
    mb.appendChild(ff("Description", El("textarea",{id:"fad",value:p.description||"",style:"height:60px"})));
    /* ── THE OFFER (kanban t_ef7052c9) ───────────────────────────────────────────────────────────
       One lifecycle (Status), one classification (Shelf), and the terms a partner offer is sold on.
       The shelf is DATA — it decides the shelf the affiliate sees AND the commission ledger — and it
       is the same `product_origin` word the operator console and the API use. */
    var fast=El("select",{id:"fast"});
    ["draft","live","paused","ended"].forEach(function(st){
      var o=El("option",{value:st},st); if((p.status||"draft")===st) o.selected=true; fast.appendChild(o);
    });
    mb.appendChild(ff("Status", fast));
    var faorig=El("select",{id:"faorig"});
    [["in_house","Official in-house software"],["third_party","Verified partner offer"]].forEach(function(pair){
      var o=El("option",{value:pair[0]},pair[1]); if((pair[0]==="third_party")===!!p.is_third_party) o.selected=true; faorig.appendChild(o);
    });
    mb.appendChild(ff("Shelf (who sells it)", faorig));
    mb.appendChild(ff("Business name", El("input",{id:"faown",value:p.owner_name||"",placeholder:"SwiftSoftware or the partner company"})));
    var faptype=El("select",{id:"faptype"});
    ["software","saas","course","service","physical","other"].forEach(function(t){
      var o=El("option",{value:t},t); if((p.product_type||"software")===t) o.selected=true; faptype.appendChild(o);
    });
    mb.appendChild(ff("Product type", faptype));
    var factp=El("select",{id:"factp"});
    [["percentage","percentage of the sale"],["flat","flat amount"]].forEach(function(pair){
      var o=El("option",{value:pair[0]},pair[1]); if((p.commission_type||"percentage")===pair[0]) o.selected=true; factp.appendChild(o);
    });
    mb.appendChild(ff("Commission type", factp));
    mb.appendChild(ff("Flat amount", El("input",{id:"faf",inputmode:"decimal",value:p.flat_commission_amount!=null?p.flat_commission_amount:"",placeholder:"Used when the type is flat"})));
    mb.appendChild(ff("Currency", El("input",{id:"facur",value:p.currency||"USD",maxlength:"3"})));
    mb.appendChild(ff("Hold (days)", El("input",{id:"fahold",type:"number",min:"0",step:"1",value:p.hold_days!=null?p.hold_days:30})));
    mb.appendChild(ff("Attribution window (months)", El("input",{id:"faw",type:"number",min:"0",step:"1",value:p.attribution_window_months!=null?p.attribution_window_months:"",placeholder:"Blank = lifetime"})));
    mb.appendChild(ff("Payout method note", El("input",{id:"fapay",value:p.payout_method_note||""})));
    mb.appendChild(ff("Partner contact", El("input",{id:"fapc",value:p.partner_contact||""})));
    mb.appendChild(ff("Tracking template", El("input",{id:"fatt",value:p.tracking_template||"",placeholder:"https://partner.com/?ref={code} (optional)"})));
    mb.appendChild(ff("Instructions for affiliates", El("textarea",{id:"fainstr",value:p.instructions_md||"",style:"height:70px"})));
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){
      /* `category_id`, never `category_name` (kanban t_a0214025): the select's empty value must go out
         as JSON null, not as "" — axum answers `""` with a bare 422 ("UUID parsing failed") instead of
         the app's own error body. null = "keep whatever the row has" (see update_affiliate_product). */
      var stsp=$("fass").value||"";
      /* EXACT MONEY ENTRY (kanban t_72e1fae7): the price and rate boxes go out as the TEXT that was
         typed, so the server parses the exact decimal. parseFloat here was the weak spot. Up to four
         decimal places is what the columns store; more is refused before it is sent. */
      var priceText=String($("fap").value||"").trim();
      var rateText=String($("far").value||"").trim();
      if(!/^\d+(\.\d{1,4})?$/.test(priceText||"0")){showMsg("Price must be a number with up to 4 decimal places, for example 1234.5678","me");return;}
      if(!/^\d+(\.\d{1,4})?$/.test(rateText||"0")){showMsg("Commission % must be a number with up to 4 decimal places","me");return;}
      var d={name:$("fan").value,category_id:($("fac").value||null),price:priceText||"0",url:$("fau").value,description:$("fad").value,system_tag_id:stsp||null,
        /* ONE lifecycle + the offer's terms (kanban t_ef7052c9). `status` decides is_active on the
           server, so no separate Active key is sent; `product_origin` is the shelf and the server
           derives is_third_party from it. Empty text boxes CLEAR those notes (the API's own rule). */
        status:$("fast").value,
        product_origin:$("faorig").value,
        owner_name:$("faown").value,
        product_type:$("faptype").value,
        commission_type:$("factp").value,
        currency:String($("facur").value||"USD").toUpperCase(),
        payout_method_note:$("fapay").value,
        partner_contact:$("fapc").value,
        tracking_template:$("fatt").value,
        instructions_md:$("fainstr").value};
      /* Numbers go out as JSON numbers, never numeric strings: serde refuses a string for i32. A blank
         box is DROPPED (PUT keeps the stored value); a typed 0 on the window means lifetime. */
      var holdVal=String($("fahold").value||"").trim();
      if(holdVal!==""){ var hn=parseInt(holdVal,10); if(!isNaN(hn)) d.hold_days=hn; }
      var winVal=String($("faw").value||"").trim();
      if(winVal!==""){ var wn=parseInt(winVal,10); if(!isNaN(wn)) d.attribution_window_months=wn; }
      var flatText=String($("faf").value||"").trim();
      if(flatText){
        if(!/^\d+(\.\d{1,4})?$/.test(flatText)){showMsg("Flat amount must be a number with up to 4 decimal places","me");return;}
        d.flat_commission_amount=flatText;
      }
      d.default_commission_rate=rateText||"0";
      /* kanban t_5c2a9bde: a plan-derived product's rate is its plan's, so the payload never carries the
         key for one — the route writes the plan's rate back and refuses anything else (409). */
      if(p.plan_stated) delete d.default_commission_rate;
      /* `system_tag_id` (kanban t_2b82d8f0): the select's empty value goes out as JSON null and never as
         "" (axum answers a bare 422 "UUID parsing failed"), exactly like `category_id` above. null alone
         KEEPS a stored tag, so un-assigning one has to say so: `clear_system_tag` is the API's additive
         reversal — sent only when the admin moves a product that HAS a tag to "(No system tag)". */
      if(!stsp&&p.system_tag_id) d.clear_system_tag=true;
      if(!d.name.trim()){showMsg("Name is required","me");return;}
      showMsg("Saving...","mi");
      var m=p.id?"PUT":"POST", u=p.id?"/api/v1/affiliate-products/"+p.id:"/api/v1/affiliate-products";
      api(u,{method:m,body:JSON.stringify(d)}).then(function(){C();S("ap")}).catch(function(e){showMsg(e.message||"Save failed","me")});
    }},"Save"));
  });
}

/* ── THE TWO SHELVES (kanban t_ef7052c9, David 2026-12-11) ───────────────────────────────────────
   The affiliate catalogue is TWO shelves because they are two different deals, and an affiliate must
   never be confused about WHO PAYS THEM:
     · Official in-house software — SwiftSoftware sells it. The customer starts on our free plan and
       upgrading in app is what pays the affiliate.
     · Verified partner offers — another company we verified sells it (ADASwift is SwiftImpact
       Solutions'). The partner records the sale and the offer's own terms apply.
   The badge STRINGS come from the server (`shelf_badge`) so the wording cannot drift between screens;
   the classification itself is DATA on the product row (`product_origin`), never a list in this file. */
function shelfBadge(p){
  var tp = !!(p && p.product_origin==="third_party");
  var label = (p && p.shelf_badge) ? p.shelf_badge : (tp ? "Verified partner offer" : "Official in-house software");
  var bg = tp ? "#7c3aed" : "#0369a1";
  return '<span class="badge" style="background:'+bg+';color:#fff;white-space:nowrap">'+X(label)+'</span>';
}
/* How an offer pays, in the language the panel uses: a percentage of the recorded sale, or a flat
   amount in its own currency — never one dressed up as the other. */
function commissionText(p){
  if(!p) return "\u2014";
  var cur = p.currency || "USD";
  var hold = (p.hold_days!=null) ? '<br><span style="font-size:11px;color:#64748b">held '+X(p.hold_days)+' days</span>' : '';
  if(p.commission_type==="flat" && p.flat_commission_amount!=null && p.flat_commission_amount!==""){
    return '<strong>'+X(cur)+' '+X(p.flat_commission_amount)+'</strong> flat'+hold;
  }
  var rate = (p.commission_rate!=null ? p.commission_rate : p.default_commission_rate);
  if(rate==null || rate==="") return "\u2014";
  return '<strong>'+X(rate)+'%</strong>'+hold;
}
/* Mint (or re-read) this offer's link and copy it. The SERVER builds the URL — a partner offer's link
   is the partner's own destination, an in-house link is our signup door — so the screen can never
   offer a different link from the API. */
function affCopyOfferLink(id, btn){
  if(!id){ return; }
  api("/api/v1/affiliate-links",{method:"POST",body:JSON.stringify({product_id:id})}).then(function(r){
    var url=(r&&r.share_url)||((window.location.origin||"")+"/ref/"+((r&&r.tracking_code)||""));
    var cell=(btn&&btn.parentNode)?btn.parentNode.querySelector(".aff-offer-url"):null;
    if(cell) cell.textContent=url;
    function done(){ if(btn){ var was=btn.textContent; btn.textContent="Copied"; setTimeout(function(){btn.textContent=was;},1500); } }
    try{
      if(navigator.clipboard&&navigator.clipboard.writeText){ navigator.clipboard.writeText(url).then(done,function(){ prompt("Copy this link:",url); }); }
      else { prompt("Copy this link:",url); }
    }catch(e){ prompt("Copy this link:",url); }
  }).catch(function(e){ alert((e&&e.message)||"Could not create that link."); });
}
/* Affiliate Products (user — the two-shelf catalogue) */
function LPR(){
  /* is_active=true: the affiliate-facing catalog offers only products that are still the thing being
     promoted and attributed. Both attribution readers resolve a product WHERE is_active = true only
     (tag_logic::attribute_affiliate_on_tags writes no commission for a retired one;
     affiliate_tracking_handler::handle_affiliate_upgrade_event leaves the commission's product_id
     NULL), so a retired product must not be offered here. The ADMIN list (LP above) deliberately
     keeps the unfiltered route — it is the only screen that can re-tick a product, so hiding
     inactive rows there would make the checkbox one-way. */
  api("/api/v1/affiliate-products?is_active=true").then(function(d){
    var all=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    var by={in_house:[],third_party:[]};
    all.forEach(function(p){ by[(p&&p.product_origin==="third_party")?"third_party":"in_house"].push(p); });
    var ct=$("ct"); if(!ct) return;
    ct.innerHTML='<div class="cc"><h3>Products to Promote ('+all.length+')</h3>'
      +'<p style="color:#64748b;font-size:12px;margin-bottom:12px">Two shelves, because they are two different deals. '
      +'<strong>Official in-house software</strong> is sold by SwiftSoftware &mdash; the customer starts on our free plan and upgrading is what pays you. '
      +'<strong>Verified partner offers</strong> are sold by another company we have verified &mdash; they record the sale and the offer\'s own terms apply. '
      +'Copy an offer\'s link to promote it.</p><div id="lpr-list"></div></div>';
    var box=$("lpr-list");
    if(!all.length){ box.innerHTML='<p style="color:#64748b;padding:20px;text-align:center">No products available yet.</p>'; return; }
    ["in_house","third_party"].forEach(function(key){
      var rows=by[key]; if(!rows.length) return;
      var title = key==="third_party" ? "Verified partner offers" : "Official in-house software";
      if(rows[0].catalogue_group_name) title=rows[0].catalogue_group_name;
      var wrap=El("div",{style:"margin-bottom:22px"});
      wrap.innerHTML='<h4 style="margin:0 0 8px;font-size:15px">'+X(title)
        +' <span style="font-weight:400;color:#64748b;font-size:12px">('+rows.length+')</span></h4>';
      var tbl=El("table");
      tbl.innerHTML='<tr><th>Offer</th><th>Who pays</th><th>Type</th><th>Commission</th><th>Link</th></tr>';
      rows.forEach(function(p){
        var tr=El("tr");
        var desc = p.description ? '<br><span style="font-size:11px;color:#94a3b8">'+X(p.description)+'</span>' : '';
        var instr = "";
        if(p.instructions_md||p.payout_method_note||p.partner_contact){
          instr='<details style="margin-top:6px"><summary style="cursor:pointer;font-size:12px;color:#0369a1">Read before you promote</summary>'
            +(p.instructions_md?'<div style="font-size:12px;color:#475569;white-space:pre-wrap;margin-top:4px">'+X(p.instructions_md)+'</div>':'')
            +(p.payout_method_note?'<div style="font-size:11px;color:#64748b;margin-top:4px">Payout: '+X(p.payout_method_note)+'</div>':'')
            +(p.partner_contact?'<div style="font-size:11px;color:#64748b">Partner contact: '+X(p.partner_contact)+'</div>':'')
            +'</details>';
        }
        tr.innerHTML='<td><strong>'+X(p.name||"Product")+'</strong>'+desc+instr+'</td>'
          +'<td>'+shelfBadge(p)+'</td>'
          +'<td>'+X(p.product_type||"software")+'</td>'
          +'<td>'+commissionText(p)+'</td>'
          +'<td style="white-space:nowrap"><button type="button" class="btn" data-aff-offer-link="'+X(p.id)+'">Copy link</button>'
          +'<div class="aff-offer-url" style="font-size:11px;color:#64748b;margin-top:4px;word-break:break-all;max-width:220px"></div></td>';
        tbl.appendChild(tr);
      });
      wrap.appendChild(tbl);
      box.appendChild(wrap);
    });
    box.querySelectorAll("[data-aff-offer-link]").forEach(function(b){
      b.onclick=function(){ affCopyOfferLink(b.getAttribute("data-aff-offer-link"), b); };
    });
  }).catch(function(e){ var ct=$("ct"); if(ct) ct.innerHTML='<div class="card"><p>Could not load products: '+X((e&&e.message)||"unknown")+'</p></div>'; });
}
/* kanban t_dc79fb2a: LDM()/SD() ("Domain Settings") were RETIRED with the tab. Their only write was
   PUT /api/v1/settings {key:"custom_domain"} - the same key the visible Settings screen writes, from
   the same handler - so no caller is lost and no route is orphaned. S("domains") now redirects (see
   MOVED in S()). */
function planCell(x){
  if(!x.plan && !x.last_movement) return '<span style="color:#94a3b8">\u2014</span>';
  var out = x.plan ? '<strong>'+X(x.plan)+'</strong>'+(x.pays?'':' <span style="color:#94a3b8;font-size:12px">(free)</span>') : '<span style="color:#94a3b8">no account</span>';
  if(x.last_movement){
    var l = x.last_movement==='upgrade' ? 'Upgraded' : (x.last_movement==='downgrade' ? 'Downgraded' : (x.last_movement==='start' ? 'Started' : 'Changed plan'));
    var c = x.last_movement==='upgrade' ? '#16a34a' : (x.last_movement==='downgrade' ? '#b45309' : '#64748b');
    out += '<br><span style="color:'+c+';font-size:12px;font-weight:600">'+l+'</span>'+
           (x.last_movement_date ? ' <span style="color:#64748b;font-size:12px">'+X(x.last_movement_date)+'</span>' : '');
  }
  return out;
}

function LAL(){
  var ct=$("ct"); if(!ct) return;
  if(!U||!U.is_admin){
    ct.innerHTML='<div class="cc"><h3>Affiliate Leads</h3><p style="color:#64748b;padding:10px">This is part of the programme control centre, so it is for the platform admin.</p></div>';
    return;
  }
  api("/api/v1/admin/affiliate-leads").then(function(d){
    var leads=(d&&d.leads)||[], s=(d&&d.summary)||{};
    var total=s.total||0, credited=s.credited||0;
    ct.innerHTML=
      '<div class="cc"><h3>Affiliate Leads ('+total+')</h3>'+
      '<p style="color:#64748b;font-size:12px;margin-bottom:10px">Every lead that came in through the programme. '+
      '<strong>Affiliate</strong> is who gets credited \u2014 <strong>system</strong> means nobody does. '+
      'The last column tells you whether that lead later joined the programme themselves.</p>'+
      '<div class="grd" id="al-grd"></div>'+
      '<div id="al-search-wrap" style="margin:12px 0"></div><div id="al-list"></div></div>';

    var cards=[
      ["Leads through the programme", total],
      ["Credited to an affiliate", credited],
      ["Not credited (system)", Math.max(0, total-credited)],
      ["Upgraded to a paying plan", s.upgraded||0],
      ["Downgraded", s.downgraded||0],
      ["Leads who became affiliates", s.became_affiliates||0],
      ["Commission value", "$"+(s.commission_value||"0.00")]
    ];
    var g=$("al-grd");
    cards.forEach(function(c){
      var d1=El("div",{"class":"crd"});
      d1.innerHTML='<div style="font-size:12px;color:#64748b">'+X(c[0])+'</div><div style="font-size:20px;font-weight:600">'+X(String(c[1]))+'</div>';
      g.appendChild(d1);
    });

    var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",
                           placeholder:"Search by lead, email, or affiliate..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".al-row").forEach(function(r){
        r.style.display=(r.getAttribute("data-s")||"").indexOf(q)>-1?"":"none";
      });
    };
    $("al-search-wrap").appendChild(search);

    if(!leads.length){
      $("al-list").innerHTML='<p style="color:#64748b;padding:20px;text-align:center">No affiliate leads yet. '+
        'This fills up as affiliates hand out their forms \u2014 every capture shows here with the affiliate it credits.</p>';
      return;
    }
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Lead</th><th>Affiliate</th><th>Plan / last movement</th><th>Commission</th><th>Became an affiliate</th><th>Tag</th><th>Added</th></tr>';
    leads.forEach(function(x){
      var comm = (Number(x.earned) > 0)
        ? '<strong>$'+X(x.earned)+'</strong> <span style="color:#16a34a;font-size:12px">earned</span>'
        : ((x.commission_count>0)
            ? '<span style="color:#64748b">$'+X(x.commission_total||"0.00")+' ('+X(x.commission_status||"pending")+')</span>'
            : '<span style="color:#94a3b8">\u2014</span>');
      var aff = x.attributed
        ? '<strong>'+X(x.affiliate_name||"")+'</strong>'
        : '<span style="color:#64748b">system</span>';
      var tr=El("tr",{"class":"al-row"});
      tr.setAttribute("data-s",((x.name||"")+" "+(x.email||"")+" "+(x.affiliate_name||"")+" "+((x.tags||[]).join(" "))).toLowerCase());
      tr.innerHTML='<td><strong>'+X(x.name||"Unnamed")+'</strong><br><span style="color:#64748b;font-size:12px">'+X(x.email||"\u2014")+(x.phone?' \u00b7 '+X(x.phone):'')+'</span></td>'+
        '<td>'+aff+'</td>'+
        '<td>'+planCell(x)+'</td>'+
        '<td>'+comm+'</td>'+
        '<td>'+(x.became_affiliate?'<span style="color:#16a34a;font-weight:600">Yes</span>':'<span style="color:#94a3b8">No</span>')+'</td>'+
        '<td>'+(((x.tags||[]).length)?X((x.tags||[]).join(", ")):'<span style="color:#94a3b8">\u2014</span>')+'</td>'+
        '<td>'+TSFMT(x.created_at,0)+'</td>';
      tbl.appendChild(tr);
    });
    $("al-list").appendChild(tbl);
  }).catch(function(e){
    ct.innerHTML='<div class="cc"><h3>Affiliate Leads</h3><p style="color:#b91c1c">Could not load: '+X(String(e&&e.message?e.message:e))+'</p></div>';
  });
}

function LA(){
  var ct=$("ct");
  if(!U||!U.is_admin){
    /* kanban t_8101edb5 — the Referral Signups panel is the tenant's OWN data (its code, the
       signups its link produced), so it renders for EVERY signed-in tenant; only the cross-tenant
       affiliate list further down is an admin view. Before this a non-admin landing here got the
       "Loading..." placeholder forever, on the very screen the affiliate guide sends them to for
       the link they are told to share. */
    if(ct){ ct.innerHTML='<div class="cc" id="la-ref"><p style="color:#64748b;padding:10px">Loading referral signups…</p></div>'; LREF(); }
    return;
  }
  api("/api/v1/affiliates").then(function(d){
    var all=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Affiliates ('+all.length+')</h3><div id="la-search-wrap" style="margin-bottom:12px"></div><div id="la-list"></div></div><div class="cc" id="la-ref"><p style="color:#64748b;padding:10px">Loading referral signups…</p></div>';
    LREF();
    
    var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search affiliates by name, email, or ID..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".af-row").forEach(function(r){
        var n=(r.getAttribute("data-name")||"").toLowerCase();
        var e=(r.getAttribute("data-email")||"").toLowerCase();
        var i=(r.getAttribute("data-id")||"").toLowerCase();
        r.style.display=(n.indexOf(q)>=0||e.indexOf(q)>=0||i.indexOf(q)>=0)?"":"none";
      });
    };
    $("la-search-wrap").appendChild(search);
    
    if(!all.length){$("la-list").innerHTML='<p style="color:#64748b;padding:20px;text-align:center">No affiliates.</p>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Name</th><th>Email</th><th>ID</th><th>Commission</th><th>Industry</th><th></th></tr>';
    all.forEach(function(x){
      var tr=El("tr",{"class":"af-row"});
      tr.setAttribute("data-name",x.name||"");
      tr.setAttribute("data-email",x.email||"");
      tr.setAttribute("data-id",x.affiliate_id||x.id||"");
      tr.innerHTML='<td><strong>'+X(x.name||"Unnamed")+'</strong></td><td>'+X(x.email||"-")+'</td><td><code>'+X(x.affiliate_id||x.id||"-")+'</code></td><td>'+(x.commission_rate?x.commission_rate+"%":"-")+'</td><td>'+X(x.industry||"-")+'</td><td></td>';
      var td=tr.querySelectorAll("td")[5];
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete affiliate \""+X(x.name||"")+"\"?")) api("/api/v1/affiliates/"+x.id,{method:"DELETE"}).then(function(){S("affiliates")});}},"Del"));
      tbl.appendChild(tr);
    });
    $("la-list").appendChild(tbl);
  });
}

/* === REFERRAL SIGNUPS ===
   THE reader for referral_tracking (kanban t_66cf5241). POST /api/v1/auth/signup has always written
   one row per signup that arrived with an affiliate_code, and nothing ever read the table back: no
   count, no report, no page. This panel is that reader - the per-code count plus the signups it
   counted, from GET /api/v1/affiliate-referrals. */
function LREF(){
  var box=document.getElementById("la-ref"); if(!box) return;
  api("/api/v1/affiliate-referrals").then(function(d){
    d=d||{};
    var total=d.total_signups||0, codes=d.by_code||[], recent=d.recent||[];
    var h='<h3>Referral Signups (<span id="lref-total">'+total+'</span>)</h3>';
    h+='<p style="color:#64748b;font-size:12px;margin-bottom:8px">Signups that arrived with an affiliate code (the <code>?ref=</code> link), counted per code.</p>';
    /* YOUR REFERRAL LINK (kanban t_8101edb5). `www/guide-affiliate.html` tells every tenant they
       have a shareable affiliate link, and this panel is the screen that has to hand it over. The
       code is the workspace's own (`tenants.affiliate_code`) - the same code the card branding badge
       renders as ?ref= - minted for every workspace by migration 058. */
    if(d.affiliate_code&&d.share_url){
      h+='<div id="lref-share" style="margin-bottom:10px">'
        +'<div style="font-size:13px">Your referral code: <code id="lref-code">'+X(d.affiliate_code)+'</code></div>'
        +'<div style="display:flex;gap:6px;margin-top:4px;max-width:620px">'
        +'<input id="lref-link" aria-label="Your referral link" readonly value="'+X(d.share_url)+'" style="flex:1;padding:6px 8px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;color:#334155">'
        +'<button class="btn btn-sm" id="lref-copy" type="button">Copy</button>'
        +'<a class="btn btn-sm btn-o" id="lref-open" style="text-decoration:none" href="'+X(d.share_url)+'" target="_blank" rel="noopener">Open</a>'
        +'</div>'
        +'<p style="color:#64748b;font-size:12px;margin-top:4px">Share this link - anyone who signs up through it is counted as your referral below.</p></div>';
    } else {
      h+='<p id="lref-nocode" style="color:#b45309;font-size:12px">This workspace has no referral code yet.</p>';
    }
    if(!total){
      h+='<p style="color:#64748b;padding:10px" id="lref-empty">No referral signups yet. A signup through a referral link appears here.</p>';
    } else {
      h+='<div id="lref-codes"><table><tr><th>Code</th><th>Signups</th><th>Last signup</th><th>Owner</th></tr>';
      codes.forEach(function(c){
        var owner=c.affiliate?(X(c.affiliate.name||"-")+' <span style="color:#64748b">(affiliate '+X(c.affiliate.affiliate_id||"")+')</span>')
                             :(c.referrer_tenant?X(c.referrer_tenant.name||"-"):'<span style="color:#b45309">unresolved</span>');
        h+='<tr><td><code>'+X(c.referrer_code||"-")+'</code></td><td><strong>'+X(String(c.signups))+'</strong></td><td>'+X(c.last_signup_at||"-")+'</td><td>'+owner+'</td></tr>';
      });
      h+='</table></div>';
      if(recent.length){
        h+='<div id="lref-recent" style="margin-top:12px"><table><tr><th>Referred signup</th><th>Code</th><th>When</th></tr>';
        recent.forEach(function(r){
          h+='<tr><td>'+X(r.referred_email||"-")+(r.referred_tenant_name?' <span style="color:#64748b">('+X(r.referred_tenant_name)+')</span>':'')+'</td><td><code>'+X(r.referrer_code||"-")+'</code></td><td>'+(r.created_at?TSFMT(r.created_at,1):"-")+'</td></tr>';
        });
        h+='</table></div>';
      }
    }
    box.innerHTML=h;
    var cp=document.getElementById("lref-copy");
    if(cp){cp.onclick=function(){
      var i=document.getElementById("lref-link"); if(!i) return;
      i.select(); try{i.setSelectionRange(0,9999)}catch(e){}
      try{navigator.clipboard.writeText(i.value)}catch(e){}
      cp.textContent="Copied";
    };}
  }).catch(function(){
    box.innerHTML='<h3>Referral Signups</h3><p style="color:#b91c1c;padding:10px">Could not load referral signups.</p>';
  });
}

/* === AFFILIATE PAYOUTS (DOM-based) ===
   kanban t_bf3ee1c2: this screen is the operator's LEDGER plus the two things an operator actually
   does — "Run payouts now" (one Stripe Connect transfer per eligible affiliate, idempotent per
   period) and "Reverse" (a recorded reversal, never an edit of history). The payout ACCOUNT and the
   minimum live in Settings, where the operator connects the rail; a manual row still exists for
   anyone paid outside Stripe, and it is labelled as manual so nobody confuses the two. */
function LPA(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/affiliate-payouts").then(function(d){
    var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Affiliate Payouts</h3>'
      +'<p style="color:#64748b;font-size:13px;margin-bottom:10px">Commissions paid to affiliates. A Stripe Connect payout carries its transfer id; a manual row is money you paid outside Stripe.</p>'
      +'<div id="lpa-actions" style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin-bottom:12px">'
      +'<button class="btn btn-p" id="lpa-run">Run payouts now</button>'
      +'<button class="btn btn-o" id="lpa-settings">Payout account &amp; minimum</button>'
      +'<span id="lpa-msg" style="font-size:12px;color:#64748b"></span></div>'
      +'<div id="lpa-list"></div></div>';
    var runBtn=document.getElementById("lpa-run");
    if(runBtn) runBtn.onclick=function(){
      runBtn.disabled=true;
      var m=document.getElementById("lpa-msg");
      if(m) m.textContent="Paying…";
      api("/api/v1/affiliate-payouts/run",{method:"POST"}).then(function(r){
        var outs=(r&&r.outcomes)||[];
        var paid=outs.filter(function(o){return o.status==="paid";});
        var failed=outs.filter(function(o){return o.status==="failed";});
        var skipped=outs.filter(function(o){return o.status==="skipped";});
        var line=paid.length+" paid";
        if(failed.length) line+=", "+failed.length+" failed";
        if(skipped.length) line+=", "+skipped.length+" skipped";
        if(!outs.length) line="Nothing to pay for "+(r&&r.period||"this period")+".";
        if(m) m.innerHTML='<span style="color:'+(failed.length?"#b91c1c":"#047857")+'">'+X(line)+'</span>'
          +(failed.length?' &mdash; '+X(failed.map(function(o){return o.name+": "+o.message;}).join("; ")):'')
          +(skipped.length?' <span style="opacity:.75">&mdash; '+X(skipped.map(function(o){return o.name+": "+o.message;}).join("; "))+'</span>':'');
        runBtn.disabled=false;
        S("payouts");
      }).catch(function(e){
        runBtn.disabled=false;
        if(m) m.innerHTML='<span style="color:#b91c1c">'+X((e&&e.message)||"The payout run was refused.")+'</span>';
      });
    };
    var setBtn=document.getElementById("lpa-settings");
    if(setBtn) setBtn.onclick=function(){ S("settings"); };

    var list=document.getElementById("lpa-list");
    if(!a.length){ if(list) list.innerHTML='<div class="card"><p style="color:#64748b;font-size:13px;margin:0">No payouts yet. Press <strong>Run payouts now</strong> once an affiliate has an active payout account and a balance above your minimum; commission rows appear here with their transfer id.</p></div>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Affiliate</th><th>Amount</th><th>Period</th><th>Rail</th><th>Status</th><th>Transfer</th><th></th></tr>';
    a.forEach(function(p){
      var tr=El("tr");
      var rail=p.provider==="stripe_connect"?"Stripe Connect":"manual";
      var more=p.last_error?'<div style="font-size:11px;color:#b91c1c">'+X(p.last_error)+'</div>':'';
      tr.innerHTML='<td>'+X(p.affiliate_name||p.affiliate_id||"-")+'</td><td>$'+(p.amount||"0")+'</td><td>'+X(p.period||"-")+'</td>'
        +'<td style="font-size:12px">'+X(rail)+'</td>'
        +'<td><span class="badge '+(p.status==="paid"?"bg":(p.status==="failed"||p.status==="reversed")?"bb":"")+'">'+X(p.status||"pending")+'</span></td>'
        +'<td style="font-size:11px;color:#475569">'+(p.transfer_id?X(p.transfer_id):"-")+(p.reversal_ref?'<div style="color:#b45309">reversal '+X(p.reversal_ref)+'</div>':'')+more+'</td><td></td>';
      var td=tr.querySelectorAll("td")[6];
      if(p.provider!=="stripe_connect" && p.status!=="paid" && p.status!=="reversed"){
        td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MPP(p.id)}},"Mark Paid"));
      }
      if(p.provider==="stripe_connect" && p.status==="paid"){
        td.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){MPR(p.id)}},"Reverse"));
      }
      tbl.appendChild(tr);
    });
    if(list) list.appendChild(tbl);
  });
}
/* Reversing is a money movement, so it is confirmed. The row is never edited: it keeps its amount
   and transfer id and records the reversal reference next to them. */
function MPR(id){
  if(!confirm("Reverse this transfer at Stripe? The money comes back to the payout account and the affiliate is owed it again.")) return;
  api("/api/v1/affiliate-payouts/"+id+"/reverse",{method:"POST"}).then(function(){S("payouts")})
    .catch(function(e){ alert((e&&e.message)||"That reversal was refused."); });
}
function MPP(id){if(confirm("Mark payout as paid?")) api("/api/v1/affiliate-payouts/"+id+"/pay",{method:"POST"}).then(function(){S("payouts")});}

/* === ALL CARDS (admin view across all tenants) === */
function LAC(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/admin/kinetic-cards").then(function(d){
    var cards=(d&&d.cards)?d.cards:[];
    var h='<h4>All Kinetic Cards ('+cards.length+')</h4>';
    if(!cards.length){ h+='<p>No cards found across tenants.</p>'; $("ct").innerHTML='<div class="cc">'+h+'</div>'; return; }
    h+='<table style="width:100%;border-collapse:collapse"><thead><tr style="text-align:left;border-bottom:1px solid #e5e7eb">';
    h+='<th style="padding:8px 12px">Tenant</th><th style="padding:8px 12px">Title</th><th style="padding:8px 12px">Slug</th><th style="padding:8px 12px">Type</th><th style="padding:8px 12px">Active</th></tr></thead><tbody>';
    cards.forEach(function(c){
      var typeLabel=CARD_TYPE_LABEL[c.template_type]||c.template_type||"-";
      h+='<tr class="lac-row" data-s="'+X(((c.tenant_name||"")+" "+(c.title||"")+" "+(c.slug||"")+" "+(c.template_type||"")).toLowerCase())+'" style="border-bottom:1px solid #f3f4f6">';
      h+='<td style="padding:8px 12px;font-size:13px">'+X(c.tenant_name)+'</td>';
      h+='<td style="padding:8px 12px"><strong>'+X(c.title)+'</strong></td>';
      h+='<td style="padding:8px 12px;font-size:13px;color:#6b7280">'+X(c.slug)+'</td>';
      h+='<td style="padding:8px 12px;font-size:13px">'+typeLabel+'</td>';
      h+='<td style="padding:8px 12px">'+(c.is_active?'<span style="color:#10b981">●</span>':'<span style="color:#ef4444">○</span>')+'</td>';
      h+='</tr>';
    });
    h+='</tbody></table>';
    $("ct").innerHTML='<div class="cc">'+h+'</div>';
    var lsearch=El("input",{style:"width:100%;max-width:360px;margin:0 0 12px;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search cards by tenant, title or slug..."});
    lsearch.oninput=function(){
      var q=lsearch.value.toLowerCase();
      document.querySelectorAll(".lac-row").forEach(function(r){r.style.display=(r.getAttribute("data-s")||"").indexOf(q)>-1?"":"none";});
    };
    var lacHead=$("ct").querySelector("h4");
    if(lacHead) lacHead.parentNode.insertBefore(lsearch,lacHead.nextSibling);
  }).catch(function(e){ $("ct").innerHTML='<div class="cc"><h4>All Kinetic Cards</h4><p style="color:#ef4444">Failed to load: '+X(e.message||e)+'</p></div>'; });
}

/* === SEO SETTINGS (admin; platform-wide site_settings `seo_*` keys) === */
/* Grafted from the sibling generation `www-app/dashboard.js`, a file this box serves nowhere
   (0 references in any served root) — it is the shipped spec of this panel, and the live shell's
   own help text for this tab promises exactly these fields, so the panel was lost in a copy rather
   than dropped on purpose. kanban t_bf60a84c. */
