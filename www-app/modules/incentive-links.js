// IncentiveSwift campaign links — the CONNECTED workspace's campaigns, ready to send.
//
// Why this screen exists (David, 2026-12-10): FunnelSwift is capture. Someone at an event needs to
// put a campaign in front of a person in seconds, and that means a LINK they can paste into a text or
// an email. Nothing here edits a campaign, and nothing here is FunnelSwift's own campaign records —
// these are the IncentiveSwift campaigns of the workspace that CONNECTED the two apps.
//
// Two rules this file is built around:
//   * GATED BY THE CONNECTION, not by the tab: the tab only appears once /api/v1/incentiveswift/campaigns
//     answers, and that route resolves the caller's OWN tenant key server-side. A workspace with no
//     connection gets a sentence telling it how to connect — never an empty list that reads as
//     "you have no campaigns".
//   * THE BROWSER NEVER HOLDS THE BEARER: the list comes from FunnelSwift's own API, so the loyalty
//     account's key is not sitting in a page a shared laptop could scroll back to.

function LILINKS(){
  var c=$("ct");
  c.innerHTML='<div class="cc">'
    +'<h3 style="margin:0">Campaign links</h3>'
    +'<p style="color:#64748b;font-size:13px;margin:6px 0 0">Live campaigns from the IncentiveSwift '
    +'account this workspace connected. Open one, or copy its link and send it. This screen only reads '
    +'— a campaign is edited in IncentiveSwift.</p>'
    +'<div id="il-msg" style="display:none;margin-top:12px;font-size:13px"></div>'
    +'<div id="il-list" style="margin-top:16px"><div class="loading">Loading...</div></div>'
    +'</div>';

  var msg=function(t,ok){
    var m=$("il-msg"); if(!m) return;
    m.style.display=t?"block":"none";
    m.style.color=ok?"#166534":"#b91c1c";
    m.textContent=t||"";
  };

  var badge=function(s){
    var v=(s||"").toLowerCase();
    var bg=v==="active"?"#dcfce7":(v==="paused"?"#fef3c7":(v==="completed"?"#e0e7ff":"#f1f5f9"));
    var fg=v==="active"?"#166534":(v==="paused"?"#92400e":(v==="completed"?"#3730a3":"#475569"));
    return '<span style="background:'+bg+';color:'+fg+';padding:2px 9px;border-radius:10px;font-size:11px;font-weight:600">'+X(v||"draft")+'</span>';
  };

  function copy(text,btn){
    var done=function(){var t=btn.textContent;btn.textContent="Copied";setTimeout(function(){btn.textContent=t;},1400);};
    if(navigator.clipboard&&navigator.clipboard.writeText){
      navigator.clipboard.writeText(text).then(done,function(){fallback();});
    } else { fallback(); }
    function fallback(){
      // Older mobile browsers (and http origins) refuse the async clipboard; a selected input plus
      // execCommand is ugly but it is the difference between "copied" and "nothing happened".
      var i=document.createElement("textarea");
      i.value=text; document.body.appendChild(i); i.select();
      try{ document.execCommand("copy"); done(); }catch(e){ msg("Copy failed — select the link and copy it by hand.",false); }
      document.body.removeChild(i);
    }
  }

  function render(rows){
    var l=$("il-list"); if(!l) return;
    if(!rows.length){
      l.innerHTML='<div class="card"><p style="margin:0;color:#64748b">This IncentiveSwift account has '
        +'no campaigns yet. Create one in IncentiveSwift, then it appears here.</p></div>';
      return;
    }
    l.innerHTML=rows.map(function(r){
      var link=r.link||"";
      return '<div class="card" style="margin-bottom:10px">'
        +'<div style="display:flex;justify-content:space-between;align-items:flex-start;gap:10px;flex-wrap:wrap">'
        +'<div><strong>'+X(r.name||"Untitled campaign")+'</strong> '+badge(r.status)+
        ' <span style="color:#94a3b8;font-size:12px">'+X(r.type||"")+'</span></div>'
        +'</div>'
        +(link
          // The LINK is the point of this screen, so it is a real, tappable anchor — not text in a
          // box and not only a copy button. It opens in a new tab so the person can send it without
          // losing the list they were reading (David, 2026-12-10: "it should be clickable").
          ? '<div style="margin-top:10px">'
            +'<div style="font-size:11px;color:#94a3b8;letter-spacing:.5px;margin-bottom:3px">LINK</div>'
            +'<a href="'+X(link)+'" target="_blank" rel="noopener" '
            +'data-il-link="'+X(link)+'" '
            +'style="color:#1f6feb;font-size:14px;word-break:break-all;text-decoration:underline">'
            +X(link)+'</a>'
            +'</div>'
            +'<div style="margin-top:10px"><button class="btn btn-o" data-il-copy="'+X(link)+'">Copy link</button></div>'
          : '<p style="color:#b91c1c;font-size:13px;margin:8px 0 0">This campaign has no public link yet.</p>')
        +'</div>';
    }).join("");
    Array.prototype.forEach.call(l.querySelectorAll("[data-il-copy]"),function(b){
      b.onclick=function(){ copy(b.getAttribute("data-il-copy"), b); };
    });
  }

  msg("",true);
  api("/api/v1/incentiveswift/campaigns").then(function(d){
    var rows=(d&&d.campaigns)||[];
    render(rows);
  }).catch(function(e){
    var l=$("il-list"); if(l) l.innerHTML="";
    msg((e&&e.message)||"Campaign links could not be loaded.",false);
    var box=$("il-list");
    if(box){
      box.innerHTML='<div class="card"><p style="margin:0 0 10px">Campaign links appear here once this '
        +'workspace is connected to IncentiveSwift.</p>'
        +'<button class="btn" onclick="S(\'integrations\')">Open Integrations</button></div>';
    }
  });
}

// The tab is hidden until the connection answers, so a workspace that never connected never sees a
// dead door. Runs once on boot; a failure (offline, 401) simply leaves it hidden.
(function(){
  function reveal(){
    var a=document.getElementById("nav-ilinks");
    if(!a) return;
    api("/api/v1/incentiveswift/campaigns").then(function(){
      a.style.display="";
    }).catch(function(){});
  }
  if(document.readyState==="loading") document.addEventListener("DOMContentLoaded",reveal);
  else reveal();
})();
