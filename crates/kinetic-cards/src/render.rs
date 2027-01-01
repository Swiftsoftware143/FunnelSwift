//! Server-side rendering. One function, `render_page`, turns content into the public page.
//!
//! The page is built from the same handful of components on every template:
//! button (`kc-btn`), row (`kc-row`), tile (`kc-tile`), chip (`kc-chip`), section (`kc-sec`)
//! and form (`kc-form`). Section order is fixed (see `catalog::Layout`). There are no inline
//! `style` attributes anywhere: every look comes from `assets/kinetic.css` and the theme tokens.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::catalog::{self, ContactStyle, FormPlacement, GalleryStyle, HeaderStyle, Layout, TemplateDef};
use crate::model::*;
use crate::theme::{brand_css, ThemeId};
use crate::validate::display_phone;

/// Where the stylesheet and script come from.
#[derive(Debug, Clone)]
pub enum Assets {
    /// `<link>` and `<script src>`; the host serves `CSS` and `JS` at these URLs (cacheable).
    Linked { css_url: String, js_url: String },
    /// Everything inside the page (previews, exports, the gallery file).
    Inline,
    /// Neither (the caller injects them, e.g. the gallery's iframes).
    None,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub assets: Assets,
    /// Public address of this card, for `og:url` and the canonical link.
    pub page_url: Option<String>,
    /// Save contact target, e.g. `/c/david/contact.vcf`.
    pub vcard_url: String,
    /// Where the lead form posts, e.g. `/c/david/lead`.
    pub lead_url: String,
    pub privacy_url: Option<String>,
    pub terms_url: Option<String>,
    /// "Powered by FunnelSwift · Claim your own ..." link. `None` hides it (paid plans).
    pub claim_url: Option<String>,
    pub brand_name: String,
    /// Trusted HTML from the host only (its analytics tag). Never user or agent content.
    pub extra_head_html: Option<String>,
    pub lang: String,
    /// The no-JS form post came back OK: show the success message.
    pub form_sent: bool,
    /// Other cards of the same account that this card opens, by card id. The host fills this
    /// (see `validate::card_refs`). A button whose card is missing here isn't shown.
    pub cards: HashMap<String, LinkedCard>,
    /// Add to calendar target, e.g. `/e/mixer/event.ics`.
    pub ics_url: String,
    /// Rendering inside a pop-up sheet on another card: no footer badge, no page background.
    pub embed: bool,
    /// Book a call: the next open times and the booking page, from CoreSwift (host fills it).
    pub booking: Option<BookingView>,
    /// IncentiveSwift campaign id -> the campaign's claim page (already tagged with the card).
    /// A reward whose campaign isn't here shows "This offer isn't available right now."
    pub rewards: HashMap<String, String>,
    /// A message the server sets after a form (check-in result). Replaces the success line.
    pub notice: Option<String>,
    /// Review request, no-JS path: the stars picked (`?rate=n`).
    pub review_rating: Option<u8>,
    /// The visitor already said yes to the age gate (`?age_ok=1`, the no-JavaScript path).
    pub age_ok: bool,
    /// Optional icon set for the round social icons: network -> inline SVG (trusted, from the
    /// host's own licensed set, e.g. Simple Icons). Missing networks use short letters.
    pub social_icons: HashMap<Network, String>,
    /// Now, in Unix seconds. Set it on the live card: buttons and rows with a schedule only
    /// show inside their dates. `None` shows everything (editor preview).
    pub now: Option<i64>,
    /// UTM tags the visitor arrived with (`?utm_source=...`). Passed on to cards this card
    /// opens, and put in the form so the lead keeps them.
    pub incoming_utm: Vec<(String, String)>,
    /// Where taps are counted (`{public}/{slug}/tap`). `None` = not counted.
    pub tap_url: Option<String>,
    /// Load the chosen Google font (`typeface`). Off = the same look with system fonts.
    pub web_fonts: bool,
    /// The account's Privacy Policy and Terms text. When set (or the card has its own), the
    /// footer links open them in a pop-up over the card instead of going to `privacy_url` /
    /// `terms_url`. Empty fields fall back to the default text.
    pub legal: Option<crate::legal::LegalTexts>,
    /// The account's brand palette (2-3 hex colours). Fills every colour the card doesn't set,
    /// unless the card has `ignore_palette`. `None` = no palette.
    pub palette: Option<Vec<String>>,
    /// Link-preview image candidates the HOST knows and the crate cannot: the workspace's site
    /// social image (`site_meta.og_image`), then the auto-generated card-preview URL
    /// (`/api/v1/public/card-preview/<slug>.png?t=…&v=…`). Tried in order AFTER the card's own
    /// pictures (share image → first photo block → cover → avatar → logo) by `pick_share_image`,
    /// so a card with no picture of its own still previews as itself. Raw values: a root-relative
    /// path is resolved against the origin of `page_url`.
    pub og_image_fallbacks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BookingView {
    /// The calendar's booking page (all times).
    pub url: String,
    /// The next few open times, already in the card owner's time zone.
    pub slots: Vec<BookingSlot>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BookingSlot {
    /// e.g. "Tue, Jan 5 · 10:00 AM".
    pub label: String,
    /// Booking page with this time picked.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedCard {
    /// Full page, e.g. `/e/spring-mixer`.
    pub url: String,
    /// The same card for the pop-up, e.g. `/e/spring-mixer?embed=1`.
    pub embed_url: String,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            assets: Assets::Inline,
            palette: None,
            og_image_fallbacks: Vec::new(),
            page_url: None,
            vcard_url: "contact.vcf".into(),
            lead_url: "lead".into(),
            privacy_url: None,
            terms_url: None,
            claim_url: Some("https://funnelswift.net".into()),
            brand_name: "FunnelSwift".into(),
            extra_head_html: None,
            lang: "en".into(),
            form_sent: false,
            cards: HashMap::new(),
            ics_url: "event.ics".into(),
            embed: false,
            booking: None,
            rewards: HashMap::new(),
            notice: None,
            review_rating: None,
            social_icons: HashMap::new(),
            now: None,
            age_ok: false,
            incoming_utm: Vec::new(),
            tap_url: None,
            web_fonts: true,
            legal: None,
        }
    }
}

pub const CSS: &str = include_str!("../assets/kinetic.css");
pub const JS: &str = include_str!("../assets/kinetic.js");
/// The editor's section list (reorder, add at the bottom, remove). For the editor page only.
pub const EDITOR_JS: &str = include_str!("../assets/kinetic-editor.js");
pub const EDITOR_CSS: &str = include_str!("../assets/kinetic-editor.css");
/// Instant preview for the editor: the glue script and the WebAssembly build of this crate
/// (rebuild with `cargo build --release --target wasm32-unknown-unknown` in wasm-preview/ and
/// copy kinetic_preview.wasm to assets/kinetic-preview.wasm).
pub const PREVIEW_JS: &str = include_str!("../assets/kinetic-preview.js");
pub const PREVIEW_WASM: &[u8] = include_bytes!("../assets/kinetic-preview.wasm");

/// Plain name of a section, for the editor list.
pub fn section_label(key: &str) -> &'static str {
    match key {
        "buttons" => "Buttons",
        "contacts" => "Contact rows",
        "links" => "Links",
        "socials" => "Social links",
        "stats" => "Numbers",
        "tags" => "Tags",
        "features" => "Features",
        "gallery" => "Photos",
        "media" => "Video or music",
        "schedule" => "Schedule",
        "countdown" => "Countdown",
        "offer" => "Price",
        "pricing" => "Pricing",
        "testimonials" => "Testimonials",
        "logos" => "Logos",
        "people" => "People",
        "steps" => "Steps",
        "faq" => "Questions",
        "products" => "Products",
        "progress" => "Progress bar",
        "rating" => "Star rating",
        "quiz" => "Quiz",
        "roi_calculator" => "ROI calculator",
        "event" => "Event details",
        "claim" => "Claim reward",
        "review" => "Review stars",
        "check_in" => "Check-in",
        "booking" => "Book a call",
        "form" => "Form",
        _ => "Section",
    }
}

/// The shared stylesheet with all 8 themes appended. Serve this as `kinetic.css`.
pub fn stylesheet() -> String {
    let mut s = String::with_capacity(CSS.len() + 4096);
    s.push_str(CSS);
    s.push_str("\n/* themes */\n");
    s.push_str(&crate::theme::all_themes_css());
    s
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// Only http(s), tel, sms and mailto links reach an `href`. Anything else becomes `#`.
fn href(u: &str) -> String {
    let l = u.trim().to_ascii_lowercase();
    if l.starts_with("https://") || l.starts_with("http://") || l.starts_with("tel:") || l.starts_with("sms:") || l.starts_with("mailto:") || l.starts_with('/') || l.starts_with('#') || !l.contains(':') {
        esc(u.trim())
    } else {
        "#".into()
    }
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| w.chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false)).collect();
    let pick: Vec<&str> = match words.len() {
        0 => vec![],
        1 => vec![words[0]],
        _ => vec![words[0], words[words.len() - 1]],
    };
    pick.iter().filter_map(|w| w.chars().next()).flat_map(|c| c.to_uppercase()).collect()
}

/// An image, or a soft placeholder for the catalog's `sample:` pictures.
fn img(url: &str, alt: &str, class: &str) -> String {
    if let Some(key) = url.strip_prefix("sample:") {
        let n = key.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 6;
        format!("<span class=\"kc-ph kc-ph--{n} {class}\" role=\"img\" aria-label=\"{}\"></span>", esc(if alt.is_empty() { "Sample image" } else { alt }))
    } else {
        format!("<img class=\"{class}\" src=\"{}\" alt=\"{}\" loading=\"lazy\" decoding=\"async\">", href(url), esc(alt))
    }
}

// ------------------------------------------------------------------- icons

fn svg(paths: &str) -> String {
    format!("<svg class=\"kc-svg\" viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\">{paths}</svg>")
}

pub fn icon(i: Icon) -> String {
    let p = match i {
        Icon::Phone => "<path d=\"M5 4h3l2 5-2.2 1.3a11 11 0 0 0 5.9 5.9L15 14l5 2v3a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2z\"/>",
        Icon::Chat => "<path d=\"M4 5h16v11H9l-5 4z\"/>",
        Icon::Mail => "<rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"2\"/><path d=\"M3.5 7l8.5 6 8.5-6\"/>",
        Icon::Globe => "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M3 12h18M12 3c3 3.2 3 14.8 0 18M12 3c-3 3.2-3 14.8 0 18\"/>",
        Icon::Calendar => "<rect x=\"4\" y=\"5\" width=\"16\" height=\"15\" rx=\"2\"/><path d=\"M4 10h16M9 3v4M15 3v4\"/>",
        Icon::Map => "<path d=\"M12 21s-7-6.2-7-11.5a7 7 0 0 1 14 0C19 14.8 12 21 12 21z\"/><circle cx=\"12\" cy=\"9.5\" r=\"2.5\"/>",
        Icon::Download => "<path d=\"M12 4v11M7 10l5 5 5-5M5 20h14\"/>",
        Icon::Link => "<path d=\"M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1\"/>",
        Icon::Play => "<path d=\"M8 5l11 7-11 7z\"/>",
        Icon::Music => "<path d=\"M9 18V5l11-2v13\"/><circle cx=\"6\" cy=\"18\" r=\"3\"/><circle cx=\"17\" cy=\"16\" r=\"3\"/>",
        Icon::Mic => "<rect x=\"9\" y=\"3\" width=\"6\" height=\"11\" rx=\"3\"/><path d=\"M5 11a7 7 0 0 0 14 0M12 18v3\"/>",
        Icon::Book => "<path d=\"M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2zM5 18a2 2 0 0 1 2-2h12\"/>",
        Icon::Cart => "<path d=\"M3 4h2l2.4 11h10.2L20 7H6.5\"/><circle cx=\"9\" cy=\"19.5\" r=\"1.5\"/><circle cx=\"17\" cy=\"19.5\" r=\"1.5\"/>",
        Icon::Star => "<path d=\"M12 3l2.7 5.6 6.1.8-4.5 4.2 1.1 6.1L12 16.8l-5.4 2.9 1.1-6.1-4.5-4.2 6.1-.8z\"/>",
        Icon::Gift => "<rect x=\"3\" y=\"8\" width=\"18\" height=\"4\" rx=\"1\"/><path d=\"M5 12v8h14v-8M12 8v12M12 8C10 4 6.5 4.5 7 7c.3 1.3 5 1 5 1zm0 0c2-4 5.5-3.5 5-1-.3 1.3-5 1-5 1z\"/>",
        Icon::Briefcase => "<rect x=\"3\" y=\"7\" width=\"18\" height=\"13\" rx=\"2\"/><path d=\"M9 7V5h6v2M3 12.5h18\"/>",
        Icon::User => "<circle cx=\"12\" cy=\"8\" r=\"4\"/><path d=\"M4 21a8 8 0 0 1 16 0\"/>",
        Icon::Chart => "<path d=\"M4 20V11M10 20V5M16 20v-6M2 20h20\"/>",
        Icon::Sparkle => "<path d=\"M12 3l1.9 5.8L20 11l-6.1 2.2L12 19l-1.9-5.8L4 11l6.1-2.2z\"/>",
        Icon::Heart => "<path d=\"M12 20s-8-4.9-8-10.6A4.4 4.4 0 0 1 12 7a4.4 4.4 0 0 1 8 2.4C20 15.1 12 20 12 20z\"/>",
        Icon::Ticket => "<path d=\"M3 7h18v3a2 2 0 0 0 0 4v3H3v-3a2 2 0 0 0 0-4z\"/><path d=\"M14 7v10\"/>",
        Icon::Home => "<path d=\"M3 11l9-7 9 7v9h-6v-6H9v6H3z\"/>",
        Icon::Check => "<path d=\"M5 12.5l4.5 4.5L19 7\"/>",
    };
    svg(p)
}

fn chev() -> String {
    "<svg class=\"kc-chev\" viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M9 6l6 6-6 6\"/></svg>".into()
}

fn check_svg() -> String {
    svg("<path d=\"M5 12.5l4.5 4.5L19 7\"/>")
}

fn save_svg() -> String {
    svg("<rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"2\"/><circle cx=\"9\" cy=\"11\" r=\"2.2\"/><path d=\"M5.8 16.5a3.4 3.4 0 0 1 6.4 0M14.5 10h4M14.5 14h4\"/>")
}

fn contact_icon(k: ContactKind) -> Icon {
    match k {
        ContactKind::Call => Icon::Phone,
        ContactKind::Text | ContactKind::Whatsapp => Icon::Chat,
        ContactKind::Email => Icon::Mail,
        ContactKind::Website => Icon::Globe,
        ContactKind::Book => Icon::Calendar,
        ContactKind::Directions => Icon::Map,
    }
}

/// Picks an icon from the link when none is set.
fn guess_icon(u: &str) -> Icon {
    let t = crate::validate::norm_target(u);
    if t.contains("youtube") || t.contains("vimeo") || t.contains("twitch") {
        Icon::Play
    } else if t.contains("spotify") || t.contains("music.apple") || t.contains("soundcloud") {
        Icon::Music
    } else if t.contains("podcast") {
        Icon::Mic
    } else if t.ends_with(".pdf") {
        Icon::Download
    } else if t.contains("calendly") || t.contains("/book") || t.contains("cal.com") {
        Icon::Calendar
    } else if t.contains("shop") || t.contains("store") || t.contains("/p/") {
        Icon::Cart
    } else {
        Icon::Globe
    }
}

// -------------------------------------------------------------- page

/// Scheme + host of a public page URL, e.g. `https://kntcrd.com/<user>/<slug>` →
/// `https://kntcrd.com`. Anything that isn't an absolute http(s) URL comes back unchanged.
pub fn origin_of(url: &str) -> String {
    for scheme in ["https://", "http://"] {
        if let Some(rest) = url.strip_prefix(scheme) {
            let host = rest.split('/').next().unwrap_or("kntcrd.com");
            return format!("{scheme}{host}");
        }
    }
    url.to_string()
}

/// Turn one raw share-image value into a URL a social crawler can fetch, on the card's own
/// canonical `origin`: an absolute `http(s)` URL is kept as-is, a protocol-relative `//host/…`
/// gets the origin's scheme, and a root-relative path (`/api/v1/public/block-image/<id>` — what
/// the editor stores) is joined to `origin`. Empty ⇒ `None`.
pub fn absolute_share_url(origin: &str, raw: &str) -> Option<String> {
    let p = raw.trim();
    if p.is_empty() {
        return None;
    }
    if p.starts_with("https://") || p.starts_with("http://") {
        Some(p.to_string())
    } else if let Some(rest) = p.strip_prefix("//") {
        let scheme = origin.split("://").next().filter(|s| *s == "http" || *s == "https").unwrap_or("https");
        Some(format!("{scheme}://{rest}"))
    } else if p.starts_with('/') {
        Some(format!("{origin}{p}"))
    } else {
        Some(p.to_string())
    }
}

/// THE link-preview image chain (kanban t_94bee226 + t_d8d5aa4b), shared by the legacy block
/// renderer and the v2 crate renderer so the two cannot drift: the first non-empty candidate
/// wins, resolved to an absolute URL on the card's canonical `origin`. Candidates are in
/// priority order — the owner's share image, the first page photo, the profile picture, the
/// logo, the workspace's site social image, then the generated card-preview picture.
pub fn pick_share_image(origin: &str, candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .and_then(|s| absolute_share_url(origin, s))
}

/// The first photo the card's own BLOCKS carry — the v2 twin of the legacy
/// `card_blocks::share_image` (a gallery photo, a person's photo, a product image, a logo
/// image), in the order the blocks appear.
pub fn block_photo(c: &CardContent) -> Option<&str> {
    fn non_empty(u: &str) -> Option<&str> {
        (!u.trim().is_empty()).then_some(u)
    }
    for b in &c.blocks {
        let found = match b {
            Block::Gallery(x) => x.items.iter().find_map(|i| non_empty(&i.url)),
            Block::People(x) => x.items.iter().find_map(|p| p.photo.as_deref().and_then(non_empty)),
            Block::Products(x) => x.items.iter().find_map(|p| p.image.as_deref().and_then(non_empty)),
            Block::Logos(x) => x.items.iter().find_map(|i| non_empty(&i.url)),
            _ => None,
        };
        if let Some(u) = found {
            return Some(u);
        }
    }
    None
}

/// The link-preview image for this card, resolved on the origin of `page_url` (the canonical
/// address the host passed in). Chain: share image → first photo block → cover → avatar → logo
/// → host fallbacks (site social image, generated card-preview URL).
pub fn share_image_for(c: &CardContent, o: &RenderOptions) -> Option<String> {
    let origin = o.page_url.as_deref().map(origin_of).unwrap_or_default();
    let mut cands: Vec<&str> = Vec::new();
    cands.extend(c.share.image_url.as_deref());
    cands.extend(block_photo(c));
    cands.extend(c.header.cover_url.as_deref());
    cands.extend(c.header.avatar_url.as_deref());
    cands.extend(c.header.logo_url.as_deref());
    cands.extend(o.og_image_fallbacks.iter().map(String::as_str));
    pick_share_image(&origin, &cands)
}

/// Renders the public page for one card. Content should have passed `validate`; rendering is
/// still safe if it hasn't (everything is escaped and only safe links reach an `href`).
pub fn render_page(c: &CardContent, o: &RenderOptions) -> String {
    let prepared = prepare(c, o);
    let c = &prepared;
    let o_in;
    let o = if o.incoming_utm.is_empty() {
        o
    } else {
        // Cards this one opens get the visitor's UTM tags too.
        let mut x = o.clone();
        let q: String = o.incoming_utm.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        for lc in x.cards.values_mut() {
            lc.url = with_query(&lc.url, &q);
            lc.embed_url = with_query(&lc.embed_url, &q);
        }
        o_in = x;
        &o_in
    };
    let t = catalog::template(&c.template).unwrap_or_else(|| catalog::template("blank_biz_card").expect("catalog has blank_biz_card"));
    let theme = c.theme.unwrap_or(t.default_theme);
    let mut h = String::with_capacity(24 * 1024);

    let title = match (&c.header.title, &c.header.org) {
        (Some(ti), Some(org)) => format!("{} · {} · {}", c.header.name, ti, org),
        (Some(x), None) | (None, Some(x)) => format!("{} · {}", c.header.name, x),
        _ => c.header.name.clone(),
    };
    let title = c.share.title.clone().unwrap_or(title);
    let desc = c.share.description.clone().or_else(|| c.header.tagline.clone()).or_else(|| c.header.about.clone()).unwrap_or_default();
    let og_img = share_image_for(c, o);

    let _ = write!(
        h,
        "<!doctype html>\n<html lang=\"{lang}\" data-kc-theme=\"{theme}\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\n\
<title>{title}</title>\n<meta name=\"description\" content=\"{desc}\">\n\
<meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{desc}\">\n",
        lang = esc(&o.lang),
        theme = theme.as_str(),
        title = esc(&title),
        desc = esc(&desc),
    );
    if let Some(u) = &o.page_url {
        let _ = writeln!(h, "<link rel=\"canonical\" href=\"{0}\">\n<meta property=\"og:url\" content=\"{0}\">", href(u));
    }
    let _ = writeln!(h, "<meta name=\"twitter:card\" content=\"summary_large_image\">");
    if let Some(u) = &og_img {
        let _ = writeln!(h, "<meta property=\"og:image\" content=\"{0}\">\n<meta name=\"twitter:image\" content=\"{0}\">", href(u));
    }
    let t_tok = theme.tokens();
    let _ = writeln!(h, "<meta name=\"theme-color\" content=\"{}\">", t_tok.bg_top);
    match &o.assets {
        Assets::Linked { css_url, js_url } => {
            let _ = writeln!(h, "<link rel=\"stylesheet\" href=\"{}\">\n<script src=\"{}\" defer></script>", href(css_url), href(js_url));
        }
        Assets::Inline => {
            let _ = writeln!(h, "<style>{}</style>", stylesheet());
        }
        Assets::None => {}
    }
    let brand = brand_css(&t_tok, c.brand_color.as_deref());
    if !brand.is_empty() {
        let _ = writeln!(h, "<style>{brand}</style>");
    }
    let eff = crate::theme::effective_colors(&t_tok, c, o.palette.as_deref());
    let own = crate::theme::colors_css(&t_tok, c.brand_color.as_deref(), &eff);
    if !own.is_empty() {
        let _ = writeln!(h, "<style>{own}</style>");
    }
    let sel = format!("[data-kc-theme=\"{}\"]", theme.as_str());
    if let Some(tf) = c.typeface {
        let (head, body, google) = tf.stacks();
        if let (Some(g), true) = (google, o.web_fonts) {
            let _ = writeln!(h, "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>\n<link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family={g}&amp;display=swap\">");
        }
        let _ = writeln!(h, "<style>{sel}{{--kc-font-head:{head};--kc-font-body:{body}}}</style>");
    }
    match c.button_shape {
        Some(ButtonShape::Pill) => { let _ = writeln!(h, "<style>{sel} .kc-btn{{border-radius:999px}}</style>"); }
        Some(ButtonShape::Square) => { let _ = writeln!(h, "<style>{sel} .kc-btn{{border-radius:6px}}</style>"); }
        _ => {}
    }
    h.push_str("<noscript><style>dialog#kc-form,dialog.kc-legal-sheet{display:block;position:static;margin:0 auto;border-radius:var(--kc-radius)}</style></noscript>\n");
    if let Some(x) = &o.extra_head_html {
        h.push_str(x);
        h.push('\n');
    }
    let _ = write!(
        h,
        "</head>\n<body class=\"kc\" data-kc-layout=\"{}\" data-kc-template=\"{}\" data-kc-header=\"{}\"{}{}>\n<main class=\"kc-page\">\n",
        t.layout.as_str(),
        esc(&t.id),
        header_class(t.header),
        if t.motion && !o.embed { " data-kc-motion" } else { "" },
        o.tap_url.as_ref().map(|u| format!(" data-kc-tap-url=\"{}\"", href(u))).unwrap_or_default()
    );
    if o.embed {
        h = h.replacen("<html lang=", "<html data-kc-embed lang=", 1);
    }
    if let (Some(g), false) = (c.age_gate, o.age_ok || o.embed) {
        let y = g.years();
        let _ = writeln!(
            h,
            "<div class=\"kc-gate\" id=\"kc-gate\" data-kc-gate=\"{y}\" role=\"dialog\" aria-modal=\"true\" aria-labelledby=\"kc-gate-q\">\
<div class=\"kc-gate-box\"><p class=\"kc-gate-badge\">{y}+</p><h2 id=\"kc-gate-q\">This page is for people {y} and over.</h2><p>Are you {y} or older?</p>\
<div class=\"kc-gate-actions\"><a class=\"kc-btn kc-btn--primary\" href=\"?age_ok=1\" data-kc-gate-yes><span>Yes, I'm {y} or older</span></a>\
<button class=\"kc-btn kc-btn--secondary\" type=\"button\" data-kc-gate-no><span>No</span></button></div>\
<p class=\"kc-gate-no\" data-kc-gate-bye hidden>Sorry, this page isn't for you yet. Thanks for stopping by.</p></div></div>"
        );
    }

    // 1. header
    header(&mut h, c, t);
    // 2 to 6: the middle of the card, in the owner's order (or the template's). Each section
    // sits in a `kc-slot` (display: contents, so it changes nothing about the layout) so the
    // editor can move it.
    let seq = section_sequence(c, t);
    let placed = |g: &str| -> Vec<usize> { seq.iter().filter_map(|k| item_key(k)).filter(|(x, _)| *x == g).map(|(_, n)| n).collect() };
    let (pc, pl) = (placed("contacts"), placed("links"));
    // Rows next to each other share one list, so the locked look holds whatever the order.
    let mut runs: Vec<(String, Vec<String>)> = Vec::new();
    for key in &seq {
        let kind = item_key(key).map(|(g, _)| g.to_string()).unwrap_or_else(|| key.clone());
        match runs.last_mut() {
            Some((k, keys)) if (kind == "contacts" || kind == "links") && *k == kind => keys.push(key.clone()),
            _ => runs.push((kind, vec![key.clone()])),
        }
    }
    for (kind, keys) in runs {
        let key = keys[0].clone();
        let pick = |n: usize, placed: &[usize]| -> Vec<usize> {
            keys.iter().flat_map(|k| match item_key(k) {
                Some((_, i)) => vec![i],
                None => (0..n).filter(|i| !placed.contains(i)).collect(),
            }).collect()
        };
        let mut part = String::new();
        match kind.as_str() {
            "buttons" => actions(&mut part, c, t, o),
            "contacts" => {
                let mut cc = c.clone();
                cc.contacts = pick(c.contacts.len(), &pc).into_iter().filter_map(|i| c.contacts.get(i).cloned()).collect();
                contacts(&mut part, &cc, t)
            }
            "links" => {
                let mut cc = c.clone();
                cc.links = pick(c.links.len(), &pl).into_iter().filter_map(|i| c.links.get(i).cloned()).collect();
                links(&mut part, &cc, t, o)
            }
            "socials" => socials(&mut part, c, o),
            k => {
                if let Some(b) = c.blocks.iter().find(|b| b.kind().as_str() == k) {
                    block(&mut part, b, c, t, o);
                }
            }
        }
        if kind == "contacts" || kind == "links" {
            // Each row carries its own tap key (its place in the card's list).
            let idx = pick(if kind == "contacts" { c.contacts.len() } else { c.links.len() }, if kind == "contacts" { &pc } else { &pl });
            part = tag_rows(&part, &kind, &idx);
        }
        if kind == "socials" {
            part = part.replace("<a class=\"kc-social\" ", "<a data-kc-tap=\"socials\" class=\"kc-social\" ");
        }
        if !part.is_empty() {
            let _ = write!(h, "<div class=\"kc-slot\" data-kc-section=\"{key}\">\n{part}</div><!--/slot-->\n");
        }
    }
    // 7. Save contact
    if t.layout.has_save_contact() && c.save_contact {
        let _ = writeln!(
            h,
            "<div class=\"kc-save\"><a class=\"kc-btn kc-btn--secondary\" data-kc-tap=\"save_contact\" href=\"{}\" download>{}<span>Save contact</span></a></div>",
            href(&o.vcard_url),
            save_svg()
        );
    }
    // 8. footer
    footer(&mut h, t, o, c);
    h.push_str("</main>\n");
    // One shared sheet for cards opened as pop-ups (RSVP, pitch form...).
    if !o.embed && uses_popup(c) {
        h.push_str("<dialog class=\"kc-sheet kc-sheet--card\" id=\"kc-card-sheet\" aria-label=\"Card\"><div class=\"kc-sheet-bar\"><button class=\"kc-x\" type=\"button\" data-kc-close aria-label=\"Close\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M6 6l12 12M18 6L6 18\"/></svg></button></div><iframe title=\"Card\" loading=\"lazy\"></iframe></dialog>\n");
    }

    if let Some(f) = &c.form {
        if t.form == FormPlacement::Sheet || !t.allows(BlockKind::Form) {
            let _ = writeln!(h, "<dialog class=\"kc-sheet\" id=\"kc-form\" aria-labelledby=\"kc-form-title\">");
            form_inner(&mut h, f, c, o, true);
            h.push_str("</dialog>\n");
        }
    }
    if matches!(o.assets, Assets::Inline) {
        let _ = writeln!(h, "<script>{}</script>", JS);
    }
    h.push_str("</body>\n</html>\n");
    h
}

/// The middle sections of a card, in the order they show: the owner's `section_order` first,
/// then anything on the card it doesn't list (new sections land at the bottom), or the
/// template's order when there's no `section_order`. Only sections with content are listed.
pub fn section_sequence(c: &CardContent, t: &TemplateDef) -> Vec<String> {
    let mut blocks: Vec<&Block> = c.blocks.iter().filter(|b| t.allows(b.kind())).collect();
    blocks.sort_by_key(|b| t.block_rank(b.kind()));
    // Single rows the owner placed on their own ("contacts.2", "links.0").
    let item_ok = |k: &str| match item_key(k) {
        Some(("contacts", n)) => n < c.contacts.len(),
        Some(("links", n)) => n < c.links.len(),
        _ => false,
    };
    let placed = |kind: &str| -> Vec<usize> {
        c.section_order.iter().filter_map(|k| item_key(k)).filter(|(g, _)| *g == kind).map(|(_, n)| n).collect()
    };
    let (pc, pl) = (placed("contacts"), placed("links"));
    let mut present: Vec<String> = Vec::new();
    if c.primary.is_some() || !c.secondary.is_empty() {
        present.push("buttons".into());
    }
    if (0..c.contacts.len()).any(|i| !pc.contains(&i)) {
        present.push("contacts".into());
    }
    for b in blocks {
        let k = b.kind().as_str().to_string();
        if !present.contains(&k) {
            present.push(k);
        }
    }
    if (0..c.links.len()).any(|i| !pl.contains(&i)) {
        present.push("links".into());
    }
    if c.socials.iter().any(|s| !s.url.trim().is_empty()) {
        present.push("socials".into());
    }
    if c.section_order.is_empty() {
        return present;
    }
    let mut out: Vec<String> = Vec::new();
    for k in &c.section_order {
        if (present.contains(k) || item_ok(k)) && !out.contains(k) {
            out.push(k.clone());
        }
    }
    for k in present {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// Adds `data-kc-tap="contacts.N"` to each `<li>` of a run, in order. Left as it is if the
/// rows don't line up one to one.
fn tag_rows(part: &str, kind: &str, idx: &[usize]) -> String {
    if part.matches("<li>").count() != idx.len() {
        return part.to_string();
    }
    let mut out = String::with_capacity(part.len() + idx.len() * 24);
    let mut rest = part;
    for i in idx {
        let Some(p) = rest.find("<li>") else { break };
        out.push_str(&rest[..p]);
        let _ = write!(out, "<li data-kc-tap=\"{kind}.{i}\">");
        rest = &rest[p + 4..];
    }
    out.push_str(rest);
    out
}

fn with_query(u: &str, q: &str) -> String {
    if q.is_empty() {
        return u.to_string();
    }
    let (base, frag) = match u.find('#') {
        Some(i) => (&u[..i], &u[i..]),
        None => (u, ""),
    };
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}{q}{frag}")
}

/// Adds the UTM tags a web link doesn't already have. Phone, text, email, map and in-page
/// links are left alone.
pub fn add_utm(url: &str, u: &Utm) -> String {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) || u.is_empty() {
        return url.to_string();
    }
    if ["google.com/maps", "maps.google.", "maps.apple.com", "maps.app.goo.gl", "goo.gl/maps"].iter().any(|m| lower.contains(m)) {
        return url.to_string();
    }
    let query = lower.split('#').next().unwrap_or("").split_once('?').map(|(_, q)| q.to_string()).unwrap_or_default();
    let have: Vec<&str> = query.split('&').map(|kv| kv.split('=').next().unwrap_or("")).collect();
    let add: Vec<String> = u.pairs().into_iter().filter(|(k, _)| !have.contains(k)).map(|(k, v)| format!("{k}={v}")).collect();
    with_query(url, &add.join("&"))
}

/// What the visitor actually gets: scheduled items outside their dates removed (when `now`
/// is known) and UTM tags added to outgoing links. Stored content is never changed.
fn prepare(c: &CardContent, o: &RenderOptions) -> CardContent {
    let mut c = c.clone();
    if let Some(now) = o.now {
        let on = |w: &Option<ShowWindow>| match w {
            None => true,
            Some(w) => {
                let from = w.from.as_deref().and_then(|s| crate::validate::window_seconds(s, false));
                let until = w.until.as_deref().and_then(|s| crate::validate::window_seconds(s, true));
                from.map(|f| now >= f).unwrap_or(true) && until.map(|u| now <= u).unwrap_or(true)
            }
        };
        if c.primary.as_ref().map(|a| !on(&a.schedule)).unwrap_or(false) {
            c.primary = None;
        }
        c.secondary.retain(|a| on(&a.schedule));
        if c.primary.is_none() && !c.secondary.is_empty() {
            c.primary = Some(c.secondary.remove(0));
        }
        // Keep link indices stable for the owner's order: hide by blanking, then drop.
        let hidden: Vec<usize> = c.links.iter().enumerate().filter(|(_, l)| !on(&l.schedule)).map(|(i, _)| i).collect();
        if !hidden.is_empty() {
            let order = std::mem::take(&mut c.section_order);
            c.section_order = order
                .into_iter()
                .filter_map(|k| match item_key(&k) {
                    Some(("links", n)) if hidden.contains(&n) => None,
                    Some(("links", n)) => Some(format!("links.{}", n - hidden.iter().filter(|h| **h < n).count())),
                    _ => Some(k),
                })
                .collect();
            let mut i = 0;
            c.links.retain(|_| {
                let keep = !hidden.contains(&i);
                i += 1;
                keep
            });
        }
    }
    let base = c.utm.clone();
    let tag = |url: &mut String, own: &Option<Utm>| {
        let u = own.as_ref().map(|x| x.over(&base)).unwrap_or_else(|| base.clone());
        *url = add_utm(url, &u);
    };
    for a in c.primary.iter_mut().chain(c.secondary.iter_mut()) {
        if matches!(a.kind, ActionKind::Link | ActionKind::Book | ActionKind::Download) {
            if let Some(v) = a.value.as_mut() {
                tag(v, &a.utm);
            }
        }
    }
    for l in c.links.iter_mut() {
        if !l.url.is_empty() {
            tag(&mut l.url, &l.utm);
        }
    }
    for ct in c.contacts.iter_mut() {
        if ct.kind == ContactKind::Website {
            tag(&mut ct.value, &None);
        }
    }
    c
}

/// `"contacts.2"` -> `("contacts", 2)`. Contact rows and link rows can be placed one by one.
pub fn item_key(k: &str) -> Option<(&'static str, usize)> {
    let (g, n) = k.split_once('.')?;
    let g = match g {
        "contacts" => "contacts",
        "links" => "links",
        _ => return None,
    };
    n.parse().ok().map(|n| (g, n))
}

/// The order as the editor lists it: every contact row and link row on its own line, so each
/// one moves by itself. Saving this list as `section_order` keeps that order.
pub fn expand_order(c: &CardContent, t: &TemplateDef) -> Vec<String> {
    let seq = section_sequence(c, t);
    let placed: Vec<String> = seq.iter().filter(|k| item_key(k).is_some()).cloned().collect();
    let mut out = Vec::new();
    for k in seq {
        match k.as_str() {
            "contacts" => out.extend((0..c.contacts.len()).map(|i| format!("contacts.{i}")).filter(|x| !placed.contains(x))),
            "links" => out.extend((0..c.links.len()).map(|i| format!("links.{i}")).filter(|x| !placed.contains(x))),
            _ => out.push(k),
        }
    }
    out
}

/// What the editor shows for one entry of `expand_order`.
pub fn entry_label(c: &CardContent, key: &str) -> String {
    match item_key(key) {
        Some(("contacts", n)) => c.contacts.get(n).map(|x| {
            let (title, _, sub) = contact_parts(x);
            match sub { Some(s) if !s.is_empty() => format!("{title}: {s}"), _ => title }
        }).unwrap_or_default(),
        Some(("links", n)) => c.links.get(n).map(|l| format!("Link: {}", l.title)).unwrap_or_default(),
        _ => section_label(key).to_string(),
    }
}

fn header_class(s: HeaderStyle) -> &'static str {
    match s {
        HeaderStyle::Avatar => "avatar",
        HeaderStyle::AvatarRing => "avatar_ring",
        HeaderStyle::Photo => "photo",
        HeaderStyle::Glass => "glass",
        HeaderStyle::Logo => "logo",
        HeaderStyle::Cover => "cover",
        HeaderStyle::Terminal => "terminal",
        HeaderStyle::Book => "book",
        HeaderStyle::Album => "album",
        HeaderStyle::Live => "live",
        HeaderStyle::Phone => "phone",
        HeaderStyle::Hero => "hero",
    }
}

fn face(h: &mut String, c: &CardContent, class: &str) {
    let hd = &c.header;
    let src = hd.avatar_url.as_ref().or(hd.logo_url.as_ref());
    let _ = write!(h, "<div class=\"{class}\">");
    match src {
        Some(u) => h.push_str(&img(u, &hd.name, "kc-fill")),
        None => {
            let _ = write!(h, "<span class=\"kc-initials\" aria-hidden=\"true\">{}</span>", esc(&initials(&hd.name)));
        }
    }
    h.push_str("</div>\n");
}

fn header(h: &mut String, c: &CardContent, t: &TemplateDef) {
    let hd = &c.header;
    h.push_str("<header class=\"kc-head\">\n");
    let cover = hd.cover_url.as_deref();
    match t.header {
        HeaderStyle::Avatar => face(h, c, "kc-avatar"),
        HeaderStyle::AvatarRing => face(h, c, "kc-avatar kc-avatar--ring"),
        HeaderStyle::Live => face(h, c, "kc-avatar kc-avatar--live"),
        HeaderStyle::Photo | HeaderStyle::Glass => face(h, c, "kc-photo"),
        HeaderStyle::Logo => {
            let src = hd.logo_url.as_ref().or(hd.avatar_url.as_ref());
            h.push_str("<div class=\"kc-logo\">");
            match src {
                Some(u) => h.push_str(&img(u, &hd.name, "kc-fill")),
                None => {
                    let _ = write!(h, "<span class=\"kc-initials\" aria-hidden=\"true\">{}</span>", esc(&initials(&hd.name)));
                }
            }
            h.push_str("</div>\n");
        }
        HeaderStyle::Cover | HeaderStyle::Hero => {
            if let Some(u) = cover {
                let _ = writeln!(h, "<div class=\"kc-cover\">{}</div>", img(u, "", "kc-fill"));
            }
            if hd.avatar_url.is_some() || hd.logo_url.is_some() || (t.layout == Layout::BusinessCard && t.header == HeaderStyle::Cover) {
                face(h, c, if cover.is_some() { "kc-avatar kc-avatar--over" } else { "kc-avatar" });
            }
        }
        HeaderStyle::Terminal => {
            h.push_str("<div class=\"kc-term\" aria-hidden=\"true\"><span></span><span></span><span></span></div>\n");
        }
        HeaderStyle::Book => {
            let _ = writeln!(h, "<div class=\"kc-book\"><div class=\"kc-book-cover\">{}</div></div>", img(cover.unwrap_or("sample:book"), "Book cover", "kc-fill"));
        }
        HeaderStyle::Album => {
            let _ = writeln!(h, "<div class=\"kc-album\">{}</div>", img(cover.unwrap_or("sample:album"), "Cover art", "kc-fill"));
        }
        HeaderStyle::Phone => {
            let _ = writeln!(h, "<div class=\"kc-device\"><div class=\"kc-device-screen\">{}</div></div>", img(cover.unwrap_or("sample:app"), "App screenshot", "kc-fill"));
        }
    }
    if let Some(st) = &hd.status {
        let tone = match st.tone {
            Tone::Info => "info",
            Tone::Live => "live",
            Tone::Open => "open",
            Tone::Available => "available",
            Tone::Soon => "soon",
            Tone::Busy => "busy",
        };
        let _ = writeln!(h, "<p class=\"kc-status kc-status--{tone}\"><span class=\"kc-dot\"></span>{}</p>", esc(&st.text));
    }
    let big = matches!(t.header, HeaderStyle::Hero) || (t.layout != Layout::BusinessCard && t.layout != Layout::BioLink && t.header == HeaderStyle::Cover);
    if t.header == HeaderStyle::Terminal {
        let _ = writeln!(h, "<h1 class=\"kc-name kc-name--mono{}\"><span class=\"kc-prompt\" aria-hidden=\"true\">&gt;</span> {}<span class=\"kc-caret\" aria-hidden=\"true\"></span></h1>", if big { " kc-name--hero" } else { "" }, esc(&hd.name));
    } else {
        let _ = writeln!(h, "<h1 class=\"kc-name{}\">{}</h1>", if big || t.layout == Layout::MicroPage || t.layout == Layout::Offer { " kc-name--hero" } else { "" }, esc(&hd.name));
    }
    let role: Vec<&str> = [hd.title.as_deref(), hd.org.as_deref()].into_iter().flatten().collect();
    if !role.is_empty() {
        let _ = writeln!(h, "<p class=\"kc-role\">{}</p>", role.iter().map(|s| esc(s)).collect::<Vec<_>>().join(" <span aria-hidden=\"true\">·</span> "));
    }
    if !hd.badges.is_empty() {
        h.push_str("<ul class=\"kc-badges\">");
        for b in &hd.badges {
            let _ = write!(h, "<li>{}</li>", esc(b));
        }
        h.push_str("</ul>\n");
    }
    if let Some(tl) = &hd.tagline {
        let _ = writeln!(h, "<p class=\"kc-tagline\">{}</p>", esc(tl));
    }
    if let Some(a) = &hd.about {
        let _ = writeln!(h, "<p class=\"kc-about\">{}</p>", esc(a));
    }
    h.push_str("</header>\n");
}

fn uses_popup(c: &CardContent) -> bool {
    c.primary.iter().chain(c.secondary.iter()).any(|a| a.kind == ActionKind::Card && a.open != Some(OpenMode::Page))
        || c.links.iter().any(|l| l.card.is_some() && l.open != Some(OpenMode::Page))
}

/// `href` and extra attributes for a link to another card. `None` = card not available.
fn card_link(id: &str, open: Option<OpenMode>, o: &RenderOptions) -> Option<(String, String)> {
    let lc = o.cards.get(id)?;
    if o.embed {
        // Inside a pop-up, stay inside it.
        return Some((href(&lc.embed_url), String::new()));
    }
    match open.unwrap_or_default() {
        OpenMode::Page => Some((href(&lc.url), String::new())),
        OpenMode::Popup => Some((href(&lc.url), format!(" data-kc-card=\"{}\"", esc(&lc.embed_url)))),
    }
}

fn action_href(a: &Action, o: &RenderOptions) -> Option<(String, String)> {
    let v = a.value.as_deref().unwrap_or("");
    Some(match a.kind {
        ActionKind::Card => return card_link(v, a.open, o),
        ActionKind::Calendar => (href(&o.ics_url), " download".into()),
        ActionKind::Reward => (href(o.rewards.get(v)?), " target=\"_blank\" rel=\"noopener\"".into()),
        ActionKind::Book if a.value.is_none() => (href(&o.booking.as_ref()?.url), " rel=\"noopener\"".into()),
        ActionKind::Form => ("#kc-form".into(), " data-kc-open=\"kc-form\"".into()),
        ActionKind::Download => (href(v), " download".into()),
        ActionKind::Link | ActionKind::Book | ActionKind::AppStore | ActionKind::PlayStore => (href(v), " rel=\"noopener\"".into()),
        _ => (action_href_plain(a), String::new()),
    })
}

fn action_href_plain(a: &Action) -> String {
    let v = a.value.as_deref().unwrap_or("");
    match a.kind {
        ActionKind::Form => "#kc-form".into(),
        ActionKind::Call => format!("tel:{}", esc(v)),
        ActionKind::Text => format!("sms:{}", esc(v)),
        ActionKind::Whatsapp => format!("https://wa.me/{}", esc(&v.replace('+', ""))),
        ActionKind::Email => format!("mailto:{}", esc(v)),
        _ => href(v),
    }
}

fn button(h: &mut String, a: &Action, primary: bool, o: &RenderOptions, tap: &str) -> bool {
    let class = if primary { "kc-btn kc-btn--primary" } else { "kc-btn kc-btn--secondary" };
    let Some((link, extra)) = action_href(a, o) else { return false };
    let _ = writeln!(h, "<a class=\"{class}\" href=\"{link}\"{extra} data-kc-tap=\"{tap}\"><span>{}</span></a>", esc(&a.label));
    true
}

fn actions(h: &mut String, c: &CardContent, _t: &TemplateDef, o: &RenderOptions) {
    let mut inner = String::new();
    // If the main button's card isn't available, the next button takes its place.
    let mut primary_done = false;
    let keys = c.primary.iter().map(|_| "buttons.primary".to_string()).chain((0..c.secondary.len()).map(|i| format!("buttons.{i}")));
    for (a, tap) in c.primary.iter().chain(c.secondary.iter().take(2)).zip(keys) {
        if button(&mut inner, a, !primary_done, o, &tap) {
            primary_done = true;
        }
    }
    if !inner.is_empty() {
        h.push_str("<div class=\"kc-actions\">\n");
        h.push_str(&inner);
        h.push_str("</div>\n");
    }
}

fn contact_parts(ct: &Contact) -> (String, String, Option<String>) {
    let title = ct.label.clone().unwrap_or_else(|| {
        match ct.kind {
            ContactKind::Call => "Call",
            ContactKind::Text => "Text",
            ContactKind::Whatsapp => "WhatsApp",
            ContactKind::Email => "Email",
            ContactKind::Website => "Website",
            ContactKind::Book => "Book a time",
            ContactKind::Directions => "Directions",
        }
        .to_string()
    });
    let (link, sub) = match ct.kind {
        ContactKind::Call => (format!("tel:{}", ct.value), Some(display_phone(&ct.value))),
        ContactKind::Text => (format!("sms:{}", ct.value), Some(display_phone(&ct.value))),
        ContactKind::Whatsapp => (format!("https://wa.me/{}", ct.value.replace('+', "")), Some(display_phone(&ct.value))),
        ContactKind::Email => (format!("mailto:{}", ct.value), Some(ct.value.clone())),
        ContactKind::Website => {
            let t = crate::validate::norm_target(&ct.value);
            (ct.value.clone(), Some(t))
        }
        ContactKind::Book => (ct.value.clone(), None),
        // Never the street: only the words "Get directions".
        ContactKind::Directions => (ct.value.clone(), Some("Open in maps".into())),
    };
    (title, link, sub)
}

fn contacts(h: &mut String, c: &CardContent, t: &TemplateDef) {
    if c.contacts.is_empty() {
        return;
    }
    let style = t.contacts;
    match style {
        ContactStyle::Rows => {
            h.push_str("<ul class=\"kc-list kc-contacts\" aria-label=\"Contact\">\n");
            for ct in &c.contacts {
                let (title, link, sub) = contact_parts(ct);
                let _ = writeln!(
                    h,
                    "<li><a class=\"kc-row\" href=\"{}\"{}><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span>{}</span>{}</a></li>",
                    href(&link),
                    if link.starts_with("http") { " rel=\"noopener\"" } else { "" },
                    icon(contact_icon(ct.kind)),
                    esc(&title),
                    sub.map(|s| format!("<span class=\"kc-row-sub\">{}</span>", esc(&s))).unwrap_or_default(),
                    chev()
                );
            }
            h.push_str("</ul>\n");
        }
        ContactStyle::Tiles | ContactStyle::Quick => {
            let cls = if style == ContactStyle::Quick { "kc-tiles kc-tiles--quick" } else { "kc-tiles" };
            let _ = writeln!(h, "<ul class=\"{cls}\" aria-label=\"Contact\">");
            for ct in &c.contacts {
                let (title, link, sub) = contact_parts(ct);
                let sub = if style == ContactStyle::Quick { None } else { sub };
                let _ = writeln!(
                    h,
                    "<li><a class=\"kc-tile\" href=\"{}\"><span class=\"kc-ico\">{}</span><span class=\"kc-tile-title\">{}</span>{}</a></li>",
                    href(&link),
                    icon(contact_icon(ct.kind)),
                    esc(&title),
                    sub.map(|s| format!("<span class=\"kc-tile-sub\">{}</span>", esc(&s))).unwrap_or_default(),
                );
            }
            h.push_str("</ul>\n");
        }
    }
}

fn row(h: &mut String, title: &str, url: &str, sub: Option<&str>, ic: Icon, featured: bool) {
    row_with(h, title, &href(url), " rel=\"noopener\"", sub, ic, featured)
}

fn row_with(h: &mut String, title: &str, link: &str, extra: &str, sub: Option<&str>, ic: Icon, featured: bool) {
    let _ = writeln!(
        h,
        "<li><a class=\"kc-row{}\" href=\"{}\"{extra}><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span>{}</span>{}</a></li>",
        if featured { " kc-row--featured" } else { "" },
        link,
        icon(ic),
        esc(title),
        sub.map(|s| format!("<span class=\"kc-row-sub\">{}</span>", esc(s))).unwrap_or_default(),
        chev()
    );
}

fn links(h: &mut String, c: &CardContent, t: &TemplateDef, o: &RenderOptions) {
    let mut inner = String::new();
    for l in c.links.iter().take(t.max_links) {
        match &l.card {
            Some(id) => {
                if let Some((link, extra)) = card_link(id, l.open, o) {
                    row_with(&mut inner, &l.title, &link, &extra, l.description.as_deref(), l.icon.unwrap_or(Icon::Sparkle), l.featured);
                }
            }
            None => row(&mut inner, &l.title, &l.url, l.description.as_deref(), l.icon.unwrap_or_else(|| guess_icon(&l.url)), l.featured),
        }
    }
    if inner.is_empty() {
        return;
    }
    h.push_str("<nav class=\"kc-sec\" aria-label=\"Links\"><ul class=\"kc-list kc-links\">\n");
    h.push_str(&inner);
    h.push_str("</ul></nav>\n");
}

/// "https://instagram.com/studionine/" -> "@studionine".
fn handle(url: &str) -> Option<String> {
    let t = crate::validate::norm_target(url);
    let path = t.split_once('/')?.1;
    let seg = path.split(['/', '?', '#']).find(|s| !s.is_empty() && !["in", "company", "channel", "c", "user", "profile", "artist", "show", "products", "realestateagents"].contains(s))?;
    Some(if seg.starts_with('@') { seg.to_string() } else { format!("@{seg}") })
}

fn socials(h: &mut String, c: &CardContent, o: &RenderOptions) {
    let list: Vec<&Social> = c.socials.iter().filter(|s| !s.url.trim().is_empty()).collect();
    if list.is_empty() {
        return;
    }
    match c.socials_as.unwrap_or_default() {
        SocialStyle::Icons => {
            h.push_str("<ul class=\"kc-social-icons\" aria-label=\"Social\">");
            for s in list {
                let glyph = o.social_icons.get(&s.network).cloned().unwrap_or_else(|| format!("<span aria-hidden=\"true\">{}</span>", esc(s.network.monogram())));
                let _ = write!(h, "<li><a class=\"kc-social\" href=\"{}\" rel=\"noopener me\" aria-label=\"{}\" title=\"{}\">{glyph}</a></li>", href(&s.url), esc(s.network.label()), esc(s.network.label()));
            }
            h.push_str("</ul>\n");
        }
        SocialStyle::Rows => {
            h.push_str("<nav class=\"kc-sec kc-social-rows\" aria-label=\"Social\"><ul class=\"kc-list\">");
            for s in list {
                let sub = handle(&s.url);
                let _ = write!(
                    h,
                    "<li><a class=\"kc-row\" href=\"{}\" rel=\"noopener me\"><span class=\"kc-ico kc-ico--social\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span>{}</span>{}</a></li>",
                    href(&s.url),
                    o.social_icons.get(&s.network).cloned().unwrap_or_else(|| esc(s.network.monogram())),
                    esc(s.network.label()),
                    sub.map(|x| format!("<span class=\"kc-row-sub\">{}</span>", esc(&x))).unwrap_or_default(),
                    chev()
                );
            }
            h.push_str("</ul></nav>\n");
        }
    }
}

fn legal_popups(h: &mut String, c: &CardContent, o: &RenderOptions) -> bool {
    if o.legal.is_none() && c.legal.is_empty() {
        return false;
    }
    let acct = o.legal.clone().unwrap_or_default();
    let business = c.header.org.clone().unwrap_or_else(|| c.header.name.clone());
    let contact = c.contacts.iter().find(|x| x.kind == ContactKind::Email).map(|x| x.value.clone()).unwrap_or_default();
    let pick = |own: &Option<String>, acct: &Option<String>, def: String| own.clone().or_else(|| acct.clone()).filter(|s| !s.trim().is_empty()).unwrap_or(def);
    let texts = [
        ("privacy", "Privacy Policy", pick(&c.legal.privacy, &acct.privacy, crate::legal::default_privacy(&business, &contact))),
        ("terms", "Terms of Service", pick(&c.legal.terms, &acct.terms, crate::legal::default_terms(&business))),
    ];
    let _ = writeln!(
        h,
        "<p class=\"kc-legal\">By using this page you agree to the <a href=\"#kc-legal-privacy\" data-kc-open=\"kc-legal-privacy\">Privacy Policy</a> and the <a href=\"#kc-legal-terms\" data-kc-open=\"kc-legal-terms\">Terms of Service</a>.</p>"
    );
    for (id, title, text) in texts {
        let _ = writeln!(
            h,
            "<dialog class=\"kc-sheet kc-legal-sheet\" id=\"kc-legal-{id}\" aria-labelledby=\"kc-legal-{id}-t\"><div class=\"kc-sheet-head\"><h2 id=\"kc-legal-{id}-t\">{title}</h2><button class=\"kc-x\" type=\"button\" data-kc-close aria-label=\"Close\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M6 6l12 12M18 6L6 18\"/></svg></button></div><div class=\"kc-legal-text\" tabindex=\"0\">{}</div></dialog>",
            crate::legal::to_html(&text)
        );
    }
    true
}

fn footer(h: &mut String, t: &TemplateDef, o: &RenderOptions, c: &CardContent) {
    h.push_str("<footer class=\"kc-foot\">\n");
    let popped = legal_popups(h, c, o);
    match (&o.privacy_url, &o.terms_url) {
        _ if popped => {}
        (None, None) => {}
        (p, tm) => {
            let mut parts = Vec::new();
            if let Some(u) = p {
                parts.push(format!("<a href=\"{}\">Privacy Policy</a>", href(u)));
            }
            if let Some(u) = tm {
                parts.push(format!("<a href=\"{}\">Terms of Service</a>", href(u)));
            }
            let _ = writeln!(h, "<p class=\"kc-legal\">By using this page you agree to the {}.</p>", parts.join(" and the "));
        }
    }
    if let Some(u) = o.claim_url.as_ref().filter(|_| !o.embed) {
        let _ = writeln!(
            h,
            "<a class=\"kc-claim\" href=\"{}\" rel=\"noopener\"><span>Powered by {}</span><b>Claim your own {}</b></a>",
            href(u),
            esc(&o.brand_name),
            t.layout.claim_label()
        );
    }
    h.push_str("</footer>\n");
}

fn sec_open(h: &mut String, kind: &str, title: &Option<String>) {
    let _ = write!(h, "<section class=\"kc-sec kc-{kind}\">");
    if let Some(t) = title {
        let _ = write!(h, "<h2 class=\"kc-sec-title\">{}</h2>", esc(t));
    }
    h.push('\n');
}

/// Embed address for a media link, or `None` when the service has no player we trust.
/// An uploaded media file (https, ends in a video or audio extension). `Some(true)` = video.
pub fn media_file(u: &str) -> Option<bool> {
    let u = u.trim();
    if !u.starts_with("https://") {
        return None;
    }
    let path = u.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if [".mp4", ".webm", ".mov", ".m4v"].iter().any(|e| path.ends_with(e)) {
        return Some(true);
    }
    if [".mp3", ".m4a", ".wav", ".ogg", ".aac"].iter().any(|e| path.ends_with(e)) {
        return Some(false);
    }
    None
}

pub fn media_embed(u: &str) -> Option<(String, bool)> {
    let t = crate::validate::norm_target(u);
    let id_after = |key: &str| -> Option<String> {
        let i = t.find(key)? + key.len();
        let id: String = t[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        (!id.is_empty()).then_some(id)
    };
    // Keep the original case of ids (YouTube ids are case-sensitive).
    let orig = u.trim();
    let pick = |lower: Option<String>| -> Option<String> {
        let l = lower?;
        let pos = orig.to_ascii_lowercase().find(&l)?;
        Some(orig[pos..pos + l.len()].to_string())
    };
    if t.starts_with("youtube.com/watch") || t.starts_with("m.youtube.com/watch") {
        return pick(id_after("v=")).map(|id| (format!("https://www.youtube-nocookie.com/embed/{id}"), true));
    }
    if t.starts_with("youtu.be/") {
        return pick(id_after("youtu.be/")).map(|id| (format!("https://www.youtube-nocookie.com/embed/{id}"), true));
    }
    if t.starts_with("youtube.com/shorts/") {
        return pick(id_after("shorts/")).map(|id| (format!("https://www.youtube-nocookie.com/embed/{id}"), true));
    }
    if t.starts_with("vimeo.com/") {
        return id_after("vimeo.com/").filter(|s| s.chars().all(|c| c.is_ascii_digit())).map(|id| (format!("https://player.vimeo.com/video/{id}"), true));
    }
    if t.starts_with("open.spotify.com/") {
        for kind in ["track", "album", "playlist", "episode", "show", "artist"] {
            if let Some(id) = pick(id_after(&format!("open.spotify.com/{kind}/"))) {
                return Some((format!("https://open.spotify.com/embed/{kind}/{id}"), false));
            }
        }
        return None;
    }
    if t.starts_with("soundcloud.com/") {
        let enc: String = orig.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        return Some((format!("https://w.soundcloud.com/player/?url={enc}"), false));
    }
    if t.starts_with("podcasts.apple.com/") || t.starts_with("music.apple.com/") {
        let rest = orig.split_once(".apple.com")?.1;
        let host = if t.starts_with("podcasts") { "embed.podcasts.apple.com" } else { "embed.music.apple.com" };
        return Some((format!("https://{host}{rest}"), false));
    }
    None
}

fn block(h: &mut String, b: &Block, c: &CardContent, t: &TemplateDef, o: &RenderOptions) {
    match b {
        Block::Stats(x) => {
            sec_open(h, "stats", &x.title);
            let _ = write!(h, "<dl class=\"kc-stats kc-stats--{}\">", x.items.len().clamp(1, 4));
            for s in x.items.iter().take(4) {
                let _ = write!(h, "<div class=\"kc-stat\"><dt>{}</dt><dd>{}</dd></div>", esc(&s.label), esc(&s.value));
            }
            h.push_str("</dl></section>\n");
        }
        Block::Tags(x) => {
            sec_open(h, "tags", &x.title);
            h.push_str("<ul class=\"kc-chips\">");
            for s in x.items.iter().take(12) {
                let _ = write!(h, "<li><span class=\"kc-chip\">{}</span></li>", esc(s));
            }
            h.push_str("</ul></section>\n");
        }
        Block::Features(x) => {
            sec_open(h, "features", &x.title);
            h.push_str("<ul class=\"kc-list\">");
            for f in x.items.iter().take(6) {
                let _ = write!(
                    h,
                    "<li class=\"kc-feat\"><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span>{}</span></li>",
                    f.icon.map(icon).unwrap_or_else(check_svg),
                    esc(&f.title),
                    f.body.as_ref().map(|s| format!("<span class=\"kc-row-sub\">{}</span>", esc(s))).unwrap_or_default()
                );
            }
            h.push_str("</ul></section>\n");
        }
        Block::Gallery(x) => {
            sec_open(h, "gallery", &x.title);
            let style = match t.gallery {
                GalleryStyle::Grid => "grid",
                GalleryStyle::Carousel => "carousel",
                GalleryStyle::Pairs => "pairs",
                GalleryStyle::Full => "full",
            };
            let _ = write!(h, "<ul class=\"kc-gallery kc-gallery--{style}\">");
            for im in x.items.iter().take(12) {
                let _ = write!(h, "<li><figure>{}", img(&im.url, &im.alt, "kc-fill"));
                if let Some(cap) = &im.caption {
                    let _ = write!(h, "<figcaption>{}</figcaption>", esc(cap));
                }
                h.push_str("</figure></li>");
            }
            h.push_str("</ul></section>\n");
        }
        Block::Media(x) => {
            sec_open(h, "media", &x.title);
            if let Some(video) = media_file(&x.url) {
                let _ = write!(
                    h,
                    "<div class=\"kc-embed {}\"><{tag} src=\"{}\" controls playsinline preload=\"metadata\" title=\"{}\"></{tag}></div></section>\n",
                    if video { "kc-embed--video" } else { "kc-embed--file-audio" },
                    href(&x.url),
                    esc(x.title.as_deref().unwrap_or("Media player")),
                    tag = if video { "video" } else { "audio" }
                );
                return;
            }
            match media_embed(&x.url) {
                Some((src, video)) => {
                    let _ = write!(
                        h,
                        "<div class=\"kc-embed{}\"><iframe src=\"{}\" title=\"{}\" loading=\"lazy\" allow=\"autoplay; encrypted-media; picture-in-picture\" allowfullscreen referrerpolicy=\"strict-origin-when-cross-origin\"></iframe></div>",
                        if video { " kc-embed--video" } else { " kc-embed--audio" },
                        esc(&src),
                        esc(x.title.as_deref().unwrap_or("Media player"))
                    );
                }
                None => {
                    h.push_str("<ul class=\"kc-list\">");
                    row(h, x.title.as_deref().unwrap_or("Play"), &x.url, None, Icon::Play, false);
                    h.push_str("</ul>");
                }
            }
            h.push_str("</section>\n");
        }
        Block::Schedule(x) => {
            sec_open(h, "schedule", &x.title);
            h.push_str("<ul class=\"kc-sched\">");
            for s in x.items.iter().take(10) {
                let _ = write!(
                    h,
                    "<li><span class=\"kc-when\">{}</span><span class=\"kc-what\">{}{}</span></li>",
                    esc(&s.when),
                    esc(&s.what),
                    s.detail.as_ref().map(|d| format!("<small>{}</small>", esc(d))).unwrap_or_default()
                );
            }
            h.push_str("</ul></section>\n");
        }
        Block::Countdown(x) => {
            sec_open(h, "countdown", &x.title);
            if let Some(l) = &x.label {
                let _ = write!(h, "<p class=\"kc-count-label\">{}</p>", esc(l));
            }
            let _ = writeln!(
                h,
                "<div class=\"kc-count\" data-kc-count=\"{}\" role=\"timer\"><div><b data-u=\"d\">--</b><span>days</span></div><div><b data-u=\"h\">--</b><span>hours</span></div><div><b data-u=\"m\">--</b><span>min</span></div><div><b data-u=\"s\">--</b><span>sec</span></div></div></section>",
                esc(&x.ends_at)
            );
        }
        Block::Offer(x) => {
            sec_open(h, "offer", &x.title);
            let _ = write!(h, "<div class=\"kc-offer\"><span class=\"kc-price-now\">{}</span>", esc(&x.price_now));
            if let Some(w) = &x.price_was {
                let _ = write!(h, "<s class=\"kc-price-was\">{}</s>", esc(w));
            }
            h.push_str("</div>");
            if let Some(n) = &x.note {
                let _ = write!(h, "<p class=\"kc-offer-note\">{}</p>", esc(n));
            }
            h.push_str("</section>\n");
        }
        Block::Pricing(x) => {
            sec_open(h, "pricing", &x.title);
            h.push_str("<ul class=\"kc-tiers\">");
            let fallback = c.primary.as_ref().and_then(|a| action_href(a, o)).map(|(l, _)| l);
            for tier in x.items.iter().take(3) {
                let target = tier.url.as_deref().map(href).or_else(|| fallback.clone());
                let (open, close) = match &target {
                    Some(u) => (format!("<a class=\"kc-tier{}\" href=\"{}\"{}>", if tier.highlight { " kc-tier--hi" } else { "" }, u, if u == "#kc-form" { " data-kc-open=\"kc-form\"" } else { "" }), "</a>"),
                    None => (format!("<div class=\"kc-tier{}\">", if tier.highlight { " kc-tier--hi" } else { "" }), "</div>"),
                };
                let _ = write!(h, "<li>{open}<span class=\"kc-tier-name\">{}</span><span class=\"kc-tier-price\">{}{}</span>", esc(&tier.name), esc(&tier.price), tier.period.as_ref().map(|p| format!("<small> / {}</small>", esc(p))).unwrap_or_default());
                if !tier.features.is_empty() {
                    h.push_str("<ul class=\"kc-tier-list\">");
                    for f in tier.features.iter().take(6) {
                        let _ = write!(h, "<li>{}{}</li>", check_svg(), esc(f));
                    }
                    h.push_str("</ul>");
                }
                if target.is_some() {
                    let _ = write!(h, "<span class=\"kc-tier-cta\">Choose {}{}</span>", esc(&tier.name), chev());
                }
                let _ = write!(h, "{close}</li>");
            }
            h.push_str("</ul></section>\n");
        }
        Block::Testimonials(x) => {
            sec_open(h, "testimonials", &x.title);
            h.push_str("<ul class=\"kc-list\">");
            for q in x.items.iter().take(3) {
                let _ = write!(
                    h,
                    "<li class=\"kc-quote\"><blockquote>{}</blockquote><p><b>{}</b>{}</p></li>",
                    esc(&q.quote),
                    esc(&q.name),
                    q.role.as_ref().map(|r| format!(" · {}", esc(r))).unwrap_or_default()
                );
            }
            h.push_str("</ul></section>\n");
        }
        Block::Logos(x) => {
            sec_open(h, "logos", &x.title);
            h.push_str("<ul class=\"kc-logos\">");
            for im in x.items.iter().take(12) {
                if im.url.starts_with("sample:") {
                    let _ = write!(h, "<li><span class=\"kc-logo-word\">{}</span></li>", esc(&im.alt));
                } else {
                    let _ = write!(h, "<li>{}</li>", img(&im.url, &im.alt, "kc-logo-img"));
                }
            }
            h.push_str("</ul></section>\n");
        }
        Block::People(x) => {
            sec_open(h, "people", &x.title);
            let _ = write!(h, "<ul class=\"kc-people kc-people--{}\">", x.items.len().min(8));
            for p in x.items.iter().take(8) {
                h.push_str("<li><span class=\"kc-person\">");
                match &p.photo {
                    Some(u) => h.push_str(&img(u, &p.name, "kc-fill")),
                    None => {
                        let _ = write!(h, "<span class=\"kc-initials\" aria-hidden=\"true\">{}</span>", esc(&initials(&p.name)));
                    }
                }
                let _ = write!(h, "</span><b>{}</b>{}</li>", esc(&p.name), p.role.as_ref().map(|r| format!("<small>{}</small>", esc(r))).unwrap_or_default());
            }
            h.push_str("</ul></section>\n");
        }
        Block::Steps(x) => {
            sec_open(h, "steps", &x.title);
            h.push_str("<ol class=\"kc-steps\">");
            for s in x.items.iter().take(10) {
                let _ = write!(h, "<li><span class=\"kc-row-title\">{}</span>{}</li>", esc(&s.title), s.detail.as_ref().map(|d| format!("<span class=\"kc-row-sub\">{}</span>", esc(d))).unwrap_or_default());
            }
            h.push_str("</ol></section>\n");
        }
        Block::Faq(x) => {
            sec_open(h, "faq", &x.title);
            h.push_str("<div class=\"kc-list\">");
            for q in x.items.iter().take(8) {
                let _ = write!(h, "<details class=\"kc-qa\"><summary><span>{}</span>{}</summary><p>{}</p></details>", esc(&q.q), chev(), esc(&q.a));
            }
            h.push_str("</div></section>\n");
        }
        Block::Products(x) => {
            sec_open(h, "products", &x.title);
            h.push_str("<ul class=\"kc-products\">");
            for p in x.items.iter().take(8) {
                let _ = write!(h, "<li><a class=\"kc-product\" href=\"{}\" rel=\"noopener\"><span class=\"kc-product-img\">{}</span><span class=\"kc-product-title\">{}</span>{}</a></li>",
                    href(&p.url),
                    img(p.image.as_deref().unwrap_or("sample:product"), &p.title, "kc-fill"),
                    esc(&p.title),
                    p.price.as_ref().map(|pr| format!("<span class=\"kc-product-price\">{}</span>", esc(pr))).unwrap_or_default());
            }
            h.push_str("</ul></section>\n");
        }
        Block::Progress(x) => {
            sec_open(h, "progress", &x.title);
            let pre = x.prefix.as_deref().unwrap_or("");
            let fmt = |n: f64| -> String {
                let r = n.round() as i64;
                let s = r.abs().to_string();
                let mut out = String::new();
                for (i, ch) in s.chars().enumerate() {
                    if i > 0 && (s.len() - i) % 3 == 0 {
                        out.push(',');
                    }
                    out.push(ch);
                }
                out
            };
            let goal = if x.goal > 0.0 { x.goal } else { 1.0 };
            let _ = writeln!(
                h,
                "<p class=\"kc-progress-top\"><b>{pre}{}</b><span>of {pre}{}</span></p><progress class=\"kc-progress\" value=\"{}\" max=\"{}\">{}%</progress>{}</section>",
                esc(&fmt(x.current)),
                esc(&fmt(goal)),
                x.current.min(goal),
                goal,
                ((x.current / goal) * 100.0).round().min(100.0),
                x.label.as_ref().map(|l| format!("<p class=\"kc-progress-label\">{}</p>", esc(l))).unwrap_or_default()
            );
        }
        Block::Rating(x) => {
            sec_open(h, "rating", &x.title);
            let full = x.stars.round().clamp(0.0, 5.0) as usize;
            let stars: String = (0..5).map(|i| format!("<span class=\"kc-star{}\">{}</span>", if i < full { " kc-star--on" } else { "" }, icon(Icon::Star))).collect();
            let count = x.count.map(|n| {
                let s = n.to_string();
                let mut out = String::new();
                for (i, ch) in s.chars().enumerate() {
                    if i > 0 && (s.len() - i) % 3 == 0 {
                        out.push(',');
                    }
                    out.push(ch);
                }
                format!(" from {out} reviews")
            }).unwrap_or_default();
            let text = format!("{:.1} on {}{}", x.stars, x.source, count);
            let inner = format!("<span class=\"kc-stars\" aria-hidden=\"true\">{stars}</span><span class=\"kc-rating-text\">{}</span>", esc(&text));
            match &x.url {
                Some(u) => { let _ = write!(h, "<a class=\"kc-rating\" href=\"{}\" rel=\"noopener\">{inner}</a>", href(u)); }
                None => { let _ = write!(h, "<p class=\"kc-rating\">{inner}</p>"); }
            }
            h.push_str("</section>\n");
        }
        Block::Quiz(x) => {
            sec_open(h, "quiz", &x.title);
            let _ = write!(h, "<p class=\"kc-quiz-q\">{}</p><ul class=\"kc-list\">", esc(&x.question));
            let sep = if x.url.contains('?') { '&' } else { '?' };
            for (i, opt) in x.options.iter().take(5).enumerate() {
                let _ = write!(h, "<li><a class=\"kc-row kc-row--option\" href=\"{}{sep}answer={}\"><span class=\"kc-ico kc-ico--letter\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span></span>{}</a></li>",
                    href(&x.url), i + 1, (b'A' + i as u8) as char, esc(opt), chev());
            }
            h.push_str("</ul></section>\n");
        }
        Block::RoiCalculator(x) => {
            sec_open(h, "roi", &x.title);
            let cur = esc(&x.currency);
            let _ = writeln!(h, "<div class=\"kc-roi\" data-kc-roi data-currency=\"{cur}\">\
<label class=\"kc-field\"><span>New leads a month</span><input type=\"number\" inputmode=\"numeric\" min=\"0\" name=\"leads\" value=\"{}\"></label>\
<label class=\"kc-field\"><span>How many you close (%)</span><input type=\"number\" inputmode=\"decimal\" min=\"0\" max=\"100\" step=\"0.5\" name=\"close\" value=\"{}\"></label>\
<label class=\"kc-field\"><span>Average job value ({cur})</span><input type=\"number\" inputmode=\"numeric\" min=\"0\" name=\"value\" value=\"{}\"></label>\
<p class=\"kc-roi-out\">Closing 5% more of your leads adds about <b data-kc-roi-out>--</b> a month.</p></div></section>",
                x.leads_per_month, x.close_rate_pct, x.deal_value);
        }
        Block::Event(x) => {
            sec_open(h, "event", &x.title);
            h.push_str("<div class=\"kc-event\">");
            if let Some(start) = crate::validate::unix_seconds(&x.starts_at) {
                let off = offset_seconds(&x.starts_at);
                let (date, time) = human_time(start, off);
                let mut when = time;
                if let Some(end) = x.ends_at.as_deref().and_then(crate::validate::unix_seconds) {
                    let (edate, etime) = human_time(end, offset_seconds(x.ends_at.as_deref().unwrap_or("")));
                    when = if edate == date { format!("{when} to {etime}") } else { format!("{when} to {edate}, {etime}") };
                }
                if let Some(tz) = &x.time_zone_label {
                    when = format!("{when} {tz}");
                }
                let _ = write!(h, "<div class=\"kc-event-row\"><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\"><time datetime=\"{}\">{}</time></span><span class=\"kc-row-sub\">{}</span></span></div>",
                    icon(Icon::Calendar), esc(&x.starts_at), esc(&date), esc(&when));
            }
            if x.venue.is_some() || x.online_url.is_some() {
                let place = x.venue.clone().unwrap_or_else(|| "Online".into());
                let sub = if x.map_url.is_some() { Some("Open in maps") } else if x.online_url.is_some() { Some("Join online") } else { None };
                let target = x.map_url.as_ref().or(x.online_url.as_ref());
                let ic = if x.map_url.is_some() { Icon::Map } else { Icon::Globe };
                match target {
                    Some(u) => { let _ = write!(h, "<a class=\"kc-event-row\" href=\"{}\" rel=\"noopener\"><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span>{}</span>{}</a>", href(u), icon(ic), esc(&place), sub.map(|s| format!("<span class=\"kc-row-sub\">{s}</span>")).unwrap_or_default(), chev()); }
                    None => { let _ = write!(h, "<div class=\"kc-event-row\"><span class=\"kc-ico\">{}</span><span class=\"kc-row-text\"><span class=\"kc-row-title\">{}</span></span></div>", icon(ic), esc(&place)); }
                }
            }
            let notes: Vec<&str> = [x.rsvp_by.as_deref(), x.capacity.as_deref()].into_iter().flatten().collect();
            if !notes.is_empty() {
                let _ = write!(h, "<p class=\"kc-event-note\">{}</p>", notes.iter().map(|n| esc(n)).collect::<Vec<_>>().join(" · "));
            }
            h.push_str("</div></section>\n");
        }
        Block::Claim(x) => {
            sec_open(h, "claim", &x.title);
            let _ = write!(h, "<div class=\"kc-reward\"><span class=\"kc-reward-label\">{}Your offer</span><b class=\"kc-reward-text\">{}</b>", icon(Icon::Gift), esc(&x.reward));
            if let Some(d) = &x.details {
                let _ = write!(h, "<span class=\"kc-reward-details\">{}</span>", esc(d));
            }
            if let Some(e) = &x.expires {
                let _ = write!(h, "<span class=\"kc-reward-exp\">{}</span>", esc(e));
            }
            h.push_str("</div>");
            match o.rewards.get(&x.campaign_id) {
                Some(u) => {
                    let _ = write!(
                        h,
                        "<a class=\"kc-btn kc-btn--primary kc-reward-go\" data-kc-tap=\"claim\" href=\"{}\" target=\"_blank\" rel=\"noopener\">{}<span>{}</span></a>",
                        href(u),
                        icon(Icon::Gift),
                        esc(x.button.as_deref().unwrap_or("Claim my reward"))
                    );
                }
                None => h.push_str("<p class=\"kc-reward-off\">This offer isn't available right now.</p>"),
            }
            h.push_str("</section>\n");
        }
        Block::Review(x) => {
            let _ = write!(h, "<section class=\"kc-sec kc-review\" id=\"kc-review\" data-kc-review data-threshold=\"{}\">", x.threshold);
            if let Some(t) = &x.title {
                let _ = write!(h, "<h2 class=\"kc-sec-title\">{}</h2>", esc(t));
            }
            let _ = write!(h, "<p class=\"kc-quiz-q\">{}</p><div class=\"kc-rate\" role=\"group\" aria-label=\"Rate from 1 to 5 stars\">", esc(&x.question));
            for v in 1..=5u8 {
                let on = o.review_rating.map(|r| v <= r).unwrap_or(false);
                let _ = write!(h, "<a class=\"kc-rate-btn{}\" href=\"?rate={v}#kc-review\" data-v=\"{v}\" aria-label=\"{v} star{}\">{}</a>", if on { " is-on" } else { "" }, if v == 1 { "" } else { "s" }, icon(Icon::Star));
            }
            h.push_str("</div>");
            let state = o.review_rating.map(|r| r >= x.threshold);
            let _ = write!(h, "<div class=\"kc-review-good\" data-kc-good{}><p class=\"kc-review-msg\">Thank you! Would you share that on Google? It helps a lot.</p><ul class=\"kc-list\">", if state == Some(true) { "" } else { " hidden" });
            row(h, "Leave a Google review", &x.review_url, Some("Opens Google, takes a minute"), Icon::Star, true);
            let _ = write!(h, "</ul></div><div class=\"kc-review-bad\" data-kc-bad{}><p class=\"kc-review-msg\">Sorry it wasn't great. Tell us what happened below and the owner will get back to you.</p><ul class=\"kc-list\">", if state == Some(false) { "" } else { " hidden" });
            // Google doesn't allow hiding the public option, so it stays here too.
            row(h, "Or leave a public Google review", &x.review_url, None, Icon::Globe, false);
            h.push_str("</ul></div></section>\n");
        }
        Block::CheckIn(x) => {
            sec_open(h, "checkin", &x.title);
            let _ = write!(h, "<p class=\"kc-event-note\">Check in with the email or phone you used to RSVP.{}</p></section>\n", if x.allow_walk_in { " No RSVP? You can still check in." } else { "" });
        }
        Block::Booking(x) => {
            let Some(view) = &o.booking else { return };
            sec_open(h, "booking", &x.title);
            h.push_str("<ul class=\"kc-list\">");
            for slot in view.slots.iter().take(6) {
                row(h, &slot.label, &slot.url, x.duration_label.as_deref(), Icon::Calendar, false);
            }
            row(h, "See all times", &view.url, None, Icon::Calendar, view.slots.is_empty());
            h.push_str("</ul></section>\n");
        }
        Block::Form(_) => {
            if let Some(f) = &c.form {
                if t.form == FormPlacement::Inline {
                    let has_review = c.blocks.iter().find_map(|b| if let Block::Review(r) = b { Some(r) } else { None });
                    match has_review {
                        // The private note only shows after a low rating.
                        Some(r) => {
                            let bad = o.review_rating.map(|v| v < r.threshold).unwrap_or(false);
                            let _ = writeln!(h, "<section class=\"kc-sec kc-form-inline\" id=\"kc-form\" data-kc-review-form{}>", if bad { "" } else { " hidden" });
                        }
                        None => h.push_str("<section class=\"kc-sec kc-form-inline\" id=\"kc-form\">\n"),
                    }
                    form_inner(h, f, c, o, false);
                    h.push_str("</section>\n");
                }
            }
        }
    }
}

fn form_inner(h: &mut String, f: &LeadForm, c: &CardContent, o: &RenderOptions, sheet: bool) {
    let has_review = c.blocks.iter().any(|b| b.kind() == BlockKind::Review);
    let next = f.thank_you.as_ref().and_then(|id| o.cards.get(id)).map(|lc| if o.embed { lc.embed_url.clone() } else { lc.url.clone() });
    let _ = writeln!(h, "<form class=\"kc-form\" method=\"post\" action=\"{}\" data-kc-form{}>", href(&o.lead_url), next.map(|n| format!(" data-kc-next=\"{}\"", href(&n))).unwrap_or_default());
    if sheet {
        let _ = writeln!(h, "<div class=\"kc-sheet-head\"><h2 id=\"kc-form-title\">{}</h2><button class=\"kc-x\" type=\"button\" data-kc-close aria-label=\"Close\"><svg viewBox=\"0 0 24 24\" aria-hidden=\"true\"><path d=\"M6 6l12 12M18 6L6 18\"/></svg></button></div>", esc(&f.title));
    } else {
        let _ = writeln!(h, "<h2 class=\"kc-form-title\">{}</h2>", esc(&f.title));
    }
    if let Some(i) = &f.intro {
        let _ = writeln!(h, "<p class=\"kc-form-intro\">{}</p>", esc(i));
    }
    if o.form_sent {
        let msg = o.notice.as_deref().or(f.success.as_deref()).unwrap_or("Thanks. We'll be in touch soon.");
        let _ = writeln!(h, "<p class=\"kc-form-done\" role=\"status\">{}</p>", esc(msg));
        h.push_str("</form>\n");
        return;
    }
    h.push_str("<div class=\"kc-form-fields\">\n");
    if f.fields.name {
        h.push_str("<label class=\"kc-field\"><span>Name</span><input name=\"name\" autocomplete=\"name\" required maxlength=\"80\"></label>\n");
    }
    if f.fields.phone {
        h.push_str("<label class=\"kc-field\"><span>Phone</span><input name=\"phone\" type=\"tel\" inputmode=\"tel\" autocomplete=\"tel\" required maxlength=\"24\"></label>\n");
    }
    if f.fields.email {
        let req = if f.fields.phone { "" } else { " required" };
        h.push_str(&format!("<label class=\"kc-field\"><span>Email</span><input name=\"email\" type=\"email\" inputmode=\"email\" autocomplete=\"email\"{req} maxlength=\"120\"></label>\n"));
    }
    if f.fields.company {
        h.push_str("<label class=\"kc-field\"><span>Company</span><input name=\"company\" autocomplete=\"organization\" maxlength=\"80\"></label>\n");
    }
    if f.fields.guests {
        let max = f.fields.max_guests.clamp(1, 20);
        let _ = write!(h, "<label class=\"kc-field\"><span>How many people, including you?</span><select name=\"guests\" required>");
        for n in 1..=max {
            let _ = write!(h, "<option value=\"{n}\"{}>{n}</option>", if n == 1 { " selected" } else { "" });
        }
        h.push_str("</select></label>\n");
    }
    if f.fields.topic {
        let _ = writeln!(h, "<label class=\"kc-field\"><span>{}</span><input name=\"topic\" required maxlength=\"120\"></label>", esc(f.fields.topic_label.as_deref().unwrap_or("Topic")));
    }
    if f.fields.link {
        let _ = writeln!(h, "<label class=\"kc-field\"><span>{}</span><input name=\"link\" type=\"url\" inputmode=\"url\" placeholder=\"https://\" maxlength=\"300\"></label>", esc(f.fields.link_label.as_deref().unwrap_or("Link")));
    }
    if f.fields.message {
        let _ = writeln!(h, "<label class=\"kc-field\"><span>{}</span><textarea name=\"message\" rows=\"3\" maxlength=\"1000\"></textarea></label>", esc(f.fields.message_label.as_deref().unwrap_or("Message")));
    }
    if let Some(cons) = &f.consent {
        let _ = writeln!(h, "<label class=\"kc-consent\"><input type=\"checkbox\" name=\"consent\" value=\"yes\" required><span>{}</span></label>", esc(cons));
    }
    if has_review {
        let _ = writeln!(h, "<input type=\"hidden\" name=\"rating\" value=\"{}\" data-kc-rating>", o.review_rating.map(|v| v.to_string()).unwrap_or_default());
    }
    h.push_str("<input class=\"kc-hp\" type=\"text\" name=\"company_website\" tabindex=\"-1\" autocomplete=\"off\" aria-hidden=\"true\">\n");
    // The shared bot-trap name (kanban t_78dcb220) and the submit timer, stamped by kinetic.js at
    // page load; absent (no JS) passes, so a real visitor without JS still sends their lead.
    h.push_str("<input class=\"kc-hp\" type=\"text\" name=\"website\" tabindex=\"-1\" autocomplete=\"off\" aria-hidden=\"true\">\n");
    h.push_str("<input type=\"hidden\" name=\"form_ts\" value=\"\">\n");
    // The lead keeps the UTM tags the visitor came with.
    for (k, v) in &o.incoming_utm {
        let _ = writeln!(h, "<input type=\"hidden\" name=\"{}\" value=\"{}\">", esc(k), esc(v));
    }
    let _ = writeln!(h, "<button class=\"kc-btn kc-btn--primary\" type=\"submit\"><span>{}</span></button>", esc(f.button.as_deref().unwrap_or(&f.title)));
    h.push_str("<p class=\"kc-form-error\" role=\"alert\" hidden>That didn't go through. Check the fields and try again.</p>\n</div>\n");
    let _ = writeln!(h, "<p class=\"kc-form-done\" role=\"status\" hidden>{}</p>", esc(f.success.as_deref().unwrap_or("Thanks. We'll be in touch soon.")));
    h.push_str("</form>\n");
}

fn offset_seconds(s: &str) -> i64 {
    if s.len() < 20 {
        return 0;
    }
    let tz = s[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let sign = match tz.chars().next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => return 0,
    };
    let hh: i64 = tz.get(1..3).and_then(|x| x.parse().ok()).unwrap_or(0);
    let mm: i64 = tz.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
    sign * (hh * 3600 + mm * 60)
}

/// ("Fri, Mar 12, 2027", "6:30 PM") in the event's own offset.
pub fn human_time(unix: i64, offset: i64) -> (String, String) {
    let t = unix + offset;
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    // Civil from days (Howard Hinnant).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let wd = (days + 4).rem_euclid(7) as usize; // 1970-01-01 was a Thursday
    const W: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (hh, mi) = (secs / 3600, (secs % 3600) / 60);
    let (h12, ap) = match hh {
        0 => (12, "AM"),
        1..=11 => (hh, "AM"),
        12 => (12, "PM"),
        _ => (hh - 12, "PM"),
    };
    (format!("{}, {} {}, {}", W[wd], M[(m - 1) as usize], d, y), format!("{h12}:{mi:02} {ap}"))
}

/// Renders the template's own sample (picker previews).
pub fn render_sample(template_id: &str, theme: Option<ThemeId>, o: &RenderOptions) -> Option<String> {
    let t = catalog::template(template_id)?;
    let mut c = t.sample.clone();
    if theme.is_some() {
        c.theme = theme;
    }
    Some(render_page(&c, o))
}
