var WHK=[];
/* Plan gate, mirroring features::enforce_feature_flag exactly: the plan's `features` jsonb key wins
   when it is present, else the has_webhooks column; a workspace with NO active plan is allowed.
   The server is the real gate (POST answers 402) - this only keeps the button honest. */
/* === FUNNELS — the object the product is named after, now on a screen ========================
   `GET|POST /api/v1/funnels` and `GET|PUT|DELETE /api/v1/funnels/:id` were live and tenant-scoped
   while NO console called them (measured 2026-10-17: 0 hits in the app host, the admin console and
   the marketing root), so the live table held ZERO rows — a workspace could not create the thing
   the app is called after. A backend route with no UI is a defect; this is the screen.

   The public page is `/funnel/<slug>` on the marketing host (slug ONLY, no tenant in the path), so
   every row shows its own link to copy. Renaming deliberately does NOT move the link: it may
   already be shared or printed. The SERVER derives the slug once, URL-safe and fleet-unique
   (funnel_handler::create_funnel + migration 108), which is why this screen never builds a slug. */
var FN=[];
/* The banner a create/rename leaves behind. It is held here because the screen re-renders itself
   from the API after a write, which would otherwise wipe the message the customer just earned
   (measured 2026-10-17: the funnel WAS created, the row rendered, and the confirmation was blank). */
var FNSAY=null;
/* Does this workspace's plan grant `has_card_gating`? Mini pages sell the SAME protections a card
   does (kanban t_78c342b5), so the same flag decides it — never a second, un-priced feature.
   Read from /api/v1/auth/me -> current_plan.features.card_gating; unknown/absent means false and
   the controls wear the lock, while the SERVER (402) stays the real gate. */
function FNGating(){
  var f=U&&U.current_plan&&U.current_plan.features;
  if(!f) return false;
  var v=f.card_gating;
  return v===true||v==="true"||v===1||v==="1";
}
function FNGateUpgrade(msg){
  if(typeof KCUP==="function"){ KCUP(msg); }
  else if(typeof S==="function"){ window.alert(msg); S("billing"); }
  else { window.alert(msg); }
}
function fnSay(msg,bad){
  FNSAY={msg:msg,bad:!!bad};
  var m=$("fn-msg"); if(!m) return;
  m.innerHTML='<p style="font-size:13px;color:'+(bad?"#dc2626":"#16a34a")+'">'+X(msg)+'</p>';
}
function fnCopy(url,btn){
  function ok(){ var t=btn.textContent; btn.textContent="Copied"; setTimeout(function(){btn.textContent=t;},1400); }
  if(navigator.clipboard&&navigator.clipboard.writeText){
    navigator.clipboard.writeText(url).then(ok,function(){window.prompt("Copy this link:",url);});
  } else window.prompt("Copy this link:",url);
}
/* DUPLICATE A FUNNEL (2026-11-27). A page that works is the best brief for the next one: the fork
   keeps the words and the settings and leaves the original untouched. The copy starts PAUSED (the
   server writes is_active=false), so nothing goes live at a link nobody chose — the person opens
   it, edits it, and resumes it. The banner goes through `fnSay`, which survives the re-render that
   `LAFN()` triggers. */
function fnDuplicate(f,btn){
  if(btn){ btn.disabled=true; btn.textContent="Duplicating…"; }
  api("/api/v1/funnels/"+f.id+"/duplicate",{method:"POST"})
    .then(function(r){
      fnSay("Duplicated — the copy is paused until you open it. Its link is "
        +((r&&r.slug)?("/funnel/"+r.slug):"ready")+".",false);
      LAFN();
    })
    .catch(function(e){
      if(btn){ btn.disabled=false; btn.textContent="Duplicate"; }
      fnSay((e&&e.message)||"Could not duplicate the funnel.",true);
    });
}
function fnRename(f){
  var nm=window.prompt("Funnel name (the shared link does not change):",f.name);
  if(nm===null) return;
  nm=String(nm).trim(); if(!nm) return;
  api("/api/v1/funnels/"+f.id,{method:"PUT",body:JSON.stringify({name:nm})})
    .then(function(){LAFN();})
    .catch(function(e){window.alert((e&&e.message)||"Could not rename the funnel.");});
}
function fnDelete(f){
  if(!window.confirm('Delete "'+f.name+'"? Its public link stops working immediately.')) return;
  api("/api/v1/funnels/"+f.id,{method:"DELETE"})
    .then(function(){LAFN();})
    .catch(function(e){window.alert((e&&e.message)||"Could not delete the funnel.");});
}
/* WHICH FUNNEL IS ACTUALLY WORKING (cron 2026-10-24). `list_funnels` now ships `lead_count` —
   the number of leads this funnel's public page captured, derived from the leads rows that carry
   `custom_fields.funnel_id` (see funnel_handler.rs). The count is useless as a number alone, so
   clicking it opens the Leads screen with its search box filled with this funnel's name: every
   lead row already carries the funnel name in its `data-search` text (fnLabelSources), so the
   filter shows exactly the people this page produced. `S()` is the app's own screen switch. The
   wait loop is deliberate: the Leads screen renders from the API, so the search box does not
   exist on the next tick. */
function fnShowLeads(f){
  LD_FUNNEL=f.id||null;
  LD_FUNNEL_NAME=f.name||"";
  if(typeof S==="function"){ S("leads"); }   /* S() re-renders the screen, so LD() picks the filter up */
}
/* PAUSE / RESUME (migration 116). A funnel that has done its job — the campaign ended, the
   webinar is over, the list is full — must stop taking responses WITHOUT being deleted and
   WITHOUT its link changing: the link may be printed, in a paid ad, or in a chat nobody can
   edit. Paused keeps the page up and shows "This form is closed"; the server refuses
   submissions either way, so a cached copy of the open page cannot slip a lead through. */
/* A QR CODE FOR THE FUNNEL PAGE (2026-11-24). Every plan carries a `max_qr_codes` allowance and
   the dashboard counts it, but a code could only be minted for a kinetic CARD — and a workspace on
   the default Capture Free plan holds no cards at all, so its allowance could never be spent. The
   funnel is the one public page such a workspace can build, and a printed flyer, van or shop window
   is where a local business finds its first leads. Same modal and same idempotent POST as the
   card's (a second press returns the same code, never a second slot of the allowance).
   routes: POST /api/v1/kinetic/qr {funnel_id} . GET /api/v1/kinetic/qr/:id/png|svg */
function QRF(f){
  O("QR code: "+(f.name||f.slug||"funnel"),function(){
    var box=El("div",{style:"text-align:center;padding:12px;border:1px solid #e2e8f0;border-radius:10px;min-height:120px"});
    box.innerHTML='<p style="font-size:12px;color:#64748b;margin:0">Preparing the code…</p>';
    $("mb").appendChild(box);
    api("/api/v1/kinetic/qr",{method:"POST",body:JSON.stringify({funnel_id:f.id,title:(f.name||"Funnel")+" QR"})})
    .then(function(row){
      if(!row||!row.id) throw new Error("The server did not return a QR code.");
      var png="/api/v1/kinetic/qr/"+encodeURIComponent(row.id)+"/png";
      var svg="/api/v1/kinetic/qr/"+encodeURIComponent(row.id)+"/svg";
      var page="https://funnelswift.net"+(f.public_path||("/funnel/"+(f.slug||"")));
      box.innerHTML='<img alt="QR code for '+X(f.name||"this funnel page")+'" src="'+png+'" style="width:240px;height:240px;display:block;margin:0 auto">'
        +'<p style="font-size:11px;color:#64748b;margin:6px 0 0">Scan to open <b>'+X(page)+'</b>. Put it on a flyer, a van or a shop window — every scan opens the page and counts as a view.</p>';
      var fm=$("mf");
      fm.appendChild(El("a",{"class":"btn","href":png,"download":(f.slug||"funnel")+"-qr.png",style:"text-decoration:none"},"Download PNG"));
      fm.appendChild(El("a",{"class":"btn","href":svg,"download":(f.slug||"funnel")+"-qr.svg",style:"text-decoration:none"},"Download SVG"));
      fm.appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    }).catch(function(e){
      box.innerHTML='<p style="font-size:13px;color:#dc2626;margin:0">'+X((e&&e.message)||"Could not make a QR code for this page.")+'</p>'
        +'<p style="font-size:11px;color:#64748b;margin:8px 0 0">Your plan sets how many QR codes a workspace holds; the refusal above names the one you have.</p>';
      $("mf").appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    });
  });
}
function fnPause(f){
  var next=!f.is_active;
  api("/api/v1/funnels/"+f.id,{method:"PUT",body:JSON.stringify({is_active:next})})
    .then(function(){
      fnSay(next?"Funnel paused — its page now says the form is closed, and the link still works."
                :"Funnel resumed — its page takes responses again.",false);
      LAFN();
    })
    .catch(function(e){window.alert((e&&e.message)||"Could not change the funnel's state.");});
}
/* The page editor (cron 2026-10-18). A funnel's public page now renders the customer's own
   headline, subheadline, button label and thank-you — the four strings
   `PUT /api/v1/funnels/:id` writes (migration 111). It opens on the row the list already holds
   (`list_funnels` ships those fields), so there is no second request and the form cannot
   disagree with the row the customer clicked. An EMPTY box is meaningful: it clears the field
   and the page falls back to its default, which is why "" is sent rather than the key omitted. */
function fnEdit(f){
  /* A funnel built from blocks opens in the block editor (modules/landing.js). */
  if(f.has_blocks&&typeof LPEDIT==="function"){ LPEDIT(f.id); return; }
  var host=$("fn-edit"); if(!host) return;
  var gateOn=FNGating();
  host.innerHTML='<div class="cc" style="border:1px solid #cbd5e1">'
    +'<h4 style="font-size:14px;margin-bottom:4px">Public page — '+X(f.name)+'</h4>'
    +'<p style="color:#64748b;font-size:12px;margin-bottom:10px">What a visitor reads at '
    +'<a href="https://funnelswift.net/funnel/'+X(f.slug)+'" target="_blank" rel="noopener">your page</a>. '
    +'Leave a box empty to use the default.</p>'
    +'<label style="font-size:12px;color:#475569">Headline</label>'
    +'<input id="fn-hl" maxlength="200" value="'+(f.headline?X(f.headline):"")+'" placeholder="'+X(f.name)+'" style="width:100%;padding:8px 10px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px;margin:4px 0 10px">'
    +'<label style="font-size:12px;color:#475569">Subheadline</label>'
    +'<input id="fn-sub" maxlength="400" value="'+(f.subheadline?X(f.subheadline):"")+'" placeholder="Leave your details and we\'ll be in touch." style="width:100%;padding:8px 10px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px;margin:4px 0 10px">'
    +'<label style="font-size:12px;color:#475569">Button label</label>'
    +'<input id="fn-cta" maxlength="60" value="'+(f.cta_label?X(f.cta_label):"")+'" placeholder="Get started" style="width:100%;padding:8px 10px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px;margin:4px 0 10px">'
    +'<label style="font-size:12px;color:#475569">Thank-you message (shown after someone signs up)</label>'
    +'<input id="fn-thx" maxlength="300" value="'+(f.thank_you?X(f.thank_you):"")+'" placeholder="Thanks — you\'re on the list." style="width:100%;padding:8px 10px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px;margin:4px 0 12px">'
    /* The phone switch (migration 117). Off by default, so a page whose owner never asks for a
       number keeps exactly the two fields it has always had; a tick here adds the field to the
       PUBLIC page and the number lands in the lead's own Phone column. */
    +'<label style="display:flex;align-items:center;gap:8px;font-size:13px;color:#334155;margin:0 0 12px;cursor:pointer">'
      +'<input type="checkbox" id="fn-askphone" '+(f.ask_phone?'checked':'')+'> Ask visitors for a phone number</label>'
    +'<p style="color:#64748b;font-size:12px;margin:0 0 10px">Add <code>?pick=1</code> to the link to let a visitor choose the software, or <code>?product=CoreSwift</code> to fix it to one &mdash; the choice becomes the lead&rsquo;s &ldquo;CoreSwift Prospect&rdquo; tag for CoreSwift. A plain link tags nothing.</p>'
    /* PROTECTIONS (kanban t_78c342b5). The same three a card has — password, consent and an age
       gate — with the same screens and the same words, so a visitor cannot tell which page type
       they are on. One Save writes them through PUT /api/v1/funnels/:id (the same plan flag a
       card uses is enforced there with a 402). The password box is only sent when someone types
       one, so changing the consent tick can never silently clear a password. */
    +'<div style="margin-top:10px;border-top:1px dashed #e2e8f0;padding-top:10px'+(gateOn?'':'')+'">'
    +'<label style="font-size:11px;font-weight:600;color:#475569;display:block;margin-bottom:6px">Protect this page'+(gateOn?'':' <span style="color:#a855f7">🔒 Suite/Agency</span>')+'</label>'
    +'<p style="font-size:10px;color:#94a3b8;margin:0 0 6px;line-height:1.4">Visitors must get past these before the page is shown. The password is stored only as a hash; a protected page is kept out of search engines.</p>'
    +'<input id="fn-gate-pw" type="password" autocomplete="new-password" placeholder="'+(f.password_protected?'Password is set — type a new one to change it':'Password (min 8 characters)')+'" style="width:100%;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;margin-bottom:6px;box-sizing:border-box">'
    +'<label style="display:flex;align-items:center;gap:8px;font-size:12px;color:#334155;margin:0 0 6px;cursor:pointer"><input type="checkbox" id="fn-gate-consent" '+(f.consent_required?'checked':'')+'> Ask visitors to accept before viewing</label>'
    +'<select id="fn-gate-age" style="width:100%;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;margin-bottom:6px;box-sizing:border-box">'
      +'<option value="none">No age gate</option><option value="age_18">18+ only</option><option value="age_21">21+ only</option><option value="custom">Custom age requirement</option></select>'
    +'<input id="fn-gate-msg" type="text" maxlength="500" value="'+X(f.age_gate_message||"")+'" placeholder="Message shown on the gate (optional)" style="width:100%;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;margin-bottom:6px;box-sizing:border-box">'
    +'<input id="fn-gate-redirect" type="text" value="'+X(f.consent_decline_redirect||"")+'" placeholder="Where a decline goes (https://…, optional)" style="width:100%;padding:7px 9px;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;box-sizing:border-box">'
    +'<div style="margin-top:6px"><button class="btn" id="fn-gate-save" type="button">Save protection</button> <span id="fn-gate-status" style="font-size:12px;margin-left:8px;color:#64748b"></span></div></div>'
    +'<button class="btn btn-p" id="fn-save" style="margin-top:10px">Save page</button> '
    +'<button class="btn" id="fn-close">Close</button> '
    +'<button class="btn btn-o" id="fn-blocks">Build this page from a template</button>'
    +'<div id="fn-edit-msg" style="font-size:13px;margin-top:8px"></div></div>';
  var ageSel=$("fn-gate-age");
  if(ageSel) ageSel.value=f.age_gate_type||"none";
  $("fn-close").onclick=function(){host.innerHTML="";};
  $("fn-blocks").onclick=function(){ LPATTACH(f); };
  $("fn-gate-save").onclick=function(){
    if(!gateOn){
      FNGateUpgrade("Password, consent and age gates are a Suite/Agency feature. Upgrade to protect this page.");
      return;
    }
    var gb={
      consent_required:!!(($("fn-gate-consent")||{}).checked),
      age_gate_type:(($("fn-gate-age")||{}).value)||"none",
      age_gate_message:(($("fn-gate-msg")||{}).value||"").trim(),
      consent_decline_redirect:(($("fn-gate-redirect")||{}).value||"").trim()
    };
    var gpw=(($("fn-gate-pw")||{}).value||"");
    /* Only a TYPED password is sent. Sending "" would clear the existing one every time somebody
       changed just the consent tick — a silent wipe of a protection they configured. */
    if(gpw) gb.password=gpw;
    var gbtn=$("fn-gate-save"), gst=$("fn-gate-status");
    gbtn.disabled=true;gst.style.color="#64748b";gst.textContent="Saving...";
    api("/api/v1/funnels/"+f.id,{method:"PUT",body:JSON.stringify(gb)}).then(function(r){
      gbtn.disabled=false;gst.style.color="#16a34a";gst.textContent="Protection saved ✓";
      if($("fn-gate-pw")) $("fn-gate-pw").value="";
      if(r){
        f.password_protected=!!r.password_protected;
        f.consent_required=!!r.consent_required;
        f.age_gate_type=r.age_gate_type;
        f.age_gate_message=r.age_gate_message;
        f.consent_decline_redirect=r.consent_decline_redirect;
      }
      if($("fn-gate-pw")) $("fn-gate-pw").placeholder=f.password_protected?"Password is set — type a new one to change it":"Password (min 8 characters)";
    }).catch(function(e){
      gbtn.disabled=false;gst.style.color="#dc2626";
      gst.textContent=(e&&e.message)||"Could not save the protection.";
    });
  };
  $("fn-save").onclick=function(){
    var b=$("fn-save"); b.disabled=true; b.textContent="Saving...";
    var body={headline:$("fn-hl").value.trim(),subheadline:$("fn-sub").value.trim(),
              cta_label:$("fn-cta").value.trim(),thank_you:$("fn-thx").value.trim(),
              ask_phone:$("fn-askphone").checked};
    api("/api/v1/funnels/"+f.id,{method:"PUT",body:JSON.stringify(body)})
      .then(function(){fnSay("Page saved — open its link to see it.",false);LAFN();})
      .catch(function(e){b.disabled=false;b.textContent="Save page";
        $("fn-edit-msg").innerHTML='<span style="color:#dc2626">'+X((e&&e.message)||"Could not save the page.")+'</span>';});
  };
}
function LAFN(){
  api("/api/v1/funnels").then(function(d){
    FN=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Funnels ('+FN.length+')</h3>'
      +'<p style="color:#64748b;font-size:13px;margin-bottom:12px">A funnel is a public page you send people to. '
      +'Create it here, then share its link — renaming keeps the same link, so anything already sent still works.</p>'
      +'<div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:10px">'
      +'<input id="fn-name" placeholder="New funnel name (e.g. Spring Webinar Signups)" maxlength="200" style="flex:1;min-width:220px;padding:9px 11px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px">'
      +'<input id="fn-hl-new" placeholder="Headline your visitors read (optional)" maxlength="200" style="flex:1;min-width:220px;padding:9px 11px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px">'
      +'<input id="fn-cta-new" placeholder="Button label (optional)" maxlength="60" style="min-width:160px;padding:9px 11px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px">'
      +'<button class="btn btn-p" id="fn-add">+ New funnel</button>'
      // FORM FIRST (David, 2026-12-11): the short page he described for a card/bio-link button -
      // one heading, one line of copy, the name+email form and a thank-you. It is the same funnel
      // row with its words filled in, so it needs no server change and every edit still works.
      +'<button class="btn btn-o" id="fn-add-formfirst" title="One heading, one line, the name and email form, then a thank-you">+ Form-first page</button></div>'
      +'<div id="fn-msg">'+(FNSAY?'<p style="font-size:13px;color:'+(FNSAY.bad?"#dc2626":"#16a34a")+'">'+X(FNSAY.msg)+'</p>':'')+'</div><div id="fn-edit"></div><div id="fn-list"></div></div>';
    var nameEl=$("fn-name");
    var hl_override=(($("fn-hl-new")||{}).value||"").trim();
    $("fn-add").onclick=function(){
      var nm=(nameEl.value||"").trim();
      if(!nm){fnSay("Give the funnel a name first.",true);nameEl.focus();return;}
      var b=$("fn-add"); b.disabled=true; b.textContent="Creating...";
      // THE PAGE COPY IN THE SAME PRESS (2026-11-15). `POST /api/v1/funnels` now persists
      // headline/subheadline/cta_label/thank_you, so the two strings a customer most wants are asked
      // for here instead of costing a second trip through "Edit page". Left blank they are simply not
      // sent, and the create writes NULL exactly as before (the renderer falls back).
      var body={name:nm};
      var hl=($("fn-hl-new")?($("fn-hl-new").value||"").trim():"");
      var cta=($("fn-cta-new")?($("fn-cta-new").value||"").trim():"");
      if(hl)body.headline=hl;
      if(cta)body.cta_label=cta;
      api("/api/v1/funnels",{method:"POST",body:JSON.stringify(body)})
        .then(function(r){fnSay("Funnel created"+(r&&r.slug?" — its link is /funnel/"+r.slug:"")+".",false);LAFN();})
        .catch(function(e){b.disabled=false;b.textContent="+ New funnel";fnSay((e&&e.message)||"Could not create the funnel.",true);});
    };
    var ff=$("fn-add-formfirst");
    if(ff)ff.onclick=function(){
      var nm=(nameEl.value||"").trim()||"Form first page";
      ff.disabled=true; ff.textContent="Creating...";
      var body={name:nm,
        headline:"Send me the details",
        subheadline:"Leave your name and email and we will send it right over.",
        cta_label:"Send it",
        thank_you:"Thanks - check your inbox."};
      if(hl_override)body.headline=hl_override;
      api("/api/v1/funnels",{method:"POST",body:JSON.stringify(body)})
        .then(function(r){fnSay("Form-first page created"+(r&&r.slug?" - its link is /funnel/"+r.slug:"")+".",false);LAFN();})
        .catch(function(e){ff.disabled=false;ff.textContent="+ Form-first page";fnSay((e&&e.message)||"Could not create the page.",true);});
    };
    nameEl.onkeydown=function(ev){if(ev.key==="Enter"){$("fn-add").click();}};
    var list=$("fn-list");
    if(!FN.length){
      list.innerHTML='<p style="color:#64748b;padding:18px;text-align:center">No funnels yet — create one above.</p>';
      return;
    }
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Funnel</th><th>Public link</th><th>Leads · views</th><th>Created</th><th></th></tr>';
    FN.forEach(function(f){
      var url="https://funnelswift.net"+String(f.public_path||("/funnel/"+f.slug));
      var tr=El("tr");
      tr.innerHTML='<td><strong>'+X(f.name)+'</strong>'
        +(f.is_active===false?' <span class="badge" style="background:#fef3c7;color:#92400e;font-size:11px;padding:2px 6px;border-radius:4px">Closed</span>':'')
        +((f.password_protected||f.consent_required||(f.age_gate_type&&f.age_gate_type!=="none"))?' <span class="badge" style="background:#ede9fe;color:#6d28d9;font-size:11px;padding:2px 6px;border-radius:4px" title="Visitors must pass a password, consent or age gate; the page is noindex">🔒 Protected</span>':'')
        +'</td>'
        +'<td style="font-size:12px"><a href="'+X(url)+'" target="_blank" rel="noopener">'+X(url)+'</a></td>'
        +'<td style="font-size:12px;text-align:right" class="fn-lc"></td>'
        +'<td style="font-size:12px;color:#64748b">'+TSFMT(f.created_at,0)+'</td><td></td>';
      var td=tr.querySelectorAll("td")[4];
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){fnEdit(f);}},"Edit page"));
      td.appendChild(document.createTextNode(" "));
      var cp=El("button",{"class":"btn btn-sm",onclick:function(){fnCopy(url,cp);}},"Copy link");
      td.appendChild(cp); td.appendChild(document.createTextNode(" "));
      var dup=El("button",{"class":"btn btn-sm",title:"Copy this page and its words into a new funnel, paused until you open it",onclick:function(){fnDuplicate(f,dup);}},"Duplicate");
      td.appendChild(dup); td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){QRF(f);}},"QR code"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){fnRename(f);}},"Rename"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){fnPause(f);}},f.is_active===false?"Resume":"Pause"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){fnDelete(f);}},"Delete"));
      var lc=tr.querySelector(".fn-lc");
      if(lc){
        var n=Number(f.lead_count||0);
        if(n>0){
          lc.appendChild(El("button",{"class":"btn btn-sm",title:"Open the Leads screen filtered to this funnel",onclick:function(){fnShowLeads(f);}},String(n)));
        } else {
          var z=El("span");
          z.style.color="#94a3b8";
          z.textContent="0";
          z.title="No leads from this page yet.";
          lc.appendChild(z);
        }
        /* THE DENOMINATOR (2026-11-24). `list_funnels` now ships `views` — every real page view of
           this funnel, counted by `render_funnel` (share-preview fetchers and crawlers are skipped).
           A lead count alone cannot say whether a page is working: 10 leads is excellent from 40
           visits and poor from 4,000, and the operator could not tell which they had. The rate is
           printed to one decimal and only when there are views to divide by — "0%" from zero views
           would be a claim about a page nobody saw. */
        var v=Number(f.views||0);
        var vt=El("div");
        vt.style.cssText="font-size:11px;color:#94a3b8;margin-top:2px";
        if(v>0){
          var rate=Math.round((Number(f.lead_count||0)/v)*1000)/10;
          if(rate>100)rate=100;
          vt.textContent=v.toLocaleString()+" view"+(v===1?"":"s")+" \u00b7 "+rate+"% convert";
        } else {
          vt.textContent="no views yet";
        }
        lc.appendChild(vt);
      }
      tbl.appendChild(tr);
    });
    list.appendChild(tbl);
  }).catch(function(e){
    $("ct").innerHTML='<div class="cc"><h3>Funnels</h3><p style="color:#dc2626">Could not read your funnels: '
      +X((e&&e.message)||"unknown error")+'</p></div>';
  });
}
