function DT(id,name){if(confirm('Delete tag "'+name+'"? Leads carrying it lose the tag.')) api("/api/v1/tags/"+id,{method:"DELETE"}).then(function(){S("tags")}).catch(function(e){showMsg(e.message||"Delete failed","me")});}

;(function(){var s=document.createElement("style");s.textContent=".lc-tab{display:inline-block;padding:8px 16px;font-size:13px;color:#64748b;text-decoration:none;border-bottom:2px solid transparent;cursor:pointer;font-weight:600}.lc-tab:hover{color:#4f46e5}.lc-tab-a{color:#4f46e5;border-bottom-color:#4f46e5}.mc-tab{}.ts{outline:2px solid #4f46e5 !important;outline-offset:1px}.kc-lock{position:absolute;top:2px;right:2px;background:linear-gradient(135deg,#f59e0b,#d97706);color:#1c1105;font-size:7px;font-weight:800;padding:1px 4px;border-radius:6px;line-height:1.5;letter-spacing:.3px;box-shadow:0 1px 3px rgba(0,0,0,.35);z-index:3;pointer-events:none}.kc-tpl-lock{font-size:8px;padding:2px 6px;border-radius:8px}.kc-locked{opacity:.62}.kc-locked:hover{opacity:.85}";document.head.appendChild(s);})();/* === KINETIC CARDS — Full: Templates, Preview, Themes, Domains === */

/* === TAGS (System/Custom) === */
function LT(){
  api("/api/v1/tags").then(function(d){
    var tags=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    var sys=[], cust=[];
    tags.forEach(function(t){if(t.is_system) sys.push(t);else cust.push(t);});
    $("ct").innerHTML='<div class="cc"><h3>Tags <span id="lt-add-btn"></span></h3><div id="lt-content"></div></div>';
    $("lt-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFT()}},"+ Custom Tag"));
    var ct=$("lt-content");

    // System tags
    ct.appendChild(El("p",{"class":"section-label"},"SYSTEM TAGS ("+sys.length+")"));
    if(!sys.length) ct.appendChild(El("p",{style:"color:#94a3b8;font-size:12px;padding:4px 12px"},"No system tags."));
    else{
      var div=El("div",{"class":"tags-inline"});
      sys.forEach(function(t){
        var chk=El("input",{"aria-label":"Select this tag",type:"checkbox","class":"sys-tag-cb",value:t.id,style:"margin-right:4px;cursor:pointer"});
        /* 2026-11-01: a customer's My Tags screen offered an editor for these, and the server
           answers `403 Only admins can modify system tags` to every one of them (measured live).
           The chip now explains instead of opening a form that cannot save; the operator's own
           System Tags screen (LST, gated on U.is_admin) keeps the real editor. */
        var sysEditable=!!(U&&U.is_admin);
        var sp=El("span",{"class":"tag",title:sysEditable?"Shared with every workspace — a rename or recolour applies to all of them":(t.provisions_account?"Shared tag: applying it to a lead signs that lead up for "+String(t.source_app||"another Swift app")+"'s free plan":"Shared tag created by the administrator — it cannot be renamed from here"),style:"background:"+X(t.color||"#4f46e5")+"20;color:"+X(t.color||"#4f46e5")+";padding:4px 10px;border-radius:4px;font-size:12px;cursor:pointer",onclick:sysEditable?function(e){if(e.target.tagName!=="INPUT") MFT(t.id,true)}:function(){showMsg("This is a shared system tag — only a platform administrator can rename or recolour it.","mi")}}, X(t.name)+' <span style="font-size:10px;opacity:.7">system</span>');
        var row=El("span",{style:"display:inline-flex;align-items:center;margin:2px 4px"},[chk,sp]);
        div.appendChild(row);
      });
      ct.appendChild(div);
    }

    // Custom tags
    ct.appendChild(El("p",{"class":"section-label"},"CUSTOM TAGS ("+cust.length+")"));
    if(!cust.length) ct.appendChild(El("p",{style:"color:#94a3b8;font-size:12px;padding:4px 12px"},"No custom tags yet. Create one above."));
    else{
      var tbl=El("table");
      tbl.innerHTML='<tr><th>Tag</th><th>Color</th><th>Group</th><th></th></tr>';
      cust.forEach(function(t){
        var tr=El("tr");
        tr.innerHTML='<td><span class="tag" style="background:'+X(t.color||"#4f46e5")+'20;color:'+X(t.color||"#4f46e5")+';padding:2px 8px;border-radius:4px;font-size:11px">'+X(t.name)+'</span></td><td><span style="display:inline-block;width:14px;height:14px;background:'+X(t.color||"#4f46e5")+';border-radius:3px;vertical-align:middle;margin-right:4px"></span> '+X(t.color||"#4f46e5")+'</td><td>'+X(t.group_id||"None")+'</td><td></td>';
        var td=tr.querySelectorAll("td")[3];
        td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFT(t.id)}},"Edit"));
        td.appendChild(document.createTextNode(" "));
        td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){DT(t.id,t.name)}},"Del"));
        tbl.appendChild(tr);
      });
      ct.appendChild(tbl);
    }
  });
}
var TR_ACTIONS=[["add_tag","also add a tag"],["remove_tag","remove a tag"],["replace","replace every tag with one"]];
function LTR(){
  Promise.all([api("/api/v1/tag-rules"),api("/api/v1/tags"),api("/api/v1/tag-change-log")]).then(function(res){
    var rules=Array.isArray(res[0])?res[0]:((res[0]&&res[0].data)?res[0].data:[]);
    var tags=Array.isArray(res[1])?res[1]:((res[1]&&res[1].data)?res[1].data:[]);
    var log=Array.isArray(res[2])?res[2]:((res[2]&&res[2].data)?res[2].data:[]);
    var ct=$("ct"); ct.innerHTML="";

    var cc=El("div",{"class":"cc"});
    cc.appendChild(El("h3",{},"Tag Automation"));
    cc.appendChild(El("p",{style:"color:#64748b;font-size:12px;margin-bottom:12px"},
      "When a lead is given a trigger tag, FunnelSwift changes its tags for you — the rule runs on the server the moment the tag is applied, whether that happens from the board, a form or another app."));

    /* ---- new rule form ---------------------------------------------------------------- */
    var box=El("div",{style:"background:#f8fafc;border:1px solid #e2e8f0;border-radius:8px;padding:12px;margin-bottom:18px"});
    box.appendChild(El("p",{"class":"section-label"}, "NEW RULE"));
    var opts=function(sel){var h='<option value="">— choose a tag —</option>';tags.forEach(function(t){h+='<option value="'+X(t.id)+'">'+X(t.name)+'</option>';});return h;};
    box.appendChild(El("div",{style:"display:flex;flex-wrap:wrap;gap:10px;align-items:flex-end"},
      '<div style="flex:1 1 200px;min-width:180px"><label style="font-size:11px;color:#64748b;display:block">Rule name</label>'+
      '<input id="tr-name" placeholder="Qualified becomes Sold" style="width:100%;padding:6px 8px;border:1px solid #cbd5e1;border-radius:6px"></div>'+
      '<div style="flex:1 1 160px;min-width:150px"><label style="font-size:11px;color:#64748b;display:block">When a lead gets</label>'+
      '<select id="tr-trigger" aria-label="When a lead gets this tag" style="width:100%;padding:6px 8px;border:1px solid #cbd5e1;border-radius:6px">'+opts()+'</select></div>'+
      '<div style="flex:1 1 170px;min-width:160px"><label style="font-size:11px;color:#64748b;display:block">Then</label>'+
      '<select id="tr-action" aria-label="Then do this" style="width:100%;padding:6px 8px;border:1px solid #cbd5e1;border-radius:6px">'+
      TR_ACTIONS.map(function(a){return '<option value="'+a[0]+'">'+a[1]+'</option>';}).join("")+'</select></div>'+
      '<div style="flex:1 1 160px;min-width:150px"><label style="font-size:11px;color:#64748b;display:block">This tag</label>'+
      '<select id="tr-target" aria-label="This tag" style="width:100%;padding:6px 8px;border:1px solid #cbd5e1;border-radius:6px">'+opts()+'</select></div>'));
    var createBtn=El("button",{"class":"btn btn-primary btn-sm",style:"margin-top:10px",onclick:function(){createTagRule();}},"Create rule");
    box.appendChild(createBtn);
    box.appendChild(El("p",{style:"color:#94a3b8;font-size:11px;margin-top:8px"},
      "A rule applies to this workspace only. Turn it off instead of deleting it if you want to pause it."));
    cc.appendChild(box);

    /* ---- the rules this workspace owns ------------------------------------------------ */
    cc.appendChild(El("p",{"class":"section-label"},"YOUR RULES ("+rules.length+")"));
    if(!rules.length){
      cc.appendChild(El("p",{style:"color:#94a3b8;font-size:12px;padding:4px 2px"},
        "No rules of your own yet. The shared ones the platform ships (for example \u201CSold removes Qualified\u201D) are managed centrally and still run for you."));
    }else{
      var tbl=El("table");
      tbl.innerHTML="<tr><th>Rule</th><th>What it does</th><th>Active</th><th></th></tr>";
      rules.forEach(function(r){
        var tr=El("tr");
        var act=(r.action_type==="add_tag")?"adds":(r.action_type==="remove_tag"?"removes":(r.action_type==="replace"?"replaces every tag with":"runs"));
        tr.innerHTML="<td><b>"+X(r.name||"(untitled)")+"</b><br><span style='color:#94a3b8;font-size:11px'>when a lead gets "+X(r.trigger_tag_name||"a deleted tag")+"</span></td>"+
          "<td style='font-size:12px'>"+X(act)+(r.action_tag_name?(" <b>"+X(r.action_tag_name)+"</b>"):"")+
          (r.is_active?"":" <span style='color:#b91c1c;font-size:11px'>(paused)</span>")+"</td>";
        var cb=El("input",{type:"checkbox",checked:(r.is_active?"checked":null),style:"cursor:pointer",onchange:function(){toggleTagRule(r.id,!r.is_active);}});
        var td1=El("td",{},[cb]); tr.appendChild(td1);
        var del=El("button",{"class":"btn btn-sm",style:"color:#b91c1c",onclick:function(){deleteTagRule(r.id,r.name);}},"Delete");
        tr.appendChild(El("td",{},[del]));
        tbl.appendChild(tr);
      });
      cc.appendChild(tbl);
    }
    ct.appendChild(cc);

    /* ---- what the automation actually did -------------------------------------------- */
    var lc=El("div",{"class":"cc"});
    lc.appendChild(El("h3",{},"Recent tag changes"));
    lc.appendChild(El("p",{style:"color:#64748b;font-size:12px;margin-bottom:10px"},
      "Every tag added or removed on your leads, newest first, including the ones a rule made."));
    if(!log.length){
      lc.appendChild(El("p",{style:"color:#94a3b8;font-size:12px"},"Nothing recorded yet."));
    }else{
      var lt=El("table");
      lt.innerHTML="<tr><th>When</th><th>Lead</th><th>Added</th><th>Removed</th><th>By</th></tr>";
      log.slice(0,40).forEach(function(e){
        var f=function(v){
          if(!v)return "";
          var a=Array.isArray(v)?v:String(v).split(",");
          return a.filter(function(x){return x!==null&&x!=="";}).map(function(x){return "<span style='background:#eef2ff;color:#3730a3;padding:1px 6px;border-radius:4px;font-size:11px'>"+X(x)+"</span>";}).join(" ");
        };
        lt.innerHTML+="<tr><td style='font-size:11px;white-space:nowrap'>"+X(TSFMT(e.created_at,1)||"")+"</td>"+
          "<td style='font-size:12px'>"+X(e.lead_name||e.lead_email||"lead removed")+"</td>"+
          "<td>"+f(e.added_tags)+"</td><td>"+f(e.removed_tags)+"</td>"+
          "<td style='font-size:11px;color:#64748b'>"+X(e.triggered_by||"")+"</td></tr>";
      });
      lc.appendChild(lt);
    }
    ct.appendChild(lc);
  }).catch(function(e){
    $("ct").innerHTML="";
    $("ct").appendChild(El("div",{"class":"cc"},'<h3>Tag Automation</h3><p style="color:#b91c1c">This screen could not load: '+X(e&&e.message?e.message:"unknown error")+'</p>'));
  });
}
function createTagRule(){
  var name=($("tr-name").value||"").trim();
  var trig=$("tr-trigger").value, act=$("tr-action").value, tgt=$("tr-target").value;
  if(!name){showMsg("Give the rule a name","me");return;}
  if(!trig){showMsg("Choose the tag that triggers the rule","me");return;}
  if(!tgt){showMsg("Choose the tag the rule applies","me");return;}
  var body={name:name,trigger_tag_id:trig,action_type:act,action_tag_id:tgt};
  api("/api/v1/tag-rules",{method:"POST",body:JSON.stringify(body)}).then(function(){
    showMsg("Rule created","ms"); LTR();
  }).catch(function(e){showMsg("Could not create the rule: "+(e&&e.message?e.message:"unknown error"),"me");});
}
function toggleTagRule(id,active){
  api("/api/v1/tag-rules/"+id,{method:"PUT",body:JSON.stringify({is_active:!!active})}).then(function(){
    showMsg(active?"Rule switched on":"Rule paused","ms"); LTR();
  }).catch(function(e){showMsg("Could not change the rule: "+(e&&e.message?e.message:"unknown error"),"me");});
}
function deleteTagRule(id,name){
  if(!confirm("Delete the rule \u201C"+(name||"this rule")+"\u201D? Leads already tagged keep their tags."))return;
  api("/api/v1/tag-rules/"+id,{method:"DELETE"}).then(function(){
    showMsg("Rule deleted","ms"); LTR();
  }).catch(function(e){showMsg("Could not delete the rule: "+(e&&e.message?e.message:"unknown error"),"me");});
}

/* === TAG GROUPS (User) === */
function LG(){
  api("/api/v1/tag-groups").then(function(d){
    var groups=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    $("ct").innerHTML='<div class="cc"><h3>My Tag Groups <span id="lg-add-btn"></span></h3><p style="color:#64748b;font-size:12px;margin-bottom:12px">Organize your custom tags into collapsible groups.</p><div id="lg-content"></div></div>';
    $("lg-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFG(null,false)}},"+ New Group"));
    var ct=$("lg-content");
    if(!groups.length){ct.appendChild(El("p",{style:"color:#94a3b8;padding:10px"},"No tag groups yet. Create one to organize your tags."));return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Group</th><th>Collapsible</th><th>Sort</th><th></th></tr>';
    groups.forEach(function(g){
      var tr=El("tr");
      tr.innerHTML='<td><strong>'+X(g.name)+'</strong></td><td>'+(g.is_collapsible?"Yes":"No")+'</td><td>'+(g.sort_order||0)+'</td><td></td>';
      var td=tr.querySelectorAll("td")[3];
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFG(g.id,false,g)}},"Edit"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete group?")) api("/api/v1/tag-groups/"+g.id,{method:"DELETE"}).then(function(){S("tg")})}},"Del"));
      tbl.appendChild(tr);
    });
    ct.appendChild(tbl);
  });
}

/* === INTEGRATIONS (DOM-based) === */
/* ═══ INTEGRATION CENTER (fleet standard 2026-09-20) ═══
   Cards come from the LIVE available_providers catalogue — never a hardcoded provider array.
   CoreSwift is pinned first, carries the cross-sell CTA, and its card reflects the real
   /api/v1/integrations/coreswift/status state (inbound: FunnelSwift opt-ins -> CoreSwift). */

/* === SYSTEM TAGS (Admin) === */
function LST(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  Promise.all([api("/api/v1/tags"),api("/api/v1/tag-groups")]).then(function(r){
    var tags=Array.isArray(r[0])?r[0]:((r[0]&&r[0].data)?r[0].data:[]);
    var groups=Array.isArray(r[1])?r[1]:((r[1]&&r[1].data)?r[1].data:[]);
    var gName={};
    groups.forEach(function(g){gName[g.id]=g.name;});
    
    var sys=[], cust=[];
    tags.forEach(function(t){if(t.is_system) sys.push(t);else cust.push(t);});
    
    $("ct").innerHTML='<div class="cc"><h3>System Tags ('+sys.length+') <span id="lst-add-btn"></span><span id="lst-bulk-span"></span></h3><p style="color:#64748b;font-size:12px;margin-bottom:12px">System tags are shared across all tenants. Custom tags belong to individual users.<br><span style="color:#f59e0b">Note: name and color edits apply to every tenant at once.</span></p><div id="lst-search-wrap" style="margin-bottom:12px"></div><div id="lst-content"></div></div>';
    $("lst-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFT(null,true)}},"+ Add System Tag"));
    
    var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search tags by name..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".st-row").forEach(function(r){
        r.style.display=(r.getAttribute("data-name")||"").toLowerCase().indexOf(q)>=0?"":"none";
      });
    };
    $("lst-search-wrap").appendChild(search);$("lst-bulk-span").appendChild(El("button",{"class":"btn btn-sm btn-r",style:"margin-left:8px",onclick:LSTBD},"Bulk Delete"));
    
    var ct=$("lst-content");
    
    if(!sys.length){ct.appendChild(El("p",{style:"color:#94a3b8;padding:10px"},"No system tags."));}
    else{
      var tbl=El("table");
      tbl.innerHTML='<tr><th>Tag</th><th>Color</th><th>Group</th><th>Created</th><th></th></tr>';
      sys.forEach(function(t){
        var gn=gName[t.group_id]||(t.group_id?t.group_id.slice(0,8)+"...":"-");
        var tr=El("tr",{"class":"st-row"});
        tr.setAttribute("data-name",t.name||"");
        tr.innerHTML='<td><span class="tag" style="background:'+X(t.color||"#4f46e5")+'20;color:'+X(t.color||"#4f46e5")+';padding:3px 10px;border-radius:4px;font-size:12px;font-weight:600">'+X(t.name)+'</span></td><td><span style="display:inline-block;width:12px;height:12px;background:'+X(t.color||"#4f46e5")+';border-radius:3px;vertical-align:middle;margin-right:4px"></span> '+X(t.color||"#4f46e5")+'</td><td>'+X(gn)+'</td><td>'+(t.created_at?TSFMT(t.created_at,0):"-")+'</td><td></td>';
        var td=tr.querySelectorAll("td")[4];
        td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFT(t.id,true)}},"Edit"));
        td.appendChild(document.createTextNode(" "));
        td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete system tag \""+X(t.name)+"\"? This removes it for ALL tenants.")) api("/api/v1/tags/"+t.id,{method:"DELETE"}).then(function(){S("stags")});}},"Del"));
        tbl.appendChild(tr);
      });
      ct.appendChild(tbl);
    }
  });
}

/* === SYSTEM TAG GROUPS (Admin) === */
function LSG(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  Promise.all([api("/api/v1/tag-groups"),api("/api/v1/tags")]).then(function(r){
    var groups=Array.isArray(r[0])?r[0]:(r[0]&&r[0].data?r[0].data:[]);
    var tags=Array.isArray(r[1])?r[1]:(r[1]&&r[1].data?r[1].data:[]);
    
    // Backend doesn't return is_system for tag groups, so admin sees ALL groups
    // (kanban t_2f2c184b: verified there is no such column — `tag_groups` is
    // id/tenant_id/name/is_collapsible/sort_order/created_at in migrations/000001_initial.sql and
    // src/models/tag_group.rs; only `tags` carries is_system. So this screen is "all groups, admin
    // view" and the SPA must not send an is_system flag it expects the API to persist.)
    // Count tags per group
    var tgCount={};
    tags.forEach(function(t){var g=t.group_id;if(g)tgCount[g]=(tgCount[g]||0)+1;});
    
    $("ct").innerHTML='<div class="cc"><h3>System Tag Groups ('+groups.length+') <span id="lsg-add-btn"></span></h3><p style="color:#64748b;font-size:12px;margin-bottom:12px">Tag groups organize tags into categories. Admin manages all groups here.</p><div id="lsg-search-wrap" style="margin-bottom:12px"></div><div id="lsg-content"></div></div>';
    $("lsg-add-btn").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFG(null,true)}},"+ Add Group"));
    
    // Search
    var search=El("input",{style:"width:100%;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px",placeholder:"Search groups by name..."});
    search.oninput=function(){
      var q=search.value.toLowerCase();
      document.querySelectorAll(".sg-row").forEach(function(r){
        r.style.display=(r.getAttribute("data-name")||"").toLowerCase().indexOf(q)>=0?"":"none";
      });
    };
    $("lsg-search-wrap").appendChild(search);
    
    var ct=$("lsg-content");
    
    if(!groups.length){ct.appendChild(El("p",{style:"color:#94a3b8;padding:10px"},"No tag groups. Create one to organize tags."));}
    else{
      var tbl=El("table");
      tbl.innerHTML='<tr><th>Group</th><th>Tags</th><th>Sort</th><th>Created</th><th></th></tr>';
      groups.forEach(function(g){
        var cnt=tgCount[g.id]||0;
        var tr=El("tr",{"class":"sg-row"});
        tr.setAttribute("data-name",g.name||"");
        tr.innerHTML='<td><strong>'+X(g.name)+'</strong></td><td>'+cnt+' tags</td><td>'+(g.sort_order||0)+'</td><td>'+(g.created_at?TSFMT(g.created_at,0):"-")+'</td><td></td>';
        var td=tr.querySelectorAll("td")[4];
        // kanban t_2f2c184b: pass the screen's own context (isSystem=true) and the row object. The
        // screen's label, warning and post-save tab are the "System" ones, and without the object the
        // Edit button had to fetch a path the router does not serve (405, no modal).
        td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MFG(g.id,true,g)}},"Edit"));
        td.appendChild(document.createTextNode(" "));
        td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){if(confirm("Delete group \""+X(g.name)+"\"? Tags will be ungrouped.")) api("/api/v1/tag-groups/"+g.id,{method:"DELETE"}).then(function(){S("sgroups")});}},"Del"));
        tbl.appendChild(tr);
      });
      ct.appendChild(tbl);
    }
  });
}

/* === Updated tag edit — handle system flag === */
/* kanban t_f94a8a00: the group the tag being edited actually STORES. "" in the editor's select now
   means "clear the group", so the save must know whether there was anything to clear (otherwise a
   tag that is already ungrouped would start sending a clear it does not need). */
var RFT_GROUP=null;
function MFT(id,isSystem){
  api("/api/v1/tag-groups").then(function(gd){
    var groups=Array.isArray(gd)?gd:((gd&&gd.data)?gd.data:[]);
    if(id) api("/api/v1/tags/"+id).then(function(t){RFT(id,t,groups,isSystem)});
    else RFT(null,{color:"#4f46e5",is_system:!!isSystem},groups,isSystem);
  });
}
function RFT(id, t, groups, isSystem){
  RFT_GROUP = t.group_id || null;   // kanban t_f94a8a00: what the row stores (see the var above)
  O(id?"Edit "+((t.is_system||isSystem)?"System Tag":"Tag"):"Create "+((t.is_system||isSystem)?"System Tag":"Tag"), function(){
    var mb=$("mb"); mb.innerHTML=""; $("mf").innerHTML="";
    mb.appendChild(ff("Name", El("input",{id:"fn",value:t.name||""})));
    var fg=El("select",{id:"fg"});
    fg.appendChild(El("option",{value:""},"— No group —"));
    var found=false;
    groups.forEach(function(g){
      if(t.group_id===g.id) found=true;
      fg.appendChild(El("option",{value:g.id,selected:t.group_id===g.id?"selected":null},X(g.name)));
    });
    /* kanban t_f94a8a00: a group this console cannot NAME (e.g. the shared taxonomy's, owned by the
       System tenant) must still be SHOWN -- otherwise the select falls back to "— No group —" and
       misreports what the row stores. Same id fallback the list cell already prints. */
    if(t.group_id&&!found){
      fg.appendChild(El("option",{value:t.group_id,selected:"selected"},String(t.group_id).slice(0,8)+"… - not in this console's group list"));
    }
    mb.appendChild(ff("Tag Group", fg));
    mb.appendChild(ff("Color", El("input",{id:"fc",type:"color",value:t.color||"#4f46e5"})));
    if(t.is_system||isSystem){
      var info=El("div",{style:"background:#fef3c7;padding:8px 12px;border-radius:6px;font-size:12px;color:#92400e;margin-top:8px"});
      info.textContent="⚠️ System tags are shared across all tenants. Editing may be restricted.";
      mb.appendChild(info);
    }
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){TAGSAVE(id,isSystem?"stags":"tags",isSystem)}},(id?"Save":"Create")));
  });
}
/* kanban 2026-11-01: this was `function ST(...)`, and the dashboard section declares
   `var ST=null` (line ~1214) for the /dashboard/stats answer it paints from. Both are top-level
   in the same classic script, so the `var ST=null` ASSIGNMENT ran after the hoisted function and
   overwrote it -- `ST is not a function` on every click. Measured live in Chromium on a fresh
   probe tenant: the tag modal's Create/Save threw `TypeError: ST is not a function` and answered
   with no message at all, so a customer could NOT create a tag, rename one, or recolour one, and
   the operator's System Tags screen could not either. Renamed to TAGSAVE; `ST` stays the stats
   state every other reader expects. */
function TAGSAVE(id,returnTab,isSystem){
  /* kanban t_f94a8a00: "" = "— No group —" = an explicit CLEAR on an update -- a null group_id alone
     means "keep the stored group" server-side, so the clear travels as clear_group:true. Both keys are
     omitted when the row has nothing to clear, so a no-touch save stays exactly the body it was. */
  var gv=$("fg").value;
  var d={name:$("fn").value, color:$("fc").value};
  if(gv) d.group_id=gv;
  else if(id&&RFT_GROUP) d.clear_group=true;
  if(isSystem) d.is_system=true;
  if(!d.name||!d.name.trim()){showMsg("Name is required","me");return;}
  var mu=id?"PUT":"POST", u=id?"/api/v1/tags/"+id:"/api/v1/tags";
  showMsg("Saving...","mi");
  api(u,{method:mu,body:JSON.stringify(d)}).then(function(){C();S(returnTab||"tags")}).catch(function(e){showMsg(e.message||"Save failed","me")});
}

/* === LEAD STAGES (Admin) === */
function LSTBD(){
  var cbs=document.querySelectorAll(".sys-tag-cb:checked");
  if(!cbs.length){showMsg("Select tags to delete","me");return;}
  if(!confirm("Delete "+cbs.length+" system tag(s)? This affects all tenants.")) return;
  var remaining=cbs.length;
  var errors=[];
  cbs.forEach(function(cb){
    api("/api/v1/tags/"+cb.value,{method:"DELETE"}).then(function(){
      remaining--;
      if(remaining===0){
        showMsg(errors.length?errors.length+" failed":"Deleted successfully","ms");
        S("stags");
      }
    }).catch(function(e){remaining--;errors.push(cb.value);});
  });
}


function LLS(){
  api("/api/v1/settings").then(function(d){
    var stages=["New","Contacted","Qualified","Proposal","Negotiation","Closed Won","Closed Lost"];
    d.forEach(function(s){if(s.key==="lead_stages"&&Array.isArray(s.value)) stages=s.value;});
    
    $("ct").innerHTML='<div class="cc"><h3>Lead Pipeline Stages</h3><p style="color:#64748b;font-size:12px;margin-bottom:8px">Click a stage to rename it, use the arrows to reorder, then Save Order. Add or remove stages below.</p><div id="lls-list"></div><div id="lls-dirty" style="font-size:12px;color:#64748b;margin:6px 0"></div><div id="lls-add" style="margin-top:12px;display:flex;gap:8px"></div></div>';
    
    var list=$("lls-list");
    LLSR(stages);
    
    var addInp=El("input",{placeholder:"New stage name",style:"flex:1;padding:8px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px"});
    $("lls-add").appendChild(addInp);
    $("lls-add").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){
      var n=addInp.value.trim(); if(!n) return;
      var curs=LLSR(null);
      curs.push(n);
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"lead_stages",value:curs})}).then(function(){S("lead-stages")}).catch(function(e){showMsg(e.message,"me")});
    }},"Add Stage"));
    $("lls-add").appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:saveStageOrder},"Save Order"));
  });
}
function LLSR(stages){
  if(stages){window._lls_stages=stages.slice();window._lls_dirty=false;}
  var stages=window._lls_stages||[];
  var list=$("lls-list");
  if(!list) return stages;
  list.innerHTML="";
  stages.forEach(function(s,i){
    var row=El("div",{style:"display:flex;align-items:center;gap:8px;padding:8px 10px;margin-bottom:4px;background:#f8fafc;border:1px solid #e2e8f0;border-radius:6px"});
    row.appendChild(El("span",{style:"width:22px;text-align:center;font-weight:700;color:#4f46e5;font-size:12px"},String(i+1)));
    var inp=El("input",{"aria-label":"Stage name",value:s,style:"flex:1;padding:4px 8px;border:1px solid transparent;border-radius:4px;font-size:13px;background:transparent"});
    inp.onchange=function(){
      window._lls_stages[i]=inp.value;
      var s2=LLSR(null);
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"lead_stages",value:s2})}).then(function(){showMsg("Saved","mk");setTimeout(function(){$("mm").className="msg"},1500)});
    };
    row.appendChild(inp);
    var up=El("button",{"class":"btn btn-sm",title:"Move this stage up"},String.fromCharCode(8593));
    var dn=El("button",{"class":"btn btn-sm",title:"Move this stage down"},String.fromCharCode(8595));
    up.onclick=function(){syncStageNames();moveStage(i,-1);};
    dn.onclick=function(){syncStageNames();moveStage(i,1);};
    if(i===0){up.disabled=true;up.style.opacity=".35";}
    if(i===stages.length-1){dn.disabled=true;dn.style.opacity=".35";}
    row.appendChild(up); row.appendChild(dn);
    var del=El("button",{"class":"btn btn-sm btn-r"},String.fromCharCode(215));
    del.onclick=function(){
      syncStageNames();
      window._lls_stages.splice(i,1);
      var ns=LLSR(null);
      api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"lead_stages",value:ns})}).then(function(){S("lead-stages")}).catch(function(e){showMsg(e.message,"me")});
    };
    row.appendChild(del);
    list.appendChild(row);
  });
  markStageDirty();
  return stages.slice();
}
/* Reordering did not work before this. The row showed a "\u2261" handle styled cursor:grab with no
   drag implementation behind it, and the Save Order button only printed "Click Save to save
   reordering (drag handles coming)" - naming a Save button this screen does not have - while sending
   no request. The arrows move a stage and Save Order persists the order the list is showing. */
function syncStageNames(){
  var list=$("lls-list"); if(!list) return;
  var ins=[].slice.call(list.querySelectorAll("input"));
  ins.forEach(function(inp,idx){ if(window._lls_stages[idx]!==undefined) window._lls_stages[idx]=inp.value; });
}
function moveStage(i,dir){
  var a=window._lls_stages||[];
  var j=i+dir;
  if(j<0||j>=a.length) return;
  var t=a[i]; a[i]=a[j]; a[j]=t;
  window._lls_dirty=true;
  LLSR(null);
}
function markStageDirty(){
  var el=$("lls-dirty"); if(!el) return;
  if(window._lls_dirty){ el.textContent="Stage order changed \u2014 click Save Order to apply it."; el.style.color="#b45309"; }
  else { el.textContent=""; el.style.color="#64748b"; }
}
function saveStageOrder(){
  syncStageNames();
  var cur=(window._lls_stages||[]).slice();
  api("/api/v1/settings",{method:"PUT",body:JSON.stringify({key:"lead_stages",value:cur})}).then(function(){
    window._lls_dirty=false;
    S("lead-stages");
    showMsg("Stage order saved","mi");
  }).catch(function(e){showMsg(e.message||"Save failed","me")});
}


/* === SETTINGS (tenant: the caller's own tenant_settings) === */
/* === PROFILE (kanban t_ff948669) ==============================================================
   David: "there is no user profile, so he cannot change his password". The backend already
   existed (/api/v1/auth/me, /auth/profile, /auth/password) plus the new /auth/avatar pair; this is
   the screen that calls it. /auth/me is re-read every time the tab opens, so what the form shows
   is what the server holds — never a stale copy held in the page.

   The picture is posted as multipart and therefore NOT through api(): that helper forces
   `Content-Type: application/json`, which would destroy the multipart boundary the browser
   generates for a FormData body. */
function MFG(id,isSystem,g){
  if(id){
    if(g) return RFG(id,g,isSystem);
    api("/api/v1/tag-groups").then(function(d){
      var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
      var found=a.filter(function(x){return String(x.id)===String(id)})[0];
      if(!found){showMsg("Tag group not found","me");return;}
      RFG(id,found,isSystem);
    }).catch(function(e){showMsg(e.message||"Failed","me")});
    return;
  }
  RFG(null,{is_collapsible:true,sort_order:0},isSystem);
}
function RFG(id,g,isSystem){
  O(id?"Edit "+((g.is_system||isSystem)?"System Group":"Tag Group"):"Create "+((g.is_system||isSystem)?"System Group":"Tag Group"), function(){
    var mb=$("mb"); mb.innerHTML=""; $("mf").innerHTML="";
    mb.appendChild(ff("Name", El("input",{id:"fn",value:g.name||""})));
    mb.appendChild(ff("Collapsible", El("input",{id:"fc",type:"checkbox",checked:g.is_collapsible?"checked":null})));
    mb.appendChild(ff("Sort Order", El("input",{id:"fo",type:"number",value:g.sort_order||0})));
    if(g.is_system||isSystem){
      var info=El("div",{style:"background:#fef3c7;padding:8px 12px;border-radius:6px;font-size:12px;color:#92400e;margin-top:8px"});
      info.textContent="⚠️ System tag groups organize system tags across all tenants.";
      mb.appendChild(info);
    }
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){SG(id,isSystem?"sgroups":"tg",isSystem)}},(id?"Save":"Create")));
  });
}
function SG(id,returnTab,isSystem){
  var d={name:$("fn").value, is_collapsible:$("fc").checked, sort_order:parseInt($("fo").value)||0};
  if(isSystem) d.is_system=true;
  var m=id?"PUT":"POST", u=id?"/api/v1/tag-groups/"+id:"/api/v1/tag-groups";
  showMsg("Saving...","mi");
  api(u,{method:m,body:JSON.stringify(d)}).then(function(){C();S(returnTab||"tg")}).catch(function(e){showMsg(e.message||"Save failed","me")});
}


