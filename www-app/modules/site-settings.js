
/* === TENANTS (Full CRUD, DOM-based) === */
function LN(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/tenants").then(function(d){
    var all=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>Tenants ('+all.length+') <span id="ln-add-btn"></span></h3><div id="ln-search-wrap" style="margin-bottom:12px"></div><div id="ln-list"></div></div>';
    $("ln-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){ETN()}},"+ New tenant"));
    
    // Search bar
    var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search tenants by name or email..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".ln-row").forEach(function(r){
        var n=(r.getAttribute("data-name")||"").toLowerCase();
        var e=(r.getAttribute("data-email")||"").toLowerCase();
        r.style.display=(n.indexOf(q)>=0||e.indexOf(q)>=0)?"":"none";
      });
    };
    $("ln-search-wrap").appendChild(search);
    
    var list=$("ln-list");
    if(!all.length){list.innerHTML='<p style="color:#64748b;padding:10px">No tenants.</p>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Name</th><th>Email</th><th>Plan</th><th>Status</th><th></th></tr>';
    all.forEach(function(t){
      var pn=""; if(t.plan&&typeof t.plan==="object") pn=t.plan.plan_name||""; else if(t.plan) pn=String(t.plan);
      pn=String(pn||"").trim();
      /* A workspace with NO active subscription has no plan name to read, and this cell used to
         paint EMPTY — so the operator could not tell "no plan chosen yet" from "this column is
         broken". The tenant's OWN dashboard already says "No plan assigned" (paintPlan above) and
         the Plan dialog below already falls back to "None"; the operator's list was the one surface
         that said nothing (measured live 2026-10-30: 7 of 13 rows blank). Same words, in the
         install's warning colour, so the row is actionable. Nothing is invented here: a workspace
         on a real price-0 tier still reads its own tier name. */
      var noPlan=!pn;
      if(noPlan) pn="No plan assigned";
      var tr=El("tr",{"class":"ln-row"});
      tr.setAttribute("data-name",t.name||"");
      tr.setAttribute("data-email",t.owner_email||t.email||"");
      tr.innerHTML='<td><strong>'+X(t.name||"Unnamed")+'</strong></td><td>'+X(t.owner_email||t.email||"-")+'</td><td>'+(noPlan?'<span style="color:#92400e">'+X(pn)+'</span>':X(pn))+'</td><td><span style="color:'+(t.status==="active"?"#16a34a":"#64748b")+'">'+X(t.status||"active")+'</span></td><td style="white-space:nowrap"></td>';
      var td=tr.querySelectorAll("td")[4];
      td.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){impersonateTenant(t.id,X(t.name||"Unnamed"))}},"\u{1F464} Login As"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){ET(t.id,pn)}},"Plan"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){ETN(t.id)}},"Edit"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete workspace \""+X(t.name||"")+"\"? This removes its users, cards and leads. Permanent.")) api("/api/v1/tenants/"+t.id,{method:"DELETE"}).then(function(){S("tenants")});}},"Del"));
      tbl.appendChild(tr);
    });
    list.appendChild(tbl);
  });
}
function ET(tid,pn){
  api("/api/v1/plans").then(function(d){
    var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    O("Assign Plan", function(){
      var cur=String(pn||"").trim();
      $("mb").innerHTML='<div class="fld"><label>Current Plan: '+X(cur||"No plan assigned")+'</label></div>';
      var sel=El("select",{id:"ep-plan"});
      /* The control used to open with the FIRST plan in /api/v1/plans already selected, so pressing
         "Assign Plan" without touching it silently moved the workspace onto whatever the list
         returned first (measured 2026-10-30 on this screen: 7 of 13 workspaces have no subscription,
         so the most likely operator visit is exactly the one that would overwrite a real plan with
         an arbitrary one). An empty value means "nobody has chosen yet": the placeholder is first
         and selected, the workspace's own current tier is preselected when there is one, and Assign
         refuses in-panel until a real choice exists. */
      sel.appendChild(El("option",{value:""},"\u2014 choose a plan \u2014"));
      a.forEach(function(p){
        var o=El("option",{value:p.id},X(p.name)+" ($"+(p.price||0)+"/"+(p.billing_interval||"month")+")");
        if(cur && String(p.name||"").trim()===cur) o.selected=true;
        sel.appendChild(o);
      });
      $("mb").appendChild(ff("Select Plan", sel));
      $("mb").appendChild(El("div",{id:"ep-plan-warn","style":"display:none;color:#b45309;font-size:12px;margin-top:8px"},
        "Choose a plan first \u2014 nothing has been changed."));
      $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
      $("mf").appendChild(El("button",{"class":"btn",onclick:function(){
        if(!$("ep-plan").value){ var w=$("ep-plan-warn"); if(w) w.style.display="block"; return; }
        SET(tid);
      }},"Assign Plan"));
    });
  });
}
function SET(tid){
  var pid=$("ep-plan").value;
  api("/api/v1/tenants/"+tid,{method:"PUT",body:JSON.stringify({plan_id:pid})}).then(function(){C();S("tenants")}).catch(function(e){showMsg(e.message||"Save failed","me")});
}
function ETN(id){
  if(id) api("/api/v1/tenants/"+id).then(function(t){RTN(id,t)});
  else RTN(null,{status:"active"});
}
function RTN(id,t){
  O(id?"Edit Tenant":"Add Tenant", function(){
    var mb=$("mb");
    mb.appendChild(ff("Name", El("input",{id:"fn",value:t.name||""})));
    var emf=ff("Email", El("input",{id:"fe",value:t.email||""}));
    // The address on this field is not a label: it becomes the workspace OWNER'S login and their
    // password is emailed to it (measured defect 2026-11-14: the form stored the address and minted
    // no account, so "Xride Drivers" sat live with no user who could sign in).
    emf.appendChild(El("div",{"style":"font-size:12px;opacity:.7;margin-top:4px"},
      "This becomes the workspace owner's login and their password is emailed to it. Leave it blank only for a workspace nobody signs in to."));
    mb.appendChild(emf);
    mb.appendChild(ff("Slug", El("input",{id:"fs",value:t.slug||""})));
    var fst=El("select",{id:"fst"});
    fst.appendChild(El("option",{value:"active"},"Active"));
    fst.appendChild(El("option",{value:"inactive"},"Inactive"));
    // kanban t_2a557c30: set the value directly. `El()` writes a null attribute value as the literal
    // string "null", and a PRESENT `selected` attribute means selected — so BOTH options ended up
    // with one and the browser kept the last ("Inactive") for every tenant, active ones included.
    // With `tenants.status` now real, saving that modal without touching Status retired the tenant.
    fst.value = t.status === "inactive" ? "inactive" : "active";
    // kanban t_af890bbf: the dropdown is a LOCKOUT SWITCH, not a label — say so where it is used,
    // because the 403 the customer sees is the only other warning (docs/ADMIN_GUIDE.md → Workspace Status).
    var stf = ff("Status", fst);
    stf.appendChild(El("div",{"style":"font-size:12px;opacity:.7;margin-top:4px"},
      "Inactive ends this workspace\u2019s logins immediately, existing sessions included. Its public cards keep serving."));
    mb.appendChild(stf);
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){STN(id)}},(id?"Save":"Create")));
  });
}
function STN(id){
  var d={name:$("fn").value, email:$("fe").value, slug:$("fs").value, status:$("fst").value};
  if(!d.name||!d.name.trim()){showMsg("Name is required","me");return;}
  var mu=id?"PUT":"POST", u=id?"/api/v1/tenants/"+id:"/api/v1/tenants";
  showMsg("Saving...","mi");
  api(u,{method:mu,body:JSON.stringify(d)}).then(function(r){
    C();S("tenants");
    // Create answers with what happened to the owner's login: `credentials_emailed`, `withheld`
    // (reserved test address, nothing sent) or `handover_password` (the mail failed or was withheld,
    // so the operator has to hand the password over themselves). A silent close is what let a
    // workspace be created with no account at all for two days unnoticed.
    if(!id&&r&&r.message){
      var t=r.message;
      if(r.handover_password){t+="\n\nHand this password to the owner:\n"+r.handover_password;}
      alert(t);
    }
  }).catch(function(e){showMsg(e.message||"Save failed","me")});
}
function DTN(id,name){if(confirm("Delete tenant "+name+"? Cannot undo.")) api("/api/v1/tenants/"+id,{method:"DELETE"}).then(function(){S("tenants")});}

/* === IMPERSONATION === */
var impressOriginalToken=null;
function impersonateTenant(id,name){
  if(!id){alert("Invalid tenant ID");return;}
  showMsg("Impersonating "+X(name)+"...","mi");
  api("/api/v1/admin/impersonate",{method:"POST",body:JSON.stringify({account_id:id})}).then(function(r){
    var token=r.token||r.impersonation_token;
    if(!token){showMsg("No token returned","me");return;}
    impressOriginalToken=T;
    T=token;
    localStorage.setItem("ws_fs_token",token);
    localStorage.setItem("ws_fs_original_token",impressOriginalToken);
    showBanner(name);
    S("dashboard");
  }).catch(function(e){showMsg(e.message||"Impersonation failed","me")});
}
function showBanner(name){
  var b=document.getElementById("imp-banner");
  if(!b){
    b=document.createElement("div");
    b.id="imp-banner";
    b.innerHTML='<div style="background:#e11d48;color:#fff;padding:8px 24px;font-size:13px;font-weight:600;display:flex;justify-content:center;align-items:center;gap:12px">\u26A0\uFE0F Impersonating: <span id="imp-name"></span> <button id="imp-stop" style="background:#fff;color:#e11d48;border:none;border-radius:4px;padding:4px 12px;font-size:12px;font-weight:600;cursor:pointer">Stop</button></div>';
    var header=document.querySelector(".header");
    header.parentNode.insertBefore(b,header);
  }
  document.getElementById("imp-name").textContent=name||"Unknown";
  document.getElementById("imp-stop").onclick=stopImpersonation;
}
function stopImpersonation(){
  // POST /api/v1/admin/stop-impersonation had no caller anywhere, which left the server
  // side of an impersonation session unaware it had ended (kanban t_4cc3f695).
  try{ api("/api/v1/admin/stop-impersonation",{method:"POST"}).catch(function(){}); }catch(e){}
  var orig=localStorage.getItem("ws_fs_original_token");
  if(orig){T=orig;localStorage.setItem("ws_fs_token",orig);}
  localStorage.removeItem("ws_fs_original_token");
  impressOriginalToken=null;
  var b=document.getElementById("imp-banner");
  if(b) b.remove();
  location.reload();
}
// Check for impersonation on page load
(function(){
  var tok=localStorage.getItem("ws_fs_token");
  if(tok){
    try{
      var payload=JSON.parse(atob(tok.split(".")[1]));
      if(payload.impersonating){
        T=tok;
        showBanner(payload.email||payload.sub||"Unknown");
      }
    }catch(e){}
  }
})();

/* === AFFILIATES === */
/* === AFFILIATE LEADS (David, 2026-09-28) =====================================================
   "The admin should see all the affiliate leads and which affiliate they belong to. Direct signups
   show system. And a column for whether the lead themselves became an affiliate."

   ONE server call returns the rows AND the totals, so the headline numbers can never disagree with
   the table under them. That call is programme-wide on purpose: these leads are stored under the
   AFFILIATES' own tenants, so a tenant-scoped read would show the platform admin an empty screen
   forever, however many leads the programme produced.
*/
/* The plan a referred lead is on, and the DATED movement that put them there. David asked for the
   upgrade to be visible here AND on the affiliate's own dashboard, and for the date to be recorded
   on both an upgrade and a downgrade. Both screens read the same endpoint and the same
   `affiliate_plan_movements` rows, so they cannot disagree. */
var LEPSTATE={provider:"platform",vals:{},own:null,effective:null};
var LEP_KEYS=["from_name","from_address","api_key","domain","api_url","smtp_host","smtp_port","smtp_username","smtp_password","smtp_encryption"];
function EPMSG(t,kind){
  var m=$("lep-msg"); if(!m) return;
  m.style.color=(kind==="e"?"#dc2626":(kind==="s"?"#16a34a":"#64748b"));
  m.textContent=t;
}
function EPP(v){
  LEP_KEYS.forEach(function(k){ var el=$("lep-"+k); if(el) LEPSTATE.vals[k]=(el.value||""); });
  LEPSTATE.provider=v;
  EPRFIELDS();
}
function EPRFIELDS(){
  var box=$("lep-fields"); if(!box) return;
  var v=LEPSTATE.provider, f=LEPSTATE.vals||{};
  var inp='style="width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"';
  if(v==="platform"){
    box.innerHTML='<p style="font-size:12px;color:#64748b;margin:8px 0 0">'
      +'Nothing of your own is stored: this workspace\'s email leaves through FunnelSwift\'s own mail service, with your email branding applied.</p>';
    return;
  }
  var h='';
  h+='<div class="fld"><label style="font-size:12px">From name</label><input id="lep-from_name" value="'+X(f.from_name||"")+'" placeholder="Your business name" '+inp+'></div>';
  h+='<div class="fld"><label style="font-size:12px">From address</label><input id="lep-from_address" value="'+X(f.from_address||"")+'" placeholder="you@yourdomain.com" '+inp+'></div>';
  if(v==="smtp"){
    h+='<div class="fld"><label style="font-size:12px">SMTP host</label><input id="lep-smtp_host" value="'+X(f.smtp_host||"")+'" placeholder="smtp.yourdomain.com" '+inp+'></div>';
    h+='<div class="fld"><label style="font-size:12px">SMTP port</label><input id="lep-smtp_port" value="'+X(f.smtp_port||"")+'" placeholder="587" '+inp+'></div>';
    h+='<div class="fld"><label style="font-size:12px">SMTP username</label><input id="lep-smtp_username" value="'+X(f.smtp_username||"")+'" '+inp+'></div>';
    h+='<div class="fld"><label style="font-size:12px">SMTP password '+((f.smtp_password_set||f.password_set)?'(saved — leave blank to keep)':'')+'</label><input id="lep-smtp_password" type="password" autocomplete="new-password" value="" placeholder="'+((f.smtp_password_set||f.password_set)?"•••••••• saved":"SMTP password")+'" '+inp+'></div>';
    h+='<div class="fld"><label style="font-size:12px">Encryption</label><select id="lep-smtp_encryption" '+inp+'>';
    [["","Automatic"],["none","None"],["starttls","STARTTLS"],["tls","TLS"]].forEach(function(o){
      h+='<option value="'+X(o[0])+'"'+(String(f.smtp_encryption||"")===o[0]?" selected":"")+'>'+X(o[1])+'</option>';
    });
    h+='</select></div>';
  } else {
    if(v==="mailgun"){
      h+='<div class="fld"><label style="font-size:12px">Mailgun domain</label><input id="lep-domain" value="'+X(f.domain||"")+'" placeholder="mg.yourdomain.com" '+inp+'></div>';
      h+='<div class="fld"><label style="font-size:12px">API URL (optional)</label><input id="lep-api_url" value="'+X(f.api_url||"")+'" placeholder="https://api.mailgun.net/v3/…/messages" '+inp+'></div>';
    }
    h+='<div class="fld"><label style="font-size:12px">'+X(v==="sendgrid"?"SendGrid API key":(v==="sendiio"?"Sendiio API key":"Mailgun API key"))+' '+((f.api_key_set)?'(saved — leave blank to keep)':'')+'</label><input id="lep-api_key" type="password" autocomplete="new-password" value="" placeholder="'+(f.api_key_set?"•••••••• saved":"paste the provider key")+'" '+inp+'></div>';
  }
  box.innerHTML=h;
}
/* === Your mail — did it leave (2026-11-21) =====================================================
   Reads GET /api/v1/settings/mail-log (settings_handler::mail_log). The server decides the scope:
   rows addressed to this workspace's own users and leads, minus any address that also belongs to
   another workspace. Nothing is computed here beyond rendering. */
function MHLOAD(){
  var box=$("mh-body"); if(!box) return;
  api("/api/v1/settings/mail-log").then(function(d){
    var s=(d&&d.sends)||[];
    var failed=(d&&d.failed)||0;
    var head='<div style="margin-bottom:8px;padding:8px 10px;border-radius:6px;background:'+(failed>0?'#fef2f2':'#f0fdf4')+';color:'+(failed>0?'#b91c1c':'#15803d')+'">'
      +(failed>0?('\u274c '+failed+' message'+(failed===1?' was':'s were')+' refused in the last 30 days \u2014 those recipients received nothing.')
                :('\u2705 No message was refused in the last 30 days.'))
      +' <span style="color:#475569">\u00b7 '+((d&&d.sent)||0)+' delivered \u00b7 '+((d&&d.withheld)||0)+' not sent (reserved test address)</span></div>';
    if(!s.length){ box.innerHTML=head+'<div>No mail has been triggered by this workspace yet.</div>'; return; }
    var rows=s.slice(0,12).map(function(r){
      var col=r.status==="failed"?"#b91c1c":(r.status==="sent"?"#15803d":"#92400e");
      return '<tr><td style="padding:3px 6px;white-space:nowrap">'+X(String(r.at||"").replace("T"," ").slice(0,16))+'</td>'
        +'<td style="padding:3px 6px">'+X(r.to||"")+'</td>'
        +'<td style="padding:3px 6px">'+X(r.subject||"")+'</td>'
        +'<td style="padding:3px 6px;color:'+col+'">'+X(r.status||"")+(r.detail?'<div style="color:#64748b;font-size:11px">'+X(r.detail)+'</div>':'')+'</td></tr>';
    }).join("");
    box.innerHTML=head+'<table style="width:100%;border-collapse:collapse;font-size:12px"><thead><tr><th style="text-align:left;padding:3px 6px">When</th><th style="text-align:left;padding:3px 6px">To</th><th style="text-align:left;padding:3px 6px">Subject</th><th style="text-align:left;padding:3px 6px">Result</th></tr></thead><tbody>'+rows+'</tbody></table>';
  }).catch(function(e){ box.innerHTML='<span style="color:#b91c1c">'+X((e&&e.message)||"Could not read the mail history")+'</span>'; });
}
function EPLOAD(){
  api("/api/v1/settings/email-config").then(function(d){
    LEPSTATE.own=(d&&d.own&&typeof d.own==="object")?d.own:null;
    LEPSTATE.effective=(d&&d.effective)||null;
    var own=LEPSTATE.own, eff=LEPSTATE.effective||{};
    var stored=(own&&own.provider)?String(own.provider).toLowerCase():"platform";
    LEPSTATE.provider=stored;
    LEPSTATE.vals={};
    if(own){
      LEP_KEYS.forEach(function(k){ if(own[k]!==undefined&&own[k]!==null) LEPSTATE.vals[k]=own[k]; });
      /* The `_set` flags are what tell the form a credential is ALREADY stored (they are computed
         server-side from the OPENED value, so a row this deployment cannot open reports false).
         Without them the credential box renders as if nothing were saved and a user cannot tell a
         stored key from an empty one — measured on the live screen. */
      ["api_key_set","smtp_password_set","password_set","pass_set"].forEach(function(k){
        if(own[k]!==undefined&&own[k]!==null) LEPSTATE.vals[k]=own[k];
      });
      /* the credential arrives MASKED and stays out of the form: the box starts empty so that
         "leave the saved one alone" is the default, not a re-post of the mask. */
      LEPSTATE.vals.smtp_password=""; LEPSTATE.vals.api_key=""; }
    var sel=$("lep-provider"); if(sel) sel.value=stored;
    EPRFIELDS();
    var st=$("lep-status"); if(st){
      var what=eff.sender?(" — sender "+eff.sender):"";
      if(eff.source==="workspace") st.innerHTML='<strong style="color:#16a34a">Sending through your own '+X(String(eff.provider||"").toUpperCase())+'</strong>'+X(what);
      else if(eff.source==="system"){
        st.innerHTML='<strong>Sending through FunnelSwift\'s own mail service</strong>'+X(what)
          +X(own?' — the provider saved below is incomplete, so it is not being used yet.':' — nothing of your own is stored.');
      } else st.innerHTML='<strong style="color:#b45309">No email provider is configured on this installation.</strong>';
    }
    var rm=$("lep-remove"); if(rm) rm.style.display=own?"":"none";
  }).catch(function(e){ EPMSG("Could not read the email provider: "+((e&&e.message)||e),"e"); });
}
function SEP(){
  var v=LEPSTATE.provider;
  if(v==="platform"){
    if(!confirm("Remove your workspace's own email provider and go back to FunnelSwift's mail service?"))return;
    EPMSG("Saving...","i");
    api("/api/v1/settings/email-config",{method:"DELETE"})
      .then(function(r){
        /* The answer names what was actually cleared and which configuration a send would use next,
           so the message can never claim a state the server did not reach. */
        var n=(r&&r.removed&&r.removed.length)||0;
        var eff=(r&&r.effective&&r.effective.source)||"system";
        var tail=eff==="system"?(" — this workspace is back on FunnelSwift's mail service")
               :eff==="workspace"?(" — another saved mail setting is still in use; check the fields below")
               :(" — no email provider is configured on this installation");
        EPMSG("Removed "+(n?(n+" saved mail setting"+(n===1?"":"s")):"nothing")+tail,"s"); EPLOAD(); })
      .catch(function(e){ EPMSG((e&&e.message)||"Could not remove it","e"); });
    return;
  }
  var doc={provider:v};
  ["from_name","from_address","domain","api_url","smtp_host","smtp_username","smtp_encryption"].forEach(function(k){
    var el=$("lep-"+k); if(el) doc[k]=(el.value||"").trim();
  });
  var port=($("lep-smtp_port")||{}).value;
  if(port!==undefined&&String(port).trim()!=="") doc.smtp_port=parseInt(String(port).trim(),10);
  ["api_key","smtp_password"].forEach(function(k){ var el=$("lep-"+k); if(el&&el.value) doc[k]=el.value; });
  EPMSG("Saving...","i");
  api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"email_config",value:doc})})
    .then(function(){ EPMSG("Saved","s"); EPLOAD(); })
    .catch(function(e){ EPMSG((e&&e.message)||"Could not save","e"); });
}
function TEP(){
  EPMSG("Sending a test to your sign-in address...","i");
  api("/api/v1/settings/email-config/test",{method:"POST",body:"{}"})
    .then(function(r){
      var d=(r&&r.detail)?r.detail:"";
      if(r&&r.success) EPMSG("Test sent — "+d+" (a provider accepting the message is not proof of delivery; check the inbox)","s");
      else EPMSG("Test not sent — "+d,"e");
    })
    .catch(function(e){ EPMSG((e&&e.message)||"Test failed","e"); });
}

/* Save the tenant's card subdomain through the VALIDATED door (2026-10-25).
   This button used to PUT /api/v1/settings {key:'subdomain'}, which wrote whatever it was
   given: it accepted `www` (a reserved hostname) and the 2-char placeholder `ss` that the
   row above pre-filled, while the Kinetic Cards door refused both. The kinetic route is the
   ONE writer with rules, so use it and show the server's own refusal. */
function saveSubdomain(){
  var el=document.getElementById('lmsd');
  var v=((el&&el.value)||'').trim().toLowerCase();
  if(!v){ showMsg('Type the subdomain you want first','e'); return; }
  api('/api/v1/kinetic/subdomain',{method:'PUT',body:JSON.stringify({subdomain:v})})
    .then(function(r){
      var got=(r&&r.subdomain)||v;
      var lab=document.getElementById('lmsd-label');
      if(lab) lab.textContent='kntcrd.com/'+got;
      showMsg('Saved — your link is https://kntcrd.com/'+got+' and every card nests under it','mk');
      setTimeout(function(){ var m=document.getElementById('mm'); if(m) m.className='msg'; },2000);
    })
    .catch(function(e){ showMsg((e&&e.message)||'That subdomain cannot be used','e'); });
}
/* === MCP — the fleet slot directly above Settings (docs/fleet-mcp-nav-convention.md)
   Point any MCP client at https://app.funnelswift.net/mcp with THIS workspace's API key as the
   Bearer token. That address is FunnelSwift's OWN door (`src/mcp.rs`, built on the shared mcp-door
   crate, kanban t_aeefb4fb): eleven reads plus twelve writes (create / update / archive for
   funnels, pages, leads and tags — kanban t_03af3510, fleet MCP standard §9), each scoped to the
   workspace that owns the key. There is no free-form SQL door and no operator tool: a key from
   another workspace gets not_found, exactly like a missing id, and a platform-admin action is
   refused. Archive means is_active=false (funnel, page) or status='archived' (lead); a tag has no
   archive state, so archive_tag only deletes when the caller passes hard_delete=true. Every write
   is recorded with the key id and the row id. The list below is the door's real registration list;
   `src/mcp_guard.rs` fails the test suite if the two drift. */

function LM(){
  api("/api/v1/settings").then(function(d){
    /* kanban t_619533e2: this screen reads and writes the CALLER'S OWN tenant_settings row, so it
       is a tenant screen and its heading has to say so. The old copy ("Global Settings" /
       "System-wide configuration") described the platform console, which is GET/PUT
       /api/v1/admin/site in www-admin — not this. */
    $("ct").innerHTML='<div class="cc"><h3>Settings</h3><p style="color:#64748b;font-size:12px;margin-bottom:12px">Your username and link, your custom domain, your lead pipeline and your email branding.</p><div id="lm-list"></div></div>';
    
    var list=$("lm-list");
    var sd=d.find(function(s){return s.key==="subdomain"})||{value:""};
    var cd=d.find(function(s){return s.key==="custom_domain"})||{value:""};
    var ls=d.find(function(s){return s.key==="lead_stages"});
    
    // Subdomain
    var sdDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    var sdHas=!!String(sd.value||'').trim();
    var sdLabel=sdHas?('kntcrd.com/'+X(sd.value)):'Not set yet — choose your username before publishing your first card';
    sdDiv.innerHTML='<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap"><div><strong style="font-size:13px">Your username &amp; link</strong><br><span id="lmsd-label" style="font-size:12px;color:#4f46e5">'+sdLabel+'</span></div><div style="display:flex;gap:6px;align-items:center"><span style="font-size:12px;color:#94a3b8">kntcrd.com/</span><input id="lmsd" value="'+X(sd.value||'')+'" placeholder="yourname" style="width:120px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px" aria-label="Your address"><button class="btn btn-sm" onclick="saveSubdomain()">Save</button><button class="btn btn-sm btn-o" onclick="if(typeof ADDR_open===\'function\')ADDR_open()">Address and domain</button></div></div>';
    list.appendChild(sdDiv);
    
    // Custom domain
    var cdDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    // The custom domain is READ here and CHANGED in the address step: it must be verified live
    // (kanban t_25c4a0d0), and this row used to write the setting through the generic /settings door,
    // which bypassed the uniqueness and verification rules entirely.
    cdDiv.innerHTML='<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap"><div><strong style="font-size:13px">Your own domain</strong><br><span style="font-size:11px;color:#94a3b8">'+(cd.value?X(cd.value):'None yet — add one if you want cards on a domain you own')+'</span></div><div><button class="btn btn-sm btn-o" onclick="if(typeof ADDR_open===\'function\')ADDR_open()">Set up</button></div></div>';
    list.appendChild(cdDiv);

    /* Affiliate payouts (operator, kanban t_bf3ee1c2). The rail that PAYS affiliates is separate from
       the processor that COLLECTS plan payments: this card shows the Connect account masked, the
       automatic-payout switch, the minimum, and a Pay-now control per affiliate. It renders only for
       an admin because the endpoints behind it are admin-only — a screen a tenant can see but cannot
       use would be a lie. */
    if(U&&U.is_admin){
      var poDiv=El("div",{id:"lm-payouts",style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
      poDiv.innerHTML='<strong style="font-size:13px">Affiliate payouts</strong>'
        +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">The Stripe Connect account that PAYS affiliates. Your collection processor is a different account and can never pay anyone from here. <a href="/guide-admin.html#paying-affiliates" target="_blank" rel="noopener" style="color:#4f46e5">How payouts work</a></p>'
        +'<div id="lm-payouts-body" class="loading">Loading...</div>';
      list.appendChild(poDiv);
      LMPAY();
    }

    /* Collection processor (kanban: GET|PUT /api/v1/payment-processors had no console caller).
       The account that CHARGES buyers for plans — deliberately separate from the Connect account
       that pays affiliates. Admin-only, because the endpoints behind it are admin-only. */
    if(U&&U.is_admin){
      var prDiv=El("div",{id:"lm-processors",style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
      prDiv.innerHTML='<strong style="font-size:13px">Payment processor (collects plan payments)</strong>'
        +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">The account that charges buyers for plans. Affiliate payouts are a separate account and never use this one.</p>'
        +'<div id="lm-processors-body" class="loading">Loading...</div>';
      list.appendChild(prDiv);
      LMPROC();
    }
    
    // Lead stages
    var lsVal=ls?ls.value:["New","Contacted","Qualified"];
    var lsDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    lsDiv.innerHTML='<div style="display:flex;justify-content:space-between;align-items:center"><div><strong style="font-size:13px">Lead Pipeline Stages</strong><br><span style="font-size:11px;color:#94a3b8">Click to edit</span></div><button class="btn btn-sm" onclick="S(\'lead-stages\')">Edit</button></div>';
    var stagesDisp=Array.isArray(lsVal)?lsVal.join(" → "):String(lsVal);
    lsDiv.appendChild(El("p",{style:"color:#4f46e5;font-size:12px;margin-top:8px;font-weight:500"},stagesDisp));
    list.appendChild(lsDiv);

    // Email branding (kanban t_c06a32eb). The document lives in tenant_settings under
    // `email_branding`, so this screen renders the values the server just returned — never a
    // hardcoded default — and the logo preview is the URL the upload route handed back.
    var brRaw=d.find(function(s){return s.key==="email_branding"});
    var br=(brRaw&&brRaw.value&&typeof brRaw.value==="object")?brRaw.value:{};
    var color=/^#[0-9a-fA-F]{6}$/.test(br.brand_color||"")?br.brand_color:"#4f46e5";
    var ebDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    ebDiv.innerHTML='<strong style="font-size:13px">Email branding</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">The logo and brand colour on every transactional email from this workspace (the sign-in details sent to a new user, and password resets) — and the same colour tints this console, so the software matches your brand.</p>'
      +'<div class="fld"><label style="font-size:12px">Brand display name</label><input id="lm-bn" value="'+X(br.brand_name||"")+'" placeholder="Your business name" style="width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"></div>'
      +'<div class="fld"><label style="font-size:12px">Brand colour</label><input id="lm-bc" aria-label="Brand colour" type="color" value="'+X(color)+'" style="width:64px;height:30px;padding:1px;border:1px solid #e2e8f0;border-radius:6px;background:#fff"></div>'
      +'<div id="lm-logo-wrap"></div>';
    list.appendChild(ebDiv);
    // Everything below is APPENDED after the last markup write on this parent: a re-parse recreates
    // children without their property-assigned handlers (the t_7caf7873 trap).
    var wrap=$("lm-logo-wrap");
    var prev=El("img",{id:"lm-logo-prev",style:"max-height:44px;max-width:180px;display:none;border:1px solid #e2e8f0;border-radius:6px;padding:3px;background:#fff"});
    if(br.logo_url){ prev.src=br.logo_url; prev.style.display="block"; }
    wrap.appendChild(prev);
    wrap.appendChild(El("input",{id:"lm-logo","aria-label":"Email logo",type:"file",accept:"image/png,image/jpeg,image/gif,image/webp",style:"font-size:12px;display:block;margin-top:8px"}));
    var ebRow=El("div",{style:"display:flex;gap:6px;align-items:center;margin-top:8px;flex-wrap:wrap"});
    ebRow.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){ULB();}},"Upload logo"));
    var ebRm=El("button",{"class":"btn btn-sm btn-o",onclick:function(){DLB();}},"Remove logo");
    if(!br.logo_url) ebRm.style.display="none";
    ebRow.appendChild(ebRm);
    ebRow.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){SLB();}},"Save branding"));
    ebRow.appendChild(El("button",{"class":"btn btn-sm btn-o",id:"lm-brand-preview",onclick:function(){PBE();}},"Send me a preview"));
    ebRow.appendChild(El("span",{id:"lm-brand-msg",style:"font-size:11px;color:#64748b"}));
    wrap.appendChild(ebRow);
    var bpWrap=El("div",{style:"margin-top:14px;padding-top:12px;border-top:1px solid #e2e8f0"});
    var bpHead=El("div",{style:"display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap"});
    bpHead.appendChild(El("strong",{style:"font-size:13px"},"What your customers see"));
    bpHead.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){PBEX();}},"Refresh"));
    bpWrap.appendChild(bpHead);
    bpWrap.appendChild(El("p",{style:"font-size:11px;color:#94a3b8;margin:4px 0 10px"},"The mail this workspace really sends, rendered by the server — same template, same merge fields, same branding header. Nothing is mailed and it can go nowhere but your own row. Save the branding above to see the change here."));
    ebDiv.appendChild(bpWrap);
    // The server's own output, shown on open and re-rendered after every save, upload and removal:
    // a preview that cannot disagree with the mail path, because it IS the mail path's renderer.
    ebDiv.appendChild(El("div",{id:"lm-exact",style:"margin-top:12px"}));
    PBEX();

    /* Lead notifications — the switch this screen never had (2026-11-01). The capture handler mails
       the workspace OWNER the moment a visitor submits a funnel; on a busy funnel that is one mail
       per opt-in, and until now there was no way to stop it. The row this writes is the plain
       `lead_notifications` tenant setting that handler reads, so no new route is involved. ABSENT
       means ON — exactly what the server does with no row — so this box starts checked on a
       workspace that has never touched it, and an operator who never asked for anything keeps
       today's behaviour. */
    var lnSet=d.find(function(s){return s.key==="lead_notifications"});
    var lnOn=!(lnSet&&lnSet.value&&lnSet.value.enabled===false);
    var lnDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    lnDiv.innerHTML='<strong style="font-size:13px">Lead notifications</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">When a visitor submits one of your funnels, FunnelSwift emails the workspace owner address. Switch it off and the lead still lands in the Leads screen and still fires your webhooks — you just do not get the mail.</p>';
    var lnRow=El("div",{style:"display:flex;gap:8px;align-items:center;flex-wrap:wrap"});
    var lnBox=El("input",{id:"lm-leadnotif",type:"checkbox",style:"width:16px;height:16px"});
    lnBox.checked=lnOn;
    lnRow.appendChild(lnBox);
    lnRow.appendChild(El("label",{for:"lm-leadnotif",style:"font-size:12px"},"Email the workspace owner when a lead is captured"));
    lnRow.appendChild(El("button",{"class":"btn btn-sm",id:"lm-leadnotif-save",onclick:function(){
      var on=!!(document.getElementById("lm-leadnotif")||{}).checked;
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"lead_notifications",value:{enabled:on}})})
        .then(function(){
          showMsg(on?"Saved — the owner is emailed for each new lead.":"Saved — lead emails are off. Leads still land in the Leads screen.","mk");
          setTimeout(function(){var m=document.getElementById("mm"); if(m) m.className="msg";},2500);
        })
        .catch(function(e){ showMsg((e&&e.message)||"That setting could not be saved","me"); });
    }},"Save"));
    lnRow.appendChild(El("span",{id:"lm-leadnotif-msg",style:"font-size:11px;color:#64748b"}));
    lnDiv.appendChild(lnRow);
    list.appendChild(lnDiv);

    /* Powered by FunnelSwift badge toggle (2026-12-28, David: "the user should be able to toggle
       that powered by"). Writes the plain `hide_branding_badge` tenant setting that the card
       renderer reads (src/handlers/kinetic_handler.rs). ABSENT = the plan decides: a plan with
       branding removal (remove_branding / white_label) serves no badge, a free plan always shows
       it. The box starts from the effective state — the stored choice when there is one, else the
       plan's answer. A plan without branding removal cannot hide the badge; a branding-removal
       workspace can choose to SHOW it (it advertises our own software). */
    var bbPlan=(typeof U!=="undefined"&&U&&U.current_plan)||{};
    var bbFeat=bbPlan.features||{};
    var bbPlanHides=bbFeat.remove_branding===true||bbFeat.white_label===true||bbPlan.has_remove_branding===true;
    var bbSet=d.find(function(s){return s.key==="hide_branding_badge"});
    var bbHasStored=!!bbSet;
    var bbHideStored=bbSet?(bbSet.value===true||bbSet.value==="true"):false;
    var bbShown=bbHasStored?!bbHideStored:!bbPlanHides;
    var bbDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    bbDiv.innerHTML='<strong style="font-size:13px">Powered by FunnelSwift badge</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">The small badge on your public cards and bio links reads &ldquo;Powered by FunnelSwift&rdquo; and links to funnelswift.net. Your plan decides by default &mdash; a branding-removal plan hides it, a free plan shows it. Tick this box to show it on your pages'
      +(bbPlanHides?'':'; hiding it needs a plan with branding removal')+'.</p>';
    var bbRow=El("div",{style:"display:flex;gap:8px;align-items:center;flex-wrap:wrap"});
    var bbBox=El("input",{id:"lm-badgebox",type:"checkbox",style:"width:16px;height:16px"});
    bbBox.checked=bbShown;
    if(!bbPlanHides){ bbBox.disabled=true; }
    bbBox.onchange=function(){
      var want=!!bbBox.checked;
      var val=want?false:true;
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"hide_branding_badge",value:val})})
        .then(function(){
          showMsg(want?"Saved — the Powered by FunnelSwift badge now shows on your pages.":"Saved — the badge is hidden on your pages.","mk");
          setTimeout(function(){var m=document.getElementById("mm"); if(m) m.className="msg";},2500);
        })
        .catch(function(e){
          bbBox.checked=!want;
          showMsg((e&&e.message)||"That setting could not be saved","me");
        });
    };
    bbRow.appendChild(bbBox);
    bbRow.appendChild(El("label",{for:"lm-badgebox",style:"font-size:12px"},"Show the \u201cPowered by FunnelSwift\u201d badge on my pages"));
    bbDiv.appendChild(bbRow);
    list.appendChild(bbDiv);

    /* Privacy & terms default (2026-12-15): ONE account-level legal text every web-to-lead form
       falls back to. A per-form override in the form editor beats it for that form only. Blank
       default = no privacy/terms link is rendered at all. Stored as a plain string under
       tenant_settings key `legal_text` — the same shape the snippet generator reads. */
    var legalSet=d.find(function(s){return s.key==="legal_text"});
    var legalVal=(legalSet&&typeof legalSet.value==="string")?legalSet.value:"";
    var plDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    plDiv.appendChild(El("strong",{style:"font-size:13px"},"Privacy & terms"));
    plDiv.appendChild(El("p",{style:"font-size:11px;color:#94a3b8;margin:4px 0 10px"},"One default legal text for every lead form on this workspace. It opens in a pop-up on the form, and any form can override it with its own text in the form editor. Leave blank and no privacy/terms link is shown."));
    var plTa=El("textarea",{id:"lm-legal",rows:"6",placeholder:"Your privacy policy and terms of service...",style:"width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box"});
    plTa.value=legalVal;
    plDiv.appendChild(plTa);
    var plRow=El("div",{style:"display:flex;gap:6px;align-items:center;margin-top:8px;flex-wrap:wrap"});
    plRow.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){
      var txt=((document.getElementById("lm-legal")||{}).value||"").trim();
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"legal_text",value:txt})})
        .then(function(){showMsg(txt?"Saved — this default now shows on every form with no override.":"Saved — blank, so forms show no privacy/terms link.","ms");})
        .catch(function(e){showMsg((e&&e.message)||"That setting could not be saved","me");});
    }},"Save default"));
    plDiv.appendChild(plRow);
    list.appendChild(plDiv);

    /* Your team — the customer adds their own teammate (2026-10-31). Built LAST like the panes above,
       and its dynamic half renders into its own #lm-team container so nothing re-parses a parent
       (the t_7caf7873 trap). The seat allowance is the plan's `max_team_members`: when it is full the
       SERVER answers 402 with the fleet's upgrade sentence, so this screen never guesses a number. */
    var tmDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    tmDiv.innerHTML='<strong style="font-size:13px">Your team</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">Everyone who can sign in to this workspace. A new teammate gets their own sign-in details by email; your plan decides how many seats you have.</p>'
      +'<div id="lm-team"></div>';
    list.appendChild(tmDiv);
    TMLOAD();

    /* Email provider — THIS workspace's OWN sending identity (kanban t_7ac7ceb5). Built LAST, after
       every innerHTML write on this parent, and its dynamic half renders into its own #lep-fields
       container, so switching provider re-parses only that container (the t_7caf7873 trap: a
       re-parse recreates children without their property-assigned handlers). */
    var epDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    epDiv.innerHTML='<strong style="font-size:13px">Email provider</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">How this workspace\'s email is sent. Leave it on FunnelSwift\'s mail service, or connect your own provider and mail leaves through your own account. Your email branding above is applied either way. The saved key is stored encrypted and is never shown again — an empty key box keeps the one already saved.</p>'
      +'<p id="lep-status" style="font-size:12px;color:#334155;margin:0 0 10px">Checking…</p>'
      +'<div class="fld"><label style="font-size:12px">Provider</label><select id="lep-provider" aria-label="Email provider" onchange="EPP(this.value)" style="width:100%;padding:6px 8px;font-size:12px;border:1px solid #e2e8f0;border-radius:6px;box-sizing:border-box">'
      +'<option value="platform">FunnelSwift\'s mail service (nothing of your own)</option>'
      +'<option value="mailgun">Mailgun (my own account)</option>'
      +'<option value="sendgrid">SendGrid (my own account)</option>'
      +'<option value="sendiio">Sendiio (my own account)</option>'
      +'<option value="smtp">SMTP (my own mail server)</option>'
      +'</select></div>'
      +'<div id="lep-fields"></div>';
    list.appendChild(epDiv);
    var epRow=El("div",{style:"display:flex;gap:6px;align-items:center;margin-top:10px;flex-wrap:wrap"});
    epRow.appendChild(El("button",{"class":"btn btn-sm",id:"lep-save",onclick:function(){SEP();}},"Save"));
    epRow.appendChild(El("button",{"class":"btn btn-sm btn-o",id:"lep-test",onclick:function(){TEP();}},"Send test email"));
    var epRm=El("button",{"class":"btn btn-sm btn-o",id:"lep-remove",onclick:function(){
      LEPSTATE.provider="platform";
      var s=$("lep-provider"); if(s) s.value="platform";
      EPRFIELDS(); SEP();
    }},"Use FunnelSwift's mail");
    epRm.style.display="none";
    epRow.appendChild(epRm);
    epRow.appendChild(El("span",{id:"lep-msg",style:"font-size:11px;color:#64748b"}));
    epDiv.appendChild(epRow);
    EPLOAD();

    /* Your mail — did it leave (2026-11-21). GET /api/v1/settings/mail-log answers from the
       install's `email_send_log`, scoped ON THE SERVER to recipients that are this workspace's own
       people or leads and to no other workspace's, so a customer can answer "did my customer get
       that email?" without opening a support request. */
    var mhDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    mhDiv.innerHTML='<strong style="font-size:13px">Your mail — did it leave?</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">Every message this workspace triggered in the last 30 days — confirmations to your leads and to your own team — and what happened to each one. If a send was refused, the reason is shown: that is the difference between "the customer ignored it" and "the customer never got it".</p>'
      +'<div id="mh-body" style="font-size:12px;color:#64748b">Checking…</div>';
    list.appendChild(mhDiv);
    MHLOAD();

    /* API keys (kanban t_7863696b) — the workspace's durable credential for external callers. The
       key is stored sealed and shown masked; View shows it in one click (no password re-prompt,
       every view recorded), Copy puts it on the clipboard without showing it, and Regenerate rotates
       it in one step. This screen is the ONLY place a key rotates (plan §6.4). Every mint/reveal is
       audited server-side. Built LAST like the panes above, with its dynamic half rendered into its
       own #lm-ak-list container (the t_7caf7873 trap). */
    var akDiv=El("div",{style:"border:1px solid #e2e8f0;border-radius:8px;padding:14px;margin-bottom:10px"});
    akDiv.innerHTML='<strong style="font-size:13px">API keys</strong>'
      +'<p style="font-size:11px;color:#94a3b8;margin:4px 0 10px">A key lets your own software — or another SwiftSoftware app — talk to this workspace without a login screen. It is stored encrypted and shown masked. View shows it in one click and Copy puts it on your clipboard without showing it; every view is recorded. Regenerate rotates it; the old key stops working immediately.</p>'
      +'<div id="lm-ak-list" style="margin-bottom:10px"></div>'
      +'<div id="lm-ak-new" style="margin-bottom:10px"></div>'
      +'<div id="lm-ak-existing" style="display:none;font-size:11px;color:#64748b;margin-bottom:10px"></div>'
      +'<div id="lm-ak-create-row" style="display:flex;gap:6px;align-items:center;flex-wrap:wrap">'
      +'<input id="lm-ak-name" placeholder="Key name (optional)" style="width:200px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px">'
      +'<button class="btn btn-sm" onclick="AKCREATE()">Create key</button>'
      +'<span id="lm-ak-msg" style="font-size:11px;color:#64748b"></span></div>';
    list.appendChild(akDiv);
    AKLOAD();
  });
}
/* === API keys (2026-11-13) =====================================================================
   Reads GET /api/v1/api-keys, creates POST /api/v1/api-keys, shows POST /api/v1/api-keys/:id/reveal
   (one click, console session only — plan §6.2), rotates POST /api/v1/api-keys/:id/regenerate and
   revokes DELETE /api/v1/api-keys/:id. The list is masked by default (prefix + …). View renders the
   full value in the box below the list; Copy takes the same server response and writes it to the
   clipboard WITHOUT rendering it. The server owns every decision; a refusal arrives as the server's
   own sentence and is printed verbatim. */
function AKLOAD(){
  var box=$("lm-ak-list"); if(!box) return;
  api("/api/v1/api-keys").then(function(d){
    var ks=(d&&d.api_keys)||[];
    var active=ks.filter(function(k){return !k.revoked_at;});
    var crow=$("lm-ak-create-row"), ex=$("lm-ak-existing");
    if(crow) crow.style.display=active.length?"none":"flex";
    if(ex){
      if(active.length){ex.style.display="block";ex.innerHTML="This workspace already has a key. Press <strong>Regenerate</strong> next to it to rotate it \u2014 the old key stops working immediately.";}
      else{ex.style.display="none";ex.innerHTML="";}
    }
    if(!ks.length){ box.innerHTML='<p style="color:#94a3b8;font-size:12px">No API keys yet. Create one to let your own software talk to this workspace.</p>'; return; }
    var h='';
    ks.forEach(function(k){
      var revoked=!!k.revoked_at;
      h+='<div style="display:flex;justify-content:space-between;gap:8px;align-items:center;padding:6px 0;border-bottom:1px solid #f1f5f9">'
        +'<span style="font-size:12px"><strong>'+X(k.name||"API key")+'</strong> '
        +'<code style="font-size:11px;color:#4f46e5">'+X(k.key_prefix)+'&hellip;</code>'
        +(revoked?' <span class="badge" style="background:#fee2e2;color:#991b1b">Revoked</span>':'')
        +'<br><span style="color:#94a3b8;font-size:11px">Created '+TSFMT(k.created_at)+'</span></span>'
        +'<span style="white-space:nowrap;font-size:11px">'
        +((!revoked)?'<a href="#" data-ak-view="'+X(k.id)+'" style="color:#2563eb;margin-right:8px">View</a>'
          +'<a href="#" data-ak-copy="'+X(k.id)+'" style="color:#2563eb;margin-right:8px">Copy</a>'
          +'<a href="#" data-ak-regen="'+X(k.id)+'" style="color:#b45309;margin-right:8px">Regenerate</a>'
          +'<a href="#" data-ak-revoke="'+X(k.id)+'" style="color:#dc2626">Revoke</a>':'')
        +'</span></div>';
    });
    box.innerHTML=h;
    function wire(attr,fn){ Array.prototype.forEach.call(box.querySelectorAll("["+attr+"]"),function(a){ a.addEventListener("click",function(ev){ ev.preventDefault(); fn(a.getAttribute(attr)); }); }); }
    wire("data-ak-view",function(id){ AKREVEAL(id,false); });
    wire("data-ak-copy",function(id){ AKREVEAL(id,true); });
    wire("data-ak-regen",AKREGEN);
    wire("data-ak-revoke",AKREVOKE);
  }).catch(function(e){ box.innerHTML='<p style="color:#b91c1c;font-size:12px">'+X(e.message||"Could not load API keys")+'</p>'; });
}
function AKREVEAL(id,copyOnly){
  /* Plan §6.2/§8 (David, 2026-11-25): View is ONE click from a valid console session — no password
     re-prompt. Every view is recorded server-side. Copy is the same fetch, written straight to the
     clipboard and NEVER rendered: the secret must not land in the DOM on the copy path. */
  api("/api/v1/api-keys/"+id+"/reveal",{method:"POST"}).then(function(r){
    var tok=r.token||"";
    if(copyOnly){ AKCLIP(tok); return; }
    AKSHOW("This key stays viewable — you can view or copy it again any time.",tok,"#eff6ff","#bfdbfe");
  }).catch(function(e){ alert((e&&e.message)||"Could not show the key."); });
}
function AKSHOW(note,tok,bg,bd){
  var box=$("lm-ak-new"); if(!box) return;
  box.style.display="block";
  box.innerHTML='<div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap;background:'+(bg||"#f0fdf4")+';border:1px solid '+(bd||"#bbf7d0")+';border-radius:6px;padding:8px">'
    +'<input readonly value="'+X(tok)+'" style="flex:1;min-width:220px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px" onfocus="this.select()">'
    +'<button class="btn btn-sm" onclick="AKCLIP(\''+X(tok)+'\')">Copy</button>'
    +(note?'<span style="font-size:11px;color:#334155">'+X(note)+'</span>':'')+'</div>';
}
function AKCLIP(tok){
  var ok=false;
  try{ if(navigator.clipboard&&navigator.clipboard.writeText){ navigator.clipboard.writeText(tok); ok=true; } }catch(e){}
  if(!ok){ try{ var t=document.createElement("textarea"); t.value=tok; document.body.appendChild(t); t.select(); ok=document.execCommand("copy"); document.body.removeChild(t); }catch(e){} }
  /* Non-blocking confirmation: Copy is the everyday path (plan §6.3), so it must not open a modal
     the user has to dismiss before pasting. */
  try{ showMsg(ok?"Key copied to the clipboard":'Could not copy automatically — press View and copy the box', ok?"ok":"me");
       setTimeout(function(){ var m=$("mm"); if(m) m.className="msg"; },3000); }
  catch(e){ if(!ok) alert("Could not copy automatically — press View and copy the box"); }
}
function AKCREATE(){
  var name=$("lm-ak-name"); var msg=$("lm-ak-msg");
  var body={}; if(name&&name.value.trim()) body.name=name.value.trim();
  api("/api/v1/api-keys",{method:"POST",body:JSON.stringify(body)}).then(function(r){
    if(name) name.value="";
    if(msg){ msg.textContent="Key created — copy it now; you can view it again any time."; setTimeout(function(){ msg.textContent=""; },4000); }
    AKSHOW("",r.token,"#f0fdf4","#bbf7d0");
    AKLOAD();
  }).catch(function(e){ if(msg) msg.textContent=(e&&e.message)||"Could not create the key"; });
}
function AKREGEN(id){
  if(!confirm("Regenerate this key? The old key stops working immediately, so anything using it must be updated with the new one.")) return;
  api("/api/v1/api-keys/"+id+"/regenerate",{method:"POST",body:"{}"}).then(function(r){
    AKSHOW("The old key no longer works.",r.token,"#f0fdf4","#bbf7d0");
    AKLOAD();
  }).catch(function(e){ alert((e&&e.message)||"Could not regenerate the key"); });
}
function AKREVOKE(id){
  if(!confirm("Revoke this key? It stops working immediately.")) return;
  api("/api/v1/api-keys/"+id,{method:"DELETE"}).then(function(){ AKLOAD(); }).catch(function(e){ alert((e&&e.message)||"Could not revoke the key"); });
}
/* === Your team (2026-10-31) =====================================================================
   Reads the caller's own workspace through GET /api/v1/team/members and adds a teammate through
   POST /api/v1/team/invite. The server owns both decisions this screen must not duplicate: who may
   invite (a workspace admin) and whether a seat is free (the plan's max_team_members). A refusal
   arrives as the server's own sentence and is printed verbatim. */
/* A member's role IN WORDS (2026-10-31). The fleet vocabulary is WorkflowSwift's/missedcall's
   `teamRoleLabel`: the workspace OWNER is not a role at all — this app's signup mints the first user
   as plain `user`, the same value the invite door gives a teammate — so the server marks it
   `is_owner` (the oldest active person, the same rule the invite door enforces). Never print the bare
   enum word ("user") on this screen. */

/* === AFFILIATE PAYOUTS — operator card in Settings (kanban t_bf3ee1c2) ===
   Reads GET /api/v1/payout-settings (account masked, switches, every affiliate's balance and
   onboarding state) and writes through two doors: PUT /api/v1/payout-settings and the payout run.
   Everything that moves money is a real request — no cosmetic toggles. */
function LMPROCMSG(p,text,kind){
  var el=document.getElementById("lmp-pr-msg-"+p); if(!el) return;
  el.style.color=kind==="ok"?"#059669":(kind==="bad"?"#dc2626":"#6b7280");
  el.textContent=text;
}
/* Collection processor (kanban: GET|PUT /api/v1/payment-processors had NO console caller).
   The account that CHARGES buyers for plans — separate from the Connect account that pays
   affiliates. Admin-only, because the endpoints behind it are admin-only. */
function LMPROC(){
  var box=document.getElementById("lm-processors-body"); if(!box) return;
  api("/api/v1/payment-processors").then(function(d){
    box=document.getElementById("lm-processors-body"); if(!box||!box.parentNode) return;
    var items=(d&&d.items)||[];
    var h='<p style="font-size:11px;color:#4b5563;margin:0 0 8px">Collecting with: <strong>'+X((d&&d.active)||"nothing yet")+'</strong>'+(d&&d.active_source?' <span style="color:#94a3b8">('+X(d.active_source)+')</span>':'')+'</p>';
    items.forEach(function(it){
      var p=it.provider;
      h+='<div style="border:1px solid #e2e8f0;border-radius:8px;padding:12px;margin-bottom:8px">'
       +'<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px">'
       +'<strong style="font-size:12px">'+X(String(it.name||p).toUpperCase())+'</strong>'
       +(it.active?'<span style="font-size:11px;color:#059669;font-weight:600">Active</span>':'<button class="btn btn-sm" data-act="'+X(p)+'">Use this one</button>')
       +'</div>'
       +'<div style="font-size:11px;color:#4b5563;margin-bottom:6px">Key on file: <code>'+X(it.api_key_masked||"none")+'</code></div>'
       +'<div style="display:flex;gap:6px;align-items:center;margin-bottom:6px"><input id="lmp-key-'+X(p)+'" type="password" autocomplete="off" placeholder="Paste the new key (blank keeps the stored one)" style="flex:1;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px"><button class="btn btn-sm" data-save="'+X(p)+'">Save key</button></div>'
       +'<div style="font-size:11px;color:#4b5563;line-height:1.6">Webhook to register with them: <code style="word-break:break-all">'+X(it.webhook_url||"")+'</code><br><button class="btn btn-sm" data-copy="'+X(p)+'">Copy webhook</button> <button class="btn btn-sm" data-test="'+X(p)+'">Test connection</button></div>'
       +'<div id="lmp-pr-msg-'+X(p)+'" style="font-size:11px;margin-top:6px;color:#6b7280"></div>'
       +'</div>';
    });
    box.innerHTML=h;
    box.querySelectorAll("[data-act]").forEach(function(b){
      b.onclick=function(){
        b.disabled=true;
        api("/api/v1/payment-processors",{method:"PUT",body:JSON.stringify({provider:b.getAttribute("data-act")})})
          .then(function(){LMPROC();})
          .catch(function(e){b.disabled=false;LMPROCMSG(b.getAttribute("data-act"),(e&&e.message)||"Refused.","bad");});
      };
    });
    box.querySelectorAll("[data-save]").forEach(function(b){
      b.onclick=function(){
        var p=b.getAttribute("data-save"), inp=document.getElementById("lmp-key-"+p);
        var v=inp?inp.value.trim():"";
        if(!v){LMPROCMSG(p,"Paste the key first — a blank field keeps the stored one.","bad");return;}
        b.disabled=true;LMPROCMSG(p,"Saving…","");
        api("/api/v1/payment-processors/"+encodeURIComponent(p),{method:"PUT",body:JSON.stringify({api_key:v})})
          .then(function(){LMPROCMSG(p,"Saved.","ok");LMPROC();})
          .catch(function(e){b.disabled=false;LMPROCMSG(p,(e&&e.message)||"The key was refused.","bad");});
      };
    });
    box.querySelectorAll("[data-copy]").forEach(function(b){
      b.onclick=function(){
        var p=b.getAttribute("data-copy");
        var it=items.filter(function(x){return x.provider===p;})[0]||{};
        if(it.webhook_url&&navigator.clipboard){navigator.clipboard.writeText(it.webhook_url);LMPROCMSG(p,"Webhook address copied.","ok");}
      };
    });
    box.querySelectorAll("[data-test]").forEach(function(b){
      b.onclick=function(){
        var p=b.getAttribute("data-test"); b.disabled=true; LMPROCMSG(p,"Testing with a call that cannot move money…","");
        api("/api/v1/payment-processors/"+encodeURIComponent(p)+"/test",{method:"POST"})
          .then(function(r){b.disabled=false;LMPROCMSG(p,(r&&(r.message||r.detail))||("Connection OK"+(r&&r.account?" — "+r.account:"")+"."),"ok");})
          .catch(function(e){b.disabled=false;LMPROCMSG(p,(e&&e.message)||"The test was refused.","bad");});
      };
    });
  }).catch(function(e){
    box=document.getElementById("lm-processors-body");
    if(box&&box.parentNode) box.innerHTML='<p style="font-size:12px;color:#dc2626">'+(e&&e.message?e.message:"Could not read the processor settings.")+'</p>';
  });
}

function LMPAY(){
  var box=document.getElementById("lm-payouts-body"); if(!box) return;
  api("/api/v1/payout-settings").then(function(d){
    box=document.getElementById("lm-payouts-body"); if(!box||!box.parentNode) return;
    d=d||{};
    var acct=d.account||{};
    box.className="";
    var h='<div style="display:flex;gap:14px;flex-wrap:wrap;align-items:flex-end;margin-bottom:10px">';
    h+='<div style="flex:1;min-width:240px"><div style="font-size:11px;color:#94a3b8">Payout account</div>'
      +'<div style="font-size:13px">'+(acct.connected
          ? '<span class="badge bg">connected</span> <span style="color:#475569">'+(X(acct.key_masked||"")||"")+'</span>'
          : '<span class="badge" style="background:#b45309;color:#fff">not connected</span> <button class="btn btn-sm" id="lmp-goto-int" type="button" style="margin-left:6px">Add Connect key</button>')+'</div>'
      +(acct.error?'<div style="color:#b91c1c;font-size:11px">'+X(acct.error)+'</div>':'')
      +'</div>';
    h+='<div><label style="font-size:11px;color:#94a3b8" for="lmp-min">Minimum payout ('+X((d.currency||"usd").toUpperCase())+')</label><br>'
      +'<input id="lmp-min" type="number" min="0" step="any" inputmode="decimal" value="'+X(String(d.min_payout!=null?d.min_payout:25))+'" style="width:110px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px"></div>';
    h+='</div>';
    h+='<label style="display:flex;gap:8px;align-items:center;font-size:12px;margin-bottom:8px"><input id="lmp-auto" type="checkbox" style="width:16px;height:16px"'+(d.auto_payouts?" checked":"")+'> Automatic payouts &mdash; <span style="color:#94a3b8">off means nothing moves until you press Pay now</span></label>';
    h+='<div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap;margin-bottom:10px">'
      +'<button class="btn btn-sm" id="lmp-save" type="button">Save settings</button>'
      +'<button class="btn btn-sm btn-o" id="lmp-run" type="button"'+(acct.connected?"":" disabled")+'>Run payouts now</button>'
      +'<span id="lmp-msg" style="font-size:12px;color:#64748b"></span></div>';
    h+='<p style="font-size:11px;color:#94a3b8;margin:0 0 6px">Period '+X(d.period||"")+' &middot; a retry in the same period never pays twice.</p>';
    var affs=d.affiliates||[];
    if(!affs.length){
      h+='<p style="font-size:12px;color:#64748b;margin:0">No affiliates with a linked account yet. An affiliate appears here once they join and link their own user account.</p>';
    } else {
      h+='<table class="tbl"><thead><tr><th>Affiliate</th><th>Earned</th><th>Paid</th><th>Owed</th><th>Payout account</th><th></th></tr></thead><tbody>';
      affs.forEach(function(a){
        var cents=function(n){return "$"+(Number(n||0)/100).toLocaleString("en-US",{minimumFractionDigits:2,maximumFractionDigits:2});};
        var badge = !a.connect_account_id ? '<span style="color:#b45309">not connected</span>'
                  : a.payouts_enabled ? '<span class="badge bg">ready</span>'
                  : '<span class="badge bb">'+X(a.connect_status||"pending")+'</span>';
        h+='<tr><td>'+X(a.name||a.email||"-")+'<div style="font-size:11px;color:#94a3b8">'+X(a.email||"")+'</div></td>'
          +'<td>'+X(cents(a.earned_cents))+'</td><td>'+X(cents(a.paid_cents))+'</td><td><strong>'+X(cents(a.balance_cents))+'</strong></td>'
          +'<td>'+badge+'</td><td>';
        var eligible = a.payouts_enabled && a.balance_cents>0;
        h+='<button class="btn btn-sm" data-pay-now="'+X(a.affiliate_user_id)+'" type="button"'+(eligible?"":" disabled")+'>Pay now</button>';
        h+='</td></tr>';
      });
      h+='</tbody></table>';
    }
    box.innerHTML=h;

    var gotoInt=document.getElementById("lmp-goto-int");
    if(gotoInt) gotoInt.onclick=function(){ S("integrations"); };
    var save=document.getElementById("lmp-save");
    if(save) save.onclick=function(){
      // MONEY BOX (kanban t_e2a6f982): the minimum is sent as the TEXT that was typed, so the
      // server parses the exact decimal. parseFloat here (and step=0.01 on the box) used to turn
      // or reject a four-place minimum before it reached the exact-decimal parser.
      var minRaw=String(((document.getElementById("lmp-min")||{}).value||"")).trim();
      var auto=!!(document.getElementById("lmp-auto")||{}).checked;
      if(!/^\d+(\.\d{1,4})?$/.test(minRaw)){ LMPAYMSG("Enter a minimum of zero or more, with up to 4 decimal places (for example 25 or 12.3456).","bad"); return; }
      save.disabled=true;
      api("/api/v1/payout-settings",{method:"PUT",body:JSON.stringify({auto_payouts:auto,min_payout:minRaw})})
        .then(function(r){ save.disabled=false; LMPAYMSG("Saved — minimum "+(((r&&r.min_payout_exact)!=null)?r.min_payout_exact:minRaw)+", automatic payouts "+(auto?"on":"off")+".","ok"); LMPAY(); })
        .catch(function(e){ save.disabled=false; LMPAYMSG((e&&e.message)||"That setting could not be saved.","bad"); });
    };
    var run=document.getElementById("lmp-run");
    if(run) run.onclick=function(){
      run.disabled=true; LMPAYMSG("Paying…","");
      api("/api/v1/affiliate-payouts/run",{method:"POST"}).then(function(r){
        var outs=(r&&r.outcomes)||[];
        var paid=outs.filter(function(o){return o.status==="paid";});
        var failed=outs.filter(function(o){return o.status==="failed";});
        run.disabled=false;
        LMPAYMSG(paid.length+" paid"+(failed.length?", "+failed.length+" failed: "+failed.map(function(o){return o.name+" — "+o.message;}).join("; "):"")+(outs.length?"":" — nothing was due."),failed.length?"bad":"ok");
        LMPAY();
      }).catch(function(e){ run.disabled=false; LMPAYMSG((e&&e.message)||"The payout run was refused.","bad"); });
    };
    box.querySelectorAll("[data-pay-now]").forEach(function(b){
      b.onclick=function(){
        var uid=b.getAttribute("data-pay-now");
        if(!confirm("Send this affiliate their balance now, through Stripe Connect?")) return;
        b.disabled=true; LMPAYMSG("Sending…","");
        api("/api/v1/affiliate-payouts/pay/"+encodeURIComponent(uid),{method:"POST"}).then(function(r){
          var o=(r&&r.outcome)||{};
          LMPAYMSG(o.status==="paid"?"Paid — transfer "+(o.transfer_id||"sent")+".":(o.message||"Nothing was sent."),o.status==="paid"?"ok":"bad");
          LMPAY();
        }).catch(function(e){ b.disabled=false; LMPAYMSG((e&&e.message)||"That payout was refused.","bad"); });
      };
    });
  }).catch(function(e){
    box=document.getElementById("lm-payouts-body"); if(!box||!box.parentNode) return;
    box.className="";
    box.innerHTML='<p style="font-size:12px;color:#b91c1c;margin:0">Could not load payout settings: '+X((e&&e.message)||"unknown")+'</p>';
  });
}
function LMPAYMSG(text,kind){
  var m=document.getElementById("lmp-msg"); if(!m) return;
  m.style.color = kind==="bad" ? "#b91c1c" : (kind==="ok" ? "#047857" : "#64748b");
  m.textContent = text;
}
