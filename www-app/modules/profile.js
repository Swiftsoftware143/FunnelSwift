function pfMsg(id,text,cls){
  var m=$(id); if(!m) return;
  m.className="msg "+(cls||"ms"); m.textContent=text;
  if(cls==="ms") setTimeout(function(){ if(m) m.className="msg"; },2500);
}
function LPROF(){
  api("/api/v1/auth/me").then(function(u){
    if(u&&!u.error) U=u;
    var av=(U&&U.avatar_url)||"";
    var nm=(U&&U.name)||"";
    var co=(U&&U.company)||"";
    var un=(U&&U.username)||"";
    var initial=(((nm||(U&&U.email)||"?")+"?").charAt(0)).toUpperCase();
    var h='<div class="cc"><h3>Profile</h3>';
    h+='<p style="color:#64748b;font-size:12px;margin-bottom:14px">Your name, company, picture and sign-in password.</p>';
    /* picture */
    h+='<div class="card" style="margin-bottom:14px"><h3>Profile picture</h3>';
    h+='<div style="display:flex;gap:16px;align-items:center;flex-wrap:wrap">';
    h+='<img id="pf-av" class="pf-av" alt="Your profile picture" src="'+X(av)+'" style="'+(av?"":"display:none")+'">';
    h+='<span id="pf-avph" class="pf-av" style="display:'+(av?"none":"flex")+';align-items:center;justify-content:center;color:#64748b;font-size:28px;font-weight:700">'+X(initial)+'</span>';
    h+='<div><label for="pf-file" style="display:block;font-size:12px;color:#64748b;margin-bottom:2px">Choose a picture to upload</label><input type="file" id="pf-file" accept="image/png,image/jpeg,image/gif,image/webp" style="font-size:12px">';
    h+='<p style="font-size:11px;color:#94a3b8;margin:4px 0 6px">PNG, JPEG, GIF or WebP, up to 2 MB.</p>';
    h+='<button class="btn btn-sm" onclick="UPF()">Upload picture</button>';
    h+='<button class="btn btn-sm" id="pf-avdel" style="'+(av?"":"display:none;")+'margin-left:6px" onclick="RPF()">Remove picture</button>';
    h+='<span id="pf-avmsg" class="msg" style="margin:6px 0 0"></span></div></div></div>';
    /* details */
    h+='<div class="card" style="margin-bottom:14px"><h3>Your details</h3>';
    h+='<div class="fld"><label for="pf-name">Name</label><input id="pf-name" maxlength="243" value="'+X(nm)+'" placeholder="Your name"></div>';
    h+='<div class="fld"><label for="pf-co">Company</label><input id="pf-co" maxlength="255" value="'+X(co)+'" placeholder="Your company"></div>';
h+='<div class="fld"><label for="pf-user">Username</label><input id="pf-user" maxlength="255" value="'+X(un)+'" placeholder="Optional"><p style="font-size:11px;color:#94a3b8;margin:4px 0 0">Optional. A short name the console can show in place of your full name. Clear it to remove it.</p></div>';
    h+='<div class="fld"><label for="pf-email">Sign-in email</label><input id="pf-email" value="'+X((U&&U.email)||"")+'" disabled style="background:#f8fafc;color:#94a3b8"><p style="font-size:11px;color:#94a3b8;margin-top:4px">This is the address you sign in with, and where every message from us goes.</p></div>';
    h+='<button class="btn" onclick="SPF()">Save</button><span id="pf-msg" class="msg" style="margin-left:8px"></span>';
    /* Change of sign-in address (cron 2026-10-18). Before this the line above read "cannot be
       changed here" and nothing in the app could change it — signup is name+email only, so one
       typo meant an account that could never receive another message. The change is PROVEN: the
       link goes to the NEW address and only that mailbox can complete it. */
    h+='<div style="border-top:1px solid #e2e8f0;margin-top:16px;padding-top:14px">';
    h+='<div class="fld"><label for="pf-newemail">Change sign-in email</label><input id="pf-newemail" type="email" autocomplete="email" placeholder="new@example.com"><p style="font-size:11px;color:#94a3b8;margin-top:4px">We send a confirmation link to the new address. Nothing changes until you open it, so a typo here cannot lock you out.</p></div>';
    h+='<button class="btn btn-sm" onclick="RQE()">Send confirmation link</button><span id="pf-emsg" class="msg" style="margin-left:8px"></span></div>';
    /* password: the new password, its confirmation, and the CURRENT password LAST as the check */
    h+='<div class="card"><h3>Change Password</h3>';
    h+='<div class="fld"><label for="pf-np">New password</label><input id="pf-np" type="password" autocomplete="new-password" placeholder="At least 8 characters"></div>';
    h+='<div class="fld"><label for="pf-np2">Confirm new password</label><input id="pf-np2" type="password" autocomplete="new-password"></div>';
    h+='<div class="fld"><label for="pf-cp">Current password (verifies it is you)</label><input id="pf-cp" type="password" autocomplete="current-password"></div>';
    h+='<button class="btn" onclick="CPF()">Save</button><span id="pf-pmsg" class="msg" style="margin-left:8px"></span></div>';
    /* Devices (cron 2026-11-01). Sessions are bearer tokens; one sold or lost phone stays signed in
       until the account's session line moves. This button moves it and hands THIS tab a fresh
       token, so the customer ends the other one instead of changing a password they know. */
    h+='<div class="card"><h3>Signed-in devices</h3>';
    h+='<p style="font-size:12px;color:#64748b;margin-bottom:8px">If you are still signed in somewhere you no longer control — an old phone, a shared laptop — this ends every other session. This browser stays signed in.</p>';
    h+='<button class="btn" onclick="LGA()">Sign out of every other device</button><span id="pf-devmsg" class="msg" style="margin-left:8px"></span></div>';
    /* Close my account (2026-11-13). The exit door: until now the only way out of this app was asking
       support to DELETE the row, and every foreign key to the workspace CASCADEs, so a privacy request
       took the campaigns, the leads and the history with it. The server records a closure as a STATE
       instead (POST /api/v1/auth/close-account) and re-checks the password and the word CLOSE itself.
       Two deliberate steps here: the first only REVEALS the form, the second is the red button, and it
       is last on the screen on purpose. */
    /* Download my data (2026-11-15). The customer's OWN copy of their account, one JSON document,
       built by GET /api/v1/account/export from the session's tenant — there is no id to spoof, so
       this can only ever download the workspace you are signed in to. Sits immediately above the
       exit door because that is when it matters most. */
    h+='<div class="card" id="pf-download" style="margin-bottom:14px"><h3>Download my data</h3>';
    h+='<p style="font-size:12px;color:#64748b;margin:0 0 8px">One file with everything this workspace holds: your profile, plan, leads, tags, funnels, cards, campaigns and requests. Passwords, API-key secrets and webhook signing secrets are never included — the file lists what it left out.</p>';
    h+='<button class="btn btn-sm" onclick="DLDATA()">Download my data</button>';
    h+='<span id="pf-dlmsg" class="msg" style="margin:6px 0 0"></span></div>';
    /* DANGER ZONE (2026-11-24, fleet standard §7 — David's ruling). The exit doors belong on the
       OWNER'S OWN profile screen, below a full-width divider, as the LAST block, visually marked
       dangerous. Danger is carried by WORDS and an ICON as well as colour, so a colour-blind or
       screen-reader user gets the same signal. Controls in this order: "Cancel plan" (neutral
       secondary — access ends, data kept 30 days then erased automatically, restore by contacting
       support inside the window) then "Delete
       account and data" (the ONLY filled red button on the page, and no undo).
       Both open a confirmation DIALOG: the erasure dialog lists what is deleted and what is KEPT
       (invoices, for tax) before the customer presses anything; both re-verify the password and
       make the customer type the word. The browser disables the final button until both are
       present, and the SERVER re-checks both (POST /auth/erase-data, /auth/close-account), so a
       bare request cannot skip the dialog. Nothing is sent by revealing a card. */
    h+='<div style="border-top:2px solid #e2e8f0;margin:28px 0 0"></div>';
    h+='<div class="dz" id="pf-danger" role="region" aria-labelledby="pf-dz-h">';
    h+='<h3 id="pf-dz-h"><span aria-hidden="true">\u26a0\ufe0f</span> Danger zone</h3>';
    h+='<p class="dz-note"><strong>Warning:</strong> the two actions below either end your access or permanently destroy data. They are here, at the bottom of your profile, so you can only reach them deliberately. A platform operator account, or a company belonging to the platform owner, cannot be deleted from here.</p>';
    h+='<div class="dz-row"><div><h4>Cancel plan</h4>';
    h+='<p>Your plan ends now and your sign-in and API keys stop working. Your data is kept for 30 days, not deleted: you can restore this within 30 days by contacting support. If nobody does, the workspace and its data are deleted automatically on day 30, and only your invoices are kept.</p></div>';
    h+='<div><button class="btn btn-o" onclick="CPLAN()">Cancel plan</button></div></div>';
    h+='<div class="dz-row"><div><h4>Delete account and data</h4>';
    h+='<p>Permanently deletes this workspace and everything in it: leads, campaigns, tags, funnels, cards, forms, team members, inbox mail, uploads, history and every API key. <strong>Your invoices are kept</strong> because tax law requires them. There is no undo.</p></div>';
    h+='<div><button class="btn btn-danger" onclick="EDDEL()">Delete account and data</button></div></div>';
    h+='</div>';
    h+='</div>';
    $("ct").innerHTML=h;
  }).catch(function(e){
    $("ct").innerHTML='<div class="cc"><h3>Profile</h3><p class="msg me">Could not load your profile: '+X((e&&e.message)||e)+'</p></div>';
  });
}
function SPF(){
  var n=(($("pf-name")||{}).value||"").trim(), c=(($("pf-co")||{}).value||"").trim(), un=(($("pf-user")||{}).value||"").trim();
  if(!n){ pfMsg("pf-msg","Enter your name","me"); return; }
  pfMsg("pf-msg","Saving...","mi");
  api("/api/v1/auth/profile",{method:"PUT",body:JSON.stringify({name:n,company:c,username:un})})
    .then(function(){
      U.name=n; U.company=c; U.username=un;
      $("ue").textContent=n||U.email;
      renderAvatar();
      pfMsg("pf-msg","Saved","ms");
    })
    .catch(function(e){ pfMsg("pf-msg",(e&&e.message)||"Could not save","me"); });
}
/* Ask for a change of sign-in address (cron 2026-10-18). Posts the NEW address; the API mails a
   confirmation link to it and changes nothing yet. A refusal (bad address, address taken) lands in
   the field's own message — posted directly so a 409/422 cannot be mistaken for an expired session. */
function RQE(){
  var inp=$("pf-newemail"), v=((inp||{}).value||"").trim();
  if(!v){ pfMsg("pf-emsg","Enter the new email address","me"); return; }
  if(v.indexOf("@")<1){ pfMsg("pf-emsg","That does not look like an email address","me"); return; }
  pfMsg("pf-emsg","Sending...","mi");
  fetch("/api/v1/auth/email-change",{method:"POST",
      headers:{"Content-Type":"application/json","Authorization":"Bearer "+T},
      body:JSON.stringify({new_email:v})})
    .then(function(r){return r.text().then(function(t){var d=null;try{d=JSON.parse(t)}catch(e){}
      if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
      return d||{};})})
    .then(function(d){
      if(inp) inp.value="";
      if(d.delivered===false){
        pfMsg("pf-emsg",d.message||"That address cannot receive mail, so nothing was sent.","me"); return;
      }
      pfMsg("pf-emsg",d.message||"Check the new address for the confirmation link.","mi");
    })
    .catch(function(e){ pfMsg("pf-emsg",(e&&e.message)||"Could not start the change","me"); });
}
function CPF(){
  var np=(($("pf-np")||{}).value||""), np2=(($("pf-np2")||{}).value||""), cp=(($("pf-cp")||{}).value||"");
  if(np.length<8){ pfMsg("pf-pmsg","The new password must be at least 8 characters","me"); return; }
  if(np!==np2){ pfMsg("pf-pmsg","The two new passwords do not match","me"); return; }
  if(!cp){ pfMsg("pf-pmsg","Enter your current password to confirm","me"); return; }
  pfMsg("pf-pmsg","Saving...","mi");
  /* kanban t_fsprofile20261009: a wrong CURRENT password is a FIELD-level answer (the API replies
     401 "Current password is incorrect"), NOT an expired session. Posting it through api() hit that
     helper's 401 arm, which clears the token and bounces to /login — so a customer who mistyped one
     character was logged out with nothing explained, and the inline message never appeared. This
     posts directly (same shape as UPF() below) so the refusal lands in the field's own message. */
  fetch("/api/v1/auth/password",{method:"PUT",
      headers:{"Content-Type":"application/json","Authorization":"Bearer "+T},
      body:JSON.stringify({current_password:cp,new_password:np})})
    .then(function(r){return r.text().then(function(t){var d=null;try{d=JSON.parse(t)}catch(e){}
      if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
      return d||{};})})
    .then(function(d){
      /* The API re-mints this tab's session (2026-11-06): changing the password moves the account's
         session line, which kills every older JWT — including the bearer this very page is holding,
         so the customer was dropped on /login by the next API call mid-task. Adopting the fresh
         token keeps them on the screen they just used. Same three lines as LGA() below. */
      if(d && d.token){ T=d.token; try{localStorage.setItem("ws_fs_token",T)}catch(e){} }
      $("pf-np").value=""; $("pf-np2").value=""; $("pf-cp").value="";
      pfMsg("pf-pmsg","Password changed","ms");
    })
    .catch(function(e){ pfMsg("pf-pmsg",(e&&e.message)||"Could not change the password","me"); });
}
/* End every other signed-in device (cron 2026-11-01). The API bumps the account's session line and
   mints a fresh token for THIS tab; the caller's old token dies with the others, so the new one is
   adopted here or the customer is quietly signed out of the page they are looking at. A refusal
   lands in the field's own message (posted directly, so a 401 cannot be mistaken for an expired
   session and cannot bounce the page to /login). */
function LGA(){
  pfMsg("pf-devmsg","Signing the other devices out...","mi");
  fetch("/api/v1/auth/logout-all",{method:"POST",
      headers:{"Content-Type":"application/json","Authorization":"Bearer "+T}})
    .then(function(r){return r.text().then(function(t){var d=null;try{d=JSON.parse(t)}catch(e){}
      if(!r.ok) throw Error((d&&d.error)||("Error "+r.status));
      return d||{};})})
    .then(function(d){
      if(d.token){ T=d.token; try{localStorage.setItem("ws_fs_token",T)}catch(e){} }
      pfMsg("pf-devmsg",d.message||"Every other device has been signed out.","ms");
    })
    .catch(function(e){ pfMsg("pf-devmsg",(e&&e.message)||"Could not sign the other devices out","me"); });
}
/* Download my data (2026-11-15). Fetched directly, not through api(), because the route answers a
   DOCUMENT (a JSON file), not a JSON value this page then renders — api() would parse it and throw
   the body away. The browser saves the blob, so a large workspace is never held in a string. Every
   refusal is printed in the card's own message with the server's sentence. */
function DLDATA(){
  var m=document.getElementById("pf-dlmsg");
  if(m){m.className="msg";m.textContent="Preparing your copy…";}
  fetch("/api/v1/account/export",{headers:T?{"Authorization":"Bearer "+T}:{}}).then(function(r){
    if(!r.ok){
      return r.text().then(function(t){
        var s="Could not build your copy (error "+r.status+").";
        try{var j=JSON.parse(t);if(j&&(j.message||j.error))s=j.message||j.error;}catch(e){}
        throw Error(s);
      });
    }
    return r.blob().then(function(bl){
      var a=document.createElement("a");
      a.href=URL.createObjectURL(bl);
      a.download="funnelswift-account-"+new Date().toISOString().slice(0,10)+".json";
      document.body.appendChild(a);
      a.click();
      setTimeout(function(){try{URL.revokeObjectURL(a.href);}catch(e){}a.remove();},1500);
      if(m){m.className="msg ms";m.textContent="Your copy has been downloaded.";}
    });
  }).catch(function(e){ if(m){m.className="msg me";m.textContent=e.message||"Could not build your copy.";} });
}
/* DANGER ZONE (2026-11-24, fleet standard §7 — David's ruling).
   Both exit doors live on the OWNER'S OWN profile screen inside the red Danger zone block, and both
   open a confirmation DIALOG. Nothing is sent until the dialog's final button is pressed, and that
   button stays DISABLED until the password is present AND the typed word matches — the browser
   removes the easy accident, and the SERVER owns the real rule (password re-verified, the word
   re-checked, owner only, no API key, no impersonation, no operator account, no portfolio company).
   Posted directly, not through api(), because api()'s 401/403 arms clear the token and bounce the
   page, so a refusal would look like an expired session instead of the sentence the customer needs. */
function dzSignOutTo(where){
  /* The workspace and the session are BOTH gone by the time this runs, so any other request this
     console has in flight answers 401 and its handler would bounce to /login?expired=1 — measured in
     a real browser: the erasure succeeded and the customer landed on "session expired" instead of
     the page that tells them what happened. The flag below tells that handler to stay quiet. */
  window.__dzDone=true;
  T="";
  try{localStorage.removeItem("ws_fs_token");localStorage.removeItem("ws_fs_original_token")}catch(e){}
  window.location.replace(where);
}
/* One dialog body shared by both doors: the consequences, the password, and the word to type. */
function dzBody(word, heading, lines, keepLine){
  var h='<div style="font-size:13px;color:#334155;line-height:1.6;margin:0 0 12px">';
  h+='<p style="margin:0 0 6px"><strong>'+X(heading)+'</strong></p><ul style="margin:0 0 10px 18px;padding:0">';
  lines.forEach(function(t){ h+='<li style="margin:0 0 4px">'+X(t)+'</li>'; });
  h+='</ul><p style="margin:0 0 12px;color:#7f1d1d"><strong>Kept:</strong> '+X(keepLine)+'</p></div>';
  h+='<div class="fld"><label for="dz-pw">Your password (proves it is you)</label>'
    +'<input id="dz-pw" type="password" autocomplete="current-password"></div>';
  h+='<div class="fld"><label for="dz-word">Type '+word+' to confirm</label>'
    +'<input id="dz-word" autocomplete="off" spellcheck="false" placeholder="'+word+'">'
    +'<p style="font-size:11px;color:#64748b;margin:4px 0 0">The box is case-sensitive: type '+word+' exactly.</p></div>';
  return h;
}
/* Wire the two fields to the final button: disabled until password AND word are both present. */
function dzWire(word, go){
  function upd(){
    var pw=(($("dz-pw")||{}).value||""), w=(($("dz-word")||{}).value||"").trim();
    go.disabled = !(pw.length>0 && w===word);
  }
  var a=$("dz-pw"), b=$("dz-word");
  if(a) a.addEventListener("input",upd);
  if(b) b.addEventListener("input",upd);
  upd();
}
/* CANCEL PLAN — access ends, data is KEPT for 30 days, then the workspace is erased automatically
   unless support restores it inside the window (ops/closure_erasure.py). */
var SUP_LABEL={open:"With our team",answered:"Answered",closed:"Closed"};
/* The sentence the send produces, carried ACROSS the list re-render below: say() writes into the
   old #sup-msg node and LSUP replaces it, so the note is re-planted in the fresh card. */
var SUP_NOTE="";
function LSUP(){
  return api("/api/v1/support-requests").then(function(d){
    var a=(d&&d.requests)||[];
    var h='<div class="cc"><h3>Support</h3>';
    h+='<p style="color:#64748b;font-size:12px;margin-bottom:14px">Ask the team anything about this workspace and read the answer here. Every request and its answer stay listed, and the answer is also emailed to the address you are signed in with &mdash; so you hear about it without having to come back and look.</p>';
    h+='<div class="card" style="margin-bottom:14px"><h3>New request</h3>';
    h+='<div class="fld"><label>Subject</label><input id="sup-sub" maxlength="120" placeholder="One line about what you need"></div>';
    h+='<div class="fld"><label>Message</label><textarea id="sup-body" rows="4" maxlength="4000" placeholder="Tell us what happened and what you expected." style="width:100%;box-sizing:border-box;padding:8px 10px;border:1px solid #e2e8f0;border-radius:8px;font-family:inherit;font-size:13px"></textarea></div>';
    h+='<button class="btn" onclick="SUPSEND()">Send request</button>';
    h+='<span id="sup-msg" style="display:none;margin-left:8px;font-size:12px"></span></div>';
    h+='<div class="card"><h3>Your requests ('+a.length+')</h3>';
    if(!a.length){h+='<p style="color:#64748b;padding:14px 0">Nothing yet &mdash; the request you send above appears here with the team\'s answer.</p>';}
    else{a.forEach(function(r){
      var bg=r.status==="answered"?"#dcfce7":(r.status==="open"?"#fef3c7":"#f1f5f9");
      var fg=r.status==="answered"?"#166534":(r.status==="open"?"#92400e":"#475569");
      h+='<div style="border-top:1px solid #e2e8f0;padding:12px 0">';
      h+='<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap"><strong>'+X(r.subject)+'</strong>';
      h+='<span style="font-size:11px;padding:2px 8px;border-radius:10px;background:'+bg+';color:'+fg+';font-weight:600">'+X(SUP_LABEL[r.status]||r.status)+'</span>';
      h+='<span style="font-size:11px;color:#94a3b8">'+TSFMT(r.created_at,1)+'</span></div>';
      h+='<p style="font-size:13px;color:#475569;white-space:pre-wrap;margin:6px 0 0">'+X(r.body||"")+'</p>';
      if(r.reply){h+='<div style="background:#f0fdf4;border-left:3px solid #22c55e;padding:8px 10px;margin-top:8px;border-radius:6px"><div style="font-size:11px;color:#166534;font-weight:600;margin-bottom:2px">Our answer</div><p style="font-size:13px;color:#166534;white-space:pre-wrap;margin:0">'+X(r.reply)+'</p></div>';}
      h+='</div>';
    });}
    h+='<p style="font-size:11px;color:#94a3b8;margin-top:10px">Need something else? Send another request above &mdash; every ask is its own row.</p></div></div>';
    $("ct").innerHTML=h;
    if(SUP_NOTE){
      var nm=$("sup-msg");
      if(nm){nm.style.display="block";nm.style.color="#166534";nm.textContent=SUP_NOTE;}
      SUP_NOTE="";
    }
  }).catch(function(e){
    $("ct").innerHTML='<div class="cc"><h3>Support</h3><p style="color:#b91c1c;font-size:13px">Could not load your requests: '+X((e&&e.message)||"unknown error")+'</p></div>';
  });
}
function SUPSEND(){
  var s=$("sup-sub"), b=$("sup-body"), m=$("sup-msg");
  function say(t,ok){ if(!m)return; m.style.display="block"; m.style.color=ok?"#166534":"#b91c1c"; m.textContent=t; }
  if(m){m.style.display="none";m.textContent="";}
  var subject=(s&&s.value||"").trim(), body=(b&&b.value||"").trim();
  if(!subject){say("Give the request a short subject.",false);return;}
  if(!body){say("Write your message.",false);return;}
  api("/api/v1/support-requests",{method:"POST",body:JSON.stringify({subject:subject,body:body})})
    .then(function(d){
      /* The route reports whether the receipt was actually QUEUED (2026-11-16), so this sentence
         never promises a mail that did not happen: an address the app withholds gets the plain
         "it is with our team" line, not a receipt claim. */
      if(d&&d.status==="existing"){ SUP_NOTE="You already have an open request with that subject - it is with our team."; }
      else if(d&&d.acknowledged===true){ SUP_NOTE="Request sent - a receipt is on its way to your email address."; }
      else { SUP_NOTE="Request sent - it is with our team. Its answer appears on this screen."; }
      return LSUP();
    })
    .catch(function(e){ say((e&&e.message)||"Could not send the request.",false); });
}
