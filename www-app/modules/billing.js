
/* === PLANS === */
function LPLL(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/plans").then(function(d){
    var plans=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Plans ('+plans.length+')</h3><div id="lpll-list"></div></div>';
    if(!plans.length){$("lpll-list").innerHTML='<p style="color:#64748b;padding:20px">No plans.</p>';return;}

    var root=$("lpll-list");
    plans.forEach(function(p){
      var f=p.features||{};
      var card=El("div",{style:"background:#fff;border:1px solid #e2e8f0;border-radius:10px;padding:18px;margin-bottom:12px"});
      
      // Header row
      var hdr=El("div",{style:"display:flex;justify-content:space-between;align-items:center;margin-bottom:12px"});
      hdr.innerHTML='<div><strong style="font-size:16px;color:#1e1b4b">'+X(p.name)+'</strong><span style="margin-left:10px;font-size:12px;color:#94a3b8">/'+X(p.slug)+'</span></div><div style="display:flex;gap:8px;align-items:center"><span style="font-size:13px;font-weight:700;color:#4f46e5">$'+X(String(p.price||0))+'/mo</span>'+'</div>';
      card.appendChild(hdr);

      // Editable top-level fields
      var topFields=El("div",{style:"display:grid;grid-template-columns:repeat(4,1fr);gap:8px;margin-bottom:14px;padding:10px;background:#f8fafc;border-radius:8px"});
      topFields.appendChild(PFF("Name",p.id,"name",p.name));
      topFields.appendChild(PFF("Slug",p.id,"slug",p.slug));
      topFields.appendChild(PFF("Price ($)",p.id,"price",String(p.price||0),"number"));
      /* THE OPERATOR'S ONE WAY TO START SELLING (2026-11-22). `plans.purchase_url` is a hosted
         payment page (e.g. https://buy.stripe.com/...) that the till hands a buyer straight to, with
         no provider key at all - but nothing in the product could SET it, so every paid plan
         answered upgrade_path:"request" and the only way in was raw SQL. `PUT /api/v1/plans/{id}`
         already refuses a malformed link AND a link that does not resolve, and an empty box stays
         allowed (a plan sold another way carries no link). */
      topFields.appendChild(PFF("Payment link (hosted page)",p.id,"purchase_url",p.purchase_url||""));
      // A NULL limit column means UNLIMITED, so the box is left EMPTY (cron 2026-10-13):
      // `String(p.max_leads||"0")` rendered NULL as 0, and this form sends every field it renders.
      topFields.appendChild(PFF("Max Leads",p.id,"max_leads",p.max_leads==null?"":String(p.max_leads),"number"));
      topFields.appendChild(PFF("Max Tags",p.id,"max_tags",p.max_tags==null?"":String(p.max_tags),"number"));
      // REMOVED (kanban t_ac9bc1e5): a "Max Users" box. `features.max_users` is read by NOTHING in
      // src/ (grep 2026-10-13: 0 files), has no `plans` column and is not a feature_registry::SPECS
      // key — an operator's number landed in the plan's features jsonb and changed nothing anywhere.
      // The seat limit this service DOES enforce is the canonical key `max_team_members` (its own
      // plan column); a panel control for it is a separate change, and this box was not it.
      // kanban t_ac9bc1e5: this box wrote features.max_kinetic_cards, a key NOTHING reads — the
      // enforced card limit is the plan COLUMN max_cards (features::limit_column -> "max_cards";
      // feature_registry key max_cards; gate POST /api/v1/kinetic/cards). It is now sent as the
      // top-level column field. Same NULL rule as Max Leads above: NULL column = UNLIMITED, so the
      // box is left EMPTY and a blank box omits the key (update_plan keeps the stored value).
      topFields.appendChild(PFF("Max Cards",p.id,"max_cards",p.max_cards==null?"":String(p.max_cards),"number"));
      // REMOVED (kanban t_ac9bc1e5): a "CTA Buttons" box (`features.kinetic_cta_buttons_max`).
      // Same measurement as the Max Users box above: 0 readers in src/, no `plans` column, and the
      // app's own served admin guide lists it among the RETIRED pre-registry feature keys (its live
      // feature table carries max_cards / max_leads / max_tags, not this). What the panel offers now
      // is exactly the set of limits this service resolves and enforces.
      card.appendChild(topFields);

      // Booleans
      var bools=El("div",{style:"margin-bottom:4px"});
      bools.appendChild(El("p",{style:"font-size:11px;font-weight:600;color:#64748b;margin-bottom:8px"},"Flags"));
      var bg=El("div",{style:"display:grid;grid-template-columns:repeat(4,1fr);gap:4px;margin-bottom:10px"});
      [{k:"has_dual_routing",l:"Dual Routing"},{k:"has_multi_tenant",l:"Multi-Tenant"},{k:"has_white_label",l:"White Label"}].forEach(function(fb){
        // kanban t_382c37c0: the arguments were shifted one slot (prefix=fb.k, key=fb.l, label=<bool>,
        // checked=undefined), so the three Flags checkboxes carried the LABEL as their data-key, drew
        // the boolean as their label text, and — with the null-attribute bug — were always TICKED.
        // PFC(pid, prefix, key, label, checked) with no prefix maps them to the top-level plan fields.
        bg.appendChild(PFC(p.id,null,fb.k,fb.l,!!p[fb.k]));
      });
      bools.appendChild(bg);
      card.appendChild(bools);

      // Feature toggles
      var ft=El("div",{style:"margin-bottom:10px"});
      ft.appendChild(El("p",{style:"font-size:11px;font-weight:600;color:#64748b;margin-bottom:8px"},"Features"));
      var fg=El("div",{style:"display:grid;grid-template-columns:repeat(4,1fr);gap:4px"});
      var featList=[
        {k:"kinetic_branding",l:"Card Branding"},
        {k:"kinetic_custom_colors",l:"Custom Colors"},
        {k:"kinetic_custom_domain",l:"Custom Domain"},
        {k:"kinetic_video",l:"Video Embed"},
        {k:"kinetic_minipage",l:"Mini Pages"},
        {k:"kinetic_minifunnel",l:"Mini Funnels"},
        {k:"kinetic_source_tracking",l:"Source Tracking"},
        {k:"kinetic_analytics",l:"Analytics"},
        {k:"kinetic_theme_templates",l:"Theme Templates"},
        {k:"analytics",l:"Global Analytics"},
        {k:"import_export",l:"Import/Export"},
        {k:"dedicated_support",l:"Dedicated Support"},
        {k:"white_label",l:"White Label"},
        {k:"kinetic_social_links_max",l:"Social Links"},
        {k:"kinetic_plan",l:"Plan Selector"},
      ];
      featList.forEach(function(fb){
        fg.appendChild(PFC(p.id,(fb.k==="kinetic_social_links_max"?"features":null),fb.k,fb.l,(fb.k==="kinetic_social_links_max"?f[fb.k]:!!f[fb.k])));
      });
      ft.appendChild(fg);
      card.appendChild(ft);

      // CTA text
      var ctDiv=El("div",{style:"padding:8px;background:#f8fafc;border-radius:6px;margin-bottom:8px"});
      ctDiv.appendChild(PFF("CTA Text",p.id,"kinetic_cta_text",f.kinetic_cta_text||"Claim Your {{type}}"));
      card.appendChild(ctDiv);

      // Save button
      var act=El("div",{style:"display:flex;gap:8px;align-items:center"});
      act.appendChild(El("button",{"class":"btn",onclick:function(){SP(p.id)}},"Save "+X(p.name)));
      var sg=El("span",{style:"font-size:11px;color:#94a3b8"});
      act.appendChild(sg);
      card.appendChild(act);
      card._status=sg;
      card._pid=p.id;
      
      root.appendChild(card);
    });
  });
}

// Plan field — inline editable input
function PFF(label,pid,key,val,type){
  var d=El("div",{style:"display:flex;flex-direction:column;gap:2px"});
  d.appendChild(El("label",{style:"font-size:10px;color:#64748b;font-weight:600"},label));
  var inp=El("input",{type:type||"text",value:val||"",style:"padding:4px 6px;border:1px solid #d1d5db;border-radius:4px;font-size:11px",placeholder:label});
  /* kanban t_72e1fae7: a number box accepts ANY decimal. step=1 (the browser's default for
     type=number) marked a 4-place price as invalid, and the value still went out. */
  if((type||"text")==="number"){ inp.setAttribute("step","any"); inp.setAttribute("inputmode","decimal"); }
  inp.setAttribute("data-plan",pid);
  inp.setAttribute("data-key",key);
  d.appendChild(inp);
  return d;
}
// Plan feature checkbox
function PFC(pid,prefix,key,label,checked){
  var d=El("label",{style:"display:flex;align-items:center;gap:4px;font-size:11px;color:#334155;cursor:pointer;padding:2px 4px;border-radius:4px"});
  var cb=El("input",{type:"checkbox",checked:checked?"checked":null,style:"width:14px;height:14px"});
  cb.setAttribute("data-plan",pid);
  cb.setAttribute("data-key",key);
  if(prefix) cb.setAttribute("data-prefix",prefix);
  d.appendChild(cb);
  d.appendChild(document.createTextNode(label));
  return d;
}

// Save plan
function SP(pid){
  var d={};
  var feats={};
  var badMoney="";
  document.querySelectorAll('[data-plan="'+pid+'"]').forEach(function(el){
    var k=el.getAttribute("data-key");
    var v; var isCB=el.type==="checkbox";
    if(isCB){
      v=el.checked;
      var pf=el.getAttribute("data-prefix");
      if(pf==="features"){feats[k]=v;return;}
    }else{
      var nt=el.type;
      if(nt==="number"){
        /* An EMPTY limit box means "not set", not zero. `parseFloat(el.value)||0` wrote 0 for a
           blank box, and this form sends EVERY field it renders - so pressing Save on a plan whose
           max_leads/max_tags column is NULL (unlimited) rewrote it as 0 ("None", which the gate
           REFUSES). Omit the key instead: update_plan keeps the stored value when a field is absent
           (`.or(existing)`), which is what the admin console's own plan editor already relies on. */
        if(String(el.value).trim()===""){return;}
        /* MONEY BOXES (kanban t_72e1fae7): the price and annual price go out as the TEXT that was
           typed, so the server parses the exact decimal. parseFloat here was the weak spot — it
           turned the operator's digits into a binary float before the exact-decimal code saw them.
           Up to four decimal places is what the columns store; more is refused, not rounded. */
        if(k==="price"||k==="annual_price"){
          var mt=String(el.value).trim();
          if(!/^\d+(\.\d{1,4})?$/.test(mt)){
            badMoney=(k==="price"?"Price":"Annual price")+" must be a number with up to 4 decimal places, for example 1234.5678";
            return;
          }
          v=mt;
        } else {
          v=parseFloat(el.value); if(isNaN(v))v=0; if(v===-1)v=-1;
        }
      }
      else v=el.value;
    }
    // Map features.* fields
    // `max_users` is gone from this list with its box (kanban t_ac9bc1e5): no element carries that
    // data-key any more, and the key resolved to nothing, so routing it into `features` only ever
    // wrote dead data.
    if(k.startsWith("kinetic_")||k==="analytics"||k==="import_export"||k==="dedicated_support"||k==="white_label"){
      if(!isCB&&k!=="kinetic_cta_text") feats[k]=v;
      else if(k==="kinetic_cta_text") feats[k]=v;
    }else{
      d[k]=v;
    }
  });
  d.features=feats;
  if(badMoney){ showMsg(badMoney,"me"); return; }

  showMsg("Saving...","mi");
  api("/api/v1/plans/"+pid,{method:"PUT",body:JSON.stringify(d)}).then(function(){
    showMsg("Plan saved!","mk");
    setTimeout(function(){$("mm").className="msg"},2000);
  }).catch(function(e){showMsg(e.message||"Save failed","me")});
}


/* === WEBHOOKS === */
/* Row cache for the editor (kanban t_9ae9e586). GET /api/v1/webhooks/:id is NOT a route (405, and
   no surface calls it) and `list_webhooks` is SELECT *, so the row the list already holds carries
   every field the form renders. Edit therefore costs no request of its own and cannot disagree with
   the row the operator clicked. */
function CPLAN(){
  O("Cancel your plan?", function(){
    $("mb").innerHTML=dzBody("CLOSE","This will stop:",
      ["Your sign-in, on every device",
       "Every API key, so connected tools stop working",
       "The plan's paid features, from today"],
      "your data. Nothing is deleted for 30 days, so support can restore the account if you change your mind. If nobody does, the workspace and its data are deleted automatically on day 30.");
    var f=$("mf");
    f.appendChild(El("button",{"class":"btn btn-o",onclick:C},"Keep my plan"));
    var go=El("button",{"class":"btn btn-danger"},"Cancel plan");
    f.appendChild(go);
    dzWire("CLOSE", go);
    go.onclick=function(){
      var pw=(($("dz-pw")||{}).value||""), w=(($("dz-word")||{}).value||"").trim();
      if(!pw||w!=="CLOSE"){ pfMsg("mm","Enter your password and type CLOSE","me"); return; }
      go.disabled=true; go.textContent="Cancelling...";
      window.__dzDone=true;
      fetch("/api/v1/auth/close-account",{method:"POST",
          headers:{"Content-Type":"application/json","Authorization":"Bearer "+T},
          body:JSON.stringify({password:pw,confirm:w})})
        .then(function(r){return r.text().then(function(t){var d=null;try{d=JSON.parse(t)}catch(e){}
          if(!r.ok) throw Error((d&&(d.message||(typeof d.error==="string"?d.error:"")))||("Error "+r.status));
          return d||{};})})
        .then(function(){
          /* The session line has already moved, so this tab's bearer is dead. */
          dzSignOutTo("/logout.html?closed=1");
        })
        .catch(function(e){
          go.disabled=false; go.textContent="Cancel plan";
          window.__dzDone=false;
          pfMsg("mm",(e&&e.message)||"Could not cancel the plan","me");
        });
    };
  });
}
/* DELETE ACCOUNT AND DATA — permanent. The dialog states what goes and what is KEPT (invoices, for
   tax) BEFORE anything is pressed, so nobody discovers the exception afterwards. */
function EDDEL(){
  O("Delete account and data?", function(){
    $("mb").innerHTML=dzBody("DELETE","This will delete:",
      ["This workspace and every record in it: leads, campaigns, tags, tag rules, funnels, cards, QR codes, lead forms and webhooks",
       "Your team members and their sign-ins, your inbox mail and its attachments",
       "Your profile picture and logo, and your connected providers' stored settings and secrets",
       "Every API key and every session, and the audit trail (one line recording that the deletion happened is kept)"],
      "your invoices. Tax law requires us to keep them, so they stay, detached from your workspace name. Everything else above is destroyed and cannot be restored.");
    var f=$("mf");
    f.appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    var go=El("button",{"class":"btn btn-danger"},"Delete permanently");
    f.appendChild(go);
    dzWire("DELETE", go);
    go.onclick=function(){
      var pw=(($("dz-pw")||{}).value||""), w=(($("dz-word")||{}).value||"").trim();
      if(!pw||w!=="DELETE"){ pfMsg("mm","Enter your password and type DELETE","me"); return; }
      go.disabled=true; go.textContent="Deleting...";
      /* Stop the console's own 401 arm from bouncing us: the workspace is about to stop existing, so
         every other read in flight will answer 401, and their handler would race the landing page.
         Reset in the catch so a refusal still behaves normally. */
      window.__dzDone=true;
      fetch("/api/v1/auth/erase-data",{method:"POST",
          headers:{"Content-Type":"application/json","Authorization":"Bearer "+T},
          body:JSON.stringify({password:pw,confirm:w})})
        .then(function(r){return r.text().then(function(t){var d=null;try{d=JSON.parse(t)}catch(e){}
          if(!r.ok) throw Error((d&&(d.message||(typeof d.error==="string"?d.error:"")))||("Error "+r.status));
          return d||{};})})
        .then(function(d){
          /* The workspace and this session are gone server-side: drop the token, then land on the
             plain page that states what happened and when. */
          var at=(d&&d.erased_at)||new Date().toISOString();
          dzSignOutTo("/logout.html?erased=1&at="+encodeURIComponent(at));
        })
        .catch(function(e){
          go.disabled=false; go.textContent="Delete permanently";
          window.__dzDone=false;
          pfMsg("mm",(e&&e.message)||"Could not delete the workspace","me");
        });
    };
  });
}
function UPF(){
  var f=$("pf-file"), file=f&&f.files?f.files[0]:null;
  if(!file){ pfMsg("pf-avmsg","Choose an image first","me"); return; }
  if(file.size>MAXIMG){ pfMsg("pf-avmsg","That image is too large — 2 MB maximum","me"); return; }
  var fd=new FormData(); fd.append("file",file);
  pfMsg("pf-avmsg","Uploading...","mi");
  fetch("/api/v1/auth/avatar",{method:"POST",headers:{"Authorization":"Bearer "+T},body:fd})
    .then(function(r){
      return r.text().then(function(t){
        var d=null; try{ d=JSON.parse(t); }catch(err){}
        if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
        return d||{};
      });
    })
    .then(function(d){
      if(d.avatar_url) U.avatar_url=d.avatar_url;
      var im=$("pf-av"), ph=$("pf-avph"), del=$("pf-avdel");
      if(im){ im.src=U.avatar_url; im.style.display="block"; }
      if(ph) ph.style.display="none";
      // The Remove control is painted hidden when the screen loads with no picture; an upload makes
      // one exist, so reveal it here rather than making the operator reopen the tab.
      if(del) del.style.display="";
      if($("pf-file")) $("pf-file").value="";
      renderAvatar();
      pfMsg("pf-avmsg","Picture updated","ms");
    })
    .catch(function(e){ pfMsg("pf-avmsg",(e&&e.message)||"Upload failed","me"); });
}
/* The REMOVAL twin of UPF. Until this existed the picture could only ever be REPLACED (the upload
   upserts), so an operator who wanted their initials back had no way to ask. The route is an
   authenticated DELETE on the caller's OWN row, so nothing but the session decides whose picture
   goes; the button is rendered only while a picture exists. */
function RPF(){
  if(!(U&&U.avatar_url)){ pfMsg("pf-avmsg","There is no picture to remove","me"); return; }
  if(!window.confirm("Remove your profile picture?")) return;
  pfMsg("pf-avmsg","Removing...","mi");
  fetch("/api/v1/auth/avatar",{method:"DELETE",headers:{"Authorization":"Bearer "+T}})
    .then(function(r){
      return r.text().then(function(t){
        var d=null; try{ d=JSON.parse(t); }catch(err){}
        if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
        return d||{};
      });
    })
    .then(function(){
      U.avatar_url="";
      var im=$("pf-av"), ph=$("pf-avph"), del=$("pf-avdel");
      if(im){ im.removeAttribute("src"); im.style.display="none"; }
      if(ph){ ph.style.display="flex"; }
      if(del) del.style.display="none";
      renderAvatar();
      pfMsg("pf-avmsg","Picture removed","ms");
    })
    .catch(function(e){ pfMsg("pf-avmsg",(e&&e.message)||"Remove failed","me"); });
}

/* === Email branding (kanban t_c06a32eb) =====================================================
   The logo + brand name every transactional email from THIS workspace carries (the sign-in details
   at signup, the password reset). Two writes, two owners:
     * brand_name / brand_color -> PUT /api/v1/settings {key:"email_branding"} (validated server-side)
     * logo_url                -> POST|DELETE /api/v1/settings/branding/logo (the only writer)
   The server keeps the stored logo_url when the Save below posts a document without it, so a stale
   echo can never un-reference a logo that is still there. */
function LBM(t,kind){
  var m=$("lm-brand-msg"); if(!m) return;
  m.style.color=(kind==="e"?"#dc2626":(kind==="s"?"#16a34a":"#64748b"));
  m.textContent=t;
}
function SLB(){
  var n=(($("lm-bn")||{}).value||"").trim(), c=(($("lm-bc")||{}).value||"#4f46e5");
  LBM("Saving...","i");
  api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"email_branding",value:{brand_name:n,brand_color:c}})})
    .then(function(){ LBM("Branding saved","s"); PBEX(); })
    .catch(function(e){ LBM((e&&e.message)||"Could not save","e"); });
}
function ULB(){
  var f=$("lm-logo"), file=f&&f.files?f.files[0]:null;
  if(!file){ LBM("Choose an image first","e"); return; }
  if(file.size>MAXIMG){ LBM("That image is too large — 2 MB maximum","e"); return; }
  var fd=new FormData(); fd.append("file",file);
  LBM("Uploading...","i");
  fetch("/api/v1/settings/branding/logo",{method:"POST",headers:{"Authorization":"Bearer "+T},body:fd})
    .then(function(r){
      return r.text().then(function(t){
        var d=null; try{ d=JSON.parse(t); }catch(err){}
        if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
        return d||{};
      });
    })
    .then(function(d){
      var im=$("lm-logo-prev");
      if(im&&d.logo_url){ im.src=d.logo_url; im.style.display="block"; }
      if($("lm-logo")) $("lm-logo").value="";
      LBM("Logo uploaded","s"); PBEX();
    })
    .catch(function(e){ LBM((e&&e.message)||"Upload failed","e"); });
}
// This pane used to DRAW the header in JS (a mirror of Branding::header_html), so what a customer
// read could describe a header the mailer never emits. It now shows the sender's own rendered
// message (PBEX below), which is the only thing that cannot drift: same template, same merge
// fields, same branding header — returned, never mailed. Removed with the pane that called it.
function DLB(){
  LBM("Removing...","i");
  api("/api/v1/settings/branding/logo",{method:"DELETE"})
    .then(function(){
      var im=$("lm-logo-prev"); if(im){ im.style.display="none"; im.removeAttribute("src"); }
      LBM("Logo removed","s"); PBEX();
    })
    .catch(function(e){ LBM((e&&e.message)||"Could not remove the logo","e"); });
}
// The operator's own INBOX proof (cron 2026-10-23): the on-screen sample above shows the header the
// app will build, but only a real message proves the branding survives the mail path. The route
// takes no body and always addresses the caller, so this cannot mail anyone else; a reserved test
// address comes back `sent:false` with the reason instead of a false "sent".
// The exact bytes the mail path emits, RENDERED BY THE SERVER and returned (cron 2026-10-28, the
// same arm WorkflowSwift / ADASwift / IncentiveSwift carry). The box above is drawn by this
// browser, so it can describe a header the mailer never emits; this shows the real message -- same
// template, same merge fields, same branding header. Nothing is mailed and nowhere else can it go:
// the recipient is the caller's own row. NO ledger row is written by a render, so this cannot be
// mistaken for a send.
function PBEX(){
  var box=$("lm-exact");
  if(!box) return;
  box.style.display="block";
  box.innerHTML='<div style="font-size:12px;color:#64748b;padding:6px 0">Rendering the exact email...</div>';
  api("/api/v1/settings/branding/preview-body")
    .then(function(d){
      d=d||{};
      var esc=function(t){ return String(t||"").replace(/[&<>]/g,function(c){ return {"&":"&amp;","<":"&lt;",">":"&gt;"}[c]; }); };
      box.innerHTML="";
      var sub=El("div",{style:"font:600 12px/1.4 -apple-system,Segoe UI,Roboto,sans-serif;color:#334155;padding:8px 10px;background:#f1f5f9;border:1px solid #e2e8f0;border-bottom:0;border-radius:8px 8px 0 0"},"Subject: "+(d.subject||"(no subject)"));
      var fr=El("iframe",{title:"The exact email this workspace sends",style:"width:100%;height:440px;border:1px solid #e2e8f0;border-radius:0 0 8px 8px;background:#fff"});
      fr.setAttribute("sandbox","");
      fr.setAttribute("srcdoc", d.html || ('<pre style="font:13px/1.5 -apple-system,Segoe UI,Roboto,sans-serif;white-space:pre-wrap;padding:16px;color:#111827">'+esc(d.text)+"</pre>"));
      box.appendChild(sub);
      box.appendChild(fr);
      LBM(d.logo_is_own
        ? "That is the exact mail, with your own logo and name at the top of it."
        : (d.branded
          ? "That is the exact mail. Your branding has no logo yet, so the header carries the FunnelSwift wordmark."
          : "That is the exact mail. Nothing is branded yet, so it carries the FunnelSwift identity."),"i");
    })
    .catch(function(e){
      box.innerHTML='<div style="font-size:12px;color:#dc2626">Could not render the exact email: '+((e&&e.message)||"unknown error")+'</div>';
    });
}
function PBE(){
  LBM("Sending a preview to your own address...","i");
  api("/api/v1/settings/branding/preview",{method:"POST"})
    .then(function(d){
      d=d||{};
      LBM(d.detail||(d.sent?"Preview sent to your own address":"The preview was not sent"), d.sent?"s":"e");
    })
    .catch(function(e){ LBM((e&&e.message)||"Could not send the preview","e"); });
}

/* === Email provider — THIS WORKSPACE's own sending identity (kanban t_7ac7ceb5) =================
   The customer-facing half of `PUT /api/v1/settings {key:"email_config"}`. Before this card that
   route existed with NO screen: the Integration Center told a customer their email credential is
   read "from the Email Provider setting" and named a door only the platform admin could open.

   * The stored credential is CIPHERTEXT at rest (tenant_settings config-seal guard, migration 084)
     and the API returns it MASKED — the browser never receives it. An empty credential box means
     "leave the saved one alone", never "erase it" (the server restores the stored value for a blank
     or masked field): the copy on the card says so, because the opposite is what a user assumes.
   * What is in use RIGHT NOW is not computed here. Only the server's resolution order (own row →
     legacy rows → system row, and a half-filled own row FALLS THROUGH) matches what a send does, so
     this screen renders the answer from GET /api/v1/settings/email-config rather than guessing.
   * "Send test email" goes to the signed-in user's OWN address and is refused unless the workspace's
     own setting is the one in use — so this card cannot be used to send a message to anyone else,
     and cannot spend the installation's sending reputation. */
