//! The landing-page document: a theme, a brand, search settings and an ordered list of blocks.
//!
//! One typed shape for every writer (the console editor, a template, Agent Hub's demo call). A
//! document is cleaned ONCE, on the way in ([`PageDoc::parse`]): text is bounded, colours must be
//! hex, and an address must be a web, phone or mail address. The renderer still escapes everything.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most a document may weigh on the wire. A long page is about 20 KB; pictures are links.
pub const MAX_DOC_BYTES: usize = 200 * 1024;
pub const MAX_BLOCKS: usize = 40;
const MAX_ITEMS: usize = 24;
const MAX_FIELDS: usize = 12;

const SHORT: usize = 160;
const LONG: usize = 2000;
const URL_MAX: usize = 2048;

type Clean = Result<(), String>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageDoc {
    pub theme: Theme,
    pub brand: Brand,
    pub seo: Seo,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub primary: String,
    pub accent: String,
    pub background: String,
    pub text: String,
    /// `modern` | `classic` | `friendly`
    pub font: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            primary: "#1f4fd8".into(),
            accent: "#f2b705".into(),
            background: "#ffffff".into(),
            text: "#16202e".into(),
            font: "modern".into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brand {
    pub name: String,
    pub logo: String,
    pub phone: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seo {
    pub title: String,
    pub description: String,
    pub og_image: String,
    pub noindex: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    #[serde(default)]
    pub id: String,
    /// Kept in the editor, left off the page.
    #[serde(default)]
    pub hidden: bool,
    /// Empty = the page's own colours.
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub color: String,
    #[serde(flatten)]
    pub kind: BlockKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockKind {
    Hero(Hero),
    Features(Features),
    Pricing(Pricing),
    Faq(Faq),
    Testimonials(Testimonials),
    Form(Form),
    Cta(Cta),
}

impl BlockKind {
    pub fn label(&self) -> &'static str {
        match self {
            BlockKind::Hero(_) => "Hero",
            BlockKind::Features(_) => "Features",
            BlockKind::Pricing(_) => "Pricing",
            BlockKind::Faq(_) => "FAQ",
            BlockKind::Testimonials(_) => "Testimonials",
            BlockKind::Form(_) => "Form",
            BlockKind::Cta(_) => "Call to action",
        }
    }
}

/// A button: jump to the form, open a link, call the business, or open a reward campaign. A reward
/// is a LINK to an IncentiveSwift campaign picked from the Integration Center; nothing about the
/// reward is stored here except which campaign it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: String,
    /// `form` | `link` | `call` | `reward` (empty = no button)
    pub action: String,
    pub url: String,
    pub campaign: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hero {
    pub eyebrow: String,
    pub heading: String,
    pub text: String,
    pub image: String,
    pub image_alt: String,
    /// `split` | `center` | `form` (the page's form sits beside the headline)
    pub layout: String,
    pub button: Button,
    pub button2: Button,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub title: String,
    pub text: String,
    pub image: String,
    pub image_alt: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Features {
    pub heading: String,
    pub text: String,
    /// `grid` | `steps`
    pub layout: String,
    /// `services` marks the block a business's own service list fills.
    pub source: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub name: String,
    pub price: String,
    pub period: String,
    pub features: Vec<String>,
    pub highlight: bool,
    pub button: Button,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pricing {
    pub heading: String,
    pub text: String,
    pub plans: Vec<Plan>,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Question {
    pub q: String,
    pub a: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Faq {
    pub heading: String,
    pub items: Vec<Question>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub quote: String,
    pub name: String,
    pub detail: String,
    pub photo: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Testimonials {
    pub heading: String,
    pub items: Vec<Quote>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormField {
    pub label: String,
    /// `text` | `textarea` | `select` | `date`
    pub kind: String,
    pub options: Vec<String>,
    pub required: bool,
}

/// Name and email are always asked (the capture door needs an email); phone and up to twelve
/// questions are the owner's choice. The answers land on the lead under each question's own words.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    pub heading: String,
    pub text: String,
    pub button_label: String,
    pub thank_you: String,
    pub ask_phone: bool,
    pub phone_required: bool,
    pub fields: Vec<FormField>,
    pub small_print: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cta {
    pub heading: String,
    pub text: String,
    pub button: Button,
}

// ── cleaning ─────────────────────────────────────────────────────────────────────────────────

/// Trims, normalises line ends, drops control characters, and refuses a value over `max`.
fn text(v: &mut String, max: usize, what: &str) -> Clean {
    let s: String = v
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    *v = s.trim().to_string();
    if v.chars().count() > max {
        return Err(format!(
            "{what} is too long. Keep it under {max} characters."
        ));
    }
    Ok(())
}

pub fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn colour(v: &mut String, fallback: &str, what: &str) -> Clean {
    let s = v.trim().to_ascii_lowercase();
    if s.is_empty() {
        *v = fallback.to_string();
        return Ok(());
    }
    // `#abc` is how many websites write a colour; store the long form.
    let s = match s.strip_prefix('#') {
        Some(h) if h.len() == 3 && h.bytes().all(|b| b.is_ascii_hexdigit()) => {
            format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>())
        }
        _ => s,
    };
    if !is_hex(&s) {
        return Err(format!("{what} must be a colour like #1f4fd8."));
    }
    *v = s;
    Ok(())
}

fn one_of(v: &mut String, allowed: &[&str]) {
    let s = v.trim().to_ascii_lowercase();
    *v = if allowed.contains(&s.as_str()) {
        s
    } else {
        allowed[0].to_string()
    };
}

/// A picture: https, or one uploaded here. `http` is upgraded, because the page's own security
/// policy blocks a plain-http picture and the visitor would see a hole.
pub fn image(v: &mut String, what: &str) -> Clean {
    let s = v.trim().to_string();
    if s.is_empty() || s.starts_with("/api/v1/public/") || s.starts_with("/api/v1/branding/logo/") {
        *v = s;
        return Ok(());
    }
    let s = match s.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => s,
    };
    let ok = s.len() <= URL_MAX
        && url::Url::parse(&s).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some());
    if !ok {
        return Err(format!(
            "{what} needs a picture address that starts with https://."
        ));
    }
    *v = s;
    Ok(())
}

/// An address a visitor can safely follow. Only web, phone, text and mail addresses pass, plus a
/// path on the same site; `javascript:` and friends never do.
pub fn link(v: &mut String, what: &str) -> Clean {
    let s = v.trim().to_string();
    if s.is_empty() || (s.starts_with('/') && !s.starts_with("//") && !s.contains('\\')) {
        *v = s;
        return Ok(());
    }
    let lower = s.to_ascii_lowercase();
    let s = if ["https://", "http://", "tel:", "mailto:", "sms:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        s
    } else if s.contains('.')
        && !s.starts_with('/')
        && !s.contains(':')
        && !s.contains(char::is_whitespace)
    {
        format!("https://{s}")
    } else {
        return Err(format!("{what} needs an address like https://example.com."));
    };
    if s.len() > URL_MAX || url::Url::parse(&s).is_err() {
        return Err(format!("{what} needs an address like https://example.com."));
    }
    *v = s;
    Ok(())
}

impl Button {
    fn clean(&mut self, what: &str) -> Clean {
        text(&mut self.label, 60, &format!("The {what} button"))?;
        text(
            &mut self.campaign,
            SHORT,
            &format!("The {what} button's campaign"),
        )?;
        self.action = self.action.trim().to_ascii_lowercase();
        if !["", "form", "link", "call", "reward"].contains(&self.action.as_str()) {
            return Err(format!("The {what} button has an action we don't know."));
        }
        if matches!(self.action.as_str(), "link" | "reward") {
            link(&mut self.url, &format!("The {what} button"))
        } else {
            self.url.clear();
            Ok(())
        }
    }

    /// Where the button goes, or `None` when it is not finished and must not be drawn.
    pub fn href(&self, phone: &str, has_form: bool) -> Option<String> {
        if self.label.is_empty() {
            return None;
        }
        match self.action.as_str() {
            "form" if has_form => Some("#form".into()),
            "link" | "reward" if !self.url.is_empty() => Some(self.url.clone()),
            "call" => tel(phone),
            _ => None,
        }
    }
}

/// `tel:` for a phone number, keeping a leading +.
pub fn tel(phone: &str) -> Option<String> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    if !(7..=15).contains(&digits.len()) {
        return None;
    }
    let plus = if phone.trim().starts_with('+') {
        "+"
    } else {
        ""
    };
    Some(format!("tel:{plus}{digits}"))
}

fn limit<T>(v: &[T], max: usize, what: &str) -> Clean {
    if v.len() > max {
        return Err(format!("{what} can hold up to {max}."));
    }
    Ok(())
}

impl Block {
    fn clean(&mut self, n: usize) -> Clean {
        let safe = |s: &str| {
            (1..=40).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        if !safe(&self.id) {
            self.id = format!("b{}", n + 1);
        }
        let what = self.kind.label();
        colour(&mut self.background, "", &format!("The {what} background"))?;
        colour(&mut self.color, "", &format!("The {what} text colour"))?;
        let t = |v: &mut String, max: usize| text(v, max, &format!("A text in {what}"));
        let img = |v: &mut String| image(v, what);
        match &mut self.kind {
            BlockKind::Hero(b) => {
                t(&mut b.eyebrow, SHORT)?;
                t(&mut b.heading, SHORT)?;
                t(&mut b.text, 600)?;
                img(&mut b.image)?;
                t(&mut b.image_alt, 300)?;
                one_of(&mut b.layout, &["split", "center", "form"]);
                b.button.clean(what)?;
                b.button2.clean(what)?;
            }
            BlockKind::Features(b) => {
                t(&mut b.heading, SHORT)?;
                t(&mut b.text, 600)?;
                one_of(&mut b.layout, &["grid", "steps"]);
                one_of(&mut b.source, &["", "services"]);
                limit(&b.items, MAX_ITEMS, what)?;
                for i in &mut b.items {
                    t(&mut i.title, SHORT)?;
                    t(&mut i.text, 600)?;
                    img(&mut i.image)?;
                    t(&mut i.image_alt, 300)?;
                }
            }
            BlockKind::Pricing(b) => {
                t(&mut b.heading, SHORT)?;
                t(&mut b.text, 600)?;
                t(&mut b.note, 600)?;
                limit(&b.plans, 6, what)?;
                for p in &mut b.plans {
                    t(&mut p.name, SHORT)?;
                    t(&mut p.price, 60)?;
                    t(&mut p.period, 60)?;
                    limit(&p.features, 15, what)?;
                    for f in &mut p.features {
                        t(f, SHORT)?;
                    }
                    p.features.retain(|f| !f.is_empty());
                    p.button.clean(what)?;
                }
            }
            BlockKind::Faq(b) => {
                t(&mut b.heading, SHORT)?;
                limit(&b.items, MAX_ITEMS, what)?;
                for i in &mut b.items {
                    t(&mut i.q, 300)?;
                    t(&mut i.a, LONG)?;
                }
            }
            BlockKind::Testimonials(b) => {
                t(&mut b.heading, SHORT)?;
                limit(&b.items, MAX_ITEMS, what)?;
                for i in &mut b.items {
                    t(&mut i.quote, 1000)?;
                    t(&mut i.name, SHORT)?;
                    t(&mut i.detail, SHORT)?;
                    img(&mut i.photo)?;
                }
            }
            BlockKind::Form(b) => {
                t(&mut b.heading, SHORT)?;
                t(&mut b.text, 600)?;
                t(&mut b.button_label, 60)?;
                t(&mut b.thank_you, 300)?;
                t(&mut b.small_print, 600)?;
                limit(&b.fields, MAX_FIELDS, what)?;
                b.fields.retain(|f| !f.label.trim().is_empty());
                let mut seen = std::collections::HashSet::new();
                for f in &mut b.fields {
                    t(&mut f.label, 100)?;
                    one_of(&mut f.kind, &["text", "textarea", "select", "date"]);
                    limit(&f.options, 30, "A list question")?;
                    for o in &mut f.options {
                        t(o, 100)?;
                    }
                    f.options.retain(|o| !o.is_empty());
                    if f.kind == "select" && f.options.is_empty() {
                        return Err(format!("Add the choices for \"{}\" on the form.", f.label));
                    }
                    let key = f.label.to_lowercase();
                    // Keys the capture door keeps for itself. `website` is its bot trap: a visitor
                    // who answered it would be dropped as a bot, and nobody would ever know.
                    if RESERVED.contains(&key.as_str()) {
                        return Err(format!(
                            "The form already uses \"{}\". Word that question differently, for example \"Your web address\".",
                            f.label
                        ));
                    }
                    if !seen.insert(key) {
                        return Err(format!("The form asks \"{}\" twice.", f.label));
                    }
                }
            }
            BlockKind::Cta(b) => {
                t(&mut b.heading, SHORT)?;
                t(&mut b.text, 600)?;
                b.button.clean(what)?;
            }
        }
        Ok(())
    }
}

const RESERVED: &[&str] = &[
    "website",
    "product",
    "name",
    "email",
    "phone",
    "funnel_id",
    "funnel_slug",
    "referrer_url",
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_content",
    "utm_term",
];

impl PageDoc {
    /// Reads and cleans a document. The error is one sentence for the person editing the page.
    pub fn parse(v: &Value) -> Result<PageDoc, String> {
        if v.to_string().len() > MAX_DOC_BYTES {
            return Err(
                "This page is too big to save. Upload pictures instead of pasting them in.".into(),
            );
        }
        let mut doc: PageDoc = serde_json::from_value(v.clone()).map_err(|_| {
            "That page could not be read. Reload the editor and try again.".to_string()
        })?;
        doc.clean()?;
        Ok(doc)
    }

    pub fn clean(&mut self) -> Clean {
        let base = Theme::default();
        colour(&mut self.theme.primary, &base.primary, "The main colour")?;
        colour(&mut self.theme.accent, &base.accent, "The accent colour")?;
        colour(
            &mut self.theme.background,
            &base.background,
            "The background colour",
        )?;
        colour(&mut self.theme.text, &base.text, "The text colour")?;
        one_of(&mut self.theme.font, &["modern", "classic", "friendly"]);
        text(&mut self.brand.name, SHORT, "The business name")?;
        text(&mut self.brand.phone, 40, "The phone number")?;
        image(&mut self.brand.logo, "The logo")?;
        text(&mut self.seo.title, 120, "The search title")?;
        text(&mut self.seo.description, 320, "The search description")?;
        image(&mut self.seo.og_image, "The share picture")?;
        limit(&self.blocks, MAX_BLOCKS, "A page")?;
        let mut ids = std::collections::HashSet::new();
        for (n, b) in self.blocks.iter_mut().enumerate() {
            b.clean(n)?;
            while !ids.insert(b.id.clone()) {
                b.id = format!("b{}x{}", n + 1, ids.len());
            }
        }
        Ok(())
    }

    pub fn visible(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter().filter(|b| !b.hidden)
    }

    /// The page's form. A page has one: the capture door answers for the page, not for a block.
    pub fn form(&self) -> Option<&Form> {
        self.visible().find_map(|b| match &b.kind {
            BlockKind::Form(f) => Some(f),
            _ => None,
        })
    }

    fn buttons(&self) -> Vec<(&'static str, &Button)> {
        let mut out = vec![];
        for b in self.visible() {
            let l = b.kind.label();
            match &b.kind {
                BlockKind::Hero(h) => out.extend([(l, &h.button), (l, &h.button2)]),
                BlockKind::Pricing(p) => out.extend(p.plans.iter().map(|p| (l, &p.button))),
                BlockKind::Cta(c) => out.push((l, &c.button)),
                _ => {}
            }
        }
        out
    }

    /// What still has to be finished before the page can go live, in plain sentences.
    pub fn problems(&self) -> Vec<String> {
        let mut out = vec![];
        if self.visible().next().is_none() {
            out.push("Add at least one block, or show one you hid.".to_string());
        }
        if self
            .visible()
            .filter(|b| matches!(b.kind, BlockKind::Form(_)))
            .count()
            > 1
        {
            out.push("A page can have one form. Hide or remove the others.".into());
        }
        let has_form = self.form().is_some();
        for (block, b) in self.buttons() {
            if b.action.is_empty() || b.href(&self.brand.phone, has_form).is_some() {
                continue;
            }
            let name = if b.label.is_empty() {
                "without a label"
            } else {
                b.label.as_str()
            };
            out.push(match b.action.as_str() {
                _ if b.label.is_empty() => format!("{block}: give the button a label, or set it to No button."),
                "form" => format!("{block}: the button \"{name}\" goes to the form, but the page has no form."),
                "call" => format!("{block}: the button \"{name}\" calls you, so add your phone number under Brand."),
                "reward" => format!("{block}: pick the reward campaign for \"{name}\"."),
                _ => format!("{block}: add the address for the button \"{name}\"."),
            });
        }
        if let Some(where_) = self.first_placeholder() {
            out.push(format!("Fill in \"{where_}\", or hide that block."));
        }
        out.dedup();
        out
    }

    /// Starter text the owner still has to replace: anything in `[square brackets]`.
    fn first_placeholder(&self) -> Option<String> {
        let mut found = None;
        let mut copy = self.clone();
        copy.blocks.retain(|b| !b.hidden);
        copy.each_text(&mut |s| {
            if found.is_none() {
                found = placeholder(s);
            }
        });
        found
    }

    /// Visits every text a visitor can read (never an address, a colour or an id).
    pub fn each_text(&mut self, f: &mut dyn FnMut(&mut String)) {
        f(&mut self.seo.title);
        f(&mut self.seo.description);
        for b in &mut self.blocks {
            b.each_text(f);
        }
    }

    /// Removes everything unfinished, for a page a prospect sees: hidden blocks, blocks that still
    /// hold `[placeholder]` text, and empty testimonials. A demo must never show made-up prices or
    /// quotes under a real business's name.
    pub fn drop_unfinished(&mut self) {
        self.blocks.retain_mut(|b| {
            let mut bad = b.hidden;
            b.each_text(&mut |s| bad |= placeholder(s).is_some());
            if let BlockKind::Testimonials(t) = &b.kind {
                bad |= t.items.iter().all(|i| i.quote.is_empty());
            }
            !bad
        });
    }

    /// Fills `{business}`, `{in_city}` and `{phone}` in the visible words, and the brand itself.
    pub fn personalise(&mut self, v: &Personal) {
        let name = if v.name.trim().is_empty() {
            "our team"
        } else {
            v.name.trim()
        };
        let in_city = match v.city.trim() {
            "" => String::new(),
            c => format!(" in {c}"),
        };
        self.each_text(&mut |s| {
            if s.contains('{') {
                *s = s
                    .replace("{business}", name)
                    .replace("{in_city}", &in_city)
                    .replace("{phone}", v.phone.trim());
            }
        });
        let set = |slot: &mut String, new: &str| {
            if !new.trim().is_empty() {
                *slot = new.trim().to_string();
            }
        };
        set(&mut self.brand.name, &v.name);
        set(&mut self.brand.phone, &v.phone);
        set(&mut self.brand.logo, &v.logo);
        set(&mut self.theme.primary, &v.primary);
        if !v.primary.trim().is_empty() && v.accent.trim().is_empty() {
            // The template's accent was chosen for the template's colour, not for this one.
            self.theme.accent = super::palette::ink_on(&self.theme.primary).to_string();
        }
        set(&mut self.theme.accent, &v.accent);
        if !v.services.is_empty() {
            for b in &mut self.blocks {
                if let BlockKind::Features(f) = &mut b.kind {
                    if f.source == "services" {
                        f.items = own_services(&v.services, &f.items);
                    }
                }
            }
        }
    }
}

/// The business's own services. One the template already describes keeps that sentence.
fn own_services(services: &[String], known: &[Item]) -> Vec<Item> {
    services
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .take(12)
        .map(|s| Item {
            title: s.to_string(),
            text: known
                .iter()
                .find(|k| k.title.eq_ignore_ascii_case(s))
                .map(|k| k.text.clone())
                .unwrap_or_default(),
            ..Default::default()
        })
        .collect()
}

/// Whose page it is. Empty values leave the template's own.
#[derive(Debug, Clone, Default)]
pub struct Personal {
    pub name: String,
    pub city: String,
    pub phone: String,
    pub logo: String,
    pub primary: String,
    pub accent: String,
    pub services: Vec<String>,
}

fn placeholder(s: &str) -> Option<String> {
    let a = s.find('[')?;
    let b = s[a..].find(']')? + a;
    Some(s[a..=b].to_string())
}

impl Block {
    fn each_text(&mut self, f: &mut dyn FnMut(&mut String)) {
        match &mut self.kind {
            BlockKind::Hero(b) => {
                for s in [
                    &mut b.eyebrow,
                    &mut b.heading,
                    &mut b.text,
                    &mut b.image_alt,
                ] {
                    f(s);
                }
                f(&mut b.button.label);
                f(&mut b.button2.label);
            }
            BlockKind::Features(b) => {
                f(&mut b.heading);
                f(&mut b.text);
                for i in &mut b.items {
                    f(&mut i.title);
                    f(&mut i.text);
                    f(&mut i.image_alt);
                }
            }
            BlockKind::Pricing(b) => {
                for s in [&mut b.heading, &mut b.text, &mut b.note] {
                    f(s);
                }
                for p in &mut b.plans {
                    for s in [&mut p.name, &mut p.price, &mut p.period] {
                        f(s);
                    }
                    p.features.iter_mut().for_each(&mut *f);
                    f(&mut p.button.label);
                }
            }
            BlockKind::Faq(b) => {
                f(&mut b.heading);
                for i in &mut b.items {
                    f(&mut i.q);
                    f(&mut i.a);
                }
            }
            BlockKind::Testimonials(b) => {
                f(&mut b.heading);
                for i in &mut b.items {
                    for s in [&mut i.quote, &mut i.name, &mut i.detail] {
                        f(s);
                    }
                }
            }
            BlockKind::Form(b) => {
                for s in [
                    &mut b.heading,
                    &mut b.text,
                    &mut b.button_label,
                    &mut b.thank_you,
                    &mut b.small_print,
                ] {
                    f(s);
                }
                for q in &mut b.fields {
                    f(&mut q.label);
                    q.options.iter_mut().for_each(&mut *f);
                }
            }
            BlockKind::Cta(b) => {
                f(&mut b.heading);
                f(&mut b.text);
                f(&mut b.button.label);
            }
        }
    }
}
