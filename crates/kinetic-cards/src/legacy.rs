//! Moves today's cards onto the new layout. Each card keeps its template id, theme and content;
//! only the shape changes. Messy cards get cleaned on the way:
//!
//! * a button that appears twice is kept once ("Get A Call Back" x2 on the ZaarHub card)
//! * a text box that only says "LEAVE YOUR NUMBER, I'LL CALL YOU BACK" becomes the form's intro
//! * emoji in labels are dropped (the template draws icons), ALL CAPS becomes sentence case
//! * street addresses are left out
//! * a phone number becomes Call and Text rows with the number shown
//!
//! IMPORTANT for the engineer: I couldn't see FunnelSwift's card table, so the key names in
//! `LegacyKeys::default()` are the common ones. Put the real column / JSON names in there (or
//! pass your own `LegacyKeys`) before running the backfill. Run it in dry-run mode first:
//! `examples/migrate.rs` prints every note without writing anything.

use serde_json::{Map, Value};

use crate::catalog;
use crate::model::*;
use crate::theme::ThemeId;
use crate::validate::{self, norm_label, Ctx};

/// Where to find each piece in the old JSON. Matching is case-insensitive and looks one level
/// down inside these wrapper objects too: `profile`, `header`, `hero`, `content`, `data`, `card`.
#[derive(Debug, Clone)]
pub struct LegacyKeys {
    pub name: Vec<&'static str>,
    pub title: Vec<&'static str>,
    pub org: Vec<&'static str>,
    pub tagline: Vec<&'static str>,
    pub about: Vec<&'static str>,
    pub avatar: Vec<&'static str>,
    pub logo: Vec<&'static str>,
    pub cover: Vec<&'static str>,
    pub theme: Vec<&'static str>,
    pub brand: Vec<&'static str>,
    pub phone: Vec<&'static str>,
    pub sms: Vec<&'static str>,
    pub email: Vec<&'static str>,
    pub website: Vec<&'static str>,
    pub booking: Vec<&'static str>,
    /// Arrays of buttons; the first one becomes the main button.
    pub buttons: Vec<&'static str>,
    /// Arrays of link rows.
    pub links: Vec<&'static str>,
    pub socials: Vec<&'static str>,
    pub label: Vec<&'static str>,
    pub url: Vec<&'static str>,
    pub description: Vec<&'static str>,
    /// Keys whose values are dropped on purpose.
    pub address: Vec<&'static str>,
}

impl Default for LegacyKeys {
    fn default() -> Self {
        // REAL FunnelSwift keys (checked against the live `kinetic_cards` table, 2026-12-29):
        // there is no single `content` column — content lives in the flat columns plus the
        // `layout_blocks` jsonb. The backfill flattens them into one object FIRST, then this
        // converter reads that object. The flat column `title` is the PERSON/BUSINESS NAME and
        // must be renamed to `name` when building the object; the job title lives in
        // `layout_blocks[0].title` (business_card) or a `title_block.headline` / `hero.subtitle`
        // block, and stays under `title`/`headline`/`subtitle`. The six flat `*_url` columns
        // (`instagram_url`, `facebook_url`, `twitter_url`, `youtube_url`, `linkedin_url`,
        // `tiktok_url`) become one `socials` object, and `accent_color` is the brand colour.
        LegacyKeys {
            name: vec!["name", "full_name", "display_name", "business_name"],
            title: vec!["title", "job_title", "role", "position", "headline", "subtitle"],
            org: vec!["company", "organization", "organisation", "org", "business"],
            tagline: vec!["tagline", "catchphrase", "subheadline", "sub_headline", "slogan", "caption"],
            about: vec!["bio", "about", "content", "description", "intro", "summary"],
            avatar: vec!["avatar_url", "avatar", "photo", "photo_url", "profile_image", "headshot"],
            logo: vec!["logo_url", "logo"],
            cover: vec!["cover", "cover_url", "banner", "banner_url", "hero_image", "background_image"],
            theme: vec!["theme", "theme_id"],
            brand: vec!["accent_color", "brand_color", "accent", "primary_color", "base_color"],
            phone: vec!["phone", "mobile", "phone_number", "tel", "telephone"],
            sms: vec!["sms", "sms_number", "text"],
            email: vec!["email", "email_address"],
            website: vec!["website", "website_url", "site", "web"],
            booking: vec!["booking_url", "calendar", "calendar_url", "booking"],
            buttons: vec!["buttons", "ctas", "cta", "actions", "cta_button"],
            links: vec!["links", "link_list", "items", "link_items", "services", "features"],
            socials: vec!["socials", "social_links", "social"],
            label: vec!["label", "title", "text", "name", "headline", "cta_text", "form_title", "button_text"],
            url: vec!["url", "href", "link", "value", "action", "cta_url"],
            description: vec!["description", "subtitle", "sub", "desc", "content"],
            address: vec!["address", "street", "address1", "address_line", "street_address", "location"],
        }
    }
}

#[derive(Debug, Clone)]
pub struct Converted {
    pub content: CardContent,
    /// What changed, in plain words, for the migration report.
    pub notes: Vec<String>,
    /// True when items had to be dropped to pass validation. Worth a look by a person.
    pub needs_review: bool,
}

const WRAPPERS: &[&str] = &["profile", "header", "hero", "content", "data", "card"];

fn get<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for k in keys {
        for (ok, v) in obj {
            if ok.eq_ignore_ascii_case(k) && !v.is_null() {
                return Some(v);
            }
        }
    }
    for w in WRAPPERS {
        if let Some(Value::Object(inner)) = obj.iter().find(|(k, _)| k.eq_ignore_ascii_case(w)).map(|(_, v)| v) {
            for k in keys {
                if let Some((_, v)) = inner.iter().find(|(ok, v)| ok.eq_ignore_ascii_case(k) && !v.is_null()) {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn get_str(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    match get(obj, keys)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn item_str(o: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| o.iter().find(|(ok, _)| ok.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

fn network_for(key_or_url: &str) -> Option<Network> {
    let k = key_or_url.to_ascii_lowercase();
    let table: &[(&str, Network)] = &[
        ("linkedin", Network::Linkedin), ("twitter", Network::X), ("x.com", Network::X), ("instagram", Network::Instagram),
        ("facebook", Network::Facebook), ("tiktok", Network::Tiktok), ("youtube", Network::Youtube), ("threads", Network::Threads),
        ("github", Network::Github), ("pinterest", Network::Pinterest), ("spotify", Network::Spotify), ("music.apple", Network::AppleMusic),
        ("soundcloud", Network::Soundcloud), ("podcasts.apple", Network::ApplePodcasts), ("twitch", Network::Twitch),
        ("discord", Network::Discord), ("t.me", Network::Telegram), ("telegram", Network::Telegram), ("medium", Network::Medium),
        ("substack", Network::Substack), ("behance", Network::Behance), ("dribbble", Network::Dribbble), ("zillow", Network::Zillow),
        ("realtor", Network::Realtor), ("producthunt", Network::ProductHunt), ("yelp", Network::Yelp),
    ];
    if k == "x" {
        return Some(Network::X);
    }
    table.iter().find(|(needle, _)| k.contains(needle)).map(|(_, n)| *n)
}

fn is_callback_label(l: &str) -> bool {
    let n = l.to_ascii_lowercase();
    ["call back", "callback", "call me", "get in touch", "contact me", "contact us", "request a call", "leave your number"].iter().any(|k| n.contains(k))
}

/// Converts one legacy card. `template_id` and `theme` come from the card's own columns.
pub fn convert(old: &Value, template_id: &str, theme: Option<&str>, keys: &LegacyKeys, ctx: &Ctx) -> Result<Converted, Vec<String>> {
    let Some(obj) = old.as_object() else { return Err(vec!["Card content isn't a JSON object.".into()]) };
    let mut notes = Vec::new();
    let Some(t) = catalog::template(template_id) else {
        return Err(vec![format!("Unknown template id `{template_id}`; left on the old renderer.")]);
    };

    let mut c = CardContent { template: template_id.to_string(), save_contact: true, ..Default::default() };
    c.theme = theme.and_then(ThemeId::parse).or_else(|| get_str(obj, &keys.theme).and_then(|s| ThemeId::parse(&s)));
    c.brand_color = get_str(obj, &keys.brand);
    c.header.name = get_str(obj, &keys.name).unwrap_or_default();
    c.header.title = get_str(obj, &keys.title);
    c.header.org = get_str(obj, &keys.org);
    c.header.tagline = get_str(obj, &keys.tagline);
    c.header.about = get_str(obj, &keys.about);
    c.header.avatar_url = get_str(obj, &keys.avatar);
    c.header.logo_url = get_str(obj, &keys.logo);
    c.header.cover_url = get_str(obj, &keys.cover);
    if c.header.title == c.header.tagline {
        c.header.tagline = None;
    }
    if keys.address.iter().any(|k| get(obj, &[k]).is_some()) {
        notes.push("Left the street address out (addresses aren't shown on cards).".into());
    }

    if let Some(p) = get_str(obj, &keys.phone) {
        c.contacts.push(Contact { kind: ContactKind::Call, value: p.clone(), label: None });
        let sms = get_str(obj, &keys.sms).unwrap_or(p);
        c.contacts.push(Contact { kind: ContactKind::Text, value: sms, label: None });
    }
    if let Some(e) = get_str(obj, &keys.email) {
        c.contacts.push(Contact { kind: ContactKind::Email, value: e, label: None });
    }
    if let Some(w) = get_str(obj, &keys.website) {
        c.contacts.push(Contact { kind: ContactKind::Website, value: w, label: None });
    }
    if let Some(b) = get_str(obj, &keys.booking) {
        c.contacts.push(Contact { kind: ContactKind::Book, value: b, label: None });
    }

    let mut seen_labels = std::collections::HashSet::new();
    let mut form_intro: Option<String> = None;
    let mut take_item = |o: &Map<String, Value>, as_button: bool, c: &mut CardContent, notes: &mut Vec<String>| {
        let label = item_str(o, &keys.label);
        let url = item_str(o, &keys.url).filter(|u| u != "#");
        let desc = item_str(o, &keys.description);
        let Some(label) = label else { return };
        let clean = validate::strip_leading_symbols(&label);
        let nl = norm_label(&clean);
        if nl.is_empty() {
            return;
        }
        if !seen_labels.insert(nl) {
            notes.push(format!("\"{label}\" was on the card twice; kept it once."));
            return;
        }
        match url.as_deref() {
            None if validate::is_shouting(&clean) => {
                // A text box dressed as a button: it becomes the form's intro.
                form_intro = Some(validate::sentence_case(&clean));
                notes.push(format!("\"{label}\" was a text box that looked like a button; it's now the call-back form's intro."));
            }
            None => {
                if is_callback_label(&clean) {
                    if c.primary.is_none() {
                        c.primary = Some(Action { label: clean, kind: ActionKind::Form, value: None, open: None, schedule: None, utm: None });
                    } else {
                        notes.push(format!("\"{label}\" opened the same form as the main button; kept one."));
                    }
                } else {
                    notes.push(format!("\"{label}\" had no link; left it out."));
                }
            }
            Some(u) if u.starts_with("tel:") || u.starts_with("sms:") || u.starts_with("mailto:") => {
                let (kind, v) = if let Some(v) = u.strip_prefix("tel:") {
                    (ContactKind::Call, v)
                } else if let Some(v) = u.strip_prefix("sms:") {
                    (ContactKind::Text, v)
                } else {
                    (ContactKind::Email, u.trim_start_matches("mailto:"))
                };
                if !c.contacts.iter().any(|ct| ct.kind == kind) {
                    c.contacts.push(Contact { kind, value: v.to_string(), label: None });
                }
            }
            Some(u) => {
                if as_button && c.primary.is_none() {
                    c.primary = Some(Action { label: clean, kind: ActionKind::Link, value: Some(u.to_string()), open: None, schedule: None, utm: None });
                } else {
                    c.links.push(LinkRow { title: clean, url: u.to_string(), card: None, open: None, description: desc, icon: None, featured: false, schedule: None, utm: None });
                }
            }
        }
    };
    for (list_keys, as_button) in [(&keys.buttons, true), (&keys.links, false)] {
        if let Some(Value::Array(items)) = get(obj, list_keys) {
            for it in items {
                if let Some(o) = it.as_object() {
                    take_item(o, as_button, &mut c, &mut notes);
                }
            }
        }
    }
    if let Some(intro) = form_intro {
        let title = c.primary.as_ref().filter(|a| a.kind == ActionKind::Form).map(|a| a.label.clone()).unwrap_or_else(|| "Get a call back".into());
        if c.primary.is_none() {
            c.primary = Some(Action { label: title.clone(), kind: ActionKind::Form, value: None, open: None, schedule: None, utm: None });
        }
        c.form = Some(LeadForm {
            title,
            intro: Some(intro),
            button: Some("Call me back".into()),
            fields: FormFields { name: true, email: false, phone: true, ..Default::default() },
            consent: None,
            success: None,
            thank_you: None,
        });
    }

    match get(obj, &keys.socials) {
        Some(Value::Object(m)) => {
            for (k, v) in m {
                if let (Some(n), Some(u)) = (network_for(k), v.as_str()) {
                    if !u.is_empty() && !c.socials.iter().any(|s| s.network == n) {
                        c.socials.push(Social { network: n, url: u.to_string() });
                    }
                }
            }
        }
        Some(Value::Array(items)) => {
            for it in items {
                let (k, u) = match it {
                    Value::String(u) => (u.clone(), u.clone()),
                    Value::Object(o) => (item_str(o, &["network", "type", "platform", "name"]).unwrap_or_default(), item_str(o, &keys.url).unwrap_or_default()),
                    _ => continue,
                };
                if let Some(n) = network_for(&k).or_else(|| network_for(&u)) {
                    if !u.is_empty() && !c.socials.iter().any(|s| s.network == n) {
                        c.socials.push(Social { network: n, url: u });
                    }
                }
            }
        }
        _ => {}
    }
    // A website link that repeats the Website row: keep the row.
    if let Some(site) = c.contacts.iter().find(|ct| ct.kind == ContactKind::Website).map(|ct| validate::norm_target(&ct.value)) {
        let before = c.links.len();
        c.links.retain(|l| validate::norm_target(&l.url) != site);
        if c.links.len() < before {
            notes.push("A link repeated the Website row; kept the row.".into());
        }
    }
    c.links.truncate(t.max_links);

    // Validate; drop whatever still fails (and say so), at most 20 rounds.
    let mut needs_review = false;
    for _ in 0..20 {
        match validate::validate(c.clone(), ctx) {
            Ok(ok) => {
                for w in ok.warnings {
                    notes.push(format!("{}: {}", w.path, w.message));
                }
                return Ok(Converted { content: ok.content, notes, needs_review });
            }
            Err(errs) => {
                let mut dropped = false;
                for e in &errs {
                    if drop_at(&mut c, &e.path) {
                        notes.push(format!("Dropped {} ({}).", e.path, e.message));
                        needs_review = true;
                        dropped = true;
                        break;
                    }
                }
                if !dropped {
                    return Err(errs.into_iter().map(|e| format!("{}: {}", e.path, e.message)).collect());
                }
            }
        }
    }
    Err(vec!["Gave up after 20 fixes; needs a person.".into()])
}

/// Removes the item an error points at. Returns false for fields that can't be dropped (name).
fn drop_at(c: &mut CardContent, path: &str) -> bool {
    let idx = |p: &str, key: &str| -> Option<usize> {
        let rest = p.strip_prefix(key)?.strip_prefix('[')?;
        rest.split(']').next()?.parse().ok()
    };
    for (key, len) in [("links", c.links.len()), ("contacts", c.contacts.len()), ("secondary", c.secondary.len()), ("socials", c.socials.len()), ("blocks", c.blocks.len())] {
        if let Some(i) = idx(path, key) {
            if i < len {
                match key {
                    "links" => drop(c.links.remove(i)),
                    "contacts" => drop(c.contacts.remove(i)),
                    "secondary" => drop(c.secondary.remove(i)),
                    "socials" => drop(c.socials.remove(i)),
                    _ => drop(c.blocks.remove(i)),
                }
                return true;
            }
        }
    }
    match path.split('.').collect::<Vec<_>>().as_slice() {
        ["primary", ..] => c.primary.take().is_some(),
        ["brand_color"] => c.brand_color.take().is_some(),
        ["theme"] => c.theme.take().is_some(),
        ["header", "title"] => c.header.title.take().is_some(),
        ["header", "org"] => c.header.org.take().is_some(),
        ["header", "tagline"] => c.header.tagline.take().is_some(),
        ["header", "about"] => c.header.about.take().is_some(),
        ["header", "avatar_url"] => c.header.avatar_url.take().is_some(),
        ["header", "logo_url"] => c.header.logo_url.take().is_some(),
        ["header", "cover_url"] => c.header.cover_url.take().is_some(),
        ["header", "status", ..] => c.header.status.take().is_some(),
        ["form", ..] => c.form.take().is_some(),
        _ => false,
    }
}
