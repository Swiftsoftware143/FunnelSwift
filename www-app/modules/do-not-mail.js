
/* === DO NOT MAIL (cron 2026-11-23) ============================================================
   The compliance doors shipped 2026-11-21 with NO screen anywhere:
     GET|POST /api/v1/settings/suppressions   (list, add by hand)
     GET      /api/v1/settings/suppressions.csv
     DELETE   /api/v1/settings/suppressions/:id
     GET      /api/v1/settings/do-not-mail/webhook  (the provider's delivery-events URL)
   So a tenant could not see who had asked to stop being mailed, could not add an address that
   asked by phone or that the operator watched hard-bounce, and could not read the one URL the
   mail provider has to post delivery events to. A backend route with no UI is a defect. */
var DNM_NOTE="";
function DNMSAY(t,ok){
  var m=document.getElementById("dnm-msg"); if(!m) return;
  m.style.display=t?"block":"none";
  m.style.color=ok?"#166534":"#b91c1c";
  m.textContent=t||"";
}
function DNMCLASS(c){
  return c==="all"?"Everything":"Notices only";
}
function LDNM(){
  return Promise.all([
    api("/api/v1/settings/suppressions").then(function(d){return {ok:true,d:d};},function(e){return {ok:false,e:e};}),
    api("/api/v1/settings/do-not-mail/webhook").then(function(d){return {ok:true,d:d};},function(e){return {ok:false,e:e};}),
    api("/api/v1/settings/consent-checks").then(function(d){return {ok:true,d:d};},function(e){return {ok:false,e:e};})
  ]).then(function(res){
    var list=res[0], hook=res[1], checks=res[2];
    var a=(list.ok&&list.d&&list.d.suppressions)||[];
    var h='<div class="cc"><h3>Do Not Mail</h3>';
    h+='<p style="color:#64748b;font-size:13px;max-width:80ch;margin:6px 0 14px">Addresses on this list are never mailed by this workspace &mdash; a person who unsubscribed, a mailbox that hard-bounced, or someone who asked you by phone. Anything the mail provider reports back (hard bounces, complaints, provider-level unsubscribes) is added here automatically once the delivery-events address below is registered with the provider.</p>';
    h+='<div class="card" style="margin-bottom:14px"><h3>Stop mailing an address</h3>';
    h+='<div class="fld"><label>Email address</label><input id="dnm-addr" maxlength="254" placeholder="person@company.com"></div>';
    h+='<div class="fld"><label>What to stop</label><select id="dnm-class"><option value="notification">Notices about their workspace (plan changes, reminders)</option><option value="all">Everything, including marketing</option></select></div>';
    h+='<div class="fld"><label>Why (optional)</label><input id="dnm-reason" maxlength="200" placeholder="Asked by phone on 12 Nov"></div>';
    h+='<button class="btn" onclick="DNMADD()">Add to the list</button>';
    h+='<span id="dnm-msg" style="display:none;margin-left:8px;font-size:12px"></span></div>';
    if(!list.ok){
      h+='<div class="card" style="border-left:3px solid #b91c1c"><p style="color:#b91c1c;font-size:13px;margin:0">The list could not be read just now, so this screen cannot say who is on it. Try again in a moment &mdash; nothing has been changed.</p></div>';
    }else{
      h+='<div class="card"><h3>On the list ('+a.length+')</h3>';
      if(!a.length){
        h+='<p style="color:#64748b;padding:12px 0 2px;font-size:13px">Nobody has asked this workspace to stop mailing them. An unsubscribe, a hard bounce or a complaint adds the address here by itself.</p>';
      }else{
        h+='<div style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:13px"><thead><tr style="text-align:left;color:#64748b;font-size:11px;text-transform:uppercase;letter-spacing:.04em">'
          +'<th style="padding:8px 6px">Address</th><th style="padding:8px 6px">Stops</th><th style="padding:8px 6px">Why</th><th style="padding:8px 6px">Added</th><th style="padding:8px 6px"></th></tr></thead><tbody>';
        a.forEach(function(r){
          var src=r.source==="operator"?"added here":(r.source||"");
          h+='<tr style="border-top:1px solid #e2e8f0">';
          h+='<td style="padding:8px 6px;word-break:break-all"><strong>'+X(r.address)+'</strong></td>';
          h+='<td style="padding:8px 6px">'+X(DNMCLASS(r.mail_class))+'</td>';
          h+='<td style="padding:8px 6px;color:#475569">'+X(r.reason||"")+(src?' <span style="color:#94a3b8;font-size:11px">('+X(src)+')</span>':'')+'</td>';
          h+='<td style="padding:8px 6px;color:#94a3b8;font-size:12px">'+X(TSFMT(r.created_at,0))+'</td>';
          h+='<td style="padding:8px 6px;text-align:right"><button class="btn" style="background:#fff;color:#b91c1c;border:1px solid #fecaca" onclick="DNMDEL(\''+X(String(r.id))+'\',\''+X(r.address)+'\')">Allow again</button></td>';
          h+='</tr>';
        });
        h+='</tbody></table></div>';
        h+='<button class="btn" style="margin-top:12px;background:#fff;color:#334155;border:1px solid #e2e8f0" onclick="DNMCSV()">Download the list (CSV)</button>';
      }
      h+='</div>';
    }
    h+='<div class="card" style="margin-top:14px"><h3>Bounces and complaints report themselves</h3>';
    // The handler answers a STATUS to every member (operator|url|events|last_event_at) and withholds
    // only the ADDRESS from a workspace member who is not the owner — so `url === null` is a
    // legitimate answer, not a failed read. Measured live 2026-11-24 as a real non-owner member: this
    // card painted a red "could not be read" fault on the Do not mail screen of a healthy workspace,
    // pointing a customer at a server fault that does not exist. A red fault is now reserved for a
    // read the server actually refused or that failed; the safety-net status is shown either way.
    if(!hook.ok){
      h+='<p style="color:#b91c1c;font-size:13px;margin:0">The mail-report status could not be read just now. Reload this screen to try again &mdash; nothing has been changed.</p>';
    }else{
      var hd=hook.d||{};
      var lastEv=(hd.last_event_at||null);
      if(lastEv){
        h+='<p style="font-size:13px;margin:0 0 8px"><strong>Connected.</strong> The mail service sends its problem reports here &mdash; the most recent arrived '+X(TSFMT(lastEv,0))+' &mdash; so a hard-bounced or complained address joins the list above by itself.</p>';
      }else{
        h+='<p style="color:#64748b;font-size:13px;margin:0 0 8px"><strong>Connected, waiting for its first report.</strong> When a message hard-bounces or a recipient marks it as spam, the mail service tells this workspace and the address joins the list above. There is nothing to set up.</p>';
      }
      if(hd.url){
        h+='<p style="color:#94a3b8;font-size:11px;margin:0">For support, the address the mail service posts to is <code id="dnm-hook" style="background:#f1f5f9;border:1px solid #e2e8f0;border-radius:6px;padding:4px 6px;font-size:11px;word-break:break-all">'+X(hd.url)+'</code> <button class="btn" style="padding:2px 8px;font-size:11px" onclick="DNMCOPY()">Copy</button>. It reports: '+X(((hd.events||[]).join(", ")))+'.</p>';
      }else{
        h+='<p style="color:#94a3b8;font-size:11px;margin:0">The exact address the mail service posts to is shown to the workspace owner only. Reports reach this list either way &mdash; nothing here needs setting up.</p>';
      }
    }
    h+='<div class="card" style="margin-top:14px"><h3>Shared consent checks (shadow)</h3>';
    h+='<p style="color:#64748b;font-size:13px;max-width:80ch;margin:6px 0 10px">Before a message is queued, and again just before it goes out, FunnelSwift asks the shared do-not-contact service whether this person may be contacted on this channel for this reason. These checks are in <strong>shadow</strong>: the answers are listed here and do not stop a message yet &mdash; except an opt-out, hard bounce or complaint, which always stops it, and a check that cannot be made, which stops the message too so nothing leaves unchecked.</p>';
    if(!checks.ok){
      h+='<p style="color:#b91c1c;font-size:13px;margin:0">The check history could not be read just now. Reload this screen to try again &mdash; nothing has been changed.</p>';
    }else{
      var ck=(checks.d&&checks.d.checks)||[];
      if(!ck.length){
        h+='<p style="color:#64748b;padding:4px 0 2px;font-size:13px">No message has been checked yet for this workspace.</p>';
      }else{
        h+='<div style="overflow-x:auto"><table style="width:100%;border-collapse:collapse;font-size:12px"><thead><tr style="text-align:left;color:#64748b;font-size:11px;text-transform:uppercase;letter-spacing:.04em"><th style="padding:8px 6px">When</th><th style="padding:8px 6px">Address</th><th style="padding:8px 6px">Check</th><th style="padding:8px 6px">Result</th></tr></thead><tbody>';
        ck.slice(0,25).forEach(function(r){
          var res=r.blocked?"Stopped &mdash; not sent":(r.outcome==="allowed"?"Allowed":(r.outcome==="denied"?"Logged only (shadow)":"Stopped &mdash; check failed"));
          var col=r.blocked?"#b91c1c":(r.outcome==="allowed"?"#166534":"#64748b");
          h+='<tr style="border-top:1px solid #e2e8f0">';
          h+='<td style="padding:8px 6px;color:#94a3b8;white-space:nowrap">'+X(TSFMT(r.created_at,0))+'</td>';
          h+='<td style="padding:8px 6px;word-break:break-all">'+X(r.identifier||"")+'</td>';
          h+='<td style="padding:8px 6px;color:#475569">'+X((r.channel||"")+(r.purpose?" / "+r.purpose:"")+" \u2014 "+(r.point==="queue"?"before queueing":"just before sending"))+'</td>';
          h+='<td style="padding:8px 6px;color:'+col+'">'+res+(r.reason?' <span style="color:#94a3b8">('+X(r.reason)+')</span>':'')+'</td>';
          h+='</tr>';
        });
        h+='</tbody></table></div>';
      }
    }
    h+='<p style="color:#94a3b8;font-size:11px;margin:10px 0 0">To record an opt-out or correct a mistake, add the address under <strong>Stop mailing an address</strong> above (or press <strong>Allow again</strong>): the very next check for that address follows the list.</p>';
    h+='</div>';
    h+='</div></div>';
    document.getElementById("ct").innerHTML=h;
    if(DNM_NOTE){DNMSAY(DNM_NOTE,true);DNM_NOTE="";}
  });
}
function DNMADD(){
  var addr=(document.getElementById("dnm-addr").value||"").trim();
  var cls=document.getElementById("dnm-class").value||"notification";
  var reason=(document.getElementById("dnm-reason").value||"").trim();
  if(addr.indexOf("@")<1){DNMSAY("Type a full email address, for example person@company.com.",false);return;}
  DNMSAY("Adding...",true);
  api("/api/v1/settings/suppressions",{method:"POST",body:JSON.stringify({address:addr,mail_class:cls,reason:reason})})
    .then(function(){DNM_NOTE="Added "+addr+" to the do-not-mail list.";return LDNM();})
    .then(function(){DNMSAY(DNM_NOTE,true);DNM_NOTE="";})
    .catch(function(e){DNMSAY(e&&e.message?e.message:"That address could not be added.",false);});
}
function DNMDEL(id,addr){
  if(!window.confirm("Start mailing "+addr+" again?"))return;
  var hdr=T?{Authorization:"Bearer "+T}:{};
  fetch("/api/v1/settings/suppressions/"+encodeURIComponent(id),{method:"DELETE",headers:hdr})
    .then(function(r){
      if(r.status===204){DNM_NOTE=addr+" can be mailed again.";return LDNM();}
      if(r.status===404){DNM_NOTE="That entry was already gone; the list is unchanged.";return LDNM();}
      return r.text().then(function(t){throw Error(t||("Could not undo it ("+r.status+")"));});
    })
    .then(function(){if(DNM_NOTE){DNMSAY(DNM_NOTE,true);DNM_NOTE="";}})
    .catch(function(e){DNMSAY(e&&e.message?e.message:"Could not undo it.",false);});
}
function DNMCSV(){
  var hdr=T?{Authorization:"Bearer "+T}:{};
  fetch("/api/v1/settings/suppressions.csv",{headers:hdr})
    .then(function(r){if(!r.ok)throw Error("The file could not be built ("+r.status+").");return r.blob();})
    .then(function(b){
      var u=URL.createObjectURL(b),a=document.createElement("a");
      a.href=u;a.download="do-not-mail.csv";document.body.appendChild(a);a.click();a.remove();
      setTimeout(function(){URL.revokeObjectURL(u);},4000);
    })
    .catch(function(e){DNMSAY(e&&e.message?e.message:"The file could not be built.",false);});
}
function DNMCOPY(){
  var el=document.getElementById("dnm-hook"); if(!el)return;
  var t=el.textContent||"";
  var done=function(){DNMSAY("The delivery-events address is on your clipboard.",true);};
  if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(t).then(done,function(){DNMSAY("Copy failed \u2014 select the address and copy it by hand.",false);});return;}
  try{var r=document.createRange();r.selectNodeContents(el);var s=window.getSelection();s.removeAllRanges();s.addRange(r);document.execCommand("copy");done();}
  catch(e){DNMSAY("Copy failed \u2014 select the address and copy it by hand.",false);}
}
