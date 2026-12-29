//! UTM tags, scheduled buttons, tap keys, fonts and button shape, link preview, age gate,
//! editing in place, and preview pictures.

use kinetic_cards::catalog;
use kinetic_cards::model::*;
use kinetic_cards::picker::{self, Pick};
use kinetic_cards::render::{self, LinkedCard, RenderOptions};
use kinetic_cards::validate::{self, CardSummary, Ctx};

fn ctx() -> Ctx {
    Ctx { own_cards: Some(vec![CardSummary { id: "c_rsvp".into(), slug: "mixer".into(), name: "RSVP".into(), links_to: vec![] }]), ..Ctx::default() }
}

fn card() -> CardContent {
    let t = catalog::template("blank_biz_card").unwrap();
    let mut c = t.sample.clone();
    c.primary = Some(Action { label: "Visit the shop".into(), kind: ActionKind::Link, value: Some("https://shop.example.com/?ref=card".into()), open: None, schedule: None, utm: None });
    c.secondary = vec![Action { label: "Call me".into(), kind: ActionKind::Call, value: Some("4075550134".into()), open: None, schedule: None, utm: None }];
    c.links = vec![
        LinkRow { title: "Spring sale".into(), url: "https://shop.example.com/sale?utm_source=already".into(), card: None, open: None, description: None, icon: None, featured: false, schedule: None, utm: None },
        LinkRow { title: "RSVP".into(), url: String::new(), card: Some("c_rsvp".into()), open: None, description: None, icon: None, featured: false, schedule: None, utm: None },
        LinkRow { title: "Map".into(), url: "https://maps.app.goo.gl/abc".into(), card: None, open: None, description: None, icon: None, featured: false, schedule: None, utm: None },
    ];
    c.utm = Utm { source: Some("kinetic card".into()), medium: Some("card".into()), campaign: Some("spring".into()), ..Default::default() };
    c
}

fn opts() -> RenderOptions {
    let mut o = RenderOptions::default();
    o.cards.insert("c_rsvp".into(), LinkedCard { url: "/k/mixer".into(), embed_url: "/k/mixer?embed=1".into() });
    o
}

#[test]
fn utm_tags_go_on_web_links_only_and_never_twice() {
    let mut c = card();
    c.links[0].utm = Some(Utm { campaign: Some("sale".into()), ..Default::default() });
    let ok = validate::validate(c, &ctx()).unwrap().content;
    assert_eq!(ok.utm.source.as_deref(), Some("kinetic_card"), "spaces become underscores");
    let html = render::render_page(&ok, &opts());
    assert!(html.contains("https://shop.example.com/?ref=card&amp;utm_source=kinetic_card&amp;utm_medium=card&amp;utm_campaign=spring"), "card default on the main button");
    assert!(html.contains("sale?utm_source=already&amp;utm_medium=card&amp;utm_campaign=sale"), "own campaign wins, and the tag already there isn't added again");
    assert!(html.contains("tel:+14075550134\""), "phone links untouched");
    assert!(html.contains("https://maps.app.goo.gl/abc\""), "map links untouched");
    assert_eq!(ok.links[0].url, "https://shop.example.com/sale?utm_source=already", "stored links stay clean");
    // A visitor's own tags pass on to cards this one opens, and into the form.
    let mut o = opts();
    o.incoming_utm = vec![("utm_source".into(), "flyer".into())];
    let mut c2 = ok.clone();
    c2.form = Some(LeadForm { title: "Get a call back".into(), intro: None, button: None, fields: FormFields { name: true, phone: true, ..Default::default() }, consent: Some("ok".into()), success: None, thank_you: None });
    c2.secondary.push(Action { label: "Get a call back".into(), kind: ActionKind::Form, value: None, open: None, schedule: None, utm: None });
    let html = render::render_page(&c2, &o);
    assert!(html.contains("href=\"/k/mixer?utm_source=flyer\""));
    assert!(html.contains("<input type=\"hidden\" name=\"utm_source\" value=\"flyer\">"));
    let mut bad = card();
    bad.utm.source = Some("<script>".into());
    assert!(validate::validate(bad, &ctx()).unwrap_err().iter().any(|e| e.code == "bad_utm"));
}

#[test]
fn scheduled_buttons_only_show_between_their_dates() {
    let mut c = card();
    c.links[0].schedule = Some(ShowWindow { from: Some("2027-03-01".into()), until: Some("2027-03-31".into()) });
    c.primary.as_mut().unwrap().schedule = Some(ShowWindow { from: None, until: Some("2027-03-31T18:00:00-05:00".into()) });
    let ok = validate::validate(c.clone(), &ctx()).unwrap().content;
    let at = |s: &str| validate::unix_seconds(s).unwrap();
    let mut o = opts();
    o.now = Some(at("2027-03-15T12:00:00Z"));
    let html = render::render_page(&ok, &o);
    assert!(html.contains("Spring sale") && html.contains("Visit the shop"));
    o.now = Some(at("2027-04-02T12:00:00Z"));
    let html = render::render_page(&ok, &o);
    assert!(!html.contains("Spring sale") && !html.contains("Visit the shop"), "both over");
    assert!(html.contains("Call me"), "the next button moves up");
    assert!(html.contains("Map"), "other rows stay");
    o.now = None;
    assert!(render::render_page(&ok, &o).contains("Spring sale"), "the editor preview shows everything");
    c.links[0].schedule = Some(ShowWindow { from: Some("2027-03-31".into()), until: Some("2027-03-01".into()) });
    assert!(validate::validate(c.clone(), &ctx()).unwrap_err().iter().any(|e| e.code == "bad_date"));
    c.links[0].schedule = Some(ShowWindow { from: Some("next week".into()), until: None });
    assert!(validate::validate(c, &ctx()).unwrap_err().iter().any(|e| e.code == "bad_date"));
}

#[test]
fn every_button_and_row_carries_its_tap_key_even_after_reordering() {
    let t = catalog::template("blank_biz_card").unwrap();
    let mut c = card();
    c.contacts = vec![Contact { kind: ContactKind::Call, value: "4075550134".into(), label: None }, Contact { kind: ContactKind::Email, value: "hi@example.com".into(), label: None }];
    c.section_order = render::expand_order(&c, t);
    let i = c.section_order.iter().position(|k| k == "contacts.1").unwrap();
    let k = c.section_order.remove(i);
    c.section_order.insert(0, k);
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let html = render::render_page(&ok, &opts());
    for key in ["buttons.primary", "buttons.0", "contacts.0", "contacts.1", "links.0", "links.1", "links.2"] {
        assert!(html.contains(&format!("data-kc-tap=\"{key}\"")), "{key}");
    }
    let first = html.find("data-kc-tap=\"contacts.1\"").unwrap();
    assert!(first < html.find("data-kc-tap=\"buttons.primary\"").unwrap(), "moved email row is first and keeps its own key");
    let mut o = opts();
    o.tap_url = Some("/k/me/tap".into());
    assert!(render::render_page(&ok, &o).contains("data-kc-tap-url=\"/k/me/tap\""));
}

#[test]
fn font_and_button_shape_apply_card_wide() {
    let mut c = card();
    c.typeface = Some(Typeface::Poppins);
    c.button_shape = Some(ButtonShape::Pill);
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let html = render::render_page(&ok, &opts());
    assert!(html.contains("fonts.googleapis.com/css2?family=Poppins"));
    assert!(html.contains("--kc-font-head:Poppins"));
    assert!(html.contains(" .kc-btn{border-radius:999px}"));
    let mut o = opts();
    o.web_fonts = false;
    assert!(!render::render_page(&ok, &o).contains("fonts.googleapis.com"), "can stay on system fonts");
    let v = serde_json::json!({ "template": "blank_biz_card", "header": { "name": "A" }, "font": "Poppins" });
    assert!(validate::validate_json(&v, &ctx()).is_err(), "still no free-form font key");
}

#[test]
fn link_preview_uses_the_share_settings() {
    let mut c = card();
    c.share = Share { title: Some("David at ZaarHub".into()), description: Some("Get listed in your city.".into()), image_url: Some("https://cdn.example.com/share.jpg".into()) };
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let html = render::render_page(&ok, &opts());
    assert!(html.contains("<meta property=\"og:title\" content=\"David at ZaarHub\">"));
    assert!(html.contains("<meta property=\"og:description\" content=\"Get listed in your city.\">"));
    assert!(html.contains("<meta property=\"og:image\" content=\"https://cdn.example.com/share.jpg\">"));
    assert!(html.contains("twitter:card"));
}

#[test]
fn age_gate_asks_first_and_keeps_no_birth_date() {
    let mut c = card();
    c.age_gate = Some(AgeGate::Over21);
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let html = render::render_page(&ok, &opts());
    assert!(html.contains("This page is for people 21 and over."));
    assert!(html.contains("Are you 21 or older?"));
    let gate = &html[html.find("kc-gate").unwrap()..html.find("data-kc-gate-bye").unwrap()];
    assert!(!gate.contains("<input") && !gate.to_lowercase().contains("birth"), "no birth date asked or kept");
    let mut o = opts();
    o.age_ok = true;
    assert!(!render::render_page(&ok, &o).contains("id=\"kc-gate\""), "after yes (no-JS path)");
    let v = serde_json::json!({ "template": "blank_biz_card", "header": { "name": "A" }, "age_gate": "18" });
    assert_eq!(validate::validate_json(&v, &ctx()).unwrap().content.age_gate, Some(AgeGate::Over18));
}

#[test]
fn editing_in_place_round_trips() {
    let t = catalog::template("blank_biz_card").unwrap();
    let mut c = card();
    c.section_order = render::expand_order(&c, t);
    let p = picker::to_pick(&c, "links.0").unwrap();
    assert_eq!((p.item.as_str(), p.title.as_deref()), ("website", Some("Spring sale")));
    let edited = Pick { title: Some("Summer sale".into()), schedule: Some(ShowWindow { from: Some("2027-06-01".into()), until: None }), ..p };
    picker::update(&mut c, t, "links.0", &edited).unwrap();
    let ok = validate::validate(c.clone(), &ctx()).unwrap().content;
    assert_eq!(ok.links[0].title, "Summer sale");
    assert_eq!(ok.links[0].schedule.as_ref().unwrap().from.as_deref(), Some("2027-06-01"));
    assert_eq!(ok.section_order, c.section_order, "editing doesn't move anything");
    // A link row can't turn into a contact row.
    let wrong = Pick { item: "call".into(), value: Some("4075550134".into()), ..Default::default() };
    assert_eq!(picker::update(&mut c, t, "links.0", &wrong).unwrap_err().code, "wrong_section");
}

#[test]
fn preview_pictures_show_before_upload_but_never_save() {
    let mut c = card();
    c.header.avatar_url = Some("data:image/jpeg;base64,/9j/4AAQ".into());
    assert!(validate::validate(c.clone(), &ctx()).is_err(), "a save needs an uploaded https picture");
    let p = Ctx { preview: true, ..ctx() };
    assert!(validate::validate(c, &p).is_ok());
}

#[test]
fn legal_text_opens_as_a_pop_up_not_a_page() {
    let mut c = card();
    c.header.org = Some("ZaarHub".into());
    let ok = validate::validate(c.clone(), &ctx()).unwrap().content;
    let mut o = opts();
    o.privacy_url = Some("/privacy".into());
    o.terms_url = Some("/terms".into());
    // No legal text set up: plain links, as before.
    assert!(render::render_page(&ok, &o).contains("<a href=\"/privacy\">Privacy Policy</a>"));
    // Account text (or the default) set up: pop-ups over the card, no page links.
    o.legal = Some(kinetic_cards::legal::LegalTexts { privacy: None, terms: Some("# Our terms\nBe kind.\n\n- No spam <script>".into()) });
    let html = render::render_page(&ok, &o);
    assert!(html.contains("data-kc-open=\"kc-legal-privacy\"") && html.contains("data-kc-open=\"kc-legal-terms\""));
    assert!(!html.contains("href=\"/privacy\""), "no separate page");
    assert!(html.contains("<dialog class=\"kc-sheet kc-legal-sheet\" id=\"kc-legal-privacy\" aria-labelledby=\"kc-legal-privacy-t\">"));
    assert!(html.contains("ZaarHub uses this page"), "default privacy text, with the business name");
    assert!(html.contains("<h3>Our terms</h3><p>Be kind.</p><ul><li>No spam &lt;script&gt;</li></ul>"), "account terms, escaped");
    // The card's own text wins.
    c.legal.privacy = Some("# Card privacy\nOnly for this card.".into());
    let ok = validate::validate(c, &ctx()).unwrap().content;
    assert!(render::render_page(&ok, &o).contains("<h3>Card privacy</h3>"));
}
