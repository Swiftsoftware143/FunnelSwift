var SCAN_MAX_EDGE=1400, SCAN_QUALITY=0.8;
var SCAN_FIELDS=["name","title","company","email","phone"];
var SCAN_LABELS={name:"Name",title:"Job title",company:"Company",email:"Email",phone:"Phone"};
function LSYN(){
  var c=$("ct");
  c.innerHTML='<div class="cc">'
    +'<h3 style="margin:0">Card Scanner</h3>'
    +'<p style="color:#64748b;font-size:13px;margin:6px 0 0;max-width:70ch">Photograph a business card and this reads the name, job title, company, email and phone off it, then saves them as a lead. Check the fields before you save \u2014 a scan is a reading, not a promise.</p>'
    +'<div id="scn-msg" style="display:none;margin-top:12px;font-size:13px"></div>'
    +'<div class="card" style="margin-top:16px">'
    +'<label style="font-size:12px;color:#64748b">The card</label>'
    +'<div style="display:flex;gap:8px;align-items:center;margin:6px 0 0;flex-wrap:wrap">'
    +'<input type="file" id="scn-file" accept="image/*" style="display:none">'
    +'<button class="btn" id="scn-pick">Choose a photo</button>'
    +'<span style="color:#64748b;font-size:12px">JPG, PNG, GIF or WebP. A phone photo is fine \u2014 it is shrunk before it is sent.</span>'
    +'</div>'
    +'<div id="scn-prev" style="display:none;margin-top:12px"></div>'
    +'</div>'
    +'<div id="scn-fields" style="display:none"></div>'
    +'<div id="scn-recent" style="margin-top:16px"></div>'
    +'</div>';
  var msg=function(t,ok){var m=$("scn-msg");if(!m)return;m.style.display=t?"block":"none";
    m.style.color=ok?"#166534":"#b91c1c";m.textContent=t||"";};
  function btnIdle(){var b=$("scn-pick");if(b){b.disabled=false;b.textContent="Choose a photo";}}
  function shrink(file,cb){
    var fr=new FileReader();
    fr.onerror=function(){cb("That picture could not be read from disk.");};
    fr.onload=function(){
      var img=new Image();
      img.onerror=function(){cb("That file is not an image this browser can open.");};
      img.onload=function(){
        var w=img.width||0,h=img.height||0,m=Math.max(w,h);
        if(!w||!h){cb("That image has no size.");return;}
        if(m>SCAN_MAX_EDGE){var k=SCAN_MAX_EDGE/m;w=Math.round(w*k);h=Math.round(h*k);}
        var cv=document.createElement("canvas");cv.width=w;cv.height=h;
        cv.getContext("2d").drawImage(img,0,0,w,h);
        var d="";
        try{d=cv.toDataURL("image/jpeg",SCAN_QUALITY);}catch(ex){cb("That image could not be converted.");return;}
        var i=d.indexOf(",");
        if(i<0){cb("That image could not be converted.");return;}
        cb(null,d.slice(i+1),d);
      };
      img.src=fr.result;
    };
    fr.readAsDataURL(file);
  }
  function show(d,parsed){
    btnIdle();
    d=d||{};
    var got=0;
    SCAN_FIELDS.forEach(function(k){if(String(d[k]||"").trim())got++;});
    var box=$("scn-fields");
    if(!box||!box.parentNode)return;
    box.style.display="block";
    var note = got
        ? 'Read off the card. Correct anything the scan got wrong, then save it as a lead.'
        : (d.message || 'We could not read this card, so type the details in yourself \u2014 the lead is saved exactly the same way.');
    var h='<div class="card" style="margin-top:16px"><h3 style="margin:0 0 4px">'
      +(got?"Check the details":"Type the details")+'</h3>'
      +'<p style="color:'+(got?'#64748b':'#b45309')+';font-size:12px;margin:0 0 12px;max-width:70ch">'
      +X(note)
      +'</p>';
    SCAN_FIELDS.forEach(function(k){
      h+='<label style="font-size:12px;color:#64748b">'+SCAN_LABELS[k]+'</label>'
        +'<input class="input" id="scn-'+k+'" style="width:100%;margin:4px 0 10px" value="'+X(d[k]||"")+'">';
    });
    h+='<div style="display:flex;gap:8px;flex-wrap:wrap">'
      +'<button class="btn" id="scn-save">Save as a lead</button>'
      +'<button class="btn btn-o" id="scn-again">Scan another card</button></div></div>';
    box.innerHTML=h;
    $("scn-save").onclick=save;
    $("scn-again").onclick=function(){
      box.style.display="none";box.innerHTML="";
      var p=$("scn-prev");if(p){p.style.display="none";p.innerHTML="";}
      var f=$("scn-file");if(f)f.value="";
      msg("");
    };
  }
  function save(){
    var v={},body={};
    SCAN_FIELDS.forEach(function(k){v[k]=($("scn-"+k).value||"").trim();});
    if(!v.name&&!v.email&&!v.phone){msg("A lead needs at least a name, an email or a phone number.",false);return;}
    body.name=v.name||v.email||v.phone;
    if(v.email)body.email=v.email;
    if(v.phone)body.phone=v.phone;
    if(v.company)body.company=v.company;
    body.source="card scan";
    body.notes="Read from a business card"+(v.title?" \u00b7 job title: "+v.title:"");
    var b=$("scn-save");b.disabled=true;b.textContent="Saving\u2026";
    api("/api/v1/leads",{method:"POST",body:JSON.stringify(body)}).then(function(){
      msg("Saved to your Leads as \u201c"+body.name+"\u201d.",true);
      var box=$("scn-fields");box.style.display="none";box.innerHTML="";
      var p=$("scn-prev");if(p){p.style.display="none";p.innerHTML="";}
      var f=$("scn-file");if(f)f.value="";
      btnIdle();
    }).catch(function(e){
      if(e&&e.message==="upgrade_required"){btnIdle();return;}   // api() already opened the upgrade dialog
      msg("The lead could not be saved"+(e&&e.message?" \u2014 "+e.message:"")+".",false);
      var b2=$("scn-save");if(b2){b2.disabled=false;b2.textContent="Save as a lead";}
    });
  }
  function scan(file){
    msg("");
    var b=$("scn-pick");b.disabled=true;b.textContent="Reading the card\u2026";
    shrink(file,function(err,b64,dataUrl){
      if(err){btnIdle();msg(err,false);return;}
      var p=$("scn-prev");
      if(p&&dataUrl){p.style.display="block";
        p.innerHTML='<img alt="the card you chose" style="max-width:280px;max-height:180px;border-radius:8px;border:1px solid #e2e8f0" src="'+dataUrl+'">';}
      api("/api/v1/ocr/parse-card",{method:"POST",body:JSON.stringify({image_base64:b64})}).then(function(d){
        show(d,!!(d&&d.parsed));
        scnRecent();
      }).catch(function(e){
        btnIdle();
        if(e&&e.message==="upgrade_required"){msg((e&&e.planMessage)||"Card scans are not included in your current plan.",false);return;}
        msg("The card could not be scanned"+(e&&e.message?" \u2014 "+e.message:"")+".",false);
      });
    });
  }
  $("scn-pick").onclick=function(){$("scn-file").click();};
  $("scn-file").onchange=function(){
    var f=this.files&&this.files[0];
    if(!f)return;
    if(f.size>12*1024*1024){msg("That picture is over 12 MB \u2014 choose a smaller one.",false);return;}
    scan(f);
  };
  /* Recent scans (cron 2026-10-29). A scan is a SOLD, metered unit: without this list the plan
     strip could say "Card scans 7/10" and nothing anywhere explained the seven, and a scan whose
     reading was lost still cost a unit. The route is tenant-scoped on the server; this list can
     only ever show this workspace's own scans. */
  function scnWhen(iso){
    try{ var d=new Date(iso); return isNaN(d.getTime())?String(iso||""):d.toLocaleString(); }
    catch(e){ return String(iso||""); }
  }
  function scnRecent(){
    var box=$("scn-recent"); if(!box) return;
    api("/api/v1/ocr/scans").then(function(d){
      var rows=(d&&d.scans)||[];
      var box2=$("scn-recent"); if(!box2) return;
      if(!rows.length){
        box2.innerHTML='<div class="card"><div style="padding:14px;color:#64748b;font-size:13px">No card scans yet. Every scan you run appears here with the reading it returned.</div></div>';
        return;
      }
      var html='<div class="card"><div style="padding:14px"><div style="font-size:13px;font-weight:600;color:#334155;margin-bottom:8px">Recent scans</div><div style="display:flex;flex-direction:column;gap:8px">';
      rows.forEach(function(r){
        var f=(r&&r.fields)||{};
        var who=f.name||f.company||(r.ocr_ok?"a card with no readable name":"no text read");
        var sub=[(f.name&&f.company)?f.company:"",f.email||"",f.phone||""].filter(Boolean).join(" \u00b7 ");
        var canSave=!!(f.name||f.email||f.phone);
        html+='<div style="border:1px solid #e2e8f0;border-radius:8px;padding:10px 12px">'
          +'<div style="display:flex;justify-content:space-between;gap:10px;flex-wrap:wrap">'
          +'<span style="font-weight:600;font-size:13px">'+X(who)+'</span>'
          +'<span style="color:#64748b;font-size:12px">'+X(scnWhen(r.created_at))+'</span></div>'
          +(r.ocr_ok?'':'<div style="color:#b45309;font-size:12px;margin-top:3px">Nothing readable came back \u2014 this one counted as a scan.</div>')
          +(sub?'<div style="color:#64748b;font-size:12px;margin-top:3px">'+X(sub)+'</div>':'')
          +(canSave?'<div style="margin-top:8px"><button class="btn btn-o" data-scn-save="'+X(String(r.id))+'" style="padding:4px 10px;font-size:12px">Save as a lead</button></div>':'')
          +'</div>';
      });
      box2.innerHTML=html+'</div></div></div>';
      /* Each row's button re-reads ITS OWN stored reading. The map is built from the rows
         this call fetched, so a button can never post another workspace's scan or a stale one. */
      var byId={}; rows.forEach(function(r){ if(r&&r.id) byId[String(r.id)]=r; });
      Array.prototype.forEach.call(box2.querySelectorAll('[data-scn-save]'),function(btn){
        var row=byId[btn.getAttribute('data-scn-save')]; if(!row) return;
        btn.onclick=function(){ scnSaveReading(row,btn); };
      });
    }).catch(function(){ var b3=$("scn-recent"); if(b3) b3.innerHTML=''; });
  }
  /* Save a STORED reading as a lead. Same write the scan card makes (POST /api/v1/leads, source
     'card scan', job title in the notes), so the two paths cannot drift apart; the difference is
     only where the fields come from. Guarded against a double press, and a plan limit / upgrade
     refusal restores the button instead of leaving the customer with a dead control. */
  function scnSaveReading(r,btn){
    var f=(r&&r.fields)||{};
    if(!f.name&&!f.email&&!f.phone) return;
    var body={};
    body.name=f.name||f.email||f.phone;
    if(f.email)body.email=f.email;
    if(f.phone)body.phone=f.phone;
    if(f.company)body.company=f.company;
    body.source="card scan";
    body.notes="Read from a business card"+(f.title?" \u00b7 job title: "+f.title:"");
    btn.disabled=true; btn.textContent="Saving\u2026";
    api("/api/v1/leads",{method:"POST",body:JSON.stringify(body)}).then(function(){
      btn.textContent="Saved to Leads";
      msg("Saved \u201c"+body.name+"\u201d to your Leads.",true);
    }).catch(function(e){
      if(e&&e.message==="upgrade_required"){return;}   // api() already opened the upgrade dialog
      btn.disabled=false; btn.textContent="Save as a lead";
      msg("The lead could not be saved"+(e&&e.message?" \u2014 "+e.message:"")+".",false);
    });
  }
  scnRecent();
}

/* === CAMPAIGNS (kanban cron 2026-10-21) =====================================================
   A whole tenant-facing feature existed with NO screen anywhere: `campaigns` (a table with
   tenant_id), `GET/POST /api/v1/campaigns` and `GET/PUT /api/v1/campaigns/:id` — every one of
   them scoped by `auth.tenant_id` in the handler — and the ONLY caller in the fleet was the
   operator's own console. So a customer could not create, list or change a campaign of their
   own while the API for exactly that sat mounted and answering. David's standing rule is that a
   backend route with no UI is a defect, not a feature; this is that screen.
   It reads the caller's OWN tenant: the handler binds auth.tenant_id and applies no admin check,
   so a workspace sees only its campaigns and never anyone else's. */
var LD_FUNNEL=null, LD_FUNNEL_NAME="";
/* A LEAD'S SOURCE IS A CUSTOMER-FACING WORD, NOT THE COLUMN VALUE (measured live 2026-11-17).
   `leads.source` holds internal tokens (`kinetic_card`, `funnel`, `web_to_lead`, …) and the table
   printed the raw one for everything except `funnel`, which had a hard-coded "Funnel". A card
   capture — the app's flagship door — therefore showed `kinetic_card` in the customer's own Leads
   list, an underscore identifier in the middle of a name/email/phone row. Every value now goes
   through one label: a known source keeps its proper name, and anything else is at least made
   readable (underscores become spaces, first letter capitalised) so no internal token can leak
   into the table when a new door is added later. The EDIT form still carries the raw value
   (`fs.value=l.source`) on purpose — that field is what a save writes back. */
var LD_SRC_LABEL={"funnel":"Funnel","kinetic_card":"Kinetic card","web_to_lead":"Web form",
  "private_email":"Email","ocr":"Card scan","import":"Import","manual":"Added by hand",
  "affiliate":"Affiliate","api":"API"};
function srcLabel(s){
  if(s===null||s===undefined||String(s).trim()==="") return "-";
  var k=String(s).trim();
  if(LD_SRC_LABEL[k]) return LD_SRC_LABEL[k];
  var t=k.replace(/_/g," ").replace(/\s+/g," ");
  return t.charAt(0).toUpperCase()+t.slice(1);
}
/* Server-side paging and search (2026-11-27). `GET /api/v1/leads` has always paginated — 20 rows a
   page by default — and this screen asked for exactly ONE page with no control to leave it: a
   workspace with more than 20 leads saw the newest 20 and nothing else, while the header printed the
   real total (measured: total=120, 20 rows rendered), and the search box only filtered the rows that
   were already loaded. The API has carried page/per_page/search the whole time, so the fix is to
   drive them from here instead of re-inventing a filter in the browser. */
var LD_PAGE=1, LD_PER=50, LD_SEARCH="", LD_SPAM=false;
function LD_go(p){ LD_PAGE=p; LD(); }
function LD_srch(){
  var s=document.querySelector("#ld-filters input");
  LD_SEARCH=s?(s.value||"").trim():"";
  LD_PAGE=1;
  LD();
}
function LD(){
  /* EVERY list call the screen makes now carries the page and the term, so the row count on screen
     and the `total` in the header describe the SAME query (the old code sent no page at all and the
     server silently answered page 1). */
  var ldu="/api/v1/leads?page="+LD_PAGE+"&per_page="+LD_PER
    +(LD_FUNNEL?"&funnel_id="+encodeURIComponent(LD_FUNNEL):"")
    +(LD_SEARCH?"&search="+encodeURIComponent(LD_SEARCH):"")
    +((typeof LD_SPAM!=="undefined"&&LD_SPAM)?"&spam=1":"");
  api(ldu).then(function(d){
    var a=(d&&d.data)?d.data:(Array.isArray(d)?d:[]);
    var total=d&&d.total?d.total:a.length;
    /* A page emptied by a delete (or a stale page number) lands back on the last page that holds
       rows, instead of showing the "no leads" empty state over a workspace that has hundreds. */
    if(!a.length&&LD_PAGE>1&&total>0){
      LD_PAGE=Math.max(1,Math.ceil(total/LD_PER));
      LD();
      return;
    }
    
    $("ct").innerHTML='<div class="cc"><h3>'+(LD_SPAM?"Spam — held submissions (":"Leads (")+total+') <span id="ld-add-span"></span><span id="ld-stats"></span></h3><div id="ld-filters" style="display:flex;gap:10px;flex-wrap:wrap;margin-bottom:12px;align-items:center"></div><div id="ld-list"></div></div>';
    
    // Status badge summary  
    var counts={};
    a.forEach(function(l){var st=l.status||"new";counts[st]=(counts[st]||0)+1;});
    var sum="";
    Object.keys(counts).forEach(function(s){sum+='<span class="badge" style="margin-left:4px;font-size:10px;cursor:pointer" data-ld-filter="'+X(s)+'" onclick="LDf(\''+X(s)+'\')">'+X(s)+': '+counts[s]+'</span>';});
    /* These badges are computed from the rows this PAGE holds, so as soon as there is more than one
       page the count is a page count, not a workspace figure — say so instead of letting "new: 3"
       read as "this workspace has 3 new leads" when the header says 120. */
    if(total>a.length){sum='<span style="font-size:10px;color:#64748b">on this page:</span> '+sum;}
    $("ld-stats").innerHTML=sum;$("ld-add-span").appendChild(El("button",{"class":"btn btn-sm",style:"margin-left:8px",onclick:function(){MFL()}},"+ New lead"));
    /* cron 2026-10-24: POST /api/v1/bulk/leads (tenant-scoped, DELETE ... AND tenant_id=$2)
       had no caller in either console, and this table could remove nothing at all. */
    var ldDel=El("button",{"class":"btn btn-sm btn-o",style:"margin-left:8px;color:#b91c1c"},"Delete selected");
    ldDel.id="ld-del"; ldDel.disabled=true;
    $("ld-add-span").appendChild(ldDel);
    
    // Search bar
    var sf=$("ld-filters");
    /* The active funnel filter and the ONE control that clears it: the header count is the FILTERED
       total, so without a visible way out the screen would read as if leads had gone missing. */
    if(LD_FUNNEL&&sf){
      var fchip=El("span",{"class":"badge",style:"background:#eef2ff;color:#3730a3;font-size:11px;padding:4px 8px"},
        "Funnel: "+(LD_FUNNEL_NAME||"this funnel"));
      var fclr=El("button",{"class":"btn btn-sm btn-o"},"Show all leads");
      fclr.onclick=function(){LD_FUNNEL=null;LD_FUNNEL_NAME="";S("leads");};
      sf.appendChild(fchip); sf.appendChild(fclr);
    }
    var sb=El("input",{style:"padding:6px 10px;border:1px solid #d1d5db;border-radius:6px;font-size:13px;width:200px",placeholder:"Search leads...",value:LD_SEARCH});
    /* The term goes to the SERVER (400 ms after typing stops), so it reaches every lead in the
       workspace instead of the 50 rows already on screen; the in-page row filter still runs so the
       list narrows instantly while the request is in flight. */
    var ldTmr=null;
    sb.oninput=function(){
      LDf(null);
      if(ldTmr) clearTimeout(ldTmr);
      ldTmr=setTimeout(LD_srch,400);
    };
    sb.onkeydown=function(e){ if(e.key==="Enter"){ if(ldTmr) clearTimeout(ldTmr); LD_srch(); } };
    sf.appendChild(sb);
    /* Clear resets BOTH the server term and the page, or the next render would re-send the old term. */
    sf.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){sb.value="";LD_SEARCH="";LD_PAGE=1;LD();}},"Clear"));
    /* SPAM VIEW (kanban t_78dcb220): held submissions are stored flagged and never mix into the
       ordinary lead list. This toggles between the two lists. */
    var ldSpamBtn=El("button",{"class":"btn btn-sm btn-o"}, LD_SPAM?"Back to real leads":"Spam");
    ldSpamBtn.id="ld-spam-toggle";
    ldSpamBtn.onclick=function(){ LD_SPAM=!LD_SPAM; LD_PAGE=1; LD(); };
    sf.appendChild(ldSpamBtn);
    if(LD_SPAM && sf){
      sf.appendChild(El("span",{style:"font-size:12px;color:#64748b"},"Held as spam — never alerted, never synced to your CRM. Delete them here."));
    }
    /* 2026-10-31: GET /api/v1/leads/export had NO caller in this console. The operator's console got
       the button; the customer's did not, while this screen's own inline guide lists "Export" among
       what the Leads table does. So a customer who bought a plan FOR its import/export entitlement
       could not get their data out. This is the missing caller: it honours the search box (the
       server narrows by the same `q`, so the file matches the rows on screen), saves the CSV, and
       shows the plan refusal when the tier has no import/export rather than doing nothing. */
    var ldExp=El("button",{"class":"btn btn-sm btn-o",style:"margin-left:8px"},"Export CSV");
    ldExp.id="ld-export";
    ldExp.onclick=function(){
      var term=(sb.value||"").trim();
      var label=ldExp.textContent;
      ldExp.disabled=true; ldExp.textContent="Exporting\u2026";
      fetch("/api/v1/leads/export?format=csv"+(term?"&q="+encodeURIComponent(term):""),
            {headers:T?{Authorization:"Bearer "+T}:{}})
        .then(function(r){
          if(!r.ok){
            return r.text().then(function(t){
              var d={}; try{d=JSON.parse(t)}catch(e){}
              showMsg((d&&(d.message||d.error))||("Export refused ("+r.status+")"),"me");
            });
          }
          return r.blob().then(function(b){
            var u=URL.createObjectURL(b);
            var a=document.createElement("a");
            a.href=u; a.download="leads-"+new Date().toISOString().slice(0,10)+".csv";
            document.body.appendChild(a); a.click(); document.body.removeChild(a);
            setTimeout(function(){URL.revokeObjectURL(u)},5000);
            showMsg(term?('Exported the leads matching "'+term+'".'):"Exported all your leads.","ok");
          });
        })
        .catch(function(e){ showMsg("Export failed: "+((e&&e.message)||e),"me"); })
        .then(function(){ ldExp.disabled=false; ldExp.textContent=label; });
    };
    sf.appendChild(ldExp);
    /* 2026-10-31: POST /api/v1/leads/import had NO caller in this console. The operator's console
       could load a file; the customer's could not — while the plan this workspace can buy (Agency)
       advertises "import/export" and this screen's own guide promises the same. So a customer who
       paid FOR that entitlement could only get data OUT. This is the missing caller: the file's text
       goes to the one server route, which validates the WHOLE file before writing a row, refuses a
       plan without the flag with its own sentence, and reports duplicates/unreadable rows by count. */
    var ldImpFile=El("input",{type:"file",accept:".csv,text/csv",style:"display:none"});
    ldImpFile.id="ld-import-file";
    var ldImp=El("button",{"class":"btn btn-sm btn-o",style:"margin-left:8px"},"Import CSV");
    ldImp.id="ld-import";
    ldImp.onclick=function(){ldImpFile.click()};
    ldImpFile.onchange=function(){
      var f=ldImpFile.files&&ldImpFile.files[0];
      if(!f)return;
      var label=ldImp.textContent;
      ldImp.disabled=true;ldImp.textContent="Importing\u2026";
      f.text().then(function(text){
        return fetch("/api/v1/leads/import",{method:"POST",
          headers:(T?{"Content-Type":"application/json",Authorization:"Bearer "+T}:{"Content-Type":"application/json"}),
          body:JSON.stringify({csv:text})});
      }).then(function(r){
        return r.text().then(function(t){
          var d={};try{d=JSON.parse(t)}catch(e){}
          if(!r.ok){showMsg((d&&(d.message||d.error))||("Import refused ("+r.status+")"),"me");return}
          showMsg(d.message||"Imported.","ok");
          /* Reload from the SERVER: the import may have added leads to a page this screen is not on,
             and a client-side filter cannot see rows it never fetched. */
          LD_PAGE=1;
          LD();
        });
      }).catch(function(e){showMsg("Import failed: "+((e&&e.message)||e),"me")})
        .then(function(){ldImp.disabled=false;ldImp.textContent=label;ldImpFile.value=""});
    };
    sf.appendChild(ldImp);sf.appendChild(ldImpFile);
    
    var list=$("ld-list");
    if(!a.length){
      /* The empty state must tell the truth about WHY it is empty: a search that matched nothing in a
         workspace full of leads is not "no leads have arrived yet", and clearing the term has to be
         one click (the term now lives on the server query, so nothing on screen would clear it). */
      if(LD_SEARCH){
        list.innerHTML='<div style="color:#64748b;padding:20px;max-width:640px">'
          +'<p style="margin:0 0 10px;color:#334155;font-size:15px"><strong>No leads match &ldquo;'+X(LD_SEARCH)+'&rdquo;.</strong></p>'
          +'<p style="margin:0 0 12px">Searches cover every lead in this workspace, not just the page you were on.</p>'
          +'</div>';
        var clr=El("button",{"class":"btn"},"Show all leads");
        clr.onclick=function(){LD_SEARCH="";LD_PAGE=1;LD();};
        list.firstChild.appendChild(clr);
        return;
      }
      list.innerHTML='<div style="color:#64748b;padding:20px;max-width:640px">'
      +'<p style="margin:0 0 6px;color:#334155;font-size:15px"><strong>No leads have arrived yet.</strong></p>'
      +'<p style="margin:0 0 12px">A lead appears in this table the moment someone submits one of your pages. '
      +'There are two ways to get the first one:</p>'
      +'<p style="margin:0 0 6px"><strong>1. Share a funnel page.</strong> Create one, copy its public link and '
      +'send it to anyone — every submission lands here with the page it came from.</p>'
      +'<p style="margin:0 0 12px"><strong>2. Put a form on your own site.</strong> Paste the snippet from '
      +'Lead Forms into your website; each fill arrives here, stamped with the tag you chose.</p>'
      +'<button class="btn btn-p" onclick="S(\'funnels\')">Build a funnel page</button>'
      +'<button class="btn" onclick="S(\'wtl\')" style="margin-left:8px">Get a lead form</button>'
      +'</div>';return;}
    
    var tbl=El("table");
    /* THE CRM OUTCOME IS ON THE ROW (2026-11-28). `coreswift::record_sync` has written
       `leads.coreswift_sync_status` / `_detail` / `_synced_at` since migration 152 with the note
       "the customer opens the lead, not the app log", and nothing in this console read them: a lead
       the hub refused looked exactly like one it accepted. The column is painted ONLY when some row
       on this page actually carries an outcome, so a workspace that never switched the sync on sees
       the table it has always seen. */
    var anySync=a.some(function(l){return !!(l&&l.coreswift_sync_status);});
    tbl.innerHTML='<tr><th style="width:30px"><input type="checkbox" id="ld-all" title="Select every lead shown"></th><th>Name</th><th>Email</th><th>Phone</th><th>Source</th><th>Owner</th><th>Status</th>'+(anySync?'<th title="Whether this lead reached your CoreSwift CRM">CRM</th>':'')+'<th></th></tr>';
    a.forEach(function(l){
      var tr=El("tr",{"class":"ld-row"});
      var name=(l.first_name||"")+" "+(l.last_name||"");
      if(!name.trim()) name=l.name||"Unnamed";
      var status=l.status||"new";
      /* cron-1030-linkedin — the modal stores the profile URL on the lead; show it on the row so a
         captured profile is one click away instead of buried in the custom-fields list. Only an
         http(s) linkedin.com/in/ URL is turned into a link (anything else is left inert). */
      var liUrl="";
      try{ if(l.custom_fields&&typeof l.custom_fields==="object"){ var liRaw=String(l.custom_fields.LinkedIn||l.custom_fields.linkedin||""); if(/^https?:\/\/([A-Za-z0-9.-]*\.)?linkedin\.com\/in\//i.test(liRaw)) liUrl=liRaw; } }catch(le){}
      // kanban t_adf187f9: colour by the CANONICAL space only. This branch used to compare against
      // "Closed Won" / "Closed Lost" (pipeline spellings) and "inactive" (a TENANT lifecycle value)
      // — none of the three can occur in `leads.status`, so the whole branch was dead, and
      // `converted` — the fifth canonical value — was missing from the "positive" arm entirely,
      // which rendered a converted lead with the neutral badge.
      var sc="#dbeafe"; var sc2="#1e40af";
      if(status==="qualified"||status==="converted"){sc="#dcfce7";sc2="#166534";}
      else if(status==="lost"){sc="#fee2e2";sc2="#991b1b";}
      
      var crm="";
      if(anySync){
        var cs=String(l.coreswift_sync_status||"");
        var why=String(l.coreswift_sync_detail||"");
        if(cs==="pushed") crm='<span class="badge" style="background:#dcfce7;color:#166534" title="Sent to CoreSwift'+(l.coreswift_synced_at?' on '+X(TSFMT(l.coreswift_synced_at,1)):'')+'">sent</span>';
        else if(cs==="failed") crm='<span class="badge" style="background:#fee2e2;color:#991b1b;cursor:help" title="'+X(why||"CoreSwift refused this lead")+'">not sent</span>';
        else if(cs==="skipped") crm='<span class="badge" style="background:#f1f5f9;color:#475569;cursor:help" title="'+X(why||"nothing to identify this lead")+'">skipped</span>';
        else crm='<span style="color:#94a3b8;font-size:11px">\u2014</span>';
      }
      tr.setAttribute("data-search",(name+" "+l.email+" "+l.phone+" "+status+" "+l.source).toLowerCase());
      tr.setAttribute("data-status",status);
      tr.innerHTML='<td><input type="checkbox" class="ld-sel" value="'+X(l.id)+'"></td>'
        +'<td><strong>'+X(name)+'</strong>'+ (l.company?'<br><span style="font-size:10px;color:#94a3b8">'+X(l.company)+'</span>':'')+(liUrl?' <a href="'+X(liUrl)+'" target="_blank" rel="noopener noreferrer" title="LinkedIn profile" style="font-size:10px;color:#0a66c2;font-weight:700;text-decoration:none">in</a>':'') +'</td><td>'+X(l.email||"-")+'</td><td>'+X(l.phone||"-")+'</td><td><span class="ld-src" data-slug="'+X(((l.custom_fields&&typeof l.custom_fields==="object"&&l.custom_fields.funnel_slug)||""))+'">'+X(srcLabel(l.source))+'</span></td><td><span class="ld-own" data-uid="'+X(l.assigned_to?String(l.assigned_to):"")+'" title="'+X(l.assigned_to?"Lead owner":"No owner yet — open Edit to hand this lead to a teammate")+'">'+(l.assigned_to?"…":"—")+'</span></td><td><span class="badge" style="background:'+sc+';color:'+sc2+';cursor:pointer" onclick="LDC(\''+l.id+'\',\''+X(status)+'\')">'+X(status)+'</span></td>'+(anySync?'<td>'+crm+'</td>':'')+'<td><button class="btn btn-sm" onclick="LDV(\''+l.id+'\')">View</button> <button class="btn btn-sm" onclick="MFL(\''+l.id+'\')">Edit</button></td>';
      tbl.appendChild(tr);
    });
    list.appendChild(tbl);
    /* Pager. Before this, page 1 was the only page that existed for the customer: rows 21+ (or 51+)
       were in the database, counted in the header, and unreachable from the console. */
    var pages=Math.max(1,Math.ceil(total/LD_PER));
    if(pages>1){
      var first=(LD_PAGE-1)*LD_PER+1, last=(LD_PAGE-1)*LD_PER+a.length;
      var pg=El("div",{style:"display:flex;gap:8px;align-items:center;margin-top:12px;font-size:12px;color:#64748b;flex-wrap:wrap"});
      var prev=El("button",{"class":"btn btn-sm btn-o"},"\u2039 Previous");
      prev.disabled=(LD_PAGE<=1);
      prev.onclick=function(){ if(LD_PAGE>1) LD_go(LD_PAGE-1); };
      var next=El("button",{"class":"btn btn-sm btn-o"},"Next \u203a");
      next.disabled=(LD_PAGE>=pages);
      next.onclick=function(){ if(LD_PAGE<pages) LD_go(LD_PAGE+1); };
      pg.appendChild(prev);
      pg.appendChild(El("span",{},"Showing "+first+"\u2013"+last+" of "+total+" leads \u00b7 page "+LD_PAGE+" of "+pages));
      pg.appendChild(next);
      list.appendChild(pg);
    }
    ldWireSelect();
    fnLabelSources();
    owFill();
  });
}
/* cron-1030 — the Owner column above holds the lead's `assigned_to` uuid, which means nothing to a
   human, so the name is resolved from the workspace's OWN people (GET /api/v1/team/members, the same
   customer-scoped list the modal's picker fills from — never an admin route). The map is fetched once
   per page load and reused; a failed fetch leaves the dash in place instead of inventing a name. */
var __owMap=null;
function owNames(cb){
  if(__owMap) return cb(__owMap);
  api("/api/v1/team/members").then(function(r){
    var m={}; ((r&&r.members)||[]).forEach(function(x){ m[x.id]=x.name||x.email||x.id; });
    __owMap=m; cb(m);
  }).catch(function(){ __owMap={}; cb({}); });
}
function owFill(){
  var spans=document.querySelectorAll(".ld-own");
  if(!spans.length) return;
  owNames(function(m){
    Array.prototype.forEach.call(spans,function(s){
      var u=s.getAttribute("data-uid")||"";
      if(!u){ s.textContent="—"; s.style.color="#94a3b8"; return; }
      s.textContent=m[u]||"(not an active teammate)";
      if(!m[u]) s.style.color="#94a3b8";
    });
  });
}
/* kanban 2026-10-19 — a lead captured on a funnel records WHICH page in `custom_fields.funnel_slug`
   (funnel_handler.rs::submit_funnel_lead writes it), but this list printed the bare source word
   "funnel", so a workspace with several funnels could not tell which page produced a lead. The
   slug is shown immediately (readable without a call); this pass upgrades it to the funnel's own
   name once the (small) funnel list arrives, and adds that name to the row's search text. */
var FN_NAMES={};
function fnName(slug,cb){
  if(!slug) return;
  if(FN_NAMES[slug]){ cb(FN_NAMES[slug]); return; }
  api("/api/v1/funnels").then(function(fd){
    (Array.isArray(fd)?fd:((fd&&fd.data)||[])).forEach(function(f){
      if(f&&f.slug) FN_NAMES[f.slug]=f.name||f.slug;
    });
    cb(FN_NAMES[slug]||String(slug).replace(/-/g," "));
  }).catch(function(){ cb(String(slug).replace(/-/g," ")); });
}
function fnLabelSources(){
  var els=[].slice.call(document.querySelectorAll(".ld-src[data-slug]")).filter(function(e){
    return !!e.getAttribute("data-slug");
  });
  if(!els.length) return;
  api("/api/v1/funnels").then(function(fd){
    var m={};
    (Array.isArray(fd)?fd:((fd&&fd.data)||[])).forEach(function(f){
      if(f&&f.slug) m[f.slug]=f.name||f.slug;
    });
    Object.keys(m).forEach(function(k){ FN_NAMES[k]=m[k]; });
    els.forEach(function(e){
      var s=e.getAttribute("data-slug"); if(!s) return;
      var nm=m[s]||s.replace(/-/g," ");
      e.textContent="Funnel \u00b7 "+nm;
      e.setAttribute("title","Captured on the funnel \u201c"+nm+"\u201d");
      var tr=e.closest?e.closest("tr"):null;
      if(tr){
        var ds=tr.getAttribute("data-search")||"";
        tr.setAttribute("data-search",ds+" funnel "+String(nm).toLowerCase());
      }
    });
  }).catch(function(){});
}

/* kanban cron 2026-10-24 — multi-select delete for the tenant's OWN leads.
   The write path is the route that already existed and was never called from a browser:
   `POST /api/v1/bulk/leads` {ids:[uuid]} -> bulk_handler::bulk_delete_leads, which deletes
   `WHERE id=$1 AND tenant_id=$2` per id, so it can only ever remove this workspace's rows and
   reports `deleted` as the count it actually removed. The confirm names the number, because
   there is no undo. */
function ldWireSelect(){
  var all=$("ld-all"), btn=$("ld-del");
  function ticked(){
    return [].slice.call(document.querySelectorAll(".ld-sel")).filter(function(c){return c.checked;});
  }
  function visibleRows(){
    return [].slice.call(document.querySelectorAll(".ld-row")).filter(function(r){return r.style.display!=="none";});
  }
  function sync(){
    var k=ticked().length;
    if(btn){btn.disabled=!k;btn.textContent=k?("Delete selected ("+k+")"):"Delete selected";}
    if(all){
      var boxes=visibleRows().map(function(r){return r.querySelector(".ld-sel");}).filter(Boolean);
      all.checked=boxes.length>0&&boxes.every(function(c){return c.checked;});
    }
  }
  if(all){
    all.onchange=function(){
      var on=all.checked;
      visibleRows().forEach(function(r){var c=r.querySelector(".ld-sel");if(c)c.checked=on;});
      sync();
    };
  }
  [].slice.call(document.querySelectorAll(".ld-sel")).forEach(function(c){c.onchange=sync;});
  if(btn){
    btn.onclick=function(){
      var ids=ticked().map(function(c){return c.value;});
      if(!ids.length)return;
      if(!window.confirm("Delete "+ids.length+" lead"+(ids.length>1?"s":"")+"? This cannot be undone."))return;
      btn.disabled=true; btn.textContent="Deleting\u2026";
      api("/api/v1/bulk/leads",{method:"POST",body:JSON.stringify({ids:ids})}).then(function(d){
        showMsg((d&&d.message)||(ids.length+" leads deleted"),"ok");
        S("leads");
      }).catch(function(e){
        showMsg("Could not delete: "+((e&&e.message)||"unknown error"),"me");
        sync();
      });
    };
  }
  sync();
}

function LDf(q){
  var s=document.querySelector("#ld-filters input"); if(!s) return;
  var sq=s.value.toLowerCase();
  var af=document.querySelector(".badge[data-ld-filter].active")||null;
  document.querySelectorAll(".ld-row").forEach(function(r){
    var ds=r.getAttribute("data-search")||"";
    var st=r.getAttribute("data-status");
    var match=true;
    if(af&&st!==af.getAttribute("data-ld-filter")) match=false;
    else if(sq&&ds.indexOf(sq)<0) match=false;
    r.style.display=match?"":"none";
  });
  // a row the filter just hid must not stay ticked: the bulk delete acts on every ticked box,
  // including one the operator can no longer see.
  if(typeof ldWireSelect==="function"){ldWireSelect();}
}
/* kanban t_adf187f9 — THE CANONICAL LEAD-STATUS SPACE, DECIDED 2026-09-25. This is the ONE place
   that names a lead-status value; every other reader/writer goes through it or stores what it says.

   Decision: `leads.status` is its OWN five-value lowercase lifecycle — new, contacted, qualified,
   converted, lost. It is NOT the tenant's configured pipeline. The pipeline is
   `tenant_settings.lead_stages` (Title-case, tenant-editable on the Lead Stages screen) and it
   belongs to a DIFFERENT column: `leads.stage` (VARCHAR(100) DEFAULT 'New'), which the app already
   reads as the pipeline — GET /api/v1/dashboard/stats groups leads_by_stage on it and counts
   stage='Closed Won' for the conversion rate, and POST /api/v1/leads/:id/stage / the affiliate
   `to_stage` webhook write it. Two columns cannot both be the pipeline: the leads badge would read
   `status` while the dashboard summed `stage`, and they would drift on the first save.

   `window._ld_stages` is GONE on purpose (t_2f2c184b left it as a "tenant pipeline override" hook;
   it was read here and never assigned anywhere). The only list it could ever hold is
   `lead_stages` — the pipeline — and wiring it here would write pipeline values into the status
   column, which is the failure t_2f2c184b measured live ("Qualified" landing in the lowercase
   column once the route existed).

   This list is a UI convenience, not a tenant-editable vocabulary: there is no tenant_settings key
   for statuses, and the API deliberately does not enforce it (`PUT /api/v1/leads/:id/status` is
   free text, 1..50 chars — a second copy of this list in Rust would be a new drift). So the clause
   below stays: a value stored by ANY path must remain representable in the control that edits it. */
var LD_STATUS_DEFAULT=["new","contacted","qualified","converted","lost"];
function ldStatuses(cur){
  var s=LD_STATUS_DEFAULT.slice();
  // the row's own value must be REPRESENTABLE in the control that edits it (t_382c37c0): when no
  // option matches, the browser falls back to the FIRST one, so a save without touching the field
  // would rewrite the status.
  if(cur&&s.indexOf(cur)<0) s=s.concat([cur]);
  return s;
}
function LDC(id,currentStatus){
  var stages=ldStatuses(currentStatus);
  var st=El("select",{style:"width:100%;padding:6px"});
  stages.forEach(function(s){st.appendChild(El("option",{value:s,selected:s===currentStatus?"selected":null},s));});
  O("Change Status",function(){
    $("mb").innerHTML=""; 
    var d=El("div");
    d.appendChild(El("label",{style:"font-size:12px"},"New Status:"));
    d.appendChild(st); $("mb").appendChild(d);
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){
      // kanban t_2f2c184b: this path had no route (empty-bodied 404). It is routed now, as a
      // STATUS-ONLY write — deliberately not `PUT /leads/:id`, which rewrites 15 columns from one
      // field and used to NULL `leads.tags` when the body omitted them.
      api("/api/v1/leads/"+id+"/status",{method:"PUT",body:JSON.stringify({status:st.value})}).then(function(){C();S("leads")}).catch(function(e){showMsg(e.message||"Failed","me")});
    }},"Save"));
  });
}
function LDV(id){
  /* BY ID, not by scanning the loaded list (2026-11-27). This used to re-fetch `GET /api/v1/leads` —
     page 1 only, 20 rows — and search it in the browser, so "View" on any lead past the first page
     answered "Lead not found" about a lead the customer was looking at. The detail route is
     tenant-scoped (`WHERE id = $1 AND tenant_id = $2`) and always answers the one row asked for. */
  api("/api/v1/leads/"+encodeURIComponent(id)).then(function(d){
    var l=(d&&d.lead)?d.lead:((d&&d.data)?d.data:d);
    if(!l||!l.id){showMsg("Lead not found","me");return;}
    O("Lead Detail",function(){
      $("mb").innerHTML="";
      var info=El("div",{style:"display:grid;grid-template-columns:1fr 1fr;gap:8px"});
      var fields=["first_name","last_name","name","email","phone","company","status","stage","source","notes","created_at"];
      var labels=["First Name","Last Name","Full Name","Email","Phone","Company","Status","Stage","Source","Notes","Created"];
      fields.forEach(function(k,i){
        var v=l[k]; if(v===null||v===undefined) v="-";
        if(k==="created_at"&&v!=="-") v=TSFMT(v,1);
        info.appendChild(El("div",{},[El("span",{style:"font-size:10px;color:#64748b;display:block"},labels[i]),El("span",{style:"font-size:13px;font-weight:500"},String(v))]));
      });
      // The lead's own detail names the page it was captured on, not just the word "funnel":
      // `custom_fields.funnel_slug` is written by submit_funnel_lead and the name is read from the
      // same small funnel list the Leads table uses (fnName).
      var cf=(l.custom_fields&&typeof l.custom_fields==="object")?l.custom_fields:{};
      if(l.source==="funnel"&&cf.funnel_slug){
        var fnVal=El("span",{style:"font-size:13px;font-weight:500"},String(cf.funnel_slug).replace(/-/g," "));
        info.appendChild(El("div",{},[El("span",{style:"font-size:10px;color:#64748b;display:block"},"Funnel"),fnVal]));
        fnName(String(cf.funnel_slug),function(nm){fnVal.textContent=nm;});
      }
      /* Same fields as the list's CRM badge, spelled out: the outcome, the hub's own words when it
         refused, and when it last succeeded. Absent (sync never switched on) paints nothing. */
      if(l.coreswift_sync_status){
        var cs2=String(l.coreswift_sync_status);
        var why2=String(l.coreswift_sync_detail||"");
        var crmTxt=cs2==="pushed"
          ? ("Sent to CoreSwift"+(l.coreswift_synced_at?" on "+TSFMT(l.coreswift_synced_at,1):""))
          : cs2==="skipped"
            ? ("Not sent \u2014 "+(why2||"nothing to identify this lead"))
            : ("Not sent \u2014 "+(why2||"CoreSwift refused it"));
        info.appendChild(El("div",{style:"grid-column:1/-1;margin-top:4px"},[
          El("span",{style:"font-size:10px;color:#64748b;display:block"},"CoreSwift CRM"),
          El("span",{style:"font-size:13px;font-weight:600;color:"+(cs2==="pushed"?"#166534":"#991b1b")},crmTxt)
        ]));
      }
      $("mb").appendChild(info);
      $("mf").appendChild(El("button",{"class":"btn",onclick:C},"Close"));
    });
  }).catch(function(e){ showMsg((e&&e.message)||"That lead could not be opened.","me"); });
}
/* kanban t_382c37c0: this entry point used to be called `MF` — the SAME global name as the card
   editor's field builder (`function MF(label,id,value,placeholder,type)` further down, line ~1150).
   A later `function` declaration wins at parse time, so the leads screen's "+ Add Lead" and every
   row's "Edit" button were calling the FIELD BUILDER and did nothing at all (measured: clicking Edit
   produced no request and no modal). Renamed to MFL; the card editor keeps MF. */
function MFL(id){
  if(id) api("/api/v1/leads/"+id).then(function(l){RF(id,l)});
  else RF(null,{});
}
function RF(id,l){
  O(id?"Edit Lead":"Add Lead", function(){
    var cs=l.custom_fields&&typeof l.custom_fields==="object"?l.custom_fields:{};
    var mb=$("mb");
    var fn=El("input",{id:"fn",value:l.name||""});
    var fe=El("input",{id:"fe",value:l.email||""});
    var fp=El("input",{id:"fp",value:l.phone||""});
    var fw=El("input",{id:"fw",value:l.website||""});
    var fs=El("input",{id:"fs",value:l.source||""});
    var fst=El("select",{id:"fst"});
    // kanban t_382c37c0: this one line had both halves of the defect. `selected: cond?"selected":null`
    // wrote the literal "null" on the other options, which is a PRESENT attribute, so every option was
    // selected and the browser kept the LAST one — every lead opened as "lost" and a save without
    // touching Status rewrote the lead's stage. `El()` now skips null attributes, and a stored status
    // outside this list (the quick-change control can write one) is offered rather than falling
    // through to the first option.
    // kanban t_2f2c184b: the list itself is now the shared `ldStatuses()`, so the Edit modal and the
    // row badge write the same values instead of two different spaces.
    var sts=ldStatuses(l.status);
    sts.forEach(function(s){
      fst.appendChild(El("option",{value:s,selected:l.status===s?"selected":null},s));
    });
    /* cron-1030 — WHO WORKS THIS LEAD. `POST /api/v1/leads/:id/assign` has been in the router since
       the leads table did, and its picker list (`GET /api/v1/team/members`, whose handler doc says it
       exists "for the lead owner picker") had NO caller on any served page. So `leads.assigned_to` was
       a column only an API client could write: the workspace could not hand a lead to a teammate from
       its own console at all. The select is filled from the workspace's own people (scoped from the
       credential, active logins only) and the save writes it through the ASSIGN route, not through
       PUT /leads/:id — that path takes any uuid without checking the person belongs to this tenant. */
    var fow=El("select",{id:"fow"});
    fow.appendChild(El("option",{value:""},"Unassigned"));
    var owCur=l.assigned_to?String(l.assigned_to):"";
    fow.setAttribute("data-orig",owCur);
    var owNote=El("span",{style:"font-size:11px;color:#64748b;display:block;margin-top:3px"},"");
    var fnt=El("textarea",{id:"fnt",rows:"3"});
    fnt.textContent=l.notes||"";

    function addRow(k,v){
      var r=El("div",{"class":"cfr"});
      r.appendChild(El("input",{"class":"cfk",value:k||"",placeholder:"Name"}));
      r.appendChild(El("input",{"class":"cfv",value:String(v||""),placeholder:"Value"}));
      r.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){r.remove()}},"X"));
      return r;
    }
    var cfl=El("div",{id:"cfl"});
    Object.keys(cs).forEach(function(k){cfl.appendChild(addRow(k,cs[k]));});
    var addCFBtn=El("button",{"class":"btn btn-sm btn-o",style:"margin-top:4px",onclick:function(){cfl.appendChild(addRow("",""));}},"+ Add Field");

    mb.appendChild(ff("Name",fn));
    mb.appendChild(ff("Email",fe));
    mb.appendChild(ff("Phone",fp));
    mb.appendChild(ff("Website",fw));
    mb.appendChild(ff("Source",fs));
    mb.appendChild(ff("Owner",fow));
    mb.appendChild(owNote);
    api("/api/v1/team/members").then(function(r){
      var list=(r&&r.members)||[];
      list.forEach(function(m){
        fow.appendChild(El("option",{value:m.id,selected:m.id===owCur?"selected":null},
          (m.name||m.email||m.id)+" ("+teamRoleWord(m)+")"));
      });
      /* A lead can be owned by somebody who has since been disabled: `team_members` lists ACTIVE
         logins only (correctly — an owner picker should not offer a login that cannot sign in), so
         the stored owner is added back as a named option instead of the select silently showing
         "Unassigned" for a lead that does have an owner. */
      if(owCur && !list.some(function(m){return m.id===owCur;}))
        fow.appendChild(El("option",{value:owCur,selected:"selected"},"(former teammate — no longer active)"));
      owNote.textContent = list.length>1
        ? "Only active logins are offered. Changing this and pressing Save hands the lead over."
        : "This workspace has one active login, so there is nobody else to hand a lead to yet.";
    }).catch(function(){
      owNote.textContent="The teammate list could not be loaded, so the owner is left exactly as it is.";
      fow.disabled=true;
    });
    /* cron-1030-linkedin — POST /api/v1/leads/linkedin-lookup had NO caller on any SERVED page
       (only the mobile client documents it), so the one thing a person re-types for every lead was
       never captured here. This row takes the profile URL, asks that route for the name it can derive
       from the URL, and stores the URL itself as a custom field so a profile is never lost even when
       no name comes back. The route is honest about its limits: this install has no enrichment
       provider, so only a name can be derived — it never invents an email or a company. */
    var fli=El("input",{id:"fli",value:(cs["LinkedIn"]||""),placeholder:"https://linkedin.com/in/..."});
    var lif=El("button",{"class":"btn btn-sm btn-o",type:"button",style:"margin-top:4px"},"Use name from LinkedIn");
    var limsg=El("span",{style:"font-size:11px;color:#64748b;margin-left:8px"});
    lif.onclick=function(){
      var lu=(fli.value||"").trim();
      limsg.style.color="#64748b"; limsg.textContent="";
      if(!lu){limsg.style.color="#b91c1c";limsg.textContent="Paste the profile URL first.";return;}
      limsg.textContent="Reading the profile URL\u2026";
      fetch("/api/v1/leads/linkedin-lookup",{method:"POST",headers:{"Content-Type":"application/json","Authorization":"Bearer "+T},body:JSON.stringify({url:lu})})
        .then(function(r){return r.json().catch(function(){return {};}).then(function(d){return {ok:r.ok,status:r.status,d:d};});})
        .then(function(res){
          var d=res.d||{};
          if(!res.ok){limsg.style.color="#b91c1c";limsg.textContent=(d&&(d.message||(typeof d.error==="string"?d.error:"")))||("Lookup failed ("+res.status+").");return;}
          var nm=((d&&(d.name||d.full_name))||"").trim();
          if(nm && !(fn.value||"").trim()){fn.value=nm;}
          var have=false;
          document.querySelectorAll("#cfl .cfk").forEach(function(k){if((k.value||"").toLowerCase()==="linkedin")have=true;});
          if(!have){cfl.appendChild(addRow("LinkedIn",lu));}
          limsg.style.color=nm?"#16a34a":"#92400e";
          limsg.textContent=nm?("Filled the name as \u201c"+nm+"\u201d \u2014 check it before saving."):"Saved the URL on the lead. This install has no enrichment provider, so the name has to be typed by hand.";
        })
        .catch(function(e){limsg.style.color="#b91c1c";limsg.textContent="Lookup failed: "+((e&&e.message)||e);});
    };
    mb.appendChild(El("div",{},[El("label",{style:"font-size:12px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"LinkedIn profile"),fli,lif,limsg]));
    mb.appendChild(ff("Status",fst));
    mb.appendChild(ff("Notes",fnt));
    // Tag assignment
    // kanban t_d4ce013c: show what the lead ALREADY carries, above the picker. The picker only
    // ASSIGNS (its save posts the newly toggled chips as `tag_ids` and the write path MERGES), so a
    // stored tag is NOT pre-toggled inside the picker: a pre-toggled chip would offer a remove the
    // picker's own save cannot express.
    // kanban t_769b93ba: a stored tag now carries its OWN "x" (TGCR below) which calls the tags
    // route with {"remove":[name]} — the same single writer of `leads.tags`, which also retracts the
    // pending affiliate_commissions row a product-linked tag produced. Before this a mis-tag could
    // not be undone in-app at all, so it stayed a mis-attribution too.
    // The line is rendered even when the lead has NO tags, so the element's absence can never be
    // read as "the modal cannot show tags" (the t_d4ce013c defect).
    if(id){ mb.appendChild(El("div",{id:"tg-current",style:"font-size:11px;color:#64748b;margin-bottom:6px"})); TGCR(id,l.tags||[]);
      mb.appendChild(El("div",{id:"tg-prov",style:"font-size:11px;color:#475569;margin:0 0 8px 0;line-height:1.5"})); TGPV(id); }
    mb.appendChild(El("div",{},[El("label",{style:"font-size:12px;font-weight:600;color:#475569;display:block;margin-bottom:6px"},"Assign Tags"),El("div",{id:"tg-select",style:"display:flex;flex-wrap:wrap;gap:4px;max-height:120px;overflow-y:auto;padding:6px;border:1px solid #e2e8f0;border-radius:6px;min-height:36px"},El("span",{style:"color:#94a3b8;font-size:11px"},"Loading tags..."))]));
    api("/api/v1/tags").then(function(td){var all=Array.isArray(td)?td:(td&&td.data?td.data:[]);$("tg-select").innerHTML="";if(!all.length)$("tg-select").innerHTML='<span style="color:#94a3b8;font-size:11px">No tags available</span>';all.forEach(function(t){var tg=El("span",{style:"padding:3px 8px;border-radius:100px;font-size:10px;margin:2px;background:"+X(t.color||"#4f46e5")+"20;color:"+X(t.color||"#4f46e5")+";border:1px solid "+X(t.color||"#4f46e5")+"40;cursor:pointer;user-select:none",onclick:function(){tg.classList.toggle("ts");if(tg.classList.contains("ts")){tg.style.background=t.color||"#4f46e5";tg.style.color="#fff";tg.setAttribute("data-tid",t.id)}else{tg.style.background=(t.color||"#4f46e5")+"20";tg.style.color=t.color||"#4f46e5";tg.removeAttribute("data-tid")}}},t.name);$("tg-select").appendChild(tg)});});
    // Custom fields + Add button
    mb.appendChild(El("div",{style:"margin-top:12px"},[
      El("label",{style:"font-size:12px;font-weight:600;color:#475569;margin-bottom:8px;display:block"},"Custom Fields"),
      cfl, addCFBtn
    ]));

    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){SL(id)}},(id?"Save":"Create")));
  });
}
function SL(id){
  var d={name:$("fn").value, email:$("fe").value, phone:$("fp").value, website:$("fw").value, source:$("fs").value, status:$("fst").value, notes:$("fnt").value};
  var tids=[]; document.querySelectorAll(".ts[data-tid]").forEach(function(el){tids.push(el.getAttribute("data-tid"))});
  if(tids.length) d.tag_ids=tids;
  var cs={};
  var el=$("cfl")||document.createElement("div");
  el.querySelectorAll(".cfr").forEach(function(r){
    var k=r.querySelector(".cfk"), v=r.querySelector(".cfv");
    if(k&&v&&k.value.trim()) cs[k.value.trim()]=v.value;
  });
  d.custom_fields=cs;
  var m=id?"PUT":"POST", u=id?"/api/v1/leads/"+id:"/api/v1/leads";
  /* The owner is read BEFORE the request, and written through its OWN route after the lead exists:
     `POST /api/v1/leads/:id/assign` is the only writer that checks the person really is in this
     workspace (the PUT above takes any uuid it is handed). A new lead has no id until the create
     answers one, so the assign follows the save instead of riding inside it. */
  var fowEl=$("fow");
  var wantOwner=fowEl?String(fowEl.value||""):"";
  var origOwner=fowEl?String(fowEl.getAttribute("data-orig")||""):"";
  showMsg("Saving...","mi");
  api(u,{method:m,body:JSON.stringify(d)}).then(function(r){
    var prov=(r&&r.provisioning)||[];
    var lid=(r&&(r.lead_id||r.id))||id;
    var handled=function(){
      if(prov.length){ TGSV(lid,prov); } else { C(); S("leads"); }
    };
    if(!lid || wantOwner===origOwner) return handled();
    return api("/api/v1/leads/"+lid+"/assign",{method:"POST",body:JSON.stringify({assigned_to: wantOwner||null})})
      .then(function(ar){
        var nm="";
        if(wantOwner&&fowEl){ var opt=fowEl.options[fowEl.selectedIndex]; nm=opt?String(opt.textContent||""):""; }
        showMsg(nm?("Saved. Now owned by "+nm+"."):"Saved. This lead is unassigned.","ms");
        handled();
      })
      .catch(function(e){
        /* The lead IS saved; only the hand-over failed, and saying "Save failed" would be a lie that
           sends the operator back to retype everything. */
        showMsg("The lead was saved, but the owner was not set: "+(e.message||"the assignment was refused"),"me");
      });
  }).catch(function(e){showMsg(e.message||"Save failed","me")});
}
/* ─── the lead modal's stored-tag line: SHOW + REMOVE (kanban t_769b93ba) ─────────────────────────
   TGCR renders the lead's stored tags, each with its own "x". TGRX posts {"remove":[<name>]} to
   POST /api/v1/leads/:id/tags — the ONE writer of `leads.tags` (apply_lead_tags) — which takes the
   name off the lead, writes the tag_change_log row and REVERSES (never deletes) the pending
   affiliate_commissions row a product-linked tag produced. The route returns the lead's resulting
   tag list, so the line re-renders from the server's answer rather than from what we hoped.
   The confirm is deliberate: removing a product-linked tag retracts money that was attributed. */
/* What the tag→free-account flow DID for this lead (backend: GET /api/v1/leads/:id/provisioning).
   POST /leads/:id/tags and the modal's own Save both answer success whether the sibling app minted
   a workspace, refused the address or could not be reached — the outcome only exists as a
   provisioning_log row — so the modal has to say it. Measured 2026-10-28: a tag answered "Tags
   updated" while WorkflowSwift minted an account, and a second lead was refused as
   placeholder_email, both invisible in the console. */
function TGPV(lid){
  var host=$("tg-prov"); if(!host||!lid) return;
  api("/api/v1/leads/"+lid+"/provisioning").then(function(r){
    var n=(r&&r.count)||0; if(!n){ host.innerHTML=""; return; }
    var s=(r&&r.sentences)||[];
    host.innerHTML="";
    host.appendChild(El("span",{style:"font-weight:600;color:#3730a3"},"Free software accounts: "));
    host.appendChild(El("span",null,s.length?s.join(" "):(n+" attempt(s) recorded — see the provisioning log.")));
  }).catch(function(){ /* no history is the normal case for most leads: stay silent */ });
}
/* The same sentence, in the SAVE's own answer, when the save just provisioned something. The lead
   IS saved at this point, so the modal stops on what happened instead of closing on "Saved". */
function TGSV(lid,sentences){
  var host=$("tg-prov");
  if(!host){ C(); S("leads"); return; }
  host.innerHTML="";
  host.appendChild(El("div",{style:"font-weight:700;color:#166534;margin-bottom:3px"},"Saved."));
  host.appendChild(El("div",null,sentences.join(" ")));
  host.appendChild(El("div",{style:"margin-top:8px"},El("button",{"class":"btn btn-sm",onclick:function(){C();S("leads");}},"Done")));
}
function TGCR(lid,tags){
  var host=$("tg-current"); if(!host) return;
  host.innerHTML="";
  host.appendChild(El("span",null,"Current tags: "));
  if(!(tags||[]).length){ host.appendChild(El("span",{style:"color:#94a3b8"},"none")); return; }
  (tags||[]).forEach(function(t){
    var chip=El("span",{style:"display:inline-block;margin-right:4px;padding:1px 7px;border-radius:100px;background:#e0e7ff;color:#3730a3;font-size:10px"},X(String(t)));
    chip.appendChild(El("span",{"class":"tg-rm",title:"Remove this tag from the lead",style:"margin-left:5px;cursor:pointer;font-weight:700;color:#b91c1c",onclick:function(){TGRX(lid,String(t))}},"\u00d7"));
    host.appendChild(chip);
  });
}
function TGRX(lid,name){
  if(!confirm('Remove tag "'+name+'" from this lead?')) return;
  showMsg("Removing tag...","mi");
  api("/api/v1/leads/"+lid+"/tags",{method:"POST",body:JSON.stringify({remove:[name],triggered_by:"lead_modal_remove"})})
    .then(function(r){ TGCR(lid,(r&&r.tags)||[]); showMsg('Tag "'+name+'" removed',"mi"); })
    .catch(function(e){ showMsg(e.message||"Remove failed","me"); });
}
function DL(id){if(confirm("Delete lead?")) api("/api/v1/leads/"+id,{method:"DELETE"}).then(function(){S("leads")});}
/* kanban: the CUSTOM TAGS table's Del button called DT(id), a function that exists NOWHERE in
   this file, so the click threw `ReferenceError: DT is not defined` and the tag was never
   deleted (measured live in Chromium). Mirrors DL/WD above and the System Tags screen's own
   inline delete: confirm, DELETE the tag, re-render My Tags. */

/* === LEAD FORMS (web-to-lead) — cron 2026-10-26 ================================================
   The whole route family was live and tenant-scoped with NO screen in either console:
     GET/POST /api/v1/web-to-lead/configs, PUT/DELETE /api/v1/web-to-lead/configs/:id,
     GET /api/v1/web-to-lead/configs/:id/embed, and the PUBLIC POST /api/v1/web-to-lead.
   The dashboard already advertises the plan's "Forms 0 / 1" allowance, so the product was
   charging for a feature a customer could not reach. A backend route with no UI is a defect —
   and this one carries the affiliate programme: the public_key inside the snippet is what stamps
   the form's tag on every lead it captures, and that tag is what credits the affiliate.
   `fields` / `form_title` live in the config's field_mapping jsonb; `tag_ids` is a uuid array. */
var WTL=[], WTLTAGS=null;
/* The tag a form stamps, in words. Falls back to a short id rather than "No tag", because a form
   that HAS a tag must never look unbranded. */
function tagLabel(id){
  if(!id)return "\u2014";
  var hit=(WTLTAGS||[]).filter(function(t){return String(t.id)===String(id);})[0];
  return hit?String(hit.name||""):("tag "+String(id).slice(0,8));
}
/* SUPPORT (cron 2026-11-06) — the workspace asks the team for help and reads the answer.
   Routes: GET|POST /api/v1/support-requests (tenant-scoped in the handler, never from the body).
   The row IS the record: the answer is written on the request the customer filed, so reload shows it. */
function LWTL(){
  api("/api/v1/web-to-lead/configs").then(function(d){
    var a=Array.isArray(d)?d:((d&&d.data)?d.data:[]);
    WTL=a;
    $("ct").innerHTML='<div class="cc"><h3>Lead Forms ('+a.length+') <span id="wtl-add"></span></h3>'
      +'<p style="color:#64748b;font-size:13px;margin-bottom:10px">A lead form is a small form you paste onto <strong>your own website</strong>. Every visitor who fills it in arrives in <strong>Leads</strong>, stamped with the tag you choose here &mdash; that tag is also what credits the affiliate whose form it is. Choose <strong>Reader</strong> instead of a form to read a form already on your page (its email / name / phone fields are detected automatically). Press <strong>Get code</strong> for the snippet to paste.</p>'
      +'<div id="wtl-list"></div></div>';
    $("wtl-add").appendChild(El("button",{"class":"btn btn-sm",onclick:function(){MWTL(null)}},"+ New form"));
    api("/api/v1/tags").then(function(t){
      WTLTAGS=Array.isArray(t)?t:((t&&t.data)?t.data:[]);
      Array.prototype.forEach.call(document.querySelectorAll("[data-wtltag]"),function(td){
        td.textContent=tagLabel(td.getAttribute("data-wtltag"));
      });
    }).catch(function(){WTLTAGS=[];});
    var list=$("wtl-list");
    if(!a.length){list.innerHTML='<p style="color:#64748b;padding:20px;text-align:center">No lead forms yet &mdash; press <strong>+ New form</strong> to build your first one.</p>';return;}
    var tbl=El("table");
    tbl.innerHTML='<tr><th>Name</th><th>Form title</th><th>Fields</th><th>Tag</th><th>Status</th><th>Created</th><th></th></tr>';
    a.forEach(function(f){
      var fs=(Array.isArray(f.fields)&&f.fields.length)?f.fields.join(", "):"name, email";
      /* The tag IS the attribution (David: a lead from this form is permanently assigned to the
         affiliate whose form it is), so the screen has to name it. The name arrives with
         /api/v1/tags a moment later, hence data-wtltag + the repaint below. */
      var tid=(Array.isArray(f.tag_ids)&&f.tag_ids.length)?String(f.tag_ids[0]):"";
      var tr=El("tr");
      tr.innerHTML='<td><strong>'+X(f.name||"-")+'</strong> <span style="color:#94a3b8;font-size:11px">'+(f.mode==="reader"?"reader":"form")+'</span></td><td>'+X(f.form_title||"-")+'</td><td>'+X(fs)+'</td>'
        +'<td data-wtltag="'+X(tid)+'">'+X(tagLabel(tid))+'</td>'
        +'<td><span class="badge '+(f.is_active===false?"br":"bg")+'">'+(f.is_active===false?"Off":"Live")+'</span></td>'
        +'<td>'+(f.created_at?TSFMT(f.created_at,0):"-")+'</td><td style="white-space:nowrap"></td>';
      var td=tr.querySelectorAll("td")[6];
      /* Edit was written (MWTL) and never wired to a row: the only buttons were Get code and Del, so
         an operator could not rebind the tag or set the thank-you text on a form that already
         existed — measured in the browser 2026-10-26. */
      /* Stop / restart a form without deleting it (2026-10-26). `is_active` is honoured by the public
         handler ("This form is switched off") and was settable only by Delete-and-recreate. */
      td.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){TWTL(f)}},(f.is_active===false?"Turn on":"Turn off")));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-o",onclick:function(){MWTL(f.id)}},"Edit"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm",onclick:function(){WWTL(f.id)}},"Get code"));
      td.appendChild(document.createTextNode(" "));
      td.appendChild(El("button",{"class":"btn btn-sm btn-r",onclick:function(){DWTL(f.id,f.name)}},"Del"));
      tbl.appendChild(tr);
    });
    list.appendChild(tbl);
  }).catch(function(e){
    if(e&&e.message==="upgrade_required")return;
    showMsg((e&&e.message)||"Failed to load lead forms","me");
  });
}
function MWTL(id){
  var f=null;
  if(id){
    f=(WTL||[]).filter(function(x){return String(x.id)===String(id);})[0]||null;
    /* a row that is not in the list opens NO editor: a blank form over a live PUT is how a no-touch
       Save silently blanks a record (same rule the webhook screen enforces). */
    if(!f){showMsg("That form is not in the list any more.","me");return;}
  }
  var cur=(f&&Array.isArray(f.fields)&&f.fields.length)?f.fields:["name","email"];
  O(id?"Edit lead form":"New lead form",function(){
    var mb=$("mb");
    mb.appendChild(ff("Name",El("input",{id:"wtl-name",value:(f&&f.name)||"",placeholder:"Newsletter signup",maxlength:"120"})));
    /* Capture mode (2026-12-27): FORM renders FunnelSwift's own form (the existing presentations);
       READER reads a form already on the customer's page and mirrors its fields automatically. */
    var modeSel=El("select",{id:"wtl-mode"});
    [["form","Form — FunnelSwift shows its own form"],["reader","Reader — read a form already on my page"]].forEach(function(p){
      modeSel.appendChild(El("option",{value:p[0]},p[1]));
    });
    if(f&&f.mode)modeSel.value=f.mode;
    mb.appendChild(ff("Capture mode",modeSel));
    var formOnly=El("div",{id:"wtl-formonly"});
    formOnly.appendChild(ff("Form title",El("input",{id:"wtl-title",value:(f&&f.form_title)||"Get Started",placeholder:"Get Started"})));
    var wrap=El("div",{style:"margin:10px 0"});
    wrap.appendChild(El("div",{style:"font-size:12px;font-weight:600;color:#475569;margin-bottom:4px"},"Fields"));
    [["name","Name"],["email","Email"],["phone","Phone"],["company","Company"],["message","Message"]].forEach(function(p){
      var cb=El("input",{type:"checkbox",value:p[0],id:"wtl-f-"+p[0],checked:cur.indexOf(p[0])>=0?"checked":null});
      /* email is always collected: the lead has to be reachable, and the public handler reads it. */
      if(p[0]==="email"){cb.checked=true;cb.setAttribute("disabled","disabled");}
      var lbl=El("label",{style:"display:inline-flex;align-items:center;gap:5px;margin-right:14px;font-size:13px;color:#334155"},[cb,document.createTextNode(p[1])]);
      wrap.appendChild(lbl);
    });
    formOnly.appendChild(wrap);
    formOnly.appendChild(ff("Thank-you message",El("input",{id:"wtl-thanks",value:(f&&f.thank_you_message)||"",placeholder:"Thanks - we got your details."})));
    formOnly.appendChild(ff("Redirect after submit (optional)",El("input",{id:"wtl-redir",value:(f&&f.redirect_url)||"",placeholder:"https://your-site.com/thanks"})));
    /* Legal text (2026-12-15): ONE per-form override of the account default (Settings -> Privacy & terms).
       Blank = use the default; no default and blank = no privacy/terms link is rendered at all. */
    var legalTa=El("textarea",{id:"wtl-legal",rows:"4",placeholder:"Leave blank to use your account default."});
    legalTa.value=(f&&f.legal_text)||"";
    formOnly.appendChild(ff("Privacy & terms (this form only)",legalTa));
    formOnly.appendChild(El("p",{style:"color:#64748b;font-size:12px;margin:2px 0 10px"},"Opens in a pop-up on the form. Blank falls back to the account default you set in Settings."));
    /* Presentation style (2026-12-15): how the snippet renders on the host page. The lead always posts
       to the same FunnelSwift door; only the wrapper the visitor sees changes. */
    var presSel=El("select",{id:"wtl-pres"});
    [["inline","Inline form (default)"],["age_gate","Age gate (21+)"],["slide_in","Slide-in card"]].forEach(function(p){
      presSel.appendChild(El("option",{value:p[0]},p[1]));
    });
    if(f&&f.presentation)presSel.value=f.presentation;
    formOnly.appendChild(ff("Presentation style",presSel));

    var gateSel=El("select",{id:"wtl-gate"});
    [["confirm","21+ Yes / Exit"],["dob","Date of birth (MM/DD/YYYY)"],["geo","Geo-aware (18+ / 21+)"]].forEach(function(p){
      gateSel.appendChild(El("option",{value:p[0]},p[1]));
    });
    if(f&&f.gate_mode)gateSel.value=f.gate_mode;
    var gateRow=El("div",{id:"wtl-gate-row",style:"margin:0 0 10px"});
    gateRow.appendChild(ff("Age-gate mode",gateSel));
    formOnly.appendChild(gateRow);

    var posSel=El("select",{id:"wtl-slidepos"});
    [["bottom_right","Bottom right"],["bottom_left","Bottom left"]].forEach(function(p){
      posSel.appendChild(El("option",{value:p[0]},p[1]));
    });
    if(f&&f.slide_position)posSel.value=f.slide_position;
    var posRow=El("div",{id:"wtl-slidepos-row",style:"margin:0 0 10px"});
    posRow.appendChild(ff("Slide-in position",posSel));
    formOnly.appendChild(posRow);

    /* CTA (2026-12-15): the slide-in button label — separate from the headline (form_title, the offer).
       Blank falls back to "Get started". */
    var ctaRow=El("div",{id:"wtl-cta-row",style:"margin:0 0 10px"});
    ctaRow.appendChild(ff("Slide-in button text",El("input",{id:"wtl-cta",value:(f&&f.cta_text)||"",placeholder:"Get started",maxlength:"120"})));
    formOnly.appendChild(ctaRow);

    var readerNote=El("p",{id:"wtl-reader-note",style:"display:none;color:#334155;font-size:13px;margin:0 0 10px;background:#f1f5f9;padding:10px;border-radius:6px"},
      "The reader inspects the form already on your page, auto-detects its email / name / phone fields and sends each submission to FunnelSwift — no per-site code. Paste the snippet once anywhere on the page and leave your own form exactly as it is.");
    mb.appendChild(formOnly);
    mb.appendChild(readerNote);
    var sel=El("select",{id:"wtl-tag"});
    sel.appendChild(El("option",{value:""},"No tag"));
    (WTLTAGS||[]).forEach(function(t){sel.appendChild(El("option",{value:t.id},X(t.name)));});
    /* Preselect the tag this form already stamps. Without this, Edit always opened on "No tag" over
       a live, credited form and the operator could not tell what it was bound to. */
    var curtag=(f&&Array.isArray(f.tag_ids)&&f.tag_ids.length)?String(f.tag_ids[0]):"";
    if(curtag){
      var known=[].some.call(sel.options,function(o){return o.value===curtag;});
      if(!known)sel.appendChild(El("option",{value:curtag},curtag.slice(0,8)+"\u2026"));
      sel.value=curtag;
    }
    mb.appendChild(ff("Tag every lead from this form",sel));
    mb.appendChild(El("p",{style:"color:#64748b;font-size:12px;margin:2px 0 10px"},"The tag is what credits the affiliate who hands the form out, so pick one when this form belongs to an affiliate."));

    var toggle=function(){
      var mode=($("wtl-mode")||{}).value||"form";
      var fo=$("wtl-formonly"),rn=$("wtl-reader-note");
      if(fo)fo.style.display=(mode==="reader")?"none":"";
      if(rn)rn.style.display=(mode==="reader")?"":"none";
      var v=($("wtl-pres")||{}).value||"inline";
      var gr=$("wtl-gate-row"),pr=$("wtl-slidepos-row"),cr=$("wtl-cta-row");
      if(gr)gr.style.display=(v==="age_gate")?"":"none";
      if(pr)pr.style.display=(v==="slide_in")?"":"none";
      if(cr)cr.style.display=(v==="slide_in")?"":"none";
    };
    modeSel.onchange=toggle;
    presSel.onchange=toggle;
    toggle();
    $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Cancel"));
    $("mf").appendChild(El("button",{"class":"btn",onclick:function(){SWTL(id)}},(id?"Save":"Create")));
  });
}
/* Flip is_active only. The PUT COALESCEs every other column, so a form keeps its tag, its fields
   and its words while it is switched off and comes back exactly as it was. */
function TWTL(f){
  var on=!(f.is_active===false);
  showMsg(on?"Switching the form off...":"Switching the form back on...","mi");
  api("/api/v1/web-to-lead/configs/"+f.id,{method:"PUT",body:JSON.stringify({is_active:!on})})
    .then(function(){showMsg(on?"Form switched off - its snippet stops capturing.":"Form is live again.","ms");S("wtl");})
    .catch(function(e){showMsg((e&&e.message)||"Could not change the form","me");});
}
function SWTL(id){
  var nameEl=$("wtl-name"), name=nameEl?String(nameEl.value||"").trim():"";
  if(!name){showMsg("Give the form a name.","me");return;}
  var fields=[];
  ["name","email","phone","company","message"].forEach(function(k){
    var cb=$("wtl-f-"+k);
    if(k==="email"||(cb&&cb.checked))fields.push(k);
  });
  var d={name:name,form_title:(($("wtl-title")||{}).value||"").trim()||"Get Started",fields:fields};
  /* Sent unconditionally (2026-10-26): an omitted key is "leave it alone" and an empty string is
     "clear it", so a field the operator empties has to reach the server. */
  d.thank_you_message=(($("wtl-thanks")||{}).value||"").trim();
  d.redirect_url=(($("wtl-redir")||{}).value||"").trim();
  /* Presentation style (2026-12-15). Sent unconditionally like the two fields above: an omitted key
     is "leave it alone" and the normalised value is what the snippet generator reads. */
  d.presentation=($("wtl-pres")||{}).value||"inline";
  d.mode=($("wtl-mode")||{}).value||"form";
  d.gate_mode=($("wtl-gate")||{}).value||"confirm";
  d.slide_position=($("wtl-slidepos")||{}).value||"bottom_right";
  d.cta_text=(($("wtl-cta")||{}).value||"").trim();
  d.legal_text=(($("wtl-legal")||{}).value||"").trim();
  var tag=($("wtl-tag")||{}).value||"";
  if(tag)d.tag_ids=[tag];
  var m=id?"PUT":"POST", u=id?("/api/v1/web-to-lead/configs/"+id):"/api/v1/web-to-lead/configs";
  showMsg("Saving...","mi");
  api(u,{method:m,body:JSON.stringify(d)}).then(function(){C();S("wtl");})
    .catch(function(e){showMsg((e&&e.message)||"Could not save the form","me");});
}
function WWTL(id){
  api("/api/v1/web-to-lead/configs/"+id+"/embed").then(function(d){
    var code=(d&&d.embed_code)||"";
    var f=(WTL||[]).filter(function(x){return String(x.id)===String(id);})[0]||null;
    var isReader=!!(f&&f.mode==="reader");
    O("Embed code",function(){
      var mb=$("mb");
      mb.appendChild(El("p",{style:"color:#64748b;font-size:13px;margin:0 0 8px"},
        isReader
        ? "Paste this once anywhere on your page (for example into your site's footer or code-injector). It reads the form already there, detects its email / name / phone fields and sends each submission to FunnelSwift — your own form stays exactly as it is."
        : "Paste this where the form should appear on your own page. It posts straight to FunnelSwift, so nothing else needs connecting."));
      var ta=El("textarea",{id:"wtl-code",readonly:"readonly",style:"width:100%;height:190px;font:12px/1.4 ui-monospace,Menlo,monospace;padding:8px;border:1px solid #cbd5e1;border-radius:6px"});
      ta.value=code;
      mb.appendChild(ta);
      $("mf").appendChild(El("button",{"class":"btn btn-o",onclick:C},"Close"));
      $("mf").appendChild(El("button",{"class":"btn",onclick:function(){
        var t=$("wtl-code");
        if(!t) return;
        try{
          if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(t.value);}
          else{t.select();document.execCommand("copy");}
        }catch(ex){t.select();document.execCommand("copy");}
        showMsg("Copied","mk");
      }},"Copy"));
    });
  }).catch(function(e){showMsg((e&&e.message)||"Could not load the code","me");});
}
function DWTL(id,name){
  if(!confirm('Delete the form "'+(name||"")+'" ? The embed on your page stops working immediately.')) return;
  api("/api/v1/web-to-lead/configs/"+id,{method:"DELETE"}).then(function(){S("wtl");})
    .catch(function(e){showMsg((e&&e.message)||"Delete failed","me");});
}
