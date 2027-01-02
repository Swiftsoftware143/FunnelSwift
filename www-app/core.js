
/* FunnelSwift Dashboard — All functions with DOM-based event handling */
/* No inline onclick escaping — zero-bug approach */

var T=localStorage.getItem("ws_fs_token")||"", U=null;
/* NIGHT MODE (2026-11-21). The switch sits in the sidebar footer beside Sign Out and always
   names the action it will take, so nobody has to guess which half is on. */
/* ONE CHOICE, THREE HOSTS (2026-11-22). fs_theme was per-origin localStorage, so a choice made
   on app.funnelswift.net died at admin.funnelswift.net. The cookie on .funnelswift.net is the
   shared record; the host-only twin is dropped first so it cannot shadow the shared one. */
function fsThemeCookie(v){
  try{document.cookie='fs_theme=;path=/;max-age=0';}catch(e){}
  try{document.cookie='fs_theme='+v+';domain=.funnelswift.net;path=/;max-age=31536000;SameSite=Lax';}catch(e){}
}
function fsThemeApply(name){
  var t=(name==='dark')?'dark':'light';
  try{document.documentElement.setAttribute('data-theme',t);}catch(e){}
  try{localStorage.setItem('fs_theme',t);}catch(e){}
  fsThemeCookie(t);
  var lab=document.getElementById('fsThemeLabel');
  if(lab) lab.textContent=(t==='dark')?'Day mode':'Night mode';
  var ico=document.getElementById('fsThemeIcon');
  if(ico) ico.textContent=(t==='dark')?'☀️':'🌙';
}
function fsThemeToggle(){fsThemeApply(document.documentElement.getAttribute('data-theme')==='dark'?'light':'dark');}
document.addEventListener('DOMContentLoaded',function(){try{fsThemeApply(document.documentElement.getAttribute('data-theme')||'light');}catch(e){}});


/* SESSION HANDOFF TO THE MAIL CLIENT (2026-11-20). The Inbox card's sentence promises "the same
   account — there is nothing to sign in to twice", and the door dropped the customer on a login form
   on another host with a password they only ever saw once, in the welcome email (measured live on
   app.funnelswift.net -> inbox.funnelswift.net: "Log In"). The console now hands the SAME session over
   the way the marketing signup already does: in the URL FRAGMENT (#token=...), which a browser never
   sends to the server, so it cannot reach an nginx access log or a Referer header. The mail client
   stores it as its own session and strips the fragment before its first render.
   DELEGATED, in the capture phase, because the Inbox pane is re-rendered on every tab switch — a
   one-time binding on the anchor would die with the first repaint. */
document.addEventListener("click", function(ev){
  var a = ev.target && ev.target.closest ? ev.target.closest("#inboxOpen") : null;
  if(!a) return;
  var tok = "";
  try { tok = localStorage.getItem("ws_fs_token") || ""; } catch(e) {}
  if(tok) a.href = "https://inbox.funnelswift.net/#token=" + encodeURIComponent(tok);
}, true);

/* kanban cron-1016 — the workspace's own counts from GET /api/v1/me/usage, beside the plan
   allowances the dashboard already renders. Declared with the shell so the dashboard's
   paintPlan can repaint when either read lands. */
var USG=null;
/* Can this installation take money for a plan RIGHT NOW? GET /api/v1/checkout/status answers from
   the same resolution the sale uses, so this cannot drift from the arm that charges. Measured
   2026-10-25: `payment_providers` held 0 rows, every Upgrade press on this install was refused
   503 `payment_provider_not_configured`, and the plan card still invited the press with no hint —
   the customer learned the truth only after clicking. null = not read yet (say nothing). */
var PAYCFG=null;
/* The most bytes an image the two pickers accept may carry — the server's
   `image_store::MAX_IMAGE_BYTES` (2 MB minus a 64 KB multipart-framing reserve). Checking the SAME
   number is what makes the friendly message the one a customer sees: over it the handler refuses
   400, and above the whole 2 MB request envelope axum refuses the body with a bare 413 before any
   handler runs (measured 2026-10-08, kanban t_c06a32eb). */
var MAXIMG=2031616;

/* ── CONSOLE NAV (David fleet rule 2026-12-15): a segmented mode-switch [ My Workspace | Admin ],
   a flat 3-section user menu, and a 6-pillar admin accordion (collapsed by default, active pillar
   open). Profile lives in the avatar menu, not the nav. Admin is refused here AND server-side. */
function setConsoleMode(mode){
  if(mode!=='admin') mode='workspace';
  if(mode==='admin' && !(U && U.is_admin)) return;   // a non-admin can never enter Admin mode
  document.body.classList.toggle('mode-admin', mode==='admin');
  var sw=document.getElementById('consoleModeSwitch');
  if(sw){ sw.querySelectorAll('.mode-btn').forEach(function(b){ b.classList.toggle('active', b.getAttribute('data-mode')===mode); }); }
  try{ localStorage.setItem('fs_mode', mode); }catch(e){}
}
function initConsoleMode(){
  var sw=document.getElementById('consoleModeSwitch');
  if(sw) sw.style.display = (U && U.is_admin) ? 'flex' : 'none';
  var saved='workspace';
  try{ saved = (localStorage.getItem('fs_mode')==='admin') ? 'admin' : 'workspace'; }catch(e){}
  setConsoleMode((U && U.is_admin) ? saved : 'workspace');
}
/* one pillar open at a time: toggleGroup collapses its siblings; syncAccordions opens whichever
   pillar holds the active screen and collapses the rest (all collapse when the screen is a
   workspace tab). */
function toggleGroup(gid){
  var el=document.getElementById(gid);
  if(!el) return;
  var open=el.classList.contains("open");
  document.querySelectorAll("#admin-menu .nav-accordion.open").forEach(function(x){ if(x.id!==gid) x.classList.remove("open"); });
  if(open){ el.classList.remove("open"); }
  else { el.classList.add("open"); }
}
function syncAccordions(tab){
  document.querySelectorAll("#admin-menu .nav-accordion").forEach(function(acc){
    if(acc.querySelector('[data-tab="'+tab+'"]')) acc.classList.add("open");
    else acc.classList.remove("open");
  });
}
/* avatar menu (Profile / Sign Out) in the header — closes when a click lands outside it. */
function toggleUserMenu(){
  var m=document.getElementById('userMenu');
  if(!m) return;
  var show = m.style.display !== 'block';
  m.style.display = show ? 'block' : 'none';
}
document.addEventListener('click', function(ev){
  var m=document.getElementById('userMenu');
  if(!m || m.style.display!=='block') return;
  if(!(ev.target && ev.target.closest && ev.target.closest('.udrop'))) m.style.display='none';
});

/* ═══ INLINE HELP SYSTEM — slide-out panel with per-section tips ═══ */
var helpContent={
  "mcp":'<h4>MCP \u2014 connect your AI tools</h4><p>Point an MCP client (Claude Desktop, Cursor, Hermes, or your own agent) at the endpoint on this screen and it can <strong>read</strong> this workspace\u2019s data. Every tool is a read-only SELECT: there is no write tool, no free-form SQL door, and operator-wide tools are refused for a workspace key. The token is this workspace\u2019s own API key, shown by prefix; one click on View shows the whole key and every view is recorded, and Copy puts it on your clipboard without showing it. If no active key is listed, create one on the Settings screen first.</p>',
  "playbooks":'<h4>Playbooks</h4><p>A playbook is a standing strategy this workspace runs, stored as a record rather than code. Each one has ONE goal (a metric and a target), an audience rule, a sequence of steps (wait, then send over email or SMS), and the conditions that stop it: a purchase, an opt-out, a reply, or you stopping it by hand.</p><ul><li><strong>Switch on / Switch off</strong> &mdash; off stops NEW enrolments; somebody already part-way through keeps the rest of what was promised. It saves at once, and the switch appears in the version history.</li><li><strong>Last 30 days</strong> &mdash; how many people enrolled, how many are still running, how many a stop condition ended, and how far the goal has moved. A message counts only once the provider accepted it; an outcome counts only when a real event says so.</li><li><strong>Open</strong> &mdash; the whole record as editable text. <strong>Save as new version</strong> writes a new version; the old one stays in the history below, and anything already running keeps the version it started on. Nothing is deployed.</li><li><strong>Incoming events</strong> &mdash; the address to give whoever owns your checkout or phone system. Post one JSON event per change; the event id they send is the idempotency key, so their retries never send a second message.</li><li><strong>Send a test event</strong> &mdash; posts a real event through the same door a partner uses. It lands in the inbox and the runner picks it up within 30 seconds.</li></ul>',
  "campaigns":'<h4>Campaigns</h4><p>The campaigns this workspace runs, newest first. Each row carries a name, a type (for example <code>email</code>), a status and an optional description.</p><ul><li><strong>+ New campaign</strong> &mdash; name it, pick a type and a status, then <strong>Create campaign</strong>.</li><li><strong>Edit</strong> changes any of those fields; <strong>Delete</strong> removes the campaign for good and asks first.</li><li>Status is yours to set: <code>draft</code>, <code>active</code>, <code>paused</code> or <code>completed</code>. This screen records what your team is running &mdash; it does not send anything.</li></ul>',
  "analytics":'<h4>Analytics</h4><p>Views, clicks, shares and exits for every card in this workspace, plus the visitors counted once per session. The table ranks your cards by views, so you can see which one earns the traffic. A card with no traffic yet does not appear until it is viewed. <strong>Analytics is part of the paid plans</strong> — on the free plan this screen shows the plans instead.'
  +'<p><strong>One card at a time.</strong> Every card has an <strong>Analytics</strong> button. It opens that card\'s own numbers: views, clicks, shares, unique visitors, views today and this week, a day-by-day table, where the views came from, and what visitors did. The same panel holds the <strong>campaign labels</strong> (source, medium, campaign, content, term) that are saved on the card, and the <strong>tracking link</strong> to share \u2014 the labels ride in that link\'s query string, so each visit it brings is filed under them and shows up in the labelled-visits list. Saving re-reads the link from the server, so the link shown is the one stored.</p>',
  "insights":'<h4>Insights</h4><p>Which traffic source actually converts, measured from your own leads. Pick 7, 30 or 90 days; every lead counts under the <strong>source</strong> recorded when it was captured &mdash; give each channel its own link slug and the comparison is per channel. A lead with no source is counted as <code>(direct)</code>, so the rows always add up to the window total.</p><ul><li><strong>Converted</strong> counts leads whose status is <code>converted</code>. <code>qualified</code> is interest, not a customer, so it is not counted here.</li><li><strong>Day by day</strong> is every day in the window that captured at least one lead; <strong>Where they stand</strong> is the status mix of the same leads.</li></ul>',
  "dashboard":'<h4>Dashboard</h4><p>Your command center. Total leads, new today, conversion rates, and active cards at a glance. Click any stat to drill in.</p><p>A webhook that has stopped reaching its endpoint paints a red card at the top of this screen, naming it and the HTTP answer it got: your leads are still saved here, but the other system is not being told about them until the address is fixed (open <strong>Webhooks</strong> and press <strong>Test</strong>).</p>',
  "leads":'<h4>Leads</h4><p>All captured leads in one place. <strong>Check the box</strong> next to leads and use the <strong>Bulk Actions</strong> bar to delete, tag, or export multiple leads at once.</p><ul><li>Click a lead to view/edit details</li><li>Use <strong>Tags</strong> to organize — admin-managed system tags are shared with every account</li><li><strong>Status</strong> tracks progress (the leads list badge and the Edit modal both edit it): new → contacted → qualified → converted → lost. The tenant pipeline on the <strong>Lead Stages</strong> screen is a separate field (Stage).</li><li><strong>Import CSV / Export CSV</strong> &mdash; both buttons use the same columns (Name, Email, Phone, Company, Source, Stage, Status, Score, Notes), so a file you exported can be imported back. Import is part of the plan&rsquo;s import/export entitlement (Agency): it refuses before writing a single row when the plan does not carry it or the file would not fit, and it reports how many rows were new, already present, or unreadable.</li></ul>',
  "cards":'<h4>Kinetic Cards</h4><p>Your digital business cards, bio links, landing pages, and micro pages. Every card has a public URL, and they all live on the card host — <b>www.kntcrd.com</b> — not on the address you are signed in to:</p><ul><li><code>www.kntcrd.com/slug</code> — Kinetic Card (original)</li><li><code>www.kntcrd.com/b/slug</code> — Bio Link</li><li><code>www.kntcrd.com/c/slug</code> — Digital Business Card</li><li><code>www.kntcrd.com/m/slug</code> — Micro Page</li></ul><p><strong>+ New Card</strong> opens the template gallery — choose from 87 templates. Click a card to preview, edit, or copy its URL. The branding badge at the bottom auto-adjusts: a <code>/c/</code> card says "Claim your own Digital Business Card →" while a <code>/b/</code> card says "Claim your own Bio Link →". <strong>Free plans:</strong> 1 card, 8 templates. <strong>Paid:</strong> 500+ cards, all 87 templates.</p>',
  "tags":'<h4>Tags</h4><p>Create and manage tags to organize your leads. Tags can be regular labels or <strong>System Tags</strong> created by an admin and shared with every account.</p><ul><li><strong>+ New tag</strong> — create a tag with a color</li><li><strong>System Tags</strong> are admin-managed and shared across all tenants — they do not provision anything in other apps</li></ul>',
  "tg":'<h4>Tag Groups</h4><p>Group related tags together for cleaner organization. Name your group and select which tags belong to it.</p>',
  "tagrules":'<h4>Tag Automation</h4><p>Rules that change a lead for you the moment a trigger tag goes on it. The rule runs on the server as the tag is applied, so a lead form, a card scan, a bulk action or the API all set it off \u2014 there is nothing to run by hand.</p><ul><li><strong>Create rule</strong> picks the trigger tag, what happens (<strong>also add a tag</strong>, <strong>remove a tag</strong>, or <strong>replace every tag with one</strong>) and the tag it acts on.</li><li>The switch in <strong>Active</strong> pauses a rule without deleting it; <strong>Delete</strong> removes it for good. A paused rule is skipped.</li><li>The shared rules the platform ships (for example &quot;Sold removes Qualified&quot;) are managed centrally and still run for your leads; the rules you write apply to this workspace only.</li><li><strong>Recent tag changes</strong> lists every tag added or removed on your leads, newest first, including the ones a rule made.</li></ul>',
  "apr":'<h4>Products to Promote</h4><p>The products you can promote as an affiliate. Each row shows its category, price and the commission you earn. Contact an admin to change the catalogue.</p>',
  "ap":'<h4>Affiliate Products</h4><p>The platform affiliate product catalogue. Each product has a name, price and commission rate.</p><p><strong>Type:</strong> Product (physical/digital) or Service (consulting, cleaning, etc.) — pick the right type when creating.</p>',
  "integrations":'<h4>Integration Center</h4><p>Connect FunnelSwift to the tools you use. Each card is a provider from the live catalogue — enter your own provider key (BYOK), add a Base URL when the provider needs one, then <strong>Connect</strong>. <strong>Test connection</strong> probes the provider for real (CoreSwift: queries the hub).</p><ul><li><strong>CoreSwift CRM</strong> — native and inbound: switch lead sync on for this workspace and every captured lead is pushed into CoreSwift as a contact, in the list and with the tags you pick. Off by default; a capture always succeeds locally.</li><li><strong>Coming Soon</strong> cards are listed for information only — FunnelSwift has no code that reads their key yet, so the card has no key box and the API refuses one.</li><li><strong>Set up elsewhere</strong> cards are read from another screen: the email rows (SMTP / Mailgun / SendGrid / Sendiio) use the Email Provider setting, which you set for <strong>this workspace</strong> in <strong>Settings → Email provider</strong> (the link on the card takes you there).</li><li><strong>Keys are per-workspace</strong> and read back masked — the raw key is never returned.</li></ul>',
  "webhooks":'<h4>Webhooks</h4><p>Your own endpoints, so other software can be told what happens here. Each webhook has a name, a URL and the list of events it is registered for.</p><ul><li><strong>+ New webhook</strong> &mdash; name it, paste an <code>https://</code> URL (private, loopback and unresolvable hosts are refused) and list the events</li><li><strong>Edit</strong> &mdash; rename it, retarget the URL, change its events or switch it off</li><li><strong>Test</strong> &mdash; posts a one-off test payload and reports the HTTP status your endpoint answered</li><li><strong>Log</strong> &mdash; the delivery history: when each attempt was made, the event, the status it got back and which attempt it was</li><li><strong>Del</strong> &mdash; removes the webhook</li></ul><p><strong>Deliveries:</strong> the events you register fire automatically &mdash; <code>lead.created</code> (any captured lead: web form, Kinetic card, console or affiliate) and <code>tag.updated</code>. Only <strong>Active</strong> webhooks are called. A failed delivery is retried three times before it is recorded as failed.</p>',
  "settings":'<h4>Settings</h4><p>Configure your workspace. Update company name, email, colors, and domain.</p><ul><li><strong>Hide Branding Badge</strong> — (Paid plans only) Remove the "Claim your own..." badge from your public cards. Leave unchecked if you are an affiliate — the badge links through your referral code earning you commissions.</li><li><strong>Custom Domain</strong> — Serve cards from your own domain</li><li><strong>Email branding</strong> — Upload a logo and set the display name every transactional email from this workspace carries (sign-in details, password reset)</li><li><strong>Email provider</strong> — Send this workspace\'s email through your own Mailgun, SendGrid, Sendiio or SMTP account instead of FunnelSwift\'s mail service. The screen shows which one is actually in use, keeps your key encrypted, and can send one test message to your own address. Leave it on FunnelSwift\'s mail service and nothing of yours is stored.</li></ul>',
  "stags":'<h4>System Tags</h4><p>Tags an <strong>admin</strong> creates once — every tenant sees them in its Tags list.</p><ul><li><strong>Admin only</strong> — create, rename, recolor, delete</li><li><strong>No cross-app targets</strong> — a System Tag does not create accounts or contacts in other Swift apps</li></ul>',
  "seo":'<h4>SEO Settings</h4><p>Control how search engines and social media see your site. Once configured, all public cards and funnels automatically inject these meta tags.</p><ul><li><strong>Site Name & Description</strong> — Appear in Google search results and Open Graph</li><li><strong>Open Graph Image</strong> — 1200×630px image shown on Facebook, LinkedIn, Slack shares</li><li><strong>Google Analytics ID</strong> — GA4 or UA tracking; auto-injected on every public card</li><li><strong>Facebook Pixel ID</strong> — Conversion tracking; auto-injected on every public card</li><li><strong>Schema Type</strong> — Organization, LocalBusiness, or SoftwareApplication JSON-LD</li><li><strong>Google Site Verification</strong> — For Google Search Console</li></ul><p>Public endpoints: <code>/api/v1/seo/sitemap.xml</code> and <code>/robots.txt</code> are always live.</p>',
  "plans":'<h4>Plans</h4><p>Manage subscription plans, pricing, and feature toggles. Each plan is a set of permissions that controls what features tenants can use.</p><ul><li><strong>Free Plan</strong> — 1 card, 8 templates, basic features</li><li><strong>Paid Plans</strong> — Customize card limits, templates, and features per tier</li><li><strong>Plan Features Editor</strong> — Toggle 12+ features per plan (custom colors, video, analytics, etc.)</li></ul>',
  "tenants":'<h4>Tenants</h4><p>Every workspace on this install. The row is a <strong>tenant</strong> (its name, plan, status), not a login — view them per workspace, assign plans, and manage accounts. A workspace that has no user yet still appears here.</p>',
  "affiliates":'<h4>Affiliates</h4><p>Manage your affiliate partners. Each gets a unique referral code for tracking clicks and conversions.</p><ul><li><strong>Commission Rate</strong> — Percentage per conversion</li><li><strong>Payouts</strong> — Track earnings and payment history</li></ul>',
  
  "templates":'<h4>Template Gallery</h4><p><strong>87 templates</strong> across 5 archetypes and dozens of industries.</p><ul><li><strong>Free Plan:</strong> 8 templates (4 starters + 4 blank canvases)</li><li><strong>Paid Plans:</strong> All 87 templates unlocked</li><li><strong>Blank Canvas:</strong> Start from scratch with just a title</li><li><strong>Industry:</strong> Real Estate, Cleaning, Gym, VC, Podcast, Photography, SaaS, plus the full shared niche list — HVAC, plumbing, roofing, moving, dental, law, insurance, solar and more</li></ul>',
  "themes":'<h4>8 Visual Themes</h4><ul><li><strong>Cyber Dark</strong> — Purple/black neon</li><li><strong>Ghost White</strong> — Clean glassmorphic</li><li><strong>Ocean</strong> — Blue/teal professional</li><li><strong>Forest</strong> — Green organic</li><li><strong>Sunset</strong> — Orange/amber warm</li><li><strong>Ruby</strong> — Red/crimson bold</li><li><strong>Midnight</strong> — Deep indigo</li><li><strong>Arctic</strong> — Ice blue crisp</li></ul>',
  "profile":'<h4>Profile</h4><p>Your own details: the name and company your workspace shows, the picture that appears beside your name, the password you sign in with, and the address you sign in with.</p><ul><li><strong>Name / Company</strong> &mdash; Save updates your account everywhere.</li><li><strong>Picture</strong> &mdash; PNG, JPEG, GIF or WebP, up to 2 MB.</li><li><strong>Change sign-in email</strong> &mdash; type the new address and press <em>Send confirmation link</em>. We mail a link to the NEW address and nothing changes until you open it, so a typo cannot lock you out. Your current address keeps working until then; after the change, sign in with the new one.</li><li><strong>Change Password</strong> &mdash; enter your current password to prove it is you, then the new one twice.</li><li><strong>Download my data</strong> &mdash; one file with everything this workspace holds (profile, plan, leads, tags, funnels, cards, campaigns and requests). Passwords, API-key secrets and webhook signing secrets are never in it.</li><li><strong>Danger zone</strong> &mdash; the last block on this screen. <em>Cancel plan</em> ends access now and keeps your data for 30 days, then deletes the workspace automatically; support can restore it any time inside that window. <em>Delete account and data</em> takes effect immediately and cannot be undone: it destroys the workspace and its records and keeps only your invoices, which tax law requires. Both ask for your password and for you to type CLOSE or DELETE, and both state what is deleted and what is kept before you press anything.</li></ul>',
  "wtl":'<h4>Lead Forms</h4><p>A lead form is a small form you paste onto your own website. Everyone who fills it in arrives in <strong>Leads</strong> with the source <strong>Web Form</strong>, stamped with the tag you pick here &mdash; that tag is also what credits the affiliate whose form it is.</p><ul><li><strong>+ New form</strong> &mdash; name it, set the form title a visitor sees, tick the fields to ask for (name and email are always asked), pick the tag it stamps, and write the thank-you line. A redirect address is optional: fill it in and the visitor is sent there instead of seeing the thank-you line.</li><li><strong>Get code</strong> &mdash; shows the snippet to paste where the form should appear. It posts straight to FunnelSwift, so nothing else needs connecting.</li><li><strong>Switch off</strong> keeps the snippet on your page but stops it capturing leads; <strong>Resume</strong> turns it back on.</li><li><strong>Delete</strong> retires the form &mdash; a snippet already on your page stops working immediately.</li><li>Each form counts against the form allowance on your plan; once it is used up the screen points you at the plans instead of saving another one.</li></ul>',
  "upgrade":'<h4>Upgrade</h4><p>The plans available to this workspace and the way up to one. A plan is a bundle of limits and features (cards, templates, custom domains and more).</p><ul><li>Your current plan is shown on the dashboard.</li><li>Checkout is handled by the payment provider; a plan change applies to the whole workspace.</li><li>If this install has no payment provider connected yet, the screen offers to file a request instead \u2014 the request and its state stay listed here until our team handles it.</li><li><strong>Your invoices</strong> \u2014 when our team bills this workspace, every bill appears here with what it covers, the amount, the date it is due and whether it has been paid. An unpaid bill is marked Unpaid and points at the payment details; a settled one shows the day it was paid. Nothing on this screen takes a payment by itself.</li></ul>',
  "lead-stages":'<h4>Lead Stages</h4><p>The stages a lead moves through in your pipeline (for example New, Contacted, Won). Group and filter leads by stage so you can see where every lead stands.</p>',
  "myaff":'<h4>My Affiliate</h4><p>Your own referral programme: your share link and the sign-ups it has produced. Share the link from here; anyone who joins through it is tracked as yours. The Money reconciliation card at the bottom shows your own line of the affiliate report: earned (ledger total), paid to you, reversed and still owed, with a balanced badge when the totals agree with your commission rows.</p>',
  "allcards":'<h4>All Cards</h4><p>Every Kinetic card in this workspace in one list. Open a card to edit it, copy its public link or QR code, or remove it.</p>',
  "sgroups":'<h4>System Tag Groups</h4><p>Groups an <strong>admin</strong> creates to organise the shared System Tags. Grouping changes how the tags are listed; it does not change what a tag does.</p>',
  "payouts":'<h4>Affiliate Payouts</h4><p>The payout history for your affiliate partners: what was earned and what has been paid out. <strong>Admin only.</strong></p>',
  "funnels":'<h4>Funnels</h4><p>A funnel is a public page you send people to. Create one above \u2014 give it a name, and if you like the headline your visitors will read and the label on its button \u2014 then share its link \u2014 renaming the funnel keeps the same link, so anything already sent still works. Its link belongs to your workspace: on your own domain the name only has to be unique inside your workspace, so another business using the same name cannot take your page.</p><ul><li><strong>Edit page</strong> sets the headline, the subheadline, the button label and the thank-you message a visitor reads \u2014 anything you left blank when you created the funnel is set here.</li><li>Every visitor who submits the form becomes a lead in this workspace, and the Leads list names the funnel it came from.</li><li><strong>Leads &middot; views</strong> &mdash; the number of leads this page captured, then how many people opened it and what share of them left their details. A lead count alone cannot say whether a page is working: ten leads is excellent from forty visits and poor from four thousand. A link&rsquo;s share preview (WhatsApp, Slack, Facebook, Telegram) is not counted as a view, and neither is a crawler.</li><li><strong>Pause</strong> keeps the page and its link exactly where they are but stops it taking responses: a visitor sees \u201cThis form is closed\u201d, and a submission from a page that was already open is refused. Use it when a campaign ends or a list is full \u2014 <strong>Resume</strong> turns it back on.</li><li><strong>Delete</strong> retires the page \u2014 its link stops working.</li></ul>',
  "afleads":'<h4>Affiliate Leads</h4><p>The leads each affiliate has brought in, so you can see who is producing. <strong>Admin only.</strong></p>'
,
  "support":'<h4>Support</h4><p>Ask the team anything about this workspace and read the answer here. <strong>Send request</strong> files a subject and a message; the answer is written on the same request, so it is still here when you come back, and we also email it to the address you are signed in with so you are not left checking. A request that is still open can be answered by nobody but our team, and a second request with the same subject while the first is open is treated as the same ask, so a double press does not make two.</p>',
  "scan":'<h4>Card Scanner</h4><p>Photograph a business card and this reads the name, job title, company, email and phone off it, then saves them to your <strong>Leads</strong> with the source <strong>card scan</strong>. Every field stays editable before you save, because a scan can be wrong; if the card cannot be read, the screen says so and lets you type the details in instead, so nothing is lost.</p><ul><li><strong>Choose a photo</strong> of the card (up to 12 MB).</li><li><strong>Correct any field</strong> the scan got wrong.</li><li><strong>Save it as a lead</strong> - each scan counts against the card-scan allowance on your plan, and a plan that does not include scanning points you at the plans.</li><li><strong>Recent scans</strong> under the scanner keeps your last 20 readings, so a card you scanned but did not save is not lost - press <strong>Save as a lead</strong> on the entry.</li></ul>',
  "workspaces":'<h4>Workspaces</h4><p>A workspace is a separate drawer inside this one account, so one sign-in can run more than one brand, client or location. The 🗂️ menu in the top bar switches between them, and can add, rename, make one the default, or delete one.</p><ul><li><strong>Every account starts with My Workspace</strong>, the one a new sign-in opens. <strong>Make default</strong> on another changes that.</li><li><strong>Names are unique</strong> &mdash; a second workspace with the same name is refused with "You already have a workspace with that name."</li><li><strong>Your workspace allowance is named on the screen</strong> &mdash; how many your plan allows, or that it sets no limit. A plan that does cap the number refuses the one past it with the reason, so nothing is created silently.</li><li><strong>Switching changes the workspace you are working in</strong> &mdash; the header names it, the screen marks it &ldquo;Signed in&rdquo;, and the one marked Default is what a new sign-in opens. Your leads, cards, tags and reports stay with this account, so nothing disappears when you switch.</li></ul>',
  "inbox":'<h4>Inbox</h4><p>Your own addresses on your own domain. Reading the mail happens in the client at <b>inbox.funnelswift.net</b>, which is the same account &mdash; there is nothing to sign in to twice.</p><ul><li><strong>Add the domain you already own</strong>, then paste the exact records the screen prints at your DNS provider. Press <strong>Check again</strong> until it reads Receiving: addresses on it cannot receive mail before that.</li><li><strong>Your mail credential is stored encrypted</strong> and is never shown back to you in plain text.</li><li><strong>Create the addresses you want</strong> on a Receiving domain. Your plan sets how many, and its refusal is the sentence shown on the screen.</li><li><strong>Recent mail</strong> lists the newest messages on any of your addresses; the full thread is read in the mail client.</li></ul>',
  "donotmail":'<h4>Do Not Mail</h4><p>The addresses this workspace must never mail again. A person who unsubscribes, a mailbox that hard-bounces, or someone who reports a message as spam is added here by the mail service itself once the delivery-events address at the foot of this screen is registered with your mail provider &mdash; there is nothing to set up. You can also add an address by hand when somebody asks you by phone.</p><ul><li><strong>Email address</strong> is who to stop mailing. <strong>What to stop</strong> chooses either the notices about their workspace (plan changes, reminders) or everything, marketing included. <strong>Why</strong> is an optional note, for example &ldquo;asked by phone on 12 Nov&rdquo;.</li><li><strong>Add to the list</strong> records it; nothing is mailed to that address afterwards.</li><li><strong>Allow again</strong> on a row removes it, so mail to that address resumes.</li><li><strong>Download the list (CSV)</strong> saves every address on the list as a file.</li><li>Sign-in and password-reset mail, security notices, and the answer to a support request the person opened themselves are never stopped, so an address on this list can still sign in.</li><li>An opt-out recorded here, or made with the unsubscribe link in a notice, is also reported to the shared do-not-contact service straight away, so any sender that asks it stops mailing that address &mdash; one report for the notices about their workspace, one for playbook marketing mail. Allow again lifts the block in this workspace only.</li></ul>',
  "compliance":'<h4>Compliance</h4><p>The GDPR tools for this workspace. <strong>Lead retention</strong> shows the documented promise &mdash; leads with no activity are deleted after a number of months &mdash; and the last run that kept it. <strong>Consent ledger</strong> lists every marketing consent this workspace captured with the exact wording shown, which is the record you produce if a person asks &ldquo;prove I agreed&rdquo;. <strong>One person&rsquo;s data</strong> lets you export everything that names an email address as a file, or erase that person &mdash; invoices and support threads are always kept.</p><ul><li><strong>Export their data</strong> downloads a file of their leads, events, email history and consent.</li><li><strong>Erase this person</strong> removes those rows and shows a receipt of what was deleted and what was retained.</li><li>A visitor withdraws marketing consent themselves with one click, no sign-in, from the link in any marketing email.</li></ul>'
};
helpContent["kinetic2"]='<h4>Kinetic 2 \u2014 template editor</h4><p>Start a Kinetic 2 card from one of the templates: pick a card type, pick a template, give the card a name, and the editor opens with a live preview beside it. The editor runs the same renderer your visitors see, so what the preview shows is what the public page shows.</p><p>Edit the heading, the main button, the theme and brand colour, and use <strong>Sections</strong> to reorder or remove what is on the card. <strong>+ Add a button or section</strong> opens the picker: call, text, email, website, booking, an IncentiveSwift reward, another of your cards, and more. Click a row in Sections to change it.</p><ul><li><strong>Save</strong> \u2014 checks the card and puts it live on its public address.</li><li><strong>Save draft</strong> \u2014 keeps the work without changing the live card; <strong>Publish</strong> sends it live.</li><li><strong>Change address</strong> \u2014 the card\u2019s own slug under your username.</li><li><strong>Card data (JSON)</strong> \u2014 every field of the card, including block content, for anything the forms do not cover.</li></ul>';
function toggleHelp() {
  var p=document.getElementById("helpPanel"), f=document.getElementById("helpFab");
  var ct=document.querySelector(".help-overlay"), isOpen=p.classList.contains("open");
  if(isOpen){p.classList.remove("open");f.style.display="flex";if(ct)ct.style.display="none";}
  else{
    var tab=document.querySelector(".sidebar a.active");
    var key=tab?tab.getAttribute("data-tab"):"dashboard";
    var h=helpContent[key]||('<h4>'+key.replace(/-/g," ").replace(/\\b\\w/g,function(l){return l.toUpperCase()})+'</h4><p>Tips for this section coming soon.</p>');
    document.getElementById("helpBody").innerHTML=h;
    document.getElementById("helpTitle").textContent="Help: "+(tab?tab.textContent.trim():"Dashboard");
    p.classList.add("open");f.style.display="none";
    if(!ct){ct=document.createElement("div");ct.className="help-overlay";document.body.appendChild(ct);}
    ct.style.display="block";ct.onclick=toggleHelp;
  }
}
window.addEventListener("keydown",function(e){if(e.key==="Escape"){var p=document.getElementById("helpPanel");if(p&&p.classList.contains("open"))toggleHelp();}});

/* One plain sentence per refusal (uniformity pass 2026-12-05). A customer must never be shown a
   bare code: the console used to answer "Error 403" / "Error 405 <statusText>" when the server
   sent no message, which reads as a broken product rather than an answer. */
function plainHttp(s){
  if(s===400)return "That request was not accepted \u2014 check the values and try again.";
  if(s===401)return "Your session has expired. Sign in again to continue.";
  if(s===403)return "You do not have permission to do that.";
  if(s===404)return "That item no longer exists \u2014 refresh the screen and try again.";
  if(s===405)return "That action is not available on this screen.";
  if(s===409)return "That clashes with something already saved \u2014 refresh and try again.";
  if(s===413)return "That file is too large to upload.";
  if(s===422)return "Some details were not accepted \u2014 check them and try again.";
  if(s===429)return "Too many requests just now \u2014 wait a moment and try again.";
  if(s>=500)return "Something went wrong on our side \u2014 please try again in a moment.";
  return "The request could not be completed (code "+s+").";
}
function api(p,o){
  o=o||{}; o.headers=o.headers||{};
  o.headers["Content-Type"]="application/json";
  if(T) o.headers["Authorization"]="Bearer "+T;
  return fetch(p,o).then(function(r){
    // kanban t_2f2c184b: the error arms below used to run `r.json()` unconditionally. A non-ok
    // response with an EMPTY body — exactly what an unrouted path gets (axum answers a router-level
    // 404/405 with no body) — then rejected with `SyntaxError: Unexpected end of JSON input`, so the
    // caller showed nothing at all and the defect read as "the button does nothing". Read the body as
    // text, parse when it parses, and fall back to the status line.
    function errBody(){return r.text().then(function(t){if(!t)return null;try{return JSON.parse(t)}catch(e){return null}},function(){return null});}
    if(r.status===401){T="";try{localStorage.removeItem("ws_fs_token");localStorage.removeItem("ws_fs_original_token")}catch(ex){}if(!window.__dzDone)window.location.href="/login?expired=1";throw Error("auth")}
    // kanban t_af890bbf: a retired workspace (or a deleted one) is a session-ENDING condition, not
    // a per-click error - clear the token and let /login explain it, instead of leaving the user on
    // a page that can never load anything. Keyed on the API's own message, not on 403 as a class
    // (403 is also "Admin only" and friends, which must NOT log anyone out).
    if(r.status===403) return errBody().then(function(e){var t=(e&&(e.message||(typeof e.error==="string"?e.error:"")))||"";if(/workspace is inactive|no longer exists/i.test(t)){T="";try{localStorage.removeItem("ws_fs_token");localStorage.removeItem("ws_fs_original_token")}catch(ex){}window.location.href="/login?expired=1";throw Error("auth")}throw Error(t||"You do not have permission to do that.")});
    if(r.status===402){return errBody().then(function(e){var pm=(e&&(e.message||(typeof e.error==="string"?e.error:"")))||"Plan limit reached. Upgrade to continue.";KCUP(pm);var pe=Error("upgrade_required");pe.planMessage=pm;throw pe})}
    if(!r.ok) return errBody().then(function(e){throw Error((e&&(e.message||(typeof e.error==="string"?e.error:"")))||plainHttp(r.status))});
    return r.json();
  });
}

function X(s){return String(s||"").replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;");}
/* Times are shown in the READER's own timezone. The API hands back UTC
   (`2026-11-06 17:53:45.827789+00`); printing that raw made a 12:53 EST request read "17:53", and a
   date-only field printed the UTC day, which is TOMORROW for anything filed after 19:00 local.
   `TSFMT(v,0)` keys the calendar day, `TSFMT(v,1)` adds HH:MM — the same YYYY-MM-DD[ HH:MM] shape as
   before, so nothing in the layout moves. (Named TSFMT, NOT `LT`: `LT` is this console's Tags loader.) */
function _tsft(v){if(v===null||v===undefined)return null;var s=String(v).trim();if(!s)return null;
  s=s.replace(" ","T").replace(/([+-]\d{2})$/,"$1:00");
  if(!/([Zz]|[+-]\d{2}:?\d{2})$/.test(s))s+="Z";
  var d=new Date(s);return isNaN(d.getTime())?null:d;}
function TSFMT(v,withTime){var d=_tsft(v);if(!d)return v?String(v).slice(0,withTime?16:10):"";
  var z=function(n){return (n<10?"0":"")+n;};
  var day=d.getFullYear()+"-"+z(d.getMonth()+1)+"-"+z(d.getDate());
  return withTime?day+" "+z(d.getHours())+":"+z(d.getMinutes()):day;}


function $(id){return document.getElementById(id);}

/* kanban t_619533e2 — the tab-title map, hoisted out of S() so the platform-only
   refusal still names the screen it refuses. */
var TI={dashboard:"Dashboard",workspaces:"Workspaces",inbox:"Inbox",analytics:"Analytics",insights:"Insights",profile:"Profile",leads:"Leads",cards:"Kinetic Cards",kinetic2:"Kinetic 2 editor",tags:"Tags",tg:"Tag Groups",integrations:"Integrations",apr:"Products to Promote",ap:"Affiliate Products",tenants:"Tenants",affiliates:"Affiliates",payouts:"Affiliate Payouts",myaff:"My Affiliate",plans:"Plans",webhooks:"Webhooks",stags:"System Tags",sgroups:"System Tag Groups",mcp:"MCP",settings:"Settings","lead-stages":"Lead Stages",support:"Support",upgrade:"Upgrade Plan",allcards:"All Cards",seo:"SEO",afleads:"Affiliate Leads",wtl:"Lead Forms",tagrules:"Tag Automation",playbooks:"Playbooks",compliance:"Compliance",donotmail:"Do Not Mail",legal:"Legal",create:"Create card",company:"Company dashboard"};
/* kanban t_619533e2 — the tabs that are the PLATFORM operator's console. Each one's own route
   was measured REFUSING a non-admin token (/api/v1/admin/kinetic-cards, /tenants,
   /affiliate-payouts, /seo/settings -> 403; /plans and /affiliate-products are the platform price
   book and programme CRUD whose every write is admin-gated), so a workspace account must not be
   offered them. The sidebar already hides them (#adm-links); the boot hash reaches S() directly,
   so the refusal is here too — a refused tab answers a message, never a permanent "Loading".
   NOTE: is_admin is deliberately NOT widened to company_admin. company_admin is this fleet's
   TENANT-admin role, not the platform operator: widening it would show a tenant the four 403s
   above. The split is by data ownership. */
var OWNER_ONLY={affiliates:1,myaff:1,aff:1};
var ADMIN_ONLY={pagetpl:1,demos:1,allcards:1,stags:1,sgroups:1,ap:1,tenants:1,payouts:1,afleads:1,plans:1,seo:1,company:1};
/* kanban t_dc79fb2a - tabs RETIRED in favour of a screen that already carries them. `domains`
   ("Domain Settings") duplicated the visible `settings` screen's custom-domain control, writing the
   same tenant_settings key from the same handler, so the duplicate was removed and the tab now lands
   on Settings. A NON-platform-only retirement MUST go here (never in ADMIN_ONLY): the refusal copy
   there says "part of the platform operator console", which would be a lie for a tenant screen. */
var MOVED={domains:"settings"};
/* The tab-title map above is one long literal; a new screen's title is added here instead of
   rewriting that line (and every later screen keeps appending the same way). */
TI.funnels="Funnels";
TI.campaigns="Campaigns";
TI.scan="Card Scanner";
TI.mcp="MCP";
TI.donotmail="Do Not Mail";
TI.compliance="Compliance";
TI.playbooks="Playbooks";

/* === CARD SCANNER (cron 2026-10-24) =========================================================
   `POST /api/v1/ocr/parse-card` is a SOLD, plan-gated, metered feature: `max_ocr_scans` is a
   plan column, `features::enforce_feature_limit` refuses an over-limit plan with the app's
   normal 402 (which `api()` already turns into the upgrade dialog), and every attempt is
   metered into `ocr_scans` BEFORE it leaves the box. Its only caller in the whole fleet was the
   MOBILE client (FunnelSwift-Mobile/lib/http.ts -> ocrParseCard). In this browser console there
   was no screen at all — `grep -c ocr www-app/index.html` answered 0 — so a customer who pays
   for card scans had nowhere to use one. David's standing rule: a backend route with no UI is a
   defect, so this is that screen.

   The response contract is FROZEN — `{name,title,company,email,phone,parsed}` — and the handler
   DEGRADES rather than 500-ing when the host Tesseract service is unreachable (`parsed:false`
   with every field empty). This screen therefore always offers the manual path, which is the
   same fallback the mobile app relies on. The picture is downscaled in the browser first: the
   route takes base64 JSON under axum's DEFAULT body limit (this route carries no raised
   DefaultBodyLimit), and a photo straight off a phone is several megabytes. */

function S(t){
  if(OWNER_ONLY[t]&&!(U&&(U.is_admin||((U.role||"").toLowerCase()==="owner")||((U.role||"").toLowerCase()==="admin")))){
    $("pt").textContent=(TI[t]||t);
    $("ct").innerHTML='<div class="cc"><h3>Account owner only</h3><p style="color:#64748b;font-size:13px;padding:4px 0">The <strong>'+X(TI[t]||t)+'</strong> screen belongs to the account owner. A team member cannot see or change it — an affiliate is its own account with its own email.</p></div>';
    return;
  }
  if(ADMIN_ONLY[t]&&!(U&&U.is_admin)){
    $("pt").textContent=(TI[t]||t);
    $("ct").innerHTML='<div class="cc"><h3>Admins only</h3><p style="color:#64748b;font-size:13px;padding:4px 0">The <strong>'+X(TI[t]||t)+'</strong> screen is part of the platform operator console, so it is not available to a workspace account. Your screens are on the left.</p></div>';
    return;
  }
  /* kanban t_dc79fb2a: a RETIRED tab answers with the screen that now carries it. The boot hash
     reaches S() directly (#domains), and a tab with no loader and no entry would park the permanent
     "Loading..." this fleet has already carded once - so the redirect is the honest answer. */
  if(MOVED[t]){ S(MOVED[t]); return; }
  /* fleet rule 2026-12-15: clicking any tab scrolls the content to the top. */
  var _ct=document.getElementById("ct"); if(_ct) _ct.scrollTop=0;
  try{ window.scrollTo(0,0); }catch(e){}
  /* the sidebar mode follows the screen: an admin screen opens Admin mode, a workspace screen
     opens My Workspace; the active admin pillar opens with its screen. */
  if(ADMIN_ONLY[t]){ if(U&&U.is_admin) setConsoleMode('admin'); }
  else { setConsoleMode('workspace'); }
  syncAccordions(t);
  document.querySelectorAll(".sidebar a").forEach(function(a){a.classList.remove("active");});
  var l=document.querySelector('[data-tab="'+t+'"]');
  if(l) l.classList.add("active");
  var ti=TI;
  $("pt").textContent=ti[t]||t;
  $("ct").innerHTML='<div class="loading">Loading...</div>';
  /* `LWTL` (Lead Forms) is declared in a LATER <script> block than this router, so naming it in
     this map threw `ReferenceError: LWTL is not defined` for any tap that landed while the page
     was still parsing - the router died and the panel stayed on "Loading..." with no error shown
     (measured on the live console 2026-11-06, slow-device tap). Resolve it only once it exists,
     and let a renderer that is still arriving have a few bounded retries instead of failing the
     tap. Every renderer that IS declared here behaves exactly as before. */
  var L={dashboard:D,analytics:LAAN,profile:LPROF,leads:LD,cards:LKC,tags:LT,tg:LG,integrations:LI,apr:LPR,tenants:LN,affiliates:LA,ap:LP,payouts:LPA,myaff:LMA,plans:LPLL,webhooks:LW,stags:LST,sgroups:LSG,mcp:LMCP,settings:LM,campaigns:LCAM,"lead-stages":LLS,allcards:LAC,seo:LSEO,afleads:LAL,scan:LSYN,insights:LINS,create:LCREATE,company:LCOMP};
  /* Playbooks (kanban t_8d827f42) lives in a later <script> block than this router, same hazard
     the LWTL comment above records: resolve it only once it exists. */
  /* IncentiveSwift campaign links (2026-12-10). Later <script> block, same hazard as the rest. */
  if(typeof LILINKS==="function") L.ilinks=LILINKS;
  if(typeof LPB==="function") L.playbooks=LPB;
  if(typeof LWTL==="function") L.wtl=LWTL;
  /* LSUP is declared in the same later block as LWTL, so naming it in the map above would throw
     ReferenceError on any tap that lands while the page is still parsing (the LWTL lesson). */
  if(typeof LSUP==="function") L.support=LSUP;
  /* Workspaces + Inbox (kanban t_5592e079) live in the same later block as LWTL/LSUP, same hazard. */
  if(typeof LWSP==="function") L.workspaces=LWSP;
  if(typeof LINBOX==="function") L.inbox=LINBOX;
  /* Tag Automation's renderer lives in a later <script> block, same hazard as LWTL/LSUP. */
  if(typeof LTR==="function") L.tagrules=LTR;
  /* Do not mail: same later-block hazard as LWTL/LSUP/LTR above. */
  if(typeof LDNM==="function") L.donotmail=LDNM;
  /* Compliance (GDPR, kanban t_7addc695): same later-block hazard. */
  if(typeof LCOMP==="function") L.compliance=LCOMP;
  /* Legal Library (fleet standard 2026-12-15): later <script> block, same hazard. */
  if(typeof LLEGAL==="function") L.legal=LLEGAL;
  /* Landing pages, page templates and demo sites (modules/landing.js): later <script>, same hazard. */
  if(typeof LPAGES==="function"){ L.pages=LPAGES; L.pagetpl=LPTPL; L.demos=LDEMO; }
  /* Kinetic 2 template editor (kanban t_c491ba07, modules/kinetic2.js): later <script>, same hazard. */
  if(typeof LK2==="function") L.kinetic2=LK2;
  /* `LPU` lives in the separate upgrade.js and `LAFN` in a later <script> block, so both are
     resolved the same way as every other late renderer (measured 2026-11-24: blocking upgrade.js
     left the Upgrade pane on "Loading..." for ever with `LPU is not defined`). A renderer that is
     not there yet now falls into the bounded retry, and if it never arrives the pane says so. */
  if(t==="upgrade"&&typeof LPU==="function") LPU();
  else if(t==="funnels"&&typeof LAFN==="function") LAFN();
  else if(L[t]) L[t]();
  else {
    var tries=0;
    (function waitForRenderer(){
      if(!document.querySelector("#ct .loading")) return;
      if(t==="wtl"&&typeof LWTL==="function"){ L.wtl=LWTL; LWTL(); return; }
      if(t==="support"&&typeof LSUP==="function"){ L.support=LSUP; LSUP(); return; }
      if(t==="tagrules"&&typeof LTR==="function"){ L.tagrules=LTR; LTR(); return; }
      if(t==="donotmail"&&typeof LDNM==="function"){ L.donotmail=LDNM; LDNM(); return; }
      if(t==="compliance"&&typeof LCOMP==="function"){ L.compliance=LCOMP; LCOMP(); return; }
      if(t==="legal"&&typeof LLEGAL==="function"){ L.legal=LLEGAL; LLEGAL(); return; }
      if(t==="upgrade"&&typeof LPU==="function"){ LPU(); return; }
      if(typeof LPAGES==="function"&&(t==="pages"||t==="pagetpl"||t==="demos")){ S(t); return; }
      if(t==="funnels"&&typeof LAFN==="function"){ LAFN(); return; }
      if(t==="workspaces"&&typeof LWSP==="function"){ L.workspaces=LWSP; LWSP(); return; }
      if(t==="inbox"&&typeof LINBOX==="function"){ L.inbox=LINBOX; LINBOX(); return; }
      if(t==="kinetic2"&&typeof LK2==="function"){ L.kinetic2=LK2; LK2(); return; }
      if(++tries<8) setTimeout(waitForRenderer,300);
      else $("ct").innerHTML='<div class="cc"><p>This screen has not finished loading. Tap it again in a moment.</p></div>';
    })();
  }
  // keep the inline guide in step with the tab (the console switches tabs without touching the URL)
  if(window.inlineGuidePage) window.inlineGuidePage(t);
}


/* === MY AFFILIATE (David's onboarding model) =================================================
   Two things he asked for, driven by ONE server call so they can never disagree with it:

   1. A "sign up as an affiliate" BANNER the user can dismiss with an X, which "pops back up when
      they log back in". The dismissal therefore lives in sessionStorage, NEVER localStorage:
      localStorage would hide it forever, sessionStorage clears when the session ends, which is
      exactly the behaviour asked for. It is not rendered at all once /affiliate/me says the person
      is already an affiliate.

   2. An AFFILIATE TAB that is "gated to anyone who is not an affiliate and open to those who are",
      where an affiliate picks the products they promote. Each row shows the product's TAG and the
      FREE PLAN it lands a customer on, because the tag is what credits the affiliate and the free
      plan is what the customer receives (they upgrade in app and pay for it themselves - an
      affiliate can never hand out a paid plan; the database refuses it).

   Neither of these decides anything: /api/v1/affiliate/me is the single source of truth for "am I
   an affiliate", so a stale button can't appear or lock someone out. */

/* Modal */
function O(title, bodyBuilder){
  $("mt").textContent=title;
  $("mb").innerHTML="";
  $("mf").innerHTML="";
  $("mm").className="msg";
  $("mod").classList.add("sh");
  bodyBuilder();
}
function C(){ $("mod").classList.remove("sh"); }

/* QR codes for a card (cron 2026-10-21). The two image routes existed as stubs — the SVG was a
   solid black square and the PNG had ZERO bytes — while every plan carries a max_qr_codes limit
   and the dashboard counts "QR codes", so the feature had a price and no output. This is the
   screen: one press gets (or re-uses) the card's QR and shows the scannable image, its PNG and
   SVG. POST /api/v1/kinetic/qr is idempotent per card, so pressing twice never spends the free
   plan's single slot. */

/* El: create element with properties */
function El(tag, props, children){
  var e=document.createElement(tag);
  if(props) for(var k in props){
    var v=props[k];
    // kanban t_382c37c0: a null/undefined value means "no attribute at all" — writing it put the
    // LITERAL string "null" on the element. For a PRESENCE-means-true attribute (selected/checked/
    // disabled) that still means TRUE, so `selected: cond?"selected":null` marked EVERY option and
    // the browser kept the last one (every lead opened as "lost", every tenant as "Inactive"), and
    // `checked: cond?"checked":null` left every checkbox checked. Skip them.
    if(v===null||v===undefined) continue;
    if(k==="class") e.className=v;
    else if(k==="onclick") e.onclick=v;
    else e.setAttribute(k, v);
  }
  if(children){
    if(typeof children==="string") e.innerHTML=children;
    else if(Array.isArray(children)) children.forEach(function(c){e.appendChild(c);});
    else e.appendChild(children);
  }
  return e;
}

/* === AUTH === */
/* kanban t_2d410c1f — a post-payment landing (/checkout/success, /checkout/cancelled) is NOT the
   console: it is the confirmation the public `GET /api/v1/checkout/session/:id` exists for. It
   boots first, before the session check, because it must render for a buyer who has no session on
   this browser at all (a fresh device, a shared browser, a receipt link). */
if(window.FSReturnPath && window.FSReturnPath()){
  window.renderCheckoutReturn(window.FSReturnPath());
  /* With a session still present, fill in the account panel so the console chrome around the
     confirmation is not stuck on "Loading...". Plain fetch, NOT api(): api() hard-redirects to
     /login on a 401, which would yank a buyer off their own thank-you page over a stale token. */
  if(T){
    fetch("/api/v1/auth/me",{headers:{Authorization:"Bearer "+T}})
      .then(function(r){return r.ok?r.json():null})
      .then(function(u){
        if(!u||u.error) return;
        U=u; $("ue").textContent=u.name||u.email;
        /* Never invent a tier: no plan read, no badge (the rule coreswift follows). */
        $("rb").innerHTML=((u.plan_name&&String(u.plan_name).trim())?'<span class="badge bb">'+X(String(u.plan_name).trim())+'</span>':'')
          +(u.is_admin?' <span class="badge bg">Admin</span>':'');
        renderAvatar();
        initConsoleMode();var _r=(u.role||"").toLowerCase(),_own=u.is_admin||_r==="owner"||_r==="account_owner"||_r==="admin"||_r==="company_admin"||_r==="user";if(!_own){document.querySelectorAll('[data-tab="affiliates"],[data-tab="myaff"],[data-tab="aff"]').forEach(function(a){a.style.display="none";});}
        /* The status note (from the public lookup) and this tier line (from /auth/me) come from two
           async sources that can land in either order; checkout-return.js keeps a slot per line so
           neither can erase the other. */
        if(typeof window.fsCheckoutTier==="function" && u.plan_name){
          window.fsCheckoutTier('Your workspace currently reads <strong>'+X(u.plan_name)+'</strong>. '+
            'That number comes from the server, and it updates on its own when the payment provider\'s confirmation arrives.');
        }
      })
      .catch(function(){});
  }
}
else if(T){
  api("/api/v1/auth/me").then(function(u){
    if(u.error){window.location.href="/login"}
    else{
      U=u; $("ue").textContent=u.name||u.email;
      /* kanban t_ff948669 — this badge used to print the raw role word ("User"), which is the
         stray label David reported: under the account name belongs the workspace's TIER. The API
         resolves `plan_name` from the active subscription and paints ONLY what the server sent —
         with no plan read the badge is not drawn at all, never guessed as "Free"; "Admin" stays
         as a second badge only for the platform operator. */
      $("rb").innerHTML=((u.plan_name&&String(u.plan_name).trim())?'<span class="badge bb">'+X(String(u.plan_name).trim())+'</span>':'')
        +(u.is_admin?' <span class="badge bg">Admin</span>':'');
      renderAvatar();
      initConsoleMode();var _r=(u.role||"").toLowerCase(),_own=u.is_admin||_r==="owner"||_r==="account_owner"||_r==="admin"||_r==="company_admin"||_r==="user";if(!_own){document.querySelectorAll('[data-tab="affiliates"],[data-tab="myaff"],[data-tab="aff"]').forEach(function(a){a.style.display="none";});}
      /* The answer to a support request is EMAILED to the person who asked (cron 2026-11-06), and
         that mail links here as /app#support — one click must open the screen the message is
         about, not the dashboard three tabs away with no sign of the answer. Any other hash keeps
         the ordinary landing tab. */
      var want=(window.location.hash||"").replace(/^#/,"");
      /* cron 2026-11-07: this used to open ONLY #support (the answer-mail link), so nothing
         could land a customer on the screen a marketing page told them to visit. ANY tab the
         console really has now opens from the hash; a hash naming no tab (a stale link, a
         typo) keeps the ordinary dashboard landing, so it can never park "Loading...". */
      if(want && want!=="dashboard" && TI[want]){try{history.replaceState({},"","/app");}catch(e){}S(want);}
      else{S("dashboard");}
      affBanner();   // David: banner the user can X out of, back on next login
      /* One corner, one button (2026-12-25): the in-app support chat bubble (support-chat.js)
         owns the floating slot while a session is live, above the guide/help buttons. */
      fsSupportChatLoad();
    }
  });
}else{
  var p=new URLSearchParams(location.search);
  var tk=p.get("token");
  if(tk){T=tk;localStorage.setItem("ws_fs_token",tk);history.replaceState({},"","/app");location.reload();}
  else{window.location.href="/login?expired=1";}
}
function ff(label, inp){
  var d=El("div",{"class":"fld"});
  d.appendChild(El("label",null,label));
  d.appendChild(inp);
  return d;
}

/* Helper: show message in modal */
function showMsg(text, cls){
  var m=$("mm"); m.className="msg "+cls; m.textContent=text;
}

/* === TAG AUTOMATION (server-side tag rules) ====================================================
   The rule table, its engine and its CRUD routes shipped long ago — `evaluate_tag_rules` runs on
   every lead tag change (`lead_handler`) and the live database already carries a working rule
   ("Sold removes Qualified"). What was missing was the tenant's side of it: no screen listed a rule,
   created one, paused one or deleted one, so an operator could not see the automation that was
   changing their leads' tags. Same for the audit trail: `GET /api/v1/tag-change-log` has a reader
   and three writers and no screen. This is that screen.
   Reads  GET  /api/v1/tag-rules       (whole rule, tag names resolved by the server)
   Writes POST /api/v1/tag-rules       {name, trigger_tag_id, action_type, action_tag_id}
          PUT  /api/v1/tag-rules/:id   {is_active}
          DEL  /api/v1/tag-rules/:id
   Reads  GET  /api/v1/tag-change-log  (the workspace's own trail, newest first, 200 rows max) */
function renderAvatar(){
  var av=$("uav"), ph=$("uavph");
  if(!av||!ph) return;
  var url=(U&&U.avatar_url)||"";
  var initial=((((U&&(U.name||U.email))||"?")+"?").charAt(0)).toUpperCase();
  if(url){ av.src=url; av.style.display="block"; ph.style.display="none"; }
  else{
    av.removeAttribute("src"); av.style.display="none";
    ph.style.display="flex"; ph.textContent=initial;
  }
}

