/* === LANDING PAGES, PAGE TEMPLATES, DEMO SITES (audit gaps 3.10 and 4.7) =========================
   One block editor, two owners: a workspace edits its page (the draft saves itself; visitors see it
   on Publish), and the super admin edits a library template (saved with a button, because a
   published template reaches every workspace).

   The preview is the SERVER's own render of the draft in a script-free frame, so what you see is
   what a visitor gets. Routes: /api/v1/landing-pages*, /api/v1/page-templates*,
   /api/v1/admin/page-templates*, /api/v1/admin/demo-sites*, /api/v1/admin/page-features. */
TI.pages="Landing Pages"; TI.pagetpl="Page Templates"; TI.demos="Demo Sites";
ADMIN_ONLY.pagetpl=1; ADMIN_ONLY.demos=1;

(function(){
  var st=document.createElement("style");
  st.textContent=
  ".lp-bar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-bottom:12px}.lp-bar h3{margin:0;font-size:16px;overflow-wrap:anywhere}"
  +".lp-gap{flex:1}.lp-st{font-size:13px;color:#475569}.lp-st.bad{color:#b91c1c}"
  +".lp-ed{display:grid;grid-template-columns:minmax(300px,400px) minmax(0,1fr);gap:16px;align-items:start}"
  +".lp-pv{position:sticky;top:0;border:1px solid #cbd5e1;border-radius:10px;overflow:hidden;background:#fff}"
  +".lp-pv iframe{display:block;width:100%;height:calc(100vh - 190px);min-height:480px;border:0;background:#fff}"
  +".lp-pv.ph iframe{width:390px;max-width:100%;margin:0 auto;border-left:1px solid #cbd5e1;border-right:1px solid #cbd5e1}"
  +".lp-b{border:1px solid #cbd5e1;border-radius:8px;margin-bottom:8px;background:#fff}.lp-b.off>.lp-h .lp-t{opacity:.55;text-decoration:line-through}"
  +".lp-h{display:flex;align-items:center;gap:2px;padding:4px 6px 4px 0}.lp-t{flex:1;min-width:0;text-align:left;background:none;border:0;padding:10px 12px;font-family:inherit;font-weight:600;font-size:14px;color:#1e1b4b;cursor:pointer}"
  +".lp-t small{display:block;font-weight:400;font-size:12px;color:#64748b;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}"
  +".lp-i{background:none;border:0;min-width:36px;min-height:40px;font-size:15px;color:#475569;cursor:pointer;border-radius:6px}.lp-i:hover{background:#f1f5f9}.lp-i:disabled{opacity:.3}"
  +".lp-f{padding:4px 12px 14px;border-top:1px solid #e2e8f0}.lp-f label.l{display:block;font-size:12px;font-weight:600;color:#475569;margin:12px 0 4px}"
  +".lp-f input:not([type=checkbox]):not([type=color]):not([type=file]),.lp-f select,.lp-f textarea,.lp-in{width:100%;min-height:40px;padding:8px 10px;border:1px solid #94a3b8;border-radius:6px;font-family:inherit;font-size:14px;background:#fff;color:#0f172a}"
  +".lp-f textarea{min-height:76px;resize:vertical}.lp-f input[type=color]{width:48px;height:40px;padding:2px;border:1px solid #94a3b8;border-radius:6px;background:#fff}"
  +".lp-row{display:flex;gap:8px;align-items:center;flex-wrap:wrap}.lp-row>input,.lp-row>select{flex:1 1 140px}.lp-ck{display:flex;gap:8px;align-items:center;font-size:14px;color:#334155;margin-top:12px;min-height:32px}"
  +".lp-it{border:1px solid #e2e8f0;border-radius:8px;padding:4px 10px 12px;margin-top:8px;background:#f8fafc}.lp-hint{font-size:12px;color:#475569;margin-top:4px;line-height:1.45}"
  +".lp-tabs{display:none;gap:8px;margin-bottom:10px}.lp-gal{display:grid;grid-template-columns:repeat(auto-fill,minmax(230px,1fr));gap:16px;margin-top:14px}"
  +".lp-c{border:1px solid #cbd5e1;border-radius:10px;overflow:hidden;background:#fff;display:flex;flex-direction:column}.lp-th{height:230px;overflow:hidden;position:relative;background:#e2e8f0;border-bottom:1px solid #e2e8f0}"
  +".lp-th iframe{width:900px;height:920px;border:0;transform-origin:0 0;pointer-events:none;background:#fff}.lp-cb{padding:12px;display:flex;flex-direction:column;gap:8px;flex:1}.lp-cb b{font-size:14px;color:#1e1b4b}.lp-cb p{font-size:13px;color:#475569;line-height:1.45;flex:1}"
  +".lp-l{border:1px solid #cbd5e1;border-radius:10px;padding:14px;margin-bottom:10px;background:#fff}.lp-l b{color:#1e1b4b}.lp-l p{font-size:13px;color:#475569;margin:4px 0 10px;overflow-wrap:anywhere}"
  +".lp-pill{display:inline-block;font-size:12px;font-weight:600;border-radius:100px;padding:2px 10px;margin-left:6px;background:#e2e8f0;color:#334155}.lp-pill.on{background:#dcfce7;color:#166534}.lp-pill.warn{background:#fef3c7;color:#92400e}"
  +".lp-todo{background:#fef3c7;color:#78350f;border-radius:8px;padding:10px 12px;font-size:13px;margin-bottom:10px;line-height:1.5}"
  +"html[data-theme=dark] .lp-b,html[data-theme=dark] .lp-c,html[data-theme=dark] .lp-l,html[data-theme=dark] .lp-it{background:#1a1d27;border-color:#2d3148}"
  +"html[data-theme=dark] .lp-t,html[data-theme=dark] .lp-cb b,html[data-theme=dark] .lp-l b,html[data-theme=dark] .lp-bar h3{color:#e8eaed}"
  +"html[data-theme=dark] .lp-t small,html[data-theme=dark] .lp-f label.l,html[data-theme=dark] .lp-ck,html[data-theme=dark] .lp-hint,html[data-theme=dark] .lp-st,html[data-theme=dark] .lp-cb p,html[data-theme=dark] .lp-l p,html[data-theme=dark] .lp-i{color:#cbd5e1}html[data-theme=dark] .lp-st.bad{color:#fca5a5}"
  +"html[data-theme=dark] .lp-f input:not([type=checkbox]):not([type=color]),html[data-theme=dark] .lp-f select,html[data-theme=dark] .lp-f textarea,html[data-theme=dark] .lp-in{background:#0f1117;color:#e8eaed;border-color:#475569}html[data-theme=dark] .lp-i:hover{background:#2d3148}"
  +"@media(max-width:860px){.lp-ed{grid-template-columns:minmax(0,1fr)}.lp-tabs{display:flex}.lp-tabs .btn{flex:1;min-height:42px}.lp-ed.e .lp-pv,.lp-ed.p .lp-left{display:none}.lp-pv iframe{height:calc(100vh - 230px)}}";
  document.head.appendChild(st);
})();

/* The console's El() writes a string child as HTML. Names and addresses here come from customers and
   from strangers' websites, so this one writes text. */
function lpEl(tag,props,kids){
  var e=El(tag,props);
  if(typeof kids==="string") e.textContent=kids;
  else if(kids) kids.forEach(function(k){ e.appendChild(k); });
  return e;
}
function lpBtn(text,fn,cls){ return lpEl("button",{"class":"btn "+(cls===undefined?"btn-o":cls),type:"button",onclick:fn},text); }
function lpErr(e){ return (e&&e.message)||"Something went wrong. Please try again."; }
function lpDate(v){ var d=v?new Date(v):null; return d&&!isNaN(d)?d.toLocaleDateString(undefined,{month:"short",day:"numeric",year:"numeric"}):""; }
function lpHost(){ var c=$("ct"); c.innerHTML=""; return c; }
function lpFail(e){ if(e&&e.message==="auth") return; var c=lpHost(); c.appendChild(lpEl("div",{"class":"cc"},[lpEl("p",{"class":"msg me",role:"alert"},lpErr(e))])); }
/* A frame that can show the page but never run a script in it. */
function lpFrame(html,title){ var f=lpEl("iframe",{sandbox:"allow-same-origin",title:title||"Page preview"}); f.srcdoc=html; return f; }

/* ── the blocks and their fields ─────────────────────────────────────────────────────────────── */
var LPB={
  hero:{label:"Hero",hint:"The headline at the top",fresh:{heading:"",text:"",layout:"split",button:{label:"Get in touch",action:"form"}},fields:[
    ["heading","Headline","text"],["text","Text","area"],["eyebrow","Small line above the headline","text"],
    ["layout","Layout","choice",[["split","Picture beside the words"],["center","Centered"],["form","Form beside the words"]]],
    ["image","Picture","image"],["button","Button","button"],["button2","Second button","button"]]},
  features:{label:"Features",hint:"Services, benefits or steps",fresh:{heading:"What we do",layout:"grid",items:[{title:"",text:""}]},fields:[
    ["heading","Heading","text"],["text","Text","area"],["layout","Show as","choice",[["grid","Columns"],["steps","Numbered steps"]]],
    ["items","Items","list",[["title","Title","text"],["text","Text","area"],["image","Picture","image"]],"Add an item"]]},
  pricing:{label:"Pricing",hint:"Options side by side",fresh:{heading:"Options",plans:[{name:"",price:"",features:[],button:{label:"Choose this",action:"form"}}]},fields:[
    ["heading","Heading","text"],["text","Text","area"],
    ["plans","Options","list",[["name","Name","text"],["price","Price, for example $99","text"],["period","After the price, for example a month","text"],["features","What's included, one per line","lines"],["highlight","Highlight this option","check"],["button","Button","button"]],"Add an option"],
    ["note","Small note","area"]]},
  faq:{label:"FAQ",hint:"Questions and answers",fresh:{heading:"Good to know",items:[{q:"",a:""}]},fields:[
    ["heading","Heading","text"],["items","Questions","list",[["q","Question","text"],["a","Answer","area"]],"Add a question"]]},
  testimonials:{label:"Testimonials",hint:"Real customers' words",fresh:{heading:"What customers say",items:[{quote:"",name:""}]},fields:[
    ["heading","Heading","text"],["items","Quotes","list",[["quote","Their words","area"],["name","Their name","text"],["detail","Job, town or company","text"],["photo","Photo","image"]],"Add a quote"]]},
  form:{label:"Form",hint:"Leads go to Leads and CoreSwift",fresh:{heading:"Get in touch",button_label:"Send",thank_you:"Thanks. We'll be in touch soon.",ask_phone:true,fields:[]},fields:[
    ["heading","Heading","text"],["text","Text","area"],["button_label","Button","text"],["thank_you","Message after they send it","text"],
    ["ask_phone","Ask for a phone number","check"],["phone_required","Phone number is required","check"],
    ["fields","More questions (name and email are always asked)","list",[["label","Question","text"],["kind","Answer type","choice",[["text","Short answer"],["textarea","Long answer"],["select","Pick from a list"],["date","Date"]]],["options","Choices, one per line","lines"],["required","Required","check"]],"Add a question"],
    ["small_print","Small print","area"]]},
  cta:{label:"Call to action",hint:"One last nudge",fresh:{heading:"Ready when you are",button:{label:"Get in touch",action:"form"}},fields:[
    ["heading","Heading","text"],["text","Text","area"],["button","Button","button"]]}
};
var LPSETTINGS=[
  ["brand","Business","Name, logo and phone",[["name","Business name","text"],["logo","Logo","image"],["phone","Phone number (adds a Call button on phones)","text"]]],
  ["theme","Colors and font","For the whole page",[["primary","Main color","color"],["accent","Accent color","color"],["background","Background","color"],["text","Text","color"],["font","Font","choice",[["modern","Modern"],["classic","Classic"],["friendly","Friendly"]]]]],
  ["seo","Search and sharing","How the page looks in Google and when shared",[["title","Search title","text"],["description","Search description","area"],["og_image","Share picture (1200 x 630)","image"],["noindex","Hide from search engines","check"]]]
];

/* ── field controls ──────────────────────────────────────────────────────────────────────────── */
var LPN=0;
function lpLabel(text,id){ return lpEl("label",{"class":"l","for":id},text); }
function lpText(o,k,area,changed){
  var i=lpEl(area?"textarea":"input",area?{}:{type:"text"}); i.value=o[k]||"";
  i.oninput=function(){ o[k]=i.value; changed(); }; return i;
}
function lpChoice(o,k,opts,changed){
  var s=lpEl("select"); opts.forEach(function(p){ s.appendChild(lpEl("option",{value:p[0]},p[1])); });
  s.value=o[k]||opts[0][0]; s.onchange=function(){ o[k]=s.value; changed(true); }; return s;
}
function lpImage(o,k,changed){
  var note=lpEl("p",{"class":"lp-hint",role:"status"}), url=lpEl("input",{type:"text",placeholder:"https://… or upload"});
  url.value=o[k]||""; url.oninput=function(){ o[k]=url.value.trim(); changed(); };
  var file=lpEl("input",{type:"file",accept:"image/png,image/jpeg,image/webp,image/gif",style:"display:none"});
  file.onchange=function(){
    var f=file.files&&file.files[0]; if(!f) return;
    if(f.size>2*1024*1024-65536){ note.textContent="That picture is over 2 MB. Pick a smaller one."; return; }
    note.textContent="Uploading…";
    fetch("/api/v1/kinetic/block-images",{method:"POST",headers:{"Authorization":"Bearer "+T,"Content-Type":f.type||"application/octet-stream"},body:f})
      .then(function(r){ return r.json().catch(function(){return {};}).then(function(j){ if(!r.ok) throw Error(j.message||j.error||"The upload failed. Try again."); return j; }); })
      .then(function(j){ o[k]=url.value=j.url; note.textContent="Uploaded."; changed(); })
      .catch(function(e){ note.textContent=lpErr(e); });
  };
  var alt=k==="image"?"image_alt":null, box=lpEl("div",{},[lpEl("div",{"class":"lp-row"},[url,lpBtn("Upload",function(){file.click();}),file]),note]);
  if(alt){ var a=lpText(o,alt,false,changed); a.placeholder="Describe the picture for people who can't see it"; a.setAttribute("aria-label","Picture description"); a.style.marginTop="6px"; box.appendChild(a); }
  return {box:box,input:url};
}
/* IncentiveSwift campaigns, read once per editor from the workspace's own connection. */
var LPCAMP=null;
function lpCampaigns(){ return LPCAMP||(LPCAMP=api("/api/v1/incentiveswift/campaigns").then(function(d){ return (d&&d.campaigns)||[]; })); }
function lpCampaignPick(current,pick,none){
  var w=lpEl("div",{},"Loading your campaigns…");
  lpCampaigns().then(function(list){
    var s=lpEl("select",{"aria-label":"Reward campaign"}); s.appendChild(lpEl("option",{value:""},none)); var by={};
    list.forEach(function(c){ if(!c.slug) return; by[c.slug]=c; s.appendChild(lpEl("option",{value:c.slug},(c.name||c.slug)+(/ended|inactive|paused/i.test(c.status||"")?" (not active)":""))); });
    if(current&&!by[current]) s.appendChild(lpEl("option",{value:current},current+" (no longer listed)"));
    s.value=current||""; s.onchange=function(){ pick(by[s.value]||null); };
    w.textContent=""; w.appendChild(s);
  }).catch(function(){
    LPCAMP=null; w.innerHTML='<p class="lp-hint">Connect IncentiveSwift first, under Integrations. No account yet? <a href="https://app.incentiveswift.com/signup.html" target="_blank" rel="noopener">Get one free</a>.</p>';
  });
  return w;
}
function lpButton(o,k,changed,redraw){
  var b=o[k]=o[k]||{}, box=lpEl("div");
  var kind=lpChoice(b,"action",[["","No button"],["form","Go to the form"],["link","Open a link"],["call","Call us"],["reward","Open a reward"]],function(){ changed(); redraw(); });
  kind.setAttribute("aria-label","What the button does");
  box.appendChild(kind);
  if(!b.action) return box;
  var l=lpText(b,"label",false,changed); l.placeholder="Button text"; l.setAttribute("aria-label","Button text"); l.style.marginTop="6px"; box.appendChild(l);
  if(b.action==="link"){ var u=lpText(b,"url",false,changed); u.placeholder="https://example.com"; u.setAttribute("aria-label","Link"); u.style.marginTop="6px"; box.appendChild(u); }
  if(b.action==="reward"){ var r=lpCampaignPick(b.campaign,function(c){ b.campaign=c?c.slug:""; b.url=c?c.link:""; if(c&&!b.label){ b.label="Claim reward"; redraw(); } changed(); },"Pick a campaign"); r.style.marginTop="6px"; box.appendChild(r); }
  return box;
}
function lpFields(o,defs,changed,redraw){
  var w=lpEl("div");
  defs.forEach(function(d){
    var k=d[0], kind=d[2], id="lp-f"+(++LPN), c;
    if(k==="options"&&o.kind!=="select") return;
    if(kind==="check"){
      var ck=lpEl("input",{type:"checkbox"}); ck.checked=!!o[k]; ck.onchange=function(){ o[k]=ck.checked; changed(); };
      w.appendChild(lpEl("label",{"class":"lp-ck"},[ck,document.createTextNode(d[1])])); return;
    }
    if(kind==="list"){
      w.appendChild(lpEl("label",{"class":"l"},d[1]));
      var list=o[k]=o[k]||[];
      list.forEach(function(item,i){
        var move=function(n){ list.splice(i+n,0,list.splice(i,1)[0]); changed(); redraw(); };
        var up=lpEl("button",{"class":"lp-i",type:"button","aria-label":"Move up",onclick:function(){move(-1);}},"↑"), dn=lpEl("button",{"class":"lp-i",type:"button","aria-label":"Move down",onclick:function(){move(1);}},"↓");
        up.disabled=i===0; dn.disabled=i===list.length-1;
        w.appendChild(lpEl("div",{"class":"lp-it"},[lpEl("div",{style:"display:flex;justify-content:flex-end"},[up,dn,lpEl("button",{"class":"lp-i",type:"button","aria-label":"Remove",onclick:function(){ list.splice(i,1); changed(); redraw(); }},"✕")]),lpFields(item,d[3],changed,redraw)]));
      });
      var add=lpBtn(d[4],function(){ list.push({}); changed(); redraw(); },"btn-o btn-sm"); add.style.marginTop="8px"; w.appendChild(add); return;
    }
    if(kind==="area") c=lpText(o,k,true,changed);
    else if(kind==="lines"){ c=lpEl("textarea"); c.value=(o[k]||[]).join("\n"); c.oninput=function(){ o[k]=c.value.split("\n"); changed(); }; }
    else if(kind==="choice") c=lpChoice(o,k,d[3],function(){ changed(); redraw(); });
    else if(kind==="color"){ c=lpEl("input",{type:"color"}); c.value=o[k]||"#ffffff"; c.oninput=function(){ o[k]=c.value; changed(); }; }
    else if(kind==="image"){ var im=lpImage(o,k,changed); im.input.id=id; w.appendChild(lpLabel(d[1],id)); w.appendChild(im.box); return; }
    else if(kind==="button"){ w.appendChild(lpEl("label",{"class":"l"},d[1])); w.appendChild(lpButton(o,k,changed,redraw)); return; }
    else c=lpText(o,k,false,changed);
    c.id=id; w.appendChild(lpLabel(d[1],id)); w.appendChild(c);
  });
  return w;
}

/* ── the editor ──────────────────────────────────────────────────────────────────────────────────
   opts: {title, doc, back(), tools(api) -> [elements], extra() -> [panels], autosave(doc) -> promise} */
function lpEditor(opts){
  var doc=opts.doc, open=null, pvSeq=0, pvT=null, svT=null, saving=Promise.resolve(), dirty=false, view="e";
  doc.blocks=doc.blocks||[]; ["brand","theme","seo"].forEach(function(k){ doc[k]=doc[k]||{}; });
  var root=lpHost(), status=lpEl("span",{"class":"lp-st",role:"status"}), left=lpEl("div",{"class":"lp-left"}), todo=lpEl("div");
  var pv=lpEl("div",{"class":"lp-pv"}), frame=null, grid=lpEl("div",{"class":"lp-ed e"},[left,pv]);
  function say(t,bad){ status.textContent=t; status.className="lp-st"+(bad?" bad":""); }
  function save(){
    clearTimeout(svT); if(!dirty) return saving;
    dirty=false; say("Saving…");
    var sent=JSON.parse(JSON.stringify(doc));
    saving=saving.catch(function(){}).then(function(){ return opts.save(sent); }).then(function(r){ if(!dirty) say(opts.autosave?"Draft saved":"Saved"); return r; },function(e){ dirty=true; say(lpErr(e),true); throw e; });
    return saving;
  }
  function changed(){
    dirty=true; clearTimeout(pvT); pvT=setTimeout(paint,350);
    if(opts.autosave){ clearTimeout(svT); svT=setTimeout(function(){ save().catch(function(){}); },1000); say("…"); } else say("Not saved yet");
  }
  function paint(){
    var n=++pvSeq;
    api("/api/v1/landing-pages/preview",{method:"POST",body:JSON.stringify({doc:doc})}).then(function(r){
      if(n!==pvSeq||!root.contains(pv)) return;
      todo.innerHTML=""; if(r.problems&&r.problems.length){ var t=lpEl("div",{"class":"lp-todo"}); t.appendChild(lpEl("b",{},"Before you publish")); r.problems.forEach(function(p){ t.appendChild(lpEl("div",{},p)); }); todo.appendChild(t); }
      var d=frame&&frame.contentDocument;
      if(d&&d.body&&d.querySelector("main")){
        /* Swap the page in place so the preview keeps its scroll position. */
        var y=frame.contentWindow.scrollY, next=new DOMParser().parseFromString(r.html,"text/html");
        d.head.innerHTML=next.head.innerHTML; d.body.className=next.body.className; d.body.innerHTML=next.body.innerHTML; frame.contentWindow.scrollTo(0,y);
      } else {
        frame=lpFrame(r.html); pv.innerHTML=""; pv.appendChild(frame);
        frame.onload=function(){
          /* Tap a section to edit it. */
          frame.contentDocument.addEventListener("click",function(ev){
            ev.preventDefault(); var s=ev.target.closest&&ev.target.closest("[data-b]"); if(!s) return;
            var id=s.getAttribute("data-b"); if(!doc.blocks.some(function(b){return b.id===id;})) return;
            open=id; show("e"); draw(); var el=document.getElementById("lp-blk-"+id); if(el) el.scrollIntoView({block:"start"});
          });
        };
      }
    }).catch(function(e){ if(n===pvSeq) say(lpErr(e),true); });
  }
  function toSection(id){
    var d=frame&&frame.contentDocument, s=d&&d.querySelector('[data-b="'+id+'"]'); if(s) frame.contentWindow.scrollTo(0,s.offsetTop-8);
  }
  function panel(id,label,hint,body,tools,off){
    var on=open===id;
    var t=lpEl("button",{"class":"lp-t",type:"button","aria-expanded":String(on),onclick:function(){ open=on?null:id; draw(); if(!on) toSection(id); }});
    t.appendChild(document.createTextNode(label)); t.appendChild(lpEl("small",{},hint||" "));
    var p=lpEl("div",{"class":"lp-b"+(off?" off":""),id:"lp-blk-"+id},[lpEl("div",{"class":"lp-h"},[t].concat(tools||[]))]);
    if(on) p.appendChild(lpEl("div",{"class":"lp-f"},[body()]));
    return p;
  }
  function icon(ch,label,fn,off){ var b=lpEl("button",{"class":"lp-i",type:"button","aria-label":label,title:label,onclick:fn},ch); b.disabled=!!off; return b; }
  function newId(){ var n=doc.blocks.length+1; while(doc.blocks.some(function(b){return b.id==="b"+n;})) n++; return "b"+n; }
  function draw(){
    left.innerHTML=""; left.appendChild(todo);
    left.appendChild(lpEl("p",{"class":"section-label"},"Blocks"));
    doc.blocks.forEach(function(b,i){
      var def=LPB[b.type]; if(!def) return;
      if(!b.id) b.id=newId();
      var hint=b.heading||def.hint;
      left.appendChild(panel(b.id,def.label+(b.hidden?" (hidden)":""),hint,function(){
        var w=lpFields(b,def.fields,changed,draw), more=lpEl("details",{style:"margin-top:14px"});
        more.appendChild(lpEl("summary",{style:"cursor:pointer;font-size:13px"},"Block colors"));
        [["background","Background"],["color","Text"]].forEach(function(c){
          var id="lp-f"+(++LPN), on=lpEl("input",{type:"checkbox"}), pick=lpEl("input",{type:"color",id:id,"aria-label":c[1]+" color"});
          on.checked=!!b[c[0]]; pick.value=b[c[0]]||(c[0]==="color"?doc.theme.text:doc.theme.background)||"#ffffff"; pick.disabled=!on.checked;
          on.onchange=function(){ pick.disabled=!on.checked; b[c[0]]=on.checked?pick.value:""; changed(); };
          pick.oninput=function(){ b[c[0]]=pick.value; changed(); };
          more.appendChild(lpEl("div",{"class":"lp-row"},[lpEl("label",{"class":"lp-ck"},[on,document.createTextNode("Own "+c[1].toLowerCase()+" color")]),pick]));
        });
        if(b.background||b.color) more.open=true;
        w.appendChild(more);
        w.appendChild(lpEl("div",{"class":"act"},[lpBtn("Remove block",function(){ if(!window.confirm("Remove this block?")) return; doc.blocks.splice(i,1); open=null; changed(); draw(); },"btn-r btn-sm")]));
        return w;
      },[
        icon("↑","Move up",function(){ doc.blocks.splice(i-1,0,doc.blocks.splice(i,1)[0]); changed(); draw(); },i===0),
        icon("↓","Move down",function(){ doc.blocks.splice(i+1,0,doc.blocks.splice(i,1)[0]); changed(); draw(); },i===doc.blocks.length-1),
        icon(b.hidden?"◌":"👁",b.hidden?"Show block":"Hide block",function(){ b.hidden=!b.hidden; changed(); draw(); })
      ],b.hidden));
    });
    var add=lpEl("select",{"class":"lp-in","aria-label":"Add a block"}); add.appendChild(lpEl("option",{value:""},"+ Add a block"));
    Object.keys(LPB).forEach(function(t){
      if(t==="form"&&doc.blocks.some(function(b){return b.type==="form";})) return;
      add.appendChild(lpEl("option",{value:t},LPB[t].label+": "+LPB[t].hint));
    });
    add.onchange=function(){ var t=add.value; if(!t) return; var b=JSON.parse(JSON.stringify(LPB[t].fresh)); b.type=t; b.id=newId(); doc.blocks.push(b); open=b.id; changed(); draw(); var el=document.getElementById("lp-blk-"+b.id); if(el) el.scrollIntoView({block:"start"}); };
    left.appendChild(add);
    left.appendChild(lpEl("p",{"class":"section-label"},"Page"));
    LPSETTINGS.forEach(function(s){ left.appendChild(panel("set-"+s[0],s[1],s[2],function(){ return lpFields(doc[s[0]],s[3],changed,draw); })); });
    (opts.extra?opts.extra(panel):[]).forEach(function(p){ left.appendChild(p); });
  }
  function show(v){ view=v; grid.className="lp-ed "+v; [].forEach.call(tabs.children,function(b,i){ b.className="btn "+((i===0)===(v==="e")?"":"btn-o"); }); }
  var tabs=lpEl("div",{"class":"lp-tabs"},[lpBtn("Edit",function(){show("e");}),lpBtn("Preview",function(){show("p");})]);
  var bar=lpEl("div",{"class":"lp-bar"},[lpBtn("← Back",function(){ if(opts.autosave) save().then(opts.back,function(e){ if(window.confirm(lpErr(e)+"\n\nLeave without saving that change?")) opts.back(); }); else if(!dirty||window.confirm("Leave without saving?")) opts.back(); },"btn-o btn-sm"),lpEl("h3",{},opts.title),status,lpEl("span",{"class":"lp-gap"})]);
  var ctl={save:save,say:say,doc:function(){return doc;},phone:function(){ pv.classList.toggle("ph"); }};
  bar.appendChild(lpBtn("Phone size",ctl.phone,"btn-o btn-sm"));
  opts.tools(ctl).forEach(function(x){ bar.appendChild(x); });
  root.appendChild(bar); root.appendChild(tabs); root.appendChild(grid);
  show("e"); draw(); paint();
  return ctl;
}

/* ── picking a template ──────────────────────────────────────────────────────────────────────── */
var LPTYPE="general";
function lpThumb(id){
  var box=lpEl("div",{"class":"lp-th"});
  function load(){
    api("/api/v1/landing-pages/preview",{method:"POST",body:JSON.stringify({template_id:id})}).then(function(r){
      var f=lpFrame(r.html,"Template preview"); f.setAttribute("tabindex","-1"); f.style.transform="scale("+(box.clientWidth/900)+")"; box.appendChild(f);
    }).catch(function(){});
  }
  if("IntersectionObserver" in window){ var o=new IntersectionObserver(function(es){ if(es[0].isIntersecting){ o.disconnect(); load(); } }); o.observe(box); } else load();
  return box;
}
function lpTypes(types,value,pick,all){
  var s=lpEl("select",{"class":"lp-in",style:"max-width:320px","aria-label":"Business type"});
  if(all) s.appendChild(lpEl("option",{value:""},"Every business type"));
  types.forEach(function(t){ s.appendChild(lpEl("option",{value:t.slug},t.label)); });
  s.value=value; s.onchange=function(){ pick(s.value); }; return s;
}
function lpGallery(title,back,use){
  var c=lpHost(); c.appendChild(lpEl("div",{"class":"loading"},"Loading templates…"));
  api("/api/v1/page-templates").then(function(d){
    function draw(){
      c.innerHTML="";
      c.appendChild(lpEl("div",{"class":"lp-bar"},[lpBtn("← Back",back,"btn-o btn-sm"),lpEl("h3",{},title)]));
      c.appendChild(lpTypes(d.business_types,LPTYPE,function(v){ LPTYPE=v; draw(); }));
      var mine=d.templates.filter(function(t){return !t.platform;}), g=lpEl("div",{"class":"lp-gal"});
      d.templates.filter(function(t){return t.platform&&t.business_type===LPTYPE;}).forEach(function(t){
        g.appendChild(lpEl("div",{"class":"lp-c"},[lpThumb(t.id),lpEl("div",{"class":"lp-cb"},[lpEl("b",{},t.name),lpEl("p",{},t.description),lpBtn("Use this template",function(ev){ ev.target.disabled=true; use(t.id,ev.target); },"")])]));
      });
      g.appendChild(lpEl("div",{"class":"lp-c"},[lpEl("div",{"class":"lp-cb"},[lpEl("b",{},"Start blank"),lpEl("p",{},"A headline and a form. Add the rest yourself."),lpBtn("Start blank",function(ev){ ev.target.disabled=true; use(null,ev.target); })])]));
      c.appendChild(g);
      if(mine.length){
        c.appendChild(lpEl("p",{"class":"section-label",style:"margin-top:26px"},"Your saved templates"));
        var m=lpEl("div",{"class":"lp-gal"});
        mine.forEach(function(t){
          m.appendChild(lpEl("div",{"class":"lp-c"},[lpThumb(t.id),lpEl("div",{"class":"lp-cb"},[lpEl("b",{},t.name),lpEl("div",{"class":"act"},[lpBtn("Use",function(ev){ ev.target.disabled=true; use(t.id,ev.target); },"btn-sm"),
            lpBtn("Rename",function(){ var n=window.prompt("Template name",t.name); if(n&&n.trim()) api("/api/v1/page-templates/"+t.id,{method:"PUT",body:JSON.stringify({name:n})}).then(function(r){ t.name=r.name; draw(); }).catch(function(e){ window.alert(lpErr(e)); }); },"btn-o btn-sm"),
            lpBtn("Delete",function(){ if(window.confirm('Delete the template "'+t.name+'"? Pages made from it stay.')) api("/api/v1/page-templates/"+t.id,{method:"DELETE"}).then(function(){ d.templates.splice(d.templates.indexOf(t),1); draw(); }).catch(function(e){ window.alert(lpErr(e)); }); },"btn-r btn-sm")])])]));
        });
        c.appendChild(m);
      }
    }
    draw();
  }).catch(lpFail);
}

/* ── a workspace's pages ─────────────────────────────────────────────────────────────────────── */
function LPAGES(){
  api("/api/v1/funnels").then(function(d){
    var rows=(Array.isArray(d)?d:[]).filter(function(f){return f.has_blocks;}), c=lpHost();
    c.appendChild(lpEl("div",{"class":"lp-bar"},[lpEl("h3",{},"Landing Pages ("+rows.length+")"),lpEl("span",{"class":"lp-gap"}),lpBtn("+ New page",lpNew,"")]));
    if(!rows.length){ c.appendChild(lpEl("div",{"class":"cc"},[lpEl("p",{style:"font-size:14px;line-height:1.6;color:#475569;margin-bottom:14px"},"Pick a template made for your kind of business, change the words, and publish it to your own address. Every form sends its leads to Leads and to CoreSwift."),lpBtn("Choose a template",lpNew,"")])); return; }
    rows.forEach(function(f){
      var head=lpEl("div",{},[lpEl("b",{},f.name),lpEl("span",{"class":"lp-pill"+(f.blocks_published?(f.is_active?" on":" warn"):"")},f.blocks_published?(f.is_active?"Published":"Form closed"):"Draft")]);
      c.appendChild(lpEl("div",{"class":"lp-l"},[head,lpEl("p",{},Number(f.views||0).toLocaleString()+" views · "+Number(f.lead_count||0).toLocaleString()+" leads · "+f.public_path),
        lpEl("div",{"class":"act"},[lpBtn("Edit",function(){LPEDIT(f.id);},""),lpBtn("Copy as new page",function(ev){ ev.target.disabled=true; api("/api/v1/funnels/"+f.id+"/duplicate",{method:"POST"}).then(LPAGES).catch(function(e){ ev.target.disabled=false; window.alert(lpErr(e)); }); }),
          lpBtn("Delete",function(){ if(window.confirm('Delete "'+f.name+'"? Its link stops working right away. Leads you already have stay.')) api("/api/v1/funnels/"+f.id,{method:"DELETE"}).then(LPAGES).catch(function(e){ window.alert(lpErr(e)); }); },"btn-r")])]));
    });
    c.appendChild(lpEl("p",{"class":"lp-hint"},"Password, age gate, QR code and closing the form are on the Funnels screen, where these pages are listed too."));
  }).catch(lpFail);
}
function lpNew(){
  lpGallery("Choose a template",LPAGES,function(tid,btn){
    var n=window.prompt("Name this page. The name also makes its link."); if(!n||!n.trim()){ btn.disabled=false; return; }
    api("/api/v1/landing-pages",{method:"POST",body:JSON.stringify({name:n,template_id:tid})}).then(function(p){ lpOpen(p); }).catch(function(e){ btn.disabled=false; window.alert(lpErr(e)); });
  });
}
/* From the Funnels screen: put blocks on a funnel that has the simple page. */
function LPATTACH(f){
  lpGallery('Build "'+f.name+'" from a template',function(){S("funnels");},function(tid,btn){
    api("/api/v1/landing-pages",{method:"POST",body:JSON.stringify({funnel_id:f.id,template_id:tid})}).then(lpOpen).catch(function(e){ btn.disabled=false; window.alert(lpErr(e)); });
  });
}
function LPEDIT(id){ lpHost().appendChild(lpEl("div",{"class":"loading"},"Loading…")); api("/api/v1/landing-pages/"+id).then(lpOpen).catch(lpFail); }
function lpOpen(p){
  var u="/api/v1/landing-pages/"+p.id, pub, off, link;
  function state(r){
    p=r; pub.textContent=r.published?(r.unpublished_changes?"Publish changes":"Published"):"Publish"; pub.disabled=r.published&&!r.unpublished_changes;
    off.style.display=link.style.display=r.published?"":"none"; link.href=r.url;
  }
  lpEditor({title:p.name,doc:p.draft,autosave:true,back:function(){ S("pages"); },
    save:function(doc){ return api(u,{method:"PUT",body:JSON.stringify({doc:doc})}).then(function(r){ state(r); return r; }); },
    tools:function(ed){
      link=lpEl("a",{"class":"btn btn-o btn-sm",target:"_blank",rel:"noopener",style:"text-decoration:none"},"View page");
      off=lpBtn("Unpublish",function(){ if(window.confirm(p.had_simple_page?"Go back to the simple funnel page?":"Take this page down? Its link will say it isn't public. Your draft stays.")) api(u+"/unpublish",{method:"POST"}).then(function(r){ state(r); ed.say("Taken down"); }).catch(function(e){ ed.say(lpErr(e),true); }); },"btn-o btn-sm");
      var tpl=lpBtn("Save as template",function(){ var n=window.prompt("Template name",p.name); if(!n||!n.trim()) return; ed.save().then(function(){ return api("/api/v1/page-templates",{method:"POST",body:JSON.stringify({name:n,from_page:p.id})}); }).then(function(){ ed.say("Saved to your templates"); }).catch(function(e){ ed.say(lpErr(e),true); }); },"btn-o btn-sm");
      pub=lpBtn("Publish",function(){
        pub.disabled=true; ed.save().then(function(){ return api(u+"/publish",{method:"POST"}); }).then(function(r){ state(r); ed.say("Published"); }).catch(function(e){ pub.disabled=false; ed.say(lpErr(e),true); });
      },"btn-sm");
      state(p); return [tpl,off,link,pub];
    },
    extra:function(panel){
      return [panel("set-after","After they send the form","Offer a reward on the thank-you",function(){
        var w=lpEl("div",{},[lpEl("p",{"class":"lp-hint",style:"margin:10px 0 8px"},"Shows a Claim reward button that opens one of your IncentiveSwift campaigns. This one saves right away, on the live page too.")]);
        w.appendChild(lpCampaignPick(p.reward_campaign_slug,function(c){
          var b={reward_campaign_slug:c?c.slug:"",reward_campaign_name:c?(c.name||""):""};
          api("/api/v1/funnels/"+p.id,{method:"PUT",body:JSON.stringify(b)}).then(function(){ p.reward_campaign_slug=b.reward_campaign_slug; }).catch(function(e){ window.alert(lpErr(e)); });
        },"No reward")); return w;
      }),panel("set-link","Address",p.url.replace("https://",""),function(){
        var w=lpEl("div",{},[lpEl("p",{style:"margin:12px 0 8px;overflow-wrap:anywhere;font-size:14px"},p.url)]);
        w.appendChild(lpBtn("Copy link",function(ev){ fnCopy(p.url,ev.target); },"btn-o btn-sm"));
        if(p.url_kind==="shared") w.appendChild(lpEl("p",{"class":"lp-hint"},"This is the shared FunnelSwift address. Choose your subdomain or connect your own domain in Settings and this page moves there by itself."));
        return w;
      })];
    }});
}

/* ── super admin: the platform library ───────────────────────────────────────────────────────── */
var LPADMTYPE="";
function lpSwitch(key,label){
  var ck=lpEl("input",{type:"checkbox"}), l=lpEl("label",{"class":"lp-ck",style:"margin:0 0 12px"},[ck,document.createTextNode(label)]); ck.disabled=true;
  api("/api/v1/admin/page-features").then(function(s){ ck.checked=!!s[key]; ck.disabled=false; }).catch(function(){});
  ck.onchange=function(){ var b={}; b[key]=ck.checked; ck.disabled=true; api("/api/v1/admin/page-features",{method:"PUT",body:JSON.stringify(b)}).then(function(){ck.disabled=false;}).catch(function(e){ ck.checked=!ck.checked; ck.disabled=false; window.alert(lpErr(e)); }); };
  return l;
}
function LPTPL(){
  api("/api/v1/admin/page-templates").then(function(d){
    var c=lpHost(), names={}; d.business_types.forEach(function(t){names[t.slug]=t.label;});
    function put(t,b){ return api("/api/v1/admin/page-templates/"+t.id,{method:"PUT",body:JSON.stringify(b)}); }
    function make(b){ var n=window.prompt("Template name",b.name||""); if(!n||!n.trim()) return; b.name=n; b.business_type=b.business_type||LPADMTYPE||"general"; api("/api/v1/admin/page-templates",{method:"POST",body:JSON.stringify(b)}).then(function(t){ LPTPLEDIT(t.id); }).catch(function(e){ window.alert(lpErr(e)); }); }
    function draw(){
      c.innerHTML="";
      c.appendChild(lpEl("div",{"class":"lp-bar"},[lpEl("h3",{},"Page Templates"),lpEl("span",{"class":"lp-gap"}),lpBtn("+ New template",function(){ make({}); },"")]));
      c.appendChild(lpSwitch("landing_pages","Landing pages are available to every workspace"));
      c.appendChild(lpTypes(d.business_types,LPADMTYPE,function(v){ LPADMTYPE=v; draw(); },true));
      var w=lpEl("div",{style:"margin-top:14px"});
      d.templates.filter(function(t){return !LPADMTYPE||t.business_type===LPADMTYPE;}).forEach(function(t){
        var acts=[lpBtn("Edit",function(){LPTPLEDIT(t.id);},""),lpBtn(t.is_published?"Hide":"Publish",function(ev){ ev.target.disabled=true; put(t,{is_published:!t.is_published}).then(function(r){ t.is_published=r.is_published; draw(); }).catch(function(e){ ev.target.disabled=false; window.alert(lpErr(e)); }); }),lpBtn("Copy",function(){ make({name:t.name+" (copy)",from_template:t.id,business_type:t.business_type,description:t.description}); })];
        if(!t.starter) acts.push(lpBtn("Delete",function(){ if(window.confirm('Delete the template "'+t.name+'"? Pages made from it stay.')) api("/api/v1/admin/page-templates/"+t.id,{method:"DELETE"}).then(function(){ d.templates.splice(d.templates.indexOf(t),1); draw(); }).catch(function(e){ window.alert(lpErr(e)); }); },"btn-r"));
        w.appendChild(lpEl("div",{"class":"lp-l"},[lpEl("div",{},[lpEl("b",{},t.name),lpEl("span",{"class":"lp-pill"+(t.is_published?" on":"")},t.is_published?"Published":"Hidden")]),lpEl("p",{},(names[t.business_type]||t.business_type)+(t.description?" · "+t.description:"")),lpEl("div",{"class":"act"},acts)]));
      });
      c.appendChild(w);
    }
    draw();
  }).catch(lpFail);
}
function LPTPLEDIT(id){
  lpHost().appendChild(lpEl("div",{"class":"loading"},"Loading…"));
  Promise.all([api("/api/v1/admin/page-templates/"+id),api("/api/v1/admin/page-templates")]).then(function(a){
    var t=a[0], u="/api/v1/admin/page-templates/"+id;
    lpEditor({title:t.name,doc:t.doc,back:function(){ S("pagetpl"); },
      save:function(doc){ return api(u,{method:"PUT",body:JSON.stringify({doc:doc,name:t.name,description:t.description,business_type:t.business_type})}); },
      tools:function(ed){ return [lpBtn(t.is_published?"Save for every workspace":"Save",function(){ ed.save().catch(function(){}); },"btn-sm")]; },
      extra:function(panel){ return [panel("set-tpl","Template details","Name, description and business type",function(){
        function meta(){ api(u,{method:"PUT",body:JSON.stringify({name:t.name,description:t.description,business_type:t.business_type})}).catch(function(e){ window.alert(lpErr(e)); }); }
        var w=lpFields(t,[["name","Name","text"],["description","Description","area"],["business_type","Business type","choice",a[1].business_types.map(function(b){return [b.slug,b.label];})]],function(){},function(){});
        w.appendChild(lpEl("p",{"class":"lp-hint"},"In any text, {business} becomes the business name, {in_city} becomes \" in Miami\" (or nothing), and {phone} the phone number."));
        w.appendChild(lpEl("div",{"class":"act"},[lpBtn("Save details",meta,"btn-sm")])); return w;
      })]; }});
  }).catch(lpFail);
}

/* ── super admin: demo sites ─────────────────────────────────────────────────────────────────── */
function LDEMO(){
  api("/api/v1/admin/demo-sites").then(function(d){
    var c=lpHost();
    c.appendChild(lpEl("div",{"class":"lp-bar"},[lpEl("h3",{},"Demo Sites ("+d.demos.length+")"),lpEl("span",{"class":"lp-gap"}),lpBtn("+ New demo",function(){ lpDemoNew(d.default_days); },"")]));
    c.appendChild(lpSwitch("prospect_demos","Demo sites are on (off: no new ones, and open links say the demo has ended)"));
    c.appendChild(lpEl("p",{"class":"lp-hint",style:"margin-bottom:12px"},"A private page made for one business from a template. Agent Hub makes these from a prospect's website. Nothing is ever sent to the prospect from here."));
    if(!d.demos.length) c.appendChild(lpEl("div",{"class":"cc"},[lpEl("p",{},"No demos yet.")]));
    d.demos.forEach(function(x){
      var u="/api/v1/admin/demo-sites/"+x.id, seen=x.views?x.views+(x.views===1?" view":" views")+", first on "+lpDate(x.first_viewed_at):"Not viewed yet";
      var when=x.status==="active"?"ends "+lpDate(x.expires_at):x.status==="expired"?"ended "+lpDate(x.expires_at):"now a live page";
      function go(p,o){ return api(u+p,o).then(LDEMO).catch(function(e){ window.alert(lpErr(e)); }); }
      var acts=[];
      if(x.status!=="expired") acts.push(lpEl("a",{"class":"btn btn-o",href:x.url+"?preview=1",target:"_blank",rel:"noopener",style:"text-decoration:none"},"Open"));
      if(x.status==="active") acts.push(lpBtn("Copy link",function(ev){ fnCopy(x.url,ev.target); }));
      if(x.status!=="live"){ acts.push(lpBtn(x.status==="expired"?"Bring back":"Extend",function(){ var n=window.prompt("How many days from today?",String(d.default_days)); if(n) go("/extend",{method:"POST",body:JSON.stringify({days:Number(n)||0})}); })); acts.push(lpBtn("Make this live",function(){ lpGoLive(x); },"")); }
      acts.push(lpBtn("Delete",function(){ if(window.confirm(x.status==="live"?"Remove this demo record? The live page stays.":"Delete this demo? Its link stops working.")) go("",{method:"DELETE"}); },"btn-r"));
      c.appendChild(lpEl("div",{"class":"lp-l"},[lpEl("div",{},[lpEl("b",{},x.business),lpEl("span",{"class":"lp-pill"+(x.status==="active"?" on":x.status==="expired"?" warn":"")},x.status==="active"?"Active":x.status==="expired"?"Ended":"Live")]),lpEl("p",{},seen+" · "+when+" · "+x.template),lpEl("div",{"class":"act"},acts)]));
    });
  }).catch(lpFail);
}
function lpGoLive(x){
  O("Make this live: "+x.business,function(){
    var sel=lpEl("select",{"class":"lp-in","aria-label":"Workspace"}); sel.appendChild(lpEl("option",{value:""},"Loading workspaces…"));
    $("mb").appendChild(lpEl("p",{style:"font-size:14px;line-height:1.6;margin-bottom:12px"},"Pick the workspace of the business that signed up. The page is published there right away, the demo notice goes, and its form starts sending leads to them. The demo link then opens the live page."));
    $("mb").appendChild(sel);
    api("/api/v1/tenants").then(function(d){ var l=Array.isArray(d)?d:(d.data||d.tenants||[]); sel.innerHTML=""; sel.appendChild(lpEl("option",{value:""},"Pick a workspace")); l.filter(function(t){return t.slug!=="system"&&t.status!=="inactive";}).sort(function(a,b){return String(a.name).localeCompare(String(b.name));}).forEach(function(t){ sel.appendChild(lpEl("option",{value:t.id},t.name)); }); }).catch(function(e){ showMsg(lpErr(e),"me"); });
    var go=lpBtn("Publish it there",function(){
      if(!sel.value){ showMsg("Pick a workspace first.","me"); return; }
      go.disabled=true; api("/api/v1/admin/demo-sites/"+x.id+"/make-live",{method:"POST",body:JSON.stringify({workspace_id:sel.value})}).then(function(r){ showMsg("Live at "+r.page_url,"mk"); LDEMO(); }).catch(function(e){ go.disabled=false; showMsg(lpErr(e),"me"); });
    },"");
    $("mf").appendChild(lpBtn("Close",C)); $("mf").appendChild(go);
  });
}
function lpDemoNew(days){
  O("New demo site",function(){
    var o={days:String(days)}, box=lpEl("div",{"class":"lp-f",style:"border:0;padding:0"},"Loading templates…"); $("mb").appendChild(box);
    api("/api/v1/page-templates").then(function(d){
      var pick=d.templates.map(function(t){return [t.id,t.name];}); o.template_id=pick.length?pick[0][0]:"";
      box.textContent=""; box.appendChild(lpFields(o,[["business","Business name","text"],["template_id","Template","choice",pick],["city","City","text"],["phone","Phone","text"],["logo","Logo","image"],["primary_color","Main color, for example #0055aa","text"],["services","Services, one per line","lines"],["days","Days until it ends","text"]],function(){},function(){}));
    }).catch(function(e){ showMsg(lpErr(e),"me"); });
    var go=lpBtn("Make demo site",function(){
      go.disabled=true; var b=JSON.parse(JSON.stringify(o)); b.days=Number(o.days)||0;
      api("/api/v1/admin/demo-sites",{method:"POST",body:JSON.stringify(b)}).then(function(r){ if(r.notes&&r.notes.length){ showMsg("Made. "+r.notes.join(" "),"mk"); } else C(); LDEMO(); }).catch(function(e){ go.disabled=false; showMsg(lpErr(e),"me"); });
    },"");
    $("mf").appendChild(lpBtn("Close",C)); $("mf").appendChild(go);
  });
}
