//! The API gate. Every save (editor, user API, agent API) goes through `validate_json`.
//!
//! * Content goes into slots. Anything about layout or style (`style`, `width`, `align`,
//!   `order`, `css`, `html`, `class`, `font`, `padding`...) is refused with the path of the key.
//! * One of each action: the same button label or the same link target twice is refused.
//! * No street addresses anywhere. A map link shows as "Directions" and nothing else.
//! * Phone numbers are stored as E.164 and shown formatted. Emails and URLs are checked.
//! * Emoji at the start of labels are removed (the template draws the icons).
//! * ALL-CAPS labels become sentence case.
//! * Blocks the template doesn't have are refused; the rest are put in the template's order.
//!
//! Errors stop the save. Warnings describe what was cleaned up and are returned with the
//! saved content so the editor or the agent can show them.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::catalog::{self, FormPlacement, Layout, TemplateDef};
use crate::model::*;
use crate::theme::Rgb;

/// Who is saving. Comes from the host app (plan, country).
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Plan includes premium themes.
    pub premium_themes: bool,
    /// Calling code used for numbers typed without a `+`, e.g. "1".
    pub default_calling_code: String,
    /// Default consent line for forms that collect a phone number.
    pub default_sms_consent: String,
    /// The editor's in-browser preview: lets a just-picked photo show as a `data:` image
    /// before it's uploaded. Never set this for a save.
    pub preview: bool,
    /// The card being saved (None for a new card). Used to refuse links back to itself.
    pub this_card_id: Option<String>,
    /// Every card in the same account, for card-to-card links. `None` = card links refused
    /// (the host must pass the list for them to work).
    pub own_cards: Option<Vec<CardSummary>>,
    /// The account's IncentiveSwift connection (Integration Center). `None` = not checked.
    pub incentive: Option<Incentive>,
    /// The account's brand palette, so contrast is checked on the colours the card will show.
    pub palette: Option<Vec<String>>,
}

/// What the Integration Center says about IncentiveSwift for this account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Incentive {
    NotConnected,
    /// Connected; the ids of the account's campaigns.
    Campaigns(Vec<String>),
}

/// The message shown when a reward is added before IncentiveSwift is connected.
pub const CONNECT_INCENTIVE: &str = "Connect IncentiveSwift first. Open the Integration Center to connect it, or make a free IncentiveSwift account.";

/// One card of the account, as the validator needs it for links between cards.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardSummary {
    pub id: String,
    pub slug: String,
    pub name: String,
    /// Ids of the cards this card's buttons, rows and thank-you already open (`card_refs`).
    pub links_to: Vec<String>,
}

impl Default for Ctx {
    fn default() -> Self {
        Ctx {
            premium_themes: true,
            default_calling_code: "1".into(),
            default_sms_consent:
                "I agree to get calls and texts about my request. Msg & data rates may apply. Reply STOP to opt out."
                    .into(),
            this_card_id: None,
            own_cards: None,
            incentive: None,
            preview: false,
            palette: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    /// Where, e.g. `links[2].title`.
    pub path: String,
    /// Stable machine code for agents: `layout_locked`, `duplicate_action`, `street_address`...
    pub code: &'static str,
    pub message: String,
}

impl Problem {
    fn new(path: impl Into<String>, code: &'static str, message: impl Into<String>) -> Self {
        Problem { path: path.into(), code, message: message.into() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Checked {
    pub content: CardContent,
    pub warnings: Vec<Problem>,
}

/// Keys that try to control layout or style. Refused anywhere in the payload.
pub const LAYOUT_KEYS: &[&str] = &[
    "style", "styles", "css", "custom_css", "class", "class_name", "classname", "html", "custom_html", "raw_html",
    "script", "js", "width", "height", "min_width", "max_width", "align", "alignment", "text_align", "justify",
    "order", "position", "layout", "columns", "grid", "margin", "padding", "gap", "spacing", "font", "font_size",
    "font_family", "font_weight", "size", "color", "text_color", "background", "background_color", "bg", "border",
    "border_radius", "radius", "shadow", "opacity", "z_index", "display", "flex", "variant", "button_style",
    "animation", "full_width", "inline", "placement", "sections", "template_html",
];

/// Limits (characters / items). Kept in one place so the catalog endpoint can publish them.
pub mod limits {
    pub const NAME: usize = 60;
    pub const TITLE: usize = 80;
    pub const ORG: usize = 60;
    pub const TAGLINE: usize = 110;
    pub const ABOUT: usize = 280;
    pub const BADGE: usize = 32;
    pub const BADGES: usize = 4;
    pub const STATUS: usize = 48;
    pub const LABEL: usize = 40;
    pub const LINK_TITLE: usize = 48;
    pub const DESCRIPTION: usize = 90;
    pub const SECONDARY: usize = 2;
    pub const CONTACTS: usize = 6;
    pub const SOCIALS: usize = 8;
    pub const BLOCK_TITLE: usize = 40;
    pub const ITEM_TEXT: usize = 160;
    pub const SHORT: usize = 40;
    pub const CONSENT: usize = 300;
}
use limits as lim;

pub fn validate_str(body: &str, ctx: &Ctx) -> Result<Checked, Vec<Problem>> {
    let v: Value = serde_json::from_str(body)
        .map_err(|e| vec![Problem::new("", "bad_json", format!("Not valid JSON: {e}"))])?;
    validate_json(&v, ctx)
}

pub fn validate_json(v: &Value, ctx: &Ctx) -> Result<Checked, Vec<Problem>> {
    let mut errs = Vec::new();
    find_layout_keys(v, "", &mut errs);
    if !errs.is_empty() {
        return Err(errs);
    }
    let content: CardContent = serde_path_to_error::deserialize(v).map_err(|e| {
        let path = e.path().to_string();
        let path = if path == "." { String::new() } else { path };
        vec![Problem::new(path, "invalid", e.into_inner().to_string())]
    })?;
    validate(content, ctx)
}

fn find_layout_keys(v: &Value, path: &str, out: &mut Vec<Problem>) {
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                let norm = k.to_ascii_lowercase().replace('-', "_");
                if LAYOUT_KEYS.contains(&norm.as_str()) {
                    out.push(Problem::new(
                        p.clone(),
                        "layout_locked",
                        format!("`{k}` isn't allowed. The template sets layout and style; send content only."),
                    ));
                    continue;
                }
                find_layout_keys(child, &p, out);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                find_layout_keys(child, &format!("{path}[{i}]"), out);
            }
        }
        _ => {}
    }
}

/// Validates and normalises already-typed content (also used for migrated cards).
pub fn validate(mut c: CardContent, ctx: &Ctx) -> Result<Checked, Vec<Problem>> {
    let mut v = V { errs: Vec::new(), warns: Vec::new(), ctx };
    let Some(t) = catalog::template(&c.template) else {
        return Err(vec![Problem::new("template", "unknown_template", format!("No template called `{}`.", c.template))]);
    };

    if let Some(theme) = c.theme {
        if theme.is_premium() && !ctx.premium_themes {
            v.err("theme", "premium_theme", format!("`{}` is a premium theme. Pick midnight, ocean or rose, or upgrade.", theme.as_str()));
        }
    }
    if let Some(bc) = &c.brand_color {
        match Rgb::parse(bc) {
            Some(rgb) => c.brand_color = Some(rgb.hex()),
            None => v.err("brand_color", "bad_color", "Use one hex colour, like #1a7f99."),
        }
    }

    v.colors(&mut c, t);
    let mut utm = std::mem::take(&mut c.utm);
    v.utm(&mut utm, "utm");
    c.utm = utm;
    v.share(&mut c.share);
    for (name, t) in [("legal.privacy", &mut c.legal.privacy), ("legal.terms", &mut c.legal.terms)] {
        if let Some(s) = t.as_mut() {
            *s = s.chars().filter(|c| !c.is_control() || *c == '\n').collect();
            if s.trim().is_empty() {
                *t = None;
            } else if s.chars().count() > crate::legal::MAX_LEN {
                v.err(name, "too_long", format!("Up to {} characters.", crate::legal::MAX_LEN));
            }
        }
    }
    v.header(&mut c.header);
    v.actions(&mut c, t);
    v.contacts(&mut c.contacts);
    v.blocks(&mut c, t);
    v.links(&mut c.links, t);
    v.socials(&mut c.socials);
    v.form(&mut c, t);
    v.duplicates(&c);
    v.card_links(&mut c);
    v.new_card_rules(&c);
    v.incentive_rules(&c);
    v.section_order(&mut c, t);
    if c.primary.iter().chain(c.secondary.iter()).any(|a| a.kind == ActionKind::Calendar) && !c.blocks.iter().any(|b| b.kind() == BlockKind::Event) {
        v.err("secondary", "needs_event", "Add to calendar needs an `event` block with the date and time.");
    }
    if t.layout != Layout::BusinessCard {
        c.save_contact = false;
    }

    if v.errs.is_empty() {
        Ok(Checked { content: c, warnings: v.warns })
    } else {
        Err(v.errs)
    }
}

struct V<'a> {
    errs: Vec<Problem>,
    warns: Vec<Problem>,
    ctx: &'a Ctx,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Names, paragraphs: keep case.
    Prose,
    /// Button labels, titles: fix shouting, strip leading emoji.
    Label,
}

impl V<'_> {
    fn err(&mut self, path: impl Into<String>, code: &'static str, msg: impl Into<String>) {
        self.errs.push(Problem::new(path, code, msg));
    }
    fn warn(&mut self, path: impl Into<String>, code: &'static str, msg: impl Into<String>) {
        self.warns.push(Problem::new(path, code, msg));
    }

    /// Cleans one text field in place. Returns false when it is empty after cleaning.
    fn text(&mut self, s: &mut String, path: &str, max: usize, kind: Kind) -> bool {
        let mut out = collapse_ws(s);
        if contains_markup(&out) {
            self.err(path, "markup", "HTML and code aren't allowed in card text.");
        }
        if looks_like_street_address(&out) {
            self.err(path, "street_address", "Street addresses aren't shown on Kinetic cards. Add a Directions contact with a map link instead.");
        }
        if kind == Kind::Label {
            let stripped = strip_leading_symbols(&out);
            if stripped != out {
                self.warn(path, "icon_removed", "Removed the emoji at the start. The template adds the icon.");
                out = stripped;
            }
            if is_shouting(&out) {
                self.warn(path, "case_fixed", "Changed ALL CAPS to sentence case.");
                out = sentence_case(&out);
            }
        }
        let n = out.chars().count();
        if n > max {
            self.err(path, "too_long", format!("{n} characters; the limit here is {max}."));
        }
        *s = out;
        !s.is_empty()
    }

    fn opt_text(&mut self, s: &mut Option<String>, path: &str, max: usize, kind: Kind) {
        if let Some(inner) = s.as_mut() {
            if !self.text(inner, path, max, kind) {
                *s = None;
            }
        }
    }

    fn url(&mut self, s: &mut String, path: &str) {
        match normalize_url(s) {
            Ok(u) => *s = u,
            Err(m) => self.err(path, "bad_url", m),
        }
    }

    fn image(&mut self, s: &mut String, path: &str) {
        let t = s.trim();
        if t.starts_with("sample:") {
            *s = t.to_string();
            return;
        }
        if self.ctx.preview && ["data:image/jpeg;base64,", "data:image/png;base64,", "data:image/webp;base64,"].iter().any(|p| t.starts_with(p)) && t.len() < 4_000_000 {
            return;
        }
        match normalize_url(t) {
            Ok(u) if u.starts_with("https://") => *s = u,
            Ok(_) => self.err(path, "bad_image", "Images must be https links."),
            Err(m) => self.err(path, "bad_image", m),
        }
    }

    fn opt_image(&mut self, s: &mut Option<String>, path: &str) {
        if let Some(inner) = s.as_mut() {
            if inner.trim().is_empty() {
                *s = None;
            } else {
                self.image(inner, path);
            }
        }
    }

    fn phone(&mut self, s: &mut String, path: &str) {
        match normalize_phone(s, &self.ctx.default_calling_code) {
            Some(p) => *s = p,
            None => self.err(path, "bad_phone", format!("`{s}` isn't a phone number we can dial.")),
        }
    }

    fn email(&mut self, s: &mut String, path: &str) {
        let e = s.trim().trim_start_matches("mailto:").to_ascii_lowercase();
        if is_email(&e) {
            *s = e;
        } else {
            self.err(path, "bad_email", format!("`{s}` isn't an email address."));
        }
    }

    fn header(&mut self, h: &mut Header) {
        if !self.text(&mut h.name, "header.name", lim::NAME, Kind::Prose) {
            self.err("header.name", "required", "Every card needs a name.");
        }
        self.opt_text(&mut h.title, "header.title", lim::TITLE, Kind::Label);
        self.opt_text(&mut h.org, "header.org", lim::ORG, Kind::Prose);
        self.opt_text(&mut h.tagline, "header.tagline", lim::TAGLINE, Kind::Prose);
        self.opt_text(&mut h.about, "header.about", lim::ABOUT, Kind::Prose);
        self.opt_image(&mut h.avatar_url, "header.avatar_url");
        self.opt_image(&mut h.logo_url, "header.logo_url");
        self.opt_image(&mut h.cover_url, "header.cover_url");
        if let Some(st) = h.status.as_mut() {
            if !self.text(&mut st.text, "header.status.text", lim::STATUS, Kind::Label) {
                h.status = None;
            }
        }
        if h.badges.len() > lim::BADGES {
            self.err("header.badges", "too_many", format!("Up to {} badges.", lim::BADGES));
        }
        let mut badges = std::mem::take(&mut h.badges);
        for (i, b) in badges.iter_mut().enumerate() {
            self.text(b, &format!("header.badges[{i}]"), lim::BADGE, Kind::Label);
        }
        badges.retain(|b| !b.is_empty());
        h.badges = badges;
        // The tagline repeating the name is the "name shown twice" problem on today's cards.
        if let Some(tl) = &h.tagline {
            if norm_label(tl) == norm_label(&h.name) {
                self.warn("header.tagline", "duplicate_text", "The tagline repeated the name, so it was removed.");
                h.tagline = None;
            }
        }
    }

    /// The owner's colours: each must be one hex colour. Hard-to-read pairs are saved with a
    /// warning that suggests a fix (`low_contrast`); they never block the save.
    fn colors(&mut self, c: &mut CardContent, t: &TemplateDef) {
        let mut bad = Vec::new();
        for (name, v) in c.colors.fields_mut() {
            if let Some(x) = v.as_mut() {
                match Rgb::parse(x.trim()) {
                    Some(rgb) => *x = rgb.hex(),
                    None => bad.push(name),
                }
            }
        }
        for name in bad {
            self.err(format!("colors.{name}"), "bad_color", "Use one hex colour, like #1a7f99.");
        }
        if let Some(o) = c.colors.panel_opacity {
            if !(crate::theme::PANEL_MIN..=100).contains(&o) {
                self.err("colors.panel_opacity", "out_of_range", format!("Use {} to 100.", crate::theme::PANEL_MIN));
            }
        }
        if let Some(sh) = c.colors.shadow {
            if sh > 100 {
                self.err("colors.shadow", "out_of_range", "Use 0 to 100.");
            }
        }
        if c.colors.is_empty() {
            return;
        }
        let theme = c.theme.unwrap_or(t.default_theme).tokens();
        let eff = crate::theme::effective_colors(&theme, c, self.ctx.palette.as_deref());
        let r = crate::theme::resolve(&theme, c.brand_color.as_deref(), &eff);
        let k = &c.colors;
        // A see-through panel shows the page through it, so check text on the mix.
        let see = f64::from(100 - k.panel_opacity.unwrap_or(84).clamp(crate::theme::PANEL_MIN, 100)) / 100.0;
        let panel = r.surface.mix(r.page_top, see);
        let pairs: [(&str, Rgb, Rgb, f64, &str); 8] = [
            ("colors.text", r.text, r.surface, 4.5, "Body text"),
            ("colors.text", r.text, panel, 4.5, "Body text on see-through panels"),
            ("colors.button_text", r.button_text, r.button_2, 4.5, "Main button text where the button fades"),
            ("colors.text", r.text, r.page_bottom, 4.5, "Body text on the page"),
            ("colors.heading", r.heading, r.page_top, 3.0, "The name"),
            ("colors.button_text", r.button_text, r.button, 4.5, "Main button text"),
            ("colors.secondary_text", r.secondary_text, r.secondary, 4.5, "Text on other buttons and rows"),
            ("colors.button", r.button, r.page_bottom, 1.4, "The main button"),
        ];
        let mut said = HashSet::new();
        for (path, fg, bg, min, what) in pairs {
            // Only speak about what the owner set (directly or through the colour under it).
            let owned = match path {
                "colors.text" => k.text.is_some() || k.surface.is_some() || k.page_bottom.is_some() || k.page_top.is_some() || k.panel_opacity.is_some(),
                "colors.heading" => k.heading.is_some() || (k.text.is_some() || k.page_top.is_some()),
                "colors.button_text" => k.button.is_some() || k.button_text.is_some() || k.button_2.is_some(),
                "colors.secondary_text" => k.secondary.is_some() || k.secondary_text.is_some(),
                "colors.button" => k.button.is_some(),
                _ => true,
            };
            if !owned {
                continue;
            }
            let ratio = crate::theme::contrast(fg, bg);
            if ratio < min && said.insert(path) {
                let fix = if path == "colors.button" { crate::theme::readable(fg, bg, min) } else { crate::theme::readable(fg, bg, min.max(4.5)) };
                self.warn(
                    path,
                    "low_contrast",
                    format!("{what} is hard to read ({ratio:.1}:1, needs {min}:1). Try {} instead.", fix.hex()),
                );
            }
        }
    }

    /// Show-between dates on a button or link row.
    fn window(&mut self, w: &mut Option<ShowWindow>, path: &str) {
        let Some(x) = w.as_mut() else { return };
        let mut at = |v: &mut Option<String>, name: &str, end: bool| -> Option<i64> {
            let s = v.as_mut()?;
            *s = s.trim().to_string();
            if s.is_empty() {
                *v = None;
                return None;
            }
            match window_seconds(s, end) {
                Some(t) => Some(t),
                None => {
                    self.err(format!("{path}.schedule.{name}"), "bad_date", "Use a date like 2027-02-01, or a time like 2027-02-01T09:00:00-05:00.");
                    None
                }
            }
        };
        let from = at(&mut x.from, "from", false);
        let until = at(&mut x.until, "until", true);
        if let (Some(a), Some(b)) = (from, until) {
            if b <= a {
                self.err(format!("{path}.schedule.until"), "bad_date", "The end has to be after the start.");
            }
        }
        if x.from.is_none() && x.until.is_none() {
            *w = None;
        }
    }

    /// UTM tags: short, plain values. Spaces become underscores.
    fn utm(&mut self, u: &mut Utm, path: &str) {
        for (name, v) in u.fields_mut() {
            let Some(s) = v.as_mut() else { continue };
            let t = s.trim().replace(' ', "_");
            if t.is_empty() {
                *v = None;
                continue;
            }
            if t.len() > 100 || !t.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c)) {
                self.err(format!("{path}.{name}"), "bad_utm", "UTM tags take letters, digits and - _ . + only, up to 100 characters.");
            }
            *s = t;
        }
    }

    fn share(&mut self, s: &mut Share) {
        self.opt_text(&mut s.title, "share.title", 70, Kind::Prose);
        self.opt_text(&mut s.description, "share.description", 200, Kind::Prose);
        self.opt_image(&mut s.image_url, "share.image_url");
    }

    fn action(&mut self, a: &mut Action, path: &str) {
        self.window(&mut a.schedule, path);
        if let Some(u) = a.utm.as_mut() {
            self.utm(u, &format!("{path}.utm"));
            if u.is_empty() {
                a.utm = None;
            }
        }
        if !self.text(&mut a.label, &format!("{path}.label"), lim::LABEL, Kind::Label) {
            self.err(format!("{path}.label"), "required", "Buttons need a label.");
        }
        let vpath = format!("{path}.value");
        if a.kind == ActionKind::Reward {
            a.open = None;
            match a.value.as_mut() {
                Some(v) if !v.trim().is_empty() => *v = v.trim().to_string(),
                _ => self.err(vpath, "required", "Pick the IncentiveSwift campaign this button opens."),
            }
            return;
        }
        if a.kind != ActionKind::Card && a.open.take().is_some() {
            self.warn(format!("{path}.open"), "ignored", "`open` only applies to buttons that open another card.");
        }
        match a.kind {
            ActionKind::Form | ActionKind::Calendar => {
                if a.value.take().is_some() {
                    self.warn(vpath, "ignored", "This button doesn't take a value; it was ignored.");
                }
            }
            ActionKind::Card => {
                if a.open.is_none() {
                    a.open = Some(OpenMode::Popup);
                }
                match a.value.as_mut() {
                    Some(v) if !v.trim().is_empty() => *v = v.trim().to_string(),
                    _ => self.err(vpath, "required", "Say which card this button opens (its id)."),
                }
            }
            kind => {
                let Some(val) = a.value.as_mut().filter(|v| !v.trim().is_empty()) else {
                    if kind == ActionKind::Book {
                        // Opens the card's CoreSwift calendar; checked after blocks.
                        a.value = None;
                        return;
                    }
                    self.err(vpath, "required", "This button needs a value (link, phone or email).");
                    return;
                };
                match kind {
                    ActionKind::Call | ActionKind::Text | ActionKind::Whatsapp => self.phone(val, &vpath),
                    ActionKind::Email => self.email(val, &vpath),
                    _ => self.url(val, &vpath),
                }
            }
        }
    }

    fn actions(&mut self, c: &mut CardContent, _t: &TemplateDef) {
        if let Some(p) = c.primary.as_mut() {
            self.action(p, "primary");
        }
        if c.secondary.len() > lim::SECONDARY {
            self.err("secondary", "too_many", format!("Up to {} extra buttons under the main one.", lim::SECONDARY));
        }
        if c.primary.is_none() && !c.secondary.is_empty() {
            self.warn("secondary", "promoted", "There was no main button, so the first extra button became the main one.");
            c.primary = Some(c.secondary.remove(0));
        }
        for (i, a) in c.secondary.iter_mut().enumerate() {
            self.action(a, &format!("secondary[{i}]"));
        }
        let forms = c.primary.iter().chain(c.secondary.iter()).filter(|a| a.kind == ActionKind::Form).count();
        if forms > 1 {
            self.err("secondary", "duplicate_action", "Only one button can open the form.");
        }
    }

    fn contacts(&mut self, list: &mut Vec<Contact>) {
        if list.len() > lim::CONTACTS {
            self.err("contacts", "too_many", format!("Up to {} contact rows.", lim::CONTACTS));
        }
        for (i, ct) in list.iter_mut().enumerate() {
            let p = format!("contacts[{i}]");
            self.opt_text(&mut ct.label, &format!("{p}.label"), lim::SHORT, Kind::Label);
            let vp = format!("{p}.value");
            match ct.kind {
                ContactKind::Call | ContactKind::Text | ContactKind::Whatsapp => self.phone(&mut ct.value, &vp),
                ContactKind::Email => self.email(&mut ct.value, &vp),
                ContactKind::Website | ContactKind::Book => self.url(&mut ct.value, &vp),
                ContactKind::Directions => {
                    self.url(&mut ct.value, &vp);
                    if !is_map_link(&ct.value) {
                        self.err(vp, "bad_map_link", "Directions takes a Google Maps or Apple Maps link, not an address.");
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        for (i, ct) in list.iter().enumerate() {
            if !seen.insert((ct.kind, ct.value.clone())) {
                self.err(format!("contacts[{i}]"), "duplicate_action", "This contact row is already on the card.");
            }
        }
    }

    fn blocks(&mut self, c: &mut CardContent, t: &TemplateDef) {
        let mut seen = HashSet::new();
        for (i, b) in c.blocks.iter_mut().enumerate() {
            let p = format!("blocks[{i}]");
            let k = b.kind();
            if !t.allows(k) {
                let allowed: Vec<_> = t.addable().iter().map(|b| b.as_str()).collect();
                self.err(&p, "block_not_in_template", format!("`{}` has no `{}` block. It has: {}.", t.id, k.as_str(), allowed.join(", ")));
                continue;
            }
            if !seen.insert(k) {
                self.err(&p, "duplicate_block", format!("Only one `{}` block per card.", k.as_str()));
                continue;
            }
            self.block(b, &p);
        }
        // Template order, always. The order the client sent doesn't matter.
        c.blocks.sort_by_key(|b| t.block_rank(b.kind()));
    }

    fn items_max(&mut self, n: usize, max: usize, p: &str) {
        if n == 0 {
            self.err(format!("{p}.items"), "required", "Add at least one item or leave the block out.");
        }
        if n > max {
            self.err(format!("{p}.items"), "too_many", format!("Up to {max} items in this block."));
        }
    }

    fn block(&mut self, b: &mut Block, p: &str) {
        macro_rules! title {
            ($x:expr) => {
                self.opt_text(&mut $x.title, &format!("{p}.title"), lim::BLOCK_TITLE, Kind::Label)
            };
        }
        let ip = |i: usize, f: &str| format!("{p}.items[{i}].{f}");
        match b {
            Block::Stats(x) => {
                title!(x);
                self.items_max(x.items.len(), 4, p);
                for (i, s) in x.items.iter_mut().enumerate() {
                    self.text(&mut s.value, &ip(i, "value"), 12, Kind::Prose);
                    self.text(&mut s.label, &ip(i, "label"), 28, Kind::Label);
                }
            }
            Block::Tags(x) => {
                title!(x);
                self.items_max(x.items.len(), 12, p);
                for (i, s) in x.items.iter_mut().enumerate() {
                    self.text(s, &format!("{p}.items[{i}]"), lim::BADGE, Kind::Label);
                }
            }
            Block::Features(x) => {
                title!(x);
                self.items_max(x.items.len(), 6, p);
                for (i, f) in x.items.iter_mut().enumerate() {
                    self.text(&mut f.title, &ip(i, "title"), 60, Kind::Label);
                    self.opt_text(&mut f.body, &ip(i, "body"), lim::ITEM_TEXT, Kind::Prose);
                }
            }
            Block::Gallery(Gallery { title, items }) | Block::Logos(Logos { title, items }) => {
                self.opt_text(title, &format!("{p}.title"), lim::BLOCK_TITLE, Kind::Label);
                self.items_max(items.len(), 12, p);
                for (i, im) in items.iter_mut().enumerate() {
                    self.image(&mut im.url, &ip(i, "url"));
                    im.alt = collapse_ws(&im.alt);
                    self.opt_text(&mut im.caption, &ip(i, "caption"), lim::SHORT, Kind::Label);
                }
            }
            Block::Media(x) => {
                title!(x);
                self.url(&mut x.url, &format!("{p}.url"));
                if crate::render::media_embed(&x.url).is_none() && !is_media_host(&x.url) && crate::render::media_file(&x.url).is_none() {
                    self.err(format!("{p}.url"), "bad_media", "Use a YouTube, Vimeo, Spotify, SoundCloud or Apple link, or an uploaded .mp4 or .mp3 file link.");
                }
            }
            Block::Schedule(x) => {
                title!(x);
                self.items_max(x.items.len(), 10, p);
                for (i, s) in x.items.iter_mut().enumerate() {
                    self.text(&mut s.when, &ip(i, "when"), lim::SHORT, Kind::Prose);
                    self.text(&mut s.what, &ip(i, "what"), 60, Kind::Prose);
                    self.opt_text(&mut s.detail, &ip(i, "detail"), 60, Kind::Prose);
                }
            }
            Block::Countdown(x) => {
                title!(x);
                if !is_rfc3339(&x.ends_at) {
                    self.err(format!("{p}.ends_at"), "bad_date", "Use a full date and time, like 2027-02-01T18:00:00-05:00.");
                }
                self.opt_text(&mut x.label, &format!("{p}.label"), lim::SHORT, Kind::Label);
            }
            Block::Offer(x) => {
                title!(x);
                self.text(&mut x.price_now, &format!("{p}.price_now"), 16, Kind::Prose);
                self.opt_text(&mut x.price_was, &format!("{p}.price_was"), 16, Kind::Prose);
                self.opt_text(&mut x.note, &format!("{p}.note"), 60, Kind::Prose);
            }
            Block::Pricing(x) => {
                title!(x);
                self.items_max(x.items.len(), 3, p);
                if x.items.iter().filter(|t| t.highlight).count() > 1 {
                    self.err(format!("{p}.items"), "too_many", "Highlight one plan at most.");
                }
                for (i, t) in x.items.iter_mut().enumerate() {
                    self.text(&mut t.name, &ip(i, "name"), 24, Kind::Label);
                    self.text(&mut t.price, &ip(i, "price"), 16, Kind::Prose);
                    self.opt_text(&mut t.period, &ip(i, "period"), 16, Kind::Prose);
                    if t.features.len() > 6 {
                        self.err(ip(i, "features"), "too_many", "Up to 6 lines per plan.");
                    }
                    for (j, f) in t.features.iter_mut().enumerate() {
                        self.text(f, &format!("{p}.items[{i}].features[{j}]"), 60, Kind::Prose);
                    }
                    if let Some(u) = t.url.as_mut() {
                        self.url(u, &ip(i, "url"));
                    }
                }
            }
            Block::Testimonials(x) => {
                title!(x);
                self.items_max(x.items.len(), 3, p);
                for (i, q) in x.items.iter_mut().enumerate() {
                    self.text(&mut q.quote, &ip(i, "quote"), 220, Kind::Prose);
                    self.text(&mut q.name, &ip(i, "name"), lim::SHORT, Kind::Prose);
                    self.opt_text(&mut q.role, &ip(i, "role"), 60, Kind::Prose);
                }
            }
            Block::People(x) => {
                title!(x);
                self.items_max(x.items.len(), 8, p);
                for (i, pe) in x.items.iter_mut().enumerate() {
                    self.text(&mut pe.name, &ip(i, "name"), lim::SHORT, Kind::Prose);
                    self.opt_text(&mut pe.role, &ip(i, "role"), 60, Kind::Prose);
                    self.opt_image(&mut pe.photo, &ip(i, "photo"));
                }
            }
            Block::Steps(x) => {
                title!(x);
                self.items_max(x.items.len(), 10, p);
                for (i, s) in x.items.iter_mut().enumerate() {
                    self.text(&mut s.title, &ip(i, "title"), 60, Kind::Label);
                    self.opt_text(&mut s.detail, &ip(i, "detail"), lim::ITEM_TEXT, Kind::Prose);
                }
            }
            Block::Faq(x) => {
                title!(x);
                self.items_max(x.items.len(), 8, p);
                for (i, q) in x.items.iter_mut().enumerate() {
                    self.text(&mut q.q, &ip(i, "q"), 80, Kind::Prose);
                    self.text(&mut q.a, &ip(i, "a"), 400, Kind::Prose);
                }
            }
            Block::Products(x) => {
                title!(x);
                self.items_max(x.items.len(), 8, p);
                for (i, pr) in x.items.iter_mut().enumerate() {
                    self.text(&mut pr.title, &ip(i, "title"), 48, Kind::Label);
                    self.url(&mut pr.url, &ip(i, "url"));
                    self.opt_text(&mut pr.price, &ip(i, "price"), 16, Kind::Prose);
                    self.opt_image(&mut pr.image, &ip(i, "image"));
                }
            }
            Block::Progress(x) => {
                title!(x);
                if !(x.goal > 0.0) || x.current < 0.0 || !x.current.is_finite() || !x.goal.is_finite() {
                    self.err(format!("{p}.goal"), "bad_number", "Goal must be above 0 and current can't be negative.");
                }
                self.opt_text(&mut x.prefix, &format!("{p}.prefix"), 3, Kind::Prose);
                self.opt_text(&mut x.label, &format!("{p}.label"), lim::SHORT, Kind::Prose);
            }
            Block::Rating(x) => {
                title!(x);
                if !(0.0..=5.0).contains(&x.stars) {
                    self.err(format!("{p}.stars"), "bad_number", "Stars go from 0 to 5.");
                }
                self.text(&mut x.source, &format!("{p}.source"), 24, Kind::Prose);
                if let Some(u) = x.url.as_mut() {
                    self.url(u, &format!("{p}.url"));
                }
            }
            Block::Quiz(x) => {
                title!(x);
                self.text(&mut x.question, &format!("{p}.question"), 120, Kind::Prose);
                if x.options.len() < 2 || x.options.len() > 5 {
                    self.err(format!("{p}.options"), "too_many", "Give 2 to 5 answers.");
                }
                for (i, o) in x.options.iter_mut().enumerate() {
                    self.text(o, &format!("{p}.options[{i}]"), lim::LABEL, Kind::Label);
                }
                self.url(&mut x.url, &format!("{p}.url"));
            }
            Block::RoiCalculator(x) => {
                title!(x);
                self.text(&mut x.currency, &format!("{p}.currency"), 3, Kind::Prose);
                if !(0.0..=100.0).contains(&x.close_rate_pct) {
                    self.err(format!("{p}.close_rate_pct"), "bad_number", "Close rate is a percent, 0 to 100.");
                }
            }
            Block::Event(x) => {
                title!(x);
                let start = unix_seconds(&x.starts_at);
                if start.is_none() {
                    self.err(format!("{p}.starts_at"), "bad_date", "Use a full date and time with the offset, like 2027-03-12T18:30:00-05:00.");
                }
                if let Some(e) = &x.ends_at {
                    match (start, unix_seconds(e)) {
                        (_, None) => self.err(format!("{p}.ends_at"), "bad_date", "Use a full date and time with the offset."),
                        (Some(s), Some(e)) if e <= s => self.err(format!("{p}.ends_at"), "bad_date", "The end is before the start."),
                        _ => {}
                    }
                }
                self.opt_text(&mut x.time_zone_label, &format!("{p}.time_zone_label"), 24, Kind::Prose);
                self.opt_text(&mut x.venue, &format!("{p}.venue"), 80, Kind::Prose);
                self.opt_text(&mut x.rsvp_by, &format!("{p}.rsvp_by"), lim::SHORT, Kind::Prose);
                self.opt_text(&mut x.capacity, &format!("{p}.capacity"), lim::SHORT, Kind::Prose);
                if let Some(m) = x.map_url.as_mut() {
                    self.url(m, &format!("{p}.map_url"));
                    if !is_map_link(m) {
                        self.err(format!("{p}.map_url"), "bad_map_link", "Use a Google Maps or Apple Maps link.");
                    }
                }
                if let Some(u) = x.online_url.as_mut() {
                    self.url(u, &format!("{p}.online_url"));
                }
            }
            Block::Claim(x) => {
                title!(x);
                self.text(&mut x.reward, &format!("{p}.reward"), 60, Kind::Prose);
                self.opt_text(&mut x.details, &format!("{p}.details"), lim::ITEM_TEXT, Kind::Prose);
                self.opt_text(&mut x.expires, &format!("{p}.expires"), lim::SHORT, Kind::Prose);
                self.token(&mut x.campaign_id, &format!("{p}.campaign_id"), "the IncentiveSwift campaign id");
                if x.button.is_some() && !self.text(x.button.as_mut().unwrap(), &format!("{p}.button"), lim::LABEL, Kind::Label) {
                    x.button = None;
                }
            }
            Block::Review(x) => {
                title!(x);
                self.text(&mut x.question, &format!("{p}.question"), 120, Kind::Prose);
                self.url(&mut x.review_url, &format!("{p}.review_url"));
                if !is_google_review_link(&x.review_url) {
                    self.err(format!("{p}.review_url"), "bad_review_link", "Use the business's Google review link (g.page/r/... or search.google.com/local/writereview...).");
                }
                if !(1..=5).contains(&x.threshold) {
                    self.err(format!("{p}.threshold"), "bad_number", "Threshold is 1 to 5 stars.");
                }
            }
            Block::CheckIn(x) => {
                title!(x);
                x.rsvp_card = x.rsvp_card.trim().to_string();
                if x.rsvp_card.is_empty() {
                    self.err(format!("{p}.rsvp_card"), "required", "Say which RSVP card this checks people in to.");
                }
            }
            Block::Booking(x) => {
                title!(x);
                self.token(&mut x.calendar_id, &format!("{p}.calendar_id"), "the CoreSwift calendar id");
                self.opt_text(&mut x.duration_label, &format!("{p}.duration_label"), 24, Kind::Prose);
            }
            Block::Form(_) => {}
        }
    }

    fn token(&mut self, s: &mut String, path: &str, what: &str) {
        *s = s.trim().to_string();
        if s.is_empty() || s.len() > 80 || !s.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c)) {
            self.err(path, "bad_id", format!("Give {what} (letters, digits, - and _ only)."));
        }
    }

    /// The owner's own order for the middle of the card. Only known keys, each once.
    fn section_order(&mut self, c: &mut CardContent, t: &TemplateDef) {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (i, raw) in c.section_order.iter().enumerate() {
            let key = raw.trim().to_ascii_lowercase();
            let p = format!("section_order[{i}]");
            let known = FIXED_SECTIONS.contains(&key.as_str()) || t.addable().iter().any(|b| b.as_str() == key);
            if let Some((g, n)) = crate::render::item_key(&key) {
                let len = if g == "contacts" { c.contacts.len() } else { c.links.len() };
                if n >= len {
                    self.warn(p, "removed", format!("`{key}` points at a row that isn't there any more, so it was dropped."));
                } else if !seen.insert(key.clone()) {
                    self.err(p, "duplicate_section", format!("`{key}` is listed twice."));
                } else {
                    out.push(key);
                }
                continue;
            }
            if matches!(key.as_str(), "header" | "save_contact" | "footer") {
                self.err(p, "pinned", "The header stays first, and Save contact and the footer stay last.");
            } else if !known {
                self.err(p, "unknown_section", format!("`{key}` isn't a section of `{}`. Use buttons, contacts, links, socials or one of its blocks.", t.id));
            } else if !seen.insert(key.clone()) {
                self.err(p, "duplicate_section", format!("`{key}` is listed twice."));
            } else {
                out.push(key);
            }
        }
        c.section_order = out;
    }

    /// Rewards link out to IncentiveSwift: it has to be connected in the Integration Center,
    /// and the campaign has to be one of the account's.
    fn incentive_rules(&mut self, c: &CardContent) {
        let Some(inc) = self.ctx.incentive.clone() else { return };
        let mut uses: Vec<(String, String)> = Vec::new();
        if let Some(a) = c.primary.as_ref().filter(|a| a.kind == ActionKind::Reward) {
            uses.push(("primary.value".into(), a.value.clone().unwrap_or_default()));
        }
        for (i, a) in c.secondary.iter().enumerate() {
            if a.kind == ActionKind::Reward {
                uses.push((format!("secondary[{i}].value"), a.value.clone().unwrap_or_default()));
            }
        }
        for (i, b) in c.blocks.iter().enumerate() {
            if let Block::Claim(x) = b {
                uses.push((format!("blocks[{i}].campaign_id"), x.campaign_id.clone()));
            }
        }
        for (path, id) in uses {
            match &inc {
                Incentive::NotConnected => self.err(path, "connect_incentiveswift", CONNECT_INCENTIVE),
                Incentive::Campaigns(ids) if !id.is_empty() && !ids.iter().any(|x| *x == id) => {
                    self.err(path, "unknown_campaign", "That IncentiveSwift campaign isn't in this account. Pick one from the list.")
                }
                _ => {}
            }
        }
    }

    /// What the four one-job cards need to work.
    fn new_card_rules(&mut self, c: &CardContent) {
        let has = |k: BlockKind| c.blocks.iter().any(|b| b.kind() == k);
        let form = c.form.as_ref();
        if has(BlockKind::Review) && !form.map(|f| f.fields.message).unwrap_or(false) {
            self.err("form.fields.message", "required", "A review request needs a message field for the private note.");
        }
        if has(BlockKind::CheckIn) && !form.map(|f| f.fields.email || f.fields.phone).unwrap_or(false) {
            self.err("form.fields", "required", "Check-in needs an email or phone field to find the RSVP.");
        }
        let book_no_value = c.primary.iter().chain(c.secondary.iter()).any(|a| a.kind == ActionKind::Book && a.value.is_none());
        if book_no_value && !has(BlockKind::Booking) {
            self.err("primary.value", "required", "Give the booking link, or add a `booking` block with the CoreSwift calendar.");
        }
        for (i, b) in c.blocks.iter().enumerate() {
            if let Block::Review(_) | Block::CheckIn(_) = b {
                if !has(BlockKind::Form) {
                    self.err(format!("blocks[{i}]"), "needs_form", "This block needs the form on the card (add a `form` block).");
                }
            }
        }
    }

    /// Card-to-card links: the target must be a card in the same account (by id or slug,
    /// stored as id), not this card, and following the links must never come back here.
    fn card_links(&mut self, c: &mut CardContent) {
        let refs = refs_with_paths(c);
        let data = data_refs_with_paths(c);
        if refs.is_empty() && data.is_empty() {
            return;
        }
        let Some(own) = self.ctx.own_cards.clone() else {
            for (path, _) in refs.into_iter().chain(data) {
                self.err(path, "card_links_unavailable", "Card links can't be checked here. Save from the editor or the card API.");
            }
            return;
        };
        let me = self.ctx.this_card_id.clone();
        let mut resolved: Vec<(String, String)> = Vec::new();
        for (path, raw) in refs {
            match own.iter().find(|k| k.id == raw || k.slug == raw) {
                None => self.err(&path, "unknown_card", format!("No card `{raw}` in this account. Cards can only open cards from the same account.")),
                Some(k) if Some(&k.id) == me.as_ref() => self.err(&path, "card_loop", "A card can't open itself."),
                Some(k) => resolved.push((path, k.id.clone())),
            }
        }
        // Store ids, not slugs (slugs can change).
        for (path, id) in &resolved {
            set_ref(c, path, id);
        }
        // Data references (check-in -> RSVP card): same account, not itself. Not followed for loops.
        for (path, raw) in data {
            match own.iter().find(|k| k.id == raw || k.slug == raw) {
                None => self.err(&path, "unknown_card", format!("No card `{raw}` in this account.")),
                Some(k) if Some(&k.id) == me.as_ref() => self.err(&path, "card_loop", "A check-in card can't point at itself."),
                Some(k) => {
                    let id = k.id.clone();
                    set_ref(c, &path, &id);
                }
            }
        }
        // Loop check: from each target, follow the account's existing links. Reaching this
        // card again would make A -> B -> A.
        if let Some(me) = me {
            for (path, start) in &resolved {
                let mut stack = vec![start.clone()];
                let mut seen = HashSet::new();
                while let Some(id) = stack.pop() {
                    if id == me {
                        self.err(path, "card_loop", "That card already leads back to this one. Pick a different card so people can't go in circles.");
                        break;
                    }
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    if let Some(k) = own.iter().find(|k| k.id == id) {
                        stack.extend(k.links_to.iter().cloned());
                    }
                }
            }
        }
    }

    fn links(&mut self, links: &mut Vec<LinkRow>, t: &TemplateDef) {
        if links.len() > t.max_links {
            self.err("links", "too_many", format!("Up to {} links on this template.", t.max_links));
        }
        for (i, l) in links.iter_mut().enumerate() {
            let p = format!("links[{i}]");
            self.window(&mut l.schedule, &p);
            if let Some(u) = l.utm.as_mut() {
                self.utm(u, &format!("{p}.utm"));
                if u.is_empty() {
                    l.utm = None;
                }
            }
            if !self.text(&mut l.title, &format!("{p}.title"), lim::LINK_TITLE, Kind::Label) {
                self.err(format!("{p}.title"), "required", "Links need a title.");
            }
            self.opt_text(&mut l.description, &format!("{p}.description"), lim::DESCRIPTION, Kind::Prose);
            match (&l.card, l.url.trim().is_empty()) {
                (Some(_), false) => self.err(format!("{p}.url"), "one_target", "A link row opens a web link or a card, not both."),
                (Some(cid), true) => {
                    l.card = Some(cid.trim().to_string());
                    if l.open.is_none() {
                        l.open = Some(OpenMode::Popup);
                    }
                    continue;
                }
                (None, true) => {
                    self.err(format!("{p}.url"), "required", "Give the link a `url`, or a `card` to open.");
                    continue;
                }
                (None, false) => {
                    if l.open.take().is_some() {
                        self.warn(format!("{p}.open"), "ignored", "`open` only applies to rows that open another card.");
                    }
                }
            }
            self.url(&mut l.url, &format!("{p}.url"));
            if l.url.starts_with("tel:") || l.url.starts_with("sms:") || l.url.starts_with("mailto:") {
                self.err(format!("{p}.url"), "use_contacts", "Phone and email go in `contacts`, not links.");
            }
        }
        if links.iter().filter(|l| l.featured).count() > 1 {
            self.err("links", "too_many", "Feature one link at most.");
        }
    }

    fn socials(&mut self, socials: &mut Vec<Social>) {
        // A network with no link isn't shown at all (no empty icons).
        let before = socials.len();
        socials.retain(|s| !s.url.trim().is_empty());
        if socials.len() < before {
            self.warn("socials", "empty_social", "Left out the social networks that had no link.");
        }
        if socials.len() > lim::SOCIALS {
            self.err("socials", "too_many", format!("Up to {} social links.", lim::SOCIALS));
        }
        let mut seen = HashSet::new();
        for (i, s) in socials.iter_mut().enumerate() {
            self.url(&mut s.url, &format!("socials[{i}].url"));
            if !seen.insert(s.network) {
                self.err(format!("socials[{i}]"), "duplicate_action", format!("{} is already on the card.", s.network.label()));
            }
        }
    }

    fn form(&mut self, c: &mut CardContent, t: &TemplateDef) {
        let wants_form = c.primary.iter().chain(c.secondary.iter()).any(|a| a.kind == ActionKind::Form)
            || c.blocks.iter().any(|b| b.kind() == BlockKind::Form);
        if wants_form && c.form.is_none() {
            let title = c
                .primary
                .iter()
                .chain(c.secondary.iter())
                .find(|a| a.kind == ActionKind::Form)
                .map(|a| a.label.clone())
                .unwrap_or_else(|| "Get in touch".into());
            self.warn("form", "default_form", "No form was sent, so a name and email form was added.");
            c.form = Some(LeadForm {
                title,
                intro: None,
                button: None,
                fields: FormFields::default(),
                consent: None,
                success: None,
                thank_you: None,
            });
        }
        let Some(f) = c.form.as_mut() else { return };
        if !self.text(&mut f.title, "form.title", lim::LABEL, Kind::Label) {
            self.err("form.title", "required", "The form needs a title.");
        }
        self.opt_text(&mut f.intro, "form.intro", lim::ITEM_TEXT, Kind::Prose);
        self.opt_text(&mut f.button, "form.button", lim::LABEL, Kind::Label);
        self.opt_text(&mut f.consent, "form.consent", lim::CONSENT, Kind::Prose);
        self.opt_text(&mut f.success, "form.success", lim::ITEM_TEXT, Kind::Prose);
        self.opt_text(&mut f.fields.topic_label, "form.fields.topic_label", lim::LABEL, Kind::Label);
        self.opt_text(&mut f.fields.link_label, "form.fields.link_label", lim::LABEL, Kind::Label);
        self.opt_text(&mut f.fields.message_label, "form.fields.message_label", lim::LABEL, Kind::Label);
        if f.fields.guests && !(1..=20).contains(&f.fields.max_guests) {
            self.err("form.fields.max_guests", "bad_number", "Guests can go from 1 to 20.");
        }
        if let Some(ty) = f.thank_you.as_mut() {
            *ty = ty.trim().to_string();
            if ty.is_empty() {
                f.thank_you = None;
            }
        }
        if !(f.fields.name || f.fields.email || f.fields.phone) {
            self.err("form.fields", "required", "Ask for at least an email or a phone number.");
        }
        if !(f.fields.email || f.fields.phone) {
            self.err("form.fields", "required", "Ask for an email or a phone number, or there's no way to reply.");
        }
        if f.fields.phone && f.consent.is_none() {
            f.consent = Some(self.ctx.default_sms_consent.clone());
            self.warn("form.consent", "default_consent", "Added the standard call and text consent line.");
        }
        // Inline templates need the spot; sheet templates don't use one.
        let has_spot = c.blocks.iter().any(|b| b.kind() == BlockKind::Form);
        match t.form {
            FormPlacement::Inline if !has_spot && t.allows(BlockKind::Form) => {
                c.blocks.push(Block::Form(FormSpot {}));
                c.blocks.sort_by_key(|b| t.block_rank(b.kind()));
            }
            FormPlacement::Sheet if has_spot => {
                c.blocks.retain(|b| b.kind() != BlockKind::Form);
                self.warn("blocks", "form_in_sheet", "This template opens the form as a sheet from the button.");
            }
            _ => {}
        }
    }

    /// One of each action. Today's ZaarHub card has "Get A Call Back" twice; this refuses that.
    fn duplicates(&mut self, c: &CardContent) {
        let mut labels: HashMap<String, String> = HashMap::new();
        let mut targets: HashMap<String, String> = HashMap::new();
        let mut check = |me: &mut Self, path: String, label: &str, target: Option<String>| {
            let nl = norm_label(label);
            if !nl.is_empty() {
                if let Some(first) = labels.get(&nl) {
                    me.err(&path, "duplicate_action", format!("\"{label}\" is already on the card at {first}."));
                } else {
                    labels.insert(nl, path.clone());
                }
            }
            if let Some(t) = target {
                if let Some(first) = targets.get(&t) {
                    me.err(&path, "duplicate_action", format!("This goes to the same place as {first}."));
                } else {
                    targets.insert(t, path);
                }
            }
        };
        if let Some(a) = &c.primary {
            check(self, "primary".into(), &a.label, action_target(a));
        }
        for (i, a) in c.secondary.iter().enumerate() {
            check(self, format!("secondary[{i}]"), &a.label, action_target(a));
        }
        for (i, l) in c.links.iter().enumerate() {
            let target = match &l.card {
                Some(id) => format!("card:{id}"),
                None => norm_target(&l.url),
            };
            check(self, format!("links[{i}]"), &l.title, Some(target));
        }
        // A contact row that repeats a button is fine (Call row + "Call me" button is common),
        // but a website row repeating a link is noise: warn.
        for (i, ct) in c.contacts.iter().enumerate() {
            if matches!(ct.kind, ContactKind::Website | ContactKind::Book) {
                let t = norm_target(&ct.value);
                if let Some(first) = targets.get(&t) {
                    let msg = format!("Same link as {first}. Consider removing one.");
                    self.warn(format!("contacts[{i}]"), "duplicate_link", msg);
                }
            }
        }
    }
}

fn action_target(a: &Action) -> Option<String> {
    match a.kind {
        ActionKind::Form => Some("form:".into()),
        ActionKind::Calendar => Some("calendar:".into()),
        ActionKind::Card => a.value.as_ref().map(|v| format!("card:{v}")),
        ActionKind::Reward => a.value.as_ref().map(|v| format!("reward:{v}")),
        ActionKind::Call => a.value.as_ref().map(|v| format!("tel:{v}")),
        ActionKind::Text => a.value.as_ref().map(|v| format!("sms:{v}")),
        ActionKind::Whatsapp => a.value.as_ref().map(|v| format!("wa:{v}")),
        ActionKind::Email => a.value.as_ref().map(|v| format!("mailto:{v}")),
        _ => a.value.as_deref().map(norm_target),
    }
}

/// Every card this card opens (buttons, link rows, the form's thank-you), as stored. The host
/// keeps this list per card (e.g. a `links_to` column) and passes it back in `Ctx::own_cards`.
pub fn card_refs(c: &CardContent) -> Vec<String> {
    let mut v: Vec<String> = refs_with_paths(c).into_iter().map(|(_, id)| id).collect();
    v.sort();
    v.dedup();
    v
}

fn refs_with_paths(c: &CardContent) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(a) = c.primary.as_ref().filter(|a| a.kind == ActionKind::Card) {
        if let Some(v) = &a.value {
            out.push(("primary.value".to_string(), v.clone()));
        }
    }
    for (i, a) in c.secondary.iter().enumerate() {
        if let (ActionKind::Card, Some(v)) = (a.kind, &a.value) {
            out.push((format!("secondary[{i}].value"), v.clone()));
        }
    }
    for (i, l) in c.links.iter().enumerate() {
        if let Some(v) = &l.card {
            out.push((format!("links[{i}].card"), v.clone()));
        }
    }
    if let Some(ty) = c.form.as_ref().and_then(|f| f.thank_you.as_ref()) {
        out.push(("form.thank_you".to_string(), ty.clone()));
    }
    out
}

/// Cards this card reads from but doesn't open (check-in -> RSVP card).
pub fn data_refs_with_paths(c: &CardContent) -> Vec<(String, String)> {
    c.blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| if let Block::CheckIn(x) = b { Some((format!("blocks[{i}].rsvp_card"), x.rsvp_card.clone())) } else { None })
        .collect()
}

fn set_ref(c: &mut CardContent, path: &str, id: &str) {
    if let Some(rest) = path.strip_prefix("blocks[") {
        if let Some(i) = rest.split(']').next().and_then(|n| n.parse::<usize>().ok()) {
            if let Some(Block::CheckIn(x)) = c.blocks.get_mut(i) {
                x.rsvp_card = id.to_string();
            }
        }
        return;
    }
    let idx = |key: &str| path.strip_prefix(key).and_then(|r| r.strip_prefix('[')).and_then(|r| r.split(']').next()).and_then(|n| n.parse::<usize>().ok());
    if path == "primary.value" {
        if let Some(a) = c.primary.as_mut() {
            a.value = Some(id.to_string());
        }
    } else if path == "form.thank_you" {
        if let Some(f) = c.form.as_mut() {
            f.thank_you = Some(id.to_string());
        }
    } else if let Some(i) = idx("secondary") {
        if let Some(a) = c.secondary.get_mut(i) {
            a.value = Some(id.to_string());
        }
    } else if let Some(i) = idx("links") {
        if let Some(l) = c.links.get_mut(i) {
            l.card = Some(id.to_string());
        }
    }
}

/// RFC 3339 to Unix seconds ("2027-03-12T18:30:00-05:00"). `None` if it isn't one.
/// A schedule bound in seconds: a date means the start of the day (from) or its end (until),
/// in UTC; a full RFC 3339 time is exact.
pub fn window_seconds(s: &str, end: bool) -> Option<i64> {
    if s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-' {
        let t = unix_seconds(&format!("{s}T00:00:00Z"))?;
        return Some(if end { t + 86_399 } else { t });
    }
    unix_seconds(s)
}

pub fn unix_seconds(s: &str) -> Option<i64> {
    if !is_rfc3339(s) {
        return None;
    }
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, sec) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19).unwrap_or(0));
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut t = days * 86400 + h * 3600 + mi * 60 + sec;
    let tail = &s[19..];
    let tz = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if tz.eq_ignore_ascii_case("z") {
        return Some(t);
    }
    let sign = match tz.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let oh: i64 = tz.get(1..3)?.parse().ok()?;
    let om: i64 = tz.get(4..6)?.parse().ok()?;
    t -= sign * (oh * 3600 + om * 60);
    Some(t)
}

// ------------------------------------------------------------------ helpers (pub for reuse)

pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn norm_label(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

pub fn norm_target(u: &str) -> String {
    let u = u.trim().to_ascii_lowercase();
    let u = u.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    u.trim_end_matches('/').to_string()
}

fn contains_markup(s: &str) -> bool {
    let b = s.as_bytes();
    b.windows(2).any(|w| w[0] == b'<' && (w[1].is_ascii_alphabetic() || w[1] == b'/' || w[1] == b'!'))
        || s.to_ascii_lowercase().contains("javascript:")
}

fn is_emojiish(c: char) -> bool {
    let u = c as u32;
    (0x1F000..=0x1FAFF).contains(&u)
        || (0x2600..=0x27BF).contains(&u)
        || (0x2190..=0x21FF).contains(&u)
        || (0x2B00..=0x2BFF).contains(&u)
        || (0xFE00..=0xFE0F).contains(&u)
        || u == 0x200D
        || u == 0x20E3
}

/// Removes emoji, arrows and bullets from the start of a label ("📞 Call" -> "Call").
pub fn strip_leading_symbols(s: &str) -> String {
    let t = s.trim_start_matches(|c: char| is_emojiish(c) || c.is_whitespace() || "•·-–—|>»".contains(c));
    t.trim().to_string()
}

/// "LEAVE YOUR NUMBER, I'LL CALL YOU BACK" -> true. Short acronyms ("CRM", "FAQ") -> false.
pub fn is_shouting(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < 8 {
        return false;
    }
    let words = s.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphabetic())).count();
    words >= 2 && letters.iter().all(|c| !c.is_lowercase())
}

pub fn sentence_case(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut cap = true;
    for w in lower.split(' ') {
        if !out.is_empty() {
            out.push(' ');
        }
        // Keep "I" and "I'll" capital.
        if w == "i" || w.starts_with("i'") || w.starts_with("i’") {
            let mut c = w.chars();
            out.push('I');
            out.extend(c.by_ref().skip(1));
            cap = false;
            continue;
        }
        let mut chars = w.chars();
        if cap {
            if let Some(f) = chars.next() {
                out.extend(f.to_uppercase());
                out.extend(chars);
                cap = w.ends_with(['.', '!', '?']);
                continue;
            }
        }
        out.push_str(w);
        cap = w.ends_with(['.', '!', '?']);
    }
    out
}

const STREET_WORDS: &[&str] = &[
    "st", "street", "ave", "avenue", "av", "rd", "road", "blvd", "boulevard", "dr", "drive", "ln", "lane", "way",
    "ct", "court", "pl", "place", "hwy", "highway", "pkwy", "parkway", "cir", "circle", "ter", "terrace", "trl",
    "trail", "suite", "ste", "apt", "unit", "floor",
];

/// "123 Main St", "4500 N Orange Blossom Trl", "PO Box 12". Not "24/7", "3 ways", "10 yrs".
pub fn looks_like_street_address(s: &str) -> bool {
    let words: Vec<String> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(|w| w.trim_matches(|c: char| c == '.' || c == '#').to_ascii_lowercase())
        .collect();
    for (i, w) in words.iter().enumerate() {
        if (w == "po" || w == "p.o")
            && words.get(i + 1).map(|n| n == "box").unwrap_or(false) {
                return true;
            }
        let is_number = w.len() <= 6 && !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
        if is_number {
            // A street name of 1 to 3 words, then a street word.
            for gap in 1..=4 {
                if let Some(n) = words.get(i + gap) {
                    if STREET_WORDS.contains(&n.as_str()) && gap >= 2 {
                        return true;
                    }
                    if n.chars().all(|c| c.is_ascii_digit()) {
                        break;
                    }
                }
            }
        }
    }
    false
}

/// Adds `https://` when there's no scheme; refuses `javascript:`, `data:` and friends.
pub fn normalize_url(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("Link is empty.".into());
    }
    if s.contains(char::is_whitespace) {
        return Err(format!("`{s}` has spaces; that isn't a link."));
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let host = lower.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
        if !host.contains('.') && !host.starts_with("localhost") {
            return Err(format!("`{s}` has no domain."));
        }
        return Ok(s.to_string());
    }
    if lower.starts_with("tel:") || lower.starts_with("sms:") || lower.starts_with("mailto:") {
        return Ok(s.to_string());
    }
    if lower.contains(':') && !lower.contains("://") && !lower.split(':').nth(1).map(|p| p.chars().all(|c| c.is_ascii_digit() || c == '/')).unwrap_or(false) {
        return Err(format!("`{s}` isn't a web link."));
    }
    if lower.contains("://") {
        return Err(format!("`{s}` isn't a web link."));
    }
    let host = lower.split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c)) {
        return Ok(format!("https://{s}"));
    }
    Err(format!("`{s}` isn't a web link."))
}

pub fn is_email(e: &str) -> bool {
    let mut parts = e.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !e.contains(char::is_whitespace)
        && domain.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// To E.164. `default_cc` is used for numbers typed without `+` ("407 555 0142" -> +14075550142).
pub fn normalize_phone(raw: &str, default_cc: &str) -> Option<String> {
    let s = raw.trim().trim_start_matches("tel:").trim_start_matches("sms:");
    let has_plus = s.starts_with('+');
    let has_00 = s.starts_with("00");
    if s.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let full = if has_plus {
        digits
    } else if has_00 {
        digits[2..].to_string()
    } else if default_cc == "1" && digits.len() == 11 && digits.starts_with('1') {
        digits
    } else if default_cc == "1" && digits.len() == 10 {
        format!("1{digits}")
    } else if default_cc != "1" {
        format!("{default_cc}{}", digits.trim_start_matches('0'))
    } else {
        return None;
    };
    if !(8..=15).contains(&full.len()) || full.starts_with('0') {
        return None;
    }
    if full.starts_with('1') && full.len() != 11 {
        return None;
    }
    Some(format!("+{full}"))
}

/// "+14075550142" -> "(407) 555-0142"; other countries keep E.164 with spaces.
pub fn display_phone(e164: &str) -> String {
    let d: String = e164.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() == 11 && d.starts_with('1') {
        return format!("({}) {}-{}", &d[1..4], &d[4..7], &d[7..]);
    }
    let mut out = String::from("+");
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (i == 2 || (i > 2 && (i - 2) % 3 == 0)) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn is_map_link(u: &str) -> bool {
    let t = norm_target(u);
    t.starts_with("google.com/maps")
        || t.starts_with("maps.google.")
        || t.starts_with("maps.app.goo.gl")
        || t.starts_with("goo.gl/maps")
        || t.starts_with("maps.apple.com")
        || t.starts_with("waze.com")
}

fn is_google_review_link(u: &str) -> bool {
    let t = norm_target(u);
    t.starts_with("g.page/") || t.starts_with("search.google.com/local/writereview") || t.starts_with("google.com/maps")
        || t.starts_with("maps.app.goo.gl") || t.starts_with("goo.gl/maps") || t.starts_with("maps.google.")
}

fn is_media_host(u: &str) -> bool {
    let t = norm_target(u);
    ["youtube.com", "youtu.be", "m.youtube.com", "vimeo.com", "open.spotify.com", "soundcloud.com", "podcasts.apple.com", "music.apple.com"]
        .iter()
        .any(|h| t.starts_with(h))
}

fn is_rfc3339(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20 {
        return false;
    }
    let digit = |i: usize| b.get(i).map(|c| c.is_ascii_digit()).unwrap_or(false);
    (0..4).all(digit)
        && b[4] == b'-'
        && digit(5)
        && digit(6)
        && b[7] == b'-'
        && digit(8)
        && digit(9)
        && (b[10] == b'T' || b[10] == b't')
        && digit(11)
        && digit(12)
        && b[13] == b':'
        && digit(14)
        && digit(15)
        && (s.ends_with('Z') || s.ends_with('z') || s[19..].contains(['+', '-']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones() {
        assert_eq!(normalize_phone("+14075836225", "1").as_deref(), Some("+14075836225"));
        assert_eq!(normalize_phone("(407) 583-6225", "1").as_deref(), Some("+14075836225"));
        assert_eq!(normalize_phone("1-407-583-6225", "1").as_deref(), Some("+14075836225"));
        assert_eq!(normalize_phone("+44 20 7946 0958", "1").as_deref(), Some("+442079460958"));
        assert_eq!(normalize_phone("555-0142", "1"), None);
        assert_eq!(normalize_phone("call me", "1"), None);
        assert_eq!(display_phone("+14075836225"), "(407) 583-6225");
    }

    #[test]
    fn dates() {
        assert_eq!(unix_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_seconds("2027-03-12T18:30:00-05:00"), Some(1804894200));
        assert_eq!(unix_seconds("2027-03-12"), None);
    }

    #[test]
    fn addresses() {
        assert!(looks_like_street_address("123 Main St"));
        assert!(looks_like_street_address("Visit us at 4500 N Orange Blossom Trl, Orlando"));
        assert!(looks_like_street_address("PO Box 12"));
        assert!(!looks_like_street_address("Open 24/7, 3 ways to book"));
        assert!(!looks_like_street_address("18 yrs leading ops"));
        assert!(!looks_like_street_address("1 Way to grow"));
        assert!(!looks_like_street_address("Winter Park, FL"));
    }

    #[test]
    fn text_fixes() {
        assert!(is_shouting("LEAVE YOUR NUMBER, I'LL CALL YOU BACK"));
        assert!(!is_shouting("CRM"));
        assert_eq!(sentence_case("LEAVE YOUR NUMBER, I'LL CALL YOU BACK"), "Leave your number, I'll call you back");
        assert_eq!(strip_leading_symbols("📞 Call me"), "Call me");
        assert_eq!(strip_leading_symbols("➡️ Next"), "Next");
        assert_eq!(normalize_url("zaarhub.com").unwrap(), "https://zaarhub.com");
        assert!(normalize_url("javascript:alert(1)").is_err());
        assert!(normalize_url("data:text/html,hi").is_err());
    }
}
