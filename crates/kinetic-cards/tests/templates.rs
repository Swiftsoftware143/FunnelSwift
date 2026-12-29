//! The promises of the locked layout, checked on every template and theme.

use kinetic_cards::catalog::{self, CardType, Layout};
use kinetic_cards::model::*;
use kinetic_cards::render::{self, Assets, LinkedCard, RenderOptions};
use kinetic_cards::theme::{accent_for, contrast, contrast_hex, depth, glow_pct, Rgb, ThemeId};
use kinetic_cards::validate::{self, CardSummary, Ctx};

/// The library as David's build bot listed it, Dec 29 2026. Every id must still exist.
const ORIGINAL_IDS: &[&str] = &[
    "biz_executive", "biz_creative", "biz_realestate", "biz_medical", "biz_startup", "biz_realestate_luxury",
    "biz_local_service", "biz_salon_clinic", "biz_saas_founder", "biz_freelancer", "biz_marketer_growth",
    "biz_photographer", "biz_micro_saas", "biz_vc_partner", "biz_angel_investor", "biz_investment_firm",
    "biz_gym_fitness", "biz_cleaning_residential", "biz_cleaning_commercial",
    "bio_creator", "bio_musician", "bio_coach", "bio_shop", "bio_author", "bio_podcaster",
    "page_saas", "page_event", "page_restaurant", "page_agency", "page_course", "page_agency_tech",
    "page_marketing_agency", "page_vc_firm", "funnel_lead_magnet", "funnel_webinar", "funnel_flash_sale",
    "funnel_waitlist", "funnel_survey", "hero_brand", "hero_app", "hero_community", "hero_portfolio",
    "hero_nonprofit", "realestate_showcase", "creator_hub", "ecom_boutique",
    "starter_biz_card", "starter_bio_link", "starter_mini_page", "starter_mini_funnel",
    "blank_biz_card", "blank_bio_link", "blank_mini_page", "blank_mini_funnel",
];

fn ctx() -> Ctx {
    // The check-in sample points at an RSVP card called sample_rsvp.
    let rsvp = CardSummary { id: "sample_rsvp".into(), slug: "sample-rsvp".into(), name: "RSVP".into(), links_to: vec![] };
    Ctx { own_cards: Some(vec![rsvp]), ..Ctx::default() }
}

#[test]
fn library_keeps_every_template_and_adds_six_after_the_main_types() {
    assert_eq!(ORIGINAL_IDS.len(), 54);
    for id in ORIGINAL_IDS {
        assert!(catalog::template(id).is_some(), "missing template {id}");
    }
    let count = |t| catalog::templates_of(t).count();
    assert_eq!(count(CardType::BusinessCard), 19);
    assert_eq!(count(CardType::BioLink), 6);
    assert_eq!(count(CardType::MicroPage), 21);
    assert_eq!(count(CardType::Starter), 4);
    assert_eq!(count(CardType::BlankCanvas), 4);
    assert_eq!(count(CardType::Events), 2);
    assert_eq!(count(CardType::FormsBooking), 2);
    assert_eq!(count(CardType::OffersReviews), 2);
    for id in ["rsvp_event", "event_checkin", "pitch_submission", "book_call", "offer_claim", "review_request"] {
        let t = catalog::template(id).unwrap();
        assert_eq!(t.layout, Layout::FormPage, "{id}");
        assert!(!t.card_type.is_main(), "{id} sits in a new category");
    }
    assert_eq!(catalog::templates().len(), 60);
    // David's rule: the main types come first, the new categories after them.
    let order: Vec<_> = catalog::library().into_iter().map(|(t, _)| t).collect();
    assert_eq!(&order[..5], &[CardType::BusinessCard, CardType::BioLink, CardType::MicroPage, CardType::Starter, CardType::BlankCanvas]);
    assert!(order[5..].iter().all(|t| !t.is_main()));
    let first_new = catalog::templates().iter().position(|t| !t.card_type.is_main()).unwrap();
    assert!(catalog::templates()[first_new..].iter().all(|t| !t.card_type.is_main()), "catalog order too");
    assert_eq!(ThemeId::ALL.len(), 8);
}

#[test]
fn every_sample_passes_the_api_validator() {
    for t in catalog::templates() {
        let v = serde_json::to_value(&t.sample).unwrap();
        let r = validate::validate_json(&v, &ctx());
        assert!(r.is_ok(), "{} sample refused: {:?}", t.id, r.err());
    }
}

// --------------------------------------------------------------- a tiny tag walker

struct Tag {
    name: String,
    class: String,
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let i = tag.find(&key)? + key.len();
    let j = tag[i..].find('"')? + i;
    Some(tag[i..j].to_string())
}

/// Calls `f(tag, parent)` for every opening tag, with a correct parent stack.
fn walk(html: &str, mut f: impl FnMut(&Tag, Option<&Tag>, &str)) {
    const VOID: &[&str] = &["meta", "link", "img", "input", "br", "hr", "source", "path", "circle", "rect", "polyline", "line", "polygon"];
    let mut stack: Vec<Tag> = Vec::new();
    let mut rest = html;
    // Skip <style> and <script> bodies.
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let raw = &rest[..=end];
        rest = &rest[end + 1..];
        if raw.starts_with("<!") {
            continue;
        }
        if let Some(name) = raw.strip_prefix("</") {
            let name = name.trim_end_matches('>').trim().to_ascii_lowercase();
            while let Some(t) = stack.pop() {
                if t.name == name {
                    break;
                }
            }
            continue;
        }
        let name: String = raw[1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let tag = Tag { name: name.clone(), class: attr(raw, "class").unwrap_or_default() };
        f(&tag, stack.last(), raw);
        if name == "style" || name == "script" {
            let close = format!("</{name}>");
            if let Some(k) = rest.find(&close) {
                rest = &rest[k + close.len()..];
            }
            continue;
        }
        if !VOID.contains(&name.as_str()) && !raw.ends_with("/>") {
            stack.push(tag);
        }
    }
}

fn opts() -> RenderOptions {
    RenderOptions {
        assets: Assets::Linked { css_url: "/k/_kc/kinetic.css".into(), js_url: "/k/_kc/kinetic.js".into() },
        privacy_url: Some("/privacy".into()),
        terms_url: Some("/terms".into()),
        ..RenderOptions::default()
    }
}

#[test]
fn every_template_renders_in_every_theme_with_locked_buttons() {
    for t in catalog::templates() {
        for theme in ThemeId::ALL {
            let mut c = t.sample.clone();
            c.theme = Some(theme);
            let html = render::render_page(&c, &opts());
            assert!(html.contains("<main class=\"kc-page\">"), "{} {theme:?}", t.id);
            assert!(!html.contains(" style=\""), "{}: inline style attribute", t.id);
            assert!(html.contains(&format!("data-kc-theme=\"{}\"", theme.as_str())));
            let mut buttons = 0;
            let mut primaries = 0;
            walk(&html, |tag, parent, raw| {
                if tag.class.split(' ').any(|c| c == "kc-btn") {
                    buttons += 1;
                    if tag.class.contains("kc-btn--primary") && parent.map(|p| p.class == "kc-actions").unwrap_or(false) {
                        primaries += 1;
                    }
                    let p = parent.expect("button without a parent");
                    assert!(
                        ["kc-actions", "kc-save", "kc-form-fields"].contains(&p.class.as_str()),
                        "{}: button {raw} sits in `{}`, which isn't a full-width button container",
                        t.id,
                        p.class
                    );
                }
                assert!(!raw.contains("javascript:"), "{}: javascript link", t.id);
            });
            assert!(primaries <= 1, "{}: more than one main button", t.id);
            if t.layout == Layout::BusinessCard {
                assert!(html.contains("Save contact"), "{}: business cards keep Save contact", t.id);
            } else {
                assert!(!html.contains("Save contact"), "{}", t.id);
            }
            assert!(buttons <= 5, "{}: {buttons} buttons", t.id);
            // Header always first, footer always last.
            let head = html.find("<header class=\"kc-head\">").unwrap();
            let foot = html.find("<footer class=\"kc-foot\">").unwrap();
            assert!(head < foot);
            if let Some(a) = html.find("<div class=\"kc-actions\">") {
                assert!(a > head && a < foot);
            }
        }
    }
}

fn css_rules(css: &str) -> Vec<(String, String)> {
    // Flatten @media blocks; good enough for a lint.
    let mut out = Vec::new();
    let cleaned: String = {
        let mut s = String::new();
        let mut rest = css;
        while let Some(i) = rest.find("/*") {
            s.push_str(&rest[..i]);
            let j = rest[i..].find("*/").map(|j| i + j + 2).unwrap_or(rest.len());
            rest = &rest[j..];
        }
        s.push_str(rest);
        s
    };
    let mut sel = String::new();
    let mut depth = 0;
    let mut body = String::new();
    for ch in cleaned.chars() {
        match ch {
            '{' => {
                depth += 1;
                if sel.trim_start().starts_with('@') && depth == 1 {
                    sel.clear();
                    depth -= 1;
                    continue;
                }
                body.clear();
            }
            '}' => {
                if depth == 0 {
                    continue;
                }
                depth -= 1;
                out.push((sel.trim().to_string(), body.trim().to_string()));
                sel.clear();
                body.clear();
            }
            c if depth > 0 => body.push(c),
            c => sel.push(c),
        }
    }
    out
}

#[test]
fn stylesheet_sets_button_width_in_one_place_only() {
    let css = render::stylesheet();
    let rules = css_rules(&css);
    let mut base = 0;
    for (sel, body) in &rules {
        let decls: Vec<&str> = body.split(';').map(|d| d.trim()).filter(|d| !d.is_empty()).collect();
        let sizing = |d: &&str| {
            let p = d.split(':').next().unwrap_or("").trim();
            ["width", "max-width", "min-width", "flex-basis", "margin", "margin-left", "margin-right", "margin-inline", "padding-left", "padding-right"].contains(&p)
        };
        if sel.split(',').map(str::trim).any(|s| s == ".kc-btn") {
            base += 1;
            assert!(decls.iter().any(|d| d.replace(' ', "") == "width:100%"), "base .kc-btn must be full width");
            continue;
        }
        if sel.contains("kc-btn") {
            assert!(!decls.iter().any(sizing), "`{sel}` changes a button's size: {body}");
        }
        for container in [".kc-actions", ".kc-save", ".kc-form-fields"] {
            if sel.split(',').map(str::trim).any(|s| s == container) {
                assert!(!decls.iter().any(|d| d.starts_with("padding") || d.starts_with("margin")), "`{sel}` would make its buttons narrower");
            }
        }
    }
    assert_eq!(base, 1);
}

#[test]
fn every_theme_passes_contrast() {
    for id in ThemeId::ALL {
        let t = id.tokens();
        for (fg, bg, min, what) in [
            (t.text, t.bg_top, 4.5, "text on page top"),
            (t.text, t.bg_bottom, 4.5, "text on page"),
            (t.text, t.surface, 4.5, "text on rows"),
            (t.text, t.surface_2, 4.5, "icons on icon tiles"),
            (t.muted, t.surface, 4.5, "second line on rows"),
            (t.muted, t.bg_bottom, 4.5, "muted text on page"),
            (t.muted, t.bg_top, 4.5, "muted text on page top"),
            (t.accent_text, t.accent, 4.5, "button text"),
            (t.accent, t.bg_bottom, 3.0, "button against page"),
        ] {
            let r = contrast_hex(fg, bg);
            assert!(r >= min, "{}: {what} is {r:.2}:1, needs {min}:1", id.as_str());
        }
    }
}

#[test]
fn brand_colours_are_fixed_up_to_pass_on_every_theme() {
    let brands = ["#1a7f99", "#c1121f", "#5b5ff0", "#ffff00", "#777777", "#000000", "#ffffff", "#ff69b4", "#00ff00", "#2b2b2b", "#e0e0e0", "#123456"];
    for id in ThemeId::ALL {
        let t = id.tokens();
        for b in brands {
            let a = accent_for(&t, Some(b));
            let on = contrast_hex(&a.text, &a.fill);
            let vs = contrast_hex(&a.fill, t.bg_bottom);
            assert!(on >= 4.5, "{} + {b}: button text {on:.2}", id.as_str());
            assert!(vs >= 3.0, "{} + {b}: button vs page {vs:.2}", id.as_str());
        }
    }
}

#[test]
fn consent_line_is_a_two_column_row() {
    let t = catalog::template("biz_local_service").unwrap();
    let html = render::render_page(&t.sample, &opts());
    let i = html.find("<label class=\"kc-consent\"><input type=\"checkbox\"").expect("consent row");
    let tail = &html[i..i + 400];
    assert!(tail.contains("</span></label>"), "checkbox, then the text in one span");
    let css = render::stylesheet();
    assert!(css.contains(".kc-consent { display: grid; grid-template-columns: 22px minmax(0, 1fr);"));
}

#[test]
fn no_empty_top_when_there_is_no_cover() {
    let mut c = catalog::template("biz_photographer").unwrap().sample.clone();
    c.header.cover_url = None;
    let html = render::render_page(&c, &opts());
    assert!(!html.contains("kc-cover"));
    assert!(html.contains("class=\"kc-avatar\""), "photo moves up when there's no cover");
}

#[test]
fn vcard_has_no_address_and_ics_is_utc() {
    let t = catalog::template("biz_executive").unwrap();
    let ok = validate::validate(t.sample.clone(), &ctx()).unwrap();
    let v = kinetic_cards::vcard::vcard(&ok.content, Some("https://funnelswift.net/k/jordan"));
    assert!(v.contains("FN:Jordan Ellis\r\n"));
    assert!(v.contains("TEL;TYPE=CELL,VOICE:+14075550142\r\n"));
    assert!(!v.contains("ADR"));
    let r = catalog::template("rsvp_event").unwrap();
    let ics = kinetic_cards::ics::ics(&r.sample, "card_1", None, 0).unwrap();
    assert!(ics.contains("DTSTART:20270312T233000Z\r\n"), "{ics}");
    assert!(ics.contains("DTEND:20270313T020000Z\r\n"));
    assert!(ics.contains("LOCATION:The Hangar\\, Orlando"));
}

// --------------------------------------------------------------- the API gate

fn base(template: &str) -> serde_json::Value {
    serde_json::json!({ "template": template, "header": { "name": "David J Giraudy" } })
}

#[test]
fn layout_and_style_keys_are_refused_with_their_path() {
    let mut v = base("biz_executive");
    v["header"]["style"] = "margin-top:300px".into();
    v["links"] = serde_json::json!([{ "title": "Site", "url": "zaarhub.com", "width": "60%" }]);
    v["layout"] = "two-column".into();
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    let paths: Vec<_> = errs.iter().map(|e| (e.path.as_str(), e.code)).collect();
    assert!(paths.contains(&("header.style", "layout_locked")), "{paths:?}");
    assert!(paths.contains(&("links[0].width", "layout_locked")));
    assert!(paths.contains(&("layout", "layout_locked")));
    let mut v = base("biz_executive");
    v["header"]["shadow_glow"] = true.into();
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    assert_eq!(errs[0].code, "invalid", "unknown fields are refused too: {errs:?}");
}

#[test]
fn todays_zaarhub_card_problems_are_caught() {
    // Two "Get A Call Back" buttons, emoji in labels, the all-caps text box, a street address.
    let v = serde_json::json!({
        "template": "biz_executive",
        "header": { "name": "David J Giraudy", "title": "Account Manager/Founder", "org": "ZaarHub",
                    "about": "Let's get your business in front of your city." },
        "primary": { "label": "Get A Call Back", "kind": "form" },
        "contacts": [ { "kind": "call", "value": "4075836225" }, { "kind": "text", "value": "+1 (407) 583-6225" },
                      { "kind": "email", "value": "Support@ZaarHub.com" }, { "kind": "website", "value": "zaarhub.com" } ],
        "links": [ { "title": "📒 Business Directory", "url": "zaarhub.com/directory" },
                   { "title": "Get a call back", "url": "zaarhub.com/callback" } ]
    });
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "duplicate_action" && e.path == "links[1]"), "{errs:?}");

    let mut ok = v.clone();
    ok["links"].as_array_mut().unwrap().pop();
    let checked = validate::validate_json(&ok, &ctx()).unwrap();
    let c = &checked.content;
    assert_eq!(c.contacts[0].value, "+14075836225");
    assert_eq!(c.contacts[1].value, "+14075836225");
    assert_eq!(c.contacts[2].value, "support@zaarhub.com");
    assert_eq!(c.contacts[3].value, "https://zaarhub.com");
    assert_eq!(c.links[0].title, "Business Directory");
    assert!(c.form.is_some(), "a form button gets a form");
    assert!(checked.warnings.iter().any(|w| w.code == "icon_removed"));

    let mut addr = ok.clone();
    addr["header"]["about"] = "Visit us at 123 Main St, Orlando".into();
    let errs = validate::validate_json(&addr, &ctx()).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "street_address"));

    let mut caps = ok.clone();
    caps["primary"]["label"] = "LEAVE YOUR NUMBER, I'LL CALL YOU BACK".into();
    let checked = validate::validate_json(&caps, &ctx()).unwrap();
    assert_eq!(checked.content.primary.unwrap().label, "Leave your number, I'll call you back");
}

#[test]
fn bad_links_and_blocks_are_refused_and_blocks_take_template_order() {
    let mut v = base("biz_realestate");
    v["links"] = serde_json::json!([{ "title": "Click", "url": "javascript:alert(1)" }]);
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "bad_url"));

    let mut v = base("biz_realestate");
    v["blocks"] = serde_json::json!([{ "type": "pricing", "items": [{ "name": "A", "price": "$1" }] }]);
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    assert_eq!(errs[0].code, "block_not_in_template");

    let mut v = base("biz_realestate");
    v["blocks"] = serde_json::json!([
        { "type": "gallery", "items": [{ "url": "https://example.com/a.jpg", "alt": "Kitchen" }] },
        { "type": "stats", "items": [{ "value": "120+", "label": "Homes sold" }] }
    ]);
    let c = validate::validate_json(&v, &ctx()).unwrap().content;
    assert_eq!(c.blocks[0].kind(), BlockKind::Stats, "stats come before gallery on this template");
}

#[test]
fn premium_themes_follow_the_plan() {
    let mut v = base("biz_executive");
    v["theme"] = "gold_premium".into();
    let free = Ctx { premium_themes: false, ..ctx() };
    assert_eq!(validate::validate_json(&v, &free).unwrap_err()[0].code, "premium_theme");
    assert!(validate::validate_json(&v, &ctx()).is_ok());
    v["theme"] = "rose".into();
    assert!(validate::validate_json(&v, &free).is_ok());
}

// --------------------------------------------------------------- RSVP, pitch, card links

fn account() -> Vec<CardSummary> {
    vec![
        CardSummary { id: "c_bio".into(), slug: "links".into(), name: "Bio link".into(), links_to: vec!["c_rsvp".into()] },
        CardSummary { id: "c_rsvp".into(), slug: "spring-mixer".into(), name: "RSVP".into(), links_to: vec!["c_thanks".into()] },
        CardSummary { id: "c_thanks".into(), slug: "thanks".into(), name: "Thank you".into(), links_to: vec![] },
        CardSummary { id: "c_pitch".into(), slug: "pitch".into(), name: "Pitch".into(), links_to: vec![] },
    ]
}

#[test]
fn buttons_can_open_cards_from_the_same_account_only() {
    let ctx = Ctx { own_cards: Some(account()), this_card_id: Some("c_card".into()), ..Ctx::default() };
    let mut v = base("biz_executive");
    v["primary"] = serde_json::json!({ "label": "RSVP to the mixer", "kind": "card", "value": "spring-mixer" });
    v["links"] = serde_json::json!([{ "title": "Pitch at Pitch Night", "card": "c_pitch", "open": "page" }]);
    let c = validate::validate_json(&v, &ctx).unwrap().content;
    let p = c.primary.as_ref().unwrap();
    assert_eq!(p.value.as_deref(), Some("c_rsvp"), "slug stored as the card id");
    assert_eq!(p.open, Some(OpenMode::Popup), "pop-up by default");
    assert_eq!(validate::card_refs(&c), vec!["c_pitch".to_string(), "c_rsvp".to_string()]);

    // Someone else's card.
    let mut v2 = base("biz_executive");
    v2["primary"] = serde_json::json!({ "label": "Open", "kind": "card", "value": "c_other_account" });
    assert_eq!(validate::validate_json(&v2, &ctx).unwrap_err()[0].code, "unknown_card");

    // Rendering: pop-up button keeps a real link for no-JS, and the shared sheet is there.
    let mut o = opts();
    o.cards.insert("c_rsvp".into(), LinkedCard { url: "/k/spring-mixer".into(), embed_url: "/k/spring-mixer?embed=1".into() });
    o.cards.insert("c_pitch".into(), LinkedCard { url: "/k/pitch".into(), embed_url: "/k/pitch?embed=1".into() });
    let html = render::render_page(&c, &o);
    assert!(html.contains("<a class=\"kc-btn kc-btn--primary\" href=\"/k/spring-mixer\" data-kc-card=\"/k/spring-mixer?embed=1\" data-kc-tap=\"buttons.primary\">"));
    assert!(html.contains("id=\"kc-card-sheet\""));
    assert!(html.contains("href=\"/k/pitch\"><span class=\"kc-ico\">"), "page mode is a plain link");

    // A card that isn't resolved (deleted, other account) isn't shown at all.
    let mut o2 = opts();
    o2.cards.clear();
    let html = render::render_page(&c, &o2);
    assert!(!html.contains("RSVP to the mixer"));
}

#[test]
fn card_links_refuse_self_and_loops() {
    // Saving the thank-you card with a button back to the bio link: bio -> rsvp -> thanks -> bio.
    let ctx = Ctx { own_cards: Some(account()), this_card_id: Some("c_thanks".into()), ..Ctx::default() };
    let mut v = base("biz_executive");
    v["primary"] = serde_json::json!({ "label": "Back to links", "kind": "card", "value": "c_bio" });
    let errs = validate::validate_json(&v, &ctx).unwrap_err();
    assert_eq!(errs[0].code, "card_loop", "{errs:?}");
    v["primary"]["value"] = "c_thanks".into();
    assert_eq!(validate::validate_json(&v, &ctx).unwrap_err()[0].code, "card_loop");
    // Without the account list, card links can't be checked, so they're refused.
    let none = Ctx::default();
    v["primary"]["value"] = "c_pitch".into();
    assert_eq!(validate::validate_json(&v, &none).unwrap_err()[0].code, "card_links_unavailable");
}

#[test]
fn rsvp_card_has_event_calendar_guest_count_and_thank_you() {
    let t = catalog::template("rsvp_event").unwrap();
    assert_eq!(t.layout, Layout::FormPage);
    let ctx = Ctx { own_cards: Some(account()), this_card_id: Some("c_rsvp".into()), ..Ctx::default() };
    let mut c = t.sample.clone();
    c.form.as_mut().unwrap().thank_you = Some("thanks".into());
    let ok = validate::validate(c, &ctx).unwrap().content;
    assert_eq!(ok.form.as_ref().unwrap().thank_you.as_deref(), Some("c_thanks"));
    let mut o = opts();
    o.ics_url = "/k/spring-mixer/event.ics".into();
    o.cards.insert("c_thanks".into(), LinkedCard { url: "/k/thanks".into(), embed_url: "/k/thanks?embed=1".into() });
    let html = render::render_page(&ok, &o);
    assert!(html.contains("Fri, Mar 12, 2027"), "date in the event's own time");
    assert!(html.contains("6:30 PM to 9:00 PM Eastern"));
    assert!(html.contains("href=\"/k/spring-mixer/event.ics\" download data-kc-tap=\"buttons.0\"><span>Add to calendar</span>"));
    assert!(html.contains("<select name=\"guests\" required>"));
    assert!(html.contains("<option value=\"4\">4</option>") && !html.contains("value=\"5\""));
    assert!(html.contains("data-kc-next=\"/k/thanks\""));
    assert!(html.contains("<section class=\"kc-sec kc-form-inline\" id=\"kc-form\">"));

    // Add to calendar needs the event block.
    let mut v = base("biz_executive");
    v["secondary"] = serde_json::json!([{ "label": "Add to calendar", "kind": "calendar" }]);
    v["primary"] = serde_json::json!({ "label": "Book", "kind": "book", "value": "example.com/book" });
    assert_eq!(validate::validate_json(&v, &ctx).unwrap_err()[0].code, "needs_event");
}

#[test]
fn pitch_card_asks_the_right_questions_and_works_as_a_popup() {
    let t = catalog::template("pitch_submission").unwrap();
    let mut o = opts();
    o.embed = true;
    let html = render::render_page(&t.sample, &o);
    for needle in ["name=\"company\"", "<span>What are you pitching?</span><input name=\"topic\" required", "<span>Deck or website</span><input name=\"link\" type=\"url\"", "name=\"message\""] {
        assert!(html.contains(needle), "missing {needle}");
    }
    assert!(html.contains("<html data-kc-embed"));
    assert!(!html.contains("Claim your own"), "no badge inside a pop-up");
}

#[test]
fn old_cards_convert_and_keep_their_template() {
    let old = serde_json::json!({
        "name": "David J Giraudy", "job_title": "Account Manager/Founder", "company": "ZaarHub",
        "bio": "Let's get your business in front of your city.",
        "phone": "+14075836225", "email": "support@zaarhub.com", "website": "zaarhub.com",
        "address": "123 Main St, Orlando",
        "buttons": [ { "label": "Get A Call Back" }, { "label": "Get A Call Back" } ],
        "links": [ { "title": "🏙️ Business Directory", "url": "https://zaarhub.com/directory" },
                   { "title": "City Newsletters", "url": "https://zaarhub.com/newsletters" },
                   { "title": "LEAVE YOUR NUMBER, I'LL CALL YOU BACK" } ]
    });
    let out = kinetic_cards::legacy::convert(&old, "biz_executive", Some("ocean"), &Default::default(), &ctx()).unwrap();
    let c = &out.content;
    assert_eq!(c.template, "biz_executive");
    assert_eq!(c.theme, Some(ThemeId::Ocean));
    assert_eq!(c.primary.as_ref().unwrap().label, "Get A Call Back");
    assert_eq!(c.links.len(), 2);
    assert_eq!(c.links[0].title, "Business Directory");
    assert_eq!(c.form.as_ref().unwrap().intro.as_deref(), Some("Leave your number, I'll call you back"));
    assert!(c.contacts.iter().any(|x| x.kind == ContactKind::Text));
    assert!(out.notes.iter().any(|n| n.contains("twice")));
    assert!(out.notes.iter().any(|n| n.contains("street address")));
    let html = render::render_page(c, &opts());
    assert_eq!(html.matches("Get A Call Back").count(), 2, "button + sheet title, nothing else");
    assert!(!html.contains("123 Main"));
}

// --------------------------------------------------------------- offer, review, check-in, booking

#[test]
fn review_request_never_hides_the_google_link() {
    let t = catalog::template("review_request").unwrap();
    for rating in [None, Some(2), Some(5)] {
        let mut o = opts();
        o.review_rating = rating;
        let html = render::render_page(&t.sample, &o);
        // Both paths carry the Google link: happy first, unhappy as "or leave a public review".
        assert_eq!(html.matches("href=\"https://g.page/r/sample/review\"").count(), 2, "{rating:?}");
        let form_hidden = html.contains("data-kc-review-form hidden");
        assert_eq!(form_hidden, rating != Some(2), "private note only after a low rating ({rating:?})");
    }
    let mut v = base("review_request");
    v["blocks"] = serde_json::json!([{ "type": "review", "question": "How did we do?", "review_url": "https://example.com/reviews" }, { "type": "form" }]);
    v["form"] = serde_json::json!({ "title": "Tell us", "fields": { "message": true } });
    let errs = validate::validate_json(&v, &ctx()).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "bad_review_link"), "{errs:?}");
}

#[test]
fn offer_claim_links_out_and_needs_incentiveswift() {
    let t = catalog::template("offer_claim").unwrap();
    assert!(t.sample.form.is_none() && !t.blocks.contains(&BlockKind::Form), "the visitor fills in one form, on IncentiveSwift");
    let mut o = opts();
    let html = render::render_page(&t.sample, &o);
    assert!(html.contains("This offer isn't available right now."), "no campaign link yet");
    o.rewards.insert("sample_campaign".into(), "https://incentiveswift.com/c/new20".into());
    let html = render::render_page(&t.sample, &o);
    assert!(html.contains("<a class=\"kc-btn kc-btn--primary kc-reward-go\" data-kc-tap=\"claim\" href=\"https://incentiveswift.com/c/new20\" target=\"_blank\" rel=\"noopener\">"));
    assert!(html.contains("Claim my reward") && html.contains("20% off your first visit"));
    let not_connected = Ctx { incentive: Some(validate::Incentive::NotConnected), ..ctx() };
    let errs = validate::validate(t.sample.clone(), &not_connected).unwrap_err();
    assert!(errs.iter().any(|e| e.code == "connect_incentiveswift" && e.message.starts_with("Connect IncentiveSwift first")), "{errs:?}");
    let connected = Ctx { incentive: Some(validate::Incentive::Campaigns(vec!["sample_campaign".into()])), ..ctx() };
    assert!(validate::validate(t.sample.clone(), &connected).is_ok());
    let other = Ctx { incentive: Some(validate::Incentive::Campaigns(vec!["x".into()])), ..ctx() };
    assert!(validate::validate(t.sample.clone(), &other).unwrap_err().iter().any(|e| e.code == "unknown_campaign"));
}

#[test]
fn check_in_points_at_an_rsvp_card_in_the_same_account() {
    let t = catalog::template("event_checkin").unwrap();
    let mut c = t.sample.clone();
    for b in c.blocks.iter_mut() {
        if let Block::CheckIn(x) = b {
            x.rsvp_card = "sample-rsvp".into();
        }
    }
    let ok = validate::validate(c.clone(), &ctx()).unwrap().content;
    let id = ok.blocks.iter().find_map(|b| if let Block::CheckIn(x) = b { Some(x.rsvp_card.clone()) } else { None }).unwrap();
    assert_eq!(id, "sample_rsvp", "slug stored as id");
    assert!(validate::card_refs(&ok).is_empty(), "a data link isn't a button, so it's not in the loop graph");
    for b in c.blocks.iter_mut() {
        if let Block::CheckIn(x) = b {
            x.rsvp_card = "someone_elses_card".into();
        }
    }
    assert_eq!(validate::validate(c, &ctx()).unwrap_err()[0].code, "unknown_card");
}

#[test]
fn book_a_call_opens_the_coreswift_calendar() {
    let t = catalog::template("book_call").unwrap();
    // Without CoreSwift answering, no dead button and no empty block.
    let html = render::render_page(&t.sample, &opts());
    assert!(!html.contains("Book a call</span>"));
    assert!(!html.contains("kc-booking"));
    let mut o = opts();
    o.booking = Some(render::BookingView {
        url: "https://coreswiftcrm.com/book/dana".into(),
        slots: vec![render::BookingSlot { label: "Tue, Jan 5 · 10:00 AM".into(), url: "https://coreswiftcrm.com/book/dana?t=1".into() }],
    });
    let html = render::render_page(&t.sample, &o);
    assert!(html.contains("<a class=\"kc-btn kc-btn--primary\" href=\"https://coreswiftcrm.com/book/dana\""));
    assert!(html.contains("Tue, Jan 5 · 10:00 AM") && html.contains("See all times"));
    // A Book button with no link needs the booking block.
    let mut v = base("biz_executive");
    v["primary"] = serde_json::json!({ "label": "Book a call", "kind": "book" });
    assert_eq!(validate::validate_json(&v, &ctx()).unwrap_err()[0].code, "required");
}

/// The depth layer: see-through panels over glowing backgrounds. Text has to pass on every
/// colour it can actually land on, not just the flat tokens.
#[test]
fn depth_layer_keeps_text_readable_on_every_theme() {
    let rgb = |h: &str| Rgb::parse(h).unwrap();
    let brands = [None, Some("#1a7f99"), Some("#c1121f"), Some("#5b5ff0"), Some("#ffff00"), Some("#2563eb")];
    for id in ThemeId::ALL {
        let t = id.tokens();
        for b in brands {
            let a = accent_for(&t, b);
            let d = depth(&t, &a);
            let g = glow_pct(&t, &a) as f64 / 100.0;
            // Page colours under the text: plain, and at the strongest glow (accent and its neighbour).
            let pages = [
                rgb(t.bg_top),
                rgb(t.bg_bottom),
                rgb(t.bg_top).mix(rgb(&a.fill), g),
                rgb(t.bg_top).mix(rgb(&a.alt), g * 0.8),
            ];
            for page in pages {
                for (fg, what) in [(t.text, "text"), (t.muted, "muted")] {
                    let r = contrast(rgb(fg), page);
                    assert!(r >= 4.5, "{} {b:?}: {what} on glowing page {r:.2}", id.as_str());
                }
                // Panels: 84 to 88% opaque, top-lit, three tints, over that page.
                for (panel, alpha) in [(&d.surface_hi, 0.88), (&t.surface.to_string(), 0.84), (&d.tint_a, 0.84), (&d.tint_b, 0.84)] {
                    let seen = rgb(panel).mix(page, 1.0 - alpha);
                    for (fg, what) in [(t.text, "text"), (t.muted, "muted")] {
                        let r = contrast(rgb(fg), seen);
                        assert!(r >= 4.5, "{} {b:?}: {what} on panel {panel} {r:.2}", id.as_str());
                    }
                }
            }
            // Both ends of the main button gradient.
            for stop in [&a.fill, &a.hi] {
                let r = contrast_hex(&a.text, stop);
                assert!(r >= 4.5, "{} {b:?}: button text on {stop} {r:.2}", id.as_str());
            }
        }
    }
}

#[test]
fn socials_show_as_icons_or_rows_and_skip_empty_ones() {
    let mut v = base("bio_creator");
    v["socials"] = serde_json::json!([
        { "network": "instagram", "url": "instagram.com/julesmartin" },
        { "network": "tiktok", "url": "" },
        { "network": "youtube", "url": "https://youtube.com/@julesmartin" }
    ]);
    let c = validate::validate_json(&v, &ctx()).unwrap().content;
    assert_eq!(c.socials.len(), 2, "the network with no link is left out");
    let html = render::render_page(&c, &opts());
    assert!(html.contains("<ul class=\"kc-social-icons\""));
    assert!(html.contains("aria-label=\"Instagram\""));
    assert!(!html.contains("TikTok"));
    let mut rows = c.clone();
    rows.socials_as = Some(SocialStyle::Rows);
    let html = render::render_page(&rows, &opts());
    assert!(html.contains("kc-social-rows") && html.contains("@julesmartin"));
    let mut none = c;
    none.socials.clear();
    let html = render::render_page(&none, &opts());
    assert!(!html.contains("kc-social"), "no socials, no section");
}

#[test]
fn owners_can_reorder_the_middle_but_not_the_ends() {
    let t = catalog::template("biz_realestate").unwrap();
    let mut v = serde_json::to_value(&t.sample).unwrap();
    v["section_order"] = serde_json::json!(["socials", "gallery", "buttons"]);
    let c = validate::validate_json(&v, &ctx()).unwrap().content;
    // Listed ones first, the rest at the bottom in template order.
    assert_eq!(render::section_sequence(&c, t), ["socials", "gallery", "buttons", "contacts", "stats"]);
    let html = render::render_page(&c, &opts());
    let pos = |k: &str| html.find(&format!("data-kc-section=\"{k}\"")).unwrap();
    assert!(pos("socials") < pos("gallery") && pos("gallery") < pos("buttons") && pos("buttons") < pos("stats"));
    let head = html.find("<header class=\"kc-head\">").unwrap();
    let save = html.find("Save contact").unwrap();
    assert!(head < pos("socials") && pos("stats") < save, "header first, Save contact last, whatever the order");
    // Same button rules in any order.
    assert!(html.contains("<div class=\"kc-actions\">"));

    for (bad, code) in [(serde_json::json!(["header"]), "pinned"), (serde_json::json!(["pricing"]), "unknown_section"), (serde_json::json!(["links", "links"]), "duplicate_section")] {
        let mut v2 = v.clone();
        v2["section_order"] = bad;
        assert_eq!(validate::validate_json(&v2, &ctx()).unwrap_err()[0].code, code);
    }

    // "+ Add": a new block that isn't in the list yet shows at the bottom.
    let mut c2 = c.clone();
    c2.blocks.push(Block::Testimonials(Testimonials { title: None, items: vec![Quote { quote: "Great".into(), name: "Ana".into(), role: None }] }));
    assert_eq!(render::section_sequence(&c2, t).last().map(String::as_str), Some("testimonials"));
}

#[test]
fn claim_reward_can_go_on_any_card_and_lands_at_the_bottom() {
    let connected = Ctx { incentive: Some(validate::Incentive::Campaigns(vec!["c1".into()])), ..ctx() };
    for t in catalog::templates() {
        assert!(t.sections().contains(&"claim".to_string()), "{} lists Claim reward in the editor", t.id);
        if t.form != catalog::FormPlacement::Inline {
            assert!(!t.sections().contains(&"form".to_string()), "{}: a pop-up form isn't a movable section", t.id);
        }
    }
    let t = catalog::template("biz_executive").unwrap();
    let mut c = t.sample.clone();
    c.blocks.push(Block::Claim(Claim { title: None, reward: "Free consult".into(), details: None, expires: None, campaign_id: "c1".into(), button: None }));
    let ok = validate::validate(c, &connected).unwrap().content;
    let seq = render::section_sequence(&ok, t);
    let claim_at = seq.iter().position(|k| k == "claim").unwrap();
    let blocks_at: Vec<_> = seq.iter().enumerate().filter(|(_, k)| t.blocks.iter().any(|b| b.as_str() == k.as_str())).map(|(i, _)| i).collect();
    assert!(blocks_at.iter().all(|i| *i < claim_at), "claim sits after the template's own blocks: {seq:?}");
}

#[test]
fn owners_can_set_every_colour_and_get_a_gentle_contrast_warning() {
    let t = catalog::template("biz_executive").unwrap();
    let mut c = t.sample.clone();
    c.colors = Colors {
        page_top: Some("#0F3D2E".into()),
        page_bottom: Some("#08261c".into()),
        surface: Some("#123f31".into()),
        button: Some("#f5c518".into()),
        secondary: Some("#1b5240".into()),
        heading: Some("#ffffff".into()),
        text: Some("#e8f3ee".into()),
        icon: Some("#f5c518".into()),
        ..Default::default()
    };
    let ok = validate::validate(c.clone(), &ctx()).unwrap();
    assert!(ok.warnings.iter().all(|w| w.code != "low_contrast"), "{:?}", ok.warnings);
    assert_eq!(ok.content.colors.page_top.as_deref(), Some("#0f3d2e"), "hex normalised");
    let html = render::render_page(&ok.content, &opts());
    assert!(html.contains("--kc-bg-top:#0f3d2e;--kc-bg-bottom:#08261c;"));
    assert!(html.contains("--kc-accent:#f5c518;"));
    assert!(html.contains("--kc-accent-text:#0a0c14;"), "dark text picked for a yellow button");
    assert!(html.contains(".kc-ico{color:#f5c518}"));
    assert!(!html.contains("style=\""), "still no inline styles");
    // Hard to read: saved, with a warning that suggests a fix.
    c.colors.text = Some("#1a4a3a".into());
    let ok = validate::validate(c.clone(), &ctx()).unwrap();
    let w = ok.warnings.iter().find(|w| w.code == "low_contrast").expect("warned");
    assert!(w.path == "colors.text" && w.message.contains("Try #"), "{w:?}");
    // Not a colour: refused.
    c.colors.button = Some("gold".into());
    assert!(validate::validate(c.clone(), &ctx()).unwrap_err().iter().any(|e| e.path == "colors.button" && e.code == "bad_color"));
    // A style key is still refused: colours only.
    let mut v = serde_json::to_value(&t.sample).unwrap();
    v["colors"] = serde_json::json!({ "button": "#ff0000", "padding": "4px" });
    assert!(validate::validate_json(&v, &ctx()).is_err());
}
