var CAM_STATUS=["draft","active","paused","completed"];
function LCAM(){
  var c=$("ct");
  c.innerHTML='<div class="cc">'
    +'<div style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap">'
    +'<div><h3 style="margin:0">Campaigns</h3>'
    +'<p style="color:#64748b;font-size:13px;margin:6px 0 0">The campaigns this workspace runs. Give each one a name and a status so you can tell what is running from what is still a draft.</p></div>'
    +'<button class="btn" id="cam-new">+ New campaign</button></div>'
    +'<div id="cam-form" style="display:none;margin-top:16px"></div>'
    +'<div id="cam-msg" style="display:none;margin-top:12px;font-size:13px"></div>'
    +'<div id="cam-list" style="margin-top:16px"><div class="loading">Loading...</div></div>'
    +'</div>';
  var msg=function(t,ok){var m=$("cam-msg");if(!m)return;m.style.display=t?"block":"none";
    m.style.color=ok?"#166534":"#b91c1c";m.textContent=t||"";};
  var badge=function(s){
    var v=s||"draft";
    var bg=v==="active"?"#dcfce7":(v==="paused"?"#fef3c7":(v==="completed"?"#e0e7ff":"#f1f5f9"));
    var fg=v==="active"?"#166534":(v==="paused"?"#92400e":(v==="completed"?"#3730a3":"#475569"));
    return '<span data-cam-status="'+X(v)+'" style="background:'+bg+';color:'+fg+';padding:2px 9px;border-radius:10px;font-size:11px;font-weight:600">'+X(v)+'</span>';
  };
  function form(row){
    var f=$("cam-form"); if(!f) return;
    var r=row||{};
    var opts=CAM_STATUS.map(function(s){return '<option value="'+s+'"'+(String(r.status||"draft")===s?" selected":"")+'>'+s+'</option>';}).join("");
    f.innerHTML='<div class="card" data-cam-form="1"><h3 style="margin:0 0 10px">'+(row?"Edit campaign":"New campaign")+'</h3>'
      +'<label style="font-size:12px;color:#64748b">Name</label>'
      +'<input class="input" id="cam-name" style="width:100%;margin:4px 0 10px" maxlength="255" value="'+X(r.name||"")+'" placeholder="Spring promo">'
      +'<label style="font-size:12px;color:#64748b">Type</label>'
      +'<input class="input" id="cam-type" style="width:100%;margin:4px 0 10px" maxlength="64" value="'+X(r.campaign_type||"email")+'" placeholder="email">'
      +'<label style="font-size:12px;color:#64748b">Status</label>'
      +'<select class="input" id="cam-status" style="width:100%;margin:4px 0 10px">'+opts+'</select>'
      +'<label style="font-size:12px;color:#64748b">Description</label>'
      +'<textarea class="input" id="cam-desc" style="width:100%;margin:4px 0 12px;min-height:70px" placeholder="What this campaign is for">'+X(r.description||"")+'</textarea>'
      +'<div style="display:flex;gap:8px"><button class="btn" id="cam-save">'+(row?"Save changes":"Create campaign")+'</button>'
      +'<button class="btn btn-o" id="cam-cancel">Cancel</button></div></div>';
    f.style.display="block";
    $("cam-cancel").onclick=function(){f.style.display="none";f.innerHTML="";};
    $("cam-save").onclick=function(){
      var name=($("cam-name").value||"").trim();
      if(!name){msg("Give the campaign a name.",false);return;}
      var body={name:name,type:($("cam-type").value||"").trim()||"email",
                status:$("cam-status").value,
                description:($("cam-desc").value||"").trim()};
      var p=row?("/api/v1/campaigns/"+encodeURIComponent(row.id)):"/api/v1/campaigns";
      $("cam-save").disabled=true;
      api(p,{method:row?"PUT":"POST",body:JSON.stringify(body)}).then(function(d){
        if(d&&d.error){msg(d.message||d.error,false);$("cam-save").disabled=false;return;}
        f.style.display="none"; f.innerHTML="";
        msg(row?"Campaign updated.":"Campaign created.",true);
        load();
      }).catch(function(e){msg("The campaign could not be saved"+(e&&e.message?" — "+e.message:"")+".",false);$("cam-save").disabled=false;});
    };
  }
  function load(){
    api("/api/v1/campaigns").then(function(d){
      var box=$("cam-list"); if(!box||!box.parentNode) return;
      var rows=Array.isArray(d)?d:(d&&Array.isArray(d.campaigns)?d.campaigns:[]);
      if(!rows.length){
        box.innerHTML='<div class="card"><p style="color:#64748b;font-size:13px;margin:0">No campaigns yet. Press <strong>New campaign</strong> to start one.</p></div>';
        return;
      }
      var h='<div class="card" style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:13px">'
        +'<thead><tr><th style="text-align:left;padding:8px 6px">Name</th><th style="text-align:left;padding:8px 6px">Type</th>'
        +'<th style="text-align:left;padding:8px 6px">Status</th><th style="text-align:left;padding:8px 6px">Created</th>'
        +'<th style="text-align:left;padding:8px 6px"></th></tr></thead><tbody>';
      rows.forEach(function(r,i){
        h+='<tr data-campaign="'+X(r.id)+'">'
          +'<td style="padding:8px 6px;border-top:1px solid #e2e8f0"><div style="font-weight:600">'+X(r.name)+'</div>'
          +(r.description?'<div style="color:#64748b;font-size:12px">'+X(r.description)+'</div>':'')+'</td>'
          +'<td style="padding:8px 6px;border-top:1px solid #e2e8f0">'+X(r.campaign_type||"—")+'</td>'
          +'<td style="padding:8px 6px;border-top:1px solid #e2e8f0">'+badge(r.status)+'</td>'
          +'<td style="padding:8px 6px;border-top:1px solid #e2e8f0">'+TSFMT(r.created_at,0)+'</td>'
          +'<td style="padding:8px 6px;border-top:1px solid #e2e8f0"><button class="btn btn-o" data-cam-edit="'+i+'">Edit</button> <button class="btn btn-o" data-cam-del="'+i+'" style="color:#b91c1c">Delete</button></td>'
          +'</tr>';
      });
      h+='</tbody></table></div>';
      box.innerHTML=h;
      Array.prototype.forEach.call(box.querySelectorAll("[data-cam-del]"),function(b){
        b.onclick=function(){
          var r=rows[parseInt(b.getAttribute("data-cam-del"),10)];
          if(!r) return;
          if(!window.confirm('Delete the campaign "'+r.name+'"? This cannot be undone.')) return;
          b.disabled=true;
          api("/api/v1/campaigns/"+encodeURIComponent(r.id),{method:"DELETE"}).then(function(d){
            if(d&&d.error){msg(d.message||d.error,false);b.disabled=false;return;}
            msg("Campaign deleted.",true); load();
          }).catch(function(e){msg("The campaign could not be deleted"+(e&&e.message?" — "+e.message:"")+".",false);b.disabled=false;});
        };
      });
      Array.prototype.forEach.call(box.querySelectorAll("[data-cam-edit]"),function(b){
        b.onclick=function(){form(rows[parseInt(b.getAttribute("data-cam-edit"),10)]);};
      });
    }).catch(function(e){
      var box=$("cam-list"); if(box) box.innerHTML='<div class="card"><p style="color:#b91c1c;font-size:13px;margin:0">The campaigns could not be loaded'+(e&&e.message?" — "+e.message:"")+'.</p></div>';
    });
  }
  $("cam-new").onclick=function(){form(null);};
  load();
}
