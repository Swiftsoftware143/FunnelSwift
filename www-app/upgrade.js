/* Pricing / Upgrade — loaded externally to avoid escaping issues */
/* 2026-10-19 (cron `default`): the Upgrade screen could not record anything. On this install no
   payment provider is configured, so POST /api/v1/checkout/create refuses every purchase (503
   `payment_provider_not_configured`); the screen said so in an alert that a reload erased, and its
   other failure arm told the customer to "open a support ticket" — a screen this app does not have.
   A customer who wanted to PAY left no trace the operator could act on.

   Now the ask is a row: `POST /api/v1/plan-requests` records it, `GET /api/v1/plan-requests` lists
   this workspace's asks with their live state, and the platform operator reads the same rows here
   (the admin arm of this screen) and moves the state on. The state shown is read from the server on
   every load, so a reload cannot lie about it. */
var PLANS = {};        // slug -> plan object, filled by renderUpgrade
var TERM = 'month';     // 'month' | 'year' — which term the cards are pricing
var LAST_PLANS = [];    // the catalogue as last rendered, so a term switch can repaint
var PREQS = [];        // this workspace's plan requests, newest first
var PREQ_OFFER = null; // {slug,name} — set when checkout refused, offered as a request button
var PREQ_MSG = null;   // {ok,text}
var HOWTOPAY = '';     // the operator's own words: where to send the money (2026-11-16)
var RAILS = null;      // {card:{available,copy}, paypal:{available}} — from /checkout/status (4.17)
/* THE CUSTOMER'S OWN BILLS (2026-11-23). With no payment provider on this install a plan request is
   the buying path, and an invoice the operator raises is the record of what this workspace owes and
   has paid — `GET /api/v1/invoices` returns ONLY this workspace's rows (the tenant comes from the
   token). Painted only when there is at least one: an empty book leaves the screen exactly as it
   was, because a "no invoices" box on every install would be noise, not information. */
var INVS = [];

async function LPU(){
  $("pt").textContent="Upgrade Plan";
  $("ct").innerHTML='<div class="loading">Loading plans...</div>';
  try {
    var token = T || '';
    var resp = await fetch(window.location.origin+'/api/v1/plans', {headers:{Authorization:'Bearer '+token}});
    var plans = await resp.json();
    if(!Array.isArray(plans)) { $("ct").innerHTML='<div class="error">Failed to load plans.</div>'; return; }
    renderUpgrade(plans);
    loadRequests();
    loadHowToPay();
    loadInvoices();
  } catch(e) { $("ct").innerHTML='<div class="error">'+e.message+'</div>'; }
}

/** BEFORE the ask: GET /api/v1/checkout/status now publishes the operator's payment words (the
 *  same field the ask answer and the receipt carry). Read once per load; a failure changes nothing. */
async function loadHowToPay(){
  try {
    var r = await fetch(window.location.origin+'/api/v1/checkout/status', {headers:{Authorization:'Bearer '+(T||'')}});
    if(!r.ok) return;
    var d = await r.json();
    // TWO RAILS (ARCHITECTURE 4.17): which buttons the till can actually honour, and the pinned
    // card-discount copy. Read once per load; a failure leaves the single Upgrade button as it was.
    if(d && d.rails){ RAILS = d.rails; }
    var w = String((d && d.payment_instructions) || '').trim();
    if(!w) return;
    HOWTOPAY = w;
    var box = document.getElementById('preq');
    if(box) box.innerHTML = renderRequests();
  } catch(e) { /* the screen is already usable without it */ }
}

function esc(v){
  return String(v == null ? '' : v).replace(/&/g,'&amp;').replace(/</g,'&lt;')
    .replace(/>/g,'&gt;').replace(/"/g,'&quot;');
}

var PREQ_LABEL = {
  open:      'Open — with our team',
  contacted: 'We have contacted you',
  closed:    'Closed — see the note',
  /* Legacy stored words: rows written before the queue spoke closed. */
  done:      'Closed — see the note',
  declined:  'Closed — see the note',
  withdrawn: 'Withdrawn by you'
};

function reqChip(status){
  var s = String(status || 'open');
  var bg = (s === 'closed' || s === 'done' || s === 'declined') ? '#f1f5f9' : (s === 'contacted' ? '#dbeafe' : '#fef3c7');
  var fg = (s === 'closed' || s === 'done' || s === 'declined') ? '#475569' : (s === 'contacted' ? '#1e40af' : '#92400e');
  return '<span style="background:'+bg+';color:'+fg+';padding:2px 8px;border-radius:10px;font-size:11px;font-weight:600">'
    + esc(PREQ_LABEL[s] || s) + '</span>';
}

async function loadRequests(){
  try {
    var token = T || '';
    var r = await fetch(window.location.origin+'/api/v1/plan-requests', {headers:{Authorization:'Bearer '+token}});
    if(r.ok){
      var d = await r.json();
      PREQS = Array.isArray(d && d.requests) ? d.requests : [];
      // The operator's payment words ride on this answer (2026-11-16). Every sibling app paints
      // them on the Upgrade screen; this one received them and dropped them, so a buyer who had
      // asked to pay was never told where to send the money except by email.
      var w = String((d && d.payment_instructions) || '').trim();
      if(w) HOWTOPAY = w;
    }
  } catch(e) { PREQS = []; }
  var box = document.getElementById('preq');
  if(box) box.innerHTML = renderRequests();
  if(window.U && window.U.is_admin) loadAdminRequests();
}

/** The operator's payment words, in one box. Painted only when he has written some: an empty
 *  field leaves the screen exactly as it was. `data-how-to-pay` is the marker the proof reads. */
function renderHowToPay(){
  var words = String(HOWTOPAY || '').trim();
  if(!words) return '';
  return '<div data-how-to-pay="1" style="border:1px solid #bfdbfe;background:#eff6ff;border-radius:10px;padding:14px 16px;margin-bottom:16px">'
    + '<div style="font-weight:700;color:#1e3a8a;margin:0 0 6px;font-size:14px">How to pay now</div>'
    + '<div data-how-to-pay-text="1" style="white-space:pre-wrap;font-size:13.5px;line-height:1.5;color:#1e293b">'
    + esc(words) + '</div></div>';
}

/** Rough money text: `49.00` -> `$49`, `49.50` -> `$49.50`. The server sends the amount as text
 *  (NUMERIC::text), so this never invents precision it was not given. */
function invMoney(a){
  var v = String(a == null ? '' : a).trim();
  if(!v) return '\u2014';
  var n = Number(v);
  if(!isFinite(n)) return '$' + esc(v);
  return '$' + (Math.abs(n - Math.round(n)) < 0.005 ? String(Math.round(n)) : n.toFixed(2));
}

function invDate(t){
  var s = String(t == null ? '' : t).trim();
  if(!s) return '';
  if(s.length >= 10) return s.slice(0,10);
  return s;
}

function invChip(status){
  var s = String(status || 'pending');
  var bg = s === 'paid' ? '#dcfce7' : (s === 'void' ? '#f1f5f9' : '#fef3c7');
  var fg = s === 'paid' ? '#166534' : (s === 'void' ? '#475569' : '#92400e');
  var label = s === 'paid' ? 'Paid' : (s === 'void' ? 'Cancelled' : 'Unpaid');
  return '<span data-invoice-state="'+esc(s)+'" style="background:'+bg+';color:'+fg
    + ';padding:2px 8px;border-radius:10px;font-size:11px;font-weight:600">'+label+'</span>';
}

/** The workspace's own invoices, newest first. One row per bill: what it covers, what it is for,
 *  when it is due and whether it has been settled. `data-invoices` is the marker the proof reads. */
function renderInvoices(){
  if(!INVS || !INVS.length) return '';
  var h = '<div data-invoices="1" style="border:1px solid #e2e8f0;background:#fff;border-radius:10px;padding:14px 16px;margin-bottom:16px">'
    + '<div style="font-weight:700;color:#0f172a;margin:0 0 4px;font-size:14px">Your invoices</div>'
    + '<div style="color:#64748b;font-size:12px;margin-bottom:10px">What this workspace has been billed and whether it has been paid.</div>'
    + '<div style="overflow:auto"><table style="width:100%;border-collapse:collapse;min-width:520px;font-size:13px">'
    + '<thead><tr style="text-align:left;color:#64748b;font-size:11px;text-transform:uppercase">'
    + '<th style="padding:6px 8px;border-bottom:1px solid #e2e8f0">Raised</th>'
    + '<th style="padding:6px 8px;border-bottom:1px solid #e2e8f0">Covers</th>'
    + '<th style="padding:6px 8px;border-bottom:1px solid #e2e8f0">Amount</th>'
    + '<th style="padding:6px 8px;border-bottom:1px solid #e2e8f0">Due</th>'
    + '<th style="padding:6px 8px;border-bottom:1px solid #e2e8f0">Status</th>'
    + '</tr></thead><tbody>';
  INVS.forEach(function(v){
    var covers = String(v.plan_name || v.note || 'Charges on this account');
    h += '<tr data-invoice-id="'+esc(v.id)+'">'
      + '<td style="padding:8px;border-bottom:1px solid #f1f5f9">'+esc(invDate(v.created_at))+'</td>'
      + '<td style="padding:8px;border-bottom:1px solid #f1f5f9">'+esc(covers)+'</td>'
      + '<td style="padding:8px;border-bottom:1px solid #f1f5f9;font-weight:700">'+invMoney(v.amount)+'</td>'
      + '<td style="padding:8px;border-bottom:1px solid #f1f5f9">'+(v.due_date?esc(invDate(v.due_date)):'\u2014')+'</td>'
      + '<td style="padding:8px;border-bottom:1px solid #f1f5f9">'+invChip(v.status)+(v.paid_at?' <span style="color:#64748b;font-size:11px">'+esc(invDate(v.paid_at))+'</span>':'')+'</td>'
      + '</tr>';
  });
  h += '</tbody></table></div>';
  // Where to send the money rides the same answer, so an unpaid bill always points at the operator's
  // own words when he has written them, and says nothing when he has not.
  var unpaid = INVS.some(function(v){ return String(v.status||'pending') === 'pending'; });
  var words = String(HOWTOPAY || '').trim();
  if(unpaid && words){
    h += '<div style="margin-top:10px;font-size:12.5px;color:#1e3a8a;white-space:pre-wrap" data-invoice-pay="1">'+esc(words)+'</div>';
  } else if(unpaid){
    h += '<div style="margin-top:10px;font-size:12.5px;color:#64748b" data-invoice-pay="none">How to pay this bill is sent with the invoice — reply to that email and our team will confirm the details.</div>';
  }
  return h + '</div>';
}

async function loadInvoices(){
  try {
    var r = await fetch(window.location.origin+'/api/v1/invoices', {headers:{Authorization:'Bearer '+(T||'')}});
    if(!r.ok){ INVS = []; }
    else {
      var d = await r.json();
      INVS = Array.isArray(d && d.invoices) ? d.invoices : (Array.isArray(d && d.items) ? d.items : []);
    }
  } catch(e) { INVS = []; }
  var box = document.getElementById('inv');
  if(box) box.innerHTML = renderInvoices();
}

function renderRequests(){
  var h = '';
  if(PREQ_MSG){
    h += '<div style="background:'+(PREQ_MSG.ok?'#f0fdf4':'#fef2f2')+';border-left:4px solid '
      + (PREQ_MSG.ok?'#16a34a':'#dc2626') + ';padding:12px 14px;border-radius:6px;margin-bottom:14px;font-size:14px">'
      + esc(PREQ_MSG.text) + '</div>';
  }
  // WHERE TO SEND THE MONEY, above everything else: a buyer who has just asked to pay needs this
  // sentence, not a scroll past the catalogue.
  h += renderHowToPay();
  // The offer the checkout refusal raised: the customer's next step instead of a dead end.
  if(PREQ_OFFER && !PREQS.some(function(x){ return x.plan_slug === PREQ_OFFER.slug && (x.status === 'open' || x.status === 'contacted'); })){
    h += '<div data-plan-offer="'+esc(PREQ_OFFER.slug)+'" style="background:#fffbeb;border:1px solid #fde68a;border-radius:10px;padding:16px;margin-bottom:16px">'
      + '<p style="font-size:14px;color:#92400e;margin:0 0 10px">Upgrades are not open on this workspace yet — nothing was charged. '
      + 'We can move you onto the <strong>'+esc(PREQ_OFFER.name)+'</strong> plan ourselves and confirm here.</p>'
      + '<button data-request-plan="'+esc(PREQ_OFFER.slug)+'" onclick="requestPlan(\''+esc(PREQ_OFFER.slug)+'\')" '
      + 'style="padding:10px 16px;background:#d97706;color:#fff;border:none;border-radius:8px;font-size:14px;font-weight:600;cursor:pointer">'
      + 'Request the '+esc(PREQ_OFFER.name)+' plan</button></div>';
  }
  // This workspace's own asks, with the state the server holds.
  if(PREQS.length){
    h += '<div style="background:#fff;border:1px solid #e2e8f0;border-radius:10px;padding:16px;margin-bottom:16px">'
      + '<h4 style="font-size:15px;font-weight:700;margin:0 0 10px">Your plan requests</h4>';
    PREQS.forEach(function(q){
      h += '<div data-plan-request="'+esc(q.id)+'" style="padding:8px 0;border-bottom:1px solid #f1f5f9;font-size:13px">'
        + '<div style="display:flex;justify-content:space-between;gap:12px;align-items:center">'
        + '<div><strong>'+esc(q.plan_name || q.plan_slug)+'</strong>'
        + '<span style="color:#94a3b8"> · '+esc(String(q.created_at||'').slice(0,10))+'</span></div>'
        + '<div>'+reqChip(q.status)+'</div></div>';
      // The operator's own sentence, when there is one. A "declined" chip with no explanation is
      // the dead end this screen exists to remove, so the note is rendered where the state is.
      if(q.reply){
        h += '<div data-plan-request-reply style="margin-top:6px;background:#f8fafc;border-left:3px solid #6366f1;padding:8px 10px;border-radius:0 6px 6px 0;font-size:12px;color:#334155;white-space:pre-wrap">'
          + '<strong style="display:block;font-size:11px;color:#64748b;margin-bottom:2px">Note from our team</strong>'
          + esc(q.reply) + '</div>';
      }
      // An ask that is still unanswered can be taken back (2026-10-19): the row is what the operator
      // grants, so an ask the customer no longer wants must not stay in the queue waiting to be
      // acted on. Only the two OPEN states carry the control; an answered ask is a decision already
      // received, and the server refuses to rewrite it (409).
      if(q.status === 'open' || q.status === 'contacted'){
        h += '<div style="margin-top:6px"><button data-withdraw-plan-request="'+esc(q.id)+'" '
          + 'onclick="withdrawRequest(\''+esc(q.id)+'\')" '
          + 'style="padding:5px 10px;background:#fff;color:#64748b;border:1px solid #cbd5e1;border-radius:6px;font-size:12px;cursor:pointer">'
          + 'Withdraw this request</button></div>';
      }
      h += '</div>';
    });
    h += '<p style="font-size:11px;color:#94a3b8;margin:10px 0 0">Our team reads these. You will see the state change here once it is handled — or withdraw one yourself while it is still open.</p></div>';
  }
  return h;
}

/* Take back an ask that is still open. The server answers 200 for the change AND for an ask that was
   already withdrawn (the state the caller asked for is already true), and 409 once the team has
   answered — that sentence is shown as-is rather than guessed at here. */
async function withdrawRequest(id){
  var p = null;
  for(var i=0;i<PREQS.length;i++){ if(String(PREQS[i].id)===String(id)) p = PREQS[i]; }
  var name = p ? (p.plan_name || p.plan_slug) : 'that plan';
  if(!confirm('Withdraw your request for the ' + name + ' plan? Nothing has been charged, and you can ask again later.')) return;
  var token = T || '';
  PREQ_MSG = null;
  try {
    var r = await fetch(window.location.origin+'/api/v1/plan-requests/'+encodeURIComponent(id), {
      method:'DELETE',
      headers:{Authorization:'Bearer '+token}
    });
    var d = {};
    try { d = await r.json(); } catch(e) { d = {}; }
    if(r.ok){
      PREQ_MSG = {ok:true, text:'Request withdrawn. Nothing was charged — you can request the plan again at any time.'};
    } else if(r.status === 409){
      PREQ_MSG = {ok:false, text:(d && d.message) || 'That request has already been answered, so it cannot be withdrawn.'};
    } else {
      PREQ_MSG = {ok:false, text:(d && (d.message||d.error)) || ('The request could not be withdrawn (server answered '+r.status+').')};
    }
  } catch(e) {
    PREQ_MSG = {ok:false, text:'The request could not be withdrawn ('+(e && e.message ? e.message : e)+').'};
  }
  loadRequests();
}

async function requestPlan(slug){
  var p = PLANS[slug] || (PREQ_OFFER && PREQ_OFFER.slug === slug ? PREQ_OFFER : null);
  if(!p) return;
  var token = T || '';
  PREQ_MSG = null;
  /* THE TERM THE CUSTOMER PICKED IS PART OF THE ASK (2026-11-10). This screen has offered a
     "Yearly — 2 months free" switch since 2026-10-24 and prices it from `plans.annual_price`, but
     the request posted the slug ALONE — so on this install (no payment provider: the request IS
     the buying path) a customer who chose Yearly filed an ask the operator could only read as
     monthly, and would be invoiced for a term they had not chosen. */
  var useYear = (TERM === 'year' && Number(p.annual_price||0) > 0);
  var cycle = useYear ? 'year' : 'month';
  try {
    var r = await fetch(window.location.origin+'/api/v1/plan-requests', {
      method:'POST',
      headers:{'Content-Type':'application/json','Authorization':'Bearer '+token},
      body:JSON.stringify({plan_slug:slug, billing_cycle:cycle})
    });
    var d = {};
    try { d = await r.json(); } catch(e) { d = {}; }
    if(!r.ok){
      PREQ_MSG = {ok:false, text:(d && (d.message||d.error)) || ('The request could not be sent (server answered '+r.status+'). Nothing was charged.')};
    } else if(d && d.status === 'existing'){
      // The server answers with the plan AND the term it already holds, so the chip cannot claim a
      // monthly ask to somebody who chose yearly.
      PREQ_MSG = {ok:true, text:(d && d.message) || ('Your request for the '+p.name+' plan is already with our team.')};
    } else {
      /* cron 2026-10-20 — the server now mails the filer a receipt. Say so only when the send
         actually happened: `acknowledged:false` means the row is on record and the mail did not go
         out (no provider configured, or a send failure), so promising a copy would be a lie.
         FAIL CLOSED on a missing field too (measured live 2026-10-20, cron): `=== false` only
         suppressed an EXPLICIT false, so a 200 whose body carried no `acknowledged` at all — an
         older server, a proxy, any caller of this endpoint that is not the current binary — made
         the console promise a copy nothing had queued. The promise needs a positive `true`, which
         is what ADASwift, IncentiveSwift and MissedCall already require. */
      var asked = String((d && d.payment_instructions) || '').trim();
      if(asked) HOWTOPAY = asked;
      var mailed = (d && d.acknowledged === true) ? ' We have emailed you a copy of this request.' : '';
      var termWord = useYear ? ' on the yearly term (2 months free)' : ' on the monthly term';
      PREQ_MSG = {ok:true, text:'Request sent — our team will move this workspace to the '+esc(p.name)+' plan'+termWord+' and confirm here. Nothing was charged.'+mailed};
    }
    PREQ_OFFER = null;
  } catch(e) {
    PREQ_MSG = {ok:false, text:'The request could not be sent ('+(e && e.message ? e.message : e)+'). Nothing was charged — please try again.'};
  }
  loadRequests();
}

/* The operator's queue. Same screen, admin arm: a workspace ask that nobody can see is the defect
   this whole screen was fixed for, so the list and the state buttons live beside the plans. */
async function loadAdminRequests(){
  var box = document.getElementById('preq-admin');
  if(!box) return;
  try {
    var token = T || '';
    var r = await fetch(window.location.origin+'/api/v1/admin/plan-requests', {headers:{Authorization:'Bearer '+token}});
    if(!r.ok){ box.innerHTML = ''; return; }
    var d = await r.json();
    var list = Array.isArray(d && d.requests) ? d.requests : [];
    if(!list.length){ box.innerHTML = ''; return; }
    var h = '<div data-admin-plan-requests style="background:#fff;border:2px solid #6366f1;border-radius:10px;padding:16px;margin-bottom:20px">'
      + '<h4 style="font-size:15px;font-weight:700;margin:0 0 4px">Plan requests from workspaces ('+list.length+')</h4>'
      + '<p style="font-size:11px;color:#64748b;margin:0 0 10px">Every ask a customer filed because the install has no payment provider. '
      + 'Move the state on here — the customer sees it on their own Upgrade screen.</p>';
    list.forEach(function(q){
      h += '<div data-admin-plan-request="'+esc(q.id)+'" style="padding:8px 0;border-bottom:1px solid #f1f5f9;font-size:13px">'
        + '<div style="display:flex;justify-content:space-between;gap:10px;align-items:center">'
        + '<div><strong>'+esc(q.tenant_name)+'</strong> · '+esc(q.plan_name || q.plan_slug)
        + ' <span data-term-chip="'+esc(q.billing_cycle||'monthly')+'" style="font-size:10px;font-weight:700;padding:1px 6px;border-radius:4px;background:'+(q.billing_cycle==='yearly'?'#dcfce7':'#f1f5f9')+';color:'+(q.billing_cycle==='yearly'?'#166534':'#475569')+'">'+esc(q.billing_cycle==='yearly'?'Yearly':'Monthly')+'</span>'
        + '<div style="color:#94a3b8;font-size:11px">'+esc(q.requested_by||'')+' · '+esc(String(q.created_at||'').slice(0,16).replace('T',' '))+'</div></div>'
        + '<div style="display:flex;gap:6px;align-items:center">'+reqChip(q.status);
      /* Exactly three states, fleet contract 2026-11-27. `done`/`declined` are read as Closed and are
         no longer offered: the outcome belongs in the note, not in a second vocabulary. */
      [['open','Open'],['contacted','Contacted'],['closed','Closed']].forEach(function(a){
        var qs = (q.queue_status || q.status);
        if(qs !== a[0]){
          h += '<button data-set-status="'+esc(q.id)+'" data-status="'+a[0]+'" onclick="setRequestStatus(\''+esc(q.id)+'\',\''+a[0]+'\')" '
            + 'style="padding:4px 8px;font-size:11px;border:1px solid #cbd5e1;background:#f8fafc;border-radius:6px;cursor:pointer">'+a[1]+'</button>';
        }
      });
      h += '</div></div>'
        + '<div style="display:flex;gap:6px;margin-top:6px">'
        + '<input data-reply-for="'+esc(q.id)+'" value="'+esc(q.reply||'')+'" placeholder="A note the customer reads on their Upgrade screen" '
        + 'style="flex:1;padding:6px 8px;font-size:12px;border:1px solid #cbd5e1;border-radius:6px">'
        + '<button onclick="saveRequestReply(\''+esc(q.id)+'\',\''+esc(q.status)+'\')" '
        + 'style="padding:4px 10px;font-size:11px;border:1px solid #6366f1;background:#eef2ff;color:#3730a3;border-radius:6px;cursor:pointer">Save note</button>'
        + '</div></div>';
    });
    h += '</div>';
    box.innerHTML = h;
  } catch(e) { box.innerHTML = ''; }
}

async function setRequestStatus(id, status){
  var token = T || '';
  try {
    var r = await fetch(window.location.origin+'/api/v1/admin/plan-requests/'+id, {
      method:'PUT',
      headers:{'Content-Type':'application/json','Authorization':'Bearer '+token},
      body:JSON.stringify({status:status, reply:replyBoxValue(id)})
    });
    if(!r.ok){ var d = {}; try { d = await r.json(); } catch(e) {} alert((d && (d.message||d.error)) || ('Could not update ('+r.status+')')); return; }
  } catch(e) { alert('Could not update: '+e.message); return; }
  loadAdminRequests();
  loadRequests();
}

function replyBoxValue(id){
  var el = document.querySelector('[data-reply-for="'+id+'"]');
  return el ? String(el.value || '') : '';
}

/* Save the note on its own, leaving the state where it is: a "contacted" ask that needs one more
   sentence, or a note corrected after the fact, should not force a state change to be recorded. */
async function saveRequestReply(id, status){
  var token = T || '';
  try {
    var r = await fetch(window.location.origin+'/api/v1/admin/plan-requests/'+id, {
      method:'PUT',
      headers:{'Content-Type':'application/json','Authorization':'Bearer '+token},
      body:JSON.stringify({status:status, reply:replyBoxValue(id)})
    });
    if(!r.ok){ var d = {}; try { d = await r.json(); } catch(e) {} alert((d && (d.message||d.error)) || ('Could not save the note ('+r.status+')')); return; }
  } catch(e) { alert('Could not save the note: '+e.message); return; }
  loadAdminRequests();
  loadRequests();
}

function termButton(v,label){
  var on = (TERM === v);
  return '<button type="button" data-term="'+v+'" onclick="setTerm(\''+v+'\')" style="padding:8px 14px;border-radius:999px;font-size:13px;font-weight:600;cursor:pointer;border:1px solid '+(on?'#6366f1':'#e2e8f0')+';background:'+(on?'#eef2ff':'#fff')+';color:'+(on?'#4338ca':'#475569')+'">'+label+'</button>';
}
function setTerm(v){ if(v !== TERM){ TERM = v; renderUpgrade(LAST_PLANS); } }

function renderUpgrade(plans){
  // Which plan is this workspace ACTUALLY on? `/auth/me` carries the plans row the account is
  // subscribed to (`current_plan`, with its real `slug`), and `plan_name` is the human label.
  // FunnelSwift sells TWO products (Capture and Kinetic) and BOTH have a free plan, so deciding by
  // "is it free" marked Capture Free AND Kinetic Free as "Current Plan" for a Capture account at
  // the same time — and hid the way up from the other one. Match the SLUG when the server gave us one,
  // the NAME otherwise; if neither resolves, leave every row actionable rather than mark a wrong one.
  PLANS = {};
  LAST_PLANS = plans || [];
  plans.forEach(function(p){ if(p && p.slug) PLANS[p.slug] = p; });

  var cp = (window.U && window.U.current_plan) || null;
  var curSlug = (cp && cp.slug) ? String(cp.slug) : '';
  var currentPlan = (cp && cp.name) || (window.U && (window.U.plan_name||window.U.plan)) || 'Free';
  /* A RETIRED PLAN IS NOT AN OFFER (2026-11-16). `PUT /api/v1/admin/plans/:id/listing` lets the
     operator withdraw a plan from sale; it already hid the plan from the anonymous price list, but
     THIS screen reads the authenticated `/api/v1/plans`, which still returned it — so a withdrawn
     plan stayed on sale to every existing customer and could still be requested. The list now
     carries `is_active`, and a plan that is off sale is dropped from the tiles. The ONE exception is
     the workspace's own current plan: a customer already on a retired plan must still see which plan
     they are on, so it keeps its tile, marked as current, and nothing else. */
  var offered = (plans || []).filter(function(p){
    if(!p) return false;
    if(p.is_active === false) return curSlug ? (String(p.slug) === curSlug) : false;
    return true;
  });
  if(offered.length !== (plans || []).length){ plans = offered; LAST_PLANS = offered; }
  var html = '<div style="max-width:900px;margin:0 auto"><h2 style="font-size:22px;font-weight:700">Upgrade Your Plan</h2>';
  html += '<p style="color:#64748b;margin-bottom:12px">Current: <strong>'+esc(currentPlan)+'</strong></p>';
  // SAY IT BEFORE THE CLICK (2026-10-25). Measured live on this installation: `payment_providers`
  // is empty and every `plans.purchase_url` is NULL, so `POST /api/v1/checkout/create` refuses every
  // paid tier with 503 `payment_provider_not_configured`. The screen used to let a customer pick a
  // tier, press Upgrade and only THEN learn the till is shut — one dead-end click on the surface
  // that takes money. The catalogue already carries `purchase_url` per plan, so the screen can tell
  // the difference: when NO paid tier carries a hosted payment page, it says so up front and the
  // cards below become a choice of plan rather than a promise of immediate purchase.
  var anyBuyable = (plans || []).some(function(p){
    return Number(p && p.price) > 0 && p.purchase_url && String(p.purchase_url).trim() !== '';
  });
  if (!anyBuyable && (plans || []).some(function(p){ return Number(p && p.price) > 0; })) {
    // The sentence must name the button the customer can actually see (2026-11-08): when the till's
    // own read says this install cannot charge, the paid tiles say "Request this plan", so telling
    // the reader to press "Upgrade" would point at a control that is not on the screen.
    var shutNow = (typeof PAYCFG !== 'undefined' && PAYCFG && PAYCFG.configured === false);
    html += '<div data-payments-closed="1" data-payments-closed-manner="' + (shutNow ? 'request' : 'upgrade') + '" style="margin:0 0 16px;padding:12px 14px;background:#fffbeb;'
          + 'border:1px solid #fde68a;border-radius:10px;color:#92400e;font-size:13.5px;line-height:1.45">'
          + '<strong>Payments are not open yet.</strong> Pick the plan you want below and press '
          + '<strong>' + (shutNow ? 'Request this plan' : 'Upgrade') + '</strong> — your request is recorded against this workspace and the team '
          + 'moves you onto that plan as soon as billing opens. Nothing is charged today.'
          + '</div>';
  }
  // TERM SWITCH (2026-10-24). The public pricing page sells every paid tier with a yearly price
  // ("$9/month or $89 a year (two months free)") and `plans.annual_price` has carried those numbers
  // all along, but this screen only ever priced the monthly rate — so the yearly deal the site
  // advertises could not be bought from the surface where a customer actually buys.
  html += '<div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:0 0 16px">'
        + '<span style="font-size:13px;color:#64748b">Billing term:</span>'
        + termButton('month','Monthly')
        + termButton('year','Yearly \u2014 2 months free')
        + '</div>';
  html += '<div id="preq-admin"></div><div id="preq"></div><div id="inv"></div>';
  html += '<div style="display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:16px">';
  
  plans.forEach(function(p){
    var isCurrent = curSlug ? (p.slug === curSlug) : (p.name === currentPlan);
    var bg = isCurrent ? '#eef2ff' : '#fff';
    var border = isCurrent ? '2px solid #6366f1' : '1px solid #e2e8f0';
    html += '<div style="background:'+bg+';border:'+border+';border-radius:12px;padding:20px;display:flex;flex-direction:column">';
    html += '<div style="margin-bottom:16px"><h4 style="font-size:16px;font-weight:700;margin:0">'+esc(p.name)+'</h4>';
    html += '<span style="font-size:10px;color:#6366f1;background:#eef2ff;padding:2px 8px;border-radius:4px;font-weight:600">'+esc(String(p.side||'').toUpperCase())+'</span></div>';
    var _mo = Number(p.price === null || p.price === undefined ? 0 : p.price);
    var _yr = Number(p.annual_price === null || p.annual_price === undefined ? 0 : p.annual_price);
    if(TERM === 'year' && _yr > 0){
      // The saving is computed from the two figures in the same row, so a price change can never
      // leave a stale "2 months free" claim on the card.
      var _freeMonths = Math.round((_mo * 12 - _yr) / (_mo > 0 ? _mo : 1));
      var _saving = _freeMonths >= 1 ? (_freeMonths + ' month' + (_freeMonths === 1 ? '' : 's') + ' free') : ('$' + (_mo * 12 - _yr).toFixed(2) + ' off a year');
      html += '<div style="margin-bottom:2px"><span style="font-size:28px;font-weight:800">$'+esc(String(_yr))+'</span><span style="color:#64748b;font-size:13px">/year</span></div>';
      html += '<div style="margin-bottom:12px;font-size:12px;color:#16a34a;font-weight:600">$'+esc((_yr/12).toFixed(2))+'/mo \u2014 '+esc(_saving)+'</div>';
    } else {
      html += '<div style="margin-bottom:12px"><span style="font-size:28px;font-weight:800">$'+esc(p.price)+'</span><span style="color:#64748b;font-size:13px">/mo</span></div>';
      if(TERM === 'year' && _mo > 0){
        html += '<div style="margin:-8px 0 12px;font-size:12px;color:#64748b">Monthly only \u2014 this tier has no yearly price</div>';
      }
    }
    
    [
      {l:'Cards',v:p.max_cards},{l:'QR Codes',v:p.max_qr_codes},
      {l:'Forms',v:p.max_forms},{l:'Leads',v:p.max_leads},
      {l:'Card scans',v:p.max_ocr_scans},{l:'Tags',v:p.max_tags},
      {l:'Domains',v:p.max_custom_domains},{l:'Team',v:p.max_team_members}
    ].forEach(function(x){
      // `-1` is this app's storage convention for "unlimited" (plans.max_leads / max_tags carry it
      // on kinetic-pro). Only NULL used to render as the glyph, so a -1 printed as the literal text
      // "-1" beside a price on a buying surface (measured 2026-10-17, kanban t_8724c2bf).
      //
      // Card scans and Team joined this list because the customer's OWN dashboard names all EIGHT
      // allowances, and this comparison named only six — so the one limit that separates Capture
      // Free (10 scans) from Capture Starter (25 scans) was invisible on the very screen that sells
      // it, and a shopper could not check any Card-scans or Team figure they had just read at home
      // (measured live 2026-10-24: `plans` rows carry max_ocr_scans 10/25/NULL and max_team_members
      // 1 on every tier, while upgrade.js listed neither).
      //
      // A ZERO allowance is not a quantity either. The dashboard says "not on this plan" for one, so
      // a bare "0" here read as a count — on Capture Starter it made QR Codes look like a DOWNGRADE
      // from the free tier's 5. Same plan row, same read, so both surfaces say "Not included".
      var v = (x.v === null || x.v === undefined || Number(x.v) < 0) ? String.fromCharCode(8734)
            : (Number(x.v) === 0 ? 'Not included' : x.v);
      html += '<div style="display:flex;justify-content:space-between;font-size:11px;padding:3px 0;border-bottom:1px solid #f1f5f9"><span style="color:#64748b">'+x.l+'</span><span style="font-weight:600">'+v+'</span></div>';
    });
    
    html += '<div style="margin-top:8px;font-size:11px">';
    if(p.has_remove_branding) html += '<div style="color:#16a34a">&#10003; Remove Branding</div>';
    if(p.has_webhooks) html += '<div style="color:#16a34a">&#10003; Webhooks</div>';
    if(p.has_dual_routing) html += '<div style="color:#16a34a">&#10003; Dual Routing</div>';
    if(p.has_mini_funnels) html += '<div style="color:#16a34a">&#10003; Micro Pages</div>';
    if(p.has_card_gating) html += '<div style="color:#16a34a">&#10003; Card Gating</div>';
    html += '</div>';
    
    html += '<div style="margin-top:auto;padding-top:12px">';
    // A $0 plan is not purchasable. `POST /api/v1/checkout/create` refuses one 400 "That plan costs
    // nothing — there is nothing to check out." (measured live 2026-10-15 on a real workspace token),
    // so on this install — which sells TWO products (Capture, Kinetic) and each has a free tier —
    // every non-current FREE tier rendered an "Upgrade" button whose only possible outcome was that
    // error. The button is replaced by a chip that says what is true, and each branch carries a
    // data- attribute so the rendered state can be asserted without reading button labels.
    // kanban t_ff1f0d6b.
    var price = Number(p.price === null || p.price === undefined ? 0 : p.price);
    if(isCurrent){
      html += '<div style="text-align:center;padding:10px;background:#6366f1;color:#fff;border-radius:8px;font-size:13px;font-weight:600">Current Plan</div>';
    } else if(price <= 0){
      // A $0 TIER IS SWITCHABLE — from ANOTHER $0 TIER (2026-11-01). This cell used to be a dead
      // chip — "Free plan — nothing to pay" with no control — because `POST /api/v1/checkout/create`
      // refused a $0 plan ("That plan costs nothing"). But the APP ITSELF tells a customer to make
      // exactly this move: the card gate refuses a Kinetic card on Capture Free with "The Kinetic
      // Free plan includes it — open Upgrade to switch to it.", and the operator's plan-request
      // queue then had to grant a plan that costs nothing. The server now switches a workspace
      // between two $0 tiers directly (see `create_checkout_session`), so the chip becomes the
      // control the app's own sentence promises.
      //
      // A PAYING workspace is the other case, and it is NOT a switch (2026-11-01). `checkout/create`
      // refuses a paid→free move on purpose — it would cancel a term the customer already paid for —
      // so pressing "Switch" there answered 503 payment_provider_not_configured, and before this
      // change a $0 tile offered a paying customer nothing at all. `POST /api/v1/plan-requests` now
      // accepts a $0 plan from a paid workspace, so the tile ASKS instead: the request lands in the
      // queue the operator already works, and the screen says plainly that the team will make the
      // move. Nobody is charged either way.
      var onPaidPlan = !!(cp && Number(cp.price) > 0);
      if(onPaidPlan){
        html += '<button data-request-free="'+esc(p.slug)+'" onclick="requestPlan(\''+esc(p.slug)+'\')" style="width:100%;padding:10px;background:#fff;color:#4338ca;border:1px solid #6366f1;border-radius:8px;font-size:14px;font-weight:600;cursor:pointer">Request this plan</button>';
      } else {
        html += '<button data-switch-plan="'+esc(p.slug)+'" onclick="switchFreePlan(\''+esc(p.slug)+'\')" style="width:100%;padding:10px;background:#fff;color:#4338ca;border:1px solid #6366f1;border-radius:8px;font-size:14px;font-weight:600;cursor:pointer">Switch to this plan</button>';
      }
    } else {
      // ASK THE TILL, NOT THE CUSTOMER (2026-11-08). `PAYCFG` is this page's read of
      // GET /api/v1/checkout/status; `configured === false` means the install holds no payment
      // provider, and with no plan carrying a hosted page (`anyBuyable`) a press of "Upgrade" can
      // ONLY be refused. Measured live: two `checkout/create REFUSED: no active payment provider`
      // ERROR lines today, each written by a customer pressing this exact button. The paid tile now
      // offers the request path the page already uses for a paid→free move, so one press files the
      // request without a purchase attempt that cannot succeed. A null PAYCFG (probe failed) keeps
      // the Upgrade button, so a slow status call never hides a working purchase.
      var tillShut = !anyBuyable && (typeof PAYCFG !== 'undefined' && PAYCFG && PAYCFG.configured === false);
      if(tillShut){
        html += '<button data-request-plan="'+esc(p.slug)+'" onclick="requestPlan(\''+esc(p.slug)+'\')" style="width:100%;padding:10px;background:#fff;color:#4338ca;border:1px solid #6366f1;border-radius:8px;font-size:14px;font-weight:600;cursor:pointer">Request this plan</button>';
      } else {
        // TWO RAILS (ARCHITECTURE 4.17): card at list − 5%, PayPal at list. Both numbers, two buttons.
        html += railButtons(p);
      }
    }
    html += '</div></div>';
  });
  
  html += '</div></div>';
  $("ct").innerHTML = html;
}

/* Move a workspace onto a $0 tier, immediately. The server does this itself
   (`create_checkout_session`: price 0 AND annual 0, and only when the plan being LEFT is also $0 —
   a paid workspace asking for a free tier stays on the operator path). Two outcomes are real:
   `switched` and `already_on_plan`; both answer 200 and both are true statements, so both are shown
   as the server wrote them rather than re-worded here. The plan the page prints afterwards is the
   one `/auth/me` now reports, so the header, the plan cards' "Current Plan" marker and the
   dashboard's plan strip all move together — a reload cannot disagree with what the customer was
   just told. */
function switchFreePlan(slug){
  var planObj = PLANS[slug] || null;
  var label = (planObj && planObj.name) ? planObj.name : slug;
  if(!confirm('Switch this workspace to the ' + label + ' plan?\n\n' +
      'Nothing is charged \u2014 this plan costs nothing. The change is immediate: the allowances ' +
      'listed on the cards above apply from now on, so anything above them stops working until you ' +
      'switch back.')) return;
  try {
    var token = T || '';
    fetch(window.location.origin+'/api/v1/checkout/create', {
      method:'POST',
      headers:{'Content-Type':'application/json','Authorization':'Bearer '+token},
      body:JSON.stringify({plan_slug:slug, billing_cycle:'month'})
    }).then(function(r){
      return r.text().then(function(t){
        var d = {};
        try { d = JSON.parse(t); } catch(e) { d = { _raw: String(t || '').slice(0, 200) }; }
        d._status = r.status; d._ok = r.ok; return d;
      });
    }).then(function(d){
      if(d && (d.status === 'switched' || d.status === 'already_on_plan')){
        PREQ_MSG = { ok:true, text: d.message || ('You are now on the ' + label + ' plan. Nothing was charged.') };
        var paint = function(){ PREQ_OFFER = null; LPU(); window.scrollTo(0,0); };
        if(typeof api === 'function'){
          api('/api/v1/auth/me').then(function(u){ if(u && !u.error) window.U = u; paint(); });
        } else { paint(); }
        return;
      }
      alert('The plan could not be switched \u2014 nothing was charged.\n\n' +
        ((d && (d.message || d.error || d._raw)) || ('the server answered ' + ((d && d._status) || 'no reply'))));
    }).catch(function(e){
      alert('The plan could not be switched (' + ((e && e.message) ? e.message : e) +
        '). Nothing was charged \u2014 please check your connection and try again.');
    });
  } catch(e) { alert('Error: ' + e.message); }
}

/* TWO RAILS (ARCHITECTURE 4.17). `p` is a catalogue row; the card price is the plan's own price and
   the list price is derived (÷ 0.95 to the cent) — the same arithmetic the server charges. This
   client-side copy is for DISPLAY only: the charge always comes from the server, never from here. */
function termCents(p){
  var mo = Number(p.price === null || p.price === undefined ? 0 : p.price);
  var yr = Number(p.annual_price === null || p.annual_price === undefined ? 0 : p.annual_price);
  var useYear = (TERM === 'year' && yr > 0);
  var raw = useYear ? yr : mo;
  return Math.round(raw * 100);
}

/* The two buttons the till offers, both numbers shown before payment. The card button pins the
   discount copy the server sent (never retyped here); PayPal is offered only when the server says
   that rail can take money. A gateway is never named (David, 2026-12-11). */
function railButtons(p){
  var cardCents = termCents(p);
  var listCents = Math.round(cardCents * 20 / 19); // ÷ 0.95 to the cent
  var card = '$' + (cardCents/100).toFixed(2).replace(/\.00$/,'');
  var list = '$' + (listCents/100).toFixed(2);
  var copy = (RAILS && RAILS.card && RAILS.card.copy) || '5% off when you pay by card';
  var paypalOpen = !!(RAILS && RAILS.paypal && RAILS.paypal.available);
  var h = '<div data-rail-buttons="'+esc(p.slug)+'" style="display:flex;flex-direction:column;gap:6px">';
  h += '<button data-pay-card="'+esc(p.slug)+'" onclick="upgradeTo(\''+esc(p.slug)+'\',\'card\')" '
    + 'style="width:100%;padding:10px;background:#6366f1;color:#fff;border:none;border-radius:8px;font-size:13px;font-weight:600;cursor:pointer">'
    + 'Credit card · '+card+' <span style="opacity:.85">('+esc(copy)+')</span></button>';
  if(paypalOpen){
    h += '<button data-pay-paypal="'+esc(p.slug)+'" onclick="upgradeTo(\''+esc(p.slug)+'\',\'paypal\')" '
      + 'style="width:100%;padding:10px;background:#fff;color:#1e293b;border:1px solid #e2e8f0;border-radius:8px;font-size:13px;font-weight:600;cursor:pointer">'
      + 'PayPal · '+list+'</button>';
  }
  h += '</div>';
  return h;
}

function upgradeTo(slug, rail){
  // The confirmation names the PLAN and the AMOUNT, never the internal slug. Measured live
  // 2026-10-21 in Chromium on app.funnelswift.net: pressing Upgrade raised
  // "Upgrade to kinetic-pro plan?" — an internal identifier on the one screen where the price is
  // the whole question. The name/price come from the catalogue row this screen already rendered,
  // so the confirmation can never disagree with the card the customer just read.
  var planObj = PLANS[slug] || (PREQ_OFFER && PREQ_OFFER.slug === slug ? PREQ_OFFER : null);
  var label = (planObj && planObj.name) ? planObj.name : slug;
  var rawMo = planObj ? Number(planObj.price === null || planObj.price === undefined ? 0 : planObj.price) : 0;
  var rawYr = planObj ? Number(planObj.annual_price === null || planObj.annual_price === undefined ? 0 : planObj.annual_price) : 0;
  var useYear = (TERM === 'year' && rawYr > 0);
  var raw = useYear ? rawYr : rawMo;
  // The rail the buyer pressed, and the amount THAT rail charges (card = the plan price, PayPal = list).
  rail = (rail === 'paypal') ? 'paypal' : 'card';
  var railRaw = (rail === 'paypal' && raw > 0) ? (Math.round(raw * 100 * 20 / 19) / 100) : raw;
  var amount = railRaw > 0 ? ' — $' + (railRaw % 1 === 0 ? String(railRaw) : railRaw.toFixed(2)) + (useYear ? '/year' : '/month') + (rail === 'paypal' ? ' (PayPal)' : '') : '';
  // What pressing OK actually does depends on whether THIS install can take money. The page above
  // already says which arm it is ("Upgrades are not switched on…" when checkout/status reports
  // configured=false), so the confirm must say the same thing: promising a payment provider that
  // does not exist — and staying silent about the request that IS filed — is the one place a buyer
  // is asked to agree to something the next screen contradicts.
  var payOff = (typeof PAYCFG !== 'undefined' && PAYCFG && PAYCFG.configured === false);
  var promise = payOff
    ? 'Payments are not open on this installation yet. Pressing OK files a request for this plan against your workspace \u2014 our team switches it on by hand, and nothing is charged today.'
    : 'Nothing is charged until the payment provider confirms the payment.';
  if(!confirm('Upgrade this workspace to ' + label + amount + '?\n\n' + promise)) return;
  try {
    var token = T || '';
    fetch(window.location.origin+'/api/v1/checkout/create', {
      method:'POST',
      headers:{'Content-Type':'application/json','Authorization':'Bearer '+token},
      body:JSON.stringify({plan_slug:slug, billing_cycle:(useYear?'year':'month'), rail:rail})
    }).then(function(r){
      // The reply is NOT always JSON. A failed purchase can come back as a 5xx whose body the CDN
      // in front of this host has REPLACED (measured: the origin answered 502 application/json with
      // Stripe's own reason, while app.funnelswift.net answered 502 text/plain `error code: 502`), or
      // as a proxy/network error with no body at all. Reading it as TEXT and parsing defensively is
      // what stops a failed upgrade from showing the customer NOTHING at all.
      return r.text().then(function(t){
        var d = {};
        try { d = JSON.parse(t); } catch(e) { d = { _raw: String(t || '').slice(0, 200) }; }
        d._status = r.status;
        d._ok = r.ok;
        return d;
      });
    }).then(function(data){
      if(data && data.url) { window.location.href = data.url; return; }
      // A refusal that NAMES its cause (the provider's own words, e.g. Stripe's "Invalid API Key
      // provided") is the most useful thing we can show — but a buyer mid-purchase also needs to be
      // told the one thing they care about, and a refused /checkout/create never creates a session,
      // so no charge can have occurred on ANY of its failure arms.
      //
      // 2026-10-19: this used to END in an alert. An alert is not a record — a reload erased it, and
      // the operator never learned that someone tried to buy. The refusal now raises an inline
      // offer with ONE real next step (file the ask), which is written to `plan_requests` and read
      // back from the server. The customer's line still leads, and "nothing was charged" is still
      // said first, because that is what a buyer mid-purchase needs to know.
      if(data && data.message) {
        var operatorMsg = /provider|not configured/i.test(data.message);
        if(operatorMsg && PLANS[slug]){
          // THE REFUSAL ALREADY FILED IT (measured live 2026-11-01 in Chromium on this app).
          // `POST /api/v1/checkout/create` answers 424 (was 503 before 2026-11-07) with `request_recorded: true` plus the row it
          // wrote, so the SERVER records the ask in the very press that refuses the checkout. This
          // page ignored that flag and posted /api/v1/plan-requests a SECOND time; the server deduped
          // the twin onto the row it had just written, `requestPlan` read `status: 'existing'`, and
          // the customer's FIRST press was answered "Your request … is already with our team" — as if
          // they had asked before, on a workspace that had never asked. Read the server's own flag:
          // confirm what actually happened, and file through /plan-requests only when it did NOT
          // record the request (a pre-flag install, or a refusal that filed nothing).
          var recorded = (data.request_recorded === true);
          var prq = (data.plan_request) || {};
          var askedName = prq.plan_name || PLANS[slug].name || slug;
          if(recorded){
            PREQ_OFFER = null;
            PREQ_MSG = { ok:true, text: (prq.already_open === true)
              ? 'You already have an open request for the ' + askedName + ' plan — our team is on it, and its live status is listed below.'
              : 'Request recorded — nothing was charged. Our team will move this workspace to the ' + askedName + ' plan and confirm here; its live status is listed below.'
                  // A COPY THE BUYER CAN KEEP (2026-11-05). The refusal now mails the receipt; say so,
                  // but only when the server confirms it queued the mail — a promise with no send
                  // behind it is the same class of lie as "request recorded" with no row.
                  + (data.receipt_emailed === true ? ' A copy of your request has been emailed to you.' : '') };
            loadRequests();
            window.scrollTo(0,0);
            return;
          }
          PREQ_OFFER = { slug: slug, name: PLANS[slug].name || slug };
          PREQ_MSG = { ok:true, text:'Upgrades are not open on this workspace yet — nothing was charged.' };
          loadRequests();
          window.scrollTo(0,0);
          // ONE PRESS FILES IT (cron 2026-10-20). Measured LIVE in Chromium on app.funnelswift.net
          // before this change: pressing Upgrade answered 503 /api/v1/checkout/create and only
          // RENDERED the offer card — GET /api/v1/plan-requests still returned 0 rows, so a buyer
          // who pressed once had asked for nothing. The ask is filed on that same press; the button
          // stays as the retry control (requestPlan's catch arm leaves PREQ_OFFER set on failure).
          requestPlan(slug);
          return;
        }
        var lead = operatorMsg
          ? 'Upgrades are not open on this workspace yet \u2014 nothing was charged.'
          : 'The upgrade could not be started \u2014 nothing was charged.';
        alert(lead + '\n\n' + data.message);
        return;
      }
      if(!data || !data._ok){
        alert('The upgrade could not be started (the server answered ' +
          ((data && data._status) || 'no reply') + '). Nothing was charged.\n\n' +
          'Please try again in a moment.');
        return;
      }
      alert('Upgrade request submitted. We will contact you.');
    }).catch(function(e){
      alert('The upgrade could not be started (' + ((e && e.message) ? e.message : e) +
        '). Nothing was charged — please check your connection and try again.');
    });
  } catch(e) { alert('Error: '+e.message); }
}
