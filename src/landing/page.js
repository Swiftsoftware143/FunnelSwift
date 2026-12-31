(function(){
  var f=document.getElementById('lp-form'); if(!f) return;
  var send=document.getElementById('lp-send'), err=document.getElementById('lp-err');
  var slug=document.body.getAttribute('data-slug'), demo=document.body.hasAttribute('data-demo');
  var label=send.textContent, box=f.parentNode;
  function done(text,extra){
    box.textContent='';
    var h=document.createElement('h2'); h.setAttribute('tabindex','-1'); h.textContent=text; box.appendChild(h);
    if(extra) box.appendChild(extra);
    h.focus();
  }
  function fail(text,el){ err.textContent=text; if(el) el.focus(); }
  f.addEventListener('submit',function(ev){
    ev.preventDefault(); err.textContent='';
    var body={}, stop=false;
    Array.prototype.forEach.call(f.querySelectorAll('[data-k]'),function(el){
      if(stop) return;
      var v=el.value.trim();
      if(el.type==='email' && v && !/^[^@\s]+@[^@\s]+\.[^@\s]{2,}$/.test(v)){ stop=true; fail('Please check the email address. It should look like name@example.com.',el); return; }
      if(!v && el.required){ stop=true; fail('Please fill in "'+el.getAttribute('data-q')+'".',el); return; }
      if(v) body[el.getAttribute('data-k')]=v;
    });
    if(stop) return;
    var em=body.email||'';
    if(demo){ var p=document.createElement('p'); p.className='sm'; p.textContent='This is a demo, so nothing was sent or saved. On your live page, this goes straight to you.'; done(f.getAttribute('data-thanks'),p); return; }
    if(!slug) return;
    body.website=(document.getElementById('lp-website')||{}).value||'';
    try{
      var q=new URLSearchParams(location.search);
      ['utm_source','utm_medium','utm_campaign','utm_content','utm_term','product'].forEach(function(k){ var v=q.get(k); if(v) body[k]=v; });
      body.referrer_url=document.referrer||'';
    }catch(e){}
    send.disabled=true; send.textContent='Sending…';
    fetch('/funnel/'+encodeURIComponent(slug)+'/submit',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)})
    .then(function(r){ return r.json().catch(function(){return {};}).then(function(j){ return {ok:r.ok,j:j}; }); })
    .then(function(o){
      if(!o.ok) throw new Error(o.j.message||o.j.error||'That could not be sent. Please try again.');
      done(f.getAttribute('data-thanks')); reward(em);
    }).catch(function(e){
      send.disabled=false; send.textContent=label; fail(e.message||'That could not be sent. Please try again.');
    });
  });
  /* Claim reward: the page's one IncentiveSwift campaign, opened with the email just given. */
  function reward(email){
    var u='/funnel/'+encodeURIComponent(slug)+'/reward';
    fetch(u).then(function(r){return r.ok?r.json():null;}).then(function(d){
      var c=d&&d.reward; if(!c||!c.link) return;
      var a=document.createElement('a'); a.className='btn'; a.href=c.link; a.target='_blank'; a.rel='noopener';
      a.textContent='Claim reward'+(c.name?': '+c.name:'');
      a.addEventListener('click',function(){ fetch(u,{method:'POST',keepalive:true,headers:{'Content-Type':'application/json'},body:JSON.stringify({email:email})}).catch(function(){}); });
      box.appendChild(a);
    }).catch(function(){});
  }
})();
