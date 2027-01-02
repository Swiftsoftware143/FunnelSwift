function QRC(c){
  O("QR code: "+(c.title||c.slug||"card"),function(){
    var box=El("div",{style:"text-align:center;padding:12px;border:1px solid #e2e8f0;border-radius:10px;min-height:120px"});
    box.innerHTML='<p style="font-size:12px;color:#64748b;margin:0">Preparing the code\u2026</p>';
    $("mb").appendChild(box);
    api("/api/v1/kinetic/qr",{method:"POST",body:JSON.stringify({card_id:c.id,title:c.title||c.slug})})
    .then(function(row){
      if(!row||!row.id) throw new Error("The server did not return a QR code.");
      var png="/api/v1/kinetic/qr/"+encodeURIComponent(row.id)+"/png";
      var svg="/api/v1/kinetic/qr/"+encodeURIComponent(row.id)+"/svg";
      box.innerHTML='<img alt="QR code for '+(c.slug||"this card")+'" src="'+png+'" style="width:240px;height:240px;display:block;margin:0 auto">'
        +'<p style="font-size:11px;color:#64748b;margin:6px 0 0">Scan to open <b>'+X(c.title||c.slug||"")+'</b>. Right-click the image to save it, or use the buttons below.</p>';
      var f=$("mf");
      f.appendChild(El("a",{"class":"btn","href":png,"download":(c.slug||"card")+"-qr.png",style:"text-decoration:none"},"Download PNG"));
      f.appendChild(El("a",{"class":"btn","href":svg,"download":(c.slug||"card")+"-qr.svg",style:"text-decoration:none"},"Download SVG"));
      f.appendChild(El("button",{"class":"btn",onclick:function(){
        var link=location.origin+png;
        if(navigator.clipboard&&navigator.clipboard.writeText){
          navigator.clipboard.writeText(link).then(function(){$("mm").className="msg ok";$("mm").textContent="Image link copied \u2014 paste it into a QR Code block or any image field.";},function(){$("mm").textContent=link;});
        } else { $("mm").textContent=link; }
      }},"Copy image link"));
      f.appendChild(El("button",{"class":"btn","onclick":C},"Close"));
    }).catch(function(e){
      box.innerHTML='<p style="font-size:13px;color:#dc2626;margin:0">'+X((e&&e.message)||"Could not make a QR code for this card.")+'</p>'
        +'<p style="font-size:11px;color:#64748b;margin:8px 0 0">A workspace on the free plan holds one QR code; the paid plans hold more.</p>';
      $("mf").appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    });
  });
}
var KCB={cards:[],templates:[],themes:[],tab:"my"}; // Kinetic Card Binder state
// The card editor's working copy of the card's `layout_blocks` (kanban t_114b706b). Module level on
// purpose: the modal builder FILLS it and SC2 — the card modal's save function — SENDS it, and a
// `var` inside the builder would be invisible to the save.
var mcBlocks=[];

/* === PLAN GATING — premium themes / templates =====================
   The server sends EVERY theme and template with "tier" ("free"/"premium")
   and "locked" (true when the caller's plan lacks the premium_themes feature).
   Locked tiles keep their preview but carry a 🔒 badge in the tile's
   upper-right corner and never apply — clicking them opens the upgrade prompt
   (the same modal/CTA used for other plan limits). A 402 from the API also
   raises this prompt, so the UI stays correct even if "locked" is stale. */
function KCUP(msg){
  if(!msg) msg="This is a premium item. Upgrade to unlock it.";
  O("Upgrade Required",function(){
    $("mb").innerHTML='<div style="text-align:center;padding:20px"><p style="font-size:15px;color:#1e1b4b;margin-bottom:16px">'+X(msg)+'</p><button class="btn" onclick="C();S(\'upgrade\')" style="padding:12px 24px;font-size:14px">View Plans &amp; Upgrade</button></div>';
  });
}
function KCPremium(it){return !!(it&&it.locked);}
/* Plan flag lookup: does the signed-in tenant's active plan grant `has_card_gating`?
   Comes from /api/v1/auth/me -> current_plan.features.card_gating (the jsonb key
   features.rs maps has_card_gating to). Unknown/absent => false, so a caller whose
   plan is missing the flag sees the locked treatment. */
function KCGating(){
  var f=U&&U.current_plan&&U.current_plan.features;
  if(!f) return false;
  var v=f.card_gating;
  return v===true||v==="true"||v===1||v==="1";
}
/* Plan flag for custom code (header/footer/body embeds): does the active plan grant `custom_code`?
   Same shape as KCGating — reads current_plan.features.custom_code (the jsonb key features.rs maps
   the flag to). Unknown/absent => false. kanban t_7c3a96d3. */
function KCCode(){
  var f=U&&U.current_plan&&U.current_plan.features;
  if(!f) return false;
  var v=f.custom_code;
  return v===true||v==="true"||v===1||v==="1";
}
/* Is this workspace serving cards on a VERIFIED custom domain? The custom code renders ONLY there
   (never on the *.kntcrd.com subdomain or the shared redirect host), so the editor explains why. */
function KCCustomDomain(){
  return !!(KCB&&KCB.custom_domain&&KCB.custom_domain_status==="verified");
}

/* Plan gate for the Kinetic Cards surface, the same shape as the Analytics gate above.
   `max_cards` is the plan's own column: 0 means the plan does not grant card pages AT ALL
   (Capture Free and Capture Starter both ship 0), a NEGATIVE value is this app's "unlimited"
   sentinel and a NULL/missing value is "not stated", so neither of those may be read as "none".
   Without this, a workspace on such a plan is shown Create Card, the card subdomain, the custom
   domain and the page-metadata form — controls whose only possible answer is the middleware's 402.
   A backend refusal with no honest UI in front of it is the defect; this is the screen. */
function HKCARDS(){
  var p=U&&U.current_plan;
  if(!p) return true;                        // unknown plan: let the API be the judge
  var n=(p.max_cards===undefined||p.max_cards===null)?null:Number(p.max_cards);
  if(n===null||isNaN(n)) return true;        // not stated on this plan: do not invent a refusal
  return n!==0;                              // -1 is unlimited, so "not zero" is the correct test
}
function LKC(){
  if(!HKCARDS()){
    $("ct").innerHTML='<div class="cc"><h3>Kinetic Cards</h3>'
      +'<p style="color:#64748b;font-size:13px;padding:4px 0">Card pages — including the card '
      +'subdomain, a custom domain and the page metadata — are part of the paid plans. This '
      +'workspace is on <strong>'+X((U&&U.current_plan&&U.current_plan.name)||"the free plan")
      +'</strong>.</p>'
      +'<button class="btn btn-p" onclick="S(\'upgrade\')" style="margin-top:8px">See the plans</button></div>';
    return;
  }
  LC();
}
function LC(){
  // Load everything in parallel
  Promise.all([
    api("/api/v1/kinetic/cards"),
    api("/api/v1/kinetic/templates"),
    api("/api/v1/kinetic/themes"),
    api("/api/v1/settings"),
    /* Card activity: the SAME rollup the public card tracker writes (POST /card/:id/track). Its own
       catch keeps a metrics hiccup from blanking the card list; the strip below renders whatever it
       answers, so the number is read from the database and never asserted. */
    api("/api/v1/kinetic/metrics").catch(function(){return {};})
  ]).then(function(r){
    KCB.cards=(r[0]&&r[0].cards)?r[0].cards:(Array.isArray(r[0])?r[0]:[]);
    KCB.templates=(r[1]&&r[1].templates)?r[1].templates:(Array.isArray(r[1])?r[1]:[]);
    KCB.themes=Array.isArray(r[2])?r[2]:[];
    KCB.metrics=(r[4]&&typeof r[4]==="object")?r[4]:{};
    var s={}; r[3].forEach(function(x){s[x.key]=x.value;});
    KCB.subdomain=s.subdomain||""; KCB.custom_domain=s.custom_domain||""; KCB.custom_domain_status=s.custom_domain_status||"";
    LCR();
  }).catch(function(e){
    if(e&&e.message==="upgrade_required") return;
    showMsg((e&&e.message)||"Failed to load cards","me");
  });
}

function LCR(){
  var t=KCB.tab; // "my" or "tpl"
  /* Card activity for THIS workspace (GET /api/v1/kinetic/metrics): views and clicks summed from
     kinetic_card_daily_stats, leads captured by a card. The route had no caller anywhere in the
     console, so the activity the public tracker recorded was invisible to the operator. The strip
     renders only what the API answered. */
  var M=KCB.metrics||{};
  var mh='';
  if(typeof M.views==="number"||typeof M.clicks==="number"||typeof M.leads==="number"){
    mh='<div id="lc-metrics" style="display:flex;gap:22px;flex-wrap:wrap;align-items:center;margin-bottom:14px;padding:10px 14px;border:1px solid #e2e8f0;border-radius:8px;background:#f8fafc">'
      +'<span style="font-size:12px;font-weight:600;color:#64748b">Card activity</span>'
      +'<span style="font-size:13px;color:#334155"><strong>'+X(String(M.views||0))+'</strong> views</span>'
      +'<span style="font-size:13px;color:#334155"><strong>'+X(String(M.clicks||0))+'</strong> clicks</span>'
      +'<span style="font-size:13px;color:#334155"><strong>'+X(String(M.leads||0))+'</strong> leads captured</span>'
      +'</div>';
  }
  var h='<div class="cc">'+mh+'<div id="lc-tabs" style="display:flex;gap:0;margin-bottom:16px;border-bottom:2px solid #e2e8f0">';
  h+='<a id="lc-tab-my" class="lc-tab '+(t==="my"?"lc-tab-a":"")+'" href="#">My Cards ('+KCB.cards.length+')</a>';
  h+='<a id="lc-tab-tpl" class="lc-tab '+(t==="tpl"?"lc-tab-a":"")+'" href="#">Template Library ('+KCB.templates.length+')</a>';
  h+='</div><div id="lc-body"></div></div>';
  $("ct").innerHTML=h;

  // Bind tab clicks
  $("lc-tab-my").onclick=function(e){e.preventDefault();KCB.tab="my";LCR();};
  $("lc-tab-tpl").onclick=function(e){e.preventDefault();KCB.tab="tpl";LCR();};

  if(t==="tpl") LCT(); else LCM();
}

/* === My Cards === */
/* ── Per-card analytics, campaign labels and the tracking link (2026-10-26) ──────────────────
   Three routes had NO caller in any console: GET /api/v1/card-analytics/:card_id,
   PUT /api/v1/card-analytics/:card_id/utm and GET /api/v1/card-analytics/:card_id/tracking-url.
   The Analytics tab reads the TENANT-WIDE /api/v1/analytics/overview, so a customer could see a
   workspace total and never one card's numbers, could not label a campaign, and had no way to get
   the link that carries the label. This panel is the caller for all three.
   Every figure is the API's own; saving re-reads the tracking URL from the server, so what the
   screen shows is what the database holds. A refusal (the analytics feature is a paid-plan
   entitlement) is shown in the server's own words rather than hidden behind an empty panel. */
function CARDAN(c){
  var id=encodeURIComponent(c.id);
  var mb=$("mb"); mb.innerHTML=""; $("mf").innerHTML="";
  $("mm").className="msg"; $("mm").textContent="";
  $("mt").textContent="Analytics \u2014 "+(c.title||c.slug||"card");
  $("mod").classList.add("sh");
  mb.innerHTML='<p style="color:#64748b;font-size:13px">Loading this card\u2019s numbers\u2026</p>';

  function say(t,bad){ $("mm").className=bad?"msg me":"msg ms"; $("mm").textContent=t; }

  function paint(a,tr){
    function stat(l,v){return '<div style="text-align:center;min-width:74px"><div style="font-size:20px;font-weight:700;color:#0f172a">'+X(String(v))+'</div><div style="font-size:11px;color:#64748b">'+X(l)+'</div></div>';}
    var h='<div style="display:flex;gap:14px;justify-content:space-between;flex-wrap:wrap;padding:12px;border:1px solid #e2e8f0;border-radius:8px;background:#f8fafc;margin-bottom:14px">'
      +stat("Views",a.total_views||0)+stat("Clicks",a.total_clicks||0)+stat("Shares",a.total_shares||0)+stat("Exits",a.total_leaves||0)
      +stat("Unique visitors",a.unique_visitors||0)+stat("Today",a.today_views||0)+stat("This week",a.this_week_views||0)+'</div>';

    var d=a.daily_stats||[];
    h+='<h4 style="font-size:13px;margin:0 0 6px">Recent days</h4>';
    if(!d.length){h+='<p style="font-size:12px;color:#94a3b8;margin:0 0 12px">Nothing recorded yet \u2014 this fills in as the card is viewed.</p>';}
    else{
      h+='<table style="width:100%;font-size:12px;border-collapse:collapse;margin-bottom:12px"><tr style="color:#64748b;text-align:left"><th style="padding:3px 6px;font-weight:600">Day</th><th style="font-weight:600">Views</th><th style="font-weight:600">Clicks</th></tr>';
      d.slice(0,14).forEach(function(r){h+='<tr style="border-top:1px solid #f1f5f9"><td style="padding:3px 6px">'+X(String(r.date||""))+'</td><td>'+X(String(r.views||0))+'</td><td>'+X(String(r.clicks||0))+'</td></tr>';});
      h+='</table>';
    }

    var L=a.top_locations||[];
    h+='<h4 style="font-size:13px;margin:8px 0 6px">Where the views come from</h4>';
    if(!L.length){h+='<p style="font-size:12px;color:#94a3b8;margin:0 0 12px">No geography recorded yet.</p>';}
    else{h+='<div style="font-size:12px;color:#334155;margin-bottom:12px">'+L.slice(0,8).map(function(r){return X([r.city,r.region,r.country].filter(Boolean).join(", ")||"\u2014")+' \u2014 '+X(String(r.count||0));}).join("<br>")+'</div>';}

    var EV={view:"Viewed the card",click:"Clicked a link",button_click:"Clicked a button",link_click:"Clicked a link",share:"Shared the card",qr_scan:"Scanned the QR code",nfc_tap:"Tapped the NFC tag",form_submit:"Sent the form",leave:"Left without clicking"};
    var E=a.events_by_type||[];
    if(E.length){h+='<h4 style="font-size:13px;margin:8px 0 6px">What visitors did</h4><div style="font-size:12px;color:#334155;margin-bottom:12px">'+E.map(function(r){return X(EV[r.event_type]||String(r.event_type||"\u2014"))+' \u2014 '+X(String(r.count||0));}).join("<br>")+'</div>';}

    var US=a.utm_sources||[];
    h+='<h4 style="font-size:13px;margin:8px 0 6px">Campaign labels that brought visits</h4>';
    if(!US.length){h+='<p style="font-size:12px;color:#94a3b8;margin:0 0 12px">No labelled visits yet. Fill the labels in below and share the tracking link.</p>';}
    else{h+='<div style="font-size:12px;color:#334155;margin-bottom:12px">'+US.map(function(r){return X([r.utm_source,r.utm_medium,r.utm_campaign].filter(Boolean).join(" / ")||"\u2014")+' \u2014 '+X(String(r.count||0));}).join("<br>")+'</div>';}

    h+='<hr style="border:none;border-top:1px solid #e2e8f0;margin:16px 0">'
      +'<h4 style="font-size:13px;margin:0 0 4px">Campaign labels</h4>'
      +'<p style="font-size:12px;color:#64748b;margin:0 0 6px">Saved on this card. Every visit through the tracking link below is filed under these labels, which is what fills the list above.</p>';
    [["utm_source","Source","e.g. newsletter"],["utm_medium","Medium","e.g. email"],["utm_campaign","Campaign","e.g. spring-launch"],["utm_content","Content","optional"],["utm_term","Term","optional"]].forEach(function(x){
      h+='<label style="display:block;font-size:11px;color:#64748b;margin:6px 0 2px">'+X(x[1])+'</label>'
        +'<input id="utm-'+x[0]+'" type="text" placeholder="'+X(x[2])+'" value="'+X((tr&&tr[x[0]])||"")+'" style="width:100%;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px">';
    });
    h+='<button class="btn" id="utm-save" style="margin-top:10px">Save campaign labels</button>'
      +'<div style="margin-top:14px"><label style="display:block;font-size:11px;color:#64748b;margin-bottom:2px">Tracking link for this card</label>'
      +'<div style="display:flex;gap:6px"><input id="utm-url" type="text" readonly value="'+X((tr&&(tr.tracking_url||tr.url))||"")+'" style="flex:1;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;background:#f8fafc">'
      +'<button class="btn btn-o" id="utm-copy">Copy</button></div>'
      +'<p style="font-size:11px;color:#94a3b8;margin:6px 0 0">Share this link. The labels ride in its query string, so each visit is counted under them.</p></div>';
    mb.innerHTML=h;

    $("utm-save").onclick=function(){
      var body={};
      ["utm_source","utm_medium","utm_campaign","utm_content","utm_term"].forEach(function(k){
        var el=$("utm-"+k); var v=el?String(el.value||"").trim():""; body[k]=v?v:null;
      });
      $("utm-save").disabled=true; say("Saving\u2026",false);
      api("/api/v1/card-analytics/"+id+"/utm",{method:"PUT",body:JSON.stringify(body)})
        .then(function(){
          return api("/api/v1/card-analytics/"+id+"/tracking-url").then(function(t2){
            var el=$("utm-url"); if(el){var nu=(t2&&(t2.tracking_url||t2.url))||""; if(nu) el.value=nu;}
            say("Campaign labels saved \u2014 the tracking link above now carries them.",false);
          });
        })
        .catch(function(e){say((e&&e.message)||"The server did not accept those labels.",true);})
        .then(function(){ $("utm-save").disabled=false; });
    };
    $("utm-copy").onclick=function(){
      var el=$("utm-url"); if(!el||!el.value) return;
      el.select();
      var done=function(){say("Tracking link copied.",false);};
      if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(el.value).then(done,function(){try{document.execCommand("copy");done();}catch(e){}});}
      else{try{document.execCommand("copy");done();}catch(e){say("Select the link above and copy it.",true);}}
    };
  }

  Promise.all([
    api("/api/v1/card-analytics/"+id),
    api("/api/v1/card-analytics/"+id+"/tracking-url").catch(function(){return null;})
  ]).then(function(r){ paint(r[0]||{},r[1]||null); })
    .catch(function(e){
      var m=(e&&e.message)||"Could not load this card\u2019s analytics";
      mb.innerHTML='<p style="font-size:13px;color:#991b1b">'+X(m)+'</p>'
        +'<p style="font-size:12px;color:#64748b">Analytics is part of the paid plans. The screen shows the server\u2019s own answer, so nothing here is guessed.</p>';
    });
}

function LCM(){
  var b=$("lc-body"); b.innerHTML="";
  var cards=KCB.cards;

  // Create button
  var bar=El("div",{style:"display:flex;gap:8px;margin-bottom:16px"});
  bar.appendChild(El("button",{"class":"btn",onclick:function(){MFC_TYPE()}},"+ New card"));
  bar.appendChild(El("button",{"class":"btn btn-o",onclick:function(){KCB.tab="tpl";LCR();}},"Browse Templates"));
  b.appendChild(bar);

  if(!cards.length){b.appendChild(El("p",{style:"color:#64748b;text-align:center;padding:20px"},"No cards yet. Create one or pick a template."));}
  else{
    var grd=El("div",{"class":"grd"});
    cards.forEach(function(c){
      var it=El("div",{"class":"it"});
      // Type badge — label + colour come from the ONE card-type list (CARD_TYPES / t_747b4dd6);
      // a stored value outside it renders as its raw id in the neutral colour.
      var tc=c.template_type||c.card_type||"default";
      var tcLabel=CARD_TYPE_LABEL, tcColor=CARD_TYPE_COLOR;

      it.innerHTML='<div style="display:flex;justify-content:space-between;align-items:flex-start;margin-bottom:8px"><h4>'+X(c.title||"Untitled")+'</h4><span style="font-size:10px;padding:2px 6px;border-radius:4px;background:'+(tcColor[tc]||"#64748b")+'15;color:'+(tcColor[tc]||"#64748b")+';font-weight:600">'+(tcLabel[tc]||tc)+'</span></div>';
      it.innerHTML+='<p style="font-size:11px;color:#94a3b8">/'+(c.slug||"")+'</p>';
      if(c.bio) it.innerHTML+='<p style="font-size:12px;color:#64748b;margin-top:6px;line-height:1.4">'+X(c.bio.slice(0,80))+(c.bio.length>80?"...":"")+'</p>';
      it.innerHTML+='<p style="font-size:11px;color:#94a3b8;margin-top:4px">Views: '+(c.view_count||0)+'</p>';

      var act=El("div",{"class":"act"});
      act.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFC(c)}},"Edit"));
      var kurl=(KCB&&KCB.subdomain)?("https://kntcrd.com/"+KCB.subdomain+"/"):"https://kntcrd.com/";
      act.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){window.open(kurl+(c.slug||"")+"?preview=1","_blank")}},"Preview"));
      act.appendChild(El("a",{"class":"btn btn-sm btn-o",style:"text-decoration:none",href:kurl+(c.slug||""),target:"_blank"},"View"));
      act.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){QRC(c)}},"QR"));
      act.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){CARDAN(c)}},"Analytics"));
      act.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){DC(c.id)}},"Del"));
      it.appendChild(act);
      grd.appendChild(it);
    });
    b.appendChild(grd);
  }

  // Domain Settings
  b.appendChild(El("hr",{style:"margin:24px 0;border-color:#e2e8f0"}));
  b.appendChild(El("h4",{style:"font-size:14px;color:#1e1b4b;margin-bottom:6px"},"Your Username & Link"));
  var mySub=(KADDR&&KADDR.subdomain)||(KCB&&KCB.subdomain)||"";
  b.appendChild(El("p",{style:"color:#64748b;font-size:12px;margin-bottom:12px"}, mySub
    ? "Your link is <b>https://kntcrd.com/"+X(mySub)+"</b> \u2014 it opens your home card, and every card nests under it at <b>https://kntcrd.com/"+X(mySub)+"/your-slug</b>. Old links redirect here."
    : "Choose your username before publishing \u2014 your link is kntcrd.com/<username> and every card nests under it. Your card is saved as a draft until then."));
  var addrBtn=El("button",{"class":"btn btn-sm",style:"margin-bottom:12px",onclick:function(){ if(typeof ADDR_open==="function") ADDR_open(); }},"Choose your username & link");
  b.appendChild(addrBtn);
  var df=El("div",{id:"lc-df"});
  df.innerHTML='<div class="fld"><label>Your username</label><div style="display:flex;gap:6px;align-items:center"><span style="color:#94a3b8;font-size:13px">kntcrd.com/</span><input id="lc-sub" value="'+X(KCB.subdomain||"")+'" placeholder="yourname" style="flex:1;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px" oninput="if(this.value){this.value=this.value.toLowerCase().replace(/[^a-z0-9-]/g,\'-\')}"></div><p style="font-size:11px;color:#94a3b8;margin-top:4px">3-63 characters — lowercase letters, numbers, hyphens. Your cards then serve from <b id="lc-sub-preview">'+((KCB.subdomain)?("kntcrd.com/"+X(KCB.subdomain)+"/your-slug"):"kntcrd.com/yourname/your-slug")+'</b></p></div>';
  // t_7caf7873: this footer control is appended BELOW every markup write on the same parent.
  // A parent markup write re-parses its subtree, recreating children that were appended before
  // it WITHOUT their property-assigned handlers — the control then renders dead on the served
  // page: a click issues no request and shows no message. Keep appends after the last write.
  df.innerHTML+='<div class="fld"><label>Custom Domain (optional)</label><input id="lc-cd" value="'+X(KCB.custom_domain)+'" placeholder="cards.mybrand.com" style="width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px"><p style="font-size:11px;color:#94a3b8;margin-top:4px">Point it here (an A record to 209.222.97.179), then press Verify in your address step</p></div>';
  df.appendChild(El("button",{"class":"btn",onclick:function(){LCSV()}},"Save Username"));
  df.appendChild(El("button",{"class":"btn",onclick:function(){LCSD()}},"Save Custom Domain"));
  // Prefill the custom domain from its dedicated endpoint (was read from a settings blob only).
  api("/api/v1/kinetic/custom-domain").then(function(d){
    if(d&&d.custom_domain&&$("lc-cd")) $("lc-cd").value=d.custom_domain;
  }).catch(function(){});

  // ── Card site metadata — GET/PUT /api/v1/kinetic/site-meta (kanban t_4cc3f695) ──
  var smBox=El("div",{style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px"});
  smBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Card site metadata"));
  smBox.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:0 0 6px"},"Open Graph / favicon / analytics for your public card pages."));
  var SM_KEYS=[["og_title","og:title"],["og_description","og:description"],["og_image","og:image URL"],["favicon_url","Favicon URL"],["twitter_handle","Twitter handle"],["google_analytics_id","Google Analytics id"],["facebook_pixel_id","Facebook pixel id"],["theme_color","Theme color"]];
  SM_KEYS.forEach(function(f){
    var fld=El("div",{"class":"fld"});
    fld.appendChild(El("label",null,f[1]));
    fld.appendChild(El("input",{id:"mc-sm-"+f[0],placeholder:f[1],style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"}));
    smBox.appendChild(fld);
  });
  var smMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var smSave=El("button",{"class":"btn",type:"button",style:"font-size:11px;padding:5px 12px"},"Save site metadata");
  smSave.onclick=function(){
    var payload={};
    SM_KEYS.forEach(function(f){var el=$("mc-sm-"+f[0]);if(el&&el.value.trim())payload[f[0]]=el.value.trim();});
    smMsg.style.color="#64748b";smMsg.textContent="Saving...";
    api("/api/v1/kinetic/site-meta",{method:"PUT",body:JSON.stringify(payload)})
      .then(function(){smMsg.style.color="#16a34a";smMsg.textContent="Saved \u2713";})
      .catch(function(e){smMsg.style.color="#dc2626";smMsg.textContent=(e&&e.message)||"Could not save";});
  };
  smBox.appendChild(El("div",{style:"margin-top:2px"},[smSave,smMsg]));
  df.appendChild(smBox);
  api("/api/v1/kinetic/site-meta").then(function(m){
    if(!m||typeof m!=="object")return;
    SM_KEYS.forEach(function(f){var el=$("mc-sm-"+f[0]);if(el&&m[f[0]]!=null)el.value=String(m[f[0]]);});
  }).catch(function(){});
  var dm=El("div",{id:"lc-dm","class":"msg"});
  b.appendChild(df);
  b.appendChild(dm);
}

/* === Template Library === */
function LCT(){
  var b=$("lc-body"); b.innerHTML="";
  var tpls=KCB.templates;

  // Filter bar — the chip vocabulary is the ONE card-type list (t_747b4dd6); a chip is only shown
  // when the catalogue actually carries that type (unchanged behaviour).
  var filter=El("div",{style:"display:flex;gap:8px;margin-bottom:16px;flex-wrap:wrap;align-items:center"});
  var allTypes=["all"].concat(CARD_TYPES.map(function(o){return o.v;}));
  var typeLabels={all:"All"};
  CARD_TYPES.forEach(function(o){typeLabels[o.v]=o.p;});
  var vt=KCB.tplFilter||"all";

  allTypes.forEach(function(ty){
    if(ty!=="all"&&!tpls.some(function(t){return t.type===ty})) return;
    var btn=El("button",{"class":"btn "+(vt===ty?"":"btn-o"),style:"padding:4px 10px;font-size:11px",onclick:function(){KCB.tplFilter=ty;LCT();}},typeLabels[ty]);
    filter.appendChild(btn);
  });
  b.appendChild(filter);

  var filtered=vt==="all"?tpls:tpls.filter(function(t){return t.type===vt;});

  // Search
  var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px;margin-bottom:12px",placeholder:"Search templates..."});
  search.oninput=function(){
    var q=search.value.toLowerCase();
    document.querySelectorAll(".lc-tpl-card").forEach(function(el){
      var n=(el.getAttribute("data-name")||"").toLowerCase();
      var d=(el.getAttribute("data-desc")||"").toLowerCase();
      el.style.display=(n.indexOf(q)>=0||d.indexOf(q)>=0)?"":"none";
    });
  };
  b.appendChild(search);

  if(!filtered.length){b.appendChild(El("p",{style:"color:#64748b;text-align:center;padding:20px"},"No matching templates."));return;}

  var grd=El("div",{"class":"grd"});
  filtered.forEach(function(t){
    var tc=t.preview_colors||["#0f172a","#4f46e5","#ffffff"];
    var tplLocked=KCPremium(t);
    var card=El("div",{"class":"it lc-tpl-card"+(tplLocked?" kc-locked":""),style:"position:relative;cursor:pointer;overflow:hidden;border:none;padding:0;border-radius:12px;background:#fff;box-shadow:0 1px 3px rgba(0,0,0,.08);transition:all .2s"});
    if(tplLocked) card.appendChild(El("span",{"class":"kc-lock kc-tpl-lock"},"🔒 PRO"));
    card.setAttribute("data-name",t.name);
    card.setAttribute("data-desc",t.description||"");
    card.onmouseenter=function(){card.style.transform="translateY(-2px)";card.style.boxShadow="0 8px 25px rgba(0,0,0,.12)"};
    card.onmouseleave=function(){card.style.transform="";card.style.boxShadow=""};

    // Rich mini preview — shows actual layout structure, not just a color bar
    var themeKey=t.theme_key||"midnight";
    var th=KCB.themes.find(function(x){return x.id===themeKey;})||{};
    var thBg=th.colors?th.colors.background:(th.gradient||"linear-gradient(135deg,"+tc[0]+","+tc[1]+")");
    var previewContainer=El("div",{style:"padding:0"});
    
    // Preview canvas showing template structure
    var pc=El("div",{style:"height:120px;position:relative;overflow:hidden;"});
    pc.style.background=thBg;
    
    // Render layout blocks as miniature wireframe
    var blocks=t.layout_blocks||[];
    var previewHtml='<div style="position:absolute;inset:0;background:rgba(0,0,0,0.3);display:flex;flex-direction:column;justify-content:center;align-items:center;padding:12px">';
    
    blocks.forEach(function(blk){
      if(blk.type==="avatar"){
        previewHtml+='<div style="width:22px;height:22px;border-radius:50%;background:'+(th.colors?th.colors.button_bg:"rgba(255,255,255,.2)")+';margin-bottom:4px;box-shadow:0 0 8px rgba(255,255,255,.15)"></div>';
      }
      if(blk.type==="action_grid_2x2"){
        previewHtml+='<div style="display:grid;grid-template-columns:1fr 1fr;gap:3px;margin:4px 0;width:80%">';
        for(var i=0;i<4;i++) previewHtml+='<div style="height:10px;border-radius:2px;background:rgba(255,255,255,.15)"></div>';
        previewHtml+='</div>';
      }
      if(blk.type==="stacked_links"){
        for(var j=0;j<3;j++) previewHtml+='<div style="height:8px;background:rgba(255,255,255,.15);border-radius:2px;margin:2px 0;width:80%"></div>';
      }
      if(blk.type==="hero"){
        previewHtml+='<div style="height:6px;width:55%;background:rgba(255,255,255,.3);border-radius:1px;margin:2px 0"></div><div style="height:4px;width:35%;background:rgba(255,255,255,.15);border-radius:1px;margin:2px 0"></div>';
      }
      if(blk.type==="feature_grid"){
        previewHtml+='<div style="display:grid;grid-template-columns:1fr 1fr;gap:2px;margin:4px 0;width:85%">';
        for(var k=0;k<4;k++) previewHtml+='<div style="height:8px;border-radius:1px;background:rgba(255,255,255,.1)"></div>';
        previewHtml+='</div>';
      }
      if(blk.type==="urgency_badge"){
        previewHtml+='<div style="padding:2px 8px;background:'+(tc[2])+';color:'+tc[0]+';border-radius:20px;font-size:6px;font-weight:700;margin:2px 0">'+X(blk.text||"").slice(0,12)+'</div>';
      }
      if(blk.type==="lead_form"){
        previewHtml+='<div style="width:75%;margin:3px 0"><div style="height:7px;background:rgba(255,255,255,.15);border-radius:2px;margin:2px 0"></div><div style="height:9px;background:'+tc[1]+';border-radius:2px;margin-top:3px"></div></div>';
      }
      if(blk.type==="trust_bar"||blk.type==="trust_icons"||blk.type==="trust_ticker"){
        previewHtml+='<div style="display:flex;gap:4px;margin:4px 0">';
        for(var ti=0;ti<3;ti++) previewHtml+='<div style="height:6px;width:28px;border-radius:2px;background:rgba(255,255,255,.08)"></div>';
        previewHtml+='</div>';
      }
    });
    previewHtml+='</div>';
    pc.innerHTML=previewHtml;
    
    // Glass overlay for depth
    pc.innerHTML+='<div style="position:absolute;inset:0;background:linear-gradient(180deg,transparent 60%,rgba(0,0,0,0.4))"></div>';

    previewContainer.appendChild(pc);
    card.appendChild(previewContainer);

    // Content section
    var content=El("div",{style:"padding:14px"});
    content.innerHTML='<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:4px"><h4 style="font-size:13px;font-weight:700;color:#0f172a">'+X(t.name)+'</h4><span style="font-size:9px;color:#64748b;background:#f1f5f9;padding:1px 6px;border-radius:4px;font-weight:600">'+X(t.niche||t.category||"")+'</span></div>';
    content.innerHTML+='<p style="font-size:11px;color:#64748b;line-height:1.4;margin-bottom:10px">'+X(t.description||"").slice(0,80)+(t.description&&t.description.length>80?"...":"")+'</p>';
    
    content.appendChild(El("button",{"class":"btn btn-sm",style:"width:100%",onclick:function(){
      if(tplLocked){KCUP('The "'+X(t.name)+'" template is a premium template. Open Upgrade to see which plan includes it.');return;}
      MFC({template:t,slug:"",title:""});
    }},tplLocked?"🔒 Locked — Upgrade":"Use Template"));
    card.appendChild(content);
    grd.appendChild(card);
  });
  b.appendChild(grd);
}

/* === Card Editor — Side-by-Side with Live Preview === */
/* === THE card-type vocabulary — declared ONCE, here (kanban t_747b4dd6) ===
   `kinetic_cards.template_type` has ONE value space: these underscore ids. This is what the save
   path (`SC2` reads `#mc-type`), the card badges, the template-library chips, the admin list and the
   preview's archetype styling all read — and the Rust side of the same list (`src/card_types.rs`,
   `CARD_TYPES`) NORMALISES every write into it: the hyphenated card kinds other clients send as
   `type`/`card_type` ("bio link", "business-card", …) are API aliases, not a second value space.
   Every other card-type map in this file is DERIVED from this one list, so there is no second copy
   to drift; `card_types.rs` has a unit test that fails the build if the two lists stop matching.
   Representability clause (the t_382c37c0 / t_adf187f9 class): a value stored by ANY path must stay
   SELECTABLE in the control that edits it — when no option matches, the browser falls back to the
   FIRST option, so a save that never touched the control would rewrite the row. An unknown stored
   value is therefore appended rather than dropped.
   `#mc-vp`'s list (VIDEO_PROVIDERS) is a separate control and stays where it is. */
var CARD_TYPES=[
  {v:"default",l:"Default",p:"Default",c:"#64748b"},
  {v:"bio_link",l:"Bio Link",p:"Bio Links",c:"#4f46e5"},
  {v:"business_card",l:"Business Card",p:"Business Cards",c:"#0ea5e9"},
  {v:"mini_page",l:"Micro Page",p:"Micro Pages",c:"#8b5cf6"},
  {v:"thank_you",l:"Thank You",p:"Thank You",c:"#ec4899"}
];
var CARD_TYPE_LABEL={}, CARD_TYPE_COLOR={}, CARD_TEMPLATES=[];
CARD_TYPES.forEach(function(o){
  CARD_TYPE_LABEL[o.v]=o.l; CARD_TYPE_COLOR[o.v]=o.c; CARD_TEMPLATES.push({v:o.v,l:o.l});
});
function cardTemplates(cur){
  var s=CARD_TEMPLATES.slice();
  if(cur&&!s.some(function(o){return o.v===cur;})) s=s.concat([{v:cur,l:cur}]);
  return s;
}
var VIDEO_PROVIDERS=[{v:"",l:"None"},{v:"youtube",l:"YouTube"},{v:"vimeo",l:"Vimeo"},{v:"loom",l:"Loom"},{"v":"wistia",l:"Wistia"},{"v":"mp4",l:"MP4 URL"}];
function videoProviders(cur){
  var s=VIDEO_PROVIDERS.slice();
  if(cur&&!s.some(function(o){return o.v===cur;})) s=s.concat([{v:cur,l:cur}]);
  return s;
}
function MFC(data){
  var card=data&&data.id?data:null;
  var tpl=data&&data.template?data.template:null;
  /* "Start blank with this type" (David, Dec 29): the type picker's blank arm passes only a type,
     no card id and no template — so the editor opens empty, preset to that card type. */
  var presetType=data&&data.type?data.type:null;
  // The card this editor is working on. `Apply scheme` on an EXISTING card calls the server's own
  // palette endpoint (it derives AND saves), so the button needs the id the modal is editing.
  window.__mcCardId = card ? card.id : "";

  var c=card||{card_type:"bio",accent_color:"#8b5cf6",bg_color:"#0f172a",text_color:"#ffffff",button_bg_color:"#1e293b",button_text_color:"#ffffff",template_type:"default",slug:"",title:""};
  if(presetType){ c.template_type=presetType; c.card_type=presetType; }
  if(tpl){
    c.card_type=tpl.type; c.template_type=tpl.type;
    if(tpl.preview_colors){c.accent_color=tpl.preview_colors[1];c.bg_color=tpl.preview_colors[0];if(tpl.preview_colors[2])c.text_color=tpl.preview_colors[2];}
    c.title=tpl.name||"";
    if(tpl.layout_blocks&&tpl.layout_blocks.length){
      // Carry the template's LAYOUT, not just its name (kanban t_e70c57a6): a customer picks a
      // template and must get something that looks like the preview, block for block. mcBlocks is
      // seeded from c.layout_blocks a few lines below, so store a deep copy here.
      c.layout_blocks=JSON.parse(JSON.stringify(tpl.layout_blocks));
      var lb=tpl.layout_blocks[0];
      if(lb.catchphrase) c.tagline=lb.catchphrase;
      if(lb.headline) c.title=lb.headline;
      else if(lb.title) c.title=lb.title;
      c.bio=lb.headline||lb.title||""; c.meta_description=lb.subtitle||lb.message||"";
    }
  }

  var mb=$("mb"); mb.innerHTML=""; $("mf").innerHTML=""; $("mm").className="msg";
  $("mt").textContent=card?"Edit Card":(tpl?"Create from "+tpl.name:"Create Card");
  $("mod").classList.add("sh");
  mb._cid=card?card.id:null;
  mb._slug_orig=card?card.slug:"";
  mb._card=c;

  // ════════════════════════════════════════════════════════════════════════════════════════════
  // LAYOUT BLOCKS — the REAL authoring path for `kinetic_cards.layout_blocks` (kanban t_114b706b)
  //
  // Before this the editor's save body carried NO blocks at all, so the vocabulary the public page
  // renders (src/card_blocks.rs) could only be produced with SQL: the five live lead forms came
  // from outside the product and their owners could not edit one. The API's only block-writing key
  // was `social_links`, which nothing in any served shell ever sent.
  //
  // The editor is a faithful round trip, not a re-modeller: `mcBlocks` is a DEEP COPY of the card's
  // stored array, fields write in place, and Save posts the whole array back. A block type this
  // editor has no fields for — or a key inside one it does — is carried through untouched, which is
  // the same "an unknown type is ignored, never an error" rule the renderer follows. The per-block
  // Advanced (JSON) box is the escape hatch for anything the fields do not cover.
  // ════════════════════════════════════════════════════════════════════════════════════════════
  mcBlocks=[];
  if(c && Array.isArray(c.layout_blocks)) mcBlocks=JSON.parse(JSON.stringify(c.layout_blocks));

  // The vocabulary the served renderer consumes (src/card_blocks.rs `single_block`), plus the
  // guide's QR Code block — the renderer draws one from a QR IMAGE URL, so the editor asks for one
  // instead of promising a generator the app does not have.
  var MC_BLOCK_TYPES=[
    ["hero","Hero"],["features","Features"],["lead_form","Lead Form"],["business_card","Business Card"],
    ["bio_link","Bio / Links"],["mini_funnel","Micro Page · Offer"],["thank_you","Thank You"],
    ["buttons","Buttons"],["socials","Social Icons"],["link","Link"],["link_list","Link list"],
    ["title_block","Title"],["glass_bio","Bio card"],["avatar","Avatar"],
    ["image","Image"],["video","Video"],["qr","QR Code"]
  ];
  // Aliases the renderer accepts, so a stored `hero_page`/`form`/`social_links` block still gets
  // real fields in the editor (the alias itself is NOT rewritten unless the owner changes it).
  // The link-list family is the vocabulary the theme catalogue advertises, so a card carrying one
  // opens with real row fields here instead of "no editor fields".
  var MC_ALIAS={hero_page:"hero",feature_grid:"features",form:"lead_form",bio:"bio_link",links:"bio_link",
    button_list:"buttons",social:"socials",social_links:"socials",social_icons:"socials",
    link_button:"link",image_block:"image",video_block:"video",qr_code:"qr",
    links_list:"link_list",link_tree:"link_list",link_stack:"link_list",links_row:"link_list",
    stacked_links:"link_list",featured_links:"link_list",project_links:"link_list",
    profile_links:"link_list",action_stack:"link_list",purchase_grid:"link_list",
    headline:"title_block",bio_snippet:"glass_bio",logo_mark:"avatar"};
  var MC_SCHEMA={
    hero:[["title","Title"],["subtitle","Subtitle"],["hero_image_url","Background image URL"],["cta_text","CTA button text"],["cta_url","CTA button URL"]],
    features:[["title","Section heading"]],
    lead_form:[["form_title","Form title"],["button_text","Submit button text"]],
    business_card:[["name","Name"],["title","Job title"],["company","Company"],["headline","Headline"],["biography","Biography"],["website","Website"]],
    bio_link:[["name","Name"],["bio","Bio"]],
    mini_funnel:[["title","Title"],["subtitle","Subtitle"],["product_image_url","Product image URL"],["cta_text","CTA button text"],["cta_url","CTA button URL"]],
    thank_you:[["headline","Headline"],["message","Message"]],
    link:[["label","Label"],["url","URL"]],
    link_list:[["title","Section heading (optional)"]],
    title_block:[["headline","Headline"],["subtitle","Subtitle"]],
    glass_bio:[["content","Bio text"]],
    avatar:[["catchphrase","Caption"],["image_url","Image URL (optional)"]],
    image:[["image_url","Image URL"],["caption","Caption"],["alt_text","Alt text"]],
    video:[["video_url","MP4 video URL"]],
    qr:[["url","QR image URL"]],
    calendar_link:[["label","Button text (default: Book a time)"],["url","Link (optional — leave blank to use your CoreSwift booking page)"]]
  };
  var MC_LISTS={
    features:["items",[["title","Title"],["description","Description"]]],
    lead_form:["fields",[["name","Field name"],["label","Label"],["field_type","Input type"],["required","Required"]]],
    socials:["items",[["platform","Platform"],["url","URL"]]],
    buttons:["items",[["label","Label"],["url","URL"]]],
    link_list:["items",[["label","Label"],["url","URL"],["icon","Icon (optional)"]]]
  };
  // ── THE BLOCK PALETTE (David, 2026-12-12, kanban t_b89dfb6b) ────────────────────────────────
  // The list above is only the FALLBACK. The live palette comes from
  // `GET /api/v1/kinetic/block-palette`, built from the renderer's own type constant, so an owner
  // can add every block the public page can draw — and the editor can never offer one it cannot.
  // "Add element" and the per-block type picker share this one source.
  var MC_PALETTE=null, MC_PALETTE_MAP={};
  var MC_GROUPS=["Identity","Capture","Content","Offer","Trust","Contact","Extras"];
  var MC_ANIMATIONS=["pulse","glow","wiggle","bounce"];
  // A form field or a payment control never moves — the renderer refuses these types even if the
  // stored block asks, so the editor disables the choice rather than promising it.
  var MC_ANIM_BLOCKED={lead_form:1,email_capture:1,pricing_table:1,pricing_card:1,payment_strip:1};
  function mcPaletteApply(resp){
    if(!resp||!Array.isArray(resp.blocks)||!resp.blocks.length) return;
    MC_PALETTE=resp.blocks; MC_PALETTE_MAP={};
    MC_PALETTE.forEach(function(e){ MC_PALETTE_MAP[e.type]=e; });
    if(Array.isArray(resp.groups)&&resp.groups.length) MC_GROUPS=resp.groups;
    if(Array.isArray(resp.animations)&&resp.animations.length) MC_ANIMATIONS=resp.animations;
    var addSel=$("mc-blk-new");
    if(addSel){
      var was=addSel.value; addSel.innerHTML="";
      mcFillTypeSelect(addSel,was);
    }
    mcRenderList();
  }
  function mcPaletteLabel(t){
    if(MC_PALETTE_MAP[t]) return MC_PALETTE_MAP[t].label;
    for(var i=0;i<MC_BLOCK_TYPES.length;i++) if(MC_BLOCK_TYPES[i][0]===t) return MC_BLOCK_TYPES[i][1];
    return "";
  }
  function mcFillTypeSelect(sel,current){
    if(MC_PALETTE){
      MC_GROUPS.forEach(function(g){
        var og=El("optgroup",{label:g}), any=false;
        MC_PALETTE.forEach(function(e){
          if(e.group!==g) return;
          any=true;
          og.appendChild(El("option",{value:e.type,title:e.description||"",selected:e.type===current?"selected":null},e.label));
        });
        if(any) sel.appendChild(og);
      });
      if(current && !MC_PALETTE_MAP[current]) sel.appendChild(El("option",{value:current,selected:"selected"},current+" — kept as stored"));
      return;
    }
    MC_BLOCK_TYPES.forEach(function(o){ sel.appendChild(El("option",{value:o[0],selected:o[0]===current?"selected":null},o[1])); });
    if(current && !MC_BLOCK_TYPES.some(function(o){return o[0]===current;})) sel.appendChild(El("option",{value:current,selected:"selected"},current+" — kept as stored"));
  }
  // A new block with the seed its renderer needs: a list block opens with one empty row (so the
  // warning shows what to fill in) and an image block opens asking for its picture and description.
  function mcSeedBlock(t){
    var seed={type:t};
    if(t==="lead_form"){ seed.form_title="Get in touch"; seed.button_text="Send";
      seed.fields=[{name:"name",label:"Name",field_type:"text",required:true},
                   {name:"email",label:"Email",field_type:"email",required:true}]; }
    if(t==="socials"||t==="buttons") seed.items=[];
    if(t==="link_list") seed.items=[{label:"",url:"",icon:""}];
    if(t==="features") seed.items=[{title:"",description:""}];
    if(t==="image"){ seed.image_url=""; seed.alt_text=""; seed.caption=""; }
    if(t==="calendar_link"){ seed.label=""; seed.url=""; }
    return seed;
  }
  function mcCanon(b){var t=(b&&b.type)||"";return MC_SCHEMA[t]?t:(MC_SCHEMA[MC_ALIAS[t]]?MC_ALIAS[t]:(MC_PALETTE_MAP[t]?t:""));}

  // A block the public page cannot draw, or a link row with no usable URL, is EXACTLY the defect
  // this editor must not let through silently (kanban t_fc4d9e05): the owner adds a row, saves, and
  // the row is simply absent from the live card. Returns "" when the block will appear.
  function mcRenderWarning(b){
    var can=mcCanon(b);
    if(!can){
      return "The public page has no renderer for this block type, so it will be stored but appear NOWHERE on your card.";
    }
    if(can==="image"){
      if(!b.image_url) return "This image has no picture yet, so it will not appear on your page.";
      if(!String(b.alt_text||"").trim()) return "Add a short description of the picture — an image without one cannot be saved.";
    }
    function rowIssue(it){
      var u=(it&&(it.url||it.href||it.link))||"";
      u=String(u).trim();
      if(!u) return "a row has no URL";
      if(/^(javascript|data|vbscript):/i.test(u)) return "a URL uses a scheme the card refuses ("+u.split(":")[0]+":)";
      if(!/^(https?:\/\/|mailto:|tel:|sms:|\/|#)/i.test(u) && !/^[a-z0-9][a-z0-9.-]*\.[a-z]{2,}([\/?#]|$)/i.test(u)){
        return "a URL does not look like a web address ("+u+")";
      }
      return "";
    }
    if(can==="link"){
      var one=rowIssue({url:b.url||b.href});
      if(one) return "This link will NOT appear on your page: "+one+".";
    }
    if(can==="calendar_link"){
      /* No link is the MAIN path: the button opens the workspace's CoreSwift booking page
         (resolved from the CoreSwift connection), so a blank link is not a warning. Only a link
         the card would refuse is worth saying — it means the button will not appear. */
      var cu=String(b.url||b.href||b.link||"").trim();
      if(cu){
        var ci=rowIssue({url:cu});
        if(ci) return "This calendar button will NOT appear on your page: "+ci+".";
      }
    }
    if(can==="link_list"||can==="buttons"||can==="socials"||can==="features"){
      var arrK=(MC_LISTS[can]||["items"])[0];
      var rows=Array.isArray(b[arrK])?b[arrK]:[];
      var bad=0;
      rows.forEach(function(it){ if(can!=="features" && rowIssue(it)) bad++; });
      if(bad) return bad+" row(s) will NOT appear on your page — every row needs a real URL.";
      if(!rows.length) return "This block has no rows yet, so it will not appear on your page.";
    }
    return "";
  }
  function mcTypeLabel(b){
    var t=(b&&b.type)||"(no type)";
    var lbl=mcPaletteLabel(t);
    if(lbl) return lbl;
    return t+" (no editor fields — kept exactly as stored)";
  }
  var mcPrevT=null;
  function mcQueuePreview(){ if(mcPrevT) clearTimeout(mcPrevT); mcPrevT=setTimeout(mcPreviewBlocks,350); }
  function mcBlocksChanged(){ mcRenderList(); mcQueuePreview(); }

  function mcField(b,key,label,multi){
    var val=(b[key]===undefined||b[key]===null)?"":String(b[key]);
    var el=multi?El("textarea",{rows:"2"}):El("input",{type:"text"});
    el.value=val;
    el.style.cssText="width:100%;padding:4px 6px;font-size:11px;border:1px solid #e2e8f0;border-radius:5px;box-sizing:border-box";
    el.addEventListener("input",function(){ b[key]=el.value; mcQueuePreview(); });
    var w=El("div",{style:"margin:3px 0"});
    w.appendChild(El("label",{style:"font-size:9px;font-weight:600;color:#64748b;display:block"},label));
    w.appendChild(el);
    return w;
  }
  function mcListEditor(b,spec){
    var arrK=spec[0], cols=spec[1];
    if(!Array.isArray(b[arrK])) b[arrK]=[];
    var wrap=El("div",{style:"margin:4px 0 6px"});
    wrap.appendChild(El("label",{style:"font-size:9px;font-weight:600;color:#64748b;display:block"},arrK));
    b[arrK].forEach(function(item,idx){
      var rowEl=El("div",{style:"display:flex;gap:4px;align-items:center;margin:3px 0"});
      cols.forEach(function(col){
        var ck=col[0];
        var inp=El("input",{type:"text",placeholder:col[1],style:"flex:1;min-width:0;padding:3px 5px;font-size:10px;border:1px solid #e2e8f0;border-radius:4px;box-sizing:border-box"});
        inp.value=(item[ck]===undefined||item[ck]===null)?"":String(item[ck]);
        inp.addEventListener("input",function(){
          // `required` is a BOOLEAN in the renderer (`f.get("required").and_then(as_bool)`), so the
          // text box is coerced — storing the string "true" would silently render nothing required.
          if(ck==="required") item[ck]=/^(true|1|yes|on)$/i.test(inp.value.trim()); else item[ck]=inp.value;
          mcQueuePreview();
        });
        rowEl.appendChild(inp);
      });
      var del=El("button",{"class":"btn btn-sm",type:"button",style:"font-size:10px;padding:2px 6px"},"\u2715");
      del.onclick=function(){ b[arrK].splice(idx,1); mcBlocksChanged(); };
      rowEl.appendChild(del);
      wrap.appendChild(rowEl);
    });
    var add=El("button",{"class":"btn btn-sm",type:"button",style:"font-size:10px;padding:2px 6px"},"+ field");
    add.onclick=function(){ var o={}; cols.forEach(function(col){o[col[0]]="";}); b[arrK].push(o); mcBlocksChanged(); };
    wrap.appendChild(add);
    return wrap;
  }
  // ── MOVE: drag on a phone, arrows on a keyboard (David, 2026-12-12) ────────────────────────
  // THE MOVE CONTROL MUST WORK AT 320px. A desktop-only drag handle is not a control a phone can
  // use, so every block carries BOTH: a 44×44 drag handle driven by Pointer Events (which a finger
  // and a mouse both fire) AND labelled 44×44 up/down buttons. Dragging moves the row's DOM node
  // live for feedback and commits the new order on release; the arrows swap and save immediately.
  function mcDragHandle(row){
    var h=El("button",{type:"button","class":"btn btn-sm",title:"Drag to move this block",
      "aria-label":"Drag to move this block",
      style:"flex:0 0 auto;min-width:44px;min-height:44px;padding:0;font-size:16px;line-height:1;cursor:grab;touch-action:none"}, "\u2630");
    var dragging=false;
    h.addEventListener("pointerdown",function(ev){
      if(ev.pointerType==="mouse"&&ev.button!==0) return;
      dragging=true;
      try{ h.setPointerCapture(ev.pointerId); }catch(e){}
      row.style.opacity=".55";
      row.style.boxShadow="0 4px 14px rgba(15,23,42,.18)";
      ev.preventDefault();
    });
    h.addEventListener("pointermove",function(ev){
      if(!dragging) return;
      var list=row.parentNode; if(!list) return;
      var y=ev.clientY, kids=Array.prototype.slice.call(list.children);
      for(var k=0;k<kids.length;k++){
        var sib=kids[k];
        if(sib===row) continue;
        var r=sib.getBoundingClientRect();
        if(y < r.top + r.height/2){
          if(sib.previousSibling!==row) list.insertBefore(row,sib);
          return;
        }
      }
      if(list.lastChild!==row) list.appendChild(row);
    });
    function end(ev){
      if(!dragging) return;
      dragging=false;
      row.style.opacity=""; row.style.boxShadow="";
      try{ h.releasePointerCapture(ev.pointerId); }catch(e){}
      var list=row.parentNode;
      if(!list||!row.__blk) return;
      var to=Array.prototype.indexOf.call(list.children,row);
      var from=mcBlocks.indexOf(row.__blk);
      if(to>=0&&from>=0&&to!==from){
        var moved=mcBlocks.splice(from,1)[0];
        mcBlocks.splice(to,0,moved);
      }
      mcBlocksChanged();
    }
    h.addEventListener("pointerup",end);
    h.addEventListener("pointercancel",end);
    return h;
  }
  // One block's attention animation. At most one or two per page is the guidance (the list warns
  // past two, never refuses); a form field or a payment control is not offered the choice at all.
  function mcAnimRow(b,can){
    var blocked=!!MC_ANIM_BLOCKED[can];
    var wrap=El("div",{style:"display:flex;align-items:center;gap:6px;margin:5px 0;flex-wrap:wrap"});
    wrap.appendChild(El("label",{style:"font-size:9px;font-weight:600;color:#64748b"},"Attention animation"));
    var sel=El("select",{style:"min-height:32px;font-size:11px;border:1px solid #e2e8f0;border-radius:5px;padding:2px 5px;max-width:100%"+(blocked?";opacity:.55":"")});
    var opts=[["none","None"]];
    MC_ANIMATIONS.forEach(function(a){ opts.push([a,a.charAt(0).toUpperCase()+a.slice(1)]); });
    opts.forEach(function(o){ sel.appendChild(El("option",{value:o[0],selected:((b.animation||"none")===o[0])?"selected":null},o[1])); });
    sel.disabled=blocked;
    sel.addEventListener("change",function(){
      if(sel.value==="none") delete b.animation; else b.animation=sel.value;
      mcBlocksChanged();
    });
    wrap.appendChild(sel);
    if(blocked) wrap.appendChild(El("span",{style:"font-size:9px;color:#94a3b8;flex:1 1 140px;line-height:1.35"},"Forms and payment controls never move — left off on purpose."));
    return wrap;
  }
  // ── IMAGE UPLOAD (David, 2026-12-12) ──────────────────────────────────────────────────────────
  // The SAME accept-store-serve path as the mini page / profile picture (image_store in Rust): one
  // upload per image, 2 MB envelope, magic-byte sniff on the server. The browser makes the smaller
  // widths with a canvas so the page can fetch the size that fits the phone it is on — and the
  // intrinsic width/height are stored with the block so the space is reserved before the bytes
  // arrive (no layout shift).
  function mcImageHeaders(){
    var h={};
    if(typeof T!=="undefined"&&T) h.Authorization="Bearer "+T;
    return h;
  }
  function mcImageResult(r){
    return r.text().then(function(t){
      var j={}; try{ j=JSON.parse(t); }catch(e){}
      if(!r.ok) throw new Error((j&&(j.error||j.message))||("Upload failed ("+r.status+")"));
      return j;
    });
  }
  function mcCanvasAt(img,w,type){
    return new Promise(function(resolve){
      try{
        var sc=Math.min(1,w/img.naturalWidth), h=Math.max(1,Math.round(img.naturalHeight*sc));
        var c=document.createElement("canvas"); c.width=w; c.height=h;
        c.getContext("2d").drawImage(img,0,0,w,h);
        var out=(type==="image/png")?"image/png":"image/jpeg";
        c.toBlob(function(blob){ resolve(blob); }, out, 0.85);
      }catch(e){ resolve(null); }
    });
  }
  function mcUploadImage(b,file,msg){
    if(file.size > 2*1024*1024-65536){
      msg.style.color="#b91c1c";
      msg.textContent="That picture is too big — 2 MB is the limit. Pick a smaller one.";
      return;
    }
    msg.style.color="#64748b"; msg.textContent="Uploading…";
    var img=new Image(), objUrl=URL.createObjectURL(file);
    img.onload=function(){
      var W=img.naturalWidth||0, H=img.naturalHeight||0;
      var fd=new FormData(); fd.append("file",file,file.name);
      fetch("/api/v1/kinetic/block-images"+"?width="+W+"&height="+H,{method:"POST",headers:mcImageHeaders(),body:fd}).then(mcImageResult).then(function(r){
        var entries=[], chain=Promise.resolve();
        [480,960,1440].forEach(function(w){
          if(!(w<W-40)) return;
          chain=chain.then(function(){
            return mcCanvasAt(img,w,file.type).then(function(blob){
              if(!blob) return;
              var vfd=new FormData(); vfd.append("file",blob,file.name||"picture.jpg");
              return fetch("/api/v1/kinetic/block-images"+"?of="+r.id+"&w="+w,{method:"POST",headers:mcImageHeaders(),body:vfd}).then(mcImageResult).then(function(vr){
                if(vr&&vr.url) entries.push(vr.url+" "+w+"w");
              });
            });
          });
        });
        return chain.then(function(){
          if(W>0) entries.push(r.url+" "+W+"w");
          b.image_url=r.url;
          if(W>0){ b.width=W; b.height=H; }
          if(entries.length) b.srcset=entries.join(", "); else delete b.srcset;
          URL.revokeObjectURL(objUrl);
          msg.style.color="#16a34a";
          msg.textContent="Uploaded \u2713 — now describe the picture below.";
          mcBlocksChanged();
        });
      }).catch(function(e){
        URL.revokeObjectURL(objUrl);
        msg.style.color="#b91c1c";
        msg.textContent=(e&&e.message)||"Upload failed — try again.";
      });
    };
    img.onerror=function(){
      URL.revokeObjectURL(objUrl);
      msg.style.color="#b91c1c";
      msg.textContent="That file is not a picture this page can show (PNG, JPEG, GIF or WebP).";
    };
    img.src=objUrl;
  }
  function mcImageUpload(b){
    var wrap=El("div",{style:"margin:6px 0;padding:6px;background:#f8fafc;border:1px solid #e2e8f0;border-radius:6px"});
    wrap.appendChild(El("label",{style:"font-size:9px;font-weight:600;color:#64748b;display:block;margin-bottom:3px"},"Upload a picture"));
    var file=El("input",{type:"file",accept:"image/png,image/jpeg,image/gif,image/webp",style:"font-size:11px;max-width:100%"});
    file.addEventListener("change",function(){
      var f=file.files&&file.files[0];
      if(!f) return;
      mcUploadImage(b,f,msg);
    });
    var msg=El("span",{style:"font-size:10px;color:#64748b;display:block;margin-top:3px;line-height:1.35"});
    wrap.appendChild(file);
    wrap.appendChild(msg);
    if(b.image_url){
      wrap.appendChild(El("p",{style:"font-size:10px;color:#334155;word-break:break-all;margin:4px 0 0;line-height:1.35"},
        "Current picture"+(b.width?" ("+b.width+"\u00d7"+(b.height||"?")+")":"")+": "+b.image_url));
    }
    return wrap;
  }
  function mcBlockRow(b,i){
    var row=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;margin-bottom:6px;padding:6px 8px;background:#fff"});
    row.__blk=b;
    var head=El("div",{style:"display:flex;align-items:center;gap:4px;margin-bottom:2px;flex-wrap:wrap"});
    head.appendChild(El("span",{style:"flex:1 1 110px;min-width:88px;font-size:11px;font-weight:700;color:#334155;word-break:break-word"},(i+1)+". "+mcTypeLabel(b)));
    function mbtn(label,fn,title){
      var el=El("button",{"class":"btn btn-sm",type:"button",title:title||"","aria-label":title||label,
        style:"font-size:14px;min-width:44px;min-height:44px;padding:0 6px;line-height:1;touch-action:manipulation"},label);
      el.onclick=fn; return el;
    }
    head.appendChild(mcDragHandle(row));
    head.appendChild(mbtn("\u2191",function(){ if(i>0){ var t=mcBlocks[i-1]; mcBlocks[i-1]=mcBlocks[i]; mcBlocks[i]=t; mcBlocksChanged(); } },"Move this block up"));
    head.appendChild(mbtn("\u2193",function(){ if(i<mcBlocks.length-1){ var t=mcBlocks[i+1]; mcBlocks[i+1]=mcBlocks[i]; mcBlocks[i]=t; mcBlocksChanged(); } },"Move this block down"));
    head.appendChild(mbtn("\u2715",function(){ mcBlocks.splice(i,1); mcBlocksChanged(); },"Remove this block"));
    row.appendChild(head);
    // Type — the whole served palette (grouped), plus the block's own value when it is one the
    // palette does not name, so an unknown type can never be silently rewritten just by opening.
    var sel=El("select",{style:"width:100%;min-height:36px;padding:3px 5px;font-size:11px;border:1px solid #e2e8f0;border-radius:4px;box-sizing:border-box;margin-bottom:3px"});
    mcFillTypeSelect(sel,b.type);
    sel.addEventListener("change",function(){ b.type=sel.value; mcBlocksChanged(); });
    row.appendChild(sel);
    var can=mcCanon(b);
    (MC_SCHEMA[can]||[]).forEach(function(f){
      row.appendChild(mcField(b,f[0],f[1],(f[0]==="bio"||f[0]==="biography"||f[0]==="message")));
    });
    if(MC_LISTS[can]) row.appendChild(mcListEditor(b,MC_LISTS[can]));
    if(can==="image") row.appendChild(mcImageUpload(b));
    row.appendChild(mcAnimRow(b,can));
    // The live-render check: says out loud what the public page will do with this block.
    var warnEl=El("p",{style:"font-size:10px;color:#b91c1c;margin:4px 0 0;font-weight:600;line-height:1.35;display:none"});
    function updWarn(){var w=mcRenderWarning(b);warnEl.textContent=w?("\u26a0 "+w):"";warnEl.style.display=w?"block":"none";}
    row.addEventListener("input",updWarn);
    row.addEventListener("change",updWarn);
    row.appendChild(warnEl);
    updWarn();
    var det=El("details",{style:"margin-top:4px"});
    det.appendChild(El("summary",{style:"font-size:10px;color:#4f46e5;cursor:pointer"},"Advanced (JSON)"));
    var jt=El("textarea",{rows:"4",style:"width:100%;font-family:monospace;font-size:10px;border:1px solid #e2e8f0;border-radius:5px;box-sizing:border-box;margin-top:3px"});
    jt.value=JSON.stringify(b,null,1);
    var jmsg=El("span",{style:"font-size:9px;color:#64748b;display:block"});
    var jbtn=El("button",{"class":"btn btn-sm",type:"button",style:"font-size:10px;padding:3px 8px;margin-top:3px"},"Apply JSON");
    jbtn.onclick=function(){
      var parsed; try{ parsed=JSON.parse(jt.value); }catch(e){ jmsg.style.color="#dc2626"; jmsg.textContent="Invalid JSON — nothing applied."; return; }
      if(!parsed||Object.prototype.toString.call(parsed)!=="[object Object]"){ jmsg.style.color="#dc2626"; jmsg.textContent="A block must be a JSON object."; return; }
      mcBlocks[i]=parsed; jmsg.style.color="#16a34a"; jmsg.textContent="Applied \u2713"; mcBlocksChanged();
    };
    det.appendChild(jt); det.appendChild(jbtn); det.appendChild(jmsg);
    row.appendChild(det);
    return row;
  }
  function mcRenderList(){
    var list=$("mc-blk-list"); if(!list) return;
    list.innerHTML="";
    if(!mcBlocks.length){
      list.appendChild(El("p",{style:"font-size:11px;color:#94a3b8;margin:4px 0;line-height:1.4"},"No blocks yet. Everything you add here is stored in the card's layout_blocks and rendered on your public card page, in this order."));
      return;
    }
    // At most one or two moving blocks (David, 2026-12-12): more than that and the page competes
    // with itself. This WARNS and never refuses — the owner's page, the owner's call.
    var moving=mcBlocks.filter(function(b){
      return b && b.animation && b.animation!=="none" && !MC_ANIM_BLOCKED[mcCanon(b)];
    }).length;
    if(moving>2){
      list.appendChild(El("p",{style:"font-size:11px;color:#b45309;background:#fffbeb;border:1px solid #fde68a;border-radius:6px;padding:6px 8px;margin:0 0 6px;line-height:1.35;font-weight:600"},
        "\u26a0 "+moving+" blocks ask for attention. One or two is enough — more makes the page busy for a visitor. Your choice is kept."));
    }
    mcBlocks.forEach(function(b,i){ list.appendChild(mcBlockRow(b,i)); });
  }
  // ════════════════════════════════════════════════════════════════════════════════════════════

  // Make modal wider for split-pane
  document.querySelector(".modal").style.width="900px";

  // Split pane container
  var split=El("div",{style:"display:flex;gap:16px;min-height:420px"});

  // LEFT: Editor tabs (380px)
  var left=El("div",{style:"flex:0 0 380px;overflow-y:auto;max-height:70vh"});

  // RIGHT: Live Preview (flexible)
  var right=El("div",{style:"flex:1;position:sticky;top:0;align-self:flex-start"});
  var previewBox=El("div",{id:"mc-preview",style:"border-radius:8px;overflow:hidden;min-height:300px;text-align:center"});

  right.appendChild(El("p",{style:"font-size:11px;color:#94a3b8;margin-bottom:6px;font-weight:600;text-transform:uppercase;letter-spacing:.05em"},"Live Preview"));
  right.appendChild(previewBox);
  right.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin-top:6px;text-align:center"},(c.title||"Untitled")+" at "+((KCB&&KCB.subdomain)?("kntcrd.com/"+KCB.subdomain+"/"):"kntcrd.com/")+(c.slug||"your-slug")));
  // The block preview is the SAME server renderer the public page uses (POST /api/v1/kinetic/preview-blocks),
  // on the blocks currently in the editor — so a block change can be seen BEFORE it is public. The old
  // preview here was the template-gallery wireframe, which drew a lead form as a grey bar.
  right.appendChild(El("p",{style:"font-size:11px;color:#94a3b8;margin:10px 0 6px;font-weight:600;text-transform:uppercase;letter-spacing:.05em"},"Block preview"));
  var blkPrev=El("div",{id:"mc-blk-preview",style:"border:1px dashed #cbd5e1;border-radius:8px;min-height:60px;background:#0b1120;color:#e2e8f0;padding:4px"});
  blkPrev.addEventListener("submit",function(ev){ev.preventDefault();},true);
  right.appendChild(blkPrev);
  right.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin-top:6px;text-align:center"},"Rendered by the same code as your public page. Symbols show here but not on the live card."));

  split.appendChild(left);
  split.appendChild(right);
  mb.appendChild(split);

  // Tab navigation
  var tabBar=El("div",{style:"display:flex;gap:0;margin-bottom:14px;border-bottom:1px solid #e2e8f0"});
  var tabStyle="padding:6px 12px;font-size:11px;font-weight:600;cursor:pointer;border-bottom:2px solid transparent;color:#64748b";
  var tabActive="color:#4f46e5;border-bottom-color:#4f46e5";

  var tabs=["Info","Look & Feel","Social","Media","Blocks","Search","Custom code"];
  var tabEls=[];
  tabs.forEach(function(n,i){
    var t=El("span",{style:tabStyle+(i===0?";"+tabActive:""),onclick:function(){showTab(i);}},n);
    tabEls.push(t);
    tabBar.appendChild(t);
  });
  left.appendChild(tabBar);

  function showTab(n){
    tabEls.forEach(function(t,i){t.style.cssText=tabStyle+(i===n?";"+tabActive:"");});
    document.querySelectorAll(".mc-tab-pane").forEach(function(el,i){el.style.display=i===n?"":"none";});
  }

  // TAB 0: Info
  var p0=El("div",{"class":"mc-tab-pane"});
  p0.appendChild(MF("Title","mc-title",c.title||"","My Card"));
  /* THE CARD'S PUBLIC ADDRESS IS PART OF THE CARD (2026-11-16). Save has always sent `slug`, but the
     field was a bare text box that never said what it becomes: the address a customer shares
     ("/k/2cd97e26") was invisible here, and a value the public route cannot serve (a space, a slash,
     capitals) only showed up as a broken link AFTER saving. The normaliser below mirrors the
     server's `normalise_card_slug` exactly, so what is typed is what will be saved, and the line
     under the box is the link that gets printed on the card. */
  var slugWrap = MF("Card address","mc-slug",c.slug||"","my-card");
  var slugInput = slugWrap.querySelector("input");
  var slugHint = El("p",{id:"mc-slug-hint",style:"font-size:11px;color:#94a3b8;margin:4px 0 0"});
  var slugBase = "https://kntcrd.com/"+(((typeof KCB!="undefined" && KCB && KCB.subdomain) ? KCB.subdomain+"/" : ""));
  function normSlug(v){
    var s=String(v||"").toLowerCase(), out="";
    for(var i=0;i<s.length;i++){
      var ch=s.charAt(i);
      if(/[a-z0-9]/.test(ch)) out+=ch;
      else if(out.charAt(out.length-1)!=="-") out+="-";
    }
    out=out.replace(/^-+/,"").slice(0,50).replace(/-+$/,"");
    return out;
  }
  function paintSlugHint(){
    var v=normSlug(slugInput.value);
    slugHint.innerHTML = v.length>=3
      ? ('Published at <b>'+X(slugBase+v)+'</b> \u2014 lowercase letters, numbers and hyphens only, so the link is one you can read out loud.')
      : 'A card address needs at least three letters or numbers \u2014 try your name.';
  }
  slugInput.addEventListener("input", paintSlugHint);
  paintSlugHint();
  slugWrap.appendChild(slugHint);
  p0.appendChild(slugWrap);
  var ts=El("select",{id:"mc-type"});
  cardTemplates(c.template_type).forEach(function(o){
    var optL = o.v === "mini_page" ? "Micro Page (Hero Page / Offer Page)" : o.l;
    ts.appendChild(El("option",{value:o.v,selected:(c.template_type||"default")===o.v?"selected":null},optL));
  });
  // ff(label, control) takes a READY-MADE control. MF(label,id,…) builds the field itself, so
  // handing it this element made `<input id="[object HTMLSelectElement]">` and dropped the select.
  p0.appendChild(ff("Template Type",ts));
  // "What is a Micro Page?" links the picker to the public explainer so the type choice is not an
  // orphan control (kanban t_974569ad). New tab; the explainer lives on the marketing host.
  p0.appendChild(El("div",{style:"margin-top:-8px;margin-bottom:10px;font-size:11px"},
    El("a",{href:"https://funnelswift.net/micro-page",target:"_blank",rel:"noopener",style:"color:#4f46e5"},
      "What is a Micro Page?")));
  p0.appendChild(MF("Bio","mc-bio",c.bio||"","Bio / about section","textarea"));
  p0.appendChild(MF("Tagline","mc-tagline",c.tagline||"","Short headline"));
  p0.appendChild(MF("Meta Description","mc-meta",c.meta_description||"","SEO description","textarea"));

  // ── Legal footer — PER PAGE (David, 2026-12-28: "the switch should not be account wide it
  // should be per page"). Two documents only appear on this card's footer if this page keeps them:
  // the campaign terms belong on a campaign page, the affiliate disclosure where a commission is
  // earned. Each box writes `legal_overrides[doc_key] = false` to hide it on THIS card only.
  var lgo = (c.legal_overrides && typeof c.legal_overrides === "object") ? c.legal_overrides : {};
  window.__mcLegal = lgo;
  var lgb = El("div",{style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px"});
  lgb.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Legal footer"));
  [["campaign_rules","Campaign rules"],["affiliate_disclosure","Affiliate disclosure"]].forEach(function(k){
    var cb = El("input",{id:"mc-lg-"+k[0],type:"checkbox",style:"margin-right:6px"});
    cb.checked = lgo[k[0]] !== false;
    // El()'s array form only accepts NODES (core.js appendChild), so the label text is a text
    // node: a bare string in the array threw "parameter 1 is not of type 'Node'" and blanked
    // the whole edit modal on the Info tab (kanban t_daeba2df).
    var lgLab = El("label",{for:"mc-lg-"+k[0],style:"display:block;font-size:12px;margin:3px 0"});
    lgLab.appendChild(cb);
    lgLab.appendChild(document.createTextNode(" " + k[1]));
    lgb.appendChild(lgLab);
  });
  lgb.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:4px 0 0;line-height:1.4"},"Privacy Policy and Terms of Service always come from the Legal Library. Untick a document to keep it off this page only."));
  p0.appendChild(lgb);

  // ── Card password (plan feature `has_card_gating`, sold on Suite/Agency) ──────
  // Same treatment as premium themes/templates: everyone SEES the control, but a
  // plan without the flag gets the 🔒 PRO badge and clicking Save opens the upgrade
  // modal instead of writing. The flag comes from /api/v1/auth/me →
  // current_plan.features.card_gating (the jsonb key has_card_gating maps to).
  var mb_=mb;
  var gateOn=KCGating();
  var gateBox=El("div",{"class":gateOn?"":"kc-locked",style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px;position:relative"});
  gateBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Password protect"));
  gateBox.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:0 0 6px;line-height:1.4"},"Visitors must enter this password before your card is shown. Leave blank and save to remove it (min 8 characters)."));
  var gpIn=El("input",{id:"mc-gate-pw",type:"password",autocomplete:"new-password",placeholder:"At least 8 characters",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"});
  var gpMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var gpBtn=El("button",{"class":"btn",type:"button",style:"margin-top:6px;font-size:11px;padding:5px 12px",onclick:function(){
    if(!gateOn){KCUP("Card passwords are a Suite/Agency feature. Upgrade to password-protect your card.");return;}
    var cid=mb_._cid;
    if(!cid){gpMsg.style.color="#dc2626";gpMsg.textContent="Save the card first.";return;}
    var pw=($("mc-gate-pw")||{}).value||"";
    gpBtn.disabled=true;gpMsg.style.color="#64748b";gpMsg.textContent="Saving...";
    api("/api/v1/kinetic/cards/"+cid+"/password",{method:"PUT",body:JSON.stringify({password:pw})}).then(function(r){
      gpBtn.disabled=false;
      gpMsg.style.color="#16a34a";
      gpMsg.textContent=(r&&r.password_protected)?"Password set ✓":"Password cleared ✓";
      if($("mc-gate-pw")) $("mc-gate-pw").value="";
    }).catch(function(e){
      gpBtn.disabled=false;gpMsg.style.color="#dc2626";
      gpMsg.textContent=(e&&e.message)||"Could not save";
    });
  }},"Save Password");
  gateBox.appendChild(gpIn);
  gateBox.appendChild(El("div",{style:"margin-top:2px"},[gpBtn,gpMsg]));
  // ── Consent + age gate — the other half of the same `has_card_gating` feature ──
  // Same treatment as the password above: everyone SEES the controls, a plan without
  // the flag gets the 🔒 PRO badge and Save opens the upgrade modal instead of writing
  // (server-side 402 is the real gate; `api()` already routes it to KCUP).
  // Saved to PUT /api/v1/kinetic/cards/:id/gating. Every value is prefilled from the
  // card payload (list_cards returns the four columns) and every value is sent, so
  // saving never silently clears a gate the owner already configured.
  var cg=El("div",{style:"margin-top:10px;border-top:1px dashed #e2e8f0;padding-top:8px"});
  cg.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Consent & age gate"));
  var cgRow=El("label",{style:"font-size:10px;color:#475569;display:flex;align-items:center;margin-bottom:6px"});
  var cgConsent=El("input",{id:"mc-gate-consent",type:"checkbox",style:"margin:0 6px 0 0"});
  cgConsent.checked=!!c.consent_required;
  cgRow.appendChild(cgConsent);
  cgRow.appendChild(El("span",null,"Ask visitors to accept before viewing"));
  cg.appendChild(cgRow);
  var cgOptions=[["none","No age gate"],["age_18","18+ only"],["age_21","21+ only"],["custom","Custom age requirement"]];
  var cgSel=El("select",{id:"mc-gate-age",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box;margin-bottom:6px"});
  cgOptions.forEach(function(o){cgSel.appendChild(El("option",{value:o[0]},o[1]));});
  cgSel.value=c.age_gate_type||"none";
  cg.appendChild(cgSel);
  cg.appendChild(El("input",{id:"mc-gate-msg",type:"text",value:c.age_gate_message||"",placeholder:"Message shown on the gate (optional)",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box;margin-bottom:6px"}));
  cg.appendChild(El("input",{id:"mc-gate-redirect",type:"text",value:c.consent_decline_redirect||"",placeholder:"Decline redirect URL (https://…)",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"}));
  cg.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"Visitors must accept (and confirm their age, when set) before your card is shown. A decline sends them to the redirect URL if you set an http(s) one."));
  var cgMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var cgBtn=El("button",{"class":"btn",type:"button",style:"margin-top:6px;font-size:11px;padding:5px 12px",onclick:function(){
    if(!gateOn){KCUP("Consent and age gates are a Suite/Agency feature. Upgrade to gate your card.");return;}
    var cid=mb_._cid;
    if(!cid){cgMsg.style.color="#dc2626";cgMsg.textContent="Save the card first.";return;}
    var gbody={
      consent_required:!!(($("mc-gate-consent")||{}).checked),
      age_gate_type:(($("mc-gate-age")||{}).value)||"none",
      age_gate_message:(($("mc-gate-msg")||{}).value)||"",
      consent_decline_redirect:(($("mc-gate-redirect")||{}).value)||""
    };
    cgBtn.disabled=true;cgMsg.style.color="#64748b";cgMsg.textContent="Saving...";
    api("/api/v1/kinetic/cards/"+cid+"/gating",{method:"PUT",body:JSON.stringify(gbody)}).then(function(r){
      cgBtn.disabled=false;cgMsg.style.color="#16a34a";cgMsg.textContent="Gate saved ✓";
      if(r){c.consent_required=!!r.consent_required;c.age_gate_type=r.age_gate_type;
        c.age_gate_message=r.age_gate_message;c.consent_decline_redirect=r.consent_decline_redirect;}
    }).catch(function(e){
      if(e&&e.message==="upgrade_required")return;
      cgBtn.disabled=false;cgMsg.style.color="#dc2626";cgMsg.textContent=(e&&e.message)||"Could not save";
    });
  }},"Save Gate");
  cg.appendChild(El("div",{style:"margin-top:2px"},[cgBtn,cgMsg]));
  gateBox.appendChild(cg);
  if(!gateOn) gateBox.appendChild(El("span",{"class":"kc-lock kc-tpl-lock"},"\ud83d\udd12 PRO"));
  p0.appendChild(gateBox);

  // ── Cookie banner (kanban t_8ed82814) — per-card, NOT plan-gated (a consent banner is a
  //    compliance basic). A full-width bottom banner with Accept + Decline and a privacy link.
  //    Saved straight to the card (PUT /kinetic/cards/:id) with only the two keys, so the main
  //    Save never has to know about it. Prefilled from list_cards.
  var cbBox=El("div",{style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px"});
  cbBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Cookie banner"));
  var cbRow=El("label",{style:"font-size:10px;color:#475569;display:flex;align-items:center;margin-bottom:6px"});
  var cbOn=El("input",{id:"mc-cookie-on",type:"checkbox",style:"margin:0 6px 0 0"});
  cbOn.checked=!!c.cookie_banner_enabled;
  cbRow.appendChild(cbOn);
  cbRow.appendChild(El("span",null,"Show a cookie banner to visitors"));
  cbBox.appendChild(cbRow);
  cbBox.appendChild(El("input",{id:"mc-cookie-privacy",type:"text",value:c.cookie_banner_privacy_url||"",placeholder:"Privacy policy link (https://…, optional)",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"}));
  cbBox.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"A full-width banner at the bottom of the page with Accept and Decline. A visitor's choice is remembered for this page only. Leave the link blank to use your privacy policy."));
  var cbMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var cbBtn=El("button",{"class":"btn",type:"button",style:"margin-top:6px;font-size:11px;padding:5px 12px",onclick:function(){
    var cid=mb_._cid;
    if(!cid){cbMsg.style.color="#dc2626";cbMsg.textContent="Save the card first.";return;}
    var cbody={cookie_banner_enabled:!!(($("mc-cookie-on")||{}).checked),cookie_banner_privacy_url:(($("mc-cookie-privacy")||{}).value)||""};
    cbBtn.disabled=true;cbMsg.style.color="#64748b";cbMsg.textContent="Saving...";
    api("/api/v1/kinetic/cards/"+cid,{method:"PUT",body:JSON.stringify(cbody)}).then(function(r){
      cbBtn.disabled=false;cbMsg.style.color="#16a34a";cbMsg.textContent="Cookie banner saved \u2713";
      if(r){c.cookie_banner_enabled=!!cbody.cookie_banner_enabled;c.cookie_banner_privacy_url=cbody.cookie_banner_privacy_url||null;}
    }).catch(function(e){
      cbBtn.disabled=false;cbMsg.style.color="#dc2626";cbMsg.textContent=(e&&e.message)||"Could not save";
    });
  }},"Save");
  cbBox.appendChild(El("div",{style:"margin-top:2px"},[cbBtn,cbMsg]));
  p0.appendChild(cbBox);

  // ── Accessibility: ADASwift toolbar + WCAG badge (2026-12-30) — per page, opt-in. Saved with
  //    the two keys only (PUT /kinetic/cards/:id), like the cookie banner above. Saving asks
  //    ADASwift for a fresh scan of the page; the badge only shows while the latest scan is
  //    finished with zero findings.
  var adaBox=El("div",{style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px"});
  adaBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Accessibility (ADASwift)"));
  var adaTbRow=El("label",{style:"font-size:10px;color:#475569;display:flex;align-items:center;margin-bottom:6px"});
  var adaTb=El("input",{id:"mc-ada-toolbar",type:"checkbox",style:"margin:0 6px 0 0"});
  adaTb.checked=!!c.ada_toolbar;
  adaTbRow.appendChild(adaTb);
  adaTbRow.appendChild(El("span",null,"Show the accessibility toolbar to visitors (contrast, text size, reading guide, text-to-speech)"));
  adaBox.appendChild(adaTbRow);
  var adaBgRow=El("label",{style:"font-size:10px;color:#475569;display:flex;align-items:center;margin-bottom:6px"});
  var adaBg=El("input",{id:"mc-ada-badge",type:"checkbox",style:"margin:0 6px 0 0"});
  adaBg.checked=!!c.ada_badge;
  adaBgRow.appendChild(adaBg);
  adaBgRow.appendChild(El("span",null,"Show the \u201cWCAG 2.1 AA Checked by ADASwift\u201d badge when this page passes the automated check"));
  adaBox.appendChild(adaBgRow);
  var adaStatus=El("p",{id:"mc-ada-status",style:"font-size:10px;color:#64748b;margin:0 0 6px;line-height:1.4"},"");
  function adaStatusText(scan){
    if(!scan||!scan.status) return "Accessibility check: not run yet \u2014 save the card to check this page.";
    if(scan.status==="queued"||scan.status==="running") return "Accessibility check: running\u2026 (this page is being scanned)";
    if(scan.status==="done"){
      var n=(typeof scan.violations==="number")?scan.violations:null;
      if(n===0) return "Accessibility check: passed \u2014 no WCAG 2.1 A/AA findings in the automated scan.";
      if(n===null) return "Accessibility check: finished.";
      var top="";
      if(scan.top_issues&&scan.top_issues.length){ top=" Worst: "+scan.top_issues.slice(0,3).map(function(x){return (x.help||x.rule)+" ("+x.count+")";}).join("; ")+"."; }
      return "Accessibility check: "+n+" finding"+(n===1?"":"s")+" to fix."+top;
    }
    return "Accessibility check failed: "+((scan&&scan.error)||"the scan could not be completed")+".";
  }
  // The ADASwift cross-sell line for a page that has findings: the exact rule and its own help
  // text in the status, plus a link to ADASwift (where the full scan and fix guidance live).
  function renderAdaStatus(scan){
    adaStatus.textContent=adaStatusText(scan);
    if(scan&&scan.status==="done"&&typeof scan.violations==="number"&&scan.violations>0){
      adaStatus.appendChild(document.createElement("br"));
      adaStatus.appendChild(El("a",{id:"mc-ada-ads",href:"https://adaswift.com/",target:"_blank",rel:"noopener",style:"color:#2563eb;text-decoration:underline"},"See the findings and how to fix them in ADASwift \u2192"));
    }
  }
  renderAdaStatus(c.ada_scan);
  adaBox.appendChild(adaStatus);
  adaBox.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:0 0 6px;line-height:1.4"},"Opt-in and per page. The badge shows only while the latest scan has no findings; the toolbar is ADASwift\u2019s visitor-side comfort layer \u2014 real compliance still comes from fixing the page."));
  var adaMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var adaBtn=El("button",{"class":"btn",type:"button",style:"margin-top:2px;font-size:11px;padding:5px 12px",onclick:function(){
    var cid=mb_._cid;
    if(!cid){adaMsg.style.color="#dc2626";adaMsg.textContent="Save the card first.";return;}
    var abody={ada_toolbar:!!(($("mc-ada-toolbar")||{}).checked),ada_badge:!!(($("mc-ada-badge")||{}).checked)};
    adaBtn.disabled=true;adaMsg.style.color="#64748b";adaMsg.textContent="Saving...";
    api("/api/v1/kinetic/cards/"+cid,{method:"PUT",body:JSON.stringify(abody)}).then(function(){
      adaBtn.disabled=false;adaMsg.style.color="#16a34a";adaMsg.textContent="Saved \u2713 \u2014 checking the page\u2026";
      c.ada_toolbar=!!abody.ada_toolbar;c.ada_badge=!!abody.ada_badge;
      var tries=0;
      var t=setInterval(function(){
        tries++;
        api("/api/v1/kinetic/cards").then(function(r){
          var found=((r&&r.cards)||[]).filter(function(x){return x.id===cid;})[0];
          if(found&&found.ada_scan){ c.ada_scan=found.ada_scan; renderAdaStatus(c.ada_scan);
            if(c.ada_scan.status!=="queued"&&c.ada_scan.status!=="running"){ clearInterval(t); adaMsg.textContent="Saved \u2713"; }
          }
        }).catch(function(){});
        if(tries>=12) clearInterval(t);
      },5000);
    }).catch(function(e){
      adaBtn.disabled=false;adaMsg.style.color="#dc2626";adaMsg.textContent=(e&&e.message)||"Could not save";
    });
  }},"Save");
  adaBox.appendChild(El("div",{style:"margin-top:2px"},[adaBtn,adaMsg]));
  p0.appendChild(adaBox);

  // ── CTA buttons — GET/POST /api/v1/kinetic/cards/:id/buttons, DELETE /kinetic/buttons/:id
  //    kanban t_4cc3f695: both handlers are real (kinetic_buttons table) and had no caller
  //    in any shipped shell, so the only way to get a button onto a card was SQL.
  var kcBtnBox=El("div",{style:"margin-top:10px;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px"});
  kcBtnBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"CTA buttons"));
  var kcBtnList=El("div",{id:"mc-btn-list",style:"font-size:12px;color:#64748b;margin-bottom:6px"});
  kcBtnBox.appendChild(kcBtnList);
  var kcBtnLabel=El("input",{id:"mc-btn-label",placeholder:"Label",style:"width:46%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box;margin-right:4px"});
  var kcBtnUrl=El("input",{id:"mc-btn-url",list:"fs-dest-list",placeholder:"Pick one of your pages, or paste any link",style:"width:46%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"});
  // THE DESTINATION PICKER (David 2026-12-11): one control that both lists the pages this account
  // already owns and accepts a pasted third-party link. A <datalist> does both - a <select> would need
  // an "Other..." branch and would still forbid typing. Options come from the two list endpoints the
  // console already calls; a failure here must never block typing a URL.
  var kcDests=document.createElement("datalist");kcDests.id="fs-dest-list";
  kcBtnBox.appendChild(kcDests);
  function kcLoadDests(){
    // ONE call to the server's own destination list (kanban t_e669b079). It answers only with THIS
    // account's pages, and every URL is built from the account's OWN address - the subdomain, or a
    // verified custom domain - never the shared host. Building the link here in the browser is what
    // put `app.funnelswift.net/<slug>` on buttons, an address that is every tenant's front door.
    api("/api/v1/kinetic/destinations").then(function(d){
      var list=(d&&d.destinations)||[];
      kcDests.innerHTML="";
      list.forEach(function(o){
        if(!o||!o.url)return;
        var opt=document.createElement("option");
        opt.value=o.url;
        // The kind and the path sit beside the name, so two similarly named pages are told apart.
        opt.label=(o.kind_label||"Page")+" \u00b7 "+(o.label||"")+" \u2014 "+(o.path||"");
        kcDests.appendChild(opt);
      });
    }).catch(function(){/* typing a link must still work */});
  }
  kcLoadDests();
  var kcBtnMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  function kcLoadButtons(){
    var cid=mb._cid;
    if(!cid){kcBtnList.textContent="Save the card first, then add buttons.";return;}
    api("/api/v1/kinetic/cards/"+cid+"/buttons").then(function(rows){
      rows=Array.isArray(rows)?rows:[];
      kcBtnList.innerHTML="";
      if(!rows.length){kcBtnList.textContent="No buttons yet.";return;}
      rows.forEach(function(b){
        var row=El("div",{style:"display:flex;align-items:center;gap:8px;padding:4px 0;border-bottom:1px solid #f1f5f9"});
        row.appendChild(El("span",{style:"flex:1"},(b.label||"(no label)")+" \u2192 "+(b.url||"")));
        var del=El("button",{"class":"btn btn-sm",type:"button"},"Delete");
        del.onclick=function(){
          if(!confirm("Delete button \""+(b.label||"")+"\"?"))return;
          api("/api/v1/kinetic/buttons/"+b.id,{method:"DELETE"}).then(function(){kcLoadButtons();})
            .catch(function(e){kcBtnMsg.style.color="#dc2626";kcBtnMsg.textContent=(e&&e.message)||"Delete failed";});
        };
        row.appendChild(del);
        kcBtnList.appendChild(row);
      });
    }).catch(function(e){kcBtnList.textContent=(e&&e.message)||"Could not load buttons";});
  }
  var kcBtnAdd=El("button",{"class":"btn",type:"button",style:"margin-top:6px;font-size:11px;padding:5px 12px"},"Add Button");
  kcBtnAdd.onclick=function(){
    var cid=mb._cid;
    if(!cid){kcBtnMsg.style.color="#dc2626";kcBtnMsg.textContent="Save the card first.";return;}
    var label=($("mc-btn-label")||{}).value||"", url=($("mc-btn-url")||{}).value||"";
    if(!label.trim()||!url.trim()){kcBtnMsg.style.color="#dc2626";kcBtnMsg.textContent="Label and URL are required.";return;}
    kcBtnMsg.style.color="#64748b";kcBtnMsg.textContent="Saving...";
    api("/api/v1/kinetic/cards/"+cid+"/buttons",{method:"POST",body:JSON.stringify({label:label.trim(),url:url.trim()})})
      .then(function(){
        kcBtnMsg.style.color="#16a34a";kcBtnMsg.textContent="Button added \u2713";
        if($("mc-btn-label"))$("mc-btn-label").value="";
        if($("mc-btn-url"))$("mc-btn-url").value="";
        kcLoadButtons();
      }).catch(function(e){kcBtnMsg.style.color="#dc2626";kcBtnMsg.textContent=(e&&e.message)||"Could not add button";});
  };
  kcBtnBox.appendChild(kcBtnLabel);
  kcBtnBox.appendChild(kcBtnUrl);
  kcBtnBox.appendChild(El("div",{style:"margin-top:2px"},[kcBtnAdd,kcBtnMsg]));
  kcLoadButtons();
  p0.appendChild(kcBtnBox);

  // ── "Claim reward" (IncentiveSwift) — ONE campaign, picked by the owner (David) ──
  // The public page shows ONE "Claim your reward" button that opens the ONE campaign picked here.
  // The visitor never chooses: the dropdown lists the workspace's IncentiveSwift campaigns when the
  // account is connected; a workspace with no connection sees "Connect IncentiveSwift first" plus the
  // free sign-up link. The browser never holds the IncentiveSwift bearer — the list comes from
  // FunnelSwift's own route (`/api/v1/incentiveswift/campaigns`), exactly like the Campaign links
  // screen, so a workspace that never connected sees the fix, never a dead empty list.
  var rwBox=El("div",{style:"margin-top:10px;padding:10px 12px;border:1px solid #e2e8f0;border-radius:8px;background:#f8fafc"});
  rwBox.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#334155;display:block;margin:0 0 4px"},"Claim reward"));
  rwBox.appendChild(El("p",{style:"font-size:10px;color:#64748b;margin:0 0 8px;line-height:1.4"},
    "One IncentiveSwift campaign visitors open from this card's \"Claim your reward\" button. Pick None to hide the button."));
  var rwWrap=El("div",{id:"mc-reward-wrap",style:"font-size:12px;color:#64748b"},"Loading…");
  rwBox.appendChild(rwWrap);
  p0.appendChild(rwBox);
  // The name of a picked campaign (slug -> name) for the save; the select's visible label may carry
  // a "(not active)" suffix, but the stored name must be the campaign's real name.
  window.__mcRewardNames=window.__mcRewardNames||{};
  (function loadReward(){
    var cur=(c&&c.reward_campaign_slug)||"";
    api("/api/v1/incentiveswift/campaigns").then(function(d){
      var camps=(d&&d.campaigns)||[];
      var sel=El("select",{id:"mc-reward",style:"width:100%;padding:7px 9px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;background:#fff;box-sizing:border-box"});
      sel.appendChild(El("option",{value:""},"None — hide the button"));
      camps.forEach(function(cam){
        var slug=(cam&&cam.slug)||"", name=(cam&&cam.name)||slug||"Untitled";
        if(!slug) return;
        var status=String((cam&&cam.status)||"").toLowerCase();
        var shown=name+(status==="ended"||status==="inactive"||status==="paused"?" (not active)":"");
        window.__mcRewardNames[slug]=name;
        sel.appendChild(El("option",{value:slug,selected:cur===slug?"selected":null},shown));
      });
      // A card already bound to a campaign the list no longer returns keeps a visible option so the
      // owner can still see — and clear — it instead of a silent drop.
      if(cur && !camps.some(function(x){return (x&&x.slug)===cur;})){
        window.__mcRewardNames[cur]=c.reward_campaign_name||cur;
        sel.appendChild(El("option",{value:cur,selected:"selected"},(c.reward_campaign_name||cur)+" (no longer listed)"));
      }
      rwWrap.innerHTML=""; rwWrap.appendChild(sel);
    }).catch(function(){
      rwWrap.innerHTML='<p style="margin:0 0 6px;line-height:1.4">Connect IncentiveSwift first, then pick which campaign this button opens.</p>'
        +'<a href="https://app.incentiveswift.com/signup.html" target="_blank" rel="noopener" style="color:#4f46e5;font-size:12px">Get a free IncentiveSwift account</a>';
    });
  })();
  left.appendChild(p0);

  // TAB 1: Look & Feel
  var p1=El("div",{"class":"mc-tab-pane",style:"display:none"});
  p1.appendChild(MF("Accent Color","mc-accent",c.accent_color||"#8b5cf6","","color"));
  p1.appendChild(MF("Background","mc-bg",c.bg_color||"#0f172a","","color"));
  p1.appendChild(MF("Text Color","mc-tc",c.text_color||"#ffffff","","color"));
  p1.appendChild(MF("Button BG","mc-bbg",c.button_bg_color||"#1e293b","","color"));
  p1.appendChild(MF("Button Text","mc-btc",c.button_text_color||"#ffffff","","color"));
  // ── COLOURS (David, 2026-12-30) ─────────────────────────────────────────────────────────────
  // Visible for EVERY account and ON by default (no enable switch). The brand palette fills every
  // colour on this card and can be saved for the whole workspace (tenant_settings brand_palette);
  // the two glows sit behind the card, the main button fades to the fade colour, panels/rows take
  // the outline colour, and the sliders set how solid panels are (40 see-through .. 100 solid)
  // and how strong their shadow is (0..100).
  var colBox=El("div",{id:"mc-colours",style:"margin-top:12px;padding:12px;border:1px solid #e2e8f0;border-radius:10px;background:#f8fafc"});
  colBox.appendChild(El("label",{style:"font-size:12px;font-weight:700;color:#334155;display:block;margin:0 0 2px"},"Colours"));
  colBox.appendChild(El("p",{style:"font-size:10px;color:#64748b;margin:0 0 8px;line-height:1.45"},
    "Your brand colours, two glows behind the card, where the main button fades to, the outline colour of panels and rows, and how solid and shadowed panels are. Saved with the card."));
  var palRow=El("div",{style:"display:flex;gap:6px"});
  [["mc-pal-1","Brand 1","#4f46e5"],["mc-pal-2","Brand 2","#0ea5e9"],["mc-pal-3","Brand 3","#0f172a"]].forEach(function(d){
    var w=El("div",{style:"flex:1;min-width:0"});
    w.appendChild(El("label",{style:"font-size:10px;color:#64748b;display:block;margin-bottom:2px"},d[1]));
    var inp=El("input",{type:"color",id:d[0],value:d[2],style:"width:100%;height:30px;padding:0;border:1px solid #e2e8f0;border-radius:6px;background:#fff;cursor:pointer"});
    w.appendChild(inp); palRow.appendChild(w);
  });
  colBox.appendChild(palRow);
  var palBtns=El("div",{style:"display:flex;gap:6px;margin-top:8px;flex-wrap:wrap"});
  palBtns.appendChild(El("button",{type:"button","class":"btn",style:"font-size:11px;padding:6px 10px",onclick:function(){ window.KCPaletteFill&&window.KCPaletteFill(); }},"Fill every part"));
  palBtns.appendChild(El("button",{type:"button","class":"btn",style:"font-size:11px;padding:6px 10px;background:#fff;color:#334155;border:1px solid #cbd5e1",onclick:function(){ window.KCPaletteSave&&window.KCPaletteSave(); }},"Use on all my cards"));
  colBox.appendChild(palBtns);
  var ignWrap=El("label",{style:"display:flex;align-items:center;gap:6px;font-size:11px;color:#475569;margin:8px 0 0;cursor:pointer"});
  var ignBox=El("input",{type:"checkbox",id:"mc-ignore-palette",checked:c.ignore_palette?"checked":null});
  ignWrap.appendChild(ignBox);
  ignWrap.appendChild(El("span",{},"This card uses its own colours (ignore my brand palette)"));
  colBox.appendChild(ignWrap);

  var depthRow=El("div",{style:"display:flex;gap:6px;margin-top:10px;flex-wrap:wrap"});
  function depthCol(id,label,val){
    var w=El("div",{style:"flex:1;min-width:92px"});
    w.appendChild(El("label",{style:"font-size:10px;color:#64748b;display:block;margin-bottom:2px"},label));
    w.appendChild(El("input",{type:"color",id:id,value:val,style:"width:100%;height:30px;padding:0;border:1px solid #e2e8f0;border-radius:6px;background:#fff;cursor:pointer"}));
    return w;
  }
  depthRow.appendChild(depthCol("mc-glow-a","Glow 1",c.glow_a||c.accent_color||"#8b5cf6"));
  depthRow.appendChild(depthCol("mc-glow-b","Glow 2",c.glow_b||c.accent_color||"#8b5cf6"));
  depthRow.appendChild(depthCol("mc-btn2","Button fade",c.button_2_color||c.accent_color||"#8b5cf6"));
  depthRow.appendChild(depthCol("mc-border","Outline",c.border_color||c.accent_color||"#8b5cf6"));
  colBox.appendChild(depthRow);

  function sliderRow(id,label,min,max,val){
    var w=El("div",{style:"margin-top:8px"});
    var lab=El("label",{style:"font-size:10px;color:#64748b;display:flex;justify-content:space-between;margin-bottom:2px"});
    var l1=El("span",{},label), l2=El("span",{id:id+"-val"},String(val)); lab.appendChild(l1); lab.appendChild(l2); w.appendChild(lab);
    var r=El("input",{type:"range",id:id,min:String(min),max:String(max),step:"1",value:String(val),style:"width:100%"});
    r.addEventListener("input",function(){ l2.textContent=r.value; if(window.updatePreview) window.updatePreview(); if(window.KCContrast) window.KCContrast(); });
    w.appendChild(r);
    return w;
  }
  colBox.appendChild(sliderRow("mc-panel","Panel see-through \u2192 solid (40 see-through, 100 solid)",40,100,(c.panel_opacity==null?84:c.panel_opacity)));
  colBox.appendChild(sliderRow("mc-shadow","Shadow strength",0,100,(c.shadow==null?60:c.shadow)));
  p1.appendChild(colBox);
  // Load the workspace brand palette (saved once, applied to cards that do not opt out).
  api("/api/v1/kinetic/brand-palette").then(function(r){
    var p=(r&&r.palette)||[];
    if(p[0]&&$("mc-pal-1")) $("mc-pal-1").value=p[0];
    if(p[1]&&$("mc-pal-2")) $("mc-pal-2").value=p[1];
    if(p[2]&&$("mc-pal-3")) $("mc-pal-3").value=p[2];
  }).catch(function(){});
  // ── Colour-scheme model (David 2026-12-05): pick ONE base colour, derive a monochromatic or
  // analogous ramp across the five colour fields; a hand edit to any field AFTER that is an
  // override and wins. `scheme` + `base_color` are stored so the choice round-trips. ──
  var schemeSec=El("div",{style:"margin-top:6px"});
  var schemeSel=El("select",{id:"mc-scheme"});
  [["","None (hand-picked)"],["monochromatic","Monochromatic — one hue, stepped lightness"],["analogous","Analogous — neighbouring hues"]].forEach(function(o){
    schemeSel.appendChild(El("option",{value:o[0],selected:(c.scheme||"")===o[0]?"selected":null},o[1]));
  });
  schemeSec.appendChild(ff("Scheme",schemeSel));
  var schemeRow=El("div",{style:"display:flex;gap:6px;align-items:flex-end;margin-top:6px"});
  var baseFld=MF("Base Colour","mc-base",c.base_color||"#6366f1","","color");
  baseFld.style.flex="1";
  schemeRow.appendChild(baseFld);
  schemeRow.appendChild(El("button",{type:"button","class":"btn",style:"font-size:11px;padding:6px 10px;flex-shrink:0",onclick:function(){window.KCApplyScheme&&window.KCApplyScheme();}},"Apply scheme"));
  schemeSec.appendChild(schemeRow);
  schemeSec.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"Apply generates the five colours above from the base colour. Change any field afterwards to override it."));
  p1.appendChild(schemeSec);

  // ── Gradient (blended background, two stops) ──
  var gradSec=El("div",{style:"margin-top:12px"});
  gradSec.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Background Gradient"));
  var gradSel=El("select",{id:"mc-grad-type"});
  [["","None"],["linear","Linear"],["radial","Radial"]].forEach(function(o){
    gradSel.appendChild(El("option",{value:o[0],selected:(c.gradient_type||"")===o[0]?"selected":null},o[1]));
  });
  gradSec.appendChild(ff("Shape",gradSel));
  var gradRow=El("div",{style:"display:flex;gap:6px;margin-top:6px"});
  var gf=MF("From","mc-grad-from",c.gradient_from||"","","color"); gf.style.flex="1"; gradRow.appendChild(gf);
  var gt=MF("To","mc-grad-to",c.gradient_to||"","","color"); gt.style.flex="1"; gradRow.appendChild(gt);
  gradSec.appendChild(gradRow);
  p1.appendChild(gradSec);

  // ── Pattern / texture (one curated, low-opacity surface treatment) ──
  var patSec=El("div",{style:"margin-top:12px"});
  patSec.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Pattern / Texture"));
  var patSel=El("select",{id:"mc-pattern"});
  [["","None"],["dots","Dots"],["grid","Grid"],["diagonal","Diagonal lines"],["crosshatch","Crosshatch"],["noise","Grain (noise)"]].forEach(function(o){
    patSel.appendChild(El("option",{value:o[0],selected:(c.pattern||"")===o[0]?"selected":null},o[1]));
  });
  patSec.appendChild(patSel);
  patSec.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"Patterns stay faint so they never fight your text."));
  p1.appendChild(patSec);

  // ── Motion (kanban t_c0327f61) ───────────────────────────────────────────────────────────────
  // How much movement the public page makes. `subtle` is the DEFAULT and renders exactly the page
  // every card already served, so an owner who never touches this sees no change. A visitor whose
  // device asks for reduced motion always gets the still page, whatever is chosen here — that is an
  // accessibility guarantee, not a fourth option.
  var motSec=El("div",{style:"margin-top:12px"});
  var motSel=El("select",{id:"mc-motion"});
  [["off","Off — a still page"],
   ["subtle","Subtle — a gentle fade-in (default)"],
   ["lively","Lively — subtle plus a slow drifting glow"]].forEach(function(o){
    motSel.appendChild(El("option",{value:o[0],selected:((c.motion||"subtle")===o[0])?"selected":null},o[1]));
  });
  motSec.appendChild(ff("Motion",motSel));
  motSec.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"Visitors whose device asks for less motion always get a still page, whatever you choose."));
  p1.appendChild(motSec);

  // ── Live readability guard (mirrors the server's refusal) ──
  var cw=El("div",{id:"mc-contrast",style:"font-size:10px;line-height:1.4;margin-top:8px;color:#94a3b8"});
  p1.appendChild(cw);

  setTimeout(function(){ if(window.KCScheme) window.KCScheme(); },0);
  // Theme presets
  var themeDiv=El("div",{style:"margin-top:8px"});
  themeDiv.appendChild(El("label",{style:"font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Theme Presets"));
  var tg=El("div",{style:"display:grid;grid-template-columns:repeat(3,1fr);gap:6px"});
  KCB.themes.forEach(function(th){
    var isActive=false;
    var thLocked=KCPremium(th);
    var thBtn=El("div",{className:"mc-theme-btn"+(thLocked?" kc-locked":""),style:"position:relative;padding:6px;border-radius:8px;cursor:pointer;text-align:center;border:2px solid #e2e8f0;font-size:9px;transition:all .15s",onclick:function(){
      // A locked theme is visible but never applied — it opens the upgrade prompt instead.
      if(thLocked){KCUP("The \u201c"+X(th.name||"")+"\u201d theme is a premium theme. Upgrade to unlock it.");return;}
      if(th.colors){
        // Use the gradient as a background style token
        var bk=th.colors.background||th.gradient||"#0f172a";
        var ac=th.colors.accent||th.primary||"#4f46e5";
        var tx=th.colors.text||"#ffffff";
        var bb=th.colors.button_bg||"rgba(255,255,255,0.15)";
        var bt=th.colors.button_text||"#ffffff";
        $("mc-bg").value=th.bg_color||th.colors.background||"#0f172a";
        $("mc-accent").value=ac;
        $("mc-tc").value=tx;
        $("mc-bbg").value=bb;
        $("mc-btc").value=bt;
        // Store the full gradient separately
        mb.setAttribute("data-theme-gradient",bk);
        updatePreview();
      }
      document.querySelectorAll(".mc-theme-btn").forEach(function(el){el.style.borderColor="#e2e8f0";el.style.boxShadow="";});
      thBtn.style.borderColor="#4f46e5";
      thBtn.style.boxShadow="0 0 0 3px rgba(99,102,241,0.15)";
    }});
    var bgStr=th.colors?th.colors.background:(th.gradient||"linear-gradient(135deg,#000,#fff)");
    var btm=th.colors?th.colors.accent:(th.accent||"#fff");
    thBtn.innerHTML='<div style="height:24px;border-radius:4px;margin-bottom:4px;background:'+bgStr+';box-shadow:inset 0 0 0 1px rgba(255,255,255,0.1)"></div><span style="font-size:9px;color:#475569;font-weight:600">'+X(th.name||"")+'</span>';
    if(thLocked) thBtn.appendChild(El("span",{"class":"kc-lock kc-tpl-lock"},"\ud83d\udd12 PRO"));
    tg.appendChild(thBtn);
  });
  themeDiv.appendChild(tg);
  p1.appendChild(themeDiv);
  left.appendChild(p1);

  // TAB 2: Social
  var p2=El("div",{"class":"mc-tab-pane",style:"display:none"});
  p2.appendChild(MF("LinkedIn","mc-linkedin",c.linkedin_url||"","https://linkedin.com/in/..."));
  p2.appendChild(MF("Twitter/X","mc-twitter",c.twitter_url||"","https://twitter.com/..."));
  p2.appendChild(MF("Instagram","mc-instagram",c.instagram_url||"","https://instagram.com/..."));
  p2.appendChild(MF("TikTok","mc-tiktok",c.tiktok_url||"","https://tiktok.com/@..."));
  p2.appendChild(MF("YouTube","mc-youtube",c.youtube_url||"","https://youtube.com/@..."));
  p2.appendChild(MF("Facebook","mc-facebook",c.facebook_url||"","https://facebook.com/..."));
  left.appendChild(p2);

  // TAB 3: Media
  var p3=El("div",{"class":"mc-tab-pane",style:"display:none"});
  p3.appendChild(MF("Avatar/Logo URL","mc-avatar",c.avatar_url||c.logo_url||"","https://..."));
  var vp=El("select",{id:"mc-vp"});
  videoProviders(c.video_provider).forEach(function(o){
    vp.appendChild(El("option",{value:o.v,selected:(c.video_provider||"")===o.v?"selected":null},o.l));
  });
  p3.appendChild(ff("Video Provider",vp));
  p3.appendChild(MF("Video ID/URL","mc-vid",c.video_id||"","Video ID or URL"));
  left.appendChild(p3);

  // TAB 4: Blocks — author the card's layout_blocks (see the block comment above `mcBlocks`).
  var p4=El("div",{"class":"mc-tab-pane",style:"display:none"});
  p4.appendChild(El("p",{style:"font-size:10px;color:#64748b;margin:0 0 8px;line-height:1.4"},"Your card's own content blocks, in the order they appear on the public page. Move a block with \u2630 (drag) or the arrows \u2014 both work on a phone. Blocks are saved with the card; anything this editor has no fields for is kept exactly as stored."));
  p4.appendChild(El("div",{id:"mc-blk-list",style:"margin-bottom:8px"}));
  var mcAddSel=El("select",{id:"mc-blk-new",style:"width:100%;min-height:36px;padding:4px 6px;font-size:11px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box;margin-bottom:4px"});
  mcFillTypeSelect(mcAddSel,"hero");
  p4.appendChild(mcAddSel);
  var mcAddMsg=El("span",{style:"font-size:10px;margin-left:8px;color:#64748b"});
  var mcAddBtn=El("button",{"class":"btn",type:"button",style:"font-size:11px;padding:7px 14px;min-height:40px"},"Add element");
  mcAddBtn.onclick=function(){
    var t=(($("mc-blk-new")||{}).value)||"hero";
    var seed=mcSeedBlock(t);
    mcBlocks.push(seed);
    mcAddMsg.style.color="#16a34a"; mcAddMsg.textContent="Block added — Save to publish it.";
    mcBlocksChanged();
  };
  p4.appendChild(El("div",{style:"margin-top:2px"},[mcAddBtn,mcAddMsg]));
  p4.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:6px 0 0;line-height:1.4"},"Tip: a Lead Form block captures submissions on the card itself; the QR Code block takes a URL to a QR image — press QR on a card, then paste that image link here."));
  // → POST /api/v1/kinetic/preview-blocks : the served renderer, on the UNSAVED blocks.
  function mcPreviewBlocks(){
    var box=$("mc-blk-preview"); if(!box) return;
    if(!mcBlocks.length){ box.innerHTML='<p style="font-size:11px;color:#94a3b8;padding:8px;margin:0">No blocks yet — the page shows only your title, bio, avatar and CTA.</p>'; return; }
    var body={blocks:mcBlocks,accent:getVal("mc-accent")||"#4f46e5"};
    if(mb._cid) body.card_id=mb._cid;
    var sl=(getVal("mc-slug")||mb._slug_orig||"").trim();
    if(sl) body.slug=sl;
    api("/api/v1/kinetic/preview-blocks",{method:"POST",body:JSON.stringify(body)}).then(function(r){
      var old=$("mc-blk-css"); if(old&&old.parentNode) old.parentNode.removeChild(old);
      var st=document.createElement("style"); st.id="mc-blk-css"; st.textContent=(r&&r.css)||"";
      document.head.appendChild(st);
      box.innerHTML=(r&&r.html)?r.html:'<p style="font-size:11px;color:#94a3b8;padding:8px;margin:0">These blocks render nothing on the public page yet (a block with no renderer, or empty values).</p>';
    }).catch(function(e){ box.innerHTML='<p style="font-size:11px;color:#dc2626;padding:8px;margin:0">Preview failed: '+X((e&&e.message)||"")+'</p>'; });
  }
  left.appendChild(p4);
  // ── SEARCH TAB — per-page SEO (kanban t_c2b6713d) ──────────────────────────
  // The page's OWN search title / description / address / share image / noindex / keywords. Every
  // field is per page and never changes another page; an empty field falls back to the page's own
  // content at render, so an untouched page still ships real tags.
  var p5=El("div",{class:"mc-tab-pane",style:"display:none"});
  p5.appendChild(El("p",{style:"font-size:10px;color:#64748b;margin:0 0 10px;line-height:1.4"},
    "What a search result and a share preview say for THIS page only. Leave a field empty and it falls back to the page's own title, the photo on your page, your profile picture, then your logo \u2014 and when none of those is set, to a preview picture made from this page's own title and colours. A shared link always shows YOUR page, never ours."));

  var seoTtl=MF("Search title","mc-seo-title",c.seo_title||"","The page's title in a search result");
  var seoTtlCnt=El("span",{id:"mc-seo-title-cnt",style:"font-size:10px;color:#94a3b8;float:right"});
  seoTtl.appendChild(seoTtlCnt);
  p5.appendChild(seoTtl);
  var seoDesc=MF("Search description","mc-seo-desc",c.seo_description||"","155\u2013160 characters \u2014 the grey lines under a result","textarea");
  var seoDescCnt=El("span",{id:"mc-seo-desc-cnt",style:"font-size:10px;color:#94a3b8;float:right"});
  seoDesc.appendChild(seoDescCnt);
  p5.appendChild(seoDesc);
  p5.appendChild(El("div",{id:"mc-seo-preview",style:"border:1px solid #e2e8f0;border-radius:8px;padding:10px;background:#fff;margin:0 0 4px"}));
  p5.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:0 0 10px"},"How it reads in a search result."));
  // Duplicate + length warnings
  p5.appendChild(El("p",{id:"mc-seo-warn",style:"font-size:11px;color:#b45309;margin:0 0 10px;line-height:1.4"}));

  // Page address — surfaced with its own availability check (address and SEO belong together).
  var seoAddrWrap=MF("Page address","mc-seo-slug",c.slug||"","my-page");
  var seoAddrInput=seoAddrWrap.querySelector("input");
  var seoAddrHint=El("p",{id:"mc-seo-addr-hint",style:"font-size:11px;color:#94a3b8;margin:4px 0 0"});
  seoAddrWrap.appendChild(seoAddrHint);
  p5.appendChild(seoAddrWrap);

  // Share image (og:image) — upload OR paste a URL; empty falls back to page image -> logo -> default.
  p5.appendChild(MF("Share image","mc-seo-image",c.seo_image||"","Upload, or paste an image URL"));
  var seoImgRow=El("div",{style:"display:flex;gap:8px;align-items:center;margin:-6px 0 12px"});
  var seoImgBtn=El("button",{class:"btn btn-o",type:"button",style:"font-size:11px"},"Upload image");
  var seoImgFile=El("input",{type:"file",accept:"image/png,image/jpeg,image/gif,image/webp",style:"display:none"});
  var seoImgNote=El("span",{id:"mc-seo-image-note",style:"font-size:10px;color:#94a3b8"});
  seoImgRow.appendChild(seoImgBtn); seoImgRow.appendChild(seoImgFile); seoImgRow.appendChild(seoImgNote);
  p5.appendChild(seoImgRow);
  // What the Share image is FOR, in the owner's words (David, 2026-12-30): the picture that shows
  // when this link is shared — and it always wins over everything the page would use instead.
  p5.appendChild(El("p",{id:"mc-seo-image-hint",style:"font-size:10px;color:#64748b;margin:-8px 0 12px;line-height:1.4"},
    "Used when this link is shared \u2014 in Facebook, X, iMessage, WhatsApp and LinkedIn previews. This picture always wins. Leave it empty and the preview shows the photo on your page, then your profile picture, then your logo, then an automatic picture of this page made from its title and colours."));

  // Hide from search (noindex) — one switch; a gated page defaults ON.
  var seoNoi=El("div",{style:"margin:2px 0 10px"});
  var seoNoiCb=El("input",{type:"checkbox",id:"mc-seo-noindex",checked:(c.seo_noindex||c.consent_required||(c.age_gate_type&&c.age_gate_type!=="none"))?"checked":null});
  var seoNoiLabel=El("label",{style:"font-size:12px;color:#475569;font-weight:600;cursor:pointer"});
  seoNoiLabel.appendChild(seoNoiCb);
  seoNoiLabel.appendChild(document.createTextNode(" Hide this page from search engines"));
  seoNoi.appendChild(seoNoiLabel);
  seoNoi.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;margin:2px 0 0"},"Adds a robots noindex tag and removes the page from your sitemap. A password- or age-gated page is always hidden."));
  p5.appendChild(seoNoi);

  // Optional, low-weight keywords.
  p5.appendChild(MF("Keywords (optional)","mc-seo-keywords",c.seo_keywords||"","Comma-separated \u2014 low weight, never stuffed"));
  left.appendChild(p5);

  // ── Search tab wiring ──
  function seoPaint(){
    var t=getVal("mc-seo-title").trim();
    var d=getVal("mc-seo-desc").trim();
    var s=normSlug(getVal("mc-slug"));
    var fallbackTitle=(getVal("mc-title")||"").trim()||"Untitled";
    var fallbackDesc=((getVal("mc-bio")||"").split(/\n+/)[0]||"").trim();
    seoTtlCnt.textContent=(t.length)+"/60"+(t.length>60?" \u2014 too long":"");
    seoDescCnt.textContent=(d.length)+"/160"+(d.length>160?" \u2014 too long":"");
    seoTtlCnt.style.color=t.length>60?"#b45309":"#94a3b8";
    seoDescCnt.style.color=d.length>160?"#b45309":"#94a3b8";
    var url=(seoAddrInput?normSlug(seoAddrInput.value):s)||"your-page";
    $("mc-seo-preview").innerHTML=
      '<div style="font-family:Arial,sans-serif">'
      +'<div style="color:#1a0dab;font-size:14px;text-decoration:underline;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">'+X(t||fallbackTitle)+'</div>'
      +'<div style="color:#006621;font-size:12px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">'+X(slugBase+url)+'</div>'
      +'<div style="color:#545454;font-size:12px">'+X(d||fallbackDesc)+'</div>'
      +'</div>';
  }
  function seoWarn(){ $("mc-seo-warn").textContent=""; seoDupCheck(); }
  $("mc-seo-title").addEventListener("input",function(){seoPaint();seoWarn();});
  $("mc-seo-desc").addEventListener("input",seoPaint);
  $("mc-slug").addEventListener("input",seoPaint);

  // Address availability — the SAME normalisation the save uses, live as it is typed.
  var seoAvailTimer=null;
  function seoAddrPaint(){
    var v=normSlug(seoAddrInput.value);
    seoAddrHint.innerHTML = v.length>=3
      ? ('Published at <b>'+X(slugBase+v)+'</b>')
      : 'An address needs at least three letters or numbers.';
    seoPaint();
    if(seoAvailTimer) clearTimeout(seoAvailTimer);
    seoAvailTimer=setTimeout(function(){
      var q="/api/v1/kinetic/cards/availability?slug="+encodeURIComponent(v)+(window.__mcCardId?"&id="+encodeURIComponent(window.__mcCardId):"");
      api(q).then(function(r){
        seoAddrHint.innerHTML = r.available
          ? ('\u2713 Available \u2014 <b>'+X(slugBase+(r.slug||v))+'</b>')
          : ('\u2717 '+(X(r.reason||"That address is taken.")));
        seoAddrHint.style.color=r.available?"#059669":"#b45309";
      }).catch(function(){});
    },350);
  }
  seoAddrInput.addEventListener("input",function(){ $("mc-slug").value=this.value; seoAddrPaint(); });
  seoAddrPaint();

  // Duplicate-title warning — the commonest self-inflicted SEO wound (same title on two pages).
  var seoDupTimer=null, seoCardsCache=null, seoCardsLoading=false;
  function seoDupCheck(){
    if(seoDupTimer) clearTimeout(seoDupTimer);
    seoDupTimer=setTimeout(function(){
      var mine=((getVal("mc-seo-title")||"").trim()||(getVal("mc-title")||"").trim()||"").toLowerCase();
      if(!mine){ $("mc-seo-warn").textContent=""; return; }
      function judge(list){
        var dup=null;
        (list||[]).forEach(function(o){
          if(!dup && o && o.id!==window.__mcCardId){
            var eff=((o.seo_title||o.title)||"").toLowerCase();
            if(eff===mine) dup=o;
          }
        });
        $("mc-seo-warn").textContent = dup
          ? ("\u26a0 Another page (\""+dup.title+"\") already uses this search title. Duplicate titles split your ranking \u2014 make this one specific.")
          : "";
      }
      if(seoCardsCache){ judge(seoCardsCache); return; }
      if(seoCardsLoading) return;
      seoCardsLoading=true;
      api("/api/v1/kinetic/cards").then(function(r){ seoCardsCache=(r&&r.cards)||[]; seoCardsLoading=false; judge(seoCardsCache); }).catch(function(){seoCardsLoading=false;});
    },400);
  }
  seoDupCheck();

  // Share image upload — reuses the block-image store; the returned URL is the page's own picture.
  seoImgBtn.addEventListener("click",function(){ seoImgFile.click(); });
  seoImgFile.addEventListener("change",function(){
    var f=seoImgFile.files&&seoImgFile.files[0];
    if(!f) return;
    seoImgNote.textContent="Uploading\u2026";
    fetch("/api/v1/kinetic/block-images",{method:"POST",headers:{"Authorization":"Bearer "+T,"Content-Type":f.type||"application/octet-stream"},body:f})
      .then(function(r){ return r.ok?r.json():r.json().then(function(e){throw Error((e&&e.message)||("Upload failed ("+r.status+")"))}); })
      .then(function(r){ $("mc-seo-image").value=r.url||""; seoImgNote.textContent="\u2713 Image set"; })
      .catch(function(e){ seoImgNote.textContent=e.message||"Upload failed"; seoImgNote.style.color="#b91c1c"; });
  });

  // AFTER the append: mcRenderList looks the list up by id, and a node that is not in the document
  // yet is not found — rendering before the append left the tab blank until something else redrew it.
  mcRenderList();
  // The served palette (one source of truth with the renderer) replaces the fallback list as soon
  // as it arrives; mcPaletteApply re-fills the Add element picker and redraws the block list.
  api("/api/v1/kinetic/block-palette").then(mcPaletteApply).catch(function(){ /* fallback list stands */ });

  // Live Preview update function
  // Live Preview update function — 4-layer kinetic rendering
  function updatePreview(){
    var t=getVal("mc-title")||"Untitled";
    var bio=getVal("mc-bio")||"";
    var tag=getVal("mc-tagline")||"";
    var bg=getVal("mc-bg")||"#0f172a";
    var ac=getVal("mc-accent")||"#8b5cf6";
    var tc=getVal("mc-tc")||"#ffffff";
    var bbg=getVal("mc-bbg")||"#1e293b";
    var btc=getVal("mc-btc")||"#ffffff";
    // Colour controls (David, 2026-12-30): two glows, button fade, outline, panel see-through
    // (40..100) and shadow (0..100). The live preview draws them exactly like the public page.
    var glowA=getVal("mc-glow-a")||ac, glowB=getVal("mc-glow-b")||ac;
    var btn2=getVal("mc-btn2")||"";
    var borderC=getVal("mc-border")||"";
    var panelPct=parseInt(getVal("mc-panel"),10); if(isNaN(panelPct)) panelPct=84;
    var shadowPct=parseInt(getVal("mc-shadow"),10); if(isNaN(shadowPct)) shadowPct=60;
    var av=getVal("mc-avatar");
    // The archetype below matches the STORED value directly: `#mc-type` holds a canonical card type
    // from CARD_TYPES (t_747b4dd6), so no underscore→hyphen bridging happens here any more.
    var cardType=getVal("mc-type")||"default";
    var li=getVal("mc-linkedin"), tw=getVal("mc-twitter"), ig=getVal("mc-instagram");
    var tt=getVal("mc-tiktok"), yt=getVal("mc-youtube"), fb=getVal("mc-facebook");
    var socials=[];
    if(li) socials.push({icon:"in",label:"LinkedIn",color:"#0077B5"});
    if(tw) socials.push({icon:"𝕏",label:"X",color:"#000"});
    if(ig) socials.push({icon:"📷",label:"IG",color:"#E4405F"});
    if(tt) socials.push({icon:"♪",label:"TikTok",color:"#000"});
    if(yt) socials.push({icon:"▶",label:"YouTube",color:"#FF0000"});
    if(fb) socials.push({icon:"f",label:"Facebook",color:"#1877F2"});

    var pb=$("mc-preview");
    pb.style.background="";
    pb.style.color=tc;
    pb.style.padding="0";
    pb.style.borderRadius="12px";
    pb.style.overflow="hidden";
    pb.style.minHeight="380px";

    // === LAYER 1: Background Canvas ===
    var gradBg=bg;
    var gType=getVal("mc-grad-type")||"";
    var gFrom=getVal("mc-grad-from")||"";
    var gTo=getVal("mc-grad-to")||"";
    if(gType && gFrom && gTo){
      gradBg=(gType==="radial"
        ? "radial-gradient(circle at 50% 0%, "+gFrom+" 0%, "+gTo+" 100%)"
        : "linear-gradient(135deg, "+gFrom+" 0%, "+gTo+" 100%)");
    }else if(ac && ac !== bg){
      gradBg="linear-gradient(135deg, "+bg+" 0%, "+ac+" 80%)";
    }
    
    var h='';
    // Background with noise overlay for depth
    h+='<div style="position:relative;min-height:380px;display:flex;flex-direction:column;justify-content:center;align-items:center;padding:36px 24px;';

    // Choose background based on card type archetype (canonical ids from CARD_TYPES, t_747b4dd6)
    if(cardType.indexOf("business_card")>=0){
      h+='background:radial-gradient(circle at 50% 25%, '+ac+'33 0%, '+bg+' 70%);';
    }else if(cardType.indexOf("funnel")>=0){
      h+='background:'+gradBg+';';
      h+='box-shadow:inset 0 0 80px rgba(0,0,0,0.4);';
    }else if(cardType.indexOf("hero")>=0){
      h+='background:radial-gradient(ellipse at top, '+ac+'44 0%, '+bg+' 60%);';
    }else{
      h+='background:'+gradBg+';';
    }
    
    // === LAYER 2: Kinetic effects — noise + glow ===
    h+='background-image:url(\'data:image/svg+xml,%3Csvg viewBox=%220 0 200 200%22 xmlns=%22http://www.w3.org/2000/svg%22%3E%3Cfilter id=%22n%22%3E%3CfeTurbulence type=%22fractalNoise%22 baseFrequency=%220.7%22 numOctaves=%223%22 stitchTiles=%22stitch%22/%3E%3C/filter%3E%3Crect width=%22100%25%22 height=%22100%25%22 filter=%22url(%23n)%22 opacity=%220.04%22/%3E%3C/svg%3E\')';
    h+='">';
    
    // Two glows behind the card, at contrast-safe strength (text over the glow stays 4.5:1):
    // 26% on dark pages, 10% on light ones, lowered until the text still reads.
    var gp=(kcLum(bg)||0)>0.5?10:26;
    while(gp>0 && kcContrast(tc,kcMixHex(bg,glowA,gp/100))<4.5) gp-=2;
    var gp2=Math.round(gp*0.8);
    h+='<div style="position:absolute;inset:0;border-radius:12px;pointer-events:none;background:radial-gradient(circle at 30% 35%,'+glowA+kcAlpha(gp)+' 0%,transparent 62%),radial-gradient(circle at 72% 68%,'+glowB+kcAlpha(gp2)+' 0%,transparent 60%)"></div>';

    // Pattern overlay (one curated, low-opacity texture)
    var pat=getVal("mc-pattern")||"";
    var PATS={
      dots:"url(\"data:image/svg+xml,%3Csvg width='20' height='20' xmlns='http://www.w3.org/2000/svg'%3E%3Ccircle cx='3' cy='3' r='1.2' fill='white'/%3E%3C/svg%3E\")",
      grid:"url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M24 0H0V24' fill='none' stroke='white' stroke-width='0.6'/%3E%3C/svg%3E\")",
      diagonal:"url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M-1 1l2-2M0 24L24 0M23 25l2-2' stroke='white' stroke-width='0.7'/%3E%3C/svg%3E\")",
      crosshatch:"url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M24 0H0V24M0 0L24 24M0 24L24 0' fill='none' stroke='white' stroke-width='0.5'/%3E%3C/svg%3E\")",
      noise:"url(\"data:image/svg+xml,%3Csvg viewBox='0 0 256 256' xmlns='http://www.w3.org/2000/svg'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.8' numOctaves='4' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E\")"
    };
    var PATO={dots:".08",grid:".06",diagonal:".07",crosshatch:".06",noise:".05"};
    if(pat && PATS[pat]){
      h+='<div style="position:absolute;inset:0;opacity:'+PATO[pat]+';background-image:'+PATS[pat]+';background-size:24px 24px;pointer-events:none;z-index:0"></div>';
    }

    // === LAYER 3: Structured Content (archetype-driven) ===
    h+='<div style="position:relative;z-index:2;width:100%;max-width:320px;text-align:center">';

    if(av && av.trim()){
      h+='<img src="'+X(av)+'" alt="The picture on your card" style="width:72px;height:72px;border-radius:50%;object-fit:cover;margin:0 auto 16px;display:block;box-shadow:0 0 0 3px '+ac+', 0 0 20px '+ac+'44;animation:pulse-glow 2s ease-in-out infinite" onerror="this.style.display=\'none\'">';
    }else{
      // Avatar placeholder with gradient circle
      h+='<div style="width:72px;height:72px;border-radius:50%;margin:0 auto 16px;display:flex;align-items:center;justify-content:center;background:'+ac+';box-shadow:0 0 0 3px '+ac+', 0 0 20px '+ac+'44;font-size:28px;font-weight:800;color:'+tc+'">'+t[0].toUpperCase()+'</div>';
    }

    h+='<h2 style="font-size:22px;font-weight:800;margin:0 0 4px;color:'+tc+';text-shadow:0 2px 8px rgba(0,0,0,0.3)">'+X(t)+'</h2>';
    if(tag) h+='<p style="font-size:13px;color:'+ac+';margin:0 0 16px;font-weight:600;letter-spacing:0.5px">'+X(tag)+'</p>';
    // The bio sits in a panel, so the outline colour, the see-through slider and the shadow
    // slider are all visible in the preview.
    if(bio){
      var pA=(panelPct>=100)?null:Math.max(1,(panelPct*12/84)).toFixed(1);
      var pBg=(panelPct>=100)?kcMixHex(bg,ac,0.14):("color-mix(in srgb, "+ac+" "+pA+"%, transparent)");
      var pBd=borderC||ac;
      var pSh=(shadowPct<=0)?"none":("0 16px 32px -18px rgba(0,0,0,"+(shadowPct/100).toFixed(2)+")");
      h+='<div style="margin:0 0 20px;padding:10px 12px;border-radius:12px;border:1px solid '+pBd+';background:'+pBg+';box-shadow:'+pSh+'"><p style="font-size:13px;line-height:1.6;margin:0;color:'+tc+';opacity:0.85">'+X(bio)+'</p></div>';
    }

    // === LAYER 4: Action / Interactive layer ===
    // Glassmorphic CTA button
    h+='<div style="margin-bottom:10px"><span style="display:inline-block;padding:12px 32px;background:'+(btn2?("linear-gradient(135deg,"+ac+" 0%,"+btn2+" 100%)"):ac)+';color:'+btc+';border-radius:12px;font-size:14px;font-weight:700;box-shadow:0 4px 15px '+ac+'44;transform:translateY(0);transition:all .2s">Contact Me</span></div>';

    // Socials — glass pills
    if(socials.length){
      h+='<div style="display:flex;justify-content:center;gap:8px;flex-wrap:wrap;margin-top:8px">';
      socials.forEach(function(s){
        h+='<span style="display:inline-flex;align-items:center;gap:4px;padding:6px 14px;background:rgba(255,255,255,0.1);-webkit-backdrop-filter:blur(8px);backdrop-filter:blur(8px);border:1px solid rgba(255,255,255,0.15);border-radius:20px;font-size:11px;color:'+tc+'">'+s.icon+' '+X(s.label)+'</span>';
      });
      h+='</div>';
    }

    h+='</div></div>';

    pb.innerHTML=h;

    // Inject animation keyframes if not already present
    if(!document.getElementById("kc-anim")){
      var style=document.createElement("style");style.id="kc-anim";
      style.textContent="@keyframes pulse-glow{0%,100%{box-shadow:0 0 0 3px "+ac+",0 0 20px "+ac+"44}50%{box-shadow:0 0 0 4px "+ac+",0 0 30px "+ac+"66}}";
      document.head.appendChild(style);
    }
    if(window.KCContrast) window.KCContrast();
  }
  window.updatePreview = updatePreview;

  // ── CUSTOM CODE TAB — header / footer / body embeds (kanban t_7c3a96d3) ──
  // Scripts ARE allowed (chatbot / ADA widgets are <script> tags). The code is stored verbatim and
  // renders ONLY inside an isolated <iframe sandbox> on the card, and only when the plan grants
  // `custom_code` AND the workspace serves on a VERIFIED custom domain. A free plan sees the 🔒
  // treatment and cannot save code; a paid plan without a verified custom domain is told where the
  // code will (not) appear — the stored code is never dropped.
  var p6=El("div",{class:"mc-tab-pane",style:"display:none"});
  var codeOn=KCCode(), codeOnDomain=KCCustomDomain();
  var ccNotice=El("div",{style:"font-size:11px;line-height:1.5;border:1px solid #e2e8f0;border-radius:8px;padding:10px;margin:0 0 12px;background:#f8fafc;color:#475569"});
  ccNotice.innerHTML = codeOn
    ? 'Scripts are allowed. Paste a chatbot or ADA widget <code>&lt;script&gt;</code> tag and it runs inside an isolated sandbox on this card — it cannot reach the rest of the page.'
    : '<span style="font-weight:700;color:#4f46e5">🔒 PRO</span> Custom code is a paid feature. It lets you drop your own header, footer and body code (a chatbot or ADA widget) into this card.';
  p6.appendChild(ccNotice);
  if(codeOn && !codeOnDomain){
    p6.appendChild(El("p",{style:"font-size:11px;color:#b45309;line-height:1.4;margin:0 0 12px;border:1px solid #fde68a;border-radius:8px;padding:8px;background:#fffbeb"},
      "Custom code only appears on your custom domain. This workspace has no verified custom domain yet, so the code is stored but hidden on the subdomain until you connect and verify one."));
  }
  var ccHdr=MF("Header code","mc-header-code",c.header_code||"","Paste HTML or a <script> tag shown at the top of the page","textarea");
  var ccFtr=MF("Footer code","mc-footer-code",c.footer_code||"","Paste HTML or a <script> tag shown at the bottom of the page","textarea");
  var ccBdy=MF("Body code","mc-body-code",c.body_code||"","Paste HTML or a <script> tag shown around your content","textarea");
  if(!codeOn){
    [ccHdr,ccFtr,ccBdy].forEach(function(f){
      var ta=f.querySelector("textarea"); if(ta){ ta.disabled=true; ta.style.background="#f1f5f9"; }
    });
  }
  p6.appendChild(ccHdr); p6.appendChild(ccBdy); p6.appendChild(ccFtr);
  p6.appendChild(El("p",{style:"font-size:10px;color:#94a3b8;line-height:1.4;margin:6px 0 0"},
    "Header and footer sit at the top and bottom of the card; body code sits around your content. Each runs in its own sandbox, so a script can't touch the rest of the page."));
  left.appendChild(p6);

  // Bind all inputs to updatePreview
  setTimeout(function(){
    document.querySelectorAll("#mb input, #mb textarea, #mb select").forEach(function(el){
      el.addEventListener("input", updatePreview);
      el.addEventListener("change", updatePreview);
    });
    updatePreview();
    // The block preview is rendered by the SERVER (same function as the public page), so it is
    // asked for once the modal is up rather than drawn client-side.
    mcPreviewBlocks();
  }, 100);

  // Footer
  $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:function(){document.querySelector(".modal").style.width="600px";C();}},"Cancel"));
  $("mf").appendChild(El("button",{"class":"btn",onclick:function(){SC2(mb._cid);}},(card?"Save":"Create")));
}

// Helper: create labeled form field
function MF(label, id, value, placeholder, type){
  var d=El("div",{"class":"fld"});
  d.appendChild(El("label",null,label));
  if(type==="textarea"){
    var ta=El("textarea",{id:id,rows:"3",placeholder:placeholder||""}); ta.textContent=value||"";
    d.appendChild(ta);
  }else if(type==="color"){
    d.appendChild(El("input",{id:id,type:"color",value:value||"#000000"}));
  }else if(type==="select"){
    // pass through — value is already a select element
    d.appendChild(value);
  }else{
    d.appendChild(El("input",{id:id,type:type||"text",value:value||"",placeholder:placeholder||""}));
  }
  return d;
}

function getVal(id){
  var el=$(id); return el?el.value:"";
}

/* ── Colour-scheme model helpers (David 2026-12-05) ─────────────────────────────
   The editor derives a whole palette from ONE base colour (monochromatic = one hue stepped in
   lightness; analogous = neighbouring hues), then writes the five resulting colours into the
   existing colour fields. The server stores them and re-checks readability; these helpers mirror
   the server's vocabulary and contrast guardrails so the customer sees the refusal before saving. */

function kcHexToHsl(hex){
  var h=String(hex||"").replace("#","");
  if(h.length===3) h=h[0]+h[0]+h[1]+h[1]+h[2]+h[2];
  if(h.length!==6) return [0,0,0.5];
  var r=parseInt(h.substr(0,2),16)/255, g=parseInt(h.substr(2,2),16)/255, b=parseInt(h.substr(4,2),16)/255;
  var max=Math.max(r,g,b), min=Math.min(r,g,b), l=(max+min)/2, d=max-min;
  if(d===0) return [0,0,l];
  var s=d/(1-Math.abs(2*l-1)), hh;
  if(max===r) hh=((g-b)/d)%6; else if(max===g) hh=(b-r)/d+2; else hh=(r-g)/d+4;
  hh*=60; if(hh<0) hh+=360;
  return [hh,s,l];
}
function kcHslToHex(h,s,l){
  h=((h%360)+360)%360;
  var c=(1-Math.abs(2*l-1))*s, x=c*(1-Math.abs((h/60)%2-1)), m=l-c/2, r=0,g=0,b=0;
  if(h<60){r=c;g=x;} else if(h<120){r=x;g=c;} else if(h<180){g=c;b=x;}
  else if(h<240){g=x;b=c;} else if(h<300){r=x;b=c;} else {r=c;b=x;}
  function ch(v){return ("0"+Math.round((v+m)*255).toString(16)).slice(-2);}
  return "#"+ch(r)+ch(g)+ch(b);
}
function kcWrap(h){ return ((h%360)+360)%360; }
function kcLum(hex){
  var h=String(hex||"").replace("#","");
  if(h.length===3) h=h[0]+h[0]+h[1]+h[1]+h[2]+h[2];
  if(h.length!==6) return null;
  var r=parseInt(h.substr(0,2),16), g=parseInt(h.substr(2,2),16), b=parseInt(h.substr(4,2),16);
  function lin(c){ c/=255; return c<=0.03928?c/12.92:Math.pow((c+0.055)/1.055,2.4); }
  return 0.2126*lin(r)+0.7152*lin(g)+0.0722*lin(b);
}
function kcContrast(a,b){
  var la=kcLum(a), lb=kcLum(b);
  if(la==null||lb==null) return null;
  var hi=Math.max(la,lb), lo=Math.min(la,lb);
  return (hi+0.05)/(lo+0.05);
}
function kcMixHex(a,b,t){
  function p(h){ h=String(h||"").replace("#",""); if(h.length===3) h=h[0]+h[0]+h[1]+h[1]+h[2]+h[2];
    if(h.length!==6) return null; return [parseInt(h.substr(0,2),16),parseInt(h.substr(2,2),16),parseInt(h.substr(4,2),16)]; }
  var A=p(a),B=p(b); if(!A||!B) return a;
  function ch(x,y){ return ("0"+Math.round(x+(y-x)*t).toString(16)).slice(-2); }
  return "#"+ch(A[0],B[0])+ch(A[1],B[1])+ch(A[2],B[2]);
}
function kcAlpha(pct){ var a=Math.round(Math.max(0,Math.min(100,pct))*255/100); return ("0"+a.toString(16)).slice(-2); }
function kcReadableMsg(bg,text,accent,bbg,btc){
  var cols=[["Background",bg],["Text",text],["Accent",accent],["Button background",bbg],["Button text",btc]];
  for(var i=0;i<cols.length;i++){
    if(!/^#[0-9a-fA-F]{6}$/.test(cols[i][1])) return cols[i][0]+" must be a colour like #1f2937.";
  }
  var pairs=[
    [text,bg,"Body text against the background",4.5],
    [btc,bbg,"Button text against the button",3.0],
    [text,accent,"Text against the accent (button/tagline)",3.0],
    [accent,bg,"Accent against the background",3.0]
  ];
  // The Colours panel's own pairs (David, 2026-12-30): button text on the FADE colour, and body
  // text on a panel thinned by the see-through slider (the page shows the background through it).
  var btn2=window.__kcReadableExtra&&window.__kcReadableExtra.btn2;
  if(/^#[0-9a-fA-F]{6}$/.test(btn2||"")) pairs.push([btc,btn2,"Button text on the button fade colour",3.0]);
  var se=window.__kcReadableExtra&&window.__kcReadableExtra.see;
  if(se){
    var mixc=kcMixHex(bg,accent,se.alpha);
    pairs.push([text,mixc,"Body text on see-through panels ("+se.pct+"% solid)",4.5]);
  }
  for(var j=0;j<pairs.length;j++){
    var r=kcContrast(pairs[j][0],pairs[j][1]);
    if(r!=null && r<pairs[j][3])
      return pairs[j][2]+" is hard to read ("+r.toFixed(1)+":1 \u2014 needs at least "+pairs[j][3]+":1). Pick a darker or lighter colour.";
  }
  return null;
}
/* Place a colour at a target LUMINANCE instead of a guessed lightness. The same background
   lightness on a green hue is far brighter than on a blue one, so a fixed ladder failed the
   contrast guard for a third of the wheel; luminance targeting derives a readable palette for
   EVERY base colour. This is the exact maths the server runs (`src/color_scheme.rs`
   derive_palette) — the preview and the saved card can never disagree. */
function kcLFor(h,s,target){
  var lo=0, hi=1;
  for(var i=0;i<40;i++){
    var mid=(lo+hi)/2;
    if(kcLum(kcHslToHex(h,s,mid))<target) lo=mid; else hi=mid;
  }
  return (lo+hi)/2;
}
var KC_BG_LUM=0.008, KC_ACCENT_LUM=0.22, KC_BUTTON_LUM=0.06;
function kcDeriveScheme(baseHex, scheme){
  var hsl=kcHexToHsl(baseHex), h=hsl[0], s=hsl[1];
  var out={}, bgH, accH, btnH, bgS=Math.min(s,0.55);
  if(scheme==="monochromatic"){
    // ONE hue: dark page, accent at a legible luminance, mid-dark button, near-white text.
    bgH=h; accH=h; btnH=h;
    out.bg=kcHslToHex(bgH, bgS, kcLFor(bgH,bgS,KC_BG_LUM));
    out.accent=kcHslToHex(accH, s, kcLFor(accH,s,KC_ACCENT_LUM));
    out.text=kcHslToHex(h, Math.min(s*0.2,0.12), 0.96);
    out.button_bg=kcHslToHex(btnH, bgS, kcLFor(btnH,bgS,KC_BUTTON_LUM));
    out.button_text=kcHslToHex(h, Math.min(s*0.1,0.06), 0.98);
  }else{
    // ANALOGOUS: neighbouring hues; accent 30° forward, surfaces 15-30° back.
    bgH=kcWrap(h-30); accH=kcWrap(h+30); btnH=kcWrap(h-15);
    out.bg=kcHslToHex(bgH, bgS, kcLFor(bgH,bgS,KC_BG_LUM));
    out.accent=kcHslToHex(accH, s, kcLFor(accH,s,KC_ACCENT_LUM));
    out.text="#ffffff";
    out.button_bg=kcHslToHex(btnH, bgS, kcLFor(btnH,bgS,KC_BUTTON_LUM));
    out.button_text="#ffffff";
  }
  out.gradient_from=out.accent;
  out.gradient_to=out.bg;
  return out;
}
window.KCScheme = function(){ if(window.KCContrast) window.KCContrast(); };
/* Apply the chosen scheme. On an EXISTING card this calls the server's palette endpoint, which
   derives the SAME palette and SAVES it (David's four-gate rule: the control, the API and the MCP
   tool are one operation). A card that has not been created yet has nothing to save onto, so the
   palette is derived locally and goes out with Create — the server re-checks it either way. */
/* ── Colours panel (David, 2026-12-30) ───────────────────────────────────────────────────────── */
function kcPaletteInputs(){
  return ["mc-pal-1","mc-pal-2","mc-pal-3"].map(function(id){ return getVal(id)||""; })
    .filter(function(h){ return /^#[0-9a-fA-F]{6}$/.test(h); });
}
function kcSetColours(d){
  if(!d) return;
  [["mc-accent","accent_color"],["mc-bg","bg_color"],["mc-tc","text_color"],["mc-bbg","button_bg_color"],
   ["mc-btc","button_text_color"],["mc-btn2","button_2_color"],["mc-glow-a","glow_a"],
   ["mc-glow-b","glow_b"],["mc-border","border_color"]].forEach(function(p){
    var v=d[p[1]];
    if(v && $(p[0])) $(p[0]).value=v;
  });
  if(window.updatePreview) window.updatePreview();
  if(window.KCContrast) window.KCContrast();
}
/* "Fill every part": the server derives every colour from the brand colours (same maths the page
   uses). On an EXISTING card the derived colours are shown now and saved with the card Save. */
window.KCPaletteFill = function(){
  var p=kcPaletteInputs();
  if(p.length<2){ showMsg("Pick 2 or 3 brand colours first.","me"); return; }
  showMsg("Filling every colour\u2026","mi");
  api("/api/v1/kinetic/palette-fill",{method:"POST",body:JSON.stringify({palette:p})})
  .then(function(r){
    if(!r || !r.colors){ showMsg("Those brand colours could not be used.","me"); return; }
    kcSetColours(r.colors);
    showMsg("Filled every colour from your brand colours \u2014 press Save to keep them on this card.","mk");
  })
  .catch(function(e){ showMsg((e&&e.message)||"Those brand colours could not be used.","me"); });
};
/* "Use on all my cards": saves the palette for the whole workspace. */
window.KCPaletteSave = function(){
  var p=kcPaletteInputs();
  if(p.length<2){ showMsg("Pick 2 or 3 brand colours first.","me"); return; }
  showMsg("Saving your brand colours\u2026","mi");
  api("/api/v1/kinetic/brand-palette",{method:"PUT",body:JSON.stringify({palette:p})})
  .then(function(r){
    showMsg("Saved \u2014 every card that does not opt out will use these colours for anything it has not set itself.","mk");
  })
  .catch(function(e){ showMsg((e&&e.message)||"Your brand colours could not be saved.","me"); });
};
window.KCApplyScheme = function(){
  var scheme=getVal("mc-scheme")||"";
  var base=getVal("mc-base")||"#6366f1";
  if(!scheme){ showMsg("Choose a scheme first (Monochromatic or Analogous).","me"); return; }
  function fill(d){
    $("mc-bg").value=d.bg_color||d.bg; $("mc-accent").value=d.accent_color||d.accent;
    $("mc-tc").value=d.text_color||d.text;
    $("mc-bbg").value=d.button_bg_color||d.button_bg; $("mc-btc").value=d.button_text_color||d.button_text;
    $("mc-grad-type").value=d.gradient_type||"linear";
    $("mc-grad-from").value=d.gradient_from; $("mc-grad-to").value=d.gradient_to;
    if(window.updatePreview) window.updatePreview();
    if(window.KCContrast) window.KCContrast();
  }
  var id=window.__mcCardId||"";
  if(!id){
    fill(kcDeriveScheme(base,scheme));
    showMsg("Scheme applied \u2014 the palette is saved when you press Create.","mk");
    return;
  }
  showMsg("Applying scheme\u2026","mi");
  api("/api/v1/kinetic/cards/"+id+"/palette",{method:"POST",body:JSON.stringify({base:base,mode:scheme})})
  .then(function(r){
    fill(r);
    var c=r.contrast||{};
    showMsg("Scheme applied and saved \u2014 body text "+c.text_on_bg+":1, accent "+c.accent_on_bg+":1 on the background.","mk");
  })
  .catch(function(e){ showMsg((e&&e.message)||"That palette could not be applied.","me"); });
};
window.KCContrast = function(){
  var el=$("mc-contrast"); if(!el) return null;
  var pct=parseInt(getVal("mc-panel"),10); if(isNaN(pct)) pct=84;
  // A see-through panel shows the page through it: the mix is accent + background at the
  // panel's alpha (84 = the default 12% tint).
  var alpha=pct>=100?0:(pct*12/84)/100;
  window.__kcReadableExtra={ btn2:getVal("mc-btn2")||"", see:{pct:pct, alpha:alpha} };
  var msg=kcReadableMsg(getVal("mc-bg")||"#0f172a", getVal("mc-tc")||"#ffffff", getVal("mc-accent")||"#8b5cf6", getVal("mc-bbg")||"#1e293b", getVal("mc-btc")||"#ffffff");
  if(msg){ el.style.color="#dc2626"; el.textContent="\u26a0 "+msg; }
  else { el.style.color="#16a34a"; el.textContent="\u2713 Colours are readable."; }
  return msg;
};

function SC2(id){
  var d={
    title:getVal("mc-title"), slug:getVal("mc-slug"),
    template_type:getVal("mc-type")||"default",
    bio:getVal("mc-bio"), tagline:getVal("mc-tagline"),
    meta_description:getVal("mc-meta"),
    accent_color:getVal("mc-accent")||"#8b5cf6",
    bg_color:getVal("mc-bg")||"#0f172a",
    text_color:getVal("mc-tc")||"#ffffff",
    button_bg_color:getVal("mc-bbg")||"#1e293b",
    button_text_color:getVal("mc-btc")||"#ffffff",
    // Colour controls (David, 2026-12-30): two glows, button fade, outline, panel see-through
    // (40..100), shadow (0..100) and the per-card opt-out of the workspace brand palette.
    glow_a:getVal("mc-glow-a")||"",
    glow_b:getVal("mc-glow-b")||"",
    button_2_color:getVal("mc-btn2")||"",
    border_color:getVal("mc-border")||"",
    panel_opacity:(function(){var v=parseInt(getVal("mc-panel"),10); return isNaN(v)?null:v;})(),
    shadow:(function(){var v=parseInt(getVal("mc-shadow"),10); return isNaN(v)?null:v;})(),
    ignore_palette:!!($("mc-ignore-palette")||{}).checked,
    scheme:getVal("mc-scheme")||"",
    base_color:getVal("mc-base")||"",
    gradient_type:getVal("mc-grad-type")||"",
    gradient_from:getVal("mc-grad-from")||"",
    gradient_to:getVal("mc-grad-to")||"",
    pattern:getVal("mc-pattern")||"",
    // kanban t_c0327f61: the card's own motion level. Always sent (the select always has a value),
    // so `subtle` here is the same default the server folds an unreadable value onto.
    motion:getVal("mc-motion")||"subtle",
    linkedin_url:getVal("mc-linkedin"), twitter_url:getVal("mc-twitter"),
    instagram_url:getVal("mc-instagram"), tiktok_url:getVal("mc-tiktok"),
    youtube_url:getVal("mc-youtube"), facebook_url:getVal("mc-facebook"),
    avatar_url:getVal("mc-avatar"),
    // Per-page SEO (kanban t_c2b6713d) — the page's OWN search fields, always sent so an empty
    // field CLEARS the column (empty is "fall back to the page's own content", never a stale value).
    seo_title:getVal("mc-seo-title"),
    seo_description:getVal("mc-seo-desc"),
    seo_image:getVal("mc-seo-image"),
    seo_noindex:!!($("mc-seo-noindex")||{}).checked,
    seo_keywords:getVal("mc-seo-keywords"),
    video_provider:getVal("mc-vp")||null, video_id:getVal("mc-vid")||null,
    // kanban t_114b706b: the block array is sent WHOLE under the honest key (`layout_blocks`) — the
    // same key `create_card`/`update_card` now read. Blocks the editor has no fields for are carried
    // through untouched, so a save can never silently drop one.
    layout_blocks:mcBlocks,
    // "Claim reward" (David): the ONE IncentiveSwift campaign the owner picked on the Info tab.
    // Empty (None) CLEARS the binding, so the public page's reward button hides. The name travels
    // with the slug so the claim row can show the campaign without a second IncentiveSwift round trip.
    reward_campaign_slug:getVal("mc-reward"),
    reward_campaign_name:(function(){
      var s=$("mc-reward"); if(!s||!s.value) return "";
      var map=window.__mcRewardNames||{};
      return map[s.value]||s.value;
    })()
  };
  // Per-page legal footer switches (the Legal footer box on the Info tab): false hides the document
  // on this card only; anything else leaves the account default showing it.
  var lgoOut = (window.__mcLegal && typeof window.__mcLegal === "object") ? JSON.parse(JSON.stringify(window.__mcLegal)) : {};
  [["campaign_rules","mc-lg-campaign_rules"],["affiliate_disclosure","mc-lg-affiliate_disclosure"]].forEach(function(k){
    var box = $(k[1]);
    if (box && box.checked === false) lgoOut[k[0]] = false;
    else if (lgoOut[k[0]] === false) delete lgoOut[k[0]];
  });
  d.legal_overrides = lgoOut;
  // Custom code (kanban t_7c3a96d3): sent ONLY when the plan grants `custom_code`. When it does not,
  // the fields are omitted so the server's COALESCE leaves any stored code untouched — a downgraded
  // workspace can still edit its other card fields, and a free plan can never store code. The
  // server re-checks the same flag and refuses, so this is UI honesty, not the enforcement.
  if(KCCode()){
    d.header_code=getVal("mc-header-code");
    d.footer_code=getVal("mc-footer-code");
    d.body_code=getVal("mc-body-code");
  }
  if(!d.title.trim()){showMsg("Title is required","me");return;}
  if(!d.slug.trim()){showMsg("Slug is required","me");return;}
  // An image needs its description (David, 2026-12-12). Refused HERE in words, naming the block
  // number, so the owner knows exactly which one to fix — the server refuses the same write too.
  var noAlt=[];
  mcBlocks.forEach(function(b,i){
    var ty=String((b&&b.type)||"");
    if((ty==="image"||ty==="image_block") && b.image_url && !String(b.alt_text||"").trim()) noAlt.push(i+1);
  });
  if(noAlt.length){
    showMsg("Block "+(noAlt.join(", "))+(noAlt.length>1?" need":" needs")+" a short description of the picture, so people using a screen reader know what is there.","me");
    return;
  }
  // Refuse an unreadable card BEFORE it is sent (the server re-checks and would refuse it too).
  var readableMsg = window.KCContrast ? window.KCContrast() : null;
  if(readableMsg){ showMsg(readableMsg,"me"); return; }

  var mu=id?"PUT":"POST", u=id?"/api/v1/kinetic/cards/"+id:"/api/v1/kinetic/cards";
  showMsg("Saving...","mi");
  api(u,{method:mu,body:JSON.stringify(d)}).then(function(r){
    document.querySelector(".modal").style.width="600px";
    // A NEW card can land on a different address than the one the editor derived from the title:
    // /k/<slug> is unique, so the server reserves the first free one (`my-links`, `my-links-2`, …).
    // Say so out loud — the tile below then shows that address — instead of rewriting a customer's
    // page link in silence (measured live 2026-11-15: the second card titled the same used to answer
    // 500, so it never got an address at all).
    if(!id && r && r.published === false)
      showMsg((r&&r.notice)||"Saved as a draft — choose your address first, then publish.","mi");
    else if(!id && r && r.slug && String(r.slug) !== String(d.slug))
      showMsg("That page address was already taken, so your card was published at /"+r.slug+".","mi");
    /* An EDIT says which address the card now answers on (2026-11-16). The server returns the slug
       the row actually holds after its own normalising, so the confirmation quotes the saved link
       rather than the text that was typed over it. */
    else if(id && r && r.slug)
      /* A RENAME KEEPS THE OLD ADDRESS ALIVE (2026-11-16): the server records the address the card
         used to answer on and redirects it to this one, so a printed business card, a QR code or a
         post already out in the world still lands on the card. Said here because the customer is
         looking at the address change and needs to know their old link did not die with it. */
      showMsg("Saved \u2014 your card is published at /"+r.slug+". Links to your old address still reach it.","mk");
    C(); KCB.tab="my"; S("cards");
  }).catch(function(e){showMsg(e.message||"Save failed","me")});
}


function DC(id){
  if(confirm("Delete card permanently?"))
    api("/api/v1/kinetic/cards/"+id,{method:"DELETE"}).then(function(){KCB.tab="my";S("cards")});
}

function LCSD(){
  var m=$("lc-dm");
  if(!m) return;
  m.className="msg mi"; m.textContent="Saving...";
  api("/api/v1/kinetic/custom-domain",{method:"PUT",body:JSON.stringify({custom_domain:($("lc-cd")||{}).value||""})})
  .then(function(){
    KCB.custom_domain=($("lc-cd")||{}).value||"";
    m.className="msg mk"; m.textContent="Custom domain saved!";
    setTimeout(function(){m.className="msg"},4000);
  }).catch(function(e){m.className="msg me";m.textContent=e.message;});
}


/* Save the tenant's own kntcrd.com subdomain (was display-only/LOCKED and the API 500'd) */
function LCSV(){
  var m=$("lc-dm"), f=$("lc-sub");
  if(!m||!f) return;
  var v=(f.value||"").trim().toLowerCase();
  if(!/^[a-z0-9]([a-z0-9-]{1,61})[a-z0-9]$/.test(v)){
    m.className="msg me"; m.textContent="3-63 characters: lowercase letters, numbers, hyphens (no leading/trailing hyphen)"; return;
  }
  m.className="msg"; m.textContent="Saving...";
  api("/api/v1/kinetic/subdomain",{method:"PUT",body:JSON.stringify({subdomain:v})}).then(function(d){
    KCB.subdomain=d.subdomain||v;
    if($("lc-sub-preview")) $("lc-sub-preview").textContent="kntcrd.com/"+KCB.subdomain+"/your-slug";
    m.className="msg mk"; m.textContent="Saved — your link is https://kntcrd.com/"+KCB.subdomain+" and every card nests under it";
    setTimeout(function(){m.className="msg"},5000);
  }).catch(function(e){ m.className="msg me"; m.textContent=(e&&e.message)||"Could not save username"; });
}

/* === CREATE CARD FLOW: type picker → layout → editor (David, Dec 29) === */
/* The "Create card" button (the menu button AND "+ New card" in My Cards) used to drop straight into
   the gallery. The flow is now: pick a TYPE (the ONE card-type list, CARD_TYPES / t_747b4dd6), then
   a LAYOUT — the template library filtered to that type, or a blank card of that type — then the
   editor (MFC). The editor is the same MFC every other path uses, so nothing forks. */
function MFC_TYPE(){
  /* The layout step needs the template library. Both entry points already hold KCB.templates (the
     menu's LCREATE pre-loads it; "+ New card" runs inside My Cards which loaded it). Load it only
     when it is genuinely missing, then open the picker. */
  if(KCB.templates && KCB.templates.length){ MFC_TYPE_PICKER(); return; }
  api("/api/v1/kinetic/templates").then(function(d){
    KCB.templates=(d&&Array.isArray(d.templates))?d.templates:(Array.isArray(d)?d:[]);
    MFC_TYPE_PICKER();
  }).catch(function(e){ showMsg((e&&e.message)||"Could not load the card types.","me"); });
}
function MFC_TYPE_PICKER(){
  O("Create a card \u2014 choose a type", function(){
    var mb=$("mb"); mb.innerHTML="";
    mb.appendChild(El("p",{style:"color:#64748b;font-size:13px;margin:0 0 12px"},"What kind of card is it? Next you choose a layout, then the editor opens."));
    var grid=El("div",{style:"display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:10px"});
    CARD_TYPES.forEach(function(t){
      var col=CARD_TYPE_COLOR[t.v]||"#334155";
      grid.appendChild(El("button",{type:"button","class":"btn btn-o",style:"padding:14px 10px;font-size:13px;border:1px solid "+col+";color:"+col,onclick:function(){MFC_LAYOUT(t.v);}},t.l));
    });
    mb.appendChild(grid);
  });
}
function MFC_LAYOUT(type){
  var tpls=(KCB.templates||[]).filter(function(t){ return t.type===type; });
  var label=CARD_TYPE_LABEL[type]||type;
  O("Choose a layout \u2014 "+label, function(){
    var mb=$("mb"); mb.innerHTML="";
    mb.appendChild(El("p",{style:"color:#64748b;font-size:13px;margin:0 0 12px"},"Start from a layout in the template library, or blank and build it in the editor."));
    mb.appendChild(El("button",{type:"button","class":"btn",style:"width:100%;margin-bottom:12px",onclick:function(){MFC({type:type});}},"Start blank \u2014 "+label));
    if(tpls.length){
      var grid=El("div",{style:"display:grid;grid-template-columns:repeat(auto-fill,minmax(180px,1fr));gap:10px"});
      tpls.forEach(function(t){
        grid.appendChild(El("button",{type:"button","class":"btn btn-o",style:"padding:12px 10px;font-size:13px;text-align:left",onclick:function(){MFC({template:t});}},X(t.name||t.title||label)));
      });
      mb.appendChild(grid);
    } else {
      mb.appendChild(El("p",{style:"color:#64748b;font-size:13px"},"No layouts for this type yet \u2014 start blank and the editor will guide you."));
    }
  });
}
/* The "Create card" MENU button lands here (S("create")): load the catalogue, paint a light shell,
   then open the type picker over it. */
function LCREATE(){
  $("ct").innerHTML='<div class="cc"><h3>Create a card</h3><p style="color:#64748b;font-size:13px;margin:0 0 12px">Pick a type, then a layout, then edit \u2014 the picker opens for you now.</p></div>';
  if(KCB.templates && KCB.templates.length){ MFC_TYPE_PICKER(); return; }
  api("/api/v1/kinetic/templates").then(function(d){
    KCB.templates=(d&&Array.isArray(d.templates))?d.templates:(Array.isArray(d)?d:[]);
    if(typeof MFC_TYPE_PICKER==="function") MFC_TYPE_PICKER();
  }).catch(function(e){ showMsg((e&&e.message)||"Could not load the card types.","me"); });
}
