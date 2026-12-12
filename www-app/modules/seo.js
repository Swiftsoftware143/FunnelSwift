function LSEO(){
  if(!U||!U.is_admin) return; // platform console: refused in S() via ADMIN_ONLY (kanban t_619533e2)
  api("/api/v1/seo/settings").then(function(d){
    var seo=(d&&typeof d==="object")?d:{};
    var fields=[
      {k:"site_name",l:"Site Name",ph:"FunnelSwift",dc:"Shown in browser tabs & Open Graph"},
      {k:"description",l:"Meta Description",ph:"Micro pages (hero & offer pages), bio links, and digital business cards for lead generation and affiliate marketing.",dc:"155-160 chars. Appears in search results."},
      {k:"keywords",l:"Meta Keywords",ph:"micro page, hero page, offer page, bio link, digital business card, lead generation, affiliate marketing",dc:"Comma-separated."},
      {k:"og_image",l:"Open Graph Image URL",ph:"https://funnelswift.net/assets/og-banner.png",dc:"Shown when shared on Facebook/LinkedIn/Slack. 1200x630px."},
      {k:"twitter_handle",l:"Twitter/X Handle",ph:"@funnelswift",dc:"Twitter card attribution (include @)."},
      {k:"google_analytics",l:"Google Analytics ID",ph:"G-XXXXXXXXXX",dc:"GA4 or Universal Analytics tracking id; injected on every public card."},
      {k:"facebook_pixel",l:"Facebook Pixel ID",ph:"1234567890",dc:"Pixel id used for conversion tracking."},
      {k:"site_verification",l:"Google Site Verification",ph:"verification-token-from-google",dc:"Content value from Google Search Console."}
    ];
    var h='<div class="cc"><h3>SEO Settings</h3>';
    h+='<p style="color:#64748b;font-size:12px;margin-bottom:12px">Injected into every public card, funnel and page. Admin only.</p>';
    h+='<div id="seo-grid" style="display:grid;grid-template-columns:1fr 1fr;gap:12px">';
    fields.forEach(function(f){
      h+='<div style="border:1px solid #e2e8f0;border-radius:8px;padding:12px"><label style="font-size:12px;font-weight:600;color:#475569;display:block;margin-bottom:4px">'+f.l+'</label>';
      h+='<p style="font-size:10px;color:#94a3b8;margin-bottom:6px">'+f.dc+'</p>';
      h+='<input id="seo-'+f.k+'" value="'+X(seo[f.k]||"")+'" placeholder="'+f.ph+'" style="width:100%;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px;font-family:inherit"></div>';
    });
    h+='</div>';
    var schema=(seo.schema_type&&typeof seo.schema_type==="object")?seo.schema_type:{};
    var schemaTypes=["Organization","LocalBusiness","SoftwareApplication"];
    var cur=schema["@type"]||"SoftwareApplication";
    h+='<div style="margin-top:14px;border:1px solid #e2e8f0;border-radius:8px;padding:14px"><label style="font-size:12px;font-weight:600;color:#475569">Schema Markup Type</label>';
    h+='<p style="font-size:10px;color:#94a3b8;margin-bottom:6px">Structured data injected into every public page.</p>';
    h+='<select id="seo-schema_type" aria-label="Schema type" style="width:240px;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px">';
    schemaTypes.forEach(function(t){ h+='<option value="'+t+'"'+(cur===t?" selected":"")+'>'+t+'</option>'; });
    h+='</select>';
    h+='<div style="display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-top:8px">';
    [{k:"company_name",l:"Company Name",ph:"FunnelSwift"},{k:"company_logo",l:"Logo URL",ph:"https://funnelswift.net/logo.png"},{k:"company_address",l:"Address",ph:"123 Main St, City, State"},{k:"company_phone",l:"Phone",ph:"+1-555-555-5555"},{k:"company_email",l:"Email",ph:"hello@funnelswift.net"}].forEach(function(cf){
      h+='<div><label style="font-size:11px;color:#64748b">'+cf.l+'</label><input id="seo-'+cf.k+'" value="'+X(schema[cf.k]||"")+'" placeholder="'+cf.ph+'" style="width:100%;padding:6px 8px;border:1px solid #d1d5db;border-radius:6px;font-size:12px;font-family:inherit"></div>';
    });
    h+='</div></div>';
    h+='<div style="margin-top:16px;display:flex;gap:8px;align-items:center"><button class="btn" onclick="SEOSave()">Save All</button><span id="seo-msg" class="msg"></span></div>';
    h+='<hr style="margin:20px 0;border-color:#e2e8f0"><h3 style="font-size:14px;margin-bottom:8px">Public pages</h3>';
    h+='<p style="font-size:12px;color:#64748b"><a href="/api/v1/seo/sitemap.xml" target="_blank" style="color:#4f46e5">View your sitemap</a> — generated from your cards and funnels</p>';
    h+='<p style="font-size:12px;color:#64748b"><a href="/robots.txt" target="_blank" style="color:#4f46e5">View crawl rules</a> — tells search engines what to index</p></div>';
    $("ct").innerHTML=h;
  }).catch(function(e){ $("ct").innerHTML='<div class="cc"><h3>SEO Settings</h3><p class="msg me">Failed to load SEO settings: '+X(e.message||e)+'</p></div>'; });
}
function SEOSave(){
  var keys=["site_name","description","keywords","og_image","twitter_handle","google_analytics","facebook_pixel","site_verification"];
  var payload={}, msg=$("seo-msg");
  keys.forEach(function(k){ var el=$("seo-"+k); if(el&&el.value.trim()) payload[k]=el.value.trim(); });
  var st=$("seo-schema_type");
  if(st&&st.value){
    // The pre-fix duplicate double-encoded this (JSON.stringify into a string field), which the
    // seo_inject_tags reader then emitted as a JSON-LD <script> whose body was a quoted string —
    // not a valid node. Send the OBJECT: the route stores serde_json::to_string(v) either way and
    // value_from_text parses it back, so the round trip is a real JSON-LD object.
    var gn=$("seo-company_name"), gl=$("seo-company_logo"), ga=$("seo-company_address"),
        gp=$("seo-company_phone"), ge=$("seo-company_email");
    var schema={"@type":st.value,"name":(gn&&gn.value.trim())||"FunnelSwift"};
    if(gl&&gl.value.trim()) schema.logo=gl.value.trim();
    if(st.value==="LocalBusiness"||st.value==="Organization"){
      if(ga&&ga.value.trim()) schema.address={streetAddress:ga.value.trim()};
      if(gp&&gp.value.trim()) schema.telephone=gp.value.trim();
      if(ge&&ge.value.trim()) schema.email=ge.value.trim();
    }
    payload.schema_type=schema;
  }
  if(msg){ msg.className="msg mi"; msg.textContent="Saving..."; }
  api("/api/v1/seo/settings",{method:"PUT",body:JSON.stringify(payload)}).then(function(){
    if(msg){ msg.className="msg ms"; msg.textContent="SEO settings saved."; setTimeout(function(){msg.className="msg"},3000); }
  }).catch(function(e){ if(msg){ msg.className="msg me"; msg.textContent=e.message||"Save failed"; } });
}
