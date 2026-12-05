function teamRoleWord(m){
  if(!m) return "";
  if(m.is_owner) return "Owner";
  var r=String(m.role||"");
  var w={user:"Member",team_member:"Member",company_admin:"Company admin",business_user:"Business user",admin:"Admin",super_admin:"Super admin",agency_admin:"Agency admin",owner:"Owner"}[r];
  return w || r.replace(/_/g," ") || "Member";
}
function TMLOAD(msg,kind){
  var box=$("lm-team"); if(!box) return;
  api("/api/v1/team/members").then(function(d){
    var ms=(d&&d.members)||[];
    var you=(d&&d.you)||null;
    var h='<div style="font-size:12px;color:#334155">';
    if(!ms.length){ h+='<p style="color:#94a3b8">Nobody yet.</p>'; }
    ms.forEach(function(m){
      /* REMOVE (2026-11-10). The invite door shipped without a removal twin, so an owner who added
         the wrong person had no way to take the seat back. Offered only on a row the server will
         actually accept: never the workspace owner, never the caller's own login (the API refuses
         both in words, and a control that can only fail is not a control). The sentence the server
         returns is printed verbatim. */
      var removable=!m.is_owner && String(m.id)!==String(you);
      /* ROLE CHANGE (2026-11-10). The invite door handed out a role and Remove took the seat back,
         but nothing could MOVE a person between the roles — a promotion meant removing and
         re-inviting them, which deactivates the row, mints a fresh password and mails it. The
         select is offered only on a row the server will accept (never the owner, never your own
         login: the API refuses both in words, and a control that can only fail is not a control). */
      var roleNow=String(m.role||"user");
      var roleSel="";
      if(removable){
        roleSel='<select data-tm-role-for="'+X(m.id)+'" data-tm-email="'+X(m.email||"")+'" title="Change what this teammate can do" style="font-size:11px;padding:2px 5px;border:1px solid #d1d5db;border-radius:5px;margin-left:8px">'
          +'<option value="user"'+((roleNow==="user")?" selected":"")+'>Member</option>'
          +'<option value="company_admin"'+((roleNow==="company_admin")?" selected":"")+'>Company admin</option>'
          +'<option value="business_user"'+((roleNow==="business_user")?" selected":"")+'>Business user</option>'
          +((roleNow!=="user"&&roleNow!=="company_admin"&&roleNow!=="business_user")?'<option value="'+X(roleNow)+'" selected>'+X(teamRoleWord(m))+'</option>':"")
          +'</select>';
      }
      h+='<div style="display:flex;justify-content:space-between;gap:8px;padding:6px 0;border-bottom:1px solid #f1f5f9;align-items:center">'
        +'<span>'+X(m.name||m.email)+' <span style="color:#94a3b8;font-size:11px">'+X(m.email||"")+'</span></span>'
        +'<span style="color:#94a3b8;font-size:11px;white-space:nowrap">'+X(teamRoleWord(m))+roleSel
        +(removable?' <a href="#" style="color:#2563eb;margin-left:8px" data-tm-reissue="'+X(m.id)+'" data-tm-email="'+X(m.email||"")+'">Send login details</a>':'')
        +(removable?' <a href="#" style="color:#dc2626;margin-left:8px" data-tm-remove="'+X(m.id)+'" data-tm-email="'+X(m.email||"")+'">Remove</a>':'')
        +'</span></div>';
    });
    h+='</div>';
    /* THE ALLOWANCE IS PRINTED, NOT DISCOVERED (2026-10-31). `GET /api/v1/team/members` now carries
       `seats` from the same resolver the invite enforces (`remaining_headroom`), so this pane states
       "1 of 1 seat used" and offers the upgrade BEFORE the press — previously the only way to learn a
       plan was full was to press Add teammate and read a 402. `limit:null` means the plan sets no
       team limit (configured nowhere, or the -1 unlimited convention), so no ceiling is claimed. */
    var seats=(d&&d.seats)||null;
    var full=false;
    if(seats && seats.limit!==null && typeof seats.limit!=="undefined"){
      full=Number(seats.used)>=Number(seats.limit);
      /* An upgrade is only offered when a plan can actually deliver a seat: `best_limit` is the
         highest `max_team_members` in the catalogue (2026-10-31 — every plan carries 1 here, so the
         "Upgrade to add a teammate" link promised a purchase that adds nothing). */
      var canUpgrade=full && seats.best_limit!==null && typeof seats.best_limit!=="undefined" && Number(seats.best_limit)>Number(seats.limit);
      h+='<div style="font-size:12px;margin-top:8px;color:'+(full?"#b45309":"#334155")+'">'
        +'<strong>'+Number(seats.used)+' of '+Number(seats.limit)+'</strong> seat'+((Number(seats.limit)===1)?"":"s")+' used on this plan'
        +(full?(canUpgrade?' — every seat is taken. <a href="#" id="tm-upgrade" style="color:#2563eb">Upgrade to add a teammate</a>.':' — every seat is taken; no plan here includes a second seat yet.'):"")
        +'</div>';
    } else if(seats){
      h+='<div style="font-size:12px;margin-top:8px;color:#334155"><strong>'+Number(seats.used)+'</strong> seat'+((Number(seats.used)===1)?"":"s")+' used — this plan sets no team limit.</div>';
    }
    if(!full){
    h+='<div style="display:flex;gap:6px;align-items:center;margin-top:12px;flex-wrap:wrap">'
      +'<input id="tm-name" placeholder="Name" style="width:130px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px">'
      +'<input id="tm-email" placeholder="name@their-domain.com" style="width:200px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px">'
      +'<select id="tm-role" aria-label="Role in this workspace" style="padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px">'
      +'<option value="user">Member</option><option value="company_admin">Company admin</option><option value="business_user">Business user</option>'
      +'</select>'
      +'<button class="btn btn-sm" onclick="TMADD()">+ Add teammate</button>'
      +'<span id="tm-msg" style="font-size:11px;color:#64748b"></span></div>';
    }
    /* THE ANSWER NEEDS A HOME OF ITS OWN (2026-11-10). `#tm-msg` lives inside the invite FORM, and
       the form is only rendered while a seat is free — so the sentence that confirms a REMOVAL
       ("Removed x@y — 1 of 1 seats now used") had nowhere to appear exactly when it was needed:
       removing the last teammate fills the plan again and takes the form away with it. This slot is
       always painted, so every arm of TMLOAD can speak. */
    h+='<div id="tm-note" style="font-size:12px;margin-top:8px"></div>';
    box.innerHTML=h;
    var up=$("tm-upgrade");
    /* The customer's plan screen is `upgrade`; `plans` is the PLATFORM operator's catalogue screen
       (ADMIN_ONLY), so pointing a workspace owner there answered "Admins only" — the dead end one
       click deeper. It was never seen until the seat ladder made this link render at all for the
       first time (kanban t_8e9d41d7). */
    if(up){ up.addEventListener("click",function(ev){ ev.preventDefault(); S("upgrade"); }); }
    /* NAME THE PLAN (2026-11-18). The link read "Upgrade to add a teammate" and the seat sentence
       only "every seat is taken" — no plan, no price — while upgrades in this installation are
       switched on by hand from the Upgrade screen, so the owner had no way to know WHICH plan to
       ask for. Ask the catalogue (GET /api/v1/plans carries max_team_members and price) for the
       cheapest plan whose seat ceiling is above this one's and say so on the link. Best effort:
       when the catalogue cannot be read the old wording stands, and a textContent write keeps a
       plan name from ever being markup. */
    if(up&&full){
      api("/api/v1/plans").then(function(list){
        var curLimit=(seats&&seats.limit!=null)?Number(seats.limit):null;
        if(curLimit===null||!Array.isArray(list)) return;
        var best=null;
        list.forEach(function(p){
          var n=Number(p.max_team_members);
          if(!isFinite(n)||n<=curLimit) return;
          if(!best||Number(p.price)<Number(best.price)||(Number(p.price)===Number(best.price)&&n>Number(best.max_team_members))) best=p;
        });
        if(!best) return;
        var price=Number(best.price);
        up.textContent=(best.name||"a bigger plan")+(price>0?(" ($"+price.toFixed(2)+"/month)"):"")+" includes "+Number(best.max_team_members).toFixed(0)+" seats — open Upgrade";
      }).catch(function(){});
    }
    /* The Remove links are wired AFTER the paint, exactly like the upgrade link above: they are
       created as markup, so a listener can only be attached once the element exists. */
    Array.prototype.forEach.call(box.querySelectorAll("[data-tm-remove]"),function(a){
      a.addEventListener("click",function(ev){
        ev.preventDefault();
        TMDEL(a.getAttribute("data-tm-remove"),a.getAttribute("data-tm-email"));
      });
    });
    /* The re-send control is wired the same way, and for the same reason: it is markup created by
       the paint, so a listener can only be attached once the element exists. */
    Array.prototype.forEach.call(box.querySelectorAll("[data-tm-reissue]"),function(a){
      a.addEventListener("click",function(ev){
        ev.preventDefault();
        TMREISSUE(a.getAttribute("data-tm-reissue"),a.getAttribute("data-tm-email"));
      });
    });
    /* The role selects are wired here for the same reason: they are markup, so the listener can
       only be attached once they exist. */
    Array.prototype.forEach.call(box.querySelectorAll("[data-tm-role-for]"),function(sel){
      sel.addEventListener("change",function(){
        TMSET(sel.getAttribute("data-tm-role-for"),sel.getAttribute("data-tm-email"),sel.value,sel);
      });
    });
    if(msg){ var s=$("tm-note")||$("tm-msg"); if(s){ s.style.color=(kind==="e")?"#dc2626":"#059669"; s.textContent=msg; } }
  }).catch(function(e){ box.innerHTML='<p class="msg me">Could not load your team: '+X(e.message||String(e))+'</p>'; });
}
function TMADD(){
  var email=(($("tm-email")||{}).value||"").trim();
  var name=(($("tm-name")||{}).value||"").trim();
  var role=(($("tm-role")||{}).value||"user");
  var msg=$("tm-msg");
  if(!email){ if(msg){msg.style.color="#dc2626";msg.textContent="Enter the teammate's email address.";} return; }
  if(msg){ msg.style.color="#64748b"; msg.textContent="Adding…"; }
  api("/api/v1/team/invite",{method:"POST",body:JSON.stringify({name:name,email:email,role:role})})
    .then(function(d){
      var note=d.credentials_emailed
        ? ("Invitation sent to "+d.email+" — their sign-in details are in their inbox.")
        : (d.withheld
            ? ("Added "+d.email+". That address is a reserved test address, so no mail was attempted — give them this password: "+d.handover_password)
            : ("Added "+d.email+", but the email could not be sent"+(d.detail?(" ("+d.detail+")"):"")+" — their password is: "+d.handover_password));
      TMLOAD(note, d.credentials_emailed?"": "w");
      if(!d.credentials_emailed && msg){ msg.style.color="#b45309"; }
    })
    .catch(function(e){
      /* 402 = the plan has no free seat: the server's sentence already says so and names the
         allowance, so print it and point at the upgrade path rather than paraphrasing a number. */
      /* A 402 carries the server's own sentence on `planMessage` (`api()`'s upgrade arm); `message`
         there is only the code "upgrade_required", which is not something to show a customer. */
      var why=(e&&(e.planMessage||e.message))||"That teammate could not be added.";
      if(msg){ msg.style.color="#dc2626"; msg.textContent=why; }
    });
}

/* === Remove a teammate (2026-11-10) ===========================================================
   The invite door's missing half. DELETE /api/v1/team/members/:id deactivates the person: their
   login stops working on their next request (the auth boundary refuses an inactive row) and the
   seat is freed. Confirm first — this is a revocation, not a rename — and print the server's own
   sentence for every refusal (owner, self, not in this workspace) instead of paraphrasing it. */
function TMDEL(id,email){
  if(!id) return;
  if(!confirm("Remove "+(email||"this person")+" from your workspace? They will be signed out and will not be able to sign in again unless you add them back.")) return;
  var msg=$("tm-msg");
  if(msg){ msg.style.color="#64748b"; msg.textContent="Removing…"; }
  api("/api/v1/team/members/"+encodeURIComponent(id),{method:"DELETE"})
    .then(function(d){
      var s=(d&&d.seats)||null;
      var note="Removed "+(d&&d.email?d.email:email)+". They can no longer sign in to this workspace"
        +(s&&s.limit!==null&&typeof s.limit!=="undefined"?" — "+Number(s.used)+" of "+Number(s.limit)+" seats now used.":".");
      TMLOAD(note,"");
    })
    .catch(function(e){
      /* 404 = already gone (two tabs, or another admin got there first): say so plainly rather
         than showing an error for a state that is already what the customer asked for. */
      var why=(e&&e.message)||"That teammate could not be removed.";
      if(msg){ msg.style.color="#dc2626"; msg.textContent=why; }
    });
}

/* === Send a teammate's login details again (2026-11-16) =====================================
   `POST /api/v1/team/members/:id/reissue`. The invite mints a generated password and mails it ONCE;
   if it never arrived, the owner's only remedies were to ask the platform operator or to remove the
   person and invite them again — and the second throws away every lead they own. This is the
   customer's own re-send: a NEW password is generated, the old one stops working immediately, and
   the mail goes out through the same credentials mailer as the invitation. A reserved test address
   is never mailed; the server hands the password back instead, so the pane must print it. */
function TMREISSUE(id,email){
  if(!id) return;
  if(!confirm("Send "+(email||"this person")+" a new temporary password? Their current password stops working straight away.")) return;
  var msg=$("tm-note")||$("tm-msg");
  if(msg){ msg.style.color="#64748b"; msg.textContent="Sending…"; }
  api("/api/v1/team/members/"+encodeURIComponent(id)+"/reissue",{method:"POST"})
    .then(function(d){
      var to=(d&&d.email)||email;
      var note=d.credentials_emailed
        ? ("Sent "+to+" a new temporary password — it is in their inbox.")
        : ("New password for "+to+": "+(d&&d.handover_password?d.handover_password:"(none)")
           +(d&&d.withheld?" (that address is a reserved test address, so no mail was attempted)":""));
      TMLOAD(note, d&&d.credentials_emailed?"":"w");
    })
    .catch(function(e){
      var why=(e&&(e.planMessage||e.message))||"The login details could not be sent.";
      if(msg){ msg.style.color="#dc2626"; msg.textContent=why; }
    });
}

/* === Change a teammate's role (2026-11-10) ===================================================
   PATCH /api/v1/team/members/:id with {role}. The server decides who may do it and refuses the
   owner and your own login in words; every refusal is printed verbatim rather than paraphrased, and
   the pane repaints from the reload so what it shows can never disagree with the row. On failure the
   select is put back to the value the row actually holds, so the screen never claims a change that
   did not happen. */
function TMSET(id,email,role,sel){
  if(!id||!role) return;
  var box=$("lm-team");
  var back=(sel&&sel.getAttribute("data-tm-was"))||"";
  if(sel){ sel.disabled=true; }
  api("/api/v1/team/members/"+encodeURIComponent(id),{method:"PATCH",body:JSON.stringify({role:role})})
    .then(function(d){
      var word={user:"Member",company_admin:"Company admin",business_user:"Business user"}[d&&d.role]||(d&&d.role)||role;
      TMLOAD(d&&d.unchanged
        ? (email?email:"That teammate")+" already had that role."
        : (email?email:"That teammate")+" is now a "+word+".","" );
    })
    .catch(function(e){
      var why=(e&&(e.planMessage||e.message))||"That role could not be changed.";
      if(sel){ sel.disabled=false; if(back) sel.value=back; }
      var n=$("tm-note");
      if(n){ n.style.color="#dc2626"; n.textContent=why; }
    });
}

/* === Updated group edit — handle system flag === */
/* kanban t_2f2c184b: this button used to fetch `GET /api/v1/tag-groups/:id` — a path the router does
   NOT serve (only PUT/DELETE), so the call answered an empty-bodied 405, `api()` threw a SyntaxError
   on the empty body and NO modal ever opened, on both the "My Tag Groups" and "System Tag Groups"
   screens. Fixed on the CALLER instead of by adding a detail route: the list this button lives in is
   `SELECT *` and already carries every field the modal renders (name, is_collapsible, sort_order —
   tag_groups has no other columns), so a refetch could only disagree with the row the user clicked.
   `g` is the row object; with none (an out-of-band id) it falls back to the list route, which IS
   served. `isSystem` keeps the screen's context: title, warning and which tab the save returns to. */
