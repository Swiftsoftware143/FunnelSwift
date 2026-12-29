//! The editor's instant preview: the same Rust renderer, checker and picker as the server,
//! compiled to WebAssembly so each keystroke re-renders the card in the browser. The server
//! still checks on save (PUT content), so this is only for speed.
//!
//! Build: `cargo build --release --target wasm32-unknown-unknown` (in this folder).
//! JavaScript: write a JSON request into memory from `kc_alloc`, call `kc_call(ptr, len)`,
//! read `kc_out_len()` bytes from the returned pointer. See `assets/kinetic-preview.js`.
//!
//! Requests (JSON):
//!   { "op": "view",   "content": {..}, "cards": [{id,name}], "campaigns": [ids] | null }
//!   { "op": "apply",  ..., "pick": { item, title?, value?, network?, open? } }
//!   { "op": "remove", ..., "key": "contacts.2" }
//!   { "op": "start",  "template": "starter_biz_card" }
//! Reply: { ok, content, html, entries, groups, warnings, section? } or { ok: false, problems }.

use std::cell::RefCell;
use std::collections::HashMap;

use kinetic_cards::catalog;
use kinetic_cards::model::CardContent;
use kinetic_cards::picker;
use kinetic_cards::render::{self, Assets, BookingSlot, BookingView, LinkedCard, RenderOptions};
use kinetic_cards::validate::{self, CardSummary, Ctx, Incentive};
use serde_json::{json, Value};

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn kc_alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p` and `n` must come from `kc_alloc`.
#[no_mangle]
pub unsafe extern "C" fn kc_free(p: *mut u8, n: usize) {
    drop(Vec::from_raw_parts(p, 0, n));
}

#[no_mangle]
pub extern "C" fn kc_out_len() -> usize {
    OUT.with(|o| o.borrow().len())
}

/// # Safety
/// `p` must point at `n` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn kc_call(p: *const u8, n: usize) -> *const u8 {
    let input = std::slice::from_raw_parts(p, n);
    let reply = match serde_json::from_slice::<Value>(input) {
        Ok(v) => call(&v),
        Err(e) => json!({ "ok": false, "problems": [{ "path": "", "code": "invalid", "message": e.to_string() }] }),
    };
    OUT.with(|o| {
        let mut o = o.borrow_mut();
        *o = reply.to_string().into_bytes();
        o.as_ptr()
    })
}

fn problems(p: Vec<validate::Problem>) -> Value {
    json!({ "ok": false, "problems": p })
}

pub fn call(req: &Value) -> Value {
    let cards: Vec<CardSummary> = req["cards"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| Some(CardSummary { id: c["id"].as_str()?.into(), slug: c["id"].as_str()?.into(), name: c["name"].as_str().unwrap_or("").into(), links_to: vec![] }))
                .collect()
        })
        .unwrap_or_default();
    let campaigns = req.get("campaigns").filter(|c| !c.is_null()).map(|c| c.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default());
    let ctx = Ctx {
        own_cards: Some(cards.clone()),
        this_card_id: req["card_id"].as_str().map(String::from),
        incentive: Some(match &campaigns {
            Some(ids) => Incentive::Campaigns(ids.clone()),
            None => Incentive::NotConnected,
        }),
        preview: true,
        ..Ctx::default()
    };
    let op = req["op"].as_str().unwrap_or("view");
    if op == "qr" {
        let text = req["text"].as_str().unwrap_or("");
        return match qrcode::QrCode::new(text.as_bytes()) {
            Ok(code) => json!({ "ok": true, "svg": code.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).quiet_zone(true).build() }),
            Err(_) => json!({ "ok": false }),
        };
    }
    if op == "start" {
        let Some(t) = catalog::template(req["template"].as_str().unwrap_or("")) else {
            return json!({ "ok": false, "problems": [{ "path": "template", "code": "unknown_template", "message": "No such template." }] });
        };
        return view(t.sample.clone(), &ctx, &cards, &campaigns, req, None);
    }
    let mut content: CardContent = match serde_json::from_value(req["content"].clone()) {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "problems": [{ "path": "content", "code": "invalid", "message": e.to_string() }] }),
    };
    let Some(t) = catalog::template(&content.template) else {
        return json!({ "ok": false, "problems": [{ "path": "template", "code": "unknown_template", "message": "No such template." }] });
    };
    let mut section = None;
    match op {
        "apply" => {
            let pick: picker::Pick = match serde_json::from_value(req["pick"].clone()) {
                Ok(p) => p,
                Err(e) => return json!({ "ok": false, "problems": [{ "path": "pick", "code": "invalid", "message": e.to_string() }] }),
            };
            match picker::apply(&mut content, t, &pick) {
                Ok(s) => section = Some(s),
                Err(p) => return problems(vec![p]),
            }
        }
        "update" => {
            let pick: picker::Pick = match serde_json::from_value(req["pick"].clone()) {
                Ok(p) => p,
                Err(e) => return json!({ "ok": false, "problems": [{ "path": "pick", "code": "invalid", "message": e.to_string() }] }),
            };
            if let Err(p) = picker::update(&mut content, t, req["key"].as_str().unwrap_or(""), &pick) {
                return problems(vec![p]);
            }
        }
        "remove" => {
            if let Err(p) = picker::remove(&mut content, t, req["key"].as_str().unwrap_or("")) {
                return problems(vec![p]);
            }
        }
        _ => {}
    }
    view(content, &ctx, &cards, &campaigns, req, section)
}

fn view(content: CardContent, ctx: &Ctx, cards: &[CardSummary], campaigns: &Option<Vec<String>>, req: &Value, section: Option<&str>) -> Value {
    let ok = match validate::validate(content, ctx) {
        Ok(ok) => ok,
        Err(p) => return problems(p),
    };
    let c = ok.content;
    let t = catalog::template(&c.template).expect("checked");
    let mut o = RenderOptions {
        assets: Assets::None,
        vcard_url: "#save-contact".into(),
        lead_url: "#lead".into(),
        ics_url: "#add-to-calendar".into(),
        privacy_url: Some("#privacy".into()),
        terms_url: Some("#terms".into()),
        claim_url: None,
        // The editor shows the card; the age screen only when asked to.
        age_ok: !req["show_gate"].as_bool().unwrap_or(false),
        legal: Some(kinetic_cards::legal::LegalTexts {
            privacy: req["legal"]["privacy"].as_str().map(String::from).filter(|s| !s.trim().is_empty()),
            terms: req["legal"]["terms"].as_str().map(String::from).filter(|s| !s.trim().is_empty()),
        }),
        ..RenderOptions::default()
    };
    for s in cards {
        o.cards.insert(s.id.clone(), LinkedCard { url: format!("#{}", s.id), embed_url: format!("#{}", s.id) });
    }
    if let Some(ids) = campaigns {
        o.rewards = ids.iter().map(|id| (id.clone(), format!("#incentiveswift-{id}"))).collect::<HashMap<_, _>>();
    }
    // Stand-in open times; the live card gets them from CoreSwift.
    o.booking = Some(BookingView {
        url: "#calendar".into(),
        slots: ["Tue · 10:00 AM", "Tue · 2:30 PM", "Wed · 9:00 AM"].iter().map(|l| BookingSlot { label: l.to_string(), url: "#calendar".into() }).collect(),
    });
    let html = render::render_page(&c, &o);
    let theme = c.theme.unwrap_or(t.default_theme).tokens();
    let r = kinetic_cards::theme::resolve(&theme, c.brand_color.as_deref(), &c.colors);
    let resolved = json!({
        "page_top": r.page_top.hex(), "page_bottom": r.page_bottom.hex(), "surface": r.surface.hex(),
        "button": r.button.hex(), "button_text": r.button_text.hex(), "secondary": r.secondary.hex(),
        "secondary_text": r.secondary_text.hex(), "heading": r.heading.hex(), "text": r.text.hex(),
        "icon": c.colors.icon.clone().unwrap_or_else(|| r.text.hex()),
    });
    json!({
        "ok": true,
        "html": html,
        "entries": render::expand_order(&c, t).into_iter().map(|k| json!({ "label": render::entry_label(&c, &k), "edit": picker::to_pick(&c, &k), "key": k })).collect::<Vec<_>>(),
        "groups": picker::menu(&c, t),
        "warnings": ok.warnings,
        "section": section,
        "save_contact_possible": t.layout.has_save_contact(),
        "resolved": resolved,
        "theme": theme.id.as_str(),
        "content": c,
    })
}
