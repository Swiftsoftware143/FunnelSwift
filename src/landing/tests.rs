//! Tests that need no database: the document's rules, the renderer, and the starter library.

use super::model::*;
use super::render::{page, Ctx, Mode};
use super::{palette, starters};
use serde_json::{json, Value};

fn parse(blocks: Value) -> Result<PageDoc, String> {
    PageDoc::parse(
        &json!({ "brand": {"name": "Acme & Sons", "phone": "(305) 555-0100"}, "blocks": blocks }),
    )
}

fn html(doc: &PageDoc, mode: Mode) -> String {
    page(
        doc,
        &Ctx {
            mode,
            canonical: Some("https://acme.com/funnel/x"),
            origin: "https://app.example",
            noindex: false,
            head: "<!--ga-->",
        },
    )
}

fn live(doc: &PageDoc) -> String {
    html(
        doc,
        Mode::Live {
            slug: "x",
            paused: false,
        },
    )
}

fn every_block() -> Value {
    json!([
        {"id":"h","type":"hero","heading":"Big <b>news</b>","text":"Sub","image":"https://img.test/a.jpg","image_alt":"A van",
         "button":{"label":"Quote me","action":"form"},"button2":{"label":"Call","action":"call"}},
        {"id":"f","type":"features","heading":"What we do","items":[{"title":"Roofs","text":"All kinds"}]},
        {"id":"p","type":"pricing","heading":"Options","plans":[{"name":"Gold","price":"$99","period":"a month","features":["One","Two"],
         "button":{"label":"See it","action":"link","url":"example.com/gold"}}]},
        {"id":"q","type":"faq","heading":"Questions","items":[{"q":"Why?","a":"Because."}]},
        {"id":"t","type":"testimonials","heading":"Kind words","items":[{"quote":"Great","name":"Ann"}]},
        {"id":"m","type":"form","heading":"Say hi","button_label":"Send it","ask_phone":true,
         "fields":[{"label":"Move date","kind":"date","required":true},{"label":"Size","kind":"select","options":["S","L"]}]},
        {"id":"c","type":"cta","heading":"Ready?","button":{"label":"Win a trip","action":"reward","url":"https://app.incentiveswift.com/play/trip"}}
    ])
}

#[test]
fn all_seven_blocks_render_with_their_own_words() {
    let doc = parse(every_block()).unwrap();
    assert_eq!(doc.problems(), Vec::<String>::new());
    let h = live(&doc);
    for want in [
        "Big &lt;b&gt;news&lt;/b&gt;",
        "<h3>Roofs</h3>",
        "$99",
        "https://example.com/gold",
        "<summary>Why?</summary>",
        "<blockquote>Great</blockquote>",
        "data-k=\"Move date\"",
        "<option>L</option>",
        "href=\"tel:3055550100\"",
        "https://app.incentiveswift.com/play/trip",
        "data-slug=\"x\"",
        "Acme &amp; Sons",
        "<!--ga-->",
        "name=\"viewport\"",
    ] {
        assert!(h.contains(want), "missing {want}");
    }
    assert!(
        !h.contains("<b>news"),
        "a visitor's page must never carry raw markup from a field"
    );
    assert!(!h.contains("noindex"));
}

#[test]
fn search_and_share_tags() {
    let mut doc = parse(every_block()).unwrap();
    doc.seo = Seo {
        title: "Roofs in Miami".into(),
        description: "Fast \"quotes\"".into(),
        og_image: "/api/v1/public/block-image/1".into(),
        noindex: false,
    };
    let h = live(&doc);
    assert!(h.contains("<title>Roofs in Miami</title>"));
    assert!(h.contains("content=\"Fast &quot;quotes&quot;\""));
    assert!(h.contains(
        "property=\"og:image\" content=\"https://app.example/api/v1/public/block-image/1\""
    ));
    assert!(h.contains("rel=\"canonical\" href=\"https://acme.com/funnel/x\""));
    doc.seo.noindex = true;
    assert!(live(&doc).contains("name=\"robots\" content=\"noindex,nofollow\""));
}

#[test]
fn unsafe_addresses_and_bad_colours_are_refused() {
    for url in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "data:text/html,x",
        "//evil.test",
        "not a link",
    ] {
        let r = parse(json!([{"type":"cta","button":{"label":"x","action":"link","url":url}}]));
        assert!(r.is_err(), "{url} was accepted");
    }
    assert!(parse(json!([{"type":"hero","image":"javascript:x"}])).is_err());
    assert!(parse(json!([{"type":"hero","background":"red;}body{display:none"}])).is_err());
    assert!(parse(json!([{"type":"video"}])).is_err());
    let d = parse(json!([{"type":"hero","image":"http://img.test/a.png","background":"#abc"}]))
        .unwrap();
    assert_eq!(d.blocks[0].background, "#aabbcc");
    assert!(live(&d).contains("https://img.test/a.png"));
}

#[test]
fn the_bot_trap_cannot_be_used_as_a_question() {
    let e = parse(json!([{"type":"form","fields":[{"label":"Website"}]}])).unwrap_err();
    assert!(e.contains("Word that question differently"), "{e}");
}

#[test]
fn unfinished_pages_say_what_is_missing() {
    let p = |b| parse(b).unwrap().problems().join(" ");
    assert!(p(json!([])).contains("Add at least one block"));
    assert!(
        p(json!([{"type":"cta","button":{"label":"Go","action":"form"}}])).contains("has no form")
    );
    assert!(
        p(json!([{"type":"cta","button":{"label":"Go","action":"reward"}}]))
            .contains("pick the reward campaign")
    );
    assert!(
        p(json!([{"type":"pricing","plans":[{"name":"A","price":"[Your price]"}]}]))
            .contains("[Your price]")
    );
    assert!(p(json!([{"type":"form"},{"type":"form"}])).contains("one form"));
    // Hidden blocks don't count, and an unfinished button is never drawn.
    assert_eq!(
        p(
            json!([{"type":"hero","heading":"Hi"},{"type":"pricing","hidden":true,"plans":[{"price":"[Your price]"}]}])
        ),
        ""
    );
    let d = parse(
        json!([{"type":"cta","heading":"H","button":{"label":"Lost button","action":"link"}}]),
    )
    .unwrap();
    assert!(!live(&d).contains("Lost button"));
}

#[test]
fn a_paused_page_keeps_its_words_and_loses_its_form() {
    let doc = parse(every_block()).unwrap();
    let h = html(
        &doc,
        Mode::Live {
            slug: "x",
            paused: true,
        },
    );
    assert!(h.contains("no longer accepting responses") && !h.contains("id=\"lp-form\" "));
}

#[test]
fn an_empty_testimonial_never_reaches_visitors() {
    let doc = parse(json!([{"type":"hero","heading":"Hi"},{"type":"testimonials","heading":"What customers say","items":[{}]}])).unwrap();
    assert!(!live(&doc).contains("What customers say"));
    assert!(html(&doc, Mode::Preview).contains("Add a real customer"));
}

#[test]
fn a_demo_is_marked_hidden_from_search_and_sends_nothing() {
    let doc = parse(every_block()).unwrap();
    let h = html(
        &doc,
        Mode::Demo {
            business: "Joe's <Pool>",
        },
    );
    assert!(h.contains("Demo prepared for Joe&#39;s &lt;Pool&gt;"));
    assert!(h.contains("noindex,nofollow"));
    assert!(h.contains(" data-demo"));
    assert!(!h.contains(" data-slug=\"") && !h.contains("<!--ga-->"));
}

#[test]
fn text_stays_readable_on_any_colour() {
    for p in [
        "#ffff00", "#ffffff", "#000000", "#7f7f7f", "#ff3300", "#1f4fd8", "#c0ffee",
    ] {
        for bg in ["#ffffff", "#000000", "#808080", p] {
            let css = palette::section(bg, "#777777", p, "#f2b705");
            let var = |k: &str| {
                let k = format!("--{k}:");
                let i = css.find(&k).unwrap() + k.len();
                css[i..i + 7].to_string()
            };
            for (fg, ground) in [
                ("ink", "bg"),
                ("muted", "bg"),
                ("p", "bg"),
                ("card-muted", "card"),
                ("btn-ink", "btn"),
            ] {
                let c = palette::contrast(&var(fg), &var(ground));
                assert!(c >= 4.4, "{fg} on {ground} is {c:.2} for main {p} on {bg}");
            }
        }
    }
}

#[test]
fn every_business_type_has_three_starters_that_open_clean() {
    let types = starters::verticals();
    assert_eq!(
        types.len(),
        14,
        "verticals.json could not be read, or a business type is missing"
    );
    let all = starters::all();
    assert_eq!(all.len(), types.len() * 3);
    let mut keys = std::collections::HashSet::new();
    for s in all {
        assert!(keys.insert(s.key.clone()), "duplicate {}", s.key);
        let mut doc = PageDoc::parse(&json!(s.doc)).unwrap_or_else(|e| panic!("{}: {e}", s.key));
        doc.personalise(&Personal {
            name: "Acme".into(),
            city: "Miami".into(),
            ..Default::default()
        });
        let h = live(&doc);
        assert!(
            !h.contains("{business}") && !h.contains("{in_city}"),
            "{}",
            s.key
        );
        assert!(h.contains("Acme"), "{}", s.key);
        // Only the packages page waits for the owner: its prices are placeholders on purpose.
        let p = doc.problems();
        assert_eq!(
            p.is_empty(),
            !s.key.ends_with("/packages"),
            "{}: {p:?}",
            s.key
        );
        doc.drop_unfinished();
        assert!(doc.problems().is_empty(), "{}", s.key);
        assert!(!live(&doc).contains("[Your"), "{}", s.key);
    }
}

#[test]
fn a_business_gets_its_own_services_and_colours() {
    let mut doc = starters::all()
        .into_iter()
        .find(|s| s.key == "pool-service/website")
        .unwrap()
        .doc;
    doc.personalise(&Personal {
        name: "Blue Pools".into(),
        primary: "#0055aa".into(),
        services: vec!["Weekly cleaning".into(), "Leak detection".into()],
        ..Default::default()
    });
    let h = live(&doc);
    assert!(h.contains("Leak detection") && h.contains("Skimmed, brushed and vacuumed."));
    assert!(!h.contains("Green pool recovery"));
    assert_eq!(doc.theme.primary, "#0055aa");
    assert!(
        !h.contains("in Miami") && !h.contains(" in ,"),
        "no city means no dangling words"
    );
}
