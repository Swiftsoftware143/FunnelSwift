//! Writes the working HTML gallery: every template, every theme, phone width, plus your own
//! cards rebuilt on the new layout. Every card in it is rendered by this crate, so what you
//! see is what the code ships.
//!
//!     cargo run --example gallery -- gallery.html

use kinetic_cards::catalog::{self, CardType};
use kinetic_cards::model::*;
use kinetic_cards::render::{self, esc, Assets, LinkedCard, RenderOptions};
use kinetic_cards::theme::ThemeId;
use kinetic_cards::validate::{self, CardSummary, Ctx};

fn opts() -> RenderOptions {
    RenderOptions {
        assets: Assets::None,
        privacy_url: Some("#privacy".into()),
        terms_url: Some("#terms".into()),
        claim_url: Some("#claim".into()),
        vcard_url: "#save-contact".into(),
        lead_url: "#lead".into(),
        ics_url: "#add-to-calendar".into(),
        // Stand-in for the IncentiveSwift campaign page the live card links to.
        rewards: [("sample_campaign".to_string(), "#incentiveswift-campaign".to_string())].into_iter().collect(),
        ..RenderOptions::default()
    }
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for ch in bytes.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

fn embed_of(c: &CardContent) -> String {
    let o = RenderOptions { assets: Assets::Inline, embed: true, ..opts() };
    render::render_page(c, &o)
}

fn h(name: &str) -> Header {
    Header { name: name.into(), ..Default::default() }
}
fn act(label: &str, kind: ActionKind, value: Option<&str>) -> Action {
    Action { label: label.into(), kind, value: value.map(Into::into), open: None, schedule: None, utm: None }
}
fn link(title: &str, url: &str, desc: Option<&str>) -> LinkRow {
    LinkRow { title: title.into(), url: url.into(), card: None, open: None, description: desc.map(Into::into), icon: None, featured: false, schedule: None, utm: None }
}
fn ct(kind: ContactKind, v: &str) -> Contact {
    Contact { kind, value: v.into(), label: None }
}

struct Mine {
    label: &'static str,
    fixed: &'static [&'static str],
    content: CardContent,
    cards: Vec<(String, LinkedCard)>,
    /// Cards opened as pop-ups inside the gallery (key, full HTML).
    embeds: Vec<(&'static str, String)>,
}

fn check(c: CardContent, own: Vec<CardSummary>) -> CardContent {
    let ctx = Ctx { own_cards: Some(own), ..Ctx::default() };
    match validate::validate(c, &ctx) {
        Ok(ok) => ok.content,
        Err(e) => panic!("gallery card refused: {e:?}"),
    }
}

fn my_cards() -> Vec<Mine> {
    let callback = LeadForm {
        title: "Get a call back".into(),
        intro: Some("Leave your number, I'll call you back.".into()),
        button: Some("Call me back".into()),
        fields: FormFields { name: true, email: false, phone: true, ..Default::default() },
        consent: None,
        success: Some("Thanks. I'll call you back soon.".into()),
        thank_you: None,
    };
    let mut out = Vec::new();

    // ZaarHub /david
    let mut z = CardContent { template: "starter_biz_card".into(), theme: Some(ThemeId::Ocean), brand_color: Some("#1a7f99".into()), save_contact: true, ..Default::default() };
    z.header = Header {
        title: Some("Account Manager / Founder".into()),
        org: Some("ZaarHub".into()),
        about: Some("Let's get your business in front of your city. I look after the city newsletters and the business directory. Claim your listing, or see the sponsorship options city by city.".into()),
        ..h("David J Giraudy")
    };
    z.primary = Some(act("Get a call back", ActionKind::Form, None));
    z.contacts = vec![ct(ContactKind::Call, "+14075836225"), ct(ContactKind::Text, "+14075836225"), ct(ContactKind::Email, "support@zaarhub.com"), ct(ContactKind::Website, "zaarhub.com")];
    z.links = vec![link("Business Directory", "zaarhub.com/directory", None), link("City Newsletters", "zaarhub.com/newsletters", None), link("Sponsor Options", "zaarhub.com/sponsors", None)];
    z.form = Some(callback);
    out.push(Mine {
        label: "ZaarHub business card",
        fixed: &[
            "Starts at the top: no empty third of the screen.",
            "\"Get A Call Back\" shows once, as the main button.",
            "\"LEAVE YOUR NUMBER...\" is now the form's intro, not a fake button.",
            "Name, title and intro sit together in the header, not in three boxes.",
            "Every row and button is the same width and height.",
        ],
        content: check(z, vec![]),
        cards: vec![],
        embeds: vec![],
    });

    // SwiftSoftware /david with the Get in touch form
    let mut s = CardContent { template: "starter_biz_card".into(), theme: Some(ThemeId::Midnight), brand_color: Some("#2563eb".into()), save_contact: true, ..Default::default() };
    s.header = Header { org: Some("SwiftSoftware".into()), ..h("David Giraudy") };
    s.primary = Some(act("Get in touch", ActionKind::Form, None));
    s.links = vec![link("Read the menu page", "swiftsoftware.net/menu", None), link("Partner offer", "swiftsoftware.net/partners", None)];
    s.form = Some(LeadForm {
        title: "Get in touch".into(),
        intro: None,
        button: Some("Send".into()),
        fields: FormFields { name: true, email: true, phone: true, ..Default::default() },
        consent: None,
        success: None,
        thank_you: None,
    });
    out.push(Mine {
        label: "SwiftSoftware card + Get in touch form",
        fixed: &[
            "Tap Get in touch: the consent text now wraps next to the checkbox, not one letter per line.",
            "Links are full-width rows like every other card, not narrow pills.",
            "Save contact is the same width as the other buttons.",
        ],
        content: check(s, vec![]),
        cards: vec![],
        embeds: vec![],
    });

    // FunnelSwift card
    let mut f = CardContent { template: "biz_micro_saas".into(), theme: Some(ThemeId::Midnight), brand_color: Some("#5b5ff0".into()), save_contact: true, ..Default::default() };
    f.header = Header {
        tagline: Some("Lead capture + bio links, by SwiftSoftware".into()),
        about: Some("Two software in one: lead capture forms and Linktree-style bio links with digital cards. Every lead, online or offline, in one place.".into()),
        ..h("FunnelSwift")
    };
    f.primary = Some(act("Start free", ActionKind::Link, Some("funnelswift.net")));
    f.secondary = vec![act("Ask a question", ActionKind::Form, None)];
    f.contacts = vec![ct(ContactKind::Email, "support@funnelswift.net"), ct(ContactKind::Website, "funnelswift.net/home")];
    f.blocks = vec![Block::Features(Features {
        title: Some("What it does".into()),
        items: vec![
            Feature { title: "Lead capture & forms".into(), body: Some("Web-to-lead forms, manual entry and embeddable capture snippets, with custom fields and auto-tagging.".into()), icon: Some(Icon::Sparkle) },
            Feature { title: "Bio links & digital cards".into(), body: Some("A bio link and a digital business card, plus offline capture by card scan, NFC or QR.".into()), icon: Some(Icon::Link) },
            Feature { title: "Every lead in one place".into(), body: Some("Smart tagging, analytics, a team inbox, webhooks and an API to push every lead to your CRM.".into()), icon: Some(Icon::Chart) },
        ],
    })];
    f.links = vec![
        link("See all features", "funnelswift.net/features", Some("Everything FunnelSwift does")),
        link("Try a kinetic card", "funnelswift.net/try", Some("Make your own card in a minute")),
        link("Mobile app", "funnelswift.net/app", Some("Capture leads offline, sync when back online")),
        link("User guide", "funnelswift.net/guide", None),
    ];
    f.form = Some(LeadForm { title: "Ask a question".into(), intro: None, button: Some("Send".into()), fields: FormFields { message: true, ..Default::default() }, consent: None, success: None, thank_you: None });
    out.push(Mine {
        label: "FunnelSwift card",
        fixed: &[
            "Start free and Ask a question are the same size, together under the header.",
            "The three \"What it does\" boxes are one list, readable on a phone.",
            "One brand colour drives every button.",
        ],
        content: check(f, vec![]),
        cards: vec![],
        embeds: vec![],
    });

    // SwiftSoftware bio link
    let mut b = CardContent { template: "starter_bio_link".into(), theme: Some(ThemeId::Rose), brand_color: Some("#c1121f".into()), ..Default::default() };
    b.header = Header { tagline: Some("Custom software and SaaS engineering. Built, deployed and operated in-house.".into()), ..h("SwiftSoftware") };
    b.links = vec![
        LinkRow { featured: true, ..link("SwiftSoftware", "swiftsoftware.net", Some("Our main site: custom software and SaaS engineering")) },
        link("FunnelSwift", "funnelswift.net", Some("Mini landing pages, bio links and offline lead capture")),
        link("CoreSwift CRM", "coreswiftcrm.com", Some("A CRM with email and pipeline tracking, without the bloat")),
        link("WorkflowSwift", "workflowswift.com", Some("Automate repeat tasks so nothing falls through the cracks")),
        link("MissedCall Respondr", "missedcallrespondr.com", Some("Follow up missed callers before they call someone else")),
        link("IncentiveSwift", "incentiveswift.com", Some("Repeat visits and referrals with reward campaigns")),
    ];
    out.push(Mine {
        label: "SwiftSoftware bio link",
        fixed: &["The list starts under the name, not halfway down.", "The powered-by badge sits at the bottom, not over the content."],
        content: check(b, vec![]),
        cards: vec![],
        embeds: vec![],
    });

    // Card links demo: a bio link opening the RSVP and pitch cards as pop-ups.
    let rsvp = catalog::template("rsvp_event").unwrap().sample.clone();
    let pitch = catalog::template("pitch_submission").unwrap().sample.clone();
    let mut d = catalog::template("bio_creator").unwrap().sample.clone();
    d.links.iter_mut().for_each(|l| l.featured = false);
    d.links.insert(0, LinkRow { title: "RSVP: Founders Mixer".into(), url: String::new(), card: Some("c_rsvp".into()), open: Some(OpenMode::Popup), description: Some("Mar 12, Orlando. Opens the RSVP card".into()), icon: Some(Icon::Ticket), featured: true, schedule: None, utm: None });
    d.links.insert(1, LinkRow { title: "Pitch at Pitch Night".into(), url: String::new(), card: Some("c_pitch".into()), open: Some(OpenMode::Popup), description: Some("Opens the presenter form".into()), icon: Some(Icon::Mic), featured: false, schedule: None, utm: None });
    d.links.insert(2, LinkRow { title: "Claim 20% off".into(), url: String::new(), card: Some("c_offer".into()), open: Some(OpenMode::Popup), description: Some("Opens the offer card".into()), icon: Some(Icon::Gift), featured: false, schedule: None, utm: None });
    d.links.insert(3, LinkRow { title: "How did we do?".into(), url: String::new(), card: Some("c_review".into()), open: Some(OpenMode::Popup), description: Some("Opens the review card".into()), icon: Some(Icon::Star), featured: false, schedule: None, utm: None });
    let offer = catalog::template("offer_claim").unwrap().sample.clone();
    let review = catalog::template("review_request").unwrap().sample.clone();
    let own = vec![
        CardSummary { id: "c_rsvp".into(), slug: "mixer".into(), name: "RSVP".into(), links_to: vec![] },
        CardSummary { id: "c_pitch".into(), slug: "pitch".into(), name: "Pitch".into(), links_to: vec![] },
        CardSummary { id: "c_offer".into(), slug: "offer".into(), name: "Offer".into(), links_to: vec![] },
        CardSummary { id: "c_review".into(), slug: "review".into(), name: "Review".into(), links_to: vec![] },
    ];
    let d = check(d, own);
    out.push(Mine {
        label: "New: a bio link that opens other cards",
        fixed: &[
            "Tap \"RSVP: Founders Mixer\": the RSVP card opens as a pop-up over the bio link.",
            "Tap \"Pitch at Pitch Night\", \"Claim 20% off\" or \"How did we do?\": each card opens the same way.",
            "Inside \"Claim 20% off\", Claim my reward links out to the IncentiveSwift campaign. People fill in one form, there.",
            "Any button or link row can do this, on any card in the same account.",
        ],
        content: d,
        embeds: vec![("rsvp", embed_of(&rsvp)), ("pitch", embed_of(&pitch)), ("offer", embed_of(&offer)), ("review", embed_of(&review))],
        cards: vec![
            ("c_rsvp".into(), LinkedCard { url: "#mixer".into(), embed_url: "gallery:rsvp".into() }),
            ("c_pitch".into(), LinkedCard { url: "#pitch".into(), embed_url: "gallery:pitch".into() }),
            ("c_offer".into(), LinkedCard { url: "#offer".into(), embed_url: "gallery:offer".into() }),
            ("c_review".into(), LinkedCard { url: "#review".into(), embed_url: "gallery:review".into() }),
        ],
    });
    out
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "gallery.html".into());
    let css = render::stylesheet();
    let js = render::JS;

    let mut cards_html = String::new();
    let mut idx = 0;
    let mut frame = |html: String, title: &str, sub: &str, notes: &[&str], themed: bool| -> String {
        idx += 1;
        let mut s = format!(
            "<figure class=\"g-card\"><div class=\"g-phone\"><iframe data-src=\"t{idx}\" title=\"{}\"{}></iframe></div><figcaption><b>{}</b><span>{}</span>",
            esc(title),
            if themed { " data-themed" } else { "" },
            esc(title),
            esc(sub)
        );
        if !notes.is_empty() {
            s.push_str("<ul>");
            for n in notes {
                s.push_str(&format!("<li>{}</li>", esc(n)));
            }
            s.push_str("</ul>");
        }
        s.push_str("</figcaption></figure>\n");
        s.push_str(&format!("<script type=\"text/plain\" id=\"t{idx}\">{}</script>\n", html.replace("</script", "<\\/script")));
        s
    };

    let mut mine = String::new();
    let mut embeds = String::new();
    for m in my_cards() {
        for (k, html) in &m.embeds {
            embeds.push_str(&format!("<script type=\"text/plain\" id=\"e-{k}\">{}</script>\n", html.replace("</script", "<\\/script")));
        }
        let mut o = opts();
        o.cards = m.cards.into_iter().collect();
        let html = render::render_page(&m.content, &o);
        mine.push_str(&frame(html, m.label, &format!("template {}", m.content.template), m.fixed, false));
    }
    cards_html.push_str(&format!("<section class=\"g-sec\" data-tab=\"mine\" hidden><h2>Your cards on the new layout</h2><p class=\"g-note\">Your content from the screenshots, on the locked template. Link addresses are stand-ins.</p><div class=\"g-grid\">{mine}</div></section>\n"));

    // Editor with live preview: the preview is drawn by the crate itself, compiled to
    // WebAssembly (assets/kinetic-preview.wasm), so it shows exactly what the editor holds.
    let zaar = my_cards().into_iter().next().unwrap().content;
    let mut blank = zaar.clone();
    blank.primary = None;
    blank.secondary.clear();
    blank.contacts.clear();
    blank.links.clear();
    blank.socials.clear();
    blank.blocks.clear();
    blank.form = None;
    blank.section_order.clear();
    let ed_data = serde_json::json!({
        "start": { "blank": blank, "zaar": zaar },
        "cards": [{ "id": "c_rsvp", "name": "RSVP: Founders Mixer" }, { "id": "c_review", "name": "Review request" }, { "id": "c_offer", "name": "Offer: 20% off" }],
        "campaign_ids": ["sample_campaign", "spring_wheel"],
        "inc_on": { "connected": true, "campaigns": [{ "id": "sample_campaign", "name": "Free first month listing" }, { "id": "spring_wheel", "name": "Spring spin the wheel" }], "integration_center_url": "#integration-center" },
        "inc_off": { "connected": false, "message": validate::CONNECT_INCENTIVE, "integration_center_url": "#integration-center", "signup_url": "#incentiveswift-signup" },
        "themes": ThemeId::ALL.iter().map(|t| serde_json::json!({ "id": t.as_str(), "label": t.tokens().label, "premium": t.is_premium() })).collect::<Vec<_>>(),
        "color_fields": Colors::FIELDS.iter().map(|f| serde_json::json!({ "key": f, "label": Colors::label(f) })).collect::<Vec<_>>(),
        "typefaces": Typeface::ALL.iter().map(|t| serde_json::json!({ "id": serde_json::to_value(t).unwrap(), "label": t.label() })).collect::<Vec<_>>(),
        "origin": "https://funnelswift.net/k/",
        "slug": "david",
        "taken": ["zaarhub", "swiftsoftware", "admin"],
        "default_privacy": kinetic_cards::legal::default_privacy("ZaarHub", ""),
        "default_terms": kinetic_cards::legal::default_terms("ZaarHub"),
    });
    let wasm_b64 = b64(render::PREVIEW_WASM);
    cards_html.push_str(&format!(
        r#"<section class="g-sec" data-tab="editor"><h2>Editor with live preview</h2>
<p class="g-note">What you add, edit, move, type or colour shows on the phone straight away. The phone is drawn by the add-on's own Rust code, so it's what the live card will look like. Tap the name of any row to edit it.</p>
<div class="g-ed-bar"><button class="g-mini" id="ed-undo" disabled>Undo</button><button class="g-mini" id="ed-redo" disabled>Redo</button><span id="ed-saved" class="g-saved">Draft saved</span><button class="g-pub" id="ed-publish">Publish</button></div>
<div class="g-ed-switch"><button class="g-theme is-on" data-pane="edit">Edit</button><button class="g-theme" data-pane="preview">Preview</button></div>
<div class="g-ed" data-pane-now="edit">
<div class="g-ed-side">
<div class="g-row g-ed-start"><span class="g-label">Start from</span><button class="g-theme is-on" data-start="blank">Your name only</button><button class="g-theme" data-start="zaar">Your full ZaarHub card</button></div>
<details class="g-box" open><summary>Photo, logo and cover</summary>
<div class="g-pics"><label class="g-pic"><span>Photo</span><input type="file" accept="image/*" data-pic="avatar"></label><label class="g-pic"><span>Logo</span><input type="file" accept="image/*" data-pic="logo"></label><label class="g-pic"><span>Cover (optional)</span><input type="file" accept="image/*" data-pic="cover"></label></div>
<div class="g-row" id="ed-pic-clear"></div>
<div id="ed-crop"></div>
</details>
<div id="ed-list"></div>
<div id="ed-pick"></div>
<details class="g-box"><summary>Fonts and buttons</summary>
<label class="g-field"><span>Font</span><select id="ed-font"><option value="">Theme's own</option></select></label>
<p class="g-label">Button shape</p><div class="g-row" id="ed-shape"><button class="g-theme is-on" data-shape="">Theme's own</button><button class="g-theme" data-shape="rounded">Rounded</button><button class="g-theme" data-shape="pill">Pill</button><button class="g-theme" data-shape="square">Square</button></div>
</details>
<details class="g-box"><summary>Colours</summary>
<label class="g-field"><span>Theme to start from</span><select id="ed-theme"></select></label>
<div id="ed-colors" class="g-colors"></div>
<div id="ed-warn"></div>
</details>
<details class="g-box"><summary>UTM tags for links</summary>
<p class="g-note">Added to every web link on the card (buttons and link rows), unless a link has its own tag. Phone, text, email and map links stay as they are.</p>
<div class="g-utm" id="ed-utm"></div>
</details>
<details class="g-box"><summary>Link preview</summary>
<p class="g-note">What people see when the link is sent in a text or posted.</p>
<label class="g-field"><span>Title</span><input class="g-in" id="ed-share-title" maxlength="70"></label>
<label class="g-field"><span>Description</span><input class="g-in" id="ed-share-desc" maxlength="200"></label>
<label class="g-pic"><span>Preview picture (1200 x 630)</span><input type="file" accept="image/*" data-pic="share"></label>
<div class="g-og" id="ed-og"></div>
</details>
<details class="g-box" open><summary>Share: link, QR code, copy</summary>
<label class="g-field"><span>Link name</span><span class="g-slug"><span id="ed-origin"></span><input class="g-in" id="ed-slug" maxlength="40" spellcheck="false" autocapitalize="off"></span></label>
<p id="ed-slug-msg" class="g-note"></p>
<p class="g-label">UTM tags on this link and its QR code</p>
<div class="g-utm" id="ed-share-utm"></div>
<p class="g-final" id="ed-share-url"></p>
<div class="g-qr" id="ed-qr"></div>
<p class="g-note">The app saves the QR code as a file. This page can't save files, so it shows it here.</p>
<div class="g-row"><button class="g-mini" id="ed-dup">Duplicate card</button></div>
</details>
<details class="g-box"><summary>Age check</summary>
<div class="g-row" id="ed-age"><button class="g-theme is-on" data-age="">Off</button><button class="g-theme" data-age="18">18 and over</button><button class="g-theme" data-age="21">21 and over</button></div>
<label class="g-check"><input type="checkbox" id="ed-age-show"> Show the age screen on the phone</label>
<p class="g-note">Visitors tap Yes or No; nothing about their age is kept. A tap-to-confirm screen may not be enough for some products or places. You're responsible for the rules that apply to what you offer.</p>
</details>
<details class="g-box"><summary>Privacy Policy and Terms</summary>
<p class="g-note">Written once for your account and used on all your cards. They open as a pop-up from the card's footer, not as pages of their own. Start from the default and change what you need.</p>
<label class="g-field"><span>Privacy Policy</span><textarea class="g-in g-area" id="ed-privacy" rows="6"></textarea></label>
<label class="g-field"><span>Terms of Service</span><textarea class="g-in g-area" id="ed-terms" rows="6"></textarea></label>
<p class="g-note">A line starting with # is a heading, - is a list item, and a blank line starts a new paragraph. The defaults are a starting point, not legal advice.</p>
</details>
<details class="g-box"><summary>Claim reward: IncentiveSwift connection</summary><div class="g-row"><button class="g-theme is-on" data-ed-conn="1">Connected</button><button class="g-theme" data-ed-conn="0">Not connected yet</button></div></details>
<details class="g-box"><summary>Saved on the card as</summary><pre id="ed-order" class="g-pre"></pre></details>
</div>
<div class="g-ed-prev"><div class="g-phone"><iframe id="ed-frame" title="Live preview"></iframe></div><p class="g-note g-center">Tap buttons on the phone: the editor counts the taps, like the live card does.</p><p id="ed-status" class="g-note g-center"></p></div>
</div>
<div id="ed-toast" class="g-toast" role="status" hidden></div>
<script type="text/plain" id="kc-wasm">{wasm}</script><script type="application/json" id="ed-data">{data}</script></section>
"#,
        wasm = wasm_b64,
        data = ed_data.to_string().replace("</", "<\\/"),
    ));

    // One card in all eight themes, to compare the depth.
    let zaar = my_cards().into_iter().next().unwrap().content;
    let mut themed = String::new();
    for t in ThemeId::ALL {
        let mut c = zaar.clone();
        c.theme = Some(t);
        let html = render::render_page(&c, &opts());
        themed.push_str(&frame(html, t.tokens().label, if t.is_premium() { "premium theme" } else { "free theme" }, &[], false));
    }
    cards_html.push_str(&format!("<section class=\"g-sec\" data-tab=\"themes\" hidden><h2>One card, all 8 themes</h2><p class=\"g-note\">Your ZaarHub card. Soft gradients, a light grain, see-through panels and a glowing main button on every theme. Text contrast passes on each one.</p><div class=\"g-grid\">{themed}</div></section>\n"));

    let mut tabs = String::from("<button class=\"g-tab is-on\" data-tab=\"editor\">Editor <em>new</em></button><button class=\"g-tab\" data-tab=\"mine\">Your cards</button><button class=\"g-tab\" data-tab=\"themes\">All 8 themes</button>");
    for ty in CardType::ALL {
        let list: Vec<_> = catalog::templates_of(ty).collect();
        let key = format!("{ty:?}");
        tabs.push_str(&format!("<button class=\"g-tab\" data-tab=\"{key}\">{} <small>{}</small>{}</button>", ty.label(), list.len(), if ty.is_main() { "" } else { " <em>new</em>" }));
        let mut sec = String::new();
        for t in list {
            let mut o = opts();
            if t.id == "book_call" {
                // Stand-in times; the live card gets them from CoreSwift.
                o.booking = Some(render::BookingView {
                    url: "#calendar".into(),
                    slots: ["Tue, Jan 5 · 10:00 AM", "Tue, Jan 5 · 2:30 PM", "Wed, Jan 6 · 9:00 AM"]
                        .iter()
                        .map(|l| render::BookingSlot { label: l.to_string(), url: "#calendar".into() })
                        .collect(),
                });
            }
            let html = render::render_page(&t.sample, &o);
            sec.push_str(&frame(html, &t.name, &format!("{} · {}", t.id, t.summary), &[], true));
        }
        cards_html.push_str(&format!("<section class=\"g-sec\" data-tab=\"{key}\" hidden><h2>{}</h2><div class=\"g-grid\">{sec}</div></section>\n", ty.label()));
    }

    let mut themes = String::from("<button class=\"g-theme is-on\" data-theme=\"\">Template default</button>");
    for t in ThemeId::ALL {
        let tok = t.tokens();
        themes.push_str(&format!(
            "<button class=\"g-theme\" data-theme=\"{}\"><i class=\"g-sw\" data-bg=\"{}\" data-ac=\"{}\"></i>{}{}</button>",
            t.as_str(),
            tok.bg_top,
            tok.accent,
            tok.label,
            if t.is_premium() { " <small>premium</small>" } else { "" }
        ));
    }

    let page = format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Kinetic cards: locked templates</title>
<meta name="claude:search" content="A gallery of digital business cards, bio link pages, micro pages and RSVP forms shown inside phone frames. Pick a card type and one of eight themes to see every template on the same locked layout. Buttons, forms and pop-ups can be tapped. Similar to a template picker or design system preview.">
<style>
:root {{ color-scheme: light dark; --g-bg: #f4f5f8; --g-fg: #111827; --g-mute: #5b6475; --g-line: #dfe3ea; --g-card: #fff; }}
@media (prefers-color-scheme: dark) {{ :root:not([data-theme=light]) {{ --g-bg: #0d0f14; --g-fg: #eef0f5; --g-mute: #9aa3b5; --g-line: #262b36; --g-card: #151821; }} }}
:root[data-theme=dark] {{ color-scheme: dark; --g-bg: #0d0f14; --g-fg: #eef0f5; --g-mute: #9aa3b5; --g-line: #262b36; --g-card: #151821; }}
:root[data-theme=light] {{ color-scheme: light; }}
* {{ box-sizing: border-box; }}
body {{ margin: 0; font: 15px/1.5 ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; background: var(--g-bg); color: var(--g-fg); }}
header.g-top {{ position: static; z-index: 5; background: var(--g-bg); border-bottom: 1px solid var(--g-line); padding: 14px 20px 8px; }}
h1 {{ margin: 0 0 4px; font-size: 20px; }}
.g-lead {{ margin: 0 0 10px; color: var(--g-mute); max-width: 80ch; }}
.g-row {{ display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 8px; }}
.g-tab, .g-theme {{ font: inherit; font-size: 14px; padding: 6px 12px; border-radius: 999px; border: 1px solid var(--g-line); background: var(--g-card); color: inherit; cursor: pointer; display: inline-flex; align-items: center; gap: 6px; }}
.g-tab.is-on, .g-theme.is-on {{ border-color: currentColor; font-weight: 600; }}
.g-tab small, .g-theme small {{ color: var(--g-mute); font-weight: 400; }}
.g-tab em {{ font-style: normal; font-size: 11px; padding: 1px 6px; border-radius: 999px; background: #22c55e; color: #052e16; }}
.g-sw {{ width: 14px; height: 14px; border-radius: 50%; display: inline-block; border: 1px solid var(--g-line); }}
main {{ padding: 18px 20px 60px; }}
.g-sec h2 {{ margin: 6px 0 4px; font-size: 18px; }}
.g-note {{ margin: 0 0 14px; color: var(--g-mute); }}
.g-grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(min(330px, 100%), 1fr)); gap: 26px 22px; }}
.g-card {{ margin: 0; display: flex; flex-direction: column; gap: 10px; }}
.g-phone {{ width: 330px; height: 660px; border-radius: 34px; padding: 10px; background: #0b0b0f; box-shadow: 0 0 0 1px var(--g-line), 0 20px 40px -20px #0007; margin: 0 auto; overflow: hidden; }}
.g-phone iframe {{ width: 390px; height: 805px; border: 0; border-radius: 30px; transform: scale(.7949); transform-origin: 0 0; background: #000; }}
.g-card figcaption {{ display: flex; flex-direction: column; gap: 2px; max-width: 330px; margin: 0 auto; width: 100%; }}
.g-label {{ font-size: 13px; color: var(--g-mute); margin: 0 0 4px; }}
@media (max-width: 700px) {{
  header.g-top {{ position: static; padding: 12px 12px 6px; }}
  h1 {{ font-size: 18px; }}
  .g-lead {{ font-size: 14px; }}
  .g-row {{ flex-wrap: nowrap; overflow-x: auto; padding-bottom: 4px; scrollbar-width: none; margin-left: -12px; margin-right: -12px; padding-left: 12px; padding-right: 12px; }}
  .g-row::-webkit-scrollbar {{ display: none; }}
  .g-tab, .g-theme {{ flex: none; }}
  main {{ padding: 14px 12px 48px; }}
  .g-card figcaption {{ max-width: none; }}
}}
.g-card figcaption span {{ color: var(--g-mute); font-size: 13px; }}
.g-ed {{ display: grid; grid-template-columns: minmax(0, 480px) 350px; gap: 32px; align-items: start; justify-content: start; }}
.g-ed-side {{ display: flex; flex-direction: column; gap: 12px; min-width: 0; }}
.g-ed-prev {{ position: sticky; top: 12px; }}
.g-ed-prev .g-phone {{ margin: 0 auto; }}
.g-center {{ text-align: center; }}
.g-ed-switch {{ display: none; }}
.g-ed-start {{ align-items: center; }}
.g-ed-start .g-label {{ margin: 0 6px 0 0; }}
.g-box {{ border: 1px solid var(--g-line); border-radius: 12px; background: var(--g-card); padding: 10px 12px; }}
.g-box summary {{ cursor: pointer; font-weight: 600; min-height: 32px; display: flex; align-items: center; }}
.g-field {{ display: flex; flex-direction: column; gap: 4px; margin: 8px 0; font-size: 14px; color: var(--g-mute); }}
.g-field select {{ min-height: 44px; border-radius: 10px; border: 1px solid var(--g-line); background: var(--g-card); color: var(--g-fg); font: inherit; padding: 0 10px; }}
.g-colors {{ display: flex; flex-direction: column; gap: 6px; }}
.g-color {{ display: grid; grid-template-columns: minmax(0, 1fr) 44px 92px auto; gap: 6px; align-items: center; font-size: 14px; }}
.g-color input[type=color] {{ width: 44px; height: 36px; border: 1px solid var(--g-line); border-radius: 8px; padding: 2px; background: var(--g-card); }}
.g-hex {{ min-height: 36px; border-radius: 8px; border: 1px solid var(--g-line); background: var(--g-card); color: var(--g-fg); font: 14px ui-monospace, Menlo, Consolas, monospace; padding: 0 8px; width: 100%; }}
.g-color.is-set .g-color-name {{ font-weight: 700; }}
.g-mini {{ min-height: 32px; padding: 0 10px; border-radius: 999px; border: 1px solid var(--g-line); background: var(--g-card); color: inherit; font: inherit; font-size: 13px; cursor: pointer; }}
.g-warn {{ margin: 8px 0 0; padding: 8px 10px; border-radius: 10px; border: 1px solid #d97706; font-size: 14px; }}
.g-ed-err {{ margin: 0; padding: 10px 12px; border-radius: 12px; border: 1px solid #dc2626; font-size: 14px; }}
.g-toast {{ position: fixed; left: 50%; bottom: 18px; transform: translateX(-50%); z-index: 20; max-width: calc(100vw - 32px); padding: 10px 16px; border-radius: 12px; background: #111827; color: #fff; font-weight: 600; box-shadow: 0 10px 30px -10px #0008; }}
.g-pre {{ margin: 8px 0 0; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--g-line); background: var(--g-bg); font: 12px/1.4 ui-monospace, Menlo, Consolas, monospace; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 300px; overflow: auto; }}
.g-tip {{ display: none; }}
.g-ed-bar {{ display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 0 12px; }}
.g-saved {{ color: var(--g-mute); font-size: 14px; margin-right: auto; margin-left: 4px; }}
.g-pub {{ min-height: 44px; padding: 0 20px; border-radius: 999px; border: 0; background: #16a34a; color: #fff; font: inherit; font-weight: 700; cursor: pointer; }}
.g-pub:disabled {{ background: var(--g-line); color: var(--g-mute); cursor: default; }}
.g-mini:disabled {{ opacity: .45; cursor: default; }}
.g-in {{ min-height: 40px; border-radius: 8px; border: 1px solid var(--g-line); background: var(--g-card); color: var(--g-fg); font: inherit; font-size: 16px; padding: 6px 10px; width: 100%; }}
.g-area {{ min-height: 120px; font-size: 14px; line-height: 1.45; resize: vertical; }}
.g-check {{ display: flex; align-items: center; gap: 8px; min-height: 44px; font-size: 14px; }}
.g-check input {{ width: 20px; height: 20px; }}
.g-pics {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(130px, 1fr)); gap: 8px; margin: 8px 0; }}
.g-pic {{ display: flex; flex-direction: column; gap: 4px; font-size: 14px; color: var(--g-mute); }}
.g-pic input {{ font-size: 13px; max-width: 100%; }}
.g-utm {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 0 8px; }}
.g-slug {{ display: flex; align-items: center; gap: 4px; color: var(--g-fg); font: 14px ui-monospace, Menlo, Consolas, monospace; flex-wrap: wrap; }}
.g-slug .g-in {{ flex: 1; min-width: 120px; font-family: inherit; }}
.g-final {{ margin: 8px 0; font: 12px/1.4 ui-monospace, Menlo, Consolas, monospace; overflow-wrap: anywhere; }}
.g-qr {{ width: 180px; background: #fff; border-radius: 12px; padding: 6px; }}
.g-qr svg {{ display: block; width: 100%; height: auto; }}
.g-og {{ display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--g-line); border-radius: 12px; margin-top: 8px; max-width: 360px; }}
.g-og img {{ display: block; width: 100%; aspect-ratio: 1.905; object-fit: cover; }}
.g-og-text {{ display: flex; flex-direction: column; gap: 2px; padding: 8px 10px; font-size: 13px; }}
.g-og-text small {{ color: var(--g-mute); }}
#ed-list .ked-plus {{ min-height: 56px; background: #4f46e5; border: 0; color: #fff; font-size: 16px; }}
@media (max-width: 899px) {{
  .g-ed {{ grid-template-columns: minmax(0, 1fr); }}
  .g-ed-switch {{ display: flex; gap: 6px; position: sticky; top: 0; z-index: 6; background: var(--g-bg); padding: 8px 0; margin-bottom: 6px; }}
  .g-ed-switch .g-theme {{ flex: 1; justify-content: center; min-height: 44px; font-size: 16px; }}
  .g-ed[data-pane-now=edit] .g-ed-prev {{ display: none; }}
  .g-ed[data-pane-now=preview] .g-ed-side {{ display: none; }}
  .g-ed-prev {{ position: static; }}
}}
{editor_css}
.g-card ul {{ margin: 6px 0 0; padding-left: 18px; font-size: 13px; }}
</style>
</head>
<body>
<header class="g-top">
<h1>Kinetic cards on one locked layout</h1>
<p class="g-lead">Drawn by the Rust add-on itself at phone width. Same order on every card. Tap buttons, forms and pop-ups. Video and music players stay blank here and load on the live card.</p>
<p class="g-label">Card type</p>
<div class="g-row">{tabs}</div>
<p class="g-label">Theme</p>
<div class="g-row" id="g-themes">{themes}</div>
</header>
<main>
{cards_html}
</main>
{embeds}
<script type="text/plain" id="kc-css">{css}</script>
<script type="text/plain" id="kc-js">{js}</script>
<script>{editor_js}</script>
<script>{preview_js}</script>
<script>
(function () {{
  function size() {{
    document.querySelectorAll(".g-phone").forEach(function (p) {{
      var w = Math.min(330, p.parentElement.clientWidth || 330);
      var k = (w - 20) / 390;
      p.style.width = w + "px";
      p.style.height = Math.round(805 * k + 20) + "px";
      var f = p.querySelector("iframe");
      f.style.transform = "scale(" + k + ")";
    }});
  }}
  size();
  window.addEventListener("resize", size);
  var css = document.getElementById("kc-css").textContent;
  var js = document.getElementById("kc-js").textContent.split("<\\/script").join("</script");
  var theme = "";
  document.querySelectorAll(".g-sw").forEach(function (s) {{ s.style.background = "linear-gradient(135deg," + s.dataset.bg + " 50%," + s.dataset.ac + " 50%)"; }});
  function fill(f) {{
    if (f.dataset.done) return;
    var html = document.getElementById(f.dataset.src).textContent.split("<\\/script").join("</script");
    var stub = "<script>window.fetch=function(){{return Promise.resolve({{ok:true,json:function(){{return Promise.resolve({{ok:true,code:document.querySelector('[data-kc-code-box]')?'NEW20-7F3K':undefined}})}}}})}};<\/script>";
    html = html.replace("</head>", "<style>" + css + "</style></head>").replace("</body>", stub + "<script>" + js + "<\/script></body>");
    if (theme && f.hasAttribute("data-themed")) html = html.replace(/data-kc-theme="[a-z_]+"/, 'data-kc-theme="' + theme + '"');
    // Cards opened as pop-ups travel inside the card, so nothing reaches across frames.
    if (html.indexOf('data-kc-card="gallery:') !== -1) {{
      var packs = "";
      document.querySelectorAll('script[id^="e-"]').forEach(function (e) {{ packs += '<script type="text/plain" id="' + e.id + '">' + e.textContent + "<\/script>"; }});
      var hook = "<script>document.addEventListener('click',function(e){{var el=e.target.closest&&e.target.closest('[data-kc-card]');if(!el)return;var k=el.getAttribute('data-kc-card');if(k.indexOf('gallery:')!==0)return;var src=document.getElementById('e-'+k.slice(8));var sh=document.getElementById('kc-card-sheet');if(!src||!sh)return;e.preventDefault();e.stopPropagation();sh.querySelector('iframe').srcdoc=src.textContent.split('<\\\\/script').join('</'+'script').replace('</body>',STUB+'</body>');sh.showModal();}},true);<\/script>";
      html = html.replace("</body>", packs + "<script>var STUB=" + JSON.stringify(stub).split("</").join("<\\/") + ";<\/script>" + hook + "</body>");
    }}
    f.srcdoc = html;
    f.dataset.done = "1";
  }}
  var io = "IntersectionObserver" in window ? new IntersectionObserver(function (es) {{
    es.forEach(function (e) {{ if (e.isIntersecting) {{ fill(e.target); io.unobserve(e.target); }} }});
  }}, {{ rootMargin: "800px" }}) : null;
  function watch(scope) {{ scope.querySelectorAll("iframe[data-src]").forEach(function (f) {{ if (io) io.observe(f); else fill(f); }}); }}
  function startEditor() {{
    try {{ editor(); }}
    catch (err) {{
      var box = document.getElementById("ed-list");
      if (box) {{ box.innerHTML = ""; var p = document.createElement("p"); p.className = "g-ed-err"; p.textContent = "The editor couldn't start on this browser: " + (err && err.message ? err.message : err); box.appendChild(p); }}
    }}
  }}
  // Editor tab: live preview from the WebAssembly build of the crate.
  var ed = null;
  function editor() {{
    if (ed) return;
    ed = true;
    var $ = function (id) {{ return document.getElementById(id); }};
    var data = JSON.parse($("ed-data").textContent);
    var frame = $("ed-frame"), out = $("ed-order"), pick = $("ed-pick"), warnBox = $("ed-warn"), status = $("ed-status"), toastEl = $("ed-toast");
    var wrap = document.querySelector(".g-ed");
    var st = {{ content: JSON.parse(JSON.stringify(data.start.blank)), conn: true, scroll: 0, resolved: {{}}, taps: {{}}, published: null, showGate: false, slug: data.slug,
      legal: {{ privacy: data.default_privacy, terms: data.default_terms }}, shareUtm: {{ source: "qr", medium: "print", campaign: "" }} }};
    var kp = null, list = null, timer = null, hist = KineticSections.history(80);
    function phone() {{ return !!(window.matchMedia && window.matchMedia("(max-width: 899px)").matches); }}
    function pane(p) {{
      wrap.setAttribute("data-pane-now", p);
      document.querySelectorAll("[data-pane]").forEach(function (b) {{ b.classList.toggle("is-on", b.dataset.pane === p); }});
      size();
    }}
    document.querySelectorAll("[data-pane]").forEach(function (b) {{ b.addEventListener("click", function () {{ pane(b.dataset.pane); }}); }});
    function toast(t) {{ toastEl.textContent = t; toastEl.hidden = false; clearTimeout(toastEl._t); toastEl._t = setTimeout(function () {{ toastEl.hidden = true; }}, 2600); }}
    window.addEventListener("message", function (e) {{
      var d = e.data || {{}};
      if (typeof d.kcScroll === "number") st.scroll = d.kcScroll;
      if (d.kcTap) {{
        var k = /^buttons\./.test(d.kcTap) ? "buttons" : d.kcTap;
        st.taps[k] = (st.taps[k] || 0) + 1;
        if (lastEntries) list.set(badged(lastEntries), null, st.content.save_contact);
      }}
    }});
    function draw(html, focus) {{
      var after = "<style>@keyframes kcflash{{0%{{outline:3px solid #4f46e5;outline-offset:4px}}100%{{outline:3px solid transparent;outline-offset:4px}}}}.kc-flash{{animation:kcflash 1.4s ease-out;border-radius:12px}}@media (prefers-reduced-motion:reduce){{.kc-flash{{animation:none}}}}</style>" +
        "<script>(function(){{var f=" + JSON.stringify(focus || "") + ",y=" + (st.scroll | 0) + ";addEventListener('scroll',function(){{parent.postMessage({{kcScroll:scrollY}},'*')}});" +
        "document.addEventListener('click',function(e){{var a=e.target.closest&&e.target.closest('a[href]');if(a&&!a.hasAttribute('data-kc-open')&&!a.hasAttribute('data-kc-card')&&!a.hasAttribute('data-kc-gate-yes'))e.preventDefault();}});" +
        "if(f==='bottom'){{var s=document.querySelectorAll('.kc-slot');var e=s.length?s[s.length-1]:null;var k=e&&e.firstElementChild;if(k){{k.scrollIntoView({{block:'center'}});k.classList.add('kc-flash');}}}}else{{scrollTo(0,y);}}}})();<\/script>";
      frame.srcdoc = html.replace("</head>", "<style>" + css + "</style></head>").replace("</body>", "<script>" + js + "<\/script>" + after + "</body>");
    }}
    function ask(req) {{
      req.cards = data.cards;
      req.campaigns = st.conn ? data.campaign_ids : null;
      req.show_gate = st.showGate;
      req.legal = st.legal;
      return kp.call(req);
    }}
    function problemsText(p) {{ return (p || []).map(function (x) {{ return x.message; }}).join(" "); }}
    var lastEntries = null;
    function badged(entries) {{
      return entries.map(function (e) {{ var n = st.taps[e.key]; var x = Object.assign({{}}, e); if (n) x.badge = n + (n === 1 ? " tap" : " taps"); return x; }});
    }}
    var saved = $("ed-saved"), pubBtn = $("ed-publish");
    function dirty() {{
      var now = JSON.stringify(st.content);
      var changed = st.published !== now;
      saved.textContent = changed ? "Draft saved · not live yet" : "Live: no unpublished changes";
      pubBtn.disabled = !changed;
      $("ed-undo").disabled = !hist.canUndo();
      $("ed-redo").disabled = !hist.canRedo();
    }}
    function run(req, focus, noHistory) {{
      var before = JSON.stringify(st.content);
      var r = ask(req);
      if (!r.ok) return r;
      if (!noHistory && JSON.stringify(r.content) !== before) hist.push(JSON.parse(before));
      st.content = r.content;
      st.resolved = r.resolved || {{}};
      lastEntries = r.entries;
      list.set(badged(r.entries), null, r.content.save_contact);
      list.setPicker(r.groups);
      draw(r.html, focus);
      warnings(r.warnings || []);
      panels();
      out.textContent = JSON.stringify(r.content, null, 1);
      status.textContent = "";
      dirty();
      return r;
    }}
    function view(focus, noHistory) {{
      var r = run({{ op: "view", content: st.content }}, focus, noHistory);
      if (!r.ok) status.textContent = "Not shown yet: " + problemsText(r.problems);
      return r;
    }}
    function change(mut) {{ var c = JSON.parse(JSON.stringify(st.content)); mut(c); var r = ask({{ op: "view", content: c }}); if (r.ok) {{ hist.push(JSON.parse(JSON.stringify(st.content))); st.content = c; view(null, true); }} else status.textContent = "Not shown yet: " + problemsText(r.problems); }}
    // Undo, redo, publish.
    $("ed-undo").addEventListener("click", function () {{ var p = hist.undo(st.content); if (p) {{ st.content = p; view(null, true); }} }});
    $("ed-redo").addEventListener("click", function () {{ var p = hist.redo(st.content); if (p) {{ st.content = p; view(null, true); }} }});
    document.addEventListener("keydown", function (e) {{
      if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "z" || /input|textarea|select/i.test(document.activeElement.tagName)) return;
      e.preventDefault(); $(e.shiftKey ? "ed-redo" : "ed-undo").click();
    }});
    pubBtn.addEventListener("click", function () {{ st.published = JSON.stringify(st.content); dirty(); toast("Published. Your card is live with these changes."); }});
    // Colours, fonts, shape, age, legal, utm, share.
    var themeSel = $("ed-theme");
    data.themes.forEach(function (t) {{ var o = document.createElement("option"); o.value = t.id; o.textContent = t.label + (t.premium ? " (premium)" : ""); themeSel.appendChild(o); }});
    themeSel.addEventListener("change", function () {{ change(function (c) {{ c.theme = themeSel.value; }}); }});
    var fontSel = $("ed-font");
    data.typefaces.forEach(function (t) {{ var o = document.createElement("option"); o.value = t.id; o.textContent = t.label; fontSel.appendChild(o); }});
    fontSel.addEventListener("change", function () {{ change(function (c) {{ if (fontSel.value) c.typeface = fontSel.value; else delete c.typeface; }}); }});
    document.querySelectorAll("[data-shape]").forEach(function (b) {{ b.addEventListener("click", function () {{ change(function (c) {{ if (b.dataset.shape) c.button_shape = b.dataset.shape; else delete c.button_shape; }}); }}); }});
    document.querySelectorAll("[data-age]").forEach(function (b) {{ b.addEventListener("click", function () {{ change(function (c) {{ if (b.dataset.age) c.age_gate = b.dataset.age; else delete c.age_gate; }}); }}); }});
    $("ed-age-show").addEventListener("change", function () {{ st.showGate = this.checked; view(null, true); }});
    $("ed-privacy").value = st.legal.privacy; $("ed-terms").value = st.legal.terms;
    ["privacy", "terms"].forEach(function (k) {{ $("ed-" + k).addEventListener("input", function () {{ st.legal[k] = this.value; clearTimeout(timer); timer = setTimeout(function () {{ view(null, true); }}, 200); }}); }});
    var box = $("ed-colors");
    data.color_fields.forEach(function (f) {{
      var row = document.createElement("div"); row.className = "g-color";
      row.innerHTML = '<span class="g-color-name"></span><input type="color"><input type="text" class="g-hex" maxlength="7" spellcheck="false"><button type="button" class="g-mini">Theme</button>';
      row.querySelector(".g-color-name").textContent = f.label;
      var pickEl = row.querySelector("input[type=color]"), hex = row.querySelector(".g-hex"), reset = row.querySelector(".g-mini");
      pickEl.setAttribute("aria-label", f.label + " colour"); hex.setAttribute("aria-label", f.label + " hex");
      reset.setAttribute("aria-label", "Use the theme's " + f.label.toLowerCase());
      row.dataset.key = f.key;
      var pending = null;
      function set(v) {{
        pending = v;
        clearTimeout(timer); timer = setTimeout(function () {{ change(function (c) {{ c.colors = c.colors || {{}}; if (pending) c.colors[f.key] = pending; else delete c.colors[f.key]; }}); }}, 40);
      }}
      pickEl.addEventListener("input", function () {{ hex.value = pickEl.value; set(pickEl.value); }});
      hex.addEventListener("input", function () {{ var v = hex.value.trim(); if (/^#?[0-9a-fA-F]{{6}}$/.test(v)) set(v[0] === "#" ? v : "#" + v); }});
      reset.addEventListener("click", function () {{ hex.value = ""; set(null); }});
      box.appendChild(row);
    }});
    function utmFields(host, get, set) {{
      [["source", "utm_source"], ["medium", "utm_medium"], ["campaign", "utm_campaign"], ["term", "utm_term"], ["content", "utm_content"]].forEach(function (x) {{
        var l = document.createElement("label"); l.className = "g-field";
        l.innerHTML = '<span></span><input class="g-in" maxlength="100" spellcheck="false" autocapitalize="off">';
        l.querySelector("span").textContent = x[1];
        var i = l.querySelector("input"); i.dataset.k = x[0];
        i.addEventListener("input", function () {{ set(x[0], i.value.trim()); }});
        host.appendChild(l);
      }});
      return function () {{ host.querySelectorAll("input").forEach(function (i) {{ if (document.activeElement !== i) i.value = get()[i.dataset.k] || ""; }}); }};
    }}
    var utmUi = utmFields($("ed-utm"), function () {{ return st.content.utm || {{}}; }}, function (k, v) {{
      clearTimeout(timer); timer = setTimeout(function () {{ change(function (c) {{ c.utm = c.utm || {{}}; if (v) c.utm[k] = v; else delete c.utm[k]; }}); }}, 120);
    }});
    var shareUi = utmFields($("ed-share-utm"), function () {{ return st.shareUtm; }}, function (k, v) {{ st.shareUtm[k] = v; shareLink(); }});
    $("ed-origin").textContent = data.origin;
    var slugIn = $("ed-slug"); slugIn.value = st.slug;
    function slugCheck(v) {{
      if (v.length < 3 || v.length > 40 || !/^[a-z0-9-]+$/.test(v) || v[0] === "-" || v[v.length - 1] === "-") return "Use 3 to 40 lowercase letters, numbers and dashes.";
      if (data.taken.indexOf(v) >= 0) return "That link name is taken.";
      return "";
    }}
    slugIn.addEventListener("input", function () {{
      var v = slugIn.value.trim().toLowerCase(), m = slugCheck(v);
      $("ed-slug-msg").textContent = m || "Available.";
      if (!m) {{ st.slug = v; shareLink(); }}
    }});
    function shareLink() {{
      var url = KineticSections.withUtm(data.origin + st.slug, st.shareUtm);
      $("ed-share-url").textContent = url;
      var q = kp && kp.call({{ op: "qr", text: url }});
      $("ed-qr").innerHTML = q && q.ok ? q.svg : "";
    }}
    $("ed-dup").addEventListener("click", function () {{ toast("Copy made as " + data.origin + st.slug + "-copy, with all the same buttons. (Mockup: nothing was saved.)"); }});
    var shareT = $("ed-share-title"), shareD = $("ed-share-desc");
    [[shareT, "title"], [shareD, "description"]].forEach(function (x) {{
      x[0].addEventListener("input", function () {{ var v = x[0].value; clearTimeout(timer); timer = setTimeout(function () {{ change(function (c) {{ c.share = c.share || {{}}; if (v.trim()) c.share[x[1]] = v; else delete c.share[x[1]]; }}); }}, 150); }});
    }});
    function ogCard() {{
      var s = st.content.share || {{}}, h = st.content.header || {{}};
      var img = s.image_url || h.cover_url || h.avatar_url || "";
      var t = s.title || [h.name, h.title, h.org].filter(Boolean).join(" · ");
      var d = s.description || h.tagline || h.about || "";
      var og = $("ed-og"); og.innerHTML = "";
      if (img && /^data:image\//.test(img)) {{ var i = document.createElement("img"); i.src = img; i.alt = ""; og.appendChild(i); }}
      var b = document.createElement("div"); b.className = "g-og-text";
      var u = document.createElement("small"); u.textContent = data.origin.replace(/^https:\/\//, "") + st.slug;
      var tt = document.createElement("b"); tt.textContent = t;
      var dd = document.createElement("span"); dd.textContent = d;
      b.appendChild(u); b.appendChild(tt); b.appendChild(dd); og.appendChild(b);
    }}
    // Pictures: crop, then into the card (the live editor uploads to POST .../image first).
    var crops = {{ avatar: {{ aspect: 1, width: 512, round: true, label: "Crop your photo", field: "avatar_url" }}, logo: {{ aspect: 1, width: 512, label: "Crop your logo", field: "logo_url" }},
      cover: {{ aspect: 2.4, width: 1200, label: "Crop the cover", field: "cover_url" }}, share: {{ aspect: 1.905, width: 1200, label: "Crop the preview picture", field: "share" }} }};
    document.querySelectorAll("[data-pic]").forEach(function (inp) {{
      inp.addEventListener("change", function () {{
        var f = inp.files && inp.files[0]; if (!f) return;
        var o = crops[inp.dataset.pic];
        var host = inp.dataset.pic === "share" ? $("ed-og") : $("ed-crop");
        KineticSections.cropImage(host, f, o, function (url) {{
          inp.value = "";
          change(function (c) {{ if (o.field === "share") {{ c.share = c.share || {{}}; c.share.image_url = url; }} else c.header[o.field] = url; }});
          toast("Picture added.");
        }}, function () {{ inp.value = ""; ogCard(); }});
      }});
    }});
    function picClear() {{
      var row = $("ed-pic-clear"); row.innerHTML = "";
      [["avatar_url", "Remove photo"], ["logo_url", "Remove logo"], ["cover_url", "Remove cover"]].forEach(function (x) {{
        if (!st.content.header[x[0]]) return;
        var b = document.createElement("button"); b.type = "button"; b.className = "g-mini"; b.textContent = x[1];
        b.addEventListener("click", function () {{ change(function (c) {{ delete c.header[x[0]]; }}); }});
        row.appendChild(b);
      }});
    }}
    function panels() {{
      themeSel.value = st.content.theme || "ocean";
      fontSel.value = st.content.typeface || "";
      document.querySelectorAll("[data-shape]").forEach(function (b) {{ b.classList.toggle("is-on", (st.content.button_shape || "") === b.dataset.shape); }});
      document.querySelectorAll("[data-age]").forEach(function (b) {{ b.classList.toggle("is-on", (st.content.age_gate || "") === b.dataset.age); }});
      var mine = st.content.colors || {{}};
      box.querySelectorAll(".g-color").forEach(function (row) {{
        var k = row.dataset.key, v = mine[k], r = st.resolved[k];
        var c = row.querySelector("input[type=color]"), hex = row.querySelector(".g-hex");
        if (document.activeElement !== c && r) c.value = r;
        if (document.activeElement !== hex) {{ hex.value = v || ""; hex.placeholder = r || ""; }}
        row.classList.toggle("is-set", !!v);
      }});
      utmUi(); shareUi();
      var s = st.content.share || {{}};
      if (document.activeElement !== shareT) shareT.value = s.title || "";
      if (document.activeElement !== shareD) shareD.value = s.description || "";
      ogCard(); picClear(); shareLink();
    }}
    function warnings(ws) {{
      warnBox.innerHTML = "";
      ws.filter(function (w) {{ return w.code === "low_contrast"; }}).forEach(function (w) {{
        var p = document.createElement("p"); p.className = "g-warn";
        var m = w.message.match(/#[0-9a-f]{{6}}/i);
        p.appendChild(document.createTextNode(w.message + " "));
        if (m) {{
          var b = document.createElement("button"); b.type = "button"; b.className = "g-mini"; b.textContent = "Use " + m[0];
          b.addEventListener("click", function () {{ change(function (c) {{ c.colors[w.path.replace("colors.", "")] = m[0]; }}); }});
          p.appendChild(b);
        }}
        warnBox.appendChild(p);
      }});
    }}
    function itemFor(key) {{
      var found = null;
      (lastGroups || []).forEach(function (g) {{ g.items.forEach(function (it) {{ if (it.key === key) found = it; }}); }});
      return found;
    }}
    var lastGroups = null;
    // Section list, "+ Add" picker and editing in place.
    list = KineticSections.mount($("ed-list"), {{
      sections: [], picker: [], saveContact: true,
      onChange: function (order, ch) {{
        if (ch.type === "save_contact") {{ change(function (c) {{ c.save_contact = false; }}); toast("Save contact removed. + Add can bring it back."); return; }}
        if (ch.type === "remove") {{ var r = run({{ op: "remove", content: st.content, key: ch.key }}); if (!r.ok) status.textContent = problemsText(r.problems); return; }}
        change(function (c) {{ c.section_order = order; }});
      }},
      onPick: function (it) {{
        var c = {{ cards: data.cards, incentive: st.conn ? data.inc_on : data.inc_off, utm: st.content.utm || {{}} }};
        KineticSections.pickForm(pick, it, c, function (p) {{
          var r = run({{ op: "apply", content: st.content, pick: p }}, "bottom");
          if (!r.ok) {{ var e = pick.querySelector(".g-ed-err") || document.createElement("p"); e.className = "g-ed-err"; e.textContent = problemsText(r.problems); pick.querySelector("form").appendChild(e); return; }}
          pick.innerHTML = "";
          toast("Added " + it.label + " at the bottom. Move it with the arrows.");
          if (phone()) pane("preview");
        }});
        pick.scrollIntoView && pick.scrollIntoView({{ block: "nearest" }});
      }},
      onEdit: function (entry) {{
        var it = itemFor(entry.edit.item); if (!it) return;
        var start = JSON.parse(JSON.stringify(st.content)), pushed = false;
        var c = {{ cards: data.cards, incentive: st.conn ? data.inc_on : data.inc_off, utm: st.content.utm || {{}}, edit: entry.edit,
          live: function (p) {{
            var r = ask({{ op: "update", content: start, key: entry.key, pick: p }});
            var e = pick.querySelector(".g-ed-err");
            if (!r.ok) {{ if (!e) {{ e = document.createElement("p"); e.className = "g-ed-err"; pick.querySelector("form").appendChild(e); }} e.textContent = problemsText(r.problems); return; }}
            if (e) e.remove();
            if (!pushed) {{ hist.push(start); pushed = true; }}
            st.content = r.content; view(null, true);
          }} }};
        KineticSections.pickForm(pick, it, c, function (p) {{ c.live(p); if (!pick.querySelector(".g-ed-err")) {{ pick.innerHTML = ""; toast("Saved to the draft."); }} }}, function () {{}});
        pick.scrollIntoView && pick.scrollIntoView({{ block: "nearest" }});
      }}
    }});
    var setPicker = list.setPicker;
    list.setPicker = function (g) {{ lastGroups = g; setPicker(g); }};
    document.querySelectorAll("[data-start]").forEach(function (b) {{
      b.addEventListener("click", function () {{
        document.querySelectorAll("[data-start]").forEach(function (x) {{ x.classList.toggle("is-on", x === b); }});
        hist.push(st.content);
        st.content = JSON.parse(JSON.stringify(data.start[b.dataset.start]));
        st.scroll = 0; pick.innerHTML = "";
        view(null, true);
      }});
    }});
    document.querySelectorAll("[data-ed-conn]").forEach(function (b) {{
      b.addEventListener("click", function () {{
        st.conn = b.dataset.edConn === "1";
        document.querySelectorAll("[data-ed-conn]").forEach(function (x) {{ x.classList.toggle("is-on", x === b); }});
        view(null, true);
      }});
    }});
    status.textContent = "Loading the preview...";
    KineticPreview.load(KineticPreview.fromBase64($("kc-wasm").textContent.trim())).then(function (k) {{
      kp = k;
      var r = view(null, true);
      if (r.ok) st.published = JSON.stringify(st.content);
      dirty();
    }}).catch(function (err) {{ status.textContent = "The preview couldn't start in this browser: " + (err && err.message ? err.message : err); }});
    size();
  }}
  startEditor();
  document.querySelectorAll(".g-tab").forEach(function (b) {{
    b.addEventListener("click", function () {{
      document.querySelectorAll(".g-tab").forEach(function (x) {{ x.classList.toggle("is-on", x === b); }});
      document.querySelectorAll(".g-sec").forEach(function (s) {{ s.hidden = s.dataset.tab !== b.dataset.tab; if (!s.hidden) watch(s); }});
      if (b.dataset.tab === "editor") startEditor();
      size();
    }});
  }});
  document.querySelectorAll(".g-theme").forEach(function (b) {{
    b.addEventListener("click", function () {{
      theme = b.dataset.theme;
      document.querySelectorAll(".g-theme").forEach(function (x) {{ x.classList.toggle("is-on", x === b); }});
      document.querySelectorAll("iframe[data-themed]").forEach(function (f) {{
        if (!f.dataset.done) return;
        var docEl = f.contentDocument && f.contentDocument.documentElement;
        if (!docEl) {{ f.removeAttribute("data-done"); fill(f); return; }}
        if (!f.dataset.orig) f.dataset.orig = docEl.getAttribute("data-kc-theme");
        docEl.setAttribute("data-kc-theme", theme || f.dataset.orig);
      }});
    }});
  }});
}})();
</script>
</body>
</html>
"##,
        embeds = embeds,
        css = css.replace("</script", "<\\/script"),
        js = js.replace("</script", "<\\/script"),
        editor_js = render::EDITOR_JS,
        preview_js = render::PREVIEW_JS,
        editor_css = render::EDITOR_CSS,
    );
    std::fs::write(&path, page).expect("write gallery");
    eprintln!("wrote {path}");
}
