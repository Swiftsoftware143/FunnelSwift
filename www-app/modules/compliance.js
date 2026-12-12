

/* === GDPR / COMPLIANCE (kanban t_7addc695) ==================================================
   The built-in GDPR screen. Three things a business must be able to DO, on one screen, each a
   testable action:

   1. Retention — the documented number ("leads with no activity are deleted after N months") and
      the last run the retention worker recorded, so the promise is a receipt, not a sentence.
   2. Consent ledger — every marketing consent captured, with the EXACT wording shown and its
      sha256, so a business can produce the record that is the defence.
   3. Per-person rights — export one person's data as a file, and erase one person with a receipt
      of what was deleted and what was retained. */
var COMP_NOTE="";
function COMPSAY(t,ok){
  var m=document.getElementById("comp-msg"); if(!m) return;
  m.style.display=t?"block":"none";
  m.style.color=ok?"#166534":"#b91c1c";
  m.textContent=t||"";
}
function LCOMP(){
  return Promise.all([
    api("/api/v1/gdpr/retention").then(function(d){return {ok:true,d:d};},function(e){return {ok:false,e:e};}),
    api("/api/v1/gdpr/consent").then(function(d){return {ok:true,d:d};},function(e){return {ok:false,e:e};})
  ]).then(function(res){
    var ret=res[0], cons=res[1];
    var h='<div class="cc"><h3>Compliance</h3>';
    h+='<p style="color:#64748b;font-size:13px;max-width:80ch;margin:6px 0 14px">GDPR tools for this workspace: the retention promise, the consent ledger you can produce on demand, and one-person export and erasure. Everything here answers with real data &mdash; no screen is decoration.</p>';

    /* 1. RETENTION */
    var months=(ret.ok&&ret.d&&ret.d.lead_retention_months)||24;
    var last=ret.ok&&ret.d&&ret.d.last_run;
    h+='<div class="card" style="margin-bottom:14px"><h3>Lead retention</h3>';
    h+='<p style="font-size:14px;margin:4px 0">Leads with no activity are deleted after <strong>'+X(String(months))+' months</strong>.</p>';
    if(last){
      h+='<p style="color:#64748b;font-size:12px;margin:4px 0">Last run '+X(TSFMT(last.finished_at||null,0))+': '+X(String(last.leads_deleted))+' lead(s) removed across '+X(String(last.tenants_affected))+' workspace(s).</p>';
    }else{
      h+='<p style="color:#64748b;font-size:12px;margin:4px 0">The scheduled retention worker has not recorded a run yet.</p>';
    }
    h+='<p style="color:#94a3b8;font-size:11px;margin:4px 0">Invoices are never part of this: they are kept for tax, and are not a person&rsquo;s marketing profile.</p></div>';

    /* 2. CONSENT LEDGER */
    var a=(cons.ok&&cons.d&&cons.d.consent_records)||[];
    h+='<div class="card" style="margin-bottom:14px"><h3>Consent ledger ('+a.length+')</h3>';
    h+='<p style="color:#64748b;font-size:12px;margin:4px 0">Every marketing consent this workspace captured, with the exact wording shown and when. This is the record you produce if a person asks &ldquo;prove I agreed&rdquo;.</p>';
    if(!cons.ok){
      h+='<p style="color:#b91c1c;font-size:13px;margin:0">The ledger could not be read just now. Reload this screen to try again.</p>';
    }else if(!a.length){
      h+='<p style="color:#64748b;padding:12px 0 2px;font-size:13px">No marketing consent has been captured yet. When a visitor checks the marketing box on a card or mini page, it lands here.</p>';
    }else{
      h+='<div style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:12px"><thead><tr style="text-align:left;color:#64748b;font-size:11px;text-transform:uppercase;letter-spacing:.04em">'
        +'<th style="padding:8px 6px">Person</th><th style="padding:8px 6px">Decision</th><th style="padding:8px 6px">Exact wording shown</th><th style="padding:8px 6px">Context</th><th style="padding:8px 6px">When</th></tr></thead><tbody>';
      a.forEach(function(r){
        var dec=r.decision==="withdrawn"?'<span style="color:#b45309">withdrawn</span>':(r.decision==="accepted"?'<span style="color:#166534">accepted</span>':X(r.decision));
        h+='<tr style="border-top:1px solid #e2e8f0">';
        h+='<td style="padding:8px 6px;word-break:break-all"><strong>'+X(r.subject)+'</strong></td>';
        h+='<td style="padding:8px 6px">'+dec+'</td>';
        h+='<td style="padding:8px 6px;color:#475569;max-width:360px">&ldquo;'+X(r.wording)+'&rdquo;<br><span style="color:#94a3b8;font-size:10px">'+X(String(r.wording_sha256||"").slice(0,12))+'&hellip;</span></td>';
        h+='<td style="padding:8px 6px;color:#64748b">'+X(r.context||"")+'</td>';
        h+='<td style="padding:8px 6px;color:#94a3b8;white-space:nowrap">'+X(TSFMT(r.created_at,0))+'</td>';
        h+='</tr>';
      });
      h+='</tbody></table></div>';
    }
    h+='</div>';

    /* 3. PER-PERSON RIGHTS */
    h+='<div class="card" style="margin-bottom:14px"><h3>One person&rsquo;s data</h3>';
    h+='<div class="fld"><label>Email address</label><input id="comp-addr" maxlength="254" placeholder="person@company.com"></div>';
    h+='<div style="display:flex;gap:8px;flex-wrap:wrap"><button class="btn" onclick="COMPEXPORT()">Export their data (file)</button>'
      +'<button class="btn" style="background:#fff;color:#b91c1c;border:1px solid #fecaca" onclick="COMPERASE()">Erase this person</button></div>';
    h+='<span id="comp-msg" style="display:inline-block;margin-top:10px;font-size:12px"></span></div>';
    h+='</div>';
    document.getElementById("ct").innerHTML=h;
    if(COMP_NOTE){COMPSAY(COMP_NOTE,true);COMP_NOTE="";}
  });
}
function COMPADDR(){
  return (document.getElementById("comp-addr").value||"").trim();
}
function COMPEXPORT(){
  var a=COMPADDR();
  if(a.indexOf("@")<1){COMPSAY("Type a full email address, for example person@company.com.",false);return;}
  COMPSAY("Building the export...",true);
  var hdr=T?{Authorization:"Bearer "+T}:{};
  fetch("/api/v1/gdpr/person/export",{method:"POST",headers:Object.assign({"Content-Type":"application/json"},hdr),body:JSON.stringify({email:a})})
    .then(function(r){
      if(!r.ok)return r.text().then(function(t){throw Error(t||("Could not export ("+r.status+")."));});
      return r.blob();
    })
    .then(function(b){
      var u=URL.createObjectURL(b),el=document.createElement("a");
      el.href=u;el.download="gdpr-export-"+a.replace(/[^a-z0-9]/gi,"")+".json";
      document.body.appendChild(el);el.click();el.remove();
      setTimeout(function(){URL.revokeObjectURL(u);},4000);
      COMPSAY("Exported "+a+"&rsquo;s data as a file.",true);
    })
    .catch(function(e){COMPSAY(e&&e.message?e.message:"The export could not be built.",false);});
}
function COMPERASE(){
  var a=COMPADDR();
  if(a.indexOf("@")<1){COMPSAY("Type a full email address, for example person@company.com.",false);return;}
  if(!window.confirm("Erase every lead, event, email and consent record for "+a+"? Invoices and support threads are kept. This cannot be undone."))return;
  COMPSAY("Erasing...",true);
  var hdr=T?{Authorization:"Bearer "+T}:{};
  fetch("/api/v1/gdpr/person/erase",{method:"POST",headers:Object.assign({"Content-Type":"application/json"},hdr),body:JSON.stringify({email:a})})
    .then(function(r){return r.text().then(function(t){return {ok:r.ok,t:t};});})
    .then(function(res){
      var j={};try{j=JSON.parse(res.t);}catch(e){}
      if(res.ok){
        COMP_NOTE="Erased "+a+". "+((j.rows_deleted||0)+" rows removed")+"; invoices and support threads retained.";
        COMPSAY(COMP_NOTE,true);
        // refresh the ledger so the person's consent rows are gone from view too
        if(typeof LCOMP==="function") LCOMP();
      }else{
        COMPSAY((j&&j.error)?j.error:("Could not erase ("+res.t||"failed")+").",false);
      }
    })
    .catch(function(e){COMPSAY(e&&e.message?e.message:"Could not erase.",false);});
}
