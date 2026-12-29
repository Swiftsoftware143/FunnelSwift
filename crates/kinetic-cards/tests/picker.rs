//! The editor's "+ Add" picker: every item lands in its fixed section and passes the same checks
//! as any other save.

use kinetic_cards::catalog;
use kinetic_cards::model::*;
use kinetic_cards::picker::{self, Item, Pick};
use kinetic_cards::render::{self, LinkedCard, RenderOptions};
use kinetic_cards::validate::{self, CardSummary, Ctx, Incentive};

fn ctx() -> Ctx {
    let card = |id: &str| CardSummary { id: id.into(), slug: id.replace('_', "-"), name: id.into(), links_to: vec![] };
    Ctx {
        own_cards: Some(vec![card("c_rsvp"), card("c_review")]),
        this_card_id: Some("c_me".into()),
        incentive: Some(Incentive::Campaigns(vec!["c1".into()])),
        ..Ctx::default()
    }
}

fn sample(item: Item) -> Pick {
    let p = |title: Option<&str>, value: Option<&str>| Pick { item: item.key().into(), title: title.map(Into::into), value: value.map(Into::into), ..Default::default() };
    match item {
        Item::Call | Item::Text | Item::Whatsapp => p(None, Some("407 555 0134")),
        Item::Email => p(None, Some("hello@example.com")),
        Item::SaveContact | Item::CallBack => p(None, None),
        Item::Website => p(Some("Our website"), Some("example.com")),
        Item::Video => p(Some("Watch the tour"), Some("https://youtu.be/dQw4w9WgXcQ")),
        Item::Audio => p(Some("Episode 1"), Some("https://cdn.example.com/ep1.mp3")),
        Item::FileDownload => p(Some("Menu (PDF)"), Some("https://example.com/menu.pdf")),
        Item::SocialIcon => Pick { network: Some(Network::Instagram), ..p(None, Some("https://instagram.com/example")) },
        Item::OpenCard => p(Some("RSVP to the mixer"), Some("c_rsvp")),
        Item::BookCall => p(None, Some("cal_main")),
        Item::ClaimReward => p(Some("20% off your first visit"), Some("c1")),
        Item::LeaveReview => p(None, Some("c_review")),
        Item::BuyOrPay => p(Some("Pay the deposit"), Some("https://example.com/checkout")),
        Item::Directions => p(None, Some("https://maps.app.goo.gl/abc123")),
    }
}

fn base() -> (CardContent, &'static catalog::TemplateDef) {
    let t = catalog::template("blank_biz_card").unwrap();
    let mut c = t.sample.clone();
    c.save_contact = false;
    (c, t)
}

#[test]
fn the_picker_has_four_groups_in_davids_order() {
    let (c, t) = base();
    let m = picker::menu(&c, t);
    let groups: Vec<_> = m.as_array().unwrap().iter().map(|g| g["label"].as_str().unwrap().to_string()).collect();
    assert_eq!(groups, ["Contact", "Links and media", "Your own cards and apps", "Selling"]);
    let labels = |i: usize| m[i]["items"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(labels(0), ["Call", "Text", "Email", "WhatsApp", "Save contact"]);
    assert_eq!(labels(1), ["Website link", "Video", "Audio", "File download", "Social icons"]);
    assert_eq!(labels(2), ["Open card", "Book a call", "Get a call back", "Claim reward", "Leave a review"]);
    assert_eq!(labels(3), ["Buy or pay", "Directions"]);
}

#[test]
fn every_item_lands_in_its_section_and_passes_the_checks() {
    for item in Item::ALL {
        let (mut c, t) = base();
        let section = picker::apply(&mut c, t, &sample(item)).unwrap_or_else(|p| panic!("{item:?}: {p:?}"));
        let ok = validate::validate(c, &ctx()).unwrap_or_else(|e| panic!("{item:?}: {e:?}")).content;
        let seq = render::section_sequence(&ok, t);
        match section {
            "save_contact" => assert!(ok.save_contact),
            "buttons" => assert!(ok.primary.iter().chain(ok.secondary.iter()).any(|a| a.kind == ActionKind::Form) && ok.form.is_some(), "{item:?}"),
            s => {
                // Rows land as their own entry (contacts.N, links.N), at the bottom of the middle.
                let last = seq.last().unwrap();
                assert!(last == s || last.starts_with(&format!("{s}.")), "{item:?} landed in {s}, sections {seq:?}");
            }
        }
        // Rendered, the button rules still hold.
        let mut o = RenderOptions::default();
        o.cards.insert("c_rsvp".into(), LinkedCard { url: "/k/c-rsvp".into(), embed_url: "/k/c-rsvp?embed=1".into() });
        o.cards.insert("c_review".into(), LinkedCard { url: "/k/c-review".into(), embed_url: "/k/c-review?embed=1".into() });
        o.rewards.insert("c1".into(), "https://incentiveswift.com/c/new20".into());
        let html = render::render_page(&ok, &o);
        assert!(!html.contains("style=\""), "{item:?}");
    }
}

#[test]
fn everything_together_still_validates() {
    let (mut c, t) = base();
    for item in Item::ALL.into_iter().filter(|i| *i != Item::Audio) {
        picker::apply(&mut c, t, &sample(item)).unwrap_or_else(|p| panic!("{item:?}: {p:?}"));
    }
    let ok = validate::validate(c, &ctx()).unwrap_or_else(|e| panic!("{e:?}")).content;
    assert!(ok.contacts.iter().any(|x| x.value == "+14075550134"), "phone formatted");
    assert_eq!(ok.links.len(), 5);
    // Added items go at the bottom of the middle, in the order they were added.
    let seq = render::section_sequence(&ok, t);
    let at = |k: &str| seq.iter().position(|x| x == k).unwrap_or_else(|| panic!("{k} missing from {seq:?}"));
    assert!(at("contacts.0") < at("media") && at("media") < at("socials") && at("socials") < at("booking") && at("booking") < at("claim"), "added in order, each at the bottom: {seq:?}");
    // Adjacent rows still share one list (locked look).
    let html = render::render_page(&ok, &RenderOptions::default());
    let contact_runs = seq.windows(2).filter(|w| w[1].starts_with("contacts") && !w[0].starts_with("contacts")).count() + usize::from(seq[0].starts_with("contacts"));
    assert_eq!(html.matches("<ul class=\"kc-list kc-contacts\"").count(), contact_runs, "rows next to each other share one list: {seq:?}");
    assert!(contact_runs < ok.contacts.len());
}

#[test]
fn rules_still_apply_to_picked_items() {
    let (c, t) = base();
    let mut bad = |item: Item, value: &str| {
        let mut c = c.clone();
        let mut p = sample(item);
        p.value = Some(value.into());
        picker::apply(&mut c, t, &p).unwrap();
        validate::validate(c, &ctx()).unwrap_err().into_iter().map(|e| e.code).collect::<Vec<_>>()
    };
    assert!(bad(Item::Directions, "123 Main St, Orlando").iter().any(|c| *c == "bad_map_link" || *c == "street_address"));
    assert!(bad(Item::Website, "javascript:alert(1)").contains(&"bad_url"));
    assert!(bad(Item::Video, "https://example.com/page").contains(&"bad_media"));
    assert!(bad(Item::OpenCard, "someone_elses_card").contains(&"unknown_card"));
    assert!(bad(Item::ClaimReward, "not_mine").contains(&"unknown_campaign"));
    assert!(bad(Item::Call, "12").contains(&"bad_phone"));
}

#[test]
fn save_contact_stays_pinned_and_only_comes_back_if_removed() {
    let (mut c, t) = base();
    picker::apply(&mut c, t, &sample(Item::SaveContact)).unwrap();
    assert!(c.save_contact);
    assert_eq!(picker::apply(&mut c, t, &sample(Item::SaveContact)).unwrap_err().code, "not_available");
    let page = catalog::template("blank_mini_page").unwrap();
    let mut m = page.sample.clone();
    assert!(picker::apply(&mut m, page, &sample(Item::SaveContact)).is_err(), "business cards only");
    // It never becomes a movable section.
    assert!(!page.sections().contains(&"save_contact".to_string()));
}

#[test]
fn call_back_adds_the_form_with_the_consent_line() {
    let (mut c, t) = base();
    picker::apply(&mut c, t, &sample(Item::CallBack)).unwrap();
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let f = ok.form.unwrap();
    assert!(f.fields.phone && f.consent.is_some(), "phone forms get the standard consent line");
    assert!(ok.primary.iter().chain(ok.secondary.iter()).filter(|a| a.kind == ActionKind::Form).count() == 1);
}

#[test]
fn uploaded_video_and_audio_play_on_the_card() {
    let (mut c, t) = base();
    let mut p = sample(Item::Video);
    p.value = Some("https://cdn.example.com/tour.mp4".into());
    picker::apply(&mut c, t, &p).unwrap();
    let ok = validate::validate(c, &ctx()).unwrap().content;
    let html = render::render_page(&ok, &RenderOptions::default());
    assert!(html.contains("<video src=\"https://cdn.example.com/tour.mp4\" controls playsinline"));
    let (mut c, t) = base();
    picker::apply(&mut c, t, &sample(Item::Audio)).unwrap();
    let html = render::render_page(&validate::validate(c, &ctx()).unwrap().content, &RenderOptions::default());
    assert!(html.contains("<audio src=\"https://cdn.example.com/ep1.mp3\" controls"));
}

#[test]
fn every_row_moves_on_its_own_and_removing_keeps_the_rest() {
    let t = catalog::template("starter_biz_card").unwrap();
    let mut c = t.sample.clone();
    assert!(c.contacts.len() >= 2, "sample has contacts");
    let mut order = render::expand_order(&c, t);
    assert!(order.contains(&"contacts.0".to_string()) && !order.contains(&"contacts".to_string()));
    // Move the second contact to the very top.
    let i = order.iter().position(|k| k == "contacts.1").unwrap();
    let k = order.remove(i);
    order.insert(0, k);
    c.section_order = order.clone();
    let ok = validate::validate(c.clone(), &ctx()).unwrap().content;
    assert_eq!(render::section_sequence(&ok, t)[0], "contacts.1");
    let html = render::render_page(&ok, &RenderOptions::default());
    let first = html.find("kc-slot").unwrap();
    let second_contact = ok.contacts[1].value.replace('+', "");
    assert!(html[first..].find(&second_contact[2..6]).unwrap() < html[first..].find("kc-actions").unwrap_or(usize::MAX), "moved row shows first");
    // Remove contact 0: later contacts move up, the order stays the same otherwise.
    picker::remove(&mut c, t, "contacts.0").unwrap();
    assert!(c.section_order.first().map(|k| k == "contacts.0").unwrap(), "old contacts.1 is now contacts.0 and still first: {:?}", c.section_order);
    assert!(validate::validate(c, &ctx()).is_ok());
}
