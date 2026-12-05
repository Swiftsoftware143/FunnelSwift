/* Workspace brand colour, applied to the console (uniformity pass 2026-12-05).
   Settings -> Email branding already stores a brand colour per workspace, but it only tinted
   transactional mail: a workspace branded red still got the stock indigo console, which is the
   "default purple" the uniformity baseline forbids. One read on boot now drives every chrome
   token from that same stored value, and rewrites the exact indigo literal that the older
   modules carry inline. A workspace with no colour set keeps FunnelSwift's own indigo. */
(function(){
  function hexToRgb(h){var m=/^#?([0-9a-f]{6})$/i.exec(h||"");return m?[parseInt(m[1].slice(0,2),16),parseInt(m[1].slice(2,4),16),parseInt(m[1].slice(4,6),16)]:null;}
  function rgbToHex(r){return "#"+r.map(function(v){v=Math.max(0,Math.min(255,Math.round(v)));return ("0"+v.toString(16)).slice(-2);}).join("");}
  function mix(hex,other,ratio){var a=hexToRgb(hex),b=hexToRgb(other);if(!a||!b)return hex;return rgbToHex([0,1,2].map(function(i){return a[i]*ratio+b[i]*(1-ratio);}));}
  function sweep(root){
    if(!root||!root.querySelectorAll)return;
    var els=root.querySelectorAll('[style*="#4f46e5" i]');
    for(var i=0;i<els.length;i++){var s=els[i].getAttribute("style");if(s&&/#4f46e5/i.test(s))els[i].setAttribute("style",s.replace(/#4f46e5/gi,"var(--primary)"));}
  }
  function applyBrand(c){
    var root=document.documentElement.style;
    root.setProperty("--primary",c);
    root.setProperty("--nav-bg",mix(c,"#0b1020",0.30));
    root.setProperty("--nav-ink",mix(c,"#ffffff",0.22));
    root.setProperty("--nav-sec",mix(c,"#ffffff",0.35));
    var ct=document.getElementById("ct");
    if(ct){sweep(ct);if(window.MutationObserver){new MutationObserver(function(){sweep(ct);}).observe(ct,{childList:true,subtree:true});}}
  }
  function boot(){
    var t=null;try{t=localStorage.getItem("ws_fs_token");}catch(e){}
    if(!t)return;
    fetch("/api/v1/settings",{headers:{Authorization:"Bearer "+t}}).then(function(r){return r.ok?r.json():null;}).then(function(d){
      if(!d)return;
      var list=Array.isArray(d)?d:((d&&d.settings)||[]),row=null;
      for(var i=0;i<list.length;i++){if(list[i]&&list[i].key==="email_branding"){row=list[i];break;}}
      var c=row&&row.value&&row.value.brand_color;
      if(!/^#[0-9a-f]{6}$/i.test(c||""))return;
      applyBrand(c);
    }).catch(function(){});
  }
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",boot);else boot();
})();
