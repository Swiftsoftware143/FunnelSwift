//! Route tests against an in-memory host. Run with `--features axum07` (or `axum08`).
#![cfg(any(feature = "axum07", feature = "axum08"))]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use http_body_util::BodyExt;
use kinetic_cards::axum::{
    body::Body,
    http::{header, HeaderMap, Request, StatusCode},
    Router,
};
use kinetic_cards::catalog;
use kinetic_cards::http::{self, Config, Editor, Kinetic, KineticHost, Lead, StoredCard};
use kinetic_cards::model::*;
use kinetic_cards::validate::CardSummary;
use tower::ServiceExt;

#[derive(Clone, Default)]
struct Mem {
    /// id -> (account, card, links_to)
    cards: Arc<Mutex<HashMap<String, (String, StoredCard, Vec<String>)>>>,
    leads: Arc<Mutex<Vec<(String, Lead)>>>,
    taps: Arc<Mutex<HashMap<String, u64>>>,
    drafts: Arc<Mutex<HashMap<String, CardContent>>>,
    images: Arc<Mutex<Vec<(String, usize)>>>,
}

impl Mem {
    fn add(&self, account: &str, id: &str, slug: &str, content: CardContent) {
        let links = kinetic_cards::card_refs(&content);
        let card = StoredCard { id: id.into(), slug: slug.into(), content, show_powered_by: true };
        self.cards.lock().unwrap().insert(id.into(), (account.into(), card, links));
    }
    /// acct_david has IncentiveSwift connected in the Integration Center; nobody else does.
    fn incentive(account: &str) -> http::IncentiveStatus {
        if account != "acct_david" {
            return http::IncentiveStatus::NotConnected;
        }
        http::IncentiveStatus::Connected(vec![
            http::IncentiveCampaign { id: "sample_campaign".into(), name: "New client 20% off".into(), url: "https://incentiveswift.com/c/new20".into() },
            http::IncentiveCampaign { id: "spring_wheel".into(), name: "Spring spin the wheel".into(), url: "https://incentiveswift.com/c/spring?lang=en".into() },
        ])
    }
    fn account_of_token(h: &HeaderMap) -> Option<String> {
        h.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ").map(str::to_string)
    }
}

impl KineticHost for Mem {
    async fn card_by_slug(&self, slug: &str) -> Option<StoredCard> {
        self.cards.lock().unwrap().values().find(|(_, c, _)| c.slug == slug).map(|(_, c, _)| c.clone())
    }
    async fn editor(&self, h: &HeaderMap) -> Option<Editor> {
        Mem::account_of_token(h).map(|a| Editor { user_id: a, premium_themes: true, calling_code: "1".into() })
    }
    async fn card_for_editor(&self, e: &Editor, id: &str) -> Option<StoredCard> {
        self.cards.lock().unwrap().get(id).filter(|(a, _, _)| *a == e.user_id).map(|(_, c, _)| c.clone())
    }
    async fn save_content(&self, _e: &Editor, id: &str, content: &CardContent, links_to: &[String]) -> Result<(), String> {
        let mut m = self.cards.lock().unwrap();
        let entry = m.get_mut(id).ok_or("gone")?;
        entry.1.content = content.clone();
        entry.2 = links_to.to_vec();
        Ok(())
    }
    async fn account_cards(&self, e: &Editor) -> Vec<CardSummary> {
        self.cards
            .lock()
            .unwrap()
            .values()
            .filter(|(a, _, _)| *a == e.user_id)
            .map(|(_, c, l)| CardSummary { id: c.id.clone(), slug: c.slug.clone(), name: c.content.header.name.clone(), links_to: l.clone() })
            .collect()
    }
    async fn linked_slugs(&self, card: &StoredCard, ids: &[String]) -> Vec<(String, String)> {
        let m = self.cards.lock().unwrap();
        let account = m.get(&card.id).map(|(a, _, _)| a.clone()).unwrap_or_default();
        ids.iter().filter_map(|id| m.get(id).filter(|(a, _, _)| *a == account).map(|(_, c, _)| (id.clone(), c.slug.clone()))).collect()
    }
    async fn save_lead(&self, card: &StoredCard, lead: Lead) -> Result<(), String> {
        self.leads.lock().unwrap().push((card.id.clone(), lead));
        Ok(())
    }
    async fn incentive_for_editor(&self, e: &Editor) -> http::IncentiveStatus {
        Mem::incentive(&e.user_id)
    }
    async fn incentive_for_card(&self, card: &StoredCard) -> http::IncentiveStatus {
        let account = self.cards.lock().unwrap().get(&card.id).map(|(a, _, _)| a.clone()).unwrap_or_default();
        Mem::incentive(&account)
    }
    async fn check_in(&self, _card: &StoredCard, rsvp: &str, lead: &Lead, walk: bool) -> Result<http::CheckInResult, String> {
        let found = self.leads.lock().unwrap().iter().find(|(c, l)| c == rsvp && l.email == lead.email).map(|(_, l)| (l.name.clone(), l.guests));
        Ok(match (found, walk) {
            (Some((name, guests)), _) => http::CheckInResult::CheckedIn { name, guests },
            (None, true) => http::CheckInResult::WalkIn,
            (None, false) => http::CheckInResult::NotFound,
        })
    }
    async fn booking(&self, _card: &StoredCard, cal: &str) -> Option<kinetic_cards::render::BookingView> {
        Some(kinetic_cards::render::BookingView { url: format!("https://coreswiftcrm.com/book/{cal}"), slots: vec![] })
    }
    async fn card_tapped(&self, card: &StoredCard, key: &str) {
        *self.taps.lock().unwrap().entry(format!("{}:{key}", card.id)).or_default() += 1;
    }
    async fn tap_counts(&self, _e: &Editor, id: &str) -> HashMap<String, u64> {
        self.taps.lock().unwrap().iter().filter_map(|(k, v)| k.strip_prefix(&format!("{id}:")).map(|k| (k.to_string(), *v))).collect()
    }
    async fn load_draft(&self, _e: &Editor, id: &str) -> Option<CardContent> {
        self.drafts.lock().unwrap().get(id).cloned()
    }
    async fn save_draft(&self, _e: &Editor, id: &str, d: &CardContent) -> Result<(), String> {
        self.drafts.lock().unwrap().insert(id.into(), d.clone());
        Ok(())
    }
    async fn draft_published(&self, _e: &Editor, id: &str) {
        self.drafts.lock().unwrap().remove(id);
    }
    async fn set_slug(&self, _e: &Editor, id: &str, slug: &str) -> Result<(), String> {
        let mut m = self.cards.lock().unwrap();
        if m.values().any(|(_, c, _)| c.slug == slug && c.id != id) {
            return Err("That link name is taken.".into());
        }
        m.get_mut(id).ok_or("gone")?.1.slug = slug.into();
        Ok(())
    }
    async fn duplicate_card(&self, e: &Editor, from: &StoredCard, slug: &str) -> Result<StoredCard, String> {
        let id = format!("{}_copy", from.id);
        self.add(&e.user_id, &id, slug, from.content.clone());
        Ok(StoredCard { id, slug: slug.into(), content: from.content.clone(), show_powered_by: true })
    }
    async fn store_image(&self, _e: &Editor, id: &str, kind: http::ImageKind, mime: &str, bytes: Vec<u8>) -> Result<String, String> {
        self.images.lock().unwrap().push((mime.to_string(), bytes.len()));
        Ok(format!("https://cdn.example.com/{id}/{}.{}", serde_json::to_value(kind).unwrap().as_str().unwrap(), mime.trim_start_matches("image/")))
    }
}

fn setup() -> (Mem, Router) {
    let mem = Mem::default();
    let zaar = catalog::template("biz_executive").unwrap().sample.clone();
    let mut bio = catalog::template("starter_bio_link").unwrap().sample.clone();
    bio.links.insert(0, LinkRow { title: "RSVP to the mixer".into(), url: String::new(), card: Some("c_rsvp".into()), open: Some(OpenMode::Popup), description: None, icon: None, featured: true, schedule: None, utm: None });
    bio.links.push(LinkRow { title: "Someone else's card".into(), url: String::new(), card: Some("c_other".into()), open: None, description: None, icon: None, featured: false, schedule: None, utm: None });
    let mut rsvp = catalog::template("rsvp_event").unwrap().sample.clone();
    rsvp.form.as_mut().unwrap().thank_you = Some("c_thanks".into());
    let thanks = catalog::template("blank_mini_page").unwrap().sample.clone();
    mem.add("acct_david", "c_card", "david", zaar);
    mem.add("acct_david", "c_bio", "links", bio);
    mem.add("acct_david", "c_rsvp", "spring-mixer", rsvp);
    mem.add("acct_david", "c_thanks", "thanks", thanks);
    let mut checkin = catalog::template("event_checkin").unwrap().sample.clone();
    for b in checkin.blocks.iter_mut() {
        if let Block::CheckIn(x) = b {
            x.rsvp_card = "c_rsvp".into();
            x.allow_walk_in = false;
        }
    }
    mem.add("acct_david", "c_door", "door", checkin);
    mem.add("acct_david", "c_offer", "offer", catalog::template("offer_claim").unwrap().sample.clone());
    mem.add("acct_david", "c_book", "book", catalog::template("book_call").unwrap().sample.clone());
    mem.add("acct_other", "c_other", "other", catalog::template("blank_biz_card").unwrap().sample.clone());
    let app = http::router(Kinetic::new(mem.clone(), Config::default()));
    (mem, app)
}

async fn call(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).to_string())
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn page_assets_vcard() {
    let (_, app) = setup();
    let (s, h, body) = call(&app, get("/k/david")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["x-kinetic-layout"], "2");
    assert!(body.contains("<main class=\"kc-page\">") && body.contains("href=\"/k/_kc/kinetic.css?v=2\""));
    assert!(body.contains("href=\"/k/david/contact.vcf\" download"));
    let (s, _, css) = call(&app, get("/k/_kc/kinetic.css")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(css.contains("[data-kc-theme=\"sunset_kinetic\"]"));
    let (s, h, v) = call(&app, get("/k/david/contact.vcf")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/vcard"));
    assert!(v.starts_with("BEGIN:VCARD"));
    assert_eq!(call(&app, get("/k/nope")).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bio_link_opens_rsvp_as_popup_and_never_shows_other_accounts() {
    let (_, app) = setup();
    let (_, _, body) = call(&app, get("/k/links")).await;
    assert!(body.contains("href=\"/k/spring-mixer\" data-kc-card=\"/k/spring-mixer?embed=1\""), "{body}");
    assert!(body.contains("id=\"kc-card-sheet\""));
    assert!(!body.contains("Someone else"), "a card from another account is never linked");
    let (s, h, embed) = call(&app, get("/k/spring-mixer?embed=1")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_SECURITY_POLICY], "frame-ancestors 'self'");
    assert!(embed.contains("<html data-kc-embed"));
    assert!(embed.contains("data-kc-next=\"/k/thanks?embed=1\""), "thank-you stays inside the pop-up");
    let (s, h, ics) = call(&app, get("/k/spring-mixer/event.ics")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(h[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/calendar"));
    assert!(ics.contains("BEGIN:VEVENT") && ics.contains("DTSTART:20270312T233000Z"));
    assert_eq!(call(&app, get("/k/david/event.ics")).await.0, StatusCode::NOT_FOUND);
}

fn post_form(uri: &str, body: &str, json: bool) -> Request<Body> {
    let mut r = Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if json {
        r = r.header(header::ACCEPT, "application/json");
    }
    r.body(Body::from(body.to_string())).unwrap()
}

#[tokio::test]
async fn rsvp_lead_with_guests_goes_to_thank_you() {
    let (mem, app) = setup();
    let (s, _, body) = call(&app, post_form("/k/spring-mixer/lead", "name=Ana+Ruiz&email=ana%40example.com&guests=3", true)).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains("\"next\":\"/k/thanks\""));
    let leads = mem.leads.lock().unwrap();
    assert_eq!(leads[0].1.guests, Some(3));
    drop(leads);
    // Too many guests.
    let (s, _, _) = call(&app, post_form("/k/spring-mixer/lead", "name=Ana&email=ana%40example.com&guests=9", true)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // No-JS post: redirect to the thank-you card.
    let (s, h, _) = call(&app, post_form("/k/spring-mixer/lead", "name=Ana&email=ana%40example.com&guests=1", false)).await;
    assert!(s.is_redirection());
    assert_eq!(h[header::LOCATION], "/k/thanks");
    // Bots filling the hidden field get a fake OK and nothing is saved.
    let before = mem.leads.lock().unwrap().len();
    let (s, _, _) = call(&app, post_form("/k/spring-mixer/lead", "name=Bot&email=b%40x.com&guests=1&company_website=spam", true)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(mem.leads.lock().unwrap().len(), before);
}

#[tokio::test]
async fn call_back_form_needs_phone_and_consent() {
    let (mem, app) = setup();
    // biz_local_service-style form on a new card
    mem.add("acct_david", "c_plumb", "plumb", catalog::template("biz_local_service").unwrap().sample.clone());
    let (s, _, b) = call(&app, post_form("/k/plumb/lead", "name=Joe&phone=4075550199", true)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("consent"));
    let (s, _, _) = call(&app, post_form("/k/plumb/lead", "name=Joe&phone=4075550199&consent=yes", true)).await;
    assert_eq!(s, StatusCode::OK);
    let leads = mem.leads.lock().unwrap();
    let l = &leads.last().unwrap().1;
    assert_eq!(l.phone.as_deref(), Some("+14075550199"));
    assert!(l.consent && l.consent_text.is_some());
}

fn put_json(uri: &str, token: Option<&str>, v: &serde_json::Value) -> Request<Body> {
    let mut r = Request::put(uri).header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        r = r.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    r.body(Body::from(v.to_string())).unwrap()
}

#[tokio::test]
async fn agent_api_fills_slots_only() {
    let (mem, app) = setup();
    let good = serde_json::json!({
        "template": "biz_executive", "header": { "name": "David J Giraudy", "title": "Account Manager", "org": "ZaarHub" },
        "primary": { "label": "RSVP to the mixer", "kind": "card", "value": "spring-mixer" },
        "contacts": [{ "kind": "call", "value": "407-583-6225" }]
    });
    assert_eq!(call(&app, put_json("/api/kinetic/cards/c_card/content", None, &good)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_other"), &good)).await.0, StatusCode::NOT_FOUND);
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_david"), &good)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    {
        let m = mem.cards.lock().unwrap();
        let (_, card, links) = &m["c_card"];
        assert_eq!(card.content.primary.as_ref().unwrap().value.as_deref(), Some("c_rsvp"));
        assert_eq!(links, &vec!["c_rsvp".to_string()]);
    }

    let mut bad = good.clone();
    bad["primary"]["style"] = "width:60%".into();
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_david"), &bad)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("layout_locked") && b.contains("primary.style"));

    // Loop: the thank-you card linking back to the bio link (bio -> rsvp -> thanks -> bio).
    let lp = serde_json::json!({ "template": "blank_mini_page", "header": { "name": "Thanks" }, "primary": { "label": "Back", "kind": "card", "value": "links" } });
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_thanks/content", Some("acct_david"), &lp)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("card_loop"), "{b}");

    // Switching a business card to a bio link template is a new card, not an edit.
    let other_type = serde_json::json!({ "template": "bio_creator", "header": { "name": "D" } });
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_david"), &other_type)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("type_change"));
}

#[tokio::test]
async fn catalog_lists_everything_agents_need() {
    let (_, app) = setup();
    let (s, _, b) = call(&app, get("/api/kinetic/catalog")).await;
    assert_eq!(s, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&b).unwrap();
    let n: usize = v["types"].as_array().unwrap().iter().map(|t| t["templates"].as_array().unwrap().len()).sum();
    assert_eq!(n, 60);
    assert_eq!(v["themes"].as_array().unwrap().len(), 8);
    assert!(["rsvp_event", "pitch_submission", "offer_claim", "review_request", "event_checkin", "book_call"].iter().all(|id| b.contains(id)));
    let labels: Vec<_> = v["types"].as_array().unwrap().iter().map(|t| t["label"].as_str().unwrap().to_string()).collect();
    assert_eq!(labels, ["Business Card", "Bio Link", "Micro Page", "Starter", "Blank Canvas", "Events", "Forms & Booking", "Offers & Reviews"]);
}

#[tokio::test]
async fn door_check_in_finds_the_rsvp() {
    let (_, app) = setup();
    let (s, _, _) = call(&app, post_form("/k/spring-mixer/lead", "name=Ana+Ruiz&email=ana%40example.com&guests=3", true)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, b) = call(&app, post_form("/k/door/lead", "email=ana%40example.com&guests=1", true)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b.contains("You're checked in, Ana Ruiz. Party of 3."), "{b}");
    let (s, _, b) = call(&app, post_form("/k/door/lead", "email=nobody%40example.com&guests=1", true)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("couldn't find an RSVP"));
    let (s, h, svg) = call(&app, Request::get("/k/door/qr.svg").header(header::HOST, "funnelswift.net").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/svg+xml");
    assert!(svg.contains("<svg"));
}

#[tokio::test]
async fn claim_reward_links_out_to_the_incentiveswift_campaign() {
    let (mem, app) = setup();
    // The card links straight to the campaign page; no form on the card.
    let (s, _, page) = call(&app, get("/k/offer")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(page.contains("href=\"https://incentiveswift.com/c/new20?src=kinetic&amp;card=c_offer\" target=\"_blank\""), "{page}");
    assert!(!page.contains("<form"), "one form only, on IncentiveSwift");
    // An account without IncentiveSwift shows the offer, without a dead button.
    mem.add("acct_other", "c_offer2", "offer2", catalog::template("offer_claim").unwrap().sample.clone());
    let (_, _, page) = call(&app, get("/k/offer2")).await;
    assert!(page.contains("This offer isn't available right now."));
    assert!(!page.contains("kc-reward-go"));

    // Editor: connected accounts get the dropdown...
    let req = |tok: &str| Request::get("/api/kinetic/integrations/incentiveswift").header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::empty()).unwrap();
    let (s, _, b) = call(&app, req("acct_david")).await;
    assert_eq!(s, StatusCode::OK);
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(j["connected"], true);
    assert_eq!(j["campaigns"][1]["name"], "Spring spin the wheel");
    assert!(j["campaigns"][0].get("url").is_none(), "the dropdown needs ids and names only");
    // ...everyone else gets the connect message and links.
    let (_, _, b) = call(&app, req("acct_other")).await;
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(j["connected"], false);
    assert!(j["message"].as_str().unwrap().starts_with("Connect IncentiveSwift first"));
    assert_eq!(j["integration_center_url"], "/integrations");
    assert_eq!(j["signup_url"], "https://incentiveswift.com/signup");

    // Saving: a reward button needs IncentiveSwift connected and a campaign from the account.
    let mut c = catalog::template("biz_executive").unwrap().sample.clone();
    c.secondary.push(Action { label: "Claim 20% off".into(), kind: ActionKind::Reward, value: Some("spring_wheel".into()), open: None, schedule: None, utm: None });
    mem.add("acct_other", "c_x", "x", c.clone());
    let v = serde_json::to_value(&c).unwrap();
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_x/content", Some("acct_other"), &v)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("connect_incentiveswift"), "{b}");
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_david"), &v)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    c.secondary.last_mut().unwrap().value = Some("not_mine".into());
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/content", Some("acct_david"), &serde_json::to_value(&c).unwrap())).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("unknown_campaign"), "{b}");
    let (_, _, page) = call(&app, get("/k/david")).await;
    assert!(page.contains("https://incentiveswift.com/c/spring?lang=en&amp;src=kinetic&amp;card=c_card"), "the saved reward button links to its campaign");
}

#[tokio::test]
async fn book_a_call_uses_coreswift() {
    let (_, app) = setup();
    let (_, _, page) = call(&app, get("/k/book")).await;
    assert!(page.contains("href=\"https://coreswiftcrm.com/book/sample_calendar\""), "{page}");
}

fn post_json(uri: &str, token: &str, v: &serde_json::Value) -> Request<Body> {
    Request::post(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(v.to_string()))
        .unwrap()
}

#[tokio::test]
async fn the_add_picker_adds_into_the_locked_sections() {
    let (_, app) = setup();
    let content = serde_json::to_value(catalog::template("biz_executive").unwrap().sample.clone()).unwrap();
    let (s, _, b) = call(&app, post_json("/api/kinetic/picker", "acct_david", &serde_json::json!({ "content": content, "card_id": "c_card" }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(j["groups"].as_array().unwrap().len(), 4);
    assert!(j["cards"].as_array().unwrap().iter().all(|c| c["id"] != "c_card"), "a card can't open itself");
    assert!(j["cards"].as_array().unwrap().iter().all(|c| c["id"] != "c_other"), "other accounts' cards aren't offered");

    let body = serde_json::json!({ "content": content, "card_id": "c_card", "pick": { "item": "whatsapp", "value": "(407) 555-0199" } });
    let (s, _, b) = call(&app, post_json("/api/kinetic/picker/apply", "acct_david", &body)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(j["section"], "contacts");
    assert!(j["content"]["contacts"].as_array().unwrap().iter().any(|c| c["value"] == "+14075550199"));

    let body = serde_json::json!({ "content": content, "pick": { "item": "open_card", "title": "RSVP", "value": "c_rsvp" } });
    let (s, _, b) = call(&app, post_json("/api/kinetic/picker/apply", "acct_david", &body)).await;
    assert_eq!(s, StatusCode::OK, "{b}");

    let body = serde_json::json!({ "content": content, "pick": { "item": "claim_reward", "title": "20% off", "value": "sample_campaign" } });
    let (s, _, b) = call(&app, post_json("/api/kinetic/picker/apply", "acct_other", &body)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("connect_incentiveswift") && b.contains("Connect IncentiveSwift first"), "{b}");

    let body = serde_json::json!({ "content": content, "pick": { "item": "directions", "value": "123 Main St" } });
    let (s, _, _) = call(&app, post_json("/api/kinetic/picker/apply", "acct_david", &body)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "never a typed address");
}

#[tokio::test]
async fn taps_drafts_publish_link_names_copies_pictures_qr_and_utm() {
    let (mem, app) = setup();
    let tok = "acct_david";
    // Taps
    for key in ["buttons.primary", "buttons.primary", "contacts.0"] {
        let (s, _, _) = call(&app, Request::post("/k/david/tap").body(Body::from(key)).unwrap()).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    let (s, _, _) = call(&app, Request::post("/k/david/tap").body(Body::from("<script>")).unwrap()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, _, b) = call(&app, Request::get("/api/kinetic/cards/c_card/taps").header(header::AUTHORIZATION, format!("Bearer {tok}")).body(Body::empty()).unwrap()).await;
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(j["taps"]["buttons.primary"], 2);
    // Draft, then Publish
    let mut c = mem.cards.lock().unwrap().get("c_card").unwrap().1.content.clone();
    c.header.tagline = Some("New line, not live yet".into());
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/draft", Some(tok), &serde_json::to_value(&c).unwrap())).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, _, page) = call(&app, get("/k/david")).await;
    assert!(!page.contains("New line, not live yet"), "a draft isn't live");
    let (s, _, b) = call(&app, post_json("/api/kinetic/cards/c_card/publish", tok, &serde_json::Value::Null)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (_, _, page) = call(&app, get("/k/david")).await;
    assert!(page.contains("New line, not live yet"), "published");
    assert!(mem.drafts.lock().unwrap().is_empty());
    // Link name
    let (s, _, _) = call(&app, put_json("/api/kinetic/cards/c_card/slug", Some(tok), &serde_json::json!({ "slug": "Admin" }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = call(&app, put_json("/api/kinetic/cards/c_card/slug", Some(tok), &serde_json::json!({ "slug": "links" }))).await;
    assert_eq!(s, StatusCode::CONFLICT, "taken by the bio link");
    let (s, _, b) = call(&app, put_json("/api/kinetic/cards/c_card/slug", Some(tok), &serde_json::json!({ "slug": "david-giraudy" }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (s, _, _) = call(&app, get("/k/david-giraudy")).await;
    assert_eq!(s, StatusCode::OK);
    // Duplicate
    let (s, _, b) = call(&app, post_json("/api/kinetic/cards/c_card/duplicate", tok, &serde_json::json!({ "slug": "david-copy" }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let (s, _, _) = call(&app, get("/k/david-copy")).await;
    assert_eq!(s, StatusCode::OK);
    // Pictures: checked by their bytes
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let (s, _, b) = call(&app, post_json("/api/kinetic/cards/c_card/image", tok, &serde_json::json!({ "kind": "avatar", "data": format!("data:image/png;base64,{png}") }))).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b.contains("\"field\":\"header.avatar_url\"") && b.contains("https://cdn.example.com/c_card/avatar.png"));
    let (s, _, _) = call(&app, post_json("/api/kinetic/cards/c_card/image", tok, &serde_json::json!({ "kind": "cover", "data": "PHN2Zz48L3N2Zz4=" }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "an SVG pretending to be a photo is refused");
    // QR with UTM tags, as a download
    let (s, h, svg) = call(&app, Request::get("/k/david-giraudy/qr.svg?utm_source=flyer&utm_medium=print&download=1").header(header::HOST, "funnelswift.net").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(svg.contains("<svg"));
    assert_eq!(h[header::CONTENT_DISPOSITION], "attachment; filename=\"david-giraudy-qr.svg\"");
    // The lead keeps the UTM tags it came with.
    let (s, _, b) = call(&app, post_form("/k/spring-mixer/lead", "name=Ana&email=ana%40example.com&guests=2&consent=yes&utm_source=flyer&utm_campaign=spring", true)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let leads = mem.leads.lock().unwrap();
    let l = &leads.last().unwrap().1;
    assert_eq!((l.utm.source.as_deref(), l.utm.campaign.as_deref()), (Some("flyer"), Some("spring")));
}
