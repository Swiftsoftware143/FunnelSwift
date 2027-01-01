var _icLastMsg=null;
// The Integration Center's OWN message surface. Every outcome below used to be reported through
// KCUP(), which this console defines as the "Upgrade Required" modal — so connecting a key, testing
// one, pushing a lead or failing any of those opened an upsell box aimed at the customer (measured
// live 2026-10-15: "Upgrade Required — coreswift key saved, but the connection test failed … View
// Plans & Upgrade"). An integration result is not a plan gate: it belongs inline, above the cards.
// KCUP stays exactly as it is for the genuine gates (402, premium templates, plan limits).
/* A hub URL that resolves to the app's OWN server — loopback, a container name, or RFC1918 —
   is the fleet's internal push target (it comes from the app's CORESWIFT_URL env, whose default
   is http://localhost:8084). Printing one at a customer names an address their browser can never
   reach and that they do not own: measured live 2026-10-15, the Integration Center read
   "Inbound: funnel opt-ins → http://localhost:8084 — no key stored". Mask it and name the
   destination in words; an address the customer typed themselves (their own CoreSwift host in the
   Base URL box) is not loopback and still prints, so nothing they configured is hidden. */
function ICAddr(u){
  u=String(u==null?"":u).trim();
  if(!u)return "";
  return /^https?:\/\/(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\]|host\.docker\.internal|[A-Za-z0-9_-]+\.internal|10\.[0-9]|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)/i.test(u)?"":u;
}
function ICMSG(text, ok){
  _icLastMsg={text:text, ok:!!ok};
  var m=$("li-ic-msg"); if(!m)return;
  m.style.display="block";
  m.style.cssText="display:block;font-size:13px;margin:0 0 12px;padding:9px 11px;border-radius:6px;border-left:4px solid "+(ok?"#059669":"#dc2626")+";background:"+(ok?"#ecfdf5":"#fef2f2")+";color:"+(ok?"#065f46":"#991b1b");
  m.textContent=text;
}
function ICC(p){ /* Connect = store the tenant BYOK key */
  var el=$("ick-"+p), k=el?(el.value||"").trim():"";
  if(!k){ICMSG("Enter a provider key first",false);return;}
  var body={provider:p,api_key:k};
  var u=$("icu-"+p); if(u&&u.value.trim()) body.base_url=u.value.trim();
  api("/api/v1/provider-keys",{method:"POST",body:JSON.stringify(body)}).then(function(){
    // A STORED key is not a WORKING key. This said "<provider> connected" and nothing else, so a
    // credential the far side rejects read as a live integration until a later push 401'd. Run the
    // same probe the "Test connection" control uses and report its verdict (for a provider with no
    // provider-side probe the API says so in `detail` — that is not dressed up as success).
    LI();
    return api("/api/v1/provider-keys/"+encodeURIComponent(p)+"/test",{method:"POST",body:"{}"}).then(function(r){
      if(r&&r.valid)ICMSG(p+" key saved — "+(r.detail||"the provider accepted it"),true);
      else ICMSG(p+" key saved, but the connection test failed: "+((r&&r.detail)||"no detail provided"),false);
    }).catch(function(e){ICMSG(p+" key saved, but the live test could not be run: "+e.message,false)});
  }).catch(function(e){ICMSG("Could not connect "+p+": "+e.message,false)});
}
function ICA(){ /* Connect for me — no key: a company we own both sides of connects itself (kanban t_b7ec3e0d) */
  ICMSG("Connecting to CoreSwift…",true);
  api("/api/v1/integrations/coreswift/connect",{method:"POST",body:"{}"}).then(function(r){
    ICMSG((r&&r.detail)||(r&&r.status)||"No answer from the connect door",!!(r&&r.connected));
    LI();
  }).catch(function(e){ICMSG("Could not connect automatically: "+e.message+" — paste your CoreSwift API key below instead.",false)});
}
function ICT(p){ /* Test connection — live provider probe */
  api("/api/v1/provider-keys/"+encodeURIComponent(p)+"/test",{method:"POST",body:"{}"}).then(function(r){
    var msg=(r.valid?"PASS — ":"FAIL — ")+(r.detail||"")+(ICAddr(r.base_url)?"  ("+r.base_url+")":"");
    O("Test connection — "+p,function(){
      $("mb").innerHTML='<p style="font-size:13px">'+X(msg)+'</p>';
      $("mf").appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    });
  }).catch(function(e){ICMSG("Test failed: "+e.message,false)});
}
function ICD(p){ /* Disconnect = delete the tenant BYOK key */
  if(!confirm("Disconnect "+p+" for this workspace?"))return;
  api("/api/v1/provider-keys/"+encodeURIComponent(p),{method:"DELETE"}).then(function(){
    ICMSG(p+" disconnected",true); LI();
  }).catch(function(e){ICMSG("Disconnect failed: "+e.message,false)});
}
function ICLS(){ /* CoreSwift lists proxy (the standard's picker endpoint) */
  api("/api/v1/integrations/coreswift/lists").then(function(r){
    var l=(r.lists&&r.lists.lists)?r.lists.lists:(Array.isArray(r.lists)?r.lists:[]);
    O("CoreSwift lists",function(){
      $("mb").innerHTML='<p style="font-size:13px">'+l.length+' list(s) visible to your key.</p><pre style="font-size:11px;white-space:pre-wrap;max-height:240px;overflow:auto">'+X(JSON.stringify(l,null,1).slice(0,1500))+'</pre>';
      $("mf").appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    });
  }).catch(function(e){ICMSG("Lists failed: "+e.message,false)});
}
function ICPUSH(){ /* manual fallback for the automatic capture push */
  var em=prompt("Push a lead to CoreSwift — email:"); if(!em)return;
  api("/api/v1/integrations/coreswift/push",{method:"POST",body:JSON.stringify({email:em,name:"Manual push"})}).then(function(r){
    ICMSG(r.status==="pushed"?"Lead pushed to CoreSwift CRM":"Nothing pushed: "+(r.message||""), r.status==="pushed");
  }).catch(function(e){ICMSG("Push failed: "+e.message,false)});
}
function ICS(){ /* kanban t_934b3a07 — save the workspace's automatic-sync switch */
  var on=$("li-cs-sync-on"), list=$("li-cs-sync-list"), tags=$("li-cs-sync-tags");
  if(!on)return;
  var value={
    enabled:!!on.checked,
    list_id:(list&&list.value)||"",
    tags:((tags&&tags.value)||"").split(",").map(function(t){return t.trim();}).filter(function(t){return t;})
  };
  api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"coreswift_sync",value:value})}).then(function(){
    ICMSG(value.enabled
      ? "Lead sync is ON — every new capture goes to CoreSwift"+(value.list_id?" in the list you picked":"")+(value.tags.length?" with tags "+value.tags.join(", "):"")
      : "Lead sync is OFF — captures stay in FunnelSwift and nothing is pushed",true);
    LI();
  }).catch(function(e){ICMSG("Sync settings not saved: "+e.message,false)});
}
function ICSFILL(s){ /* render the switch from the live status + the hub's list picker */
  // "Connect for me" only exists for a workspace that CAN connect itself and is not yet connected
  // (kanban t_b7ec3e0d): offering it to a workspace with no CoreSwift account is a dead action.
  var cm=$("li-cs-connect-me");
  if(cm) cm.style.display=(s&&s.can_auto_connect&&!s.connected)?"":"none";
  var on=$("li-cs-sync-on"); if(!on)return;
  var sy=(s&&s.sync)||{};
  on.checked=!!sy.enabled;
  var tg=$("li-cs-sync-tags"); if(tg) tg.value=(sy.tags||[]).join(", ");
  var note=$("li-cs-sync-note");
  if(!s||!s.connected){
    // Rendering a switch a workspace cannot act on would be the "editor nothing honours" trap: say
    // why it is unavailable and disable it, rather than saving a value that can only be "skipped".
    on.disabled=true;
    var sel0=$("li-cs-sync-list"); if(sel0) sel0.disabled=true;
    // THREE STATES, because a key box is not an answer for two of them (David, 2026-11-28):
    //   ours      -> connect it, no key to paste;
    //   customer  -> the key IS the proof of account ownership; paste it once;
    //   no account-> lead sync needs a CoreSwift account, said in plain words.
    if(note) note.innerHTML=(s&&s.can_auto_connect)
      ? "This workspace belongs to one of your own companies and CoreSwift already holds its account, so there is nothing to paste — press <strong>Connect for me</strong> below and FunnelSwift mints, stores and tests the key itself."
      : "Lead sync needs a CoreSwift account. Paste your CoreSwift API key below and press Connect — FunnelSwift tests it before saving. No CoreSwift account yet? Create one at coreswiftcrm.com first; without it there is nothing to connect.";
    return;
  }
  on.disabled=false;
  if(note) note.innerHTML=(sy.enabled?"Sync is <strong>ON</strong> for this workspace.":"Sync is <strong>OFF</strong> — captures stay in FunnelSwift.")
    +" Every capture (funnel page, card form, web-to-lead, a lead you create, a CSV import) lands in CoreSwift with the tags below, in the list you pick. If CoreSwift is unreachable the lead stays here and is retried; the lead row records what happened.";
  // The one human decision left (David, 2026-11-28): WHICH list — and only when the default could
  // not be chosen for them. Say it on the card instead of leaving an empty picker to be noticed.
  if(note && sy.enabled && !sy.list_id)
    note.innerHTML+=" <strong>No list is picked yet</strong>, so leads arrive without one. Pick a list above to group them — the default was left empty because more than one list is visible and guessing would file your leads somewhere you did not choose.";
  api("/api/v1/integrations/coreswift/lists").then(function(r){
    var sel=$("li-cs-sync-list"); if(!sel)return;
    var l=(r.lists&&r.lists.lists)?r.lists.lists:(Array.isArray(r.lists)?r.lists:[]);
    sel.innerHTML='<option value="">No list — contacts sync without one</option>';
    var matched=false;
    l.forEach(function(x){
      if(!x||!x.id)return;
      var o=document.createElement("option"); o.value=x.id;
      o.textContent=(x.name||"List")+(x.list_type?" ("+x.list_type+")":"");
      if(sy.list_id===x.id){o.selected=true;matched=true;}
      sel.appendChild(o);
    });
    // A saved list the key can no longer see stays SELECTABLE: dropping it silently would move every
    // later capture to another list on the next Save.
    if(sy.list_id&&!matched){
      var keep=document.createElement("option"); keep.value=sy.list_id;
      keep.textContent="Saved list (not visible to your key)"; keep.selected=true;
      sel.appendChild(keep);
    }
    sel.disabled=false;
  }).catch(function(){});
}
function LIC(){
  var grd=$("li-ic-grd"); if(!grd)return;
  var prov=window._icProv||[], pkeys=window._icKeys||{}, cat=window._icCat||"all";
  grd.innerHTML="";
  var shown=prov.filter(function(p){
    if(p.coming_soon===true) return false;   // fleet rule 2026-12-15: no coming-soon cards
    if(cat!=="all" && (p.category||"Other")!==cat) return false;
    return true;
  });
  if(!shown.length){grd.innerHTML='<p style="color:#64748b;font-size:13px;grid-column:1/-1">No integrations in this category.</p>';return;}
  shown.forEach(function(p){
    var rec=pkeys[p.key], connected=!!rec&&rec.is_active!==false;
    var native=(p.key==="coreswift"||p.key==="incentiveswift");
    var it=El("div",{"class":"it"});
    if(p.key==="coreswift") it.style.cssText="grid-column:1/-1;border:2px solid #4f46e5;background:#f5f3ff";
    // a row carrying credential_note is READ from another surface (the email rows), so the card
    // names the real door and never offers a Connect button (fleet rule 2026-12-15: no dead Connect).
    if(p.credential_note){
      it.innerHTML='<h4>'+X(p.name)+' <span class="badge" style="background:#e0f2fe;color:#0369a1">Set up elsewhere</span></h4>'
        +'<p style="font-size:11px;color:#64748b;margin:0 0 4px">'+(p.category?X(p.category):"")+'</p>'
        +'<p>'+X(p.description||"")+'</p>'
        +'<p style="font-size:12px;color:#64748b;margin:6px 0">Not connected from here — FunnelSwift reads this integration\'s credential from '+X(p.credential_note)+', not from a key pasted on this card. '
        +'Use <a href="#" onclick="S(\'settings\');return false" style="color:#4f46e5;font-weight:600">Settings → Email provider</a> to send this workspace\'s mail through your own account.</p>';
      grd.appendChild(it);
      return;
    }
    var signup="";
    if(p.signup_url){ var host=p.signup_url.replace(/^https?:\/\//,"").split("/")[0]; signup='<a href="'+X(p.signup_url)+'" target="_blank" rel="noopener" style="font-size:12px;color:#4f46e5;font-weight:600">Sign up at '+X(host)+' →</a>'; }
    it.innerHTML='<h4>'+X(p.name)+' '+(native?'<span class="badge bg">Native</span> ':'')+'<span class="badge '+(connected?"bg":"br")+'">'+(connected?"Connected":"Not connected")+'</span></h4>'
      +'<p style="font-size:11px;color:#64748b;margin:0 0 4px">'+(p.category?X(p.category):"")+(signup?" &middot; "+signup:"")+'</p>'
      +'<p>'+X(p.description||"")+'</p>'
      +'<div id="li-cs-status" style="font-size:12px;color:#4f46e5;margin:4px 0"></div>';
    if(p.key==="coreswift"){
      if(!connected) it.innerHTML+='<p style="font-size:12px;color:#4338ca;margin:6px 0">Lead sync needs a CoreSwift account. If you already have one, paste its API key below (CoreSwift → Settings → API keys) and press Connect — FunnelSwift tests it before saving. If this workspace is one of your own companies, press <strong>Connect for me</strong> and there is no key to paste. No CoreSwift account yet? Create one at coreswiftcrm.com first; there is nothing to connect without it.</p>';
      it.innerHTML+='<p style="font-size:12px;color:#4338ca;margin:6px 0">One CRM for every tool you just connected — every funnel opt-in lands in CoreSwift. <a href="https://coreswiftcrm.com" target="_blank" style="color:#4338ca;font-weight:700;text-decoration:underline">See CoreSwift CRM →</a></p>';
      it.innerHTML+='<div id="li-cs-sync" style="margin:10px 0;padding:10px;border:1px solid #ddd6fe;border-radius:8px;background:#fff">'
        +'<label style="font-size:13px;font-weight:600;display:flex;gap:8px;align-items:center;cursor:pointer"><input id="li-cs-sync-on" type="checkbox" style="width:auto;margin:0" onchange="ICS()"> Sync captured leads into CoreSwift automatically</label>'
        +'<div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:8px">'
        +'<select id="li-cs-sync-list" aria-label="CoreSwift list for synced leads" style="flex:1;min-width:180px;padding:7px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px"><option value="">No list — contacts sync without one</option></select>'
        +'<input id="li-cs-sync-tags" type="text" aria-label="Extra tags applied to synced leads" placeholder="Extra tags (comma separated)" style="flex:1;min-width:180px;padding:7px;border:1px solid #cbd5e1;border-radius:6px;font-size:13px">'
        +'<button class="btn btn-sm" onclick="ICS()">Save sync settings</button></div>'
        +'<p id="li-cs-sync-note" style="font-size:12px;color:#64748b;margin:6px 0 0"></p></div>';
    }
    var fid=p.key.replace(/[^a-z0-9]/g,"");
    if(connected){
      var m=El("div");
      m.innerHTML='<p style="font-size:12px;color:#047857;margin:6px 0">Connected — key '+X(rec.api_key_masked||"stored")+'</p>';
      var cb=El("div",{style:"display:flex;gap:6px;flex-wrap:wrap;margin-top:8px"});
      cb.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){ICT(p.key)}},"Test connection"));
      cb.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){ICD(p.key)}},"Disconnect"));
      cb.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){var f=$("ic-form-"+fid); if(f) f.style.display=f.style.display==="none"?"block":"none";}},"Change key"));
      it.appendChild(m); it.appendChild(cb);
      it.appendChild(buildIcForm(p,rec,true));
    } else {
      var ob=El("div",{style:"display:flex;gap:6px;flex-wrap:wrap;margin-top:8px"});
      ob.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){var f=$("ic-form-"+fid); if(f) f.style.display="block";}},"Connect"));
      if(p.key==="coreswift"){
        ob.appendChild(El("button",{"class":"btn btn-sm","id":"li-cs-connect-me","title":"Mint and store a CoreSwift key for this workspace's own company — no key to paste",onclick:ICA},"Connect for me"));
        ob.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:ICLS},"Lists"));
        ob.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:ICPUSH},"Push a lead now"));
      }
      it.appendChild(ob);
      it.appendChild(buildIcForm(p,null,false));
    }
    grd.appendChild(it);
  });
  api("/api/v1/integrations/coreswift/status").then(function(s){
    var el=$("li-cs-status");
    if(el) el.innerHTML="Inbound: funnel opt-ins → "+(ICAddr(s.base_url)?X(s.base_url):"your CoreSwift CRM")+" — "+(s.connected?"key stored":"no key stored");
    ICSFILL(s);
  }).catch(function(e){
    var el=$("li-cs-status"); if(el) el.innerHTML="CoreSwift status unavailable: "+X(e.message||"");
    ICSFILL(null);
  });
}
/* fleet rule 2026-12-15: clicking Connect opens the provider config form IN PLACE — name,
   category, one-line description, labelled field(s), Save/Cancel, and Test where supported. */
function buildIcForm(p,rec,connected){
  var fid=p.key.replace(/[^a-z0-9]/g,"");
  var f=El("div",{id:"ic-form-"+fid,style:"display:none;margin-top:8px;padding:12px;border:1px solid #ddd6fe;border-radius:8px;background:#fff"});
  f.innerHTML='<p style="font-size:13px;font-weight:600;margin:0 0 2px">'+X(p.name)+'</p>'
    +'<p style="font-size:11px;color:#64748b;margin:0 0 8px">'+(p.category?X(p.category)+" &middot; ":"")+X(p.description||"")+'</p>';
  f.appendChild(El("label",{style:"font-size:12px;font-weight:600"},"API key"));
  f.appendChild(El("input",{id:"ick-"+p.key,type:"password",autocomplete:"new-password",placeholder:(connected?X(rec.api_key_masked||"key stored"):"Provider key"),style:"width:100%;padding:8px;margin:4px 0;border:1px solid #cbd5e1;border-radius:6px;font-size:13px"}));
  if(p.requires_base_url){
    f.appendChild(El("label",{style:"font-size:12px;font-weight:600"},"Base URL"));
    f.appendChild(El("input",{id:"icu-"+p.key,type:"text",placeholder:"Base URL",value:(rec&&rec.base_url)||"",style:"width:100%;padding:8px;margin:4px 0;border:1px solid #cbd5e1;border-radius:6px;font-size:13px"}));
  }
  var btns=El("div",{style:"display:flex;gap:6px;flex-wrap:wrap;margin-top:8px"});
  btns.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){ICC(p.key)}},"Save"));
  btns.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){var f=$("ic-form-"+fid); if(f) f.style.display="none";}},"Cancel"));
  btns.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){ICT(p.key)}},"Test connection"));
  f.appendChild(btns);
  return f;
}
function ICCAT(cat){
  window._icCat=cat;
  var wrap=$("li-ic-cats");
  if(wrap){ var bs=wrap.querySelectorAll("button"); for(var i=0;i<bs.length;i++){ bs[i].classList.toggle("btn-o", bs[i].getAttribute("data-cat")!==cat); } }
  LIC();
}
function LI(){
  // (kanban t_5a3c2d9c) The RETIRED key-mint leg and the "Your API Key" box were REMOVED here
  // with the retired credential surface. That leg was load-bearing: Promise.all REJECTS the whole
  // screen if any leg 404s, so leaving it would have blanked the Integration Centre.
  Promise.all([api("/api/v1/affiliate-products"),api("/api/v1/available-providers"),api("/api/v1/provider-keys")]).then(function(r){
    var pr=Array.isArray(r[0])?r[0]:(r[0]&&r[0].data?r[0].data:[]);
    var prov=Array.isArray(r[1])?r[1]:[];
    var pkeys={};
    (Array.isArray(r[2])?r[2]:[]).forEach(function(k){pkeys[k.provider]=k;});
    window._icProv=prov; window._icKeys=pkeys;

    $("ct").innerHTML='<div id="li-section"></div>';
    var root=$("li-section");

    // Integration Center — the LIVE available_providers catalogue (CoreSwift pinned first)
    // (fleet rule 2026-12-15) catalogue grid modelled on Global Control: header + subtitle, a live
    // N-connected count, a category filter, and cards whose Connect opens the config form IN PLACE.
    var connectedCount=0; Object.keys(pkeys).forEach(function(k){ if(pkeys[k].is_active!==false) connectedCount++; });
    var cats={}; prov.forEach(function(p){ if(p.coming_soon!==true) cats[p.category||"Other"]=1; });
    var catList=Object.keys(cats);
    var chips='<div id="li-ic-cats" style="display:flex;gap:6px;flex-wrap:wrap;margin:0 0 12px"><button class="btn btn-sm" data-cat="all" onclick="ICCAT(\'all\')">All</button>';
    catList.forEach(function(c){ chips+='<button class="btn btn-sm btn-o" data-cat="'+X(c)+'" onclick="ICCAT(\''+c.replace(/'/g,"\\'")+'\')">'+X(c)+'</button>'; });
    chips+='</div>';
    var ic_div=El("div",{"class":"cc"},'<h3>Integration Center</h3><p style="color:#64748b;font-size:13px;margin-bottom:10px">Connect FunnelSwift to the tools you already use. <strong>'+connectedCount+' connected</strong>. With CoreSwift CRM connected and lead sync switched on, every captured lead lands there as a contact — in the list and with the tags you choose.</p>'+chips+'<div id="li-ic-msg" style="display:none"></div><div class="grd" id="li-ic-grd"></div>');
    root.appendChild(ic_div);
    LIC();
    // Re-apply the last integration outcome: LI() rebuilds this whole section, so a message written
    // just before the reload would otherwise be erased with the old markup.
    if(_icLastMsg)ICMSG(_icLastMsg.text,_icLastMsg.ok);

    // Affiliate Products
    var ap_div=El("div",{"class":"cc"},'<h3>Affiliate Products</h3><div class="grd" id="li-ap-grd"></div>');
    var ap_grd=ap_div.querySelector("#li-ap-grd");
    if(!pr.length) ap_grd.innerHTML='<p style="color:#64748b;font-size:13px;grid-column:1/-1">None yet.</p>';
    else pr.forEach(function(p){
      var it=El("div",{"class":"it"});
      it.innerHTML='<h4>'+X(p.name||"Product")+'</h4><p>Type: '+X(p.type||"")+' | Price: $'+(p.price||"0")+' | Commission: '+(p.default_commission_rate||"0")+'%</p>';
      it.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){CA(p.id)}},"Copy Affiliate Link"));
      ap_grd.appendChild(it);
    });
    root.appendChild(ap_div);

    // (kanban t_0aaf0bc5) "Integration Targets" used to be a fourth section here: a second place to
    // store a URL and a key. It never sent anything (no dispatcher, no log, no test; 0 rows across
    // 16 tenants) and it duplicated the Webhooks screen, so the resource and its routes are retired
    // (migration 088). Every outbound destination is a webhook; a connection to another product's
    // API — IncentiveSwift, whose key this page hands the mobile app — is a provider key in the
    // Integration Center above, next to CoreSwift CRM.
    // CoreSwift lead sync (kanban t_87f66676): the switch, the target list and the extra tags were
    // reachable only by writing a tenant setting by hand. A guide sentence promised this control
    // before it existed; this is the control. It writes the SAME document every capture door reads.
    csSyncCard(root);
  });
}

function csSyncCard(root){
  var wrap=El("div",{"class":"cc"});
  wrap.innerHTML='<h3 style="margin:0 0 4px">CoreSwift lead sync</h3>'
   +'<div id="cs-state" style="opacity:.75;font-size:13px;margin-bottom:8px">Loading…</div>'
   +'<label style="display:flex;gap:8px;align-items:center;margin:6px 0"><input type="checkbox" id="cs-en"> Send new leads to CoreSwift</label>'
   +'<div style="margin:8px 0"><label style="font-size:13px">Send them to this CoreSwift list</label>'
   +'<select id="cs-list" style="width:100%;margin-top:4px"><option value="">— no list —</option></select>'
   +'<div id="cs-lists-note" style="font-size:12px;margin-top:4px"></div></div>'
   +'<div style="margin:8px 0"><label style="font-size:13px">Extra tags (optional, comma separated)</label>'
   +'<input id="cs-tags" placeholder="leave empty — each lead keeps its own tags" style="width:100%;margin-top:4px"></div>'
   +'<div style="font-size:12px;opacity:.7;margin:6px 0">A lead\'s own tags travel automatically: a lead tagged '
   +'“ADA Prospect” arrives tagged ADA Prospect. Anything here is applied to every lead as well — leave it empty '
   +'unless you want one tag on all of them.</div>'
   +'<div style="margin:10px 0 4px"><label style="font-size:13px;font-weight:600">Field mapping</label>'
   +'<div style="font-size:12px;opacity:.7;margin:2px 0 6px">Send a value from your lead to a CoreSwift field. '
   +'Use <code>field:&lt;answer key&gt;</code> for a form answer — e.g. <code>field:company_size</code> → '
   +'<code>Company Size</code>. The CoreSwift field is created the first time a value lands in it.</div>'
   // F-C (kanban t_93d4e854): the right-hand column is the CRM's OWN live field catalogue. Options are
   // filled from /api/v1/integrations/coreswift/contact-fields when the card opens, so a field created
   // in CoreSwift shows up next open with no rebuild — and when the list cannot be read the sentence
   // saying why is shown instead of a hardcoded list.
   +'<div id="cs-dst-note" style="font-size:12px;opacity:.7;margin:2px 0 6px">Loading your CoreSwift fields&hellip;</div>'
   +'<datalist id="cs-dst"></datalist>'
   +'<datalist id="cs-src"><option value="name"><option value="email"><option value="phone"><option value="company">'
   +'<option value="field:"></datalist>'
   +'<div id="cs-map"></div>'
   +'<button id="cs-map-add" class="btn" style="margin-top:6px">+ Add mapping</button></div>'
   +'<div style="margin:12px 0 4px;border-top:1px solid #e2e8f0;padding-top:10px">'
   +'<label style="font-size:13px;font-weight:600">Tag-to-list routing</label>'
   +'<div style="font-size:12px;opacity:.7;margin:2px 0 6px">Send different kinds of leads to different CoreSwift lists by their tag. When a lead\u2019s own tag matches a rule below, it goes to that list (with those extra tags) instead of the default list above. Rules are checked top to bottom and the first enabled match wins &mdash; use <strong>Move up / Move down</strong> to set the order. A lead that matches no rule keeps the default list above.</div>'
   +'<div id="cs-route"></div>'
   +'<button id="cs-route-add" class="btn" style="margin-top:6px">+ Add routing rule</button>'
   +'<button id="cs-route-save" class="btn" style="margin-top:6px">Save routing</button> <span id="cs-route-msg" style="font-size:13px;margin-left:8px"></span></div>'
   +'<button id="cs-save" class="btn">Save</button> <span id="cs-msg" style="font-size:13px;margin-left:8px"></span>'
   // F-B (kanban t_5a156c82): the per-event delivery state. Every capture queues a hand-off in the
   // same transaction as the lead, and the background job sends it on the contract ladder — so this
   // table is where a customer sees what happened to a given lead's CRM contact, including the
   // destination's own last error, without anyone reading an app log.
   +'<div style="margin:14px 0 4px;border-top:1px solid #e2e8f0;padding-top:10px">'
   +'<label style="font-size:13px;font-weight:600">Recent hand-offs to CoreSwift</label>'
   +'<div style="font-size:12px;opacity:.7;margin:2px 0 6px">A captured lead is queued the moment it is saved; the background job sends it. A failed hand-off is retried 5 times — 1m, 5m, 30m, 2h, 6h — and the destination\\u2019s own reason is shown here. <button id="cs-ev-refresh" class="btn" style="margin-left:6px">Refresh</button></div>'
   +'<div id="cs-ev"></div></div>'
   // F-C (kanban t_93d4e854): the same per-event view for the WorkflowSwift hand-off, which is now
   // queued in the capture transaction too — a WorkflowSwift outage costs a delay, never the event.
   +'<div style="margin:14px 0 4px;border-top:1px solid #e2e8f0;padding-top:10px">'
   +'<label style="font-size:13px;font-weight:600">Recent hand-offs to WorkflowSwift</label>'
   +'<div style="font-size:12px;opacity:.7;margin:2px 0 6px">Each new lead is queued for WorkflowSwift the moment it is saved, even while WorkflowSwift is unreachable. Retried 5 times — 1m, 5m, 30m, 2h, 6h — and the destination&rsquo;s own reason is shown here. “Accepted, no workflow matched” means WorkflowSwift took the lead and no active workflow is listening for FunnelSwift. <button id="cs-wf-refresh" class="btn" style="margin-left:6px">Refresh</button></div>'
   +'<div id="cs-wf-ev"></div></div>';
  root.appendChild(wrap);
  var storedList="";
  function mapRow(from,to){
    var row=document.createElement("div");
    row.className="cs-map-row";
    row.style.cssText="display:flex;gap:6px;margin:4px 0;align-items:center";
    row.innerHTML='<input class="cs-from" list="cs-src" placeholder="field:answer_key" style="flex:1" value="'+String(from||"").replace(/"/g,"&quot;")+'">'
      +'<span style="opacity:.6">→</span>'
      +'<input class="cs-to" list="cs-dst" placeholder="CoreSwift field (start typing)" style="flex:1" value="'+String(to||"").replace(/"/g,"&quot;")+'">'
      +'<button class="btn cs-map-del" title="Remove">✕</button>';
    row.querySelector(".cs-map-del").onclick=function(){row.remove();};
    $("cs-map").appendChild(row);
  }
  $("cs-map-add").onclick=function(){mapRow("","");};
  // Tag-to-list routing (kanban t_83b97e41): a per-workspace ordered set of {lead_tag -> CoreSwift
  // list} rules. `listOptions` is the same list picker data the single-list select above uses, so a
  // rule's destination is chosen from the workspace's real CoreSwift lists by name.
  var listOptions=[];
  function listOpts(sel){
    listOptions.forEach(function(l){
      var o=document.createElement("option");
      o.value=l.id; o.textContent=l.name+(l.member_count!=null?" ("+l.member_count+")":"");
      sel.appendChild(o);
    });
  }
  function routeRow(rule){
    rule=rule||{lead_tag:"",coreswift_list_id:"",coreswift_tags:[],enabled:true};
    var row=document.createElement("div");
    row.className="cs-route-row";
    row.style.cssText="border:1px solid #e2e8f0;border-radius:8px;padding:8px;margin:6px 0;background:#fff";
    row.innerHTML='<div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap">'
      +'<label style="font-size:12px;display:flex;align-items:center;gap:4px"><input class="r-en" type="checkbox" '+(rule.enabled!==false?"checked":"")+'> on</label>'
      +'<input class="r-tag" placeholder="Lead tag, e.g. Attorney" style="flex:1;min-width:150px" value="'+String(rule.lead_tag||"").replace(/"/g,"&quot;")+'">'
      +'</div>'
      +'<div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap;margin-top:6px">'
      +'<span style="font-size:12px;opacity:.7">\u2192 list</span>'
      +'<select class="r-list" style="flex:1;min-width:150px"><option value="">\u2014 no list \u2014</option></select>'
      +'<input class="r-tags" placeholder="Extra tags for this list (comma separated)" style="flex:1.5;min-width:150px" value="'+String((rule.coreswift_tags||[]).join(", ")).replace(/"/g,"&quot;")+'">'
      +'</div>'
      +'<div style="display:flex;gap:6px;margin-top:6px">'
      +'<button class="btn btn-sm btn-o r-up" title="Move up">\u2191</button>'
      +'<button class="btn btn-sm btn-o r-down" title="Move down">\u2193</button>'
      +'<button class="btn btn-sm btn-r r-del" title="Remove">\u2715</button>'
      +'</div>';
    var sel=row.querySelector(".r-list");
    listOpts(sel);
    if(rule.coreswift_list_id){
      var known=Array.prototype.some.call(sel.options,function(o){return o.value===rule.coreswift_list_id;});
      if(!known){var o2=document.createElement("option");o2.value=rule.coreswift_list_id;o2.textContent=rule.coreswift_list_id;o2.selected=true;sel.appendChild(o2);}
      sel.value=rule.coreswift_list_id;
    }
    row.querySelector(".r-del").onclick=function(){row.remove();};
    row.querySelector(".r-up").onclick=function(){
      var p=row.previousElementSibling;
      if(p&&p.className==="cs-route-row") row.parentNode.insertBefore(row,p);
    };
    row.querySelector(".r-down").onclick=function(){
      var n=row.nextElementSibling;
      if(n&&n.className==="cs-route-row") row.parentNode.insertBefore(n,row);
    };
    $("cs-route").appendChild(row);
  }
  $("cs-route-add").onclick=function(){routeRow(null);};
  $("cs-route-save").onclick=function(){
    var mappings=[];
    Array.prototype.forEach.call(document.querySelectorAll("#cs-route .cs-route-row"),function(row){
      var tag=row.querySelector(".r-tag").value.trim();
      var list=row.querySelector(".r-list").value||"";
      var tags=row.querySelector(".r-tags").value.split(",").map(function(x){return x.trim();}).filter(Boolean);
      var enabled=row.querySelector(".r-en").checked;
      if(tag) mappings.push({lead_tag:tag,coreswift_list_id:list,coreswift_tags:tags,enabled:enabled});
    });
    $("cs-route-msg").textContent="Saving\u2026";
    api("/api/v1/integrations/coreswift/mappings",{method:"PUT",body:JSON.stringify({mappings:mappings})}).then(function(r){
      var n=(r&&r.mappings)?r.mappings.length:0;
      $("cs-route-msg").textContent="Saved \u2014 "+n+" routing rule"+(n===1?"":"s")+".";
      // Re-render from the server's normalised answer, so the shown order is the canonical priority.
      var rows=document.querySelectorAll("#cs-route .cs-route-row");
      for(var i=rows.length-1;i>=0;i--) rows[i].remove();
      ((r&&r.mappings)||[]).forEach(routeRow);
    }).catch(function(e){
      $("cs-route-msg").textContent="Could not save: "+((e&&(e.error||e.message))||"error");
    });
  };
  api("/api/v1/integrations/coreswift/status").then(function(st){
    var sy=(st&&st.sync)||{};
    $("cs-en").checked=!!sy.enabled;
    storedList=sy.list_id||"";
    $("cs-tags").value=(sy.tags||[]).join(", ");
    (sy.mapping||[]).forEach(function(m){mapRow(m.from,m.to);});
    $("cs-state").textContent=(st&&st.connected)
      ? "Connected to CoreSwift"+(st.key_preview?" ("+st.key_preview+")":"")
      : (st&&st.can_auto_connect)
        ? "CoreSwift is not connected yet — but this company already has a CoreSwift account, so there is nothing to paste: press Connect for me in the Integration Center above."
        : "Not connected — lead sync needs a CoreSwift account. If you have one, paste its API key in the Integration Center above (CoreSwift \u2192 Settings \u2192 API keys). If you do not, create one at coreswiftcrm.com first; without it there is nothing to connect.";
    // Save stays available: turning the switch OFF must never depend on a key, and switching it ON
    // without one is refused by the API in words ("Connect CoreSwift first…") rather than by a dead
    // button that explains nothing.
    return api("/api/v1/integrations/coreswift/lists");
  }).then(function(ls){
    var arr = Array.isArray(ls) ? ls
            : (ls && ls.lists && Array.isArray(ls.lists.items)) ? ls.lists.items
            : (ls && ls.items) ? ls.items
            : (ls && Array.isArray(ls.data)) ? ls.data : [];
    listOptions=arr;
    arr.forEach(function(l){
      var o=document.createElement("option");
      o.value=l.id; o.textContent=l.name+(l.member_count!=null?" ("+l.member_count+")":"");
      $("cs-list").appendChild(o);
    });
    if(storedList){
      var known=Array.prototype.some.call($("cs-list").options,function(o){return o.value===storedList;});
      if(!known){var o2=document.createElement("option");o2.value=storedList;o2.textContent=storedList;o2.selected=true;$("cs-list").appendChild(o2);}
      $("cs-list").value=storedList;
    }
    // Tag-to-list routing rules, loaded once the list picker data is in hand (kanban t_83b97e41).
    api("/api/v1/integrations/coreswift/mappings").then(function(m){
      ((m&&m.mappings)||[]).forEach(routeRow);
    }).catch(function(e){
      var el=$("cs-route-msg");
      if(el) el.textContent="Routing rules could not be loaded: "+((e&&(e.error||e.message))||"error");
    });
  }).catch(function(e){
    // The status read and the list read share one chain, so a refused LIST lookup (no key yet, or
    // CoreSwift unreachable) used to overwrite the connection sentence with "Could not read the
    // CoreSwift connection" — although the connection HAD been read. Speak only about the list.
    var why=(e&&(e.error||e.message))||"no answer";
    if($("cs-state").textContent==="Loading…")
      $("cs-state").textContent="Could not read the CoreSwift connection right now.";
    if($("cs-lists-note")) $("cs-lists-note").textContent="The list picker could not be loaded: "+why;
  });
  $("cs-save").onclick=function(){
    var tags=$("cs-tags").value.split(",").map(function(x){return x.trim();}).filter(Boolean);
    var mapping=[];
    Array.prototype.forEach.call(document.querySelectorAll("#cs-map .cs-map-row"),function(row){
      var from=row.querySelector(".cs-from").value.trim(), to=row.querySelector(".cs-to").value.trim();
      if(from&&to) mapping.push({from:from,to:to});
    });
    var body={enabled:$("cs-en").checked,list_id:$("cs-list").value||"",tags:tags,mapping:mapping};
    $("cs-msg").textContent="Saving…";
    api("/api/v1/integrations/coreswift/sync",{method:"PUT",body:JSON.stringify(body)}).then(function(r){
      var sy=(r&&r.sync)||body;
      $("cs-msg").textContent="Saved — "+(sy.enabled?"leads will be sent":"sync is off")
        +(sy.enabled?(sy.list_id?" to that list":" (no list chosen: leads arrive without a list)"):"")+".";
    }).catch(function(e){
      $("cs-msg").textContent="Could not save: "+((e&&(e.error||e.message))||"error");
    });
  };
  // F-B: the per-event hand-off log. Status, attempt N/5 and the destination's last_error — the
  // same rows the background job reads, so what a person sees here cannot drift from what it does.
  function loadEvents(){
    var box=$("cs-ev"); if(!box) return;
    api("/api/v1/integrations/coreswift/events?limit=15").then(function(d){
      var ev=(d&&d.events)||[];
      var head='<div style="font-size:12px;margin-bottom:6px;opacity:.8">Queued: <strong>'+X(String(d.queued||0))+'</strong> · Failed: <strong>'+X(String(d.failed||0))+'</strong></div>';
      if(!ev.length){box.innerHTML=head+'<p style="color:#64748b;font-size:13px">No CoreSwift hand-offs yet.</p>';return;}
      var h=head+'<table><tr><th>When</th><th>Event</th><th>Lead</th><th>Status</th><th>Attempt</th><th>Last error</th></tr>';
      ev.forEach(function(r){
        var st=r.status||"";
        var cls=(st==="sent")?"bg":((st==="failed")?"br":"bb");
        var when=String(r.created_at||"").replace("T"," ").slice(0,19);
        var err=r.last_error||"";
        h+='<tr><td>'+X(when)+'</td><td>'+X(r.event||"-")+'</td><td style="font-size:11px" title="'+X(r.event_id||"")+'">'+(r.lead_id?X(String(r.lead_id).slice(0,8))+"&hellip;":"-")+'</td><td><span class="badge '+cls+'">'+X(st)+'</span></td><td>'+X(String(r.attempt||0))+' / '+X(String(r.max_attempts||5))+'</td><td style="max-width:360px;word-break:break-word;color:'+(st==="failed"?"#b91c1c":"#64748b")+'">'+(err?X(err):"-")+'</td></tr>';
      });
      box.innerHTML=h+"</table>";
    }).catch(function(e){
      box.innerHTML='<p style="color:#b91c1c;font-size:13px">Could not read the hand-off log: '+X((e&&(e.error||e.message))||"error")+'</p>';
    });
  }
  // F-C: the mapper's right-hand column is the CRM's own live catalogue. Read once when the card
  // opens; when it cannot be read the reason sentence is shown and the box stays free text.
  function loadFieldCatalogue(){
    var dl=$("cs-dst"), note=$("cs-dst-note");
    if(!dl) return;
    api("/api/v1/integrations/coreswift/contact-fields").then(function(d){
      while(dl.firstChild) dl.removeChild(dl.firstChild);
      var fields=(d&&d.fields)||[];
      fields.forEach(function(f){
        if(!f||!f.label) return;
        var o=document.createElement("option");
        o.value=f.label;
        o.label=(f.custom?"custom · ":"")+(f.key||f.label);
        dl.appendChild(o);
      });
      if(!note) return;
      if(d&&d.available&&fields.length){
        note.innerHTML="Suggestions come from your CoreSwift account right now ("+fields.length+" fields). Keep typing to use a field that is not listed yet — it is created when a value lands in it.";
      }else{
        note.textContent=(d&&d.reason)||"Your CoreSwift field list could not be read, so this box stays free text.";
        note.style.color="#b45309";
      }
    }).catch(function(e){
      if(!note) return;
      note.textContent="Your CoreSwift field list could not be read, so this box stays free text: "+((e&&(e.error||e.message))||"error");
      note.style.color="#b45309";
    });
  }
  // F-C: the WorkflowSwift hand-off log — queued in the capture transaction, sent by the background
  // job on the contract ladder. Outcome says what WorkflowSwift actually did with it.
  function loadWfEvents(){
    var box=$("cs-wf-ev"); if(!box) return;
    api("/api/v1/integrations/workflowswift/events?limit=15").then(function(d){
      var ev=(d&&d.events)||[];
      var head='<div style="font-size:12px;margin-bottom:6px;opacity:.8">Queued: <strong>'+X(String(d.queued||0))+'</strong> · Failed: <strong>'+X(String(d.failed||0))+'</strong></div>';
      if(!ev.length){box.innerHTML=head+'<p style="color:#64748b;font-size:13px">No WorkflowSwift hand-offs yet.</p>';return;}
      var h=head+'<table><tr><th>When</th><th>Event</th><th>Lead</th><th>Status</th><th>Outcome</th><th>Attempt</th><th>Last error</th></tr>';
      ev.forEach(function(r){
        var st=r.status||"";
        var cls=(st==="sent")?"bg":((st==="failed")?"br":"bb");
        var when=String(r.created_at||"").replace("T"," ").slice(0,19);
        var err=r.last_error||"";
        h+='<tr><td>'+X(when)+'</td><td>'+X(r.event||"-")+'</td><td style="font-size:11px" title="'+X(r.event_id||"")+'">'+(r.lead_id?X(String(r.lead_id).slice(0,8))+"&hellip;":"-")+'</td><td><span class="badge '+cls+'">'+X(st)+'</span></td><td>'+X(r.outcome||"-")+'</td><td>'+X(String(r.attempt||0))+' / '+X(String(r.max_attempts||5))+'</td><td style="max-width:320px;word-break:break-word;color:'+(st==="failed"?"#b91c1c":"#64748b")+'">'+(err?X(err):"-")+'</td></tr>';
      });
      box.innerHTML=h+"</table>";
    }).catch(function(e){
      box.innerHTML='<p style="color:#b91c1c;font-size:13px">Could not read the hand-off log: '+X((e&&(e.error||e.message))||"error")+'</p>';
    });
  }
  $("cs-wf-refresh").onclick=loadWfEvents;
  loadWfEvents();
  loadFieldCatalogue();
  $("cs-ev-refresh").onclick=loadEvents;
  loadEvents();
}
function LW(){
  api("/api/v1/webhooks").then(function(d){
    var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
    WHK=a;
    var gated=!LWGate();
    $("ct").innerHTML='<div class="cc"><h3>Webhooks ('+a.length+') <span id="lw-add"></span></h3><p style="color:#64748b;font-size:13px;margin-bottom:10px">Your own endpoints. Name each one, give it an <strong>https://</strong> URL and the <strong>events</strong> it is registered for &mdash; <strong id="lw-ev">lead.created, tag.updated</strong>. An <strong>Active</strong> webhook is called automatically when one of those events happens; press <strong>Test</strong> to check the endpoint now, or <strong>Log</strong> to see its delivery history and the last error of each attempt. Every delivery is one contract envelope (<code>event</code>, <code>event_id</code>, <code>workspace_id</code>, <code>occurred_at</code>, <code>person</code>, <code>data</code>, <code>tags</code>, <code>source_app</code>, <code>metadata</code>) signed with <code>X-Event-Signature: sha256=&lt;HMAC-SHA256&gt;</code>; the older <code>X-FunnelSwift-Signature</code> carries the same value. A failed delivery is retried 5 times &mdash; 1m, 5m, 30m, 2h, 6h.</p><div id="lw-list"></div></div>';
    // kanban t_9ae9e586: this screen used to be viewer + delete only, while POST /api/v1/webhooks
    // (plan-gated) and PUT /api/v1/webhooks/:id were both live - a workspace that could only delete.
    // Create, Edit and Test are wired here; the routes already exist and are tenant-scoped.
    $("lw-add").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){
      if(!LWGate()){KCUP("Webhooks are not included in your current plan. Upgrade to add one.");return;}
      MFW(null);
    }},(gated?"🔒 ":"")+"+ New webhook"));
    // kanban t_431faa99: the events this build can actually emit, published by the API, so this
    // screen names the same list the dispatcher matches on instead of a placeholder that drifts.
    api("/api/v1/webhook-events").then(function(d){
      LWEV=(d&&d.events)||null;
      var s=$("lw-ev");
      if(s&&LWEV&&LWEV.length)s.textContent=LWEV.join(", ");
    }).catch(function(){});
    var list=$("lw-list");
    if(!a.length){list.innerHTML='<p style="color:#64748b;padding:20px;text-align:center">No webhooks yet.</p>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Name</th><th>Events</th><th>URL</th><th>Status</th><th>Created</th><th></th></tr>';
    a.forEach(function(w){
      var tr=El("tr");
      // kanban t_9ae9e586: the cell read w.event - a key the Webhook model never serializes - so every
      // row printed "-" on a row that has events. `events` is a JSONB array; print its badges.
      tr.innerHTML='<td><strong>'+X(w.name||"-")+'</strong>'+(w.secret_set?' <span class="badge bb" title="A signing secret is stored (encrypted). Deliveries carry X-Event-Signature and X-FunnelSwift-Signature.">signed</span>':'')+'</td><td>'+(Array.isArray(w.events)&&w.events.length?w.events.map(function(e){return '<span class="badge bb">'+X(e)+'</span>';}).join(" "):"-")+'</td><td style="max-width:260px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">'+X(w.url||"-")+'</td><td><span class="badge '+(w.is_active===false?"br":"bg")+'">'+(w.is_active===false?"Inactive":"Active")+'</span>'+deliveryChip(w.last_delivery)+'</td><td>'+(w.created_at?TSFMT(w.created_at,0):"-")+'</td><td></td>';
      var td=tr.querySelectorAll("td")[5];
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFW(w.id)}},"Edit"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){TW(w.id)}},"Test"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){LWL(w.id)}},"Log"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){DW(w.id)}},"Del"));
      tbl.appendChild(tr);
    });
    list.appendChild(tbl);
  }).catch(function(e){if(e&&e.message==="upgrade_required")return;showMsg((e&&e.message)||"Failed to load webhooks","me");});
}
function MFW(id){
  var w=null;
  if(id){
    w=(WHK||[]).filter(function(x){return String(x.id)===String(id);})[0]||null;
    // A row that is not in the list opens NO form: a blank editor over a live PUT is how a no-touch
    // Save silently blanks a row (the class t_ae907da8 fixed in the console).
    if(!w){showMsg("That webhook is not in the list any more.","me");return;}
  } else w={name:"",url:"",events:[],is_active:true};
  O(id?"Edit Webhook":"Add Webhook",function(){
    var mb=$("mb");
    mb.appendChild(ff("Name", El("input",{id:"wn",value:w.name||"",placeholder:"Lead notifications"})));
    mb.appendChild(ff("URL", El("input",{id:"wu",value:w.url||"",placeholder:"https://example.com/hooks/funnelswift"})));
    // Contract v1: the signing secret is write-only. The stored value is encrypted and never
    // returned by any read, so the editor shows only whether one exists. Blank = keep (edit) or
    // no secret (create); typing a value replaces it.
    mb.appendChild(ff("Signing secret (optional)", El("input",{id:"ws",type:"password",autocomplete:"new-password",placeholder:(id&&w.secret_set)?"A secret is stored — type a new one to replace it":"Set a secret to sign every delivery"})));
    var secNote=El("p",{style:"color:#64748b;font-size:12px;margin:-6px 0 10px"});
    secNote.textContent=(id&&w.secret_set)
      ?"A signing secret is stored encrypted and is never shown again. Leave this blank to keep it, or type a new value to replace it. Receivers verify X-Event-Signature: sha256=HMAC-SHA256(secret, raw body); X-FunnelSwift-Signature carries the same value."
      :"Deliveries are unsigned until you set one. Receivers verify X-Event-Signature: sha256=HMAC-SHA256(secret, raw body); X-FunnelSwift-Signature carries the same value.";
    mb.appendChild(secNote);
    if(id&&w.secret_set){
      mb.appendChild(ff("Clear stored secret", El("input",{id:"wsc",type:"checkbox"})));
    }
    mb.appendChild(ff("Events (comma-separated)", El("input",{id:"we",value:(w.events||[]).join(", "),placeholder:(LWEV||["lead.created","tag.updated"]).join(", ")})));
    mb.appendChild(ff("Active", El("input",{id:"wa",type:"checkbox",checked:w.is_active!==false?"checked":null})));
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){SW(id)}},(id?"Save":"Create")));
  });
}
/* Sends every field on every save. PUT /api/v1/webhooks/:id keeps the stored value for an ABSENT
   key and re-validates the URL only when the request changes it (t_ae907da8), so an unchanged form
   is a 200 no-op and a rename cannot be wedged by a hostname that stopped resolving. */
function SW(id){
  var ev=$("we").value.split(",").map(function(s){return s.trim();}).filter(Boolean);
  var d={name:$("wn").value.trim(),url:$("wu").value.trim(),events:ev,is_active:$("wa").checked};
  if(!d.name||!d.url){showMsg("Name and URL are required.","me");return;}
  // The secret is write-only: send it only when the operator typed a new one, or when they ticked
  // "Clear stored secret". An ABSENT key keeps the stored value, so a no-touch save never blanks
  // a credential; an empty string is the explicit clear the API understands.
  var ws=$("ws"), wsc=$("wsc");
  if(wsc&&wsc.checked){d.secret="";}
  else if(ws&&ws.value.trim()){d.secret=ws.value.trim();}
  var m=id?"PUT":"POST", u=id?"/api/v1/webhooks/"+id:"/api/v1/webhooks";
  showMsg("Saving...","mi");
  api(u,{method:m,body:JSON.stringify(d)}).then(function(){C();S("webhooks")})
    .catch(function(e){if(e&&e.message==="upgrade_required")return;showMsg(e.message||"Save failed","me");});
}
/* POST /api/v1/webhooks/:id/test was live with no caller on ANY surface (kanban t_9ae9e586). Its
   answer is rendered in a small modal: showMsg writes into the modal's own message slot, which is
   invisible when the modal is closed. */
function TW(id){
  O("Webhook test",function(){
    $("mb").innerHTML='<p style="color:#64748b;font-size:13px">Posting a test payload to the endpoint&hellip;</p>';
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Close"));
    api("/api/v1/webhooks/"+id+"/test",{method:"POST"}).then(function(r){
      var ok=r&&r.status!=="error";
      showMsg(ok?("Delivered \u2014 the endpoint answered HTTP "+(r&&r.status!=null?r.status:"?")):("Test failed: "+((r&&r.error)||"no response from the endpoint")),ok?"mi":"me");
    }).catch(function(e){if(e&&e.message==="upgrade_required")return;showMsg(e.message||"Test failed","me");});
  });
}
function DW(id){if(confirm("Delete this webhook?")) api("/api/v1/webhooks/"+id,{method:"DELETE"}).then(function(){S("webhooks")}).catch(function(e){showMsg(e.message||"Delete failed","me")});}

/* The delivery log of one webhook (kanban t_431faa99). Until delivery existed there was nothing to
   show, so this view did not exist either; the API route is GET /api/v1/webhooks/:id/deliveries and
   the rows are the attempts themselves — status, HTTP code, and which attempt (n of 3). LWEV is the
   vocabulary the API publishes, cached by LW(). */
var LWEV=null;
function LWL(id){
  O("Webhook deliveries",function(){
    $("mb").innerHTML='<p style="color:#64748b;font-size:13px">Loading&hellip;</p>';
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Close"));
    api("/api/v1/webhooks/"+id+"/deliveries").then(function(d){
      var a=Array.isArray(d)?d:(d&&d.data?d.data:[]);
      var box=$("mb");
      if(!a.length){box.innerHTML='<p style="color:#64748b;font-size:13px">No deliveries recorded yet. This log fills the first time an event fires the webhook.</p>';return;}
      var h='<table><tr><th>When</th><th>Event</th><th>Event ID</th><th>Status</th><th>Code</th><th>Attempt</th><th>Last error</th></tr>';
      a.forEach(function(r){
        var st=r.status||"-";
        var cls=(st==="success")?"bg":((st==="failed")?"br":"bb");
        var when=TSFMT(r.delivered_at,1);
        var eid=r.event_id?String(r.event_id):"";
        var err=r.last_error||"";
        h+='<tr><td>'+X(when||"-")+'</td><td><span class="badge bb">'+X(r.event||"-")+'</span></td><td'+(eid?' title="'+X(eid)+'"':'')+'>'+(eid?X(eid.slice(0,8))+"&hellip;":"-")+'</td><td><span class="badge '+cls+'">'+X(st)+'</span></td><td>'+(r.status_code==null?"-":X(String(r.status_code)))+'</td><td>'+X(String(r.attempt||0))+' / '+X(String(r.max_attempts||5))+'</td><td style="max-width:340px;word-break:break-word;color:'+(st==="failed"?"#b91c1c":"#64748b")+'">'+(err?X(err):"-")+'</td></tr>';
      });
      h+='</table>';
      box.innerHTML=h;
    }).catch(function(e){showMsg((e&&e.message)||"Could not load deliveries","me");});
  });
}

/* (kanban t_5a3c2d9c) The key-management view (LK + GKA + DK) was RETIRED with the credential
   surface: its routes answer 404 now. Removed with the nav tab, the TI title, the loader
   registry entry and the inline-guide page entry. */
var MCP_SPECS=[
  ["list_funnels","funnels — name, slug, headline, views, live/idle"],
  ["list_pages","landing pages — title, slug, template, block count, last edit"],
  ["get_page","one landing page's settings (never its password hash or layout blob)"],
  ["page_stats","per-page daily views, clicks, shares, QR scans, unique visitors"],
  ["list_leads","leads — name, email, phone, stage, score"],
  ["lead_events","what a lead did — event, page, time"],
  ["list_form_submissions","capture-form submission log"],
  ["list_tags","tags and the group each one sits in"],
  ["list_email_domains","your sending domains and whether they are verified"],
  ["list_invoices","your invoices — amount, status, due and paid dates"],
  ["list_affiliate_products","affiliate products you can promote, and your commission"],
  ["list_affiliate_commissions","affiliate commissions split into the in-house book and the partner book"],
  ["list_affiliate_payouts","affiliate payouts recorded for this workspace, and what each affiliate is owed"],
  ["get_coreswift_mappings","CoreSwift tag-to-list routing rules — which tag lands in which list"],
  ["create_funnel","make a funnel — name required, page copy optional"],
  ["update_funnel","change a funnel's name, copy, phone prompt or pause switch"],
  ["archive_funnel","pause a funnel's public page without deleting it"],
  ["create_page","make a landing page — title required, slug allocated for you"],
  ["update_page","change a landing page's title, copy, theme, colours or blocks"],
  ["archive_page","stop a landing page serving without deleting it"],
  ["create_lead","add a lead — name, email, phone, company, source, tags"],
  ["update_lead","change a lead's fields, stage, status or tags"],
  ["archive_lead","archive a lead (status becomes archived; nothing is deleted)"],
  ["create_tag","make a tag, within the plan's tag allowance"],
  ["update_tag","rename or recolour a tag, or move it between groups"],
  ["archive_tag","remove a tag only when hard_delete is true — it has no archive state"],
  ["create_campaign","make a campaign — name required, type and status optional"],
  ["update_campaign","change a campaign's name, type, description or status"],
  ["archive_campaign","archive a campaign (status becomes archived; nothing is deleted)"],
  ["create_tag_group","make a tag group, within the plan's allowance"],
  ["update_tag_group","rename, reorder or change whether a tag group collapses"],
  ["archive_tag_group","remove a tag group only when hard_delete is true — its tags are kept"],
  ["create_tag_rule","make an automatic tagging rule — needs a trigger tag and an action"],
  ["update_tag_rule","change a rule's name, action, action tag or active switch"],
  ["archive_tag_rule","switch a tagging rule off without deleting it"],
  ["create_web_to_lead","make a capture form — name required, fields and tag binding optional"],
  ["update_web_to_lead","change a capture form's copy, fields, redirect or tag binding"],
  ["archive_web_to_lead","switch a capture form off; the form and its key are kept"],
  ["create_webhook","make an outbound webhook — name, url and events required"],
  ["update_webhook","change a webhook's name, url, events, active switch or signing secret"],
  ["archive_webhook","switch a webhook off so nothing is delivered to it"],
  ["create_qr_code","make a QR code for a landing page or funnel page"],
  ["update_qr_code","rename a QR code or switch it on/off"],
  ["archive_qr_code","switch a QR code off; the code and its history are kept"],
  ["set_coreswift_mappings","replace the CoreSwift tag-to-list routing rules"],
  ["apply_card_palette","derive and save a readable card palette (monochromatic or analogous) from one base colour"],
  ["list_cards","cards — title, slug, template, block count, last edit"],
  ["get_card","one card's settings (never its password hash or layout blob)"],
  ["create_card","make a card — title required, slug allocated for you"],
  ["update_card","change a card's title, copy, theme, colours or blocks"],
  ["archive_card","stop a card serving without deleting it"],
  ["get_seo_settings","the platform SEO settings behind every public page (operator key only)"],
  ["update_seo_settings","change the platform SEO settings — search, share card, analytics ids (operator key only)"],
  ["get_site_settings","this workspace's settings rows, with provider credentials masked"],
  ["update_site_settings","change one setting — domain, subdomain, company name, mail configuration"],
  ["list_team","who is in this workspace, their role and the seat allowance"],
  ["invite_team_member","add a teammate — their password is minted and emailed"],
  ["update_team_member","change a teammate's role; their open sessions end"],
  ["remove_team_member","take a teammate's access away — a deactivation, not a delete"],
  ["list_consent_checks","shared consent service check answers — queue and send points, allowed or stopped"],
  ["list_suppressions","the do-not-mail list — who asked to stop receiving mail"],
  ["add_suppression","record a do-not-mail entry for an address"],
  ["remove_suppression","undo one do-not-mail entry"],
  ["get_analytics","views, visitors, leads, clicks, shares and QR scans for this workspace"],
  ["list_playbooks","the standing strategies this workspace runs, each with its ONE goal, its last-30-days result and its whole record"],
  ["get_playbook","one playbook with its 30-day result and its full version history"],
  ["set_playbook_enabled","switch one playbook on or off (off stops new enrolments; anyone mid-sequence keeps the rest)"],
  ["list_legal_documents","this workspace's legal library — campaign rules, privacy, terms, affiliate disclosure, GDPR and cookie consent, each with its resolved text and source"],
  ["get_legal_document","one legal document (campaign_rules, privacy_policy, terms_of_service, affiliate_disclosure, gdpr_notice, cookie_consent)"],
  ["set_legal_document","store one legal document — the account default every surface inherits (campaign pages, email footers, consent wording)"],
  ["get_home_page","which card kntcrd.com/<username> opens (your home card), your username link and every card's address"],
  ["set_home_page","pick the card kntcrd.com/<username> opens — a card id, or null to go back to your first card"]
];
var MCP_ENDPOINT='https://app.funnelswift.net/mcp';
var MCP_CONFIG_TEXT='{\n'
 +'  "mcpServers": {\n'
 +'    "funnelswift": {\n'
 +'      "url": "'+MCP_ENDPOINT+'",\n'
 +'      "headers": { "Authorization": "Bearer YOUR_API_KEY" }\n'
 +'    }\n'
 +'  }\n'
 +'}';
function mcpToolsHtml(){
  var h="";
  MCP_SPECS.forEach(function(s){
    h+='<li><code>'+s[0]+'</code> — '+s[1]+'</li>';
  });
  return h;
}
function LMCP(){
  var email=(U&&(U.email||U.name))||'this account';
  var ep=MCP_ENDPOINT;
  var inner=''
    +'<div style="font-size:11px;letter-spacing:.09em;color:#94a3b8;font-weight:700">FUNNELSWIFT AI › CONNECT</div>'
    +'<h2 style="margin:6px 0 4px;font-size:22px">Connect AI with FunnelSwift</h2>'
    +'<p style="color:#64748b;font-size:13px;margin:0 0 18px;max-width:70ch">Ask Claude or ChatGPT about your leads, funnels, campaigns and tags — and have it find things for you.</p>'

    /* ── 1. THE KEY — FIRST card on this screen (plan §6.4, David 2026-11-25) ── */
    +'<div class="cc" id="mcp-key-card" style="margin-bottom:12px">'
    +'  <h3 style="margin:0 0 4px;font-size:15px">Your workspace key</h3>'
    +'  <p style="font-size:11px;color:#94a3b8;margin:0 0 10px">The MCP service accepts this workspace\'s API key as a Bearer token. It is listed by its first characters only. <strong>View</strong> shows the whole key in one click and every view is recorded; <strong>Copy</strong> puts it on your clipboard without showing it. A key is only replaced on the <strong>API Keys</strong> screen — never here.</p>'
    +'  <div id="mcp-key-list" style="margin-bottom:8px"></div>'
    +'  <div id="mcp-key-out"></div>'
    +'</div>'

    /* ── 2. CONNECT: client tabs + numbered steps ─────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <div style="display:flex;gap:8px;margin-bottom:12px">'
    +'    <button class="btn btn-sm" id="mcpTabChatgpt" onclick="MCPCLIENT(\'chatgpt\')" style="font-weight:600">ChatGPT</button>'
    +'    <button class="btn btn-sm" id="mcpTabClaude" onclick="MCPCLIENT(\'claude\')" style="font-weight:600">Claude</button>'
    +'  </div>'
    +'  <div style="font-size:11px;letter-spacing:.09em;color:#94a3b8;font-weight:700;margin-bottom:6px">CONNECT WITH YOUR API KEY</div>'
    +'  <p style="color:#64748b;font-size:13px;margin:0 0 14px;max-width:70ch">For ChatGPT and Claude on the web. There is no app to install: you give your AI client this workspace\'s API key, so every answer is scoped to <strong>your</strong> data and nobody else\'s.</p>'
    +'  <div id="mcpSteps"></div>'
    +'  <p style="color:#94a3b8;font-size:11px;line-height:1.7;margin:10px 0 0">Connectors are available on paid ChatGPT and Claude plans. Be signed in to the same browser first. The key acts as the account that created it, so treat it like a password.</p>'
    +'</div>'

    /* ── 3. Ready to connect ──────────────────────────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">'
    +'    <span style="width:9px;height:9px;border-radius:50%;background:#22c55e;display:inline-block"></span>'
    +'    <strong style="font-size:14px">Ready to connect</strong>'
    +'    <span style="font-size:12px;color:#64748b">Your account: <strong>'+X(email)+'</strong> — the AI reads this account and no other.</span>'
    +'  </div>'
    +'  <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px">'
    +'    <button class="btn btn-sm" onclick="MCPTEST()">Test connection</button>'
    +'    <button class="btn btn-sm" onclick="MCPCLIP(MCP_CONFIG_TEXT)">Copy my setup</button>'
    +'    <button class="btn btn-sm" onclick="var e=document.getElementById(\'mcp-advanced\');if(e){e.open=true;e.scrollIntoView({behavior:\'smooth\'});}">Advanced setup</button>'
    +'  </div>'
    +'  <div id="mcp-test-out" style="margin-top:10px"></div>'
    +'</div>'

    /* ── 4. What can I ask FunnelSwift? ───────────────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <h3 style="margin:0 0 4px;font-size:15px">What can I ask FunnelSwift?</h3>'
    +'  <p style="color:#64748b;font-size:12px;margin:0 0 12px">Every line below is a question your data can answer today. Press Copy and paste it into the AI client.</p>'
    +'  <div id="mcp-examples"></div>'
    +'</div>'

    /* ── 5. Don\'t know what to ask? ───────────────────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <h3 style="margin:0 0 4px;font-size:15px">Don\'t know what to ask?</h3>'
    +'  <p style="color:#64748b;font-size:12px;margin:0 0 10px">Say what you are trying to do and we will suggest the questions that fit your goal.</p>'
    +'  <div style="display:flex;gap:8px;flex-wrap:wrap">'
    +'    <input id="mcp-goal" placeholder="I want to …" style="flex:1;min-width:240px;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px">'
    +'    <button class="btn btn-sm" onclick="MCPIDEAS()">Give me ideas</button>'
    +'  </div>'
    +'  <div id="mcp-ideas" style="margin-top:10px"></div>'
    +'</div>'

    /* ── 6. What it can read ──────────────────────────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <h3 style="margin:0 0 4px;font-size:15px">What the AI can read and change</h3>'
    +'  <p style="color:#64748b;font-size:12px;margin:0 0 10px">These are the real tools this app exposes to a workspace key — each one scoped to this workspace.</p>'
    +'  <details id="mcp-advanced"><summary style="cursor:pointer;font-weight:600;font-size:13px">Show all '+MCP_SPECS.length+' data areas</summary>'
    +'    <ul style="font-size:12px;color:#334155;line-height:1.9;padding-left:18px;margin:10px 0 0">'+mcpToolsHtml()+'</ul>'
    +'  </details>'
    +'</div>'

    /* ── 7. What it will not do ───────────────────────────────────────────── */
    +'<div class="cc" style="margin-bottom:12px">'
    +'  <h3 style="margin:0 0 8px;font-size:15px">What it will not do</h3>'
    +'  <ul style="font-size:12px;color:#334155;line-height:1.9;padding-left:18px;margin:0">'
    +'    <li>It can change only the four things this workspace owns — funnels, landing pages, leads and tags — and every change is recorded with your key and the row it touched.</li>'
    +'    <li>It archives rather than deletes: a funnel or page is paused, a lead is marked archived. A tag has no archive state, so removing one needs an explicit hard_delete.</li>'
    +'    <li>It cannot run free-form SQL, change your plan or billing, or act on the platform.</li>'
    +'    <li>It cannot see another workspace. The scope is this account\'s rows, enforced in the query, not in the prompt.</li>'
    +'    <li>It cannot use operator tools: your key is refused anything that spans accounts.</li>'
    +'    <li>It has no consent screen — the key <em>is</em> the connection. Revoke it here and the AI loses access immediately.</li>'
    +'  </ul>'
    +'</div>'

    /* ── 8. Developer drawer: the copy-paste config ───────────────────────── */
    +'<div class="cc">'
    +'  <h3 style="margin:0 0 4px;font-size:15px">Developer setup</h3>'
    +'  <p style="color:#64748b;font-size:12px;margin:0 0 10px">Paste this into an MCP client config (Claude Desktop, Cursor, Hermes) and replace YOUR_API_KEY with this workspace\'s key.</p>'
    +'  <pre id="mcp-config" style="background:#0f172a;color:#e2e8f0;padding:12px;border-radius:8px;font-size:11px;overflow-x:auto;margin:0">'+X(MCP_CONFIG_TEXT)+'</pre>'
    +'  <button class="btn btn-sm" style="margin-top:8px" onclick="MCPCLIP(MCP_CONFIG_TEXT)">Copy config</button>'
    +'</div>';

  $("ct").innerHTML='<div id="mcp-root" style="padding-bottom:0">'+inner+'</div>';
  MCPCLIENT('chatgpt');
  MCPEXAMPLES();
  MCPTLOAD();
}

/* The client tabs: the same six steps, with the client\'s own wording for where Connectors live. */
var MCP_CLIENT='chatgpt';
function MCPCLIENT(which){
  MCP_CLIENT=which||'chatgpt';
  var a=$("mcpTabChatgpt"), b=$("mcpTabClaude");
  if(a&&b){
    var on="font-weight:700;background:#4f46e5;color:#fff;border-color:#4f46e5";
    var off="font-weight:600";
    a.setAttribute("style", on.indexOf("x")>=0 ? off : off);
    if(MCP_CLIENT==='chatgpt'){ a.setAttribute("style","font-weight:700"); b.setAttribute("style","font-weight:600"); }
    else { b.setAttribute("style","font-weight:700"); a.setAttribute("style","font-weight:600"); }
  }
  var where = MCP_CLIENT==='chatgpt'
    ? 'In ChatGPT, open <strong>Settings → Connectors</strong> and switch on <strong>Developer mode</strong>.'
    : 'In Claude, open <strong>Settings → Connectors</strong> and press <strong>Add custom connector</strong>.';
  var addr='<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:6px 0 2px">'
    +'<code style="padding:7px 10px;background:#f1f5f9;border-radius:6px;font-size:12px">'+X(MCP_ENDPOINT)+'</code>'
    +'<button class="btn btn-sm" onclick="MCPCLIP(MCP_ENDPOINT)">Copy</button></div>';
  function step(n,head,body,extra){
    return '<div style="display:flex;gap:12px;margin-bottom:13px">'
      +'<div style="flex:0 0 26px;height:26px;border-radius:50%;background:#4f46e5;color:#fff;display:flex;align-items:center;justify-content:center;font-size:13px;font-weight:700">'+n+'</div>'
      +'<div style="flex:1"><div style="font-weight:600;margin-bottom:2px">'+head+'</div>'
      +'<div style="color:#64748b;font-size:12px">'+body+'</div>'+(extra||'')+'</div></div>';
  }
  var h=''
    +step(1,'Open it on a computer, not your phone','The phone apps cannot add a custom connector.')
    +step(2,'Find Connectors in settings',where)
    +step(3,'Add a custom connector','Press <strong>+</strong> and name it <strong>FunnelSwift</strong>.')
    +step(4,'Paste this address into the URL box',addr)
    +step(5,'Choose <strong>API key / Bearer token</strong> where it asks how to sign in','Paste the key from the card below. Never choose OAuth — this service does not offer it.')
    +step(6,'Press Create, then test the connection','The client lists the tools immediately: your funnels, landing pages, page statistics, leads, lead events, tags, sending domains, invoices and affiliate products.');
  $("mcpSteps").innerHTML=h;
}

/* Example questions, grouped by the product\'s real verbs, two columns, each line copyable. */
var MCP_EXAMPLES=[
  ['Find','How many leads did I capture this week?','Show me my 10 newest leads and which form they came from','Which funnel produced the most leads last month?','Find every lead tagged as a customer','Which Kinetic Card got the most scans?'],
  ['Build','Create a biolink page for my business with four link blocks','Add a new link block to one of my pages'],
  ['Understand','Which of my campaigns is running right now?','What is my lead count by tag?','Show me the tag changes made in the last 30 days','Which affiliate brought me the most leads?','Do I have any open support requests?']
];
function MCPEXAMPLES(){
  var box=$("mcp-examples"); if(!box) return;
  function card(q){
    return '<div style="display:flex;gap:8px;align-items:center;justify-content:space-between;padding:9px 11px;border:1px solid #e2e8f0;border-radius:8px;margin-bottom:7px;background:#fff">'
      +'<span style="font-size:13px">'+X(q)+'</span>'
      +'<button class="btn btn-sm" onclick="MCPCLIP('+JSON.stringify(q).replace(/"/g,'&quot;')+')">Copy</button></div>';
  }
  var h='';
  MCP_EXAMPLES.forEach(function(g){
    var items=g.slice(1);
    var left=items.filter(function(_,i){return i%2===0}).map(card).join('');
    var right=items.filter(function(_,i){return i%2===1}).map(card).join('');
    h+='<div style="font-size:11px;letter-spacing:.09em;color:#94a3b8;font-weight:700;margin:14px 0 8px">'+g[0].toUpperCase()+'</div>'
      +'<div style="display:grid;grid-template-columns:1fr 1fr;gap:12px"><div>'+left+'</div><div>'+right+'</div></div>';
  });
  box.innerHTML=h;
}
function MCPIDEAS(){
  var g=($("mcp-goal")&&$("mcp-goal").value||'').toLowerCase();
  var base=[
    'Which of my funnels captured the most leads in the last 30 days, and where did those visitors come from?',
    'Show me my five newest leads with their tag and the form they came from.',
    'Which tags have grown fastest this month?',
    'Which affiliate brought me the most leads, and what did they promote?',
    'Do I have any support requests still open?'
  ];
  var pick=base;
  if(/lead|forma|capture/.test(g)) pick=[base[1],base[0],base[3],base[2]];
  else if(/tag/.test(g)) pick=[base[2],base[1],base[0],base[4]];
  else if(/affiliate|referr/.test(g)) pick=[base[3],base[0],base[1],base[2]];
  else if(/support|ticket|help/.test(g)) pick=[base[4],base[1],base[0],base[2]];
  var box=$("mcp-ideas"); if(!box) return;
  box.innerHTML=pick.map(function(q){
    return '<div style="display:flex;gap:8px;align-items:center;justify-content:space-between;padding:9px 11px;border:1px solid #e2e8f0;border-radius:8px;margin-bottom:7px;background:#fff">'
      +'<span style="font-size:13px">'+X(q)+'</span>'
      +'<button class="btn btn-sm" onclick="MCPCLIP('+JSON.stringify(q).replace(/"/g,'&quot;')+')">Copy</button></div>';
  }).join('');
}

/* Test connection — says exactly what it measured. The browser cannot call the MCP service (it sends
   no CORS header for this origin), so the honest check is the credential this workspace will present:
   it must exist, be active, and be un-revoked. That is read from the app\'s own /api/v1/api-keys. */
function MCPTEST(){
  var out=$("mcp-test-out"); if(!out) return;
  out.innerHTML='<span style="font-size:12px;color:#64748b">Checking…</span>';
  api("/api/v1/api-keys").then(function(d){
    var ks=((d&&d.api_keys)||[]).filter(function(k){return !k.revoked_at});
    if(!ks.length){
      out.innerHTML='<div style="border:1px solid #fecaca;background:#fef2f2;color:#991b1b;border-radius:8px;padding:10px;font-size:12px">'
        +'<strong>No active key.</strong> Create one on the Settings screen, then run this check again.</div>';
      return;
    }
    var k=ks[0];
    out.innerHTML='<div style="border:1px solid #bbf7d0;background:#f0fdf4;color:#14532d;border-radius:8px;padding:10px;font-size:12px">'
      +'<strong>✅ Key check passed.</strong> Your workspace key <strong>'+X(k.name||'API key')+'</strong> '
      +'<code style="font-size:11px">'+X(k.key_prefix)+'…</code> is active and was created '+TSFMT(k.created_at)+'.'
      +'<br><span style="color:#166534">The AI client presents it as a Bearer token to <code>'+X(MCP_ENDPOINT)+'</code>; '
      +'the service then reads this workspace\'s rows only. This panel cannot call the AI service from your browser, '
      +'so the connection itself is confirmed by the client on first connect — the tool list appears immediately when it works.</span></div>';
  }).catch(function(e){
    out.innerHTML='<div style="border:1px solid #fecaca;background:#fef2f2;color:#991b1b;border-radius:8px;padding:10px;font-size:12px">'
      +X((e&&e.message)||'Could not read your keys.')+'</div>';
  });
}
/* The key card reads the same GET /api/v1/api-keys the Settings screen reads; View/Copy call the
   app's existing reveal route (one click, console session only — plan §6.2). Prefix only until a
   View, exactly like the Settings API-keys screen. NO rotate control on this screen: plan §6.4 says
   a key rotates at its original location, so the handler and the button were removed here. */
function MCPTLOAD(){
  var box=$("mcp-key-list"); if(!box) return;
  api("/api/v1/api-keys").then(function(d){
    var ks=(d&&d.api_keys)||[];
    var live=ks.filter(function(k){return !k.revoked_at;});
    if(!live.length){ box.innerHTML='<p style="color:#94a3b8;font-size:12px">No active API keys yet. Create one on the Settings screen to connect an MCP client.</p>'; return; }
    var h='';
    live.forEach(function(k){
      h+='<div style="display:flex;justify-content:space-between;gap:8px;align-items:center;padding:6px 0;border-bottom:1px solid #f1f5f9">'
        +'<span style="font-size:12px"><strong>'+X(k.name||"API key")+'</strong> '
        +'<code style="font-size:11px;color:#4f46e5">'+X(k.key_prefix)+'&hellip;</code>'
        +'<br><span style="color:#94a3b8;font-size:11px">Created '+TSFMT(k.created_at)+'</span></span>'
        +'<span style="white-space:nowrap;font-size:11px">'
        +'<a href="#" data-mcp-view="'+X(k.id)+'" style="color:#2563eb;margin-right:8px">View</a>'
        +'<a href="#" data-mcp-copy="'+X(k.id)+'" style="color:#2563eb">Copy</a>'
        +'</span></div>';
    });
    box.innerHTML=h;
    function wire(attr,fn){ Array.prototype.forEach.call(box.querySelectorAll("["+attr+"]"),function(a){ a.addEventListener("click",function(ev){ ev.preventDefault(); fn(a.getAttribute(attr)); }); }); }
    wire("data-mcp-view",function(id){ MCPTREVEAL(id,false); });
    wire("data-mcp-copy",function(id){ MCPTREVEAL(id,true); });
  }).catch(function(e){ box.innerHTML='<p style="color:#b91c1c;font-size:12px">'+X(e.message||"Could not load API keys")+'</p>'; });
}
function MCPTREVEAL(id,copyOnly){
  /* One click, no password prompt (plan §6.2/§8) — the session is the authority and every reveal is
     recorded server-side. Copy never renders the secret. */
  api("/api/v1/api-keys/"+id+"/reveal",{method:"POST"}).then(function(r){
    var tok=r.token||"";
    if(copyOnly){ MCPCLIP(tok); return; }
    MCPTSHOW("You can view or copy this key again any time.",tok);
  }).catch(function(e){ alert((e&&e.message)||"Could not show the key."); });
}
function MCPTSHOW(note,tok){
  var box=$("mcp-key-out"); if(!box) return;
  box.innerHTML='<div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap;background:#eff6ff;border:1px solid #bfdbfe;border-radius:6px;padding:8px">'
    +'<input readonly value="'+X(tok)+'" style="flex:1;min-width:220px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px" onfocus="this.select()">'
    +'<button class="btn btn-sm" onclick="MCPCLIP(\''+X(tok)+'\')">Copy</button>'
    +(note?'<span style="font-size:11px;color:#334155">'+X(note)+'</span>':'')+'</div>';
}
function MCPCLIP(t){
  var ok=false;
  try{ if(navigator.clipboard&&navigator.clipboard.writeText){ navigator.clipboard.writeText(t); ok=true; } }catch(e){}
  if(!ok){ try{ var ta=document.createElement("textarea"); ta.value=t; document.body.appendChild(ta); ta.select(); ok=document.execCommand("copy"); document.body.removeChild(ta); }catch(e){} }
  /* Non-blocking confirmation — Copy is the normal path (plan §6.3) and must not open a modal. */
  try{ showMsg(ok?"Copied to the clipboard":'Could not copy automatically — press View and copy the box', ok?"ok":"me");
       setTimeout(function(){ var m=$("mm"); if(m) m.className="msg"; },3000); }
  catch(e){ if(!ok) alert("Could not copy automatically — press View and copy the box"); }
}
