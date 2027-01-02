//! Server-side renderer for the `kinetic_cards.layout_blocks` JSONB column.
//!
//! ## Why this module exists (kanban t_f1a4f9df)
//!
//! `kinetic_handler::render_card` resolved `layout_blocks` and then rendered none of it: both
//! `cta_html` and `social_html` were built as `String::new()` with the comment "pulled from
//! layout_blocks by front-end JS". There is no such front-end JS — the served page's only
//! `<script>` is the inline `POST /card/<id>/track` tracker — so a card whose blocks carry a
//! fully configured `lead_form` served a page with **zero** `<form>`/`<input>`/`<button>` while
//! the served guide promises "Kinetic Card Forms — Add a lead capture form block to any Kinetic
//! landing card. Visitors submit their info directly through the card."
//!
//! ## What this renderer does and does NOT do
//!
//! * It renders the block vocabulary the DATA actually uses (measured 2026-09-26): the five live
//!   `lead_form` cards and four `business_card` cards carry `hero`, `features`, `lead_form` and
//!   `business_card`, and `templates.json` adds `bio_link`, `mini_funnel` and `thank_you`.
//!   `buttons`, `social(s)`, `link`, `image`, `video` and `qr` are rendered too because the served
//!   guide's Layout Blocks table names them and/or the shipped schema declares them.
//! * Unknown `type` values are **ignored**, silently — a block type nobody ships a renderer for
//!   must never break the page (same rule as `templates.rs`'s overlay handling).
//! * It does NOT resurrect `templates/micro_page.html` + `templates.rs`'s `PageTemplate`. That
//!   template is a complete block renderer but it is DEAD CODE (`PageTemplate` is instantiated
//!   nowhere in `src/`), it is a *different page shell* (swapping `render_card` onto it would
//!   change all 27 live cards, not just the ones carrying blocks), it pulls a third-party
//!   `https://cdn.tailwindcss.com` script onto the public page, and its lead capture is a MODAL
//!   (`openModal()`) while the guide and the stored data both say *inline*. The markup here is
//!   self-contained CSS in the card's own `<style>`, driven by the card's own colours.
//! * It is strictly ADDITIVE: for a card with no blocks (or blocks nobody renders) every returned
//!   string is empty, so the served page is byte-identical to what it was before.
//!
//! ## Security notes
//!
//! Every text value is `html_escape`d, every href goes through [`safe_url`] (a `javascript:` /
//! `data:` link is dropped, not rendered) and every CSS fragment (hero gradient) goes through
//! [`safe_css_fragment`], so a stored value cannot break out of the `style` attribute.

use crate::templates::html_escape;
use serde_json::Value;

/// A CTA button row from the `kinetic_buttons` table (the app's only button WRITER is the card
/// editor's "CTA buttons" box, which POSTs `{label,url}` to `/api/v1/kinetic/cards/:id/buttons`).
#[derive(Debug, Clone)]
pub struct CardButton {
    pub label: String,
    pub url: String,
    /// Migration 0017 vocabulary: `'url' | 'lead_form' | 'sms'`.
    pub action_type: String,
}

/// The pieces `render` hands back to `render_card`.
#[derive(Debug, Default, Clone)]
pub struct Rendered {
    /// `""` or `"\n<div class=\"kblocks\">…</div>"` — inserted right after the card's `</div>`.
    pub section: String,
    /// `""` or CSS rules ending in a newline — inserted right before `</style>`.
    pub css: String,
    /// `""` or `"\n<script>…</script>"` — inserted right before `</body>`.
    pub script: String,
    /// True when at least one `lead_form` block rendered (the script is only needed then).
    pub has_lead_form: bool,
    /// The block types that actually produced markup, in order (evidence for the audit).
    pub rendered: Vec<String>,
    /// How many blocks asked for attention (`animation` = pulse/glow/wiggle/bounce) AND were
    /// allowed to animate. The editor warns past 2; this is the number it warns with, read from
    /// the same pass that drew the page so a warning can never disagree with what shipped.
    pub animated: usize,
}

impl Rendered {
    /// The value for a card with no renderable blocks: every field empty, i.e. the page is
    /// byte-identical to the pre-t_f1a4f9df output.
    pub fn nothing() -> Self {
        Self::default()
    }
}

/// Everything the block markup needs that comes from the card row rather than the block itself.
pub struct BlockOptions<'a> {
    /// `kinetic_cards.accent_color` — the theme colour the button/inputs are drawn from.
    pub accent: &'a str,
    /// `kinetic_cards.bg_color` / `text_color` — the page's own ground and ink, so a pop-up form's
    /// sheet is drawn in the card's theme rather than a fixed light panel over a dark page (David,
    /// 2026-12-28).
    pub bg: &'a str,
    pub text: &'a str,
    /// Where the `lead_form` posts: `/<prefix>/<slug>/lead` on the page's OWN prefix.
    pub lead_action: &'a str,
    /// Where the card's savable contact file is served: `/<prefix>/<slug>/vcard` on the page's
    /// OWN prefix. Empty means a business-card block renders no "Save contact" button.
    pub vcard_href: &'a str,
    /// The page is a DIGITAL BUSINESS CARD (`template_type = 'business_card'`, or the legacy theme
    /// id `biz_executive`). A card has a fixed shape, so a lead form there is ALWAYS the pop-up,
    /// whatever a stored block says (David, 2026-12-11: "the form must not be inline at all").
    pub business_card: bool,
    /// The card's own title — the person's name on a business card. The avatar block's monogram
    /// falls back to the person's INITIALS (DG), never the company's first letter (David,
    /// 2026-12-28).
    pub card_name: &'a str,
    /// The card's `avatar_url` — the person's photo, uploaded in the console's "Avatar/Logo URL".
    /// The avatar block prefers it; the initials above are the fallback when there is no photo.
    pub card_avatar: &'a str,
    /// The company name, read from the avatar block's catchphrase (the caption dropped from under
    /// the circle) so the role line can carry "Title · Company" instead (David, 2026-12-28).
    pub company: &'a str,
    /// The Turnstile widget markup (kanban t_567b4c37) for a first-party page, placed INSIDE the
    /// lead form so the widget's hidden `cf-turnstile-response` input is posted with it. EMPTY on
    /// a custom-domain card, a host that is not the sitekey's, or when no sitekey is configured.
    pub turnstile_widget: &'a str,
    /// The workspace's CoreSwift booking page, resolved BEFORE render from the tenant's CoreSwift
    /// connection (`coreswift::booking_page_url`): the `booking_url` of its calendar. EMPTY when
    /// the workspace has no CoreSwift connection / calendar. A `calendar_link` block with no URL of
    /// its own links here (David, 2027-01-01: the block goes straight to CoreSwift, one path, no
    /// third-party calendar to paste).
    pub calendar_url: &'a str,
}

/// The sentence a refused write gets, verbatim (David, 2026-12-11). The editor shows the API's own
/// error text, so this IS the customer-facing copy — keep it one sentence with no field names.
pub const INLINE_FORM_ON_CARD_REFUSAL: &str =
    "On a business card a form opens in a pop-up — an inline form would distort the card.";

/// Whether `blocks` asks for an INLINE lead form on a digital business card — the one combination
/// this product refuses to store. An ABSENT `display` is the pop-up (the default since 2026-12-11),
/// so it is not refused; only an explicit `display:"inline"` (or `popup:false`) on a business card is.
pub fn inline_lead_form_on_business_card(blocks: &Value, page_type: Option<&str>) -> bool {
    let is_business_card = page_type
        .map(|t| t.trim().eq_ignore_ascii_case("business_card"))
        .unwrap_or(false);
    if !is_business_card {
        return false;
    }
    blocks
        .as_array()
        .map(|arr| {
            arr.iter().any(|b| {
                let is_form = b
                    .get("type")
                    .and_then(|v| v.as_str())
                    .map(|t| t.trim().eq_ignore_ascii_case("lead_form"))
                    .unwrap_or(false);
                if !is_form {
                    return false;
                }
                let display_inline = b
                    .get("display")
                    .and_then(|v| v.as_str())
                    .map(|d| d.trim().eq_ignore_ascii_case("inline"))
                    .unwrap_or(false);
                let popup_false = b.get("popup").and_then(|v| v.as_bool()) == Some(false);
                display_inline || popup_false
            })
        })
        .unwrap_or(false)
}

/// The selector the lead-form script binds to; also what a `kinetic_buttons` row whose
/// `action_type='lead_form'` submits.
const FORM_ATTR: &str = "data-kc-lead";
/// id of the first rendered lead form (a `lead_form` button submits this one).
const FIRST_FORM_ID: &str = "kc-lead-form-1";

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
}

fn esc(v: Option<&str>) -> String {
    html_escape(v.unwrap_or(""))
}

/// A person's initials from a full name: the first letter of the first word and the first letter
/// of the last word (uppercased), or just the first letter of a single-word name. "David J
/// Giraudy" → "DG". The business-card photo circle falls back to these initials, never the
/// company's first letter (David, 2026-12-28).
fn initials_of(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| !w.is_empty()).collect();
    let mut ini = String::new();
    if let Some(first) = words.first().and_then(|w| w.chars().next()) {
        ini.push(first.to_ascii_uppercase());
    }
    if words.len() > 1 {
        if let Some(last) = words.last().and_then(|w| w.chars().next()) {
            ini.push(last.to_ascii_uppercase());
        }
    }
    ini
}

/// An href that can be rendered, or `None` when the stored value must not become a link.
///
/// `javascript:`/`data:`/`vbscript:` and anything with control characters are refused; http(s),
/// mailto:, tel:, sms:, root-relative (`/…`) and fragment (`#…`) targets are allowed.
///
/// A bare hostname (`zaarhub.com/palm-bay`, the shape a person types into a "URL" box and the shape
/// the card's own authoring tools store) is accepted and given `https://`. Before this it was
/// refused, which silently DELETED the whole block from the page — a link row with no visible
/// reason to be missing (kanban t_fc4d9e05).
pub fn safe_url(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 2000 || t.chars().any(|c| c.is_control()) {
        return None;
    }
    let l = t.to_ascii_lowercase();
    if l.starts_with("http://")
        || l.starts_with("https://")
        || l.starts_with("mailto:")
        || l.starts_with("tel:")
        || l.starts_with("sms:")
        || t.starts_with('/')
        || t.starts_with('#')
    {
        return Some(t.to_string());
    }
    bare_host_url(t)
}

/// THE PAGE'S OWN PHOTO, for a shared-link preview (kanban t_94bee226).
///
/// Walks the card's blocks in the order they appear on the page and returns the first PICTURE
/// they carry — a hero's photo, an Image block, an avatar/portrait block, a mini-page panel's
/// picture, a business card's photo, or any catalogue block that draws a media slot. This is the
/// "they should be able to show their own image" half of the preview chain: it sits right after
/// the owner's explicit "Share image" (`seo_image`) and ahead of the small round profile picture.
///
/// Two kinds of value are deliberately NOT treated as a photo: a `qr` block's `image_url` (a
/// scannable code, not a picture of the page) and a link block's `url` (a destination, not an
/// image). Every candidate must still pass [`safe_url`], so only http(s) / root-relative URLs can
/// ever become an og:image.
pub fn share_image(blocks: &Value) -> Option<String> {
    for b in blocks.as_array()? {
        if !b.is_object() {
            continue;
        }
        let ty = s(b, "type").unwrap_or("");
        let cand = match ty {
            "hero" | "hero_page" => s(b, "hero_image_url").or_else(|| s(b, "image_url")),
            "avatar" => s(b, "image_url")
                .or_else(|| s(b, "avatar_url"))
                .or_else(|| s(b, "image")),
            "business_card" => s(b, "avatar_url")
                .or_else(|| s(b, "image_url"))
                .or_else(|| s(b, "image")),
            "image" | "image_block" => s(b, "image_url").or_else(|| s(b, "image")),
            "mini_funnel" | "hero_split" | "profile_split" | "instructor_card" | "host_card"
            | "featured_media" | "hero_media" | "teaser_image" | "media_preview"
            | "book_showcase" | "hero_bg" | "product_gallery" | "impact_gallery"
            | "avatar_mosaic" | "music_player" => {
                first(b, &["image_url", "image", "photo_url", "avatar_url", "url"])
            }
            "qr" => None,
            _ => s(b, "image_url")
                .or_else(|| s(b, "photo_url"))
                .or_else(|| s(b, "hero_image_url")),
        };
        if let Some(u) = cand.and_then(safe_url) {
            return Some(u);
        }
    }
    None
}

/// `"zaarhub.com/palm-bay"` → `Some("https://zaarhub.com/palm-bay")`, `None` for anything that is not
/// provably a hostname + optional path. The host part must be letters/digits/dots/hyphens with a
/// dotted alphabetic suffix, so `javascript:alert(1)` and `data:text/html,…` can never qualify.
///
/// `pub` because the lead-capture website validator reuses this exact shape (a bare host or an
/// `http(s)` body must be a real host — letters/digits/dots/hyphens with a dotted alphabetic TLD).
pub fn bare_host_url(t: &str) -> Option<String> {
    let host = t.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || !host.contains('.') || host != host.trim() {
        return None;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return None;
    }
    if host.starts_with('.') || host.starts_with('-') || host.ends_with('.') {
        return None;
    }
    let tld = host.rsplit('.').next().unwrap_or("");
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    // The rest of the value (path/query/fragment) must still be made of URL-safe characters; a
    // space or a control character means it was never a URL.
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/?#&=%._~+:@!$()*,'-".contains(c))
    {
        return None;
    }
    Some(format!("https://{t}"))
}

/// A CSS fragment (the hero's `gradient_colors` / `gradient_angle`) that is provably incapable of
/// escaping its declaration: only alphanumerics and `# , % . ( ) -` and spaces are accepted, so
/// `;`, `{`, `}`, quotes and `url(` can never appear.
pub fn safe_css_fragment(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 400 {
        return None;
    }
    t.chars()
        .all(|c| c.is_ascii_alphanumeric() || " #,%.()-".contains(c))
        .then(|| t.to_string())
}

fn field_label(f: &Value) -> String {
    match s(f, "label") {
        Some(l) => l.to_string(),
        None => {
            // "field_name" -> "Field name"
            let n = s(f, "name").unwrap_or("Field");
            let mut c = n.chars();
            match c.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &c.as_str().replace('_', " ")
                }
                None => "Field".to_string(),
            }
        }
    }
}

/// `input[type=…]` for a configured field. Unknown/absent kinds fall back to `text`.
fn input_type(f: &Value) -> &'static str {
    // The live cards spell it `field_type`; templates.json spells the same key `type`.
    match s(f, "field_type").or_else(|| s(f, "type")) {
        Some("email") => "email",
        Some("tel") | Some("phone") => "tel",
        Some("number") => "number",
        Some("date") => "date",
        Some("url") => "url",
        _ => "text",
    }
}

fn is_textarea(f: &Value) -> bool {
    matches!(
        s(f, "field_type").or_else(|| s(f, "type")),
        Some("textarea") | Some("message")
    )
}

fn field_name_attr(f: &Value) -> String {
    html_escape(s(f, "name").unwrap_or(""))
}

/// The configured `fields`, or the default pair the endpoint needs for identity when the block
/// configures none (a form with zero inputs could only ever answer the handler's 400).
///
/// The catalogue spells fields as a bare list of names (`["name","email"]`); the editor and guide
/// spell them as objects (`{"name":"email","type":"email"}`). Both are normalised to objects, and a
/// bare name is given the `field_type` its name implies (`email` → email, `phone` → tel).
fn lead_fields(block: &Value) -> Vec<Value> {
    let raw: Vec<Value> = block
        .get("fields")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut configured: Vec<Value> = Vec::new();
    for f in raw {
        if let Some(name) = f.as_str() {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let ft = if name.contains("email") {
                "email"
            } else if name.contains("phone") || name.contains("tel") {
                "tel"
            } else {
                "text"
            };
            configured.push(serde_json::json!({"name": name, "field_type": ft}));
        } else if s(&f, "name").is_some() {
            configured.push(f);
        }
    }
    if configured.is_empty() {
        vec![
            serde_json::json!({"name":"name","label":"Name","field_type":"text"}),
            serde_json::json!({"name":"email","label":"Email","field_type":"email"}),
        ]
    } else {
        configured
    }
}

fn lead_form_html(block: &Value, opts: &BlockOptions<'_>, index: usize) -> String {
    let action = opts.lead_action;
    let business_card = opts.business_card;
    let accent = opts.accent;
    let bg = opts.bg;
    let text = opts.text;
    let turnstile_widget = opts.turnstile_widget;
    let title = esc(s(block, "form_title"));
    let submit_label = match s(block, "button_text").or_else(|| s(block, "button")) {
        Some(b) => b.to_string(),
        None => "Send".to_string(),
    };
    // The button that OPENS the form reads as a call-to-action, not as the form's submit verb
    // (David 2026-12-28: the trigger read only "Send"). Keep an owner-set CTA verbatim; otherwise
    // fall back to "Get a call back" rather than leaking the submit label into the page.
    let trigger_label = match s(block, "button") {
        Some(b) if !b.trim().is_empty() => b.to_string(),
        _ => match s(block, "button_text") {
            Some(b) if !b.trim().is_empty() && !b.trim().eq_ignore_ascii_case("send") => {
                b.to_string()
            }
            _ => "Get a call back".to_string(),
        },
    };
    let default_ph = s(block, "placeholder").unwrap_or("");
    let mut fields_html = String::new();
    for f in lead_fields(block) {
        let name = field_name_attr(&f);
        if name.is_empty() {
            continue;
        }
        let label = html_escape(&field_label(&f));
        let ph = html_escape(s(&f, "placeholder").unwrap_or(default_ph));
        // `required` is honoured exactly as configured. It is NOT defaulted on: a client-side gate
        // would hide the server's own "A card lead needs a name or an email" answer, which is the
        // outcome this card requires the form to show.
        let req = if f.get("required").and_then(|v| v.as_bool()).unwrap_or(false) {
            " required"
        } else {
            ""
        };
        // CONTRACT CONSTANT (2026-12-07): the browser hint layer. The configured field name is
        // classified against the fleet's standard labels, so email → `type=email`, phone →
        // `type=tel inputmode=tel`, and the matching autocomplete token (§3). Server validation
        // still decides; these hints only shape the keyboard and the browser's autofill.
        let raw_name = s(&f, "name").unwrap_or("");
        let std_field = crate::security::lead_capture::classify(raw_name);
        let ty = match std_field {
            Some("email") => "email",
            Some("phone") => "tel",
            _ => input_type(&f),
        };
        let inputmode = if std_field == Some("phone") {
            " inputmode=\"tel\""
        } else {
            ""
        };
        let autocomplete = match std_field.and_then(crate::security::lead_capture::autocomplete_for)
        {
            Some(tok) => format!(" autocomplete=\"{tok}\""),
            None => String::new(),
        };
        let input = if is_textarea(&f) {
            format!("<textarea name=\"{name}\" rows=\"3\" placeholder=\"{ph}\"{req}></textarea>")
        } else {
            format!(
                "<input type=\"{ty}\"{inputmode}{autocomplete} name=\"{name}\" placeholder=\"{ph}\"{req}>",
            )
        };
        fields_html.push_str(&format!(
            "<label class=\"kfield\"><span>{label}</span>{input}</label>"
        ));
    }
    // novalidate: the server decides what a valid submission is (see the `required` note above).
    //
    // Hidden bot trap (2026-11-24). One off-screen input that no person can see or tab to; a
    // scripted form filler fills it because it reads as a real contact field. `form_script` serialises
    // every input, so a real visitor always sends it empty, and `kinetic_handler::submit_lead` drops a
    // submission that carries a value. Rendered ONLY when this block does not itself declare a
    // `website` field: a customer's own field of that name must never be mistaken for the trap (the
    // server applies the same rule against the stored blocks, so the two cannot disagree).
    let declares_website = lead_fields(block)
        .iter()
        .any(|f| field_name_attr(f) == "website");
    let trap = if declares_website {
        ""
    } else {
        "<input type=\"text\" name=\"website\" value=\"\" tabindex=\"-1\" autocomplete=\"off\" \
         aria-hidden=\"true\" style=\"position:absolute;left:-9999px;top:auto;width:1px;height:1px;\
         overflow:hidden;\">"
    };
    // Submit timer (kanban t_78dcb220): the page script stamps `form_ts` (ms epoch) when it binds
    // the form. Empty/absent (no JS) passes, so a visitor without scripts can still send a lead.
    let timer = "<input type=\"hidden\" name=\"form_ts\" value=\"\">";
    // The marketing-consent checkbox (kanban t_7addc695). A SEPARATE ask from any terms: it is its
    // own optional input, unchecked by default, and the exact wording it shows is the exact wording
    // `submit_lead` records as a consent record — so the record can never disagree with the ask.
    let consent = format!(
        "<label class=\"kfield kconsent\"><input type=\"checkbox\" name=\"marketing_consent\" \
         value=\"yes\"><span>{}</span></label>",
        html_escape(crate::gdpr::MARKETING_CONSENT_WORDING)
    );
    let form_html = format!(
        "<form class=\"kblock kform\" id=\"kc-lead-form-{index}\" {FORM_ATTR}=\"{}\" \
         action=\"{}\" method=\"post\" novalidate>\
         {trap}{timer}<h3 class=\"kform-title\">{title}</h3>{fields_html}{consent}\
         {turnstile_widget}<button type=\"submit\" class=\"kbtn\">{submit_label}</button>\
         <p class=\"kform-msg\" data-kc-msg role=\"status\" aria-live=\"polite\"></p></form>",
        html_escape(action),
        html_escape(action),
    );

    // POP-UP FORM (David, 2026-12-11). On a digital business card an inline form distorts the card's
    // fixed shape and reads as cheap, and on a phone it pushes the content down. The same block now
    // renders as a button that opens the platform's native <dialog> - ESC closes it for free, focus is
    // contained, and no library is added. A BACKDROP click does NOT come free: the native dialog only
    // closes on a click that lands on the <dialog> element itself, so the element carries a one-line
    // handler for it (measured: without it, a tap outside the sheet left it open). `display: "popup"`
    // picks it; anything else keeps the inline form, so every stored block keeps rendering exactly as
    // it did.
    // THE POP-UP IS THE DEFAULT (David, 2026-12-11), not an opt-in: it opens from a button, so it
    // costs the page no layout and works on a phone where a long inline form pushes the content
    // down. Only an explicit `display:"inline"` (or `popup:false`) asks for the inline form, and on
    // a DIGITAL BUSINESS CARD even that is overridden — a card has a fixed shape to keep. The write
    // path refuses to store such a block in the first place (`inline_lead_form_on_business_card`).
    let wants_inline = s(block, "display")
        .map(|d| d.eq_ignore_ascii_case("inline"))
        .unwrap_or(false)
        || block.get("popup").and_then(|v| v.as_bool()) == Some(false);
    let popup = business_card || !wants_inline;
    if !popup {
        return form_html;
    }
    let dlg_id = format!("kc-lead-dialog-{index}");
    format!(
        "<style>\
         .kdlg{{border:0;padding:0;border-radius:18px 18px 0 0;width:100%;max-width:520px;margin:auto auto 0;\
         box-shadow:0 -10px 40px rgba(0,0,0,.55);background:{bg};color:{text};border:1px solid {accent}55}}\
         .kdlg::backdrop{{background:#0f172a66}}\
         .kdlg-bar{{display:flex;align-items:center;justify-content:space-between;padding:14px 16px 4px}}\
         .kdlg-t{{font-size:15px;font-weight:800}}\
         .kdlg-x{{border:0;background:transparent;font-size:26px;line-height:1;padding:0;cursor:pointer;\
         opacity:.55;width:44px;height:44px;display:flex;align-items:center;justify-content:center;color:inherit}}\
         .kdlg .kform{{padding:2px 16px calc(16px + env(safe-area-inset-bottom))}}\
         .kdlg .kform-title{{display:none}}\
         /* 16px is the floor that stops iOS zooming the page when a field is focused (David, 2026-12-11). */\
         .kdlg .kfield input,.kdlg .kfield textarea{{font-size:16px}}\
         /* A full-width thumb target, at least 44px tall. */\
         .kdlg .kbtn{{min-height:44px;width:100%}}\
         @media (min-width:640px){{.kdlg{{border-radius:18px;margin:auto}}}}\
         @media (prefers-reduced-motion:no-preference){{.kdlg[open]{{animation:kdlgin .18s ease-out}}}}\
         @keyframes kdlgin{{from{{transform:translateY(14px);opacity:.6}}to{{transform:none;opacity:1}}}}\
         </style>\
         <button type=\"button\" class=\"kblock kbtn kpop\" data-kc-open=\"{dlg}\" \
         onclick=\"var d=document.getElementById('{dlg}');if(d&&d.showModal){{d.showModal();}}else if(d){{d.setAttribute('open','');}}\">\
         {label}</button>\
         <dialog class=\"kdlg\" id=\"{dlg}\" aria-label=\"{title}\" \
         onclick=\"if(event.target===this)this.close()\">\
         <div class=\"kdlg-bar\"><span class=\"kdlg-t\">{title}</span>\
         <button type=\"button\" class=\"kdlg-x\" aria-label=\"Close\" \
         onclick=\"this.closest('dialog').close()\">&times;</button></div>\
         {form_html}</dialog>",
        dlg = dlg_id,
        label = html_escape(&trigger_label),
        title = title,
        form_html = form_html,
        accent = accent,
        bg = bg,
        text = text,
    )
}

/// A `tel:`/`mailto:` target built from a stored free-form value: a phone number is reduced to a
/// leading `+` plus its digits (the live cards store `+1 (305) 555-0247`), an address is used as-is.
fn contact_href(scheme: &str, raw: &str) -> Option<String> {
    if scheme == "mailto" {
        return Some(format!("mailto:{}", raw.trim()));
    }
    let mut digits = String::new();
    for (i, c) in raw.chars().filter(|c| !c.is_whitespace()).enumerate() {
        match c {
            '0'..='9' => digits.push(c),
            '+' if i == 0 => digits.push('+'),
            _ => {}
        }
    }
    (digits.chars().filter(char::is_ascii_digit).count() >= 3).then(|| format!("tel:{digits}"))
}

fn link_row(label: &str, url: &str, extra: &str) -> Option<String> {
    let href = safe_url(url)?;
    Some(format!(
        "<a class=\"kbtn kbtn-{extra}\" href=\"{}\" rel=\"noopener\">{}</a>",
        html_escape(&href),
        html_escape(label)
    ))
}

/// One plain inline-SVG glyph from the fixed contact set (phone, message, mail, globe, calendar,
/// chat) — the icon slot's replacement for the emoji people typed into labels (David, 2026-12-28).
/// Every path uses `currentColor` so the icon inherits the row's own colour.
fn svg_icon(kind: &str) -> &'static str {
    match kind {
        "phone" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72c.127.96.361 1.903.7 2.81a2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45c.907.339 1.85.573 2.81.7A2 2 0 0 1 22 16.92z\"/></svg>",
        "message" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z\"/></svg>",
        "mail" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><rect x=\"2\" y=\"4\" width=\"20\" height=\"16\" rx=\"2\"/><path d=\"m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7\"/></svg>",
        "globe" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20\"/><path d=\"M2 12h20\"/></svg>",
        "calendar" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><rect x=\"3\" y=\"4\" width=\"18\" height=\"18\" rx=\"2\" ry=\"2\"/><line x1=\"16\" y1=\"2\" x2=\"16\" y2=\"6\"/><line x1=\"8\" y1=\"2\" x2=\"8\" y2=\"6\"/><line x1=\"3\" y1=\"10\" x2=\"21\" y2=\"10\"/></svg>",
        "chat" => "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"18\" height=\"18\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><path d=\"M14 9a2 2 0 0 1-2 2H6l-4 4V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2z\"/><path d=\"M18 9h2a2 2 0 0 1 2 2v11l-4-4h-6a2 2 0 0 1-2-2v-1\"/></svg>",
        _ => "",
    }
}

/// The icon the row gets, chosen by its URL scheme: `tel:` → phone, `sms:` → message, `mailto:` →
/// mail, `http(s):` → globe. An unrecognised scheme gets no icon. This is the automatic icon set
/// that replaces the emoji stored in label text, so the icon slot is never empty (David 2026-12-28).
fn scheme_icon(url: &str) -> &'static str {
    let l = url.to_ascii_lowercase();
    if l.starts_with("tel:") {
        svg_icon("phone")
    } else if l.starts_with("sms:") {
        svg_icon("message")
    } else if l.starts_with("mailto:") {
        svg_icon("mail")
    } else if l.starts_with("http://") || l.starts_with("https://") {
        svg_icon("globe")
    } else {
        ""
    }
}

/// The human-readable value a contact row shows on its second line: a phone's digits, an email
/// address, or a website's bare host (no scheme, no path). A street address is NEVER returned —
/// only call/text/email/website values exist on a business card.
fn contact_value(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    let l = t.to_ascii_lowercase();
    if l.starts_with("mailto:") {
        return Some(t.trim_start_matches("mailto:").trim().to_string());
    }
    if l.starts_with("tel:") || l.starts_with("sms:") {
        let digits: String = t
            .trim_start_matches("tel:")
            .trim_start_matches("sms:")
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '+')
            .collect();
        return (!digits.is_empty()).then_some(digits);
    }
    if l.starts_with("http://") || l.starts_with("https://") {
        // bare host, dropping scheme/path/query — the "Website" value reads `swiftsoftware.net`
        let host = t
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(t)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or(t);
        return (!host.is_empty()).then(|| host.to_string());
    }
    None
}

/// `{platform|icon|name, url|href}` rows — the shape both `bio_link` and `thank_you` use, with
/// `platform` (templates.json) and `icon` (the shipped enum) accepted for the same slot.
fn socials_html(block: &Value) -> String {
    let mut out = String::new();
    let Some(items) = block
        .get("social_links")
        .or_else(|| block.get("items"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for it in items {
        let label = s(it, "platform")
            .or_else(|| s(it, "icon"))
            .or_else(|| s(it, "name"));
        let url = s(it, "url").or_else(|| s(it, "href"));
        let (Some(label), Some(url)) = (label, url) else {
            continue;
        };
        if let Some(a) = link_row(label, url, "social") {
            out.push_str(&a);
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("<div class=\"ksocials\">{out}</div>")
}

/// `[{label, url}]` or `[{label, href}]` rows: the `buttons` block, `bio_link.buttons`, or the
/// generic `items` list a button/action block may carry instead.
fn button_rows_html(block: &Value) -> String {
    let mut out = String::new();
    let Some(items) = block
        .get("buttons")
        .or_else(|| block.get("items"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for it in items {
        let label = s(it, "label").or_else(|| s(it, "text"));
        let url = s(it, "url").or_else(|| s(it, "href"));
        let (Some(label), Some(url)) = (label, url) else {
            continue;
        };
        if let Some(a) = link_row(label, url, "block") {
            out.push_str(&a);
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("<div class=\"kbuttons\">{out}</div>")
}

fn image_html(url: &str, alt: &str, class: &str) -> Option<String> {
    let src = safe_url(url)?;
    Some(format!(
        "<img class=\"{class}\" src=\"{}\" alt=\"{}\" loading=\"lazy\">",
        html_escape(&src),
        html_escape(alt)
    ))
}

fn hero_html(block: &Value) -> String {
    let angle = s(block, "gradient_angle")
        .and_then(safe_css_fragment)
        .unwrap_or_else(|| "135deg".to_string());
    let colors = s(block, "gradient_colors").and_then(safe_css_fragment);
    let style = match colors {
        Some(c) => format!(" style=\"background:linear-gradient({angle}, {c})\""),
        None => String::new(),
    };
    let mut out = format!("<section class=\"kblock khero\"{style}>");
    if let Some(u) = s(block, "hero_image_url") {
        if let Some(img) = image_html(u, "", "khero-img") {
            out.push_str(&img);
        }
    }
    if let Some(v) = s(block, "video_url") {
        if let Some(url) = safe_url(v) {
            // Only a direct video file is embedded; a page URL is not a video source.
            if url.to_ascii_lowercase().ends_with(".mp4") {
                out.push_str(&format!(
                    "<video class=\"khero-img\" src=\"{}\" muted playsinline controls></video>",
                    html_escape(&url)
                ));
            }
        }
    }
    if let Some(b) = s(block, "badge") {
        out.push_str(&format!("<span class=\"kbadge\">{}</span>", html_escape(b)));
    }
    // The catalogue spells the heading `headline`; the guide/live cards spell it `title`.
    if let Some(t) = s(block, "title").or_else(|| s(block, "headline")) {
        out.push_str(&format!(
            "<h2 class=\"khero-title\">{}</h2>",
            html_escape(t)
        ));
    }
    if let Some(st) = s(block, "subtitle") {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(st)));
    }
    if let (Some(text), Some(url)) = (s(block, "cta_text"), s(block, "cta_url")) {
        if let Some(a) = link_row(text, url, "hero") {
            out.push_str(&a);
        }
    } else if let Some(p) = s(block, "cta_primary") {
        // The catalogue carries a label but no target, so render a non-clickable primary CTA.
        out.push_str(&format!(
            "<button type=\"button\" class=\"kbtn kbtn-block\">{}</button>",
            html_escape(p)
        ));
    }
    if let Some(s2) = s(block, "cta_secondary") {
        out.push_str(&format!(
            "<button type=\"button\" class=\"kbtn kbtn-block kbtn-ghost\">{}</button>",
            html_escape(s2)
        ));
    }
    out.push_str("</section>");
    out
}

fn features_html(block: &Value) -> String {
    let mut items = String::new();
    let mut intro = String::new();
    if let Some(arr) = block.get("items").and_then(|v| v.as_array()) {
        for it in arr {
            let title = esc(s(it, "title"));
            let desc = esc(s(it, "description")
                .or_else(|| s(it, "body"))
                .or_else(|| s(it, "desc")));
            if title.is_empty() && desc.is_empty() {
                continue;
            }
            // A description with no title is an intro line, not a card: the empty <h3> rendered a
            // blank card box (David 2026-12-28). Hoist it above the grid instead.
            if title.is_empty() {
                intro.push_str(&format!("<p class=\"kfeat-intro\">{}</p>", desc));
                continue;
            }
            items.push_str(&format!(
                "<div class=\"kfeat\">\
                 <h3 class=\"kfeat-title\">{title}</h3>\
                 <p class=\"kfeat-desc\">{desc}</p></div>"
            ));
        }
    }
    if items.is_empty() && intro.is_empty() {
        return String::new();
    }
    let heading = match s(block, "title").or_else(|| s(block, "headline")) {
        Some(t) => format!("<h2 class=\"ksect-title\">{}</h2>", html_escape(t)),
        None => String::new(),
    };
    format!("<section class=\"kblock\">{heading}{intro}<div class=\"kfeatures\">{items}</div></section>")
}

/// Strip a LEADING emoji cluster (emoji codepoints, variation selectors, zero-width joiners and
/// the space that follows) from a label, so "✉️ Email me" reads "Email me". The emoji set is the
/// same block the card owners typed into labels instead of the icon slot (David, 2026-12-28).
fn strip_leading_emoji(label: &str) -> &str {
    let mut idx = 0;
    for ch in label.chars() {
        let cp = ch as u32;
        let is_emoji = matches!(
            cp,
            0x1F300..=0x1FAFF
                | 0x2600..=0x27BF
                | 0xFE00..=0xFE0F
                | 0x200D
                | 0x2190..=0x21FF
                | 0x2300..=0x23FF
                | 0x2B00..=0x2BFF
        );
        if is_emoji || ch == ' ' {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    &label[idx..]
}

/// Whether a (stripped) link label names a contact row's website — the one place an `https:` link
/// still shows its value as a second line rather than reading as a plain link.
fn is_contact_label(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "website" | "web" | "site" | "url" | "domain" | "www"
    )
}

/// One contact row: the scheme's inline SVG icon, the label on line one and the human value on
/// line two (David, 2026-12-28: "Call / (929) 309-7465"). A street address never reaches here —
/// only call/text/email/website rows exist.
fn contact_row_html(label: &str, value: &str, href: &str) -> String {
    format!(
        "<a class=\"kbc-row\" href=\"{}\" rel=\"noopener\"><span class=\"kbc-row-ico\">{}</span>\
         <span class=\"kbc-row-txt\"><span class=\"kbc-row-label\">{}</span>\
         <span class=\"kbc-row-value\">{}</span></span></a>",
        html_escape(href),
        scheme_icon(href),
        html_escape(label),
        html_escape(value)
    )
}

/// The business card's buttons split into (primary, secondary): the FIRST button (or one marked
/// `primary:true`) is the single filled call-to-action, every later one is a ghost/secondary link
/// (David, 2026-12-28 — one main button, the rest secondary).
fn business_card_buttons_html(block: &Value) -> (String, String) {
    let mut primary = String::new();
    let mut secondary = String::new();
    let items = block
        .get("buttons")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut first = true;
    for it in &items {
        let label = s(it, "label").or_else(|| s(it, "text"));
        let url = s(it, "url").or_else(|| s(it, "href"));
        let (Some(label), Some(url)) = (label, url) else {
            continue;
        };
        let Some(href) = safe_url(url) else {
            continue;
        };
        let is_primary = it.get("primary").and_then(|v| v.as_bool()).unwrap_or(false) || first;
        let row = format!(
            "<a class=\"kbtn kbtn-block{}\" href=\"{}\" rel=\"noopener\">{}</a>",
            if is_primary { "" } else { " kbtn-ghost" },
            html_escape(&href),
            html_escape(label)
        );
        if is_primary {
            primary.push_str(&row);
        } else {
            secondary.push_str(&row);
        }
        first = false;
    }
    (primary, secondary)
}

fn business_card_html(block: &Value, opts: &BlockOptions<'_>) -> String {
    let mut out = String::from("<section class=\"kblock kbc\">");
    // PHOTO (David, 2026-12-28): the person's picture (the card's avatar, handed in by
    // render_card), else the person's INITIALS — never the company's first letter.
    let name = s(block, "name").map(str::to_string).or_else(|| {
        let n = opts.card_name.trim();
        (!n.is_empty()).then(|| n.to_string())
    });
    let initials = name.as_deref().map(initials_of).unwrap_or_default();
    let photo = s(block, "avatar_url").or_else(|| s(block, "company_logo_url"));
    match photo.and_then(|u| image_html(u, "", "kbc-av")) {
        Some(img) => out.push_str(&format!("<div class=\"kbc-photo\">{img}</div>")),
        None => out.push_str(&format!(
            "<div class=\"kbc-photo\"><div class=\"kbc-mono\">{}</div></div>",
            html_escape(&initials)
        )),
    }
    // NAME is the <h1> — the person's name at the top, once (David, 2026-12-28).
    if let Some(n) = &name {
        out.push_str(&format!("<h1 class=\"kbc-name\">{}</h1>", html_escape(n)));
    }
    // ROLE LINE: "Title · Company". The block's own `company` wins; otherwise the card-level
    // company (the avatar block's catchphrase) so the role line is never doubled.
    let title = s(block, "title");
    let company = s(block, "company").map(str::to_string).or_else(|| {
        let c = opts.company.trim();
        (!c.is_empty()).then(|| c.to_string())
    });
    let role = [title.map(str::to_string), company]
        .into_iter()
        .flatten()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    if !role.is_empty() {
        out.push_str(&format!("<p class=\"kbc-role\">{}</p>", html_escape(&role)));
    }
    if let Some(h) = s(block, "headline") {
        out.push_str(&format!("<p class=\"kbc-head\">{}</p>", html_escape(h)));
    }
    // INTRO paragraph.
    if let Some(b) = s(block, "biography").or_else(|| s(block, "catchphrase")) {
        out.push_str(&format!("<p class=\"kbc-intro\">{}</p>", html_escape(b)));
    }
    // MAIN BUTTON first (the one filled call-to-action), then the CONTACT ROWS, then the
    // SECONDARY links — the fixed business-card order (David, 2026-12-28).
    let (primary_btn, secondary_btn) = business_card_buttons_html(block);
    if !primary_btn.is_empty() {
        out.push_str(&format!("<div class=\"kbc-buttons\">{primary_btn}</div>"));
    }
    // CONTACT ROWS (label + value + icon): the flat phone/email/website fields and the rich lists.
    let mut rows = String::new();
    for (key, scheme, label) in [("phone", "tel", "Call"), ("email", "mailto", "Email")] {
        if let Some(v) = s(block, key) {
            if let Some(href) = contact_href(scheme, v) {
                rows.push_str(&contact_row_html(label, v, &href));
            }
        }
    }
    for list in ["phones", "emails"] {
        let (scheme, label) = if list == "phones" {
            ("tel", "Call")
        } else {
            ("mailto", "Email")
        };
        if let Some(arr) = block.get(list).and_then(|v| v.as_array()) {
            for it in arr {
                if let Some(v) = s(it, "value") {
                    if let Some(href) = contact_href(scheme, v) {
                        rows.push_str(&contact_row_html(label, v, &href));
                    }
                }
            }
        }
    }
    if let Some(w) = s(block, "website") {
        let href = if w.to_ascii_lowercase().starts_with("http") {
            w.to_string()
        } else {
            format!("https://{w}")
        };
        let value = contact_value(&href).unwrap_or_else(|| w.to_string());
        rows.push_str(&contact_row_html("Website", &value, &href));
    }
    if !rows.is_empty() {
        out.push_str(&format!("<div class=\"kbc-rows\">{rows}</div>"));
    }
    if !secondary_btn.is_empty() {
        out.push_str(&format!("<div class=\"kbc-buttons\">{secondary_btn}</div>"));
    }
    out.push_str(&socials_html(block));
    out.push_str("</section>");
    out
}

/// Escape one vCard 3.0 text value: the backslash, semicolon and comma are structural and a line
/// break would end the property early, so a value can never break out of its own line.
fn vesc(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' | '\r' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

/// Fold a vCard at 75 octets with a leading-space continuation (the 3.0 rule). Folding walks
/// characters, so a multi-byte character is never split in half.
fn fold_vcard(lines: &[String]) -> String {
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        let mut used = 0usize;
        for c in line.chars() {
            let w = c.len_utf8();
            if used + w > 73 {
                out.push_str("\r\n ");
                used = 1;
            }
            out.push(c);
            used += w;
        }
    }
    out.push_str("\r\n");
    out
}

/// The card as a VCARD 3.0 document, or `None` when the card carries no contact details (or no
/// name) to save.
///
/// WHY (2026-11-27): `www/kinetic.html` tells visitors a Kinetic card lets them "tap to save
/// contact", and six shipped themes advertise a `download:` action, but no served card has ever
/// been able to produce a contact file. The data comes from exactly what the owner put on the
/// card — never from the owner's `users` row, because a public card must not publish contact
/// details its owner did not put on it. `card_url` is the card's own public address, built by the
/// handler from the host the visitor used.
///
/// Two shapes produce a file: an explicit `business_card` layout block, and — since none of the
/// five live `/david` cards carries one — a SYNTHESIS from the card's ordinary blocks (title_block,
/// avatar, link_list), so every business card's "Save contact" actually saves a real contact
/// (David, 2026-12-28). `avatar_url` is the card's own photo; when set it becomes the PHOTO line.
pub fn vcard_for(
    blocks: &Value,
    card_title: &str,
    card_url: &str,
    avatar_url: &str,
) -> Option<String> {
    let arr = blocks.as_array()?;
    if let Some(block) = arr.iter().find(|b| s(b, "type") == Some("business_card")) {
        return business_card_vcard(block, card_title, card_url, avatar_url);
    }
    synthesise_vcard(arr, card_title, card_url, avatar_url)
}

/// The `business_card` block as a vCard.
fn business_card_vcard(
    block: &Value,
    card_title: &str,
    card_url: &str,
    avatar_url: &str,
) -> Option<String> {
    let name = s(block, "name").or_else(|| {
        let t = card_title.trim();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    })?;

    let mut lines: Vec<String> = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    // `N` is required by 3.0 even when only a display name is known (clients show `FN`).
    let (last, first) = match name.rsplit_once(' ') {
        Some((first, last)) => (last, first),
        None => ("", name),
    };
    lines.push(format!("N:{};{};;;", vesc(last), vesc(first)));
    lines.push(format!("FN:{}", vesc(name)));
    if let Some(v) = s(block, "company") {
        lines.push(format!("ORG:{}", vesc(v)));
    }
    if let Some(v) = s(block, "title") {
        lines.push(format!("TITLE:{}", vesc(v)));
    }
    if let Some(v) = s(block, "phone") {
        lines.push(format!("TEL;TYPE=CELL:{}", vesc(v)));
    }
    if let Some(arr) = block.get("phones").and_then(|v| v.as_array()) {
        for it in arr {
            if let Some(v) = s(it, "value") {
                lines.push(format!("TEL;TYPE=CELL:{}", vesc(v)));
            }
        }
    }
    if let Some(v) = s(block, "email") {
        lines.push(format!("EMAIL;TYPE=INTERNET:{}", vesc(v)));
    }
    if let Some(arr) = block.get("emails").and_then(|v| v.as_array()) {
        for it in arr {
            if let Some(v) = s(it, "value") {
                lines.push(format!("EMAIL;TYPE=INTERNET:{}", vesc(v)));
            }
        }
    }
    if let Some(w) = s(block, "website") {
        let href = if w.to_ascii_lowercase().starts_with("http") {
            w.to_string()
        } else {
            format!("https://{w}")
        };
        lines.push(format!("URL:{}", vesc(&href)));
    }
    push_vcard_photo(&mut lines, avatar_url);
    let url = card_url.trim();
    if !url.is_empty() {
        lines.push(format!("URL:{}", vesc(url)));
    }
    if let Some(n) = s(block, "catchphrase").or_else(|| s(block, "biography")) {
        lines.push(format!("NOTE:{}", vesc(n)));
    }
    lines.push("END:VCARD".to_string());
    Some(fold_vcard(&lines))
}

/// The `PHOTO` line, added only when the card actually has a picture. A vCard must not carry an
/// empty PHOTO property.
fn push_vcard_photo(lines: &mut Vec<String>, avatar_url: &str) {
    let u = avatar_url.trim();
    if !u.is_empty() {
        lines.push(format!("PHOTO;VALUE=URI:{}", vesc(u)));
    }
}

/// Synthesise a vCard from a business card's ORDINARY blocks — the live `/david` cards carry
/// `avatar` / `title_block` / `glass_bio` / `link_list` / `lead_form`, not a `business_card`
/// block. Name is the card title; title is the first title_block headline; company is the avatar
/// catchphrase (or the "· Company" tail of the headline); phones/emails/website are the
/// link_list rows' `tel:`/`sms:`/`mailto:`/`http(s):` targets.
fn synthesise_vcard(
    blocks: &[Value],
    card_title: &str,
    card_url: &str,
    avatar_url: &str,
) -> Option<String> {
    let mut name = card_title.trim().to_string();
    let mut title = String::new();
    let mut company = String::new();
    let mut phones: Vec<String> = Vec::new();
    let mut emails: Vec<String> = Vec::new();
    let mut website: Option<String> = None;

    for b in blocks {
        match s(b, "type") {
            Some("title_block") | Some("headline") => {
                if title.is_empty() {
                    title = s(b, "headline")
                        .or_else(|| s(b, "title"))
                        .unwrap_or("")
                        .to_string();
                }
            }
            Some("avatar") | Some("logo_mark") if company.is_empty() => {
                company = s(b, "catchphrase")
                    .or_else(|| s(b, "name"))
                    .unwrap_or("")
                    .to_string();
            }
            _ => {}
        }
        // A link_list's rows carry the contact data; a cta/button block's own `url` can too.
        for key in ["items", "links", "buttons"] {
            if let Some(items) = b.get(key).and_then(|v| v.as_array()) {
                for it in items {
                    let url = s(it, "url")
                        .or_else(|| s(it, "href"))
                        .or_else(|| s(it, "link"));
                    collect_contact_target(url, &mut phones, &mut emails, &mut website);
                }
            }
        }
        collect_contact_target(s(b, "url"), &mut phones, &mut emails, &mut website);
    }

    // Company tail of the role line ("Account Manager · SwiftImpact Solutions" → SwiftImpact).
    if company.trim().is_empty() {
        if let Some((_, tail)) = title.split_once('·') {
            company = tail.trim().to_string();
        }
    }
    if name.is_empty() {
        name = title.clone();
    }
    // A card with NO contact data (a plain hero card, nothing but a heading) offers nothing to
    // save — an empty contact in a phone's address book is worse than a refusal.
    let has_contact_data = !title.trim().is_empty()
        || !company.trim().is_empty()
        || !phones.is_empty()
        || !emails.is_empty()
        || website.is_some();
    if name.is_empty() || !has_contact_data {
        return None;
    }

    let mut lines: Vec<String> = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    let (last, first) = match name.rsplit_once(' ') {
        Some((first, last)) => (last, first),
        None => ("", name.as_str()),
    };
    lines.push(format!("N:{};{};;;", vesc(last), vesc(first)));
    lines.push(format!("FN:{}", vesc(&name)));
    if !company.trim().is_empty() {
        lines.push(format!("ORG:{}", vesc(company.trim())));
    }
    if !title.trim().is_empty() {
        lines.push(format!("TITLE:{}", vesc(title.trim())));
    }
    for p in phones {
        lines.push(format!("TEL;TYPE=CELL:{}", vesc(&p)));
    }
    for e in emails {
        lines.push(format!("EMAIL;TYPE=INTERNET:{}", vesc(&e)));
    }
    if let Some(w) = website {
        lines.push(format!("URL:{}", vesc(&w)));
    }
    push_vcard_photo(&mut lines, avatar_url);
    let url = card_url.trim();
    if !url.is_empty() {
        lines.push(format!("URL:{}", vesc(url)));
    }
    lines.push("END:VCARD".to_string());
    Some(fold_vcard(&lines))
}

/// Classify one stored URL and collect it into the right contact slot (phone/email/website).
fn collect_contact_target(
    raw: Option<&str>,
    phones: &mut Vec<String>,
    emails: &mut Vec<String>,
    website: &mut Option<String>,
) {
    let Some(raw) = raw else { return };
    let t = raw.trim();
    let l = t.to_ascii_lowercase();
    if l.starts_with("tel:") {
        let v = t.trim_start_matches("tel:").to_string();
        if !v.is_empty() && !phones.contains(&v) {
            phones.push(v);
        }
    } else if l.starts_with("sms:") {
        let v = t.trim_start_matches("sms:").to_string();
        if !v.is_empty() && !phones.contains(&v) {
            phones.push(v);
        }
    } else if l.starts_with("mailto:") {
        let v = t.trim_start_matches("mailto:").to_string();
        if !v.is_empty() && !emails.contains(&v) {
            emails.push(v);
        }
    } else if (l.starts_with("http://") || l.starts_with("https://")) && website.is_none() {
        *website = Some(t.to_string());
    }
}

fn bio_link_html(block: &Value) -> String {
    let mut out = String::from("<section class=\"kblock kbio\">");
    if let Some(u) = s(block, "avatar_url") {
        if let Some(img) = image_html(u, "", "kbc-av") {
            out.push_str(&img);
        }
    }
    if let Some(t) = s(block, "name").or_else(|| s(block, "title")) {
        out.push_str(&format!("<h2 class=\"kbc-name\">{}</h2>", html_escape(t)));
    }
    if let Some(b) = s(block, "bio") {
        out.push_str(&format!("<p class=\"kbio-bio\">{}</p>", html_escape(b)));
    }
    out.push_str(&button_rows_html(block));
    out.push_str(&socials_html(block));
    out.push_str("</section>");
    out
}

fn mini_funnel_html(block: &Value) -> String {
    let mut out = String::from("<section class=\"kblock kfunnel\">");
    if let Some(u) = s(block, "product_image_url") {
        if let Some(img) = image_html(u, "", "kfunnel-img") {
            out.push_str(&img);
        }
    }
    if let Some(v) = s(block, "video_embed_url") {
        if let Some(url) = safe_url(v) {
            if url.to_ascii_lowercase().ends_with(".mp4") {
                out.push_str(&format!(
                    "<video class=\"kfunnel-img\" src=\"{}\" muted playsinline controls></video>",
                    html_escape(&url)
                ));
            }
        }
    }
    if let Some(t) = s(block, "title") {
        out.push_str(&format!(
            "<h2 class=\"khero-title\">{}</h2>",
            html_escape(t)
        ));
    }
    if let Some(st) = s(block, "subtitle") {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(st)));
    }
    if let (Some(text), Some(url)) = (s(block, "cta_text"), s(block, "cta_url")) {
        if let Some(a) = link_row(text, url, "hero") {
            out.push_str(&a);
        }
    }
    out.push_str("</section>");
    out
}

fn thank_you_html(block: &Value) -> String {
    let mut out = String::from("<section class=\"kblock kthank\">");
    if let Some(h) = s(block, "headline") {
        out.push_str(&format!(
            "<h2 class=\"khero-title\">{}</h2>",
            html_escape(h)
        ));
    }
    if let Some(m) = s(block, "message") {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(m)));
    }
    if let Some(t) = s(block, "next_step_text") {
        out.push_str(&format!(
            "<h3 class=\"ksect-title\">{}</h3>",
            html_escape(t)
        ));
    }
    if let Some(b) = s(block, "next_step_body") {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(b)));
    }
    if let (Some(text), Some(url)) = (
        s(block, "secondary_cta_text"),
        s(block, "secondary_cta_url"),
    ) {
        if let Some(a) = link_row(text, url, "hero") {
            out.push_str(&a);
        }
    }
    out.push_str(&socials_html(block));
    out.push_str("</section>");
    out
}

fn qr_html(block: &Value) -> String {
    let Some(u) = s(block, "image_url")
        .or_else(|| s(block, "qr_code_url"))
        .or_else(|| s(block, "qr_url"))
        .or_else(|| s(block, "url"))
    else {
        return String::new();
    };
    match image_html(u, "QR code", "kqr") {
        Some(img) => format!("<section class=\"kblock kqr-wrap\">{img}</section>"),
        None => String::new(),
    }
}

/// The card row's OWN social links — the six `kinetic_cards.*_url` columns — as the page's
/// `.socials` row. `items` is `[{platform, url}]`.
///
/// kanban t_114b706b, measured 2026-09-26: the card editor has always SENT all six `*_url` fields
/// on every save, `kinetic_cards` has all six columns, and nothing bound or read them — this slot
/// was hard-coded to the empty string while the page's own `<style>` already carried
/// `.socials`/`.s-icon`. Hence a dedicated row (not `socials_html`, whose output is styled by the
/// BLOCK css, which a card with no blocks does not get). Same escaping / href allowlist as every
/// other link this renderer emits.
pub fn social_links_row(items: &[Value]) -> String {
    let mut out = String::new();
    for it in items {
        let label = s(it, "platform")
            .or_else(|| s(it, "label"))
            .or_else(|| s(it, "name"));
        let url = s(it, "url").or_else(|| s(it, "href"));
        let (Some(label), Some(url)) = (label, url) else {
            continue;
        };
        let Some(href) = safe_url(url) else {
            continue;
        };
        out.push_str(&format!(
            "<a class=\"s-icon\" href=\"{}\" rel=\"noopener\">{}</a>",
            html_escape(&href),
            html_escape(label)
        ));
    }
    if out.is_empty() {
        return out;
    }
    format!("<div class=\"socials\">{out}</div>")
}

/// The block types a link TREE is built from — the vocabulary the theme catalogue
/// (`handlers::theme_endpoint`'s `layout_blocks`) advertises with `items:[{label,url}]`, plus the
/// generic spellings a builder or an API client reaches for.
///
/// kanban t_fc4d9e05: measured on a live card, every one of these saved fine and rendered NOTHING,
/// so a builder of a link tree had to fake each row as a `hero` "panel". A link tree is the primary
/// use of a kinetic card, so the renderer draws the whole family.
pub const LINK_LIST_TYPES: &[&str] = &[
    "link_list",
    "links_list",
    "link_tree",
    "link_stack",
    "links_row",
    "stacked_links",
    "featured_links",
    "project_links",
    "profile_links",
    "action_stack",
    "purchase_grid",
];

/// True when [`single_block`] produces markup for `ty`. The ONE declaration used by the theme
/// catalogue's `renders` flag and by the console's own "this block will not appear" notice.
pub fn renders_type(ty: &str) -> bool {
    matches!(
        ty.trim(),
        "hero"
            | "hero_page"
            | "features"
            | "feature_grid"
            | "lead_form"
            | "form"
            | "business_card"
            | "bio_link"
            | "bio"
            | "mini_funnel"
            | "thank_you"
            | "buttons"
            | "button_list"
            | "social"
            | "socials"
            | "social_links"
            | "social_icons"
            | "link"
            | "link_button"
            | "image"
            | "image_block"
            | "video"
            | "video_block"
            | "qr"
            | "qr_code"
            | "title_block"
            | "headline"
            | "glass_bio"
            | "bio_snippet"
            | "avatar"
            | "logo_mark"
    ) || LINK_LIST_TYPES.contains(&ty.trim())
        || CATALOGUE_BLOCK_TYPES.contains(&ty.trim())
}

// ── PER-BLOCK ANIMATION (David, 2026-12-12) ────────────────────────────────────────────────────
//
// The page-level `motion` setting (color_scheme.rs) moves the WHOLE page. This is the other half:
// ONE block may ask for attention — the link or button the owner cares about — and every other
// block stays still. The vocabulary is deliberately tiny and every animation uses only `transform`
// or `filter`, never width/height/top/left, so starting one moves nothing on the page (no layout
// shift, no jank on a phone).

/// The animations a single block may carry. `none` is the default and is represented by the key's
/// absence, so a block that never asked for motion carries no extra wrapper at all.
pub const BLOCK_ANIMATIONS: [&str; 4] = ["pulse", "glow", "wiggle", "bounce"];

/// Fold a client-sent animation token onto the accepted vocabulary; anything unreadable is `none`.
/// Unlike the page's own `motion` (which falls back to the look every card already serves), an
/// unknown ANIMATION must never invent movement the owner did not pick.
pub fn normalise_block_animation(raw: &str) -> &'static str {
    let t = raw.trim().to_ascii_lowercase();
    for a in BLOCK_ANIMATIONS {
        if t == *a {
            return a;
        }
    }
    "none"
}

/// A block that carries a FORM FIELD or a PAYMENT CONTROL is never animated, whatever it asks for
/// (David, 2026-12-12: "never animates a form field or a payment control"). Movement next to a
/// field a person is typing into, or a price they are about to pay, is a distraction at best and a
/// mis-tap at worst.
fn animatable_block_type(ty: &str) -> bool {
    !matches!(
        ty,
        "lead_form" | "form" | "email_capture" | "pricing_table" | "pricing_card" | "payment_strip"
    )
}

/// The animation this block asked for, or `None`. Read from `animation` (the field the editor
/// writes), accepting `anim` as the hand-written alias.
fn block_animation(block: &Value) -> Option<&'static str> {
    let ty = s(block, "type")?;
    if !animatable_block_type(ty) {
        return None;
    }
    let raw = s(block, "animation")
        .or_else(|| s(block, "anim"))
        .unwrap_or("");
    let a = normalise_block_animation(raw);
    (a != "none").then_some(a)
}

// ── IMAGE BLOCK ────────────────────────────────────────────────────────────────────────────────

/// The sentence a card save gets when an image has no alt text (David, 2026-12-12: "alt text
/// required"). One sentence, no field names: the editor shows the API's own text.
pub const IMAGE_ALT_REQUIRED: &str =
    "Every image needs a short description of what it shows, so people using a screen reader know what is there.";

/// An intrinsic dimension from the block, as a positive pixel count. Reads a JSON number or the
/// string form an API client may send; anything else (0, negative, absurd) is ignored rather than
/// written into an attribute the browser would have to guess around.
fn dim(block: &Value, key: &str) -> Option<u64> {
    let v = block.get(key)?;
    let n = v
        .as_u64()
        .or_else(|| v.as_str().and_then(|x| x.trim().parse::<u64>().ok()))?;
    (1..=8000).contains(&n).then_some(n)
}

/// A validated `srcset` value, or `None`.
///
/// Every candidate is `URL descriptor` where the descriptor is `<digits>w` or `<digits>x`; each URL
/// goes through [`safe_url`] exactly like an href, so a stored `javascript:` candidate is dropped
/// rather than written into the page. Anything that does not parse cleanly drops the WHOLE set: a
/// half-parsed srcset is a browser guessing which image to fetch.
pub fn safe_srcset(raw: &str) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        let mut it = part.split_whitespace();
        let url = it.next()?;
        let desc = it.next()?;
        if it.next().is_some() || desc.len() < 2 {
            return None;
        }
        let (num, unit) = desc.split_at(desc.len() - 1);
        let unit = unit.to_ascii_lowercase();
        if !(unit == "w" || unit == "x")
            || num.is_empty()
            || !num.chars().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        let u = safe_url(url)?;
        out.push(format!("{} {num}{unit}", u));
    }
    if out.is_empty() || out.len() > 6 {
        return None;
    }
    Some(out.join(", "))
}

/// An IMAGE block: the picture, its required description, and — when the upload path recorded them
/// — the intrinsic size and the responsive `srcset`. The width/height attributes give the browser
/// the aspect ratio BEFORE the bytes arrive, and `height:auto` lets CSS scale it, which is what
/// keeps the page from shifting as the image loads.
fn image_block_html(block: &Value) -> Option<String> {
    let src = safe_url(s(block, "image_url")?)?;
    let alt = esc(s(block, "alt_text"));
    let mut img = format!(
        "<img class=\"kimg\" src=\"{}\" alt=\"{alt}\" loading=\"lazy\" decoding=\"async\"",
        html_escape(&src)
    );
    if let Some(ss) = s(block, "srcset").and_then(safe_srcset) {
        img.push_str(&format!(
            " srcset=\"{}\" sizes=\"(max-width: 720px) 100vw, 640px\"",
            html_escape(&ss)
        ));
    }
    if let (Some(w), Some(h)) = (dim(block, "width"), dim(block, "height")) {
        img.push_str(&format!(" width=\"{w}\" height=\"{h}\""));
    }
    img.push_str(" style=\"height:auto\">");
    let cap = esc(s(block, "caption"));
    let cap = if cap.is_empty() {
        String::new()
    } else {
        format!("<p class=\"kcap\">{cap}</p>")
    };
    Some(format!("<section class=\"kblock\">{img}{cap}</section>"))
}

// ── BLOCK PALETTE (David, 2026-12-12) ──────────────────────────────────────────────────────────
//
// The editor used to offer a hand-written list of seventeen block types while the renderer drew a
// much larger vocabulary, so "build from scratch" was not real: everything the renderer supports must
// be offerable and everything offered must render. This table (plus CATALOGUE_BLOCK_TYPES, which is
// compiled from the renderer's own dispatcher) is the ONE source of truth; the console reads it
// from `GET /api/v1/kinetic/block-palette` and the tests below refuse a drift in either direction.

#[derive(Debug, Clone, Copy)]
pub struct PaletteEntry {
    pub ty: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub description: &'static str,
}

/// The palette's groups, in the order the editor shows them.
pub const PALETTE_GROUPS: [&str; 7] = [
    "Identity", "Capture", "Content", "Offer", "Trust", "Contact", "Extras",
];

/// The blocks offered with a real editor shape. `link_list` stands for the whole LINK_LIST_TYPES
/// family (the other spellings are accepted aliases, not distinct blocks).
pub const BLOCK_PALETTE: &[PaletteEntry] = &[
    PaletteEntry {
        ty: "hero",
        label: "Hero",
        group: "Identity",
        description: "A big headline panel with a background gradient and an optional button.",
    },
    PaletteEntry {
        ty: "title_block",
        label: "Title",
        group: "Identity",
        description: "A plain large headline with one line of supporting text.",
    },
    PaletteEntry {
        ty: "avatar",
        label: "Avatar",
        group: "Identity",
        description: "A round photo with a short caption underneath.",
    },
    PaletteEntry {
        ty: "business_card",
        label: "Business card",
        group: "Identity",
        description:
            "Name, title, company and contact details on one card, with a Save contact button.",
    },
    PaletteEntry {
        ty: "glass_bio",
        label: "Bio paragraph",
        group: "Identity",
        description: "A short paragraph in a soft glass panel.",
    },
    PaletteEntry {
        ty: "bio_link",
        label: "Micro page button",
        group: "Content",
        description: "A single button to your micro page, with a title and description.",
    },
    PaletteEntry {
        ty: "mini_funnel",
        label: "Micro page panel",
        group: "Offer",
        description: "A picture, title, description and button that lead to one micro page.",
    },
    PaletteEntry {
        ty: "features",
        label: "Feature grid",
        group: "Content",
        description: "Two or three short features, each with its own title.",
    },
    PaletteEntry {
        ty: "rich_text",
        label: "Rich text",
        group: "Content",
        description: "A heading and a paragraph of your own words.",
    },
    PaletteEntry {
        ty: "buttons",
        label: "Button list",
        group: "Content",
        description: "One full-width button per row.",
    },
    PaletteEntry {
        ty: "link",
        label: "Single link",
        group: "Content",
        description: "One full-width link button.",
    },
    PaletteEntry {
        ty: "link_list",
        label: "Link list",
        group: "Content",
        description: "A list of links, one full-width row each — the classic bio link.",
    },
    PaletteEntry {
        ty: "image",
        label: "Image",
        group: "Content",
        description:
            "A picture with a required description for screen readers, and an optional caption.",
    },
    PaletteEntry {
        ty: "video",
        label: "Video",
        group: "Content",
        description: "A short MP4 that plays inside the page.",
    },
    PaletteEntry {
        ty: "thank_you",
        label: "Thank-you note",
        group: "Content",
        description: "A closing message with a heading and a short paragraph.",
    },
    PaletteEntry {
        ty: "lead_form",
        label: "Lead form",
        group: "Capture",
        description: "Collect a name, email and message on the page itself.",
    },
    PaletteEntry {
        ty: "email_capture",
        label: "Email capture",
        group: "Capture",
        description: "A one-field form that only asks for an email address.",
    },
    PaletteEntry {
        ty: "social",
        label: "Social links",
        group: "Contact",
        description: "Your social icons in one row.",
    },
    PaletteEntry {
        ty: "calendar_link",
        label: "Calendar link",
        group: "Contact",
        description: "A button that opens your CoreSwift booking page — one tap to book a time. Set a link only to send it somewhere else.",
    },
    PaletteEntry {
        ty: "qr",
        label: "QR code",
        group: "Extras",
        description: "A QR image that opens a link when scanned.",
    },
];

/// Which palette group a template-catalogue type belongs to. Mirrors `catalogue_block_html`'s
/// dispatcher families; every type falls back to Extras, so a new catalogue entry can never be
/// invisible in the palette.
fn catalogue_palette_group(ty: &str) -> &'static str {
    match ty {
        "cta_button" | "cta_button_large" | "cta_row_dual" | "pricing_table" | "pricing_card"
        | "countdown_timer" | "promo_pill" | "urgency_badge" | "coming_soon_badge"
        | "hero_badge" | "scarcity_bar" | "referral_counter" | "payment_strip" | "store_badges"
        | "offer_header" | "booking_card" => "Offer",
        "trust_bar" | "trust_line" | "trust_strip" | "trust_badges" | "testimonial_slot"
        | "review_strip" | "client_logos" | "partner_strip" | "sponsor_strip" => "Trust",
        "social_strip" | "social_row" | "social_share" | "platform_badges" | "hours_badge"
        | "hours_block" | "office_info" | "location_card" | "location_block"
        | "agent_contact_card" | "integration_strip" => "Contact",
        "email_capture" => "Capture",
        "credentials_header" | "event_header" | "restaurant_header" | "store_header"
        | "artist_header" | "quiz_header" | "profile_split" | "instructor_card" | "host_card"
        | "hero_split" => "Identity",
        _ => "Content",
    }
}

/// One line describing a template-catalogue block, by group. Honest: these are layout shapes from
/// the shipped template set, and they need their fields filled before they show anything.
fn catalogue_description(group: &str) -> &'static str {
    match group {
        "Offer" => "An offer element from the shipped template set — add it, then fill its fields.",
        "Trust" => "A trust or review element from the shipped template set — fill its fields.",
        "Contact" => "A contact, hours or location element from the shipped template set.",
        "Identity" => {
            "A header layout from the shipped template set — add it, then fill its fields."
        }
        "Capture" => "A capture element from the shipped template set — fill its fields.",
        _ => "A content block from the shipped template set — add it, then fill its fields.",
    }
}

/// `hero_split` → `Hero split`, `cta_row_dual` → `CTA row`. The palette label is only a name for a
/// shape; the TYPE the renderer reads is the untouched `ty`.
pub fn humanise_block_type(ty: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for w in ty.split('_') {
        if w.is_empty() {
            continue;
        }
        if matches!(w, "cta" | "qr") {
            words.push(w.to_ascii_uppercase());
        } else if w == "2x2" {
            words.push("2×2".to_string());
        } else {
            let mut c = w.chars();
            let first = c.next().unwrap_or(' ').to_ascii_uppercase();
            words.push(format!("{first}{}", c.as_str()));
        }
    }
    if words.is_empty() {
        ty.to_string()
    } else {
        words.join(" ")
    }
}

/// The whole palette, in group order: the hand-shaped entries first, then every type the renderer
/// draws from the template catalogue that the list above does not already name.
pub fn block_palette() -> Vec<Value> {
    let mut seen: Vec<&'static str> = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    let mut push = |ty: &'static str, label: String, group: &'static str, desc: &'static str| {
        if seen.contains(&ty) {
            return;
        }
        seen.push(ty);
        out.push(serde_json::json!({
            "type": ty,
            "label": label,
            "group": group,
            "description": desc,
            "renders": true,
        }));
    };
    for e in BLOCK_PALETTE {
        push(e.ty, e.label.to_string(), e.group, e.description);
    }
    for ty in CATALOGUE_BLOCK_TYPES {
        let group = catalogue_palette_group(ty);
        push(
            ty,
            humanise_block_type(ty),
            group,
            catalogue_description(group),
        );
    }
    out
}

/// Refuse a card write that stores an image nobody can hear. Called by BOTH card write routes, so
/// the console, the API key and MCP cannot disagree about what a save accepts.
pub fn validate_blocks(blocks: &Value) -> Result<(), String> {
    let Some(arr) = blocks.as_array() else {
        return Ok(());
    };
    for b in arr {
        let ty = s(b, "type").unwrap_or("");
        if matches!(ty, "image" | "image_block")
            && s(b, "image_url").is_some()
            && s(b, "alt_text").is_none()
        {
            return Err(IMAGE_ALT_REQUIRED.to_string());
        }
    }
    Ok(())
}

/// A LINK LIST block: one section, one full-width row per link, exactly as the theme catalogue,
/// the console's "Link list" control and a link-tree owner lay them out.
///
/// Rows are read from `items` (the catalogue's key), `links` or `buttons`; each row may carry
/// `label|title|text|name`, `url|href|link`, an optional `icon|emoji` and an optional
/// `description|subtitle`. A row without a usable URL is SKIPPED (never rendered as a dead link) —
/// the console warns about those before saving, because a row that silently disappears is the
/// defect this family caused in the first place.
fn link_list_html(block: &Value) -> Option<String> {
    let items = block
        .get("items")
        .or_else(|| block.get("links"))
        .or_else(|| block.get("buttons"))
        .and_then(|v| v.as_array())?;
    let mut rows = String::new();
    for it in items {
        let raw_label = s(it, "label")
            .or_else(|| s(it, "title"))
            .or_else(|| s(it, "text"))
            .or_else(|| s(it, "name"));
        let url = s(it, "url")
            .or_else(|| s(it, "href"))
            .or_else(|| s(it, "link"));
        let (Some(raw_label), Some(url)) = (raw_label, url) else {
            continue;
        };
        let Some(href) = safe_url(url) else {
            continue;
        };
        // Emoji people typed into the label text are dropped — the scheme's inline SVG sits in the
        // icon slot instead, so the icon slot is never empty (David, 2026-12-28).
        let label = strip_leading_emoji(raw_label);
        let icon = match scheme_icon(&href) {
            "" => s(it, "icon").or_else(|| s(it, "emoji")).map(html_escape),
            svg => Some(svg.to_string()),
        };
        // CONTACT ROWS SHOW THEIR VALUE on a second line (Call / (929) 309-7465). tel:/sms:/mailto:
        // always; a website only when its label is a contact word. A street address is never
        // rendered — no block ever carries one.
        let l = href.to_ascii_lowercase();
        let scheme_contact =
            l.starts_with("tel:") || l.starts_with("sms:") || l.starts_with("mailto:");
        let web_contact =
            (l.starts_with("http://") || l.starts_with("https://")) && is_contact_label(label);
        let value = (scheme_contact || web_contact)
            .then(|| contact_value(&href))
            .flatten();
        let desc = value.or_else(|| {
            s(it, "description")
                .or_else(|| s(it, "subtitle"))
                .map(|d| d.to_string())
        });
        let icon_html = match icon.filter(|i| !i.trim().is_empty()) {
            Some(ic) => format!("<span class=\"klink-ico\" aria-hidden=\"true\">{ic}</span>"),
            None => String::new(),
        };
        let desc_html = match desc {
            Some(d) => format!("<span class=\"klink-desc\">{}</span>", html_escape(&d)),
            None => String::new(),
        };
        // One primary action per list: the first link is filled, the rest are secondary, so the
        // most important action stands out instead of every row competing for attention.
        let ghost = if rows.is_empty() { "" } else { " kbtn-ghost" };
        rows.push_str(&format!(
            "<a class=\"kbtn kbtn-block klink{ghost}\" href=\"{}\" rel=\"noopener\">{icon_html}\
             <span class=\"klink-label\">{}</span>{desc_html}</a>",
            html_escape(&href),
            html_escape(label)
        ));
    }
    if rows.is_empty() {
        // The catalogue's `purchase_grid` / `profile_links` rows carry a label + icon but NO url
        // (they are placeholders). Rendering them as dead links is forbidden, and dropping them
        // silently is the original defect — so fall back to a chip row of the labels.
        let mut chips = String::new();
        for it in items {
            let label = s(it, "label")
                .or_else(|| s(it, "title"))
                .or_else(|| s(it, "text"))
                .or_else(|| s(it, "name"));
            if let Some(l) = label.filter(|x| !x.trim().is_empty()) {
                chips.push_str(&format!("<span class=\"kchip\">{}</span>", html_escape(l)));
            }
        }
        if chips.is_empty() {
            return None;
        }
        return Some(format!(
            "<section class=\"kblock klinks\"><div class=\"kchips\">{chips}</div></section>"
        ));
    }
    let title = match s(block, "title").or_else(|| s(block, "heading")) {
        Some(t) => format!("<h2 class=\"ksect-title\">{}</h2>", html_escape(t)),
        None => String::new(),
    };
    Some(format!(
        "<section class=\"kblock klinks\">{title}{rows}</section>"
    ))
}

/// `title_block` / `headline` — the name-and-subtitle header the theme catalogue opens every card
/// with (and the shape David's own card carries).
fn title_block_html(block: &Value, opts: &BlockOptions<'_>) -> Option<String> {
    let headline = s(block, "headline")
        .or_else(|| s(block, "title"))
        .or_else(|| s(block, "text"));
    let subtitle = s(block, "subtitle").or_else(|| s(block, "tagline"));
    if headline.is_none() && subtitle.is_none() {
        return None;
    }
    let mut out = String::from("<section class=\"kblock ktitle\">");
    if let Some(h) = headline {
        // On a business card the company moves OFF the avatar caption and ONTO the role line
        // ("Founder & Account Manager · SwiftSoftware"), unless the headline already names it.
        let h =
            if opts.business_card && !opts.company.trim().is_empty() && !h.contains(opts.company) {
                format!("{} · {}", h, opts.company.trim())
            } else {
                h.to_string()
            };
        out.push_str(&format!(
            "<h2 class=\"khero-title\">{}</h2>",
            html_escape(&h)
        ));
    }
    if let Some(st) = subtitle {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(st)));
    }
    out.push_str("</section>");
    Some(out)
}

/// `glass_bio` / `bio_snippet` — a paragraph of body copy in the card's own panel style.
fn glass_bio_html(block: &Value) -> Option<String> {
    let text = s(block, "content")
        .or_else(|| s(block, "text"))
        .or_else(|| s(block, "bio"));
    let text = text?;
    Some(format!(
        "<section class=\"kblock kbio\"><p class=\"kbio-bio\">{}</p></section>",
        html_escape(text)
    ))
}

/// `avatar` / `logo_mark` — the round portrait or monogram the catalogue's cards open with. An
/// image is used when the block carries one; otherwise the monogram is the catchphrase's first
/// letter, drawn in the card's accent. The catchphrase/initial text is always shown, so a block
/// with no image still renders the words the owner typed.
fn avatar_html(block: &Value, opts: &BlockOptions<'_>) -> Option<String> {
    // On a business card the circle is the person's PHOTO (the card's avatar) or their INITIALS —
    // never the company's first letter, and the company caption under the circle is dropped (it
    // moved to the role line) (David, 2026-12-28). Every other card keeps its own image/monogram
    // and caption exactly as before.
    let img = if opts.business_card {
        let u = opts.card_avatar.trim();
        if u.is_empty() {
            None
        } else {
            image_html(u, "", "kbc-av")
        }
    } else {
        s(block, "image_url")
            .or_else(|| s(block, "avatar_url"))
            .or_else(|| s(block, "image"))
            .or_else(|| s(block, "url"))
            .and_then(|u| image_html(u, "", "kbc-av"))
    };
    let phrase = s(block, "catchphrase")
        .or_else(|| s(block, "name"))
        .or_else(|| s(block, "headline"));
    let initial = if opts.business_card {
        let ini = initials_of(opts.card_name);
        (!ini.is_empty()).then_some(ini)
    } else {
        s(block, "initial").map(|i| i.to_string()).or_else(|| {
            phrase.and_then(|p| {
                p.chars()
                    .find(|c| c.is_alphanumeric())
                    .map(|c| c.to_string())
            })
        })
    };
    let image = img;
    let has_caption = phrase.is_some() && !opts.business_card;
    if image.is_none() && initial.is_none() && !has_caption {
        return None;
    }
    let mut out = String::from("<section class=\"kblock kavatar\">");
    match image {
        Some(i) => out.push_str(&i),
        None => {
            if let Some(i) = initial {
                out.push_str(&format!(
                    "<div class=\"kavatar-mono\">{}</div>",
                    html_escape(i.to_uppercase().as_str())
                ));
            }
        }
    }
    if has_caption {
        if let Some(p) = phrase {
            out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(p)));
        }
    }
    out.push_str("</section>");
    Some(out)
}

/// First non-empty string among `keys`, in order — the renderer's "read any spelling" helper.
fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| s(v, k))
}

/// A whole number with thousands separators (`74250` → `"74,250"`); fractions pass through raw.
fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        let s = (v as u64).to_string();
        let mut out = String::new();
        for (i, c) in s.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out.chars().rev().collect()
    } else {
        v.to_string()
    }
}

/// `"2026-08-15T14:00:00Z"` → `"Aug 15, 2026"`; anything unparseable is returned as-is.
fn pretty_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let t = iso.trim();
    let d = t.get(0..10).unwrap_or(t);
    let mut parts = d.splitn(3, '-');
    let (Some(y), Some(m), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
        return t.to_string();
    };
    match m.parse::<usize>() {
        Ok(m) if (1..=12).contains(&m) => format!("{} {}, {}", MONTHS[m - 1], day, y),
        _ => t.to_string(),
    }
}

/// The icon a media placeholder shows for a `media_type` slot.
fn media_icon(mt: &str) -> &'static str {
    match mt.to_ascii_lowercase().as_str() {
        "video" => "▶",
        "audio" => "🎧",
        "carousel" | "gallery" | "image" | "photo" => "🖼️",
        _ => "🎬",
    }
}

/// `cta_button` / `cta_button_large` — a big labelled button. A real URL wins; a scheme-only
/// action (`cal:`/`download:`/`checkout:`/`start_quiz:`) has no target in the sample catalogue,
/// so it renders as a non-clickable button rather than a dead link.
fn cta_html(block: &Value) -> Option<String> {
    let label = first(block, &["label", "text", "cta_text", "title"])?;
    let icon = first(block, &["icon", "emoji"]);
    let url = first(block, &["url", "href", "link"]);
    let inner = match icon {
        Some(i) => format!(
            "<span aria-hidden=\"true\">{}</span> {}",
            html_escape(i),
            html_escape(label)
        ),
        None => html_escape(label).to_string(),
    };
    let body = match url.and_then(safe_url) {
        Some(href) => format!(
            "<a class=\"kbtn kbtn-block kcta\" href=\"{}\" rel=\"noopener\">{}</a>",
            html_escape(&href),
            inner
        ),
        None => format!(
            "<button type=\"button\" class=\"kbtn kbtn-block kcta\">{}</button>",
            inner
        ),
    };
    Some(format!("<section class=\"kblock\">{body}</section>"))
}

/// `cta_row_dual` — a primary and a ghost (secondary) button stacked.
fn cta_dual_html(block: &Value) -> Option<String> {
    let primary = first(block, &["cta_primary", "label"]);
    let secondary = first(block, &["cta_secondary"]);
    if primary.is_none() && secondary.is_none() {
        return None;
    }
    let mut out = String::from("<section class=\"kblock kdual\">");
    if let Some(p) = primary {
        out.push_str(&format!(
            "<button type=\"button\" class=\"kbtn kbtn-block\">{}</button>",
            html_escape(p)
        ));
    }
    if let Some(s2) = secondary {
        out.push_str(&format!(
            "<button type=\"button\" class=\"kbtn kbtn-block kbtn-ghost\">{}</button>",
            html_escape(s2)
        ));
    }
    out.push_str("</section>");
    Some(out)
}

/// `stat_row` / `stat_badge` / `impact_stats` / `follower_pill` / `property_specs` — a row of
/// value + label metrics.
fn stats_html(block: &Value) -> Option<String> {
    let mut items: Vec<Value> = block
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if items.is_empty() && (first(block, &["value", "count"]).is_some()) {
        items = vec![block.clone()];
    }
    let mut cells = String::new();
    for it in &items {
        let value = first(it, &["value", "count"]);
        let label = first(it, &["label", "platform"]);
        if value.is_none() && label.is_none() {
            continue;
        }
        let i = first(it, &["icon"])
            .map(|x| {
                format!(
                    "<span class=\"kstat-ico\" aria-hidden=\"true\">{}</span>",
                    html_escape(x)
                )
            })
            .unwrap_or_default();
        let v = value
            .map(|x| format!("<span class=\"kstat-val\">{}</span>", html_escape(x)))
            .unwrap_or_default();
        let l = label
            .map(|x| format!("<span class=\"kstat-label\">{}</span>", html_escape(x)))
            .unwrap_or_default();
        cells.push_str(&format!("<div class=\"kstat\">{i}{v}{l}</div>"));
    }
    if cells.is_empty() {
        return None;
    }
    Some(format!(
        "<section class=\"kblock\"><div class=\"kstats\">{cells}</div></section>"
    ))
}

/// `action_grid_2x2` / `action_row_3` — a grid of icon + label action cells.
fn action_grid_html(block: &Value) -> Option<String> {
    let items = block.get("items").and_then(|v| v.as_array())?;
    let mut cells = String::new();
    for it in items {
        let label = first(it, &["label", "text", "title", "name"]);
        let icon = first(it, &["icon", "emoji"]);
        if label.is_none() && icon.is_none() {
            continue;
        }
        let i = icon
            .map(|x| {
                format!(
                    "<span class=\"kaction-ico\" aria-hidden=\"true\">{}</span>",
                    html_escape(x)
                )
            })
            .unwrap_or_default();
        let l = label
            .map(|x| format!("<span class=\"kaction-label\">{}</span>", html_escape(x)))
            .unwrap_or_default();
        cells.push_str(&format!("<div class=\"kaction\">{i}{l}</div>"));
    }
    if cells.is_empty() {
        return None;
    }
    Some(format!(
        "<section class=\"kblock\"><div class=\"kactiongrid\">{cells}</div></section>"
    ))
}

/// `service_cards` / `case_studies` / `takeaway_cards` / `benefit_grid` / `services_grid` /
/// `menu_highlights` / `product_grid` / `project_grid` / `portfolio_grid` / `speaker_grid` /
/// `streaming_grid` — a grid of small cards with an icon, title, description and/or price.
fn card_grid_html(block: &Value) -> Option<String> {
    let items = block.get("items").and_then(|v| v.as_array())?;
    let mut cells = String::new();
    for it in items {
        let title = first(it, &["title", "name", "label", "headline", "text"]);
        let desc = first(
            it,
            &["desc", "description", "subtitle", "result", "body", "bio"],
        );
        let price = first(it, &["price", "value"]);
        let icon = first(it, &["icon", "emoji"]);
        let badge = first(it, &["badge"]);
        if title.is_none() && desc.is_none() && price.is_none() && icon.is_none() {
            continue;
        }
        let i = icon
            .map(|x| {
                format!(
                    "<span class=\"kcard-ico\" aria-hidden=\"true\">{}</span>",
                    html_escape(x)
                )
            })
            .unwrap_or_default();
        let b = badge
            .map(|x| format!("<span class=\"kbadge\">{}</span>", html_escape(x)))
            .unwrap_or_default();
        let t = title
            .map(|x| format!("<h3 class=\"kcard-title\">{}</h3>", html_escape(x)))
            .unwrap_or_default();
        let d = desc
            .map(|x| format!("<p class=\"kcard-desc\">{}</p>", html_escape(x)))
            .unwrap_or_default();
        let p = price
            .map(|x| format!("<span class=\"kcard-price\">{}</span>", html_escape(x)))
            .unwrap_or_default();
        cells.push_str(&format!("<div class=\"kcard\">{i}{b}{t}{d}{p}</div>"));
    }
    if cells.is_empty() {
        return None;
    }
    let heading = first(block, &["headline", "title"])
        .map(|h| format!("<h2 class=\"ksect-title\">{}</h2>", html_escape(h)))
        .unwrap_or_default();
    Some(format!(
        "<section class=\"kblock\">{heading}<div class=\"kcardgrid\">{cells}</div></section>"
    ))
}

/// `skill_cloud` / `skill_badges` / `specialty_tags` / `variant_selector` / `trust_strip` /
/// `trust_badges` / `payment_strip` / `integration_strip` / `client_logos` / `partner_strip` /
/// `sponsor_strip` / `store_badges` — a wrapping row of small chips. Reads any of the list keys
/// the catalogue uses; each entry is either a bare string or an object with a label-ish field.
fn chip_row_html(block: &Value) -> Option<String> {
    let mut raw: Vec<Value> = Vec::new();
    for key in [
        "items",
        "platforms",
        "logos",
        "clients",
        "icons",
        "apps",
        "tiers",
        "options",
        "tags",
        "cuisine",
        "badges",
    ] {
        if let Some(arr) = block.get(key).and_then(|v| v.as_array()) {
            raw = arr.clone();
            break;
        }
    }
    let mut chips = String::new();
    for it in &raw {
        let label = if let Some(str) = it.as_str() {
            Some(str.to_string())
        } else {
            first(it, &["label", "text", "value", "name", "platform", "title"]).map(str::to_string)
        };
        let Some(label) = label.filter(|x| !x.trim().is_empty()) else {
            continue;
        };
        chips.push_str(&format!(
            "<span class=\"kchip\">{}</span>",
            html_escape(&label)
        ));
    }
    if chips.is_empty() {
        return None;
    }
    Some(format!(
        "<section class=\"kblock\"><div class=\"kchips\">{chips}</div></section>"
    ))
}

/// `social_strip` / `social_row` / `social_share` / `platform_badges` — the catalogue stores only
/// platform NAMES (no handle), so each renders as a labelled chip, never a fabricated profile URL.
fn social_strip_html(block: &Value) -> Option<String> {
    let items = block.get("platforms").and_then(|v| v.as_array())?;
    let mut out = String::new();
    for it in items {
        let Some(name) = it.as_str() else { continue };
        if name.trim().is_empty() {
            continue;
        }
        out.push_str(&format!(
            "<span class=\"kchip kchip-social\">{}</span>",
            html_escape(name.trim())
        ));
    }
    if out.is_empty() {
        return None;
    }
    Some(format!(
        "<section class=\"kblock\"><div class=\"kchips\">{out}</div></section>"
    ))
}

/// `trust_bar` / `trust_line` — a single centred reassurance line.
fn trust_text_html(block: &Value) -> Option<String> {
    let text = first(block, &["text", "label"])?;
    Some(format!(
        "<section class=\"kblock ktrust\"><p class=\"ktrust-text\">{}</p></section>",
        html_escape(text)
    ))
}

/// `testimonial_slot` — one pull-quote.
fn testimonial_html(block: &Value) -> Option<String> {
    let quote = first(block, &["quote", "text", "content"])?;
    Some(format!(
        "<section class=\"kblock kquote\"><blockquote>{}</blockquote></section>",
        html_escape(quote)
    ))
}

/// `review_strip` — a star rating, review count and source, plus any quoted reviews.
fn review_html(block: &Value) -> Option<String> {
    let rating = first(block, &["rating"]);
    let count = block.get("count").and_then(|c| c.as_u64()).or_else(|| {
        block
            .get("count")
            .and_then(|c| c.as_str())
            .and_then(|x| x.parse().ok())
    });
    let source = first(block, &["source"]);
    let quotes = block.get("quotes").and_then(|v| v.as_array());
    let mut head = String::new();
    if let Some(r) = rating {
        head.push_str(&format!(
            "<span class=\"kstars\">★ {}</span>",
            html_escape(r)
        ));
    }
    if let Some(c) = count {
        head.push_str(&format!(
            "<span class=\"kreview-count\">({} reviews)</span>",
            c
        ));
    }
    if let Some(s) = source {
        head.push_str(&format!(
            "<span class=\"kreview-source\">via {}</span>",
            html_escape(s)
        ));
    }
    let mut q = String::new();
    if let Some(arr) = quotes {
        for x in arr {
            if let Some(t) = x.as_str() {
                q.push_str(&format!(
                    "<p class=\"kreview-quote\">{}</p>",
                    html_escape(t)
                ));
            }
        }
    }
    if head.is_empty() && q.is_empty() {
        return None;
    }
    Some(format!(
        "<section class=\"kblock kreview\"><div class=\"kreview-head\">{head}</div>{q}</section>"
    ))
}

/// `perk_list` / `bullet_list` / `feature_bullets` / `value_props` / `learning_outcomes` /
/// `result_teaser` — a checklist of benefits. Entries are strings or `{icon, text}` objects.
fn bullet_list_html(block: &Value) -> Option<String> {
    let mut raw: Vec<Value> = Vec::new();
    for key in ["items", "bullets"] {
        if let Some(arr) = block.get(key).and_then(|v| v.as_array()) {
            raw = arr.clone();
            break;
        }
    }
    let mut rows = String::new();
    for it in &raw {
        let (icon, text) = if let Some(str) = it.as_str() {
            (None, Some(str.to_string()))
        } else {
            (
                first(it, &["icon", "emoji"]).map(str::to_string),
                first(it, &["text", "title", "label"]).map(str::to_string),
            )
        };
        let Some(text) = text.filter(|x| !x.trim().is_empty()) else {
            continue;
        };
        let i = icon
            .map(|x| {
                format!(
                    "<span class=\"kitem-ico\" aria-hidden=\"true\">{}</span>",
                    html_escape(&x)
                )
            })
            .unwrap_or_else(|| {
                "<span class=\"kitem-ico\" aria-hidden=\"true\">✓</span>".to_string()
            });
        rows.push_str(&format!(
            "<div class=\"kitem\">{i}<span>{}</span></div>",
            html_escape(&text)
        ));
    }
    if rows.is_empty() {
        return None;
    }
    let heading = first(block, &["headline", "title"])
        .map(|h| format!("<h2 class=\"ksect-title\">{}</h2>", html_escape(h)))
        .unwrap_or_default();
    Some(format!(
        "<section class=\"kblock\">{heading}<div class=\"klist\">{rows}</div></section>"
    ))
}

/// `email_capture` — a single-email lead form (functional: posts to the card's own lead door).
fn email_capture_html(block: &Value, action: &str, index: usize) -> Option<String> {
    let headline = first(block, &["headline", "title", "form_title"]);
    let button = first(block, &["button", "button_text", "cta_text"]).unwrap_or("Subscribe");
    let mut out = format!(
        "<form class=\"kblock kform\" id=\"kc-lead-form-{index}\" {FORM_ATTR}=\"{}\" \
         action=\"{}\" method=\"post\" novalidate>",
        html_escape(action),
        html_escape(action),
    );
    out.push_str(
        "<input type=\"text\" name=\"website\" value=\"\" tabindex=\"-1\" autocomplete=\"off\" \
         aria-hidden=\"true\" style=\"position:absolute;left:-9999px;top:auto;width:1px;height:1px;\
         overflow:hidden;\">",
    );
    // Submit timer (kanban t_78dcb220): the page script stamps it when it binds the form.
    out.push_str("<input type=\"hidden\" name=\"form_ts\" value=\"\">");
    if let Some(h) = headline {
        out.push_str(&format!(
            "<h3 class=\"kform-title\">{}</h3>",
            html_escape(h)
        ));
    }
    out.push_str(
        "<label class=\"kfield\"><span>Email</span>\
         <input type=\"email\" name=\"email\" placeholder=\"you@example.com\"></label>",
    );
    out.push_str(&format!(
        "<button type=\"submit\" class=\"kbtn\">{}</button>",
        html_escape(button)
    ));
    out.push_str(
        "<p class=\"kform-msg\" data-kc-msg role=\"status\" aria-live=\"polite\"></p></form>",
    );
    Some(out)
}

/// `countdown_timer` — a static label + target date (the renderer ships no clock JS).
fn countdown_html(block: &Value) -> Option<String> {
    let label = first(block, &["label", "text", "title"]);
    let target = first(block, &["target_date", "date", "ends"]);
    if label.is_none() && target.is_none() {
        return None;
    }
    let mut out = String::from("<section class=\"kblock kcountdown\">");
    if let Some(l) = label {
        out.push_str(&format!(
            "<p class=\"kcountdown-label\">{}</p>",
            html_escape(l)
        ));
    }
    if let Some(t) = target {
        out.push_str(&format!(
            "<p class=\"kcountdown-date\">{}</p>",
            html_escape(&pretty_date(t))
        ));
    }
    out.push_str("</section>");
    Some(out)
}

/// `hours_badge` / `hours_block` — today's line plus an optional day-by-day list.
fn hours_html(block: &Value) -> Option<String> {
    let text = first(block, &["text", "today"]);
    let week = block.get("week").and_then(|v| v.as_array());
    let mut out = String::from("<section class=\"kblock kinfo\">");
    let mut any = false;
    if let Some(t) = text {
        out.push_str(&format!("<p class=\"kinfo-title\">{}</p>", html_escape(t)));
        any = true;
    }
    if let Some(days) = week {
        for d in days {
            let day = first(d, &["day", "label"]);
            let hours = first(d, &["hours", "value"]);
            if day.is_none() && hours.is_none() {
                continue;
            }
            let day_h = day.map(html_escape).unwrap_or_default();
            let hrs_h = hours.map(html_escape).unwrap_or_default();
            out.push_str(&format!(
                "<div class=\"kinfo-row\"><span class=\"kinfo-key\">{day_h}</span>\
                 <span class=\"kinfo-val\">{hrs_h}</span></div>"
            ));
            any = true;
        }
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// The long-tail header/info block: a name/headline + subtitle, known scalar key/value pairs, and
/// any list (`cuisine`, `badges`, …) as chips. Covers `credentials_header`, `profile_split`,
/// `artist_header`, `restaurant_header`, `store_header`, `event_header`, `offer_header`,
/// `quiz_header`, `instructor_card`, `host_card`, `agent_contact_card`, `hero_split`,
/// `office_info`, `location_card` and `location_block`.
fn info_block_html(block: &Value) -> Option<String> {
    let title = first(block, &["name", "headline", "title"]);
    let subtitle = first(
        block,
        &[
            "subtitle",
            "tagline",
            "genre",
            "role",
            "difficulty",
            "title",
        ],
    );
    let mut out = String::from("<section class=\"kblock kinfo\">");
    let mut any = false;
    if let Some(t) = title {
        out.push_str(&format!(
            "<h2 class=\"khero-title\">{}</h2>",
            html_escape(t)
        ));
        any = true;
    }
    if let Some(st) = subtitle.filter(|st| Some(*st) != title) {
        out.push_str(&format!("<p class=\"khero-sub\">{}</p>", html_escape(st)));
        any = true;
    }
    for (k, label) in [
        ("phone", "Phone"),
        ("address", "Address"),
        ("location", "Location"),
        ("date", "Date"),
        ("rating", "Rating"),
        ("hours", "Hours"),
        ("today", "Today"),
        ("original_price", "Was"),
        ("sale_price", "Now"),
        ("discount", "Discount"),
        ("count", "Count"),
        ("platform", "Platform"),
        ("media", "Media"),
    ] {
        if let Some(v) = first(block, &[k]) {
            out.push_str(&format!(
                "<div class=\"kinfo-row\"><span class=\"kinfo-key\">{}</span>\
                 <span class=\"kinfo-val\">{}</span></div>",
                label,
                html_escape(v)
            ));
            any = true;
        }
    }
    for key in ["cuisine", "badges", "tags", "options", "items"] {
        if let Some(arr) = block.get(key).and_then(|v| v.as_array()) {
            let mut chips = String::new();
            for x in arr {
                let label = x
                    .as_str()
                    .or_else(|| x.get("label").and_then(|v| v.as_str()))
                    .or_else(|| x.get("text").and_then(|v| v.as_str()))
                    .or_else(|| x.get("title").and_then(|v| v.as_str()));
                if let Some(l) = label.filter(|l| !l.trim().is_empty()) {
                    chips.push_str(&format!("<span class=\"kchip\">{}</span>", html_escape(l)));
                }
            }
            if !chips.is_empty() {
                out.push_str(&format!("<div class=\"kchips\">{chips}</div>"));
                any = true;
            }
        }
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// `featured_media` / `hero_media` / `teaser_image` / `media_preview` / `book_showcase` /
/// `hero_bg` / `product_gallery` / `impact_gallery` / `avatar_mosaic` / `music_player` — a media
/// slot: an image when one is carried, otherwise a labelled placeholder; a mosaic of avatar dots
/// when `count` is set.
fn media_html(block: &Value) -> Option<String> {
    let title = first(block, &["title", "label", "track", "caption", "name"]);
    let subtitle = first(block, &["subtitle", "album"]);
    let media_type = first(block, &["media_type"]);
    let count = block.get("count").and_then(|c| c.as_u64());
    let badge = first(block, &["badge"]);
    let image_url = first(block, &["image_url", "url", "image"]);
    let images_n = block
        .get("images")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            block
                .get("images")
                .and_then(|v| v.as_array())
                .map(|a| a.len() as u64)
        })
        .unwrap_or(0);
    let is_slot = block
        .get("image_slot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || block
            .get("cover_slot")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        || block
            .get("map_slot")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        || block
            .get("swipeable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        || images_n > 0;
    let mut out = String::from("<section class=\"kblock kmedia\">");
    let mut any = false;
    if let Some(b) = badge {
        out.push_str(&format!("<span class=\"kbadge\">{}</span>", html_escape(b)));
        any = true;
    }
    if let Some(c) = count {
        let mut circles = String::new();
        for _ in 0..c.min(8) {
            circles.push_str("<span class=\"kmosaic-dot\"></span>");
        }
        out.push_str(&format!("<div class=\"kmosaic\">{circles}</div>"));
        any = true;
    }
    if let Some(u) = image_url {
        if let Some(img) = image_html(u, "", "kimg") {
            out.push_str(&img);
            any = true;
        }
    } else if let Some(mt) = media_type {
        out.push_str(&format!(
            "<div class=\"kmedia-ph\" aria-hidden=\"true\">{}</div>",
            media_icon(mt)
        ));
        any = true;
    } else if is_slot {
        let label = if images_n > 0 {
            format!("🖼️ ×{images_n}")
        } else {
            "🖼️".to_string()
        };
        out.push_str(&format!(
            "<div class=\"kmedia-ph\" aria-hidden=\"true\">{}</div>",
            html_escape(&label)
        ));
        any = true;
    }
    if let Some(t) = title {
        out.push_str(&format!(
            "<h3 class=\"kmedia-title\">{}</h3>",
            html_escape(t)
        ));
        any = true;
    }
    if let Some(st) = subtitle {
        out.push_str(&format!("<p class=\"kmedia-sub\">{}</p>", html_escape(st)));
        any = true;
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// `pricing_table` (a `tiers` array) / `pricing_card` (a single price + includes list).
fn pricing_html(block: &Value) -> Option<String> {
    let mut out = String::from("<section class=\"kblock\">");
    let mut any = false;
    if let Some(tiers) = block.get("tiers").and_then(|v| v.as_array()) {
        let mut cells = String::new();
        for t in tiers {
            let name = first(t, &["name", "title"]);
            let price = first(t, &["price"]);
            let feats = t.get("features").and_then(|v| v.as_array());
            let n = name
                .map(|x| format!("<h3 class=\"kcard-title\">{}</h3>", html_escape(x)))
                .unwrap_or_default();
            let p = price
                .map(|x| format!("<span class=\"kcard-price\">{}</span>", html_escape(x)))
                .unwrap_or_default();
            let mut f = String::new();
            if let Some(arr) = feats {
                for x in arr {
                    if let Some(s) = x.as_str() {
                        f.push_str(&format!(
                            "<div class=\"kitem\"><span class=\"kitem-ico\" aria-hidden=\"true\">✓</span>\
                             <span>{}</span></div>",
                            html_escape(s)
                        ));
                    }
                }
            }
            if n.is_empty() && p.is_empty() && f.is_empty() {
                continue;
            }
            cells.push_str(&format!(
                "<div class=\"ktier\">{n}{p}<div class=\"klist\">{f}</div></div>"
            ));
            any = true;
        }
        out.push_str(&format!("<div class=\"kpricing\">{cells}</div>"));
    } else {
        let price = first(block, &["price"]);
        let installments = first(block, &["installments"]);
        let includes = block.get("includes").and_then(|v| v.as_array());
        if let Some(p) = price {
            out.push_str(&format!(
                "<span class=\"kcard-price kprice-big\">{}</span>",
                html_escape(p)
            ));
            any = true;
        }
        if let Some(i) = installments {
            out.push_str(&format!("<p class=\"kmedia-sub\">{}</p>", html_escape(i)));
            any = true;
        }
        if let Some(arr) = includes {
            let mut f = String::new();
            for x in arr {
                if let Some(s) = x.as_str() {
                    f.push_str(&format!(
                        "<div class=\"kitem\"><span class=\"kitem-ico\" aria-hidden=\"true\">✓</span>\
                         <span>{}</span></div>",
                        html_escape(s)
                    ));
                }
            }
            if !f.is_empty() {
                out.push_str(&format!("<div class=\"klist\">{f}</div>"));
                any = true;
            }
        }
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// `progress_bar` — a labelled progress bar with a `prefix + current of total` caption.
fn progress_html(block: &Value) -> Option<String> {
    let label = first(block, &["label", "text", "title"]);
    let current = block.get("current").and_then(|v| v.as_f64()).or_else(|| {
        block
            .get("current")
            .and_then(|v| v.as_str())
            .and_then(|x| x.parse().ok())
    });
    let total = block
        .get("total")
        .and_then(|v| v.as_f64())
        .or_else(|| block.get("goal").and_then(|v| v.as_f64()));
    let prefix = first(block, &["prefix"]).unwrap_or("");
    if label.is_none() && current.is_none() && total.is_none() {
        return None;
    }
    let (cur, tot) = match (current, total) {
        (Some(c), Some(t)) if t > 0.0 => (c, t),
        (Some(c), None) => (c, 0.0),
        _ => (0.0, 0.0),
    };
    let pct = if tot > 0.0 {
        (cur / tot * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let mut out = String::from("<section class=\"kblock kprogress\">");
    if let Some(l) = label {
        out.push_str(&format!(
            "<p class=\"kcountdown-label\">{}</p>",
            html_escape(l)
        ));
    }
    out.push_str(&format!(
        "<div class=\"kprogress-bar\"><div class=\"kprogress-fill\" style=\"width:{pct:.1}%\"></div></div>"
    ));
    if tot > 0.0 {
        out.push_str(&format!(
            "<p class=\"kprogress-meta\">{}{} of {}{}</p>",
            html_escape(prefix),
            fmt_num(cur),
            html_escape(prefix),
            fmt_num(tot)
        ));
    }
    out.push_str("</section>");
    Some(out)
}

/// Whether any `calendar_link` block on the card needs the workspace's CoreSwift booking page
/// resolved before the page is rendered (David, 2027-01-01: "the Calendar link block goes DIRECTLY
/// to CoreSwift — everything in house, one path").
///
/// `Some(hint)` = at least one block carries NO link of its own; `hint` is the CoreSwift calendar
/// id/slug the block names when it names one (so a card can point at one calendar), `None` means
/// the workspace's default calendar. `None` from the function itself means every block already has
/// a usable link (or the card has no calendar_link block), so the resolver is not called at all —
/// cards that do not use the block pay no DB/HTTP round-trip.
pub fn core_calendar_needed(blocks: &Value) -> Option<Option<String>> {
    let arr = blocks.as_array()?;
    for block in arr {
        if s(block, "type") != Some("calendar_link") {
            continue;
        }
        let explicit_raw = first(block, &["url", "href", "link"])
            .map(str::trim)
            .filter(|u| !u.is_empty());
        if explicit_raw.is_some() {
            // The block has a link of its own — it wins (and a refused one draws nothing).
            continue;
        }
        let hint = first(block, &["calendar_id", "calendar_slug", "calendar"])
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(str::to_string);
        return Some(hint);
    }
    None
}

/// `calendar_link` — ONE calendar action that opens the owner's CoreSwift booking page.
///
/// It used to emit a bare `<button type="button">` with no href and no handler (kanban t_f354491d):
/// a palette element a visitor could tap forever. Now:
///   * the block's own `url` (or `href`/`link`) wins when it has one — the optional override;
///   * otherwise the workspace's CoreSwift booking page resolved from the tenant's CoreSwift
///     connection (`BlockOptions::calendar_url`) is the link, so the owner never pastes a
///     Google/Outlook/Calendly/Cal.com address on the main path;
///   * with neither usable, it draws NOTHING (the same rule `image` and `qr` follow).
///
/// The "Add to <platform>" wording is gone (David, 2027-01-01): the button text is the owner's
/// own `button_text`/`text`/`label` when typed, else "Book a time". A stored `platform` key is
/// ignored — it was the third-party calendar name.
fn calendar_link_html(block: &Value, opts: &BlockOptions<'_>) -> Option<String> {
    let explicit_raw = first(block, &["url", "href", "link"])
        .map(str::trim)
        .filter(|u| !u.is_empty());
    let href = match explicit_raw {
        // The block carries a link of its own: it wins, and a refused one draws nothing.
        Some(u) => safe_url(u)?,
        None => {
            let u = opts.calendar_url.trim();
            if u.is_empty() {
                return None;
            }
            safe_url(u)?
        }
    };
    let label = first(block, &["button_text", "text", "label"])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or("Book a time");
    Some(format!(
        "<section class=\"kblock\"><a class=\"kbtn kbtn-block\" href=\"{}\" rel=\"noopener\">📅 {}</a></section>",
        html_escape(&href),
        html_escape(label)
    ))
}

/// `promo_pill` / `urgency_badge` / `coming_soon_badge` / `hero_badge` / `scarcity_bar` /
/// `referral_counter` — a single labelled pill.
fn pill_html(block: &Value) -> Option<String> {
    let text = first(block, &["text", "label", "message"])?;
    Some(format!(
        "<section class=\"kblock kpill\"><span class=\"kbadge\">{}</span></section>",
        html_escape(text)
    ))
}

/// `schedule_timeline` (`days:[{day, events[]}]`) / `curriculum` (`modules:[{title, lessons}]`).
fn schedule_html(block: &Value) -> Option<String> {
    let mut out = String::from("<section class=\"kblock\">");
    let mut any = false;
    for key in ["days", "modules"] {
        if let Some(arr) = block.get(key).and_then(|v| v.as_array()) {
            for d in arr {
                let title = first(d, &["day", "title", "name"]);
                let mut body = String::new();
                if let Some(events) = d.get("events").and_then(|v| v.as_array()) {
                    for e in events {
                        if let Some(s) = e.as_str() {
                            body.push_str(&format!(
                                "<div class=\"kitem\"><span class=\"kitem-ico\" aria-hidden=\"true\">•</span>\
                                 <span>{}</span></div>",
                                html_escape(s)
                            ));
                        }
                    }
                }
                if let Some(lessons) = d.get("lessons").and_then(|v| v.as_u64()) {
                    body.push_str(&format!("<span class=\"kchip\">{lessons} lessons</span>"));
                }
                if title.is_some() || !body.is_empty() {
                    let t = title
                        .map(|x| format!("<h3 class=\"kcard-title\">{}</h3>", html_escape(x)))
                        .unwrap_or_default();
                    out.push_str(&format!("<div class=\"kcard\">{t}{body}</div>"));
                    any = true;
                }
            }
        }
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// `question_preview` — a question plus its multiple-choice options.
fn question_html(block: &Value) -> Option<String> {
    let text = first(block, &["text", "title", "question"]);
    let options = block.get("options").and_then(|v| v.as_array());
    let mut out = String::from("<section class=\"kblock kquote\">");
    let mut any = false;
    if let Some(t) = text {
        out.push_str(&format!(
            "<h3 class=\"kmedia-title\">{}</h3>",
            html_escape(t)
        ));
        any = true;
    }
    if let Some(arr) = options {
        for o in arr {
            if let Some(s) = o.as_str() {
                out.push_str(&format!(
                    "<div class=\"kitem\"><span class=\"kitem-ico\" aria-hidden=\"true\">○</span>\
                     <span>{}</span></div>",
                    html_escape(s)
                ));
                any = true;
            }
        }
    }
    out.push_str("</section>");
    any.then_some(out)
}

/// The block types the shipped 54-template catalogue uses that `single_block` never drew before
/// (kanban t_e70c57a6). Every one is now dispatched to a family renderer above, and `renders_type`
/// reports it rendered — the two stay in sync through this one list.
pub const CATALOGUE_BLOCK_TYPES: &[&str] = &[
    "action_grid_2x2",
    "action_row_3",
    "agent_contact_card",
    "artist_header",
    "avatar_mosaic",
    "benefit_grid",
    "book_showcase",
    "bullet_list",
    "calendar_link",
    "case_studies",
    "client_logos",
    "coming_soon_badge",
    "countdown_timer",
    "credentials_header",
    "cta_button",
    "cta_button_large",
    "cta_row_dual",
    "curriculum",
    "email_capture",
    "event_header",
    "feature_bullets",
    "featured_media",
    "follower_pill",
    "hero_badge",
    "hero_bg",
    "hero_media",
    "hero_split",
    "host_card",
    "hours_badge",
    "hours_block",
    "impact_gallery",
    "impact_stats",
    "instructor_card",
    "integration_strip",
    "learning_outcomes",
    "location_block",
    "location_card",
    "media_preview",
    "menu_highlights",
    "music_player",
    "offer_header",
    "office_info",
    "partner_strip",
    "payment_strip",
    "perk_list",
    "platform_badges",
    "portfolio_grid",
    "pricing_card",
    "pricing_table",
    "product_gallery",
    "product_grid",
    "profile_split",
    "progress_bar",
    "project_grid",
    "promo_pill",
    "property_specs",
    "question_preview",
    "quiz_header",
    "referral_counter",
    "restaurant_header",
    "result_teaser",
    "review_strip",
    "rich_text",
    "scarcity_bar",
    "schedule_timeline",
    "service_cards",
    "services_grid",
    "skill_badges",
    "skill_cloud",
    "social_row",
    "social_share",
    "social_strip",
    "speaker_grid",
    "specialty_tags",
    "sponsor_strip",
    "stat_badge",
    "stat_row",
    "store_badges",
    "store_header",
    "streaming_grid",
    "takeaway_cards",
    "teaser_image",
    "testimonial_slot",
    "trust_badges",
    "trust_bar",
    "trust_line",
    "trust_strip",
    "urgency_badge",
    "value_props",
    "variant_selector",
];

/// The catalogue block types' dispatcher: routes each shipped type to its family renderer.
fn catalogue_block_html(
    block: &Value,
    opts: &BlockOptions<'_>,
    form_index: &mut usize,
) -> Option<String> {
    let ty = s(block, "type")?;
    let html = match ty {
        "cta_button" | "cta_button_large" => cta_html(block),
        "cta_row_dual" => cta_dual_html(block),
        "stat_row" | "stat_badge" | "impact_stats" | "follower_pill" | "property_specs" => {
            stats_html(block)
        }
        "action_grid_2x2" | "action_row_3" => action_grid_html(block),
        "service_cards" | "case_studies" | "takeaway_cards" | "benefit_grid" | "services_grid"
        | "menu_highlights" | "product_grid" | "project_grid" | "portfolio_grid"
        | "speaker_grid" | "streaming_grid" => card_grid_html(block),
        "skill_cloud" | "skill_badges" | "specialty_tags" | "variant_selector" | "trust_strip"
        | "trust_badges" | "payment_strip" | "integration_strip" | "client_logos"
        | "partner_strip" | "sponsor_strip" | "store_badges" => chip_row_html(block),
        "social_strip" | "social_row" | "social_share" | "platform_badges" => {
            social_strip_html(block)
        }
        "trust_bar" | "trust_line" => trust_text_html(block),
        "testimonial_slot" => testimonial_html(block),
        "review_strip" => review_html(block),
        "perk_list" | "bullet_list" | "feature_bullets" | "value_props" | "learning_outcomes"
        | "result_teaser" => bullet_list_html(block),
        "rich_text" => glass_bio_html(block),
        "email_capture" => {
            *form_index += 1;
            email_capture_html(block, opts.lead_action, *form_index)
        }
        "countdown_timer" => countdown_html(block),
        "hours_badge" | "hours_block" => hours_html(block),
        "office_info" | "location_card" | "location_block" | "credentials_header"
        | "event_header" | "restaurant_header" | "store_header" | "artist_header"
        | "offer_header" | "quiz_header" | "profile_split" | "instructor_card" | "host_card"
        | "agent_contact_card" | "hero_split" => info_block_html(block),
        "featured_media" | "hero_media" | "teaser_image" | "media_preview" | "book_showcase"
        | "hero_bg" | "product_gallery" | "impact_gallery" | "avatar_mosaic" | "music_player" => {
            media_html(block)
        }
        "pricing_table" | "pricing_card" => pricing_html(block),
        "progress_bar" => progress_html(block),
        "calendar_link" => calendar_link_html(block, opts),
        "promo_pill" | "urgency_badge" | "coming_soon_badge" | "hero_badge" | "scarcity_bar"
        | "referral_counter" => pill_html(block),
        "schedule_timeline" | "curriculum" => schedule_html(block),
        "question_preview" => question_html(block),
        _ => return None,
    }?;
    Some(html)
}

fn single_block(block: &Value, opts: &BlockOptions<'_>, form_index: &mut usize) -> Option<String> {
    let ty = s(block, "type")?;
    let html = match ty {
        "hero" | "hero_page" => hero_html(block),
        "features" | "feature_grid" => features_html(block),
        "lead_form" | "form" => {
            *form_index += 1;
            lead_form_html(block, opts, *form_index)
        }
        "business_card" => business_card_html(block, opts),
        "bio_link" | "bio" | "links" => bio_link_html(block),
        "mini_funnel" => mini_funnel_html(block),
        "thank_you" => thank_you_html(block),
        "buttons" | "button_list" => {
            let rows = button_rows_html(block);
            if rows.is_empty() {
                return None;
            }
            format!("<section class=\"kblock\">{rows}</section>")
        }
        "social" | "socials" | "social_links" | "social_icons" => {
            let rows = socials_html(block);
            if rows.is_empty() {
                return None;
            }
            format!("<section class=\"kblock\">{rows}</section>")
        }
        "link" | "link_button" => {
            let (label, url) = (
                s(block, "label").or_else(|| s(block, "text")),
                s(block, "url"),
            );
            let (Some(label), Some(url)) = (label, url) else {
                return None;
            };
            link_row(label, url, "block").map(|a| {
                format!("<section class=\"kblock\"><div class=\"kbuttons\">{a}</div></section>")
            })?
        }
        "image" | "image_block" => image_block_html(block)?,
        "video" | "video_block" => {
            let v = s(block, "video_url").or_else(|| s(block, "url"))?;
            let url = safe_url(v)?;
            if !url.to_ascii_lowercase().ends_with(".mp4") {
                return None;
            }
            format!(
                "<section class=\"kblock\"><video class=\"kimg\" src=\"{}\" muted playsinline controls></video></section>",
                html_escape(&url)
            )
        }
        "qr" | "qr_code" => qr_html(block),
        // The three shapes that open most cards in the theme catalogue, and the three blocks on
        // David's own live card — all silently absent before t_fc4d9e05.
        "title_block" | "headline" => title_block_html(block, opts)?,
        "glass_bio" | "bio_snippet" => glass_bio_html(block)?,
        "avatar" | "logo_mark" => avatar_html(block, opts)?,
        // A link TREE is the primary use of a kinetic card (t_fc4d9e05).
        ty if LINK_LIST_TYPES.contains(&ty) => link_list_html(block)?,
        // The shipped 54-template catalogue's block vocabulary (kanban t_e70c57a6).
        _ => catalogue_block_html(block, opts, form_index)?,
    };
    (!html.is_empty()).then_some(html)
}

/// The `kinetic_buttons` rows as a button block. `action_type` is migration 0017's vocabulary:
/// `'url'` links, `'sms'` opens the messages app, `'lead_form'` submits the card's own form when
/// the card has one (and falls back to its `destination_url` when it does not).
fn buttons_section(buttons: &[CardButton], has_lead_form: bool) -> String {
    let mut rows = String::new();
    for b in buttons {
        let label = html_escape(b.label.trim());
        if label.is_empty() {
            continue;
        }
        match b.action_type.as_str() {
            "lead_form" if has_lead_form => rows.push_str(&format!(
                "<button type=\"submit\" class=\"kbtn kbtn-block\" form=\"{FIRST_FORM_ID}\">{label}</button>"
            )),
            "sms" => {
                if let Some(url) = safe_url(&format!("sms:{}", b.url.trim())) {
                    rows.push_str(&format!(
                        "<a class=\"kbtn kbtn-block\" href=\"{}\">{label}</a>",
                        html_escape(&url)
                    ));
                }
            }
            _ => {
                if let Some(a) = link_row(b.label.trim(), &b.url, "block") {
                    rows.push_str(&a);
                }
            }
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    format!("<section class=\"kblock\"><div class=\"kbuttons\">{rows}</div></section>")
}

/// The CSS the block markup needs. Only emitted when a block actually rendered, and every value
/// is accent-derived so it reads on both the dark and the light card themes.
fn blocks_css(accent: &str) -> String {
    let a = html_escape(accent);
    format!(
        ".kblocks{{position:relative;z-index:2;width:100%;max-width:720px;margin:26px auto 8px;\
display:flex;flex-direction:column;gap:20px;text-align:left}}\
.kblock{{background:{a}12;border:1px solid {a}40;border-radius:16px;padding:20px;backdrop-filter:blur(10px);-webkit-backdrop-filter:blur(10px)}}\
.khero{{text-align:center;background:{a}1f}}\
.khero-img,.kimg,.kfunnel-img{{width:100%;max-width:420px;display:block;margin:0 auto 14px;border-radius:12px;object-fit:cover;height:auto}}\
.khero-title{{font-size:22px;font-weight:800;margin-bottom:6px}}\
.khero-sub{{font-size:14px;line-height:1.6;opacity:.85;margin-bottom:12px}}\
.ksect-title{{font-size:15px;font-weight:700;margin-bottom:12px;letter-spacing:.4px;text-transform:uppercase;color:{a}}}\
.kfeatures{{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:12px}}\
.kfeat{{background:{a}14;border:1px solid {a}33;border-radius:12px;padding:14px}}\
.kfeat-title{{font-size:14px;font-weight:700;margin-bottom:5px}}\
.kfeat-desc{{font-size:13px;line-height:1.55;opacity:.9}}\n.kfeat-intro{{font-size:13px;line-height:1.55;opacity:.9;margin:0 0 12px;text-align:left}}\
.kbc-av{{width:84px;height:84px;border-radius:50%;object-fit:cover;display:block;margin:0 auto;box-shadow:0 0 0 3px {a}55}}\
.kbc-mono{{width:84px;height:84px;border-radius:50%;margin:0 auto;display:flex;align-items:center;justify-content:center;font-size:34px;font-weight:800;color:#fff;background:{a};box-shadow:0 0 0 3px {a}55}}\
.kbc-photo{{text-align:center;margin-bottom:12px}}\
.kbc-name{{font-size:22px;font-weight:800;text-align:center;margin:0}}\
.kbc-role{{font-size:13px;color:{a};font-weight:600;text-align:center;margin-top:4px}}\
.kbc-head,.kbc-bio,.kbc-intro,.kbio-bio{{font-size:14px;line-height:1.6;margin-top:10px;opacity:.94;text-align:center}}\
.kbc-buttons{{display:flex;flex-direction:column;gap:10px;margin-top:14px}}\
.kbc-rows{{display:flex;flex-direction:column;gap:8px;margin-top:14px}}\
.kbc-row{{display:flex;align-items:center;gap:12px;padding:12px 16px;border-radius:14px;background:{a}1f;border:1px solid {a}40;text-decoration:none;color:inherit;text-align:left}}\
.kbc-row-ico{{flex:0 0 auto;display:flex;color:{a}}}\
.kbc-row-txt{{display:flex;flex-direction:column;min-width:0}}\
.kbc-row-label{{font-size:12px;font-weight:600;opacity:.75}}\
.kbc-row-value{{font-size:15px;font-weight:700;word-break:break-word}}\
.kbuttons,.ksocials{{display:flex;flex-wrap:wrap;gap:10px;justify-content:center;margin-top:12px}}\
.kbtn{{display:inline-block;padding:12px 22px;border-radius:12px;background:{a};color:#fff;font-size:14px;font-weight:700;border:0;cursor:pointer;text-decoration:none;font-family:inherit}}\
.kbtn-block{{width:100%;max-width:420px;text-align:center}}\
.kbtn-social{{padding:7px 15px;border-radius:20px;font-size:12px;font-weight:600;background:{a}22;color:inherit;border:1px solid {a}55}}\
.kform{{display:flex;flex-direction:column;gap:12px;max-width:520px;margin:0 auto;width:100%}}\
.kform-title{{font-size:18px;font-weight:800;text-align:center}}\
.kfield{{display:flex;flex-direction:column;gap:5px}}\
.kfield span{{font-size:12px;font-weight:600;letter-spacing:.2px;text-transform:none;opacity:.85}}\
.kconsent{{flex-direction:row;align-items:flex-start;gap:10px}}\
.kconsent input{{flex:0 0 auto;width:17px;height:17px;margin-top:1px;accent-color:{a}}}\
.kfield input,.kfield textarea{{width:100%;padding:11px 14px;border-radius:10px;border:1px solid {a}55;background:transparent;color:inherit;font:inherit;font-size:14px}}\
.kfield input:focus,.kfield textarea:focus{{outline:2px solid {a}88;outline-offset:1px}}\
.kform-msg{{font-size:13px;font-weight:600;min-height:18px;text-align:center}}\
.kok{{color:#22c55e}}.kerr{{color:#f87171}}\
.kcap{{font-size:12px;text-align:center;opacity:.75;margin-top:8px}}\
.kqr{{display:block;margin:0 auto;width:100%;max-width:200px}}\n.kbc-save{{display:block;width:max-content;margin:14px auto 0;padding:11px 22px;border-radius:999px;background:{a};color:#fff;font-size:14px;font-weight:700;text-decoration:none}}\n.klink{{display:flex;flex-wrap:wrap;align-items:center;gap:12px;width:100%;max-width:100%;min-height:48px;margin:8px 0;padding:14px 18px;border-radius:14px;background:{a}b3;color:#fff;text-align:left}}\n.klink-ico{{font-size:18px;line-height:1;flex:0 0 auto;text-align:center}}\n.klink-ico:empty{{display:none}}\n.klink-label{{font-size:15px;font-weight:700;flex:1 1 auto;word-break:break-word}}\n.klink-desc{{display:block;flex-basis:100%;font-size:12px;font-weight:500;opacity:.9;margin-top:2px}}\n.kavatar{{text-align:center}}\n.kavatar-mono{{width:84px;height:84px;border-radius:50%;margin:0 auto 12px;display:flex;align-items:center;justify-content:center;font-size:34px;font-weight:800;color:#fff;background:{a};box-shadow:0 0 0 3px {a}55}}\n.ktitle{{text-align:center}}\n.kbadge{{display:inline-block;padding:6px 14px;border-radius:999px;font-size:12px;font-weight:700;background:{a}22;border:1px solid {a}55}}\n.kbtn-ghost{{background:transparent;border:1px solid {a}66;color:inherit}}\n.kdual{{display:flex;flex-direction:column;gap:10px}}\n.kstats{{display:flex;flex-wrap:wrap;gap:10px;justify-content:center}}\n.kstat{{flex:1 1 90px;max-width:180px;text-align:center;padding:12px 8px;background:{a}14;border:1px solid {a}33;border-radius:12px}}\n.kstat-ico{{font-size:18px;display:block;margin-bottom:2px}}\n.kstat-val{{font-size:20px;font-weight:800;display:block}}\n.kstat-label{{font-size:11px;opacity:.8;display:block}}\n.kactiongrid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(110px,1fr));gap:10px}}\n.kaction{{display:flex;flex-direction:column;align-items:center;gap:6px;padding:14px 8px;background:{a}14;border:1px solid {a}33;border-radius:12px}}\n.kaction-ico{{font-size:22px}}\n.kaction-label{{font-size:12px;font-weight:600}}\n.kcardgrid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:12px}}\n.kcard{{background:{a}14;border:1px solid {a}33;border-radius:12px;padding:14px;text-align:left}}\n.kcard-ico{{font-size:22px;display:block;margin-bottom:4px}}\n.kcard-title{{font-size:14px;font-weight:700;margin:0 0 4px}}\n.kcard-desc{{font-size:13px;line-height:1.5;opacity:.85;margin:0}}\n.kcard-price{{display:inline-block;margin-top:8px;font-size:14px;font-weight:800;color:{a}}}\n.kchips{{display:flex;flex-wrap:wrap;gap:8px;justify-content:center}}\n.kchip{{font-size:12px;font-weight:600;padding:6px 12px;border-radius:999px;background:{a}1f;border:1px solid {a}40}}\n.ktrust-text{{font-size:12px;text-align:center;opacity:.85;margin:0}}\n.kquote blockquote{{font-size:14px;line-height:1.6;font-style:italic;margin:0;text-align:center}}\n.kreview-head{{display:flex;flex-wrap:wrap;gap:8px;justify-content:center;align-items:center;margin-bottom:8px}}\n.kstars{{color:{a};font-weight:800}}\n.kreview-count,.kreview-source{{font-size:12px;opacity:.8}}\n.kreview-quote{{font-size:13px;line-height:1.5;opacity:.85;margin:4px 0;text-align:center}}\n.klist{{display:flex;flex-direction:column;gap:8px}}\n.kitem{{display:flex;align-items:flex-start;gap:10px;font-size:14px;line-height:1.5}}\n.kitem-ico{{flex:0 0 1.2em;text-align:center;color:{a}}}\n.kcountdown{{text-align:center}}\n.kcountdown-label{{font-size:12px;text-transform:uppercase;letter-spacing:.5px;opacity:.8;margin:0 0 4px}}\n.kcountdown-date{{font-size:24px;font-weight:800;margin:0}}\n.kinfo{{text-align:center}}\n.kinfo-title{{font-size:15px;font-weight:700;margin:0 0 10px}}\n.kinfo-row{{display:flex;justify-content:center;gap:10px;font-size:13px;margin:4px 0}}\n.kinfo-key{{opacity:.7;font-weight:600}}\n.kinfo-val{{font-weight:600}}\n.kmedia{{text-align:center}}\n.kmedia-ph{{width:100%;max-width:320px;margin:0 auto 10px;padding:28px;border-radius:12px;background:{a}14;border:1px dashed {a}55;font-size:28px}}\n.kmedia-title{{font-size:15px;font-weight:700;margin:0 0 4px}}\n.kmedia-sub{{font-size:13px;opacity:.85;margin:0}}\n.kmosaic{{display:flex;justify-content:center;margin-bottom:8px}}\n.kmosaic-dot{{width:26px;height:26px;border-radius:50%;background:{a};margin-left:-8px;border:2px solid {a}55}}\n.kpricing{{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:12px}}\n.ktier{{background:{a}14;border:1px solid {a}33;border-radius:12px;padding:14px}}\n.kprice-big{{font-size:26px}}\n.kprogress-bar{{width:100%;max-width:420px;height:10px;border-radius:999px;background:{a}22;margin:0 auto 8px;overflow:hidden}}\n.kprogress-fill{{height:100%;background:{a};border-radius:999px}}\n.kprogress-meta{{font-size:12px;opacity:.85;margin:0;text-align:center}}\n.kbanim{{display:block;min-width:0;transform-origin:50% 50%}}\n@keyframes kbPulse{{0%,100%{{transform:scale(1)}}50%{{transform:scale(1.02)}}}}\n@keyframes kbGlow{{0%,100%{{filter:drop-shadow(0 0 0 rgba(0,0,0,0))}}50%{{filter:drop-shadow(0 0 12px {a})}}}}\n@keyframes kbWiggle{{0%,100%{{transform:rotate(0)}}25%{{transform:rotate(-1.2deg)}}75%{{transform:rotate(1.2deg)}}}}\n@keyframes kbBounce{{0%,100%{{transform:translateY(0)}}50%{{transform:translateY(-6px)}}}}\n.kbanim-pulse{{animation:kbPulse 2.4s ease-in-out infinite}}\n.kbanim-glow{{animation:kbGlow 2.8s ease-in-out infinite}}\n.kbanim-wiggle{{animation:kbWiggle 1.8s ease-in-out infinite}}\n.kbanim-bounce{{animation:kbBounce 1.6s ease-in-out infinite}}\n@media (prefers-reduced-motion:reduce){{.kbanim{{animation:none!important}}}}\n"
    )
}

/// The inline lead-form submitter. Posts JSON (the endpoint's contract) to the form's own
/// `data-kc-lead` path — the card's page prefix — and renders the handler's real answer:
/// `201` → the response's own message as the confirmation, anything else → its `error` text.
fn form_script() -> String {
    format!(
        "\n<script>\n(function(){{var F=document.querySelectorAll('form[{FORM_ATTR}]');if(!F.length)return;function bind(f){{var m=f.querySelector('[data-kc-msg]');var b=f.querySelector('button[type=submit]');var lbl=b?b.textContent:'';var ts=f.querySelector('[name=form_ts]');if(ts&&!ts.value)ts.value=String(Date.now());function say(t,k){{if(!m)return;m.textContent=t;m.className='kform-msg '+(k?'kok':'kerr');}}f.addEventListener('submit',function(e){{e.preventDefault();var d={{}},q=new URLSearchParams(location.search);new FormData(f).forEach(function(v,k){{d[k]=(typeof v==='string')?v:'';}});var tt=f.querySelector('input[name=\"cf-turnstile-response\"]');if(tt&&tt.value){{d.turnstile_token=tt.value;}}delete d['cf-turnstile-response'];['utm_source','utm_medium','utm_campaign'].forEach(function(k){{var v=q.get(k);if(v)d[k]=v;}});if(document.referrer)d.referrer_url=document.referrer;if(b){{b.disabled=true;b.textContent='Sending...';}}function done(){{if(b){{b.disabled=false;b.textContent=lbl;}}}}fetch(f.getAttribute('{FORM_ATTR}'),{{method:'POST',headers:{{'Content-Type':'application/json'}},body:JSON.stringify(d)}}).then(function(r){{return r.text().then(function(t){{var j={{}};try{{j=JSON.parse(t);}}catch(_){{}}if(r.status===201){{say((j&&j.message)?('\\u2713 '+j.message):'\\u2713 Sent',1);f.reset();}}else{{say((j&&j.error)?j.error:('Request failed ('+r.status+')'),0);}}done();}});}}).catch(function(){{say('Network error. Please try again.',0);done();}});}});}}for(var i=0;i<F.length;i++)bind(F[i]);}})();\n</script>"
    )
}

/// Render every block the card carries (plus its `kinetic_buttons` rows) to HTML + CSS + JS.
/// The card's colour controls (David, 2026-12-30): where the main button fades to, the outline
/// colour of panels and rows, panel see-through (40..100) and shadow strength (0..100). All
/// optional — an unset field emits no CSS, so a card that never touched the Colours panel is
/// byte-identical to before.
#[derive(Default)]
pub struct DepthStyle {
    pub button_2: Option<String>,
    pub border: Option<String>,
    pub panel_opacity: Option<i16>,
    pub shadow: Option<i16>,
}

/// Extra CSS appended after the block stylesheet for the colour controls. Same class names the
/// block stylesheet above sets, so the cascade order (later rule wins) is what makes it apply.
pub fn depth_css(accent: &str, bg: &str, d: &DepthStyle) -> String {
    let a = safe_css_fragment(accent).unwrap_or_else(|| "#6366f1".to_string());
    let mut css = String::new();
    if let Some(b2) = d.button_2.as_deref().and_then(safe_css_fragment) {
        css.push_str(&format!(
            ".kbtn,.kbc-save{{background:linear-gradient(135deg,{a} 0%,{b2} 100%)}}\n"
        ));
    }
    if let Some(bd) = d.border.as_deref().and_then(safe_css_fragment) {
        css.push_str(&format!(
            ".kblock,.kfeat,.kbc-row,.kcard,.ktier,.kstat,.kaction,.kchip,.kbadge,.kbtn-social,.kfield input,.kfield textarea{{border-color:{bd}}}\n"
        ));
    }
    if let Some(o) = d.panel_opacity {
        let o = o.clamp(kinetic_cards::theme::PANEL_MIN as i16, 100);
        if o >= 100 {
            // Solid: the panel is an opaque mix of the page and the accent.
            let solid = match (
                kinetic_cards::theme::Rgb::parse(bg),
                kinetic_cards::theme::Rgb::parse(&a),
            ) {
                (Some(b), Some(acc)) => b.mix(acc, 0.14).hex(),
                _ => "#1b1d24".to_string(),
            };
            css.push_str(&format!(
                ".kblock,.kfeat,.kcard,.ktier,.kstat,.kaction{{background:{solid}}}\n"
            ));
        } else {
            // See-through: the accent tint thins as the slider drops (84 -> 12%, the default look).
            let pct = ((f64::from(o) * 12.0 / 84.0).round() as u8).clamp(1, 100);
            css.push_str(&format!(
                ".kblock,.kfeat,.kcard,.ktier,.kstat,.kaction{{background:color-mix(in srgb,{a} {pct}%,transparent)}}\n"
            ));
        }
    }
    if let Some(sh) = d.shadow {
        let sh = sh.clamp(0, 100);
        if sh == 0 {
            css.push_str(
                ".kblock,.kfeat,.kcard,.ktier,.kstat,.kaction,.kbc-row{box-shadow:none}\n",
            );
        } else {
            css.push_str(&format!(
                ".kblock,.kfeat,.kcard,.ktier,.kstat,.kaction,.kbc-row{{box-shadow:0 16px 32px -18px rgb(0 0 0 / {:.2})}}\n",
                f64::from(sh) / 100.0
            ));
        }
    }
    css
}

pub fn render(blocks: &Value, buttons: &[CardButton], opts: &BlockOptions<'_>) -> Rendered {
    let mut rendered = Vec::new();
    let mut inner = String::new();
    let mut form_index = 0usize;
    let mut animated = 0usize;
    if let Some(arr) = blocks.as_array() {
        for block in arr {
            if let Some(html) = single_block(block, opts, &mut form_index) {
                if let Some(ty) = s(block, "type") {
                    rendered.push(ty.to_string());
                }
                // One attention-seeking block gets ONE wrapper; every other block is byte-identical
                // to before. The wrapper is layout-neutral (display:block, no margin of its own) and
                // its animation only touches transform/filter, so the page cannot shift when it runs.
                match block_animation(block) {
                    Some(anim) => {
                        animated += 1;
                        inner.push_str(&format!(
                            "<div class=\"kbanim kbanim-{anim}\" data-anim=\"{anim}\">{html}</div>"
                        ));
                    }
                    None => inner.push_str(&html),
                }
            }
        }
    }
    // A business card ALWAYS offers the call-back form (David, 2026-12-28): when the card carries
    // no lead_form block (e.g. the SwiftSoftware card before its type switch), render the default
    // one — trigger label "Get a call back" — so the pop-up is never missing.
    if opts.business_card && form_index == 0 {
        let default_block = serde_json::json!({
            "type": "lead_form",
            "button": "Get a call back",
            "form_title": "Get a call back",
            "fields": [
                {"name": "name", "label": "Name", "field_type": "text"},
                {"name": "phone", "label": "Phone", "field_type": "tel"},
                {"name": "email", "label": "Email", "field_type": "email"}
            ]
        });
        if let Some(html) = single_block(&default_block, opts, &mut form_index) {
            rendered.push("lead_form".to_string());
            inner.push_str(&html);
        }
    }
    let has_lead_form = form_index > 0;
    let btns = buttons_section(buttons, has_lead_form);
    if !btns.is_empty() {
        rendered.push("kinetic_buttons".to_string());
        inner.push_str(&btns);
    }
    if inner.is_empty() {
        return Rendered::nothing();
    }
    Rendered {
        section: format!("\n<div class=\"kblocks\">{inner}</div>"),
        css: blocks_css(opts.accent),
        script: if has_lead_form {
            form_script()
        } else {
            String::new()
        },
        has_lead_form,
        rendered,
        animated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opts<'a>() -> BlockOptions<'a> {
        BlockOptions {
            accent: "#8b5cf6",
            bg: "#0a0a0b",
            text: "#ffffff",
            lead_action: "/k/swiftsoftware/lead",
            vcard_href: "/k/swiftsoftware/vcard",
            business_card: false,
            card_name: "",
            card_avatar: "",
            company: "",
            turnstile_widget: "",
            calendar_url: "",
        }
    }

    // ── per-block animation (kanban t_b89dfb6b) ───────────────────────────────────────────────

    #[test]
    fn a_block_that_asks_for_attention_is_wrapped_and_nothing_else_is() {
        let blocks = json!([
            {"type":"link_list","animation":"pulse","items":[{"label":"Book","url":"https://example.com/book"}]},
            {"type":"link_list","items":[{"label":"Site","url":"https://example.com"}]}
        ]);
        let out = render(&blocks, &[], &opts());
        assert_eq!(out.animated, 1, "{}", out.section);
        assert!(out.section.contains("kbanim-pulse"), "{}", out.section);
        assert!(out.section.contains("data-anim=\"pulse\""));
        assert!(out.css.contains("@keyframes kbPulse"));
        assert!(out.css.contains("prefers-reduced-motion:reduce"));
        assert_eq!(out.section.matches("class=\"kbanim ").count(), 1);
    }

    #[test]
    fn a_form_or_a_price_never_animates_however_it_asks() {
        let blocks = json!([
            {"type":"lead_form","animation":"bounce","title":"Write to us","fields":[{"name":"email","label":"Email"}]},
            {"type":"pricing_table","animation":"glow","tiers":[{"name":"Pro","price":"10"}]},
            {"type":"image","animation":"wiggle","image_url":"https://example.com/a.png","alt_text":"A"}
        ]);
        let out = render(&blocks, &[], &opts());
        assert_eq!(out.animated, 1, "only the image may move: {}", out.section);
        assert!(!out.section.contains("kbanim-bounce"));
        assert!(!out.section.contains("kbanim-glow"));
        assert!(out.section.contains("kbanim-wiggle"));
    }

    #[test]
    fn an_unknown_animation_is_still() {
        assert_eq!(normalise_block_animation("explode"), "none");
        assert_eq!(normalise_block_animation(" PULSE "), "pulse");
        let out = render(
            &json!([{"type":"link","label":"A","url":"https://example.com","animation":"explode"}]),
            &[],
            &opts(),
        );
        assert_eq!(out.animated, 0);
        assert!(!out.section.contains("kbanim"));
    }

    // ── image block (kanban t_b89dfb6b) ────────────────────────────────────────────────────────

    #[test]
    fn an_image_block_is_responsive_and_cannot_shift() {
        let out = render(
            &json!([{
                "type":"image",
                "image_url":"/api/v1/public/block-image/abc123",
                "alt_text":"Our shop front",
                "width":1200,"height":800,
                "srcset":"/api/v1/public/block-image/x?w=480 480w, /api/v1/public/block-image/x 1200w"
            }]),
            &[],
            &opts(),
        );
        assert!(
            out.section.contains("width=\"1200\" height=\"800\""),
            "{}",
            out.section
        );
        assert!(out.section.contains("srcset=\""), "{}", out.section);
        assert!(out.section.contains("480w"));
        assert!(out.section.contains("sizes=\""), "{}", out.section);
        assert!(out.section.contains("alt=\"Our shop front\""));
        assert!(out.section.contains("height:auto"));
        assert!(out.css.contains("object-fit:cover;height:auto"));
    }

    #[test]
    fn a_srcset_with_a_script_url_or_a_bad_rule_is_dropped_whole() {
        assert!(safe_srcset("javascript:alert(1) 480w").is_none());
        assert!(safe_srcset("/a.png 480w, /b.png").is_none());
        assert!(safe_srcset("/a.png 480w, /b.png 960w").is_some());
        let out = render(
            &json!([{"type":"image","image_url":"/a.png","alt_text":"A",
                "srcset":"javascript:alert(1) 480w"}]),
            &[],
            &opts(),
        );
        assert!(!out.section.contains("srcset"));
    }

    #[test]
    fn an_image_without_a_description_is_refused() {
        assert!(validate_blocks(&json!([{"type":"image","image_url":"/a.png"}])).is_err());
        assert!(
            validate_blocks(&json!([{"type":"image","image_url":"/a.png","alt_text":"A"}])).is_ok()
        );
        // an image that cannot render (no url) is not a save stopper
        assert!(validate_blocks(&json!([{"type":"image"}])).is_ok());
    }

    // ── block palette (kanban t_b89dfb6b) ──────────────────────────────────────────────────────

    #[test]
    fn the_palette_offers_exactly_what_the_renderer_draws() {
        let palette = block_palette();
        assert!(palette.len() > CATALOGUE_BLOCK_TYPES.len());
        for item in &palette {
            let ty = item["type"].as_str().unwrap();
            assert!(renders_type(ty), "{ty} is offered but does not render");
            assert!(
                !item["label"].as_str().unwrap().trim().is_empty(),
                "{ty} has no label"
            );
            assert!(
                !item["description"].as_str().unwrap().trim().is_empty(),
                "{ty} has no description"
            );
            assert!(
                PALETTE_GROUPS.contains(&item["group"].as_str().unwrap()),
                "{ty} has an unknown group"
            );
        }
        for ty in CATALOGUE_BLOCK_TYPES {
            assert!(
                palette.iter().any(|i| i["type"] == *ty),
                "{ty} renders but is not offered"
            );
        }
        for e in BLOCK_PALETTE {
            assert!(
                renders_type(e.ty),
                "{} is offered but does not render",
                e.ty
            );
        }
        let mut seen: Vec<&str> = Vec::new();
        for i in &palette {
            let ty = i["type"].as_str().unwrap();
            assert!(!seen.contains(&ty), "duplicate palette entry {ty}");
            seen.push(ty);
        }
    }

    #[test]
    fn a_business_card_block_saves_as_a_real_contact_file() {
        let blocks = json!([{"type":"business_card","name":"Ada Lovelace",
            "title":"Analyst","company":"Analytical Engines",
            "phone":"+1 (305) 555 0100","email":"ada@example.com",
            "website":"analytical.example","catchphrase":"Poetry, science"}]);
        let out = vcard_for(&blocks, "ignored", "https://www.kntcrd.com/k/ada", "").unwrap();
        assert!(out.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"), "{out}");
        assert!(out.ends_with("END:VCARD\r\n"), "{out}");
        assert!(out.contains("FN:Ada Lovelace"), "{out}");
        assert!(out.contains("N:Lovelace;Ada;;;"), "{out}");
        assert!(out.contains("ORG:Analytical Engines"), "{out}");
        assert!(out.contains("TITLE:Analyst"), "{out}");
        assert!(out.contains("TEL;TYPE=CELL:+1 (305) 555 0100"), "{out}");
        assert!(out.contains("EMAIL;TYPE=INTERNET:ada@example.com"), "{out}");
        assert!(out.contains("URL:https://analytical.example"), "{out}");
        assert!(out.contains("URL:https://www.kntcrd.com/k/ada"), "{out}");
        // A comma inside a vCard text value is structural, so it is escaped in the file.
        assert!(out.contains("NOTE:Poetry\\, science"), "{out}");
    }

    #[test]
    fn a_business_card_block_renders_the_fixed_card_shape() {
        let blocks = json!([{"type":"business_card","name":"Ada Lovelace","title":"Analyst",
                "company":"Analytical Engines","phone":"+1 305 555 0100",
                "email":"ada@example.com","website":"analytical.example",
                "buttons":[{"label":"Book a call","url":"https://x"}]}]);
        let r = render(&blocks, &[], &opts());
        // The person's name is the <h1> (not the page heading twice), the role line carries
        // "Title · Company", and the contact rows show their label and value.
        assert!(
            r.section
                .contains("<h1 class=\"kbc-name\">Ada Lovelace</h1>"),
            "{}",
            r.section
        );
        assert!(
            r.section.contains("Analyst · Analytical Engines"),
            "{}",
            r.section
        );
        assert!(r.section.contains("ada@example.com"), "{}", r.section);
        assert!(r.section.contains("analytical.example"), "{}", r.section);
        // The first button is filled, the later ones are ghost/secondary.
        assert!(r.section.contains(">Book a call</a>"), "{}", r.section);
        // A hero block offers no business-card shape.
        let hero = json!([{"type":"hero","title":"Hello"}]);
        assert!(!render(&hero, &[], &opts()).section.contains("kbc-name"));
    }

    #[test]
    fn a_card_without_a_contact_block_has_no_contact_file() {
        let blocks = json!([{"type":"hero","title":"Hello"}]);
        assert!(vcard_for(&blocks, "Just a title", "https://x/k/a", "").is_none());
        // A business_card block with no name falls back to the card's own title.
        let blocks = json!([{"type":"business_card","company":"Acme"}]);
        let out = vcard_for(&blocks, "Acme Cards", "https://x/k/a", "").unwrap();
        assert!(out.contains("FN:Acme Cards"), "{out}");
    }

    #[test]
    fn a_value_cannot_break_out_of_its_property() {
        let blocks = json!([{"type":"business_card","name":"Eve\nEND:VCARD\nBEGIN:VCARD",
            "phone":"+1;555,0100"}]);
        let out = vcard_for(&blocks, "", "", "").unwrap();
        // The newline is escaped, so the document carries exactly one END:VCARD (its own last line).
        assert_eq!(
            out.lines().filter(|l| *l == "END:VCARD").count(),
            1,
            "{out}"
        );
        assert!(out.contains("Eve\\nEND:VCARD"), "{out}");
        assert!(out.contains("TEL;TYPE=CELL:+1\\;555\\,0100"), "{out}");
    }

    #[test]
    fn no_blocks_renders_exactly_nothing() {
        let r = render(&json!(null), &[], &opts());
        assert_eq!(r.section, "");
        assert_eq!(r.css, "");
        assert_eq!(r.script, "");
        assert!(!r.has_lead_form);
        assert!(r.rendered.is_empty());
    }

    #[test]
    fn unknown_block_types_are_ignored_not_fatal() {
        let r = render(
            &json!([{"type":"no_such_block"},{"type":"nope","x":1},{"type":""}]),
            &[],
            &opts(),
        );
        assert_eq!(r.section, "");
        assert_eq!(r.script, "");
    }

    #[test]
    fn the_live_lead_form_block_renders_its_configured_fields_and_its_own_prefix_path() {
        let block = json!([{
        "type":"lead_form","form_title":"Work with SwiftSoftware","button_text":"Get In Touch",
        "placeholder":"your@email.com",
        "fields":[
            {"name":"name","label":"Name","field_type":"text","placeholder":"Your name"},
            {"name":"email","label":"Email","field_type":"email","placeholder":"your@email.com"},
            {"name":"company","label":"Company","field_type":"text","placeholder":"Your company"}
        ]}]);
        let r = render(&block, &[], &opts());
        assert!(r.has_lead_form);
        assert_eq!(r.rendered, vec!["lead_form"]);
        assert!(r.section.contains("data-kc-lead=\"/k/swiftsoftware/lead\""));
        assert!(r.section.contains("action=\"/k/swiftsoftware/lead\""));
        assert!(r.section.contains("Work with SwiftSoftware"));
        assert!(r.section.contains("name=\"name\""));
        assert!(r.section.contains("name=\"email\""));
        assert!(r.section.contains("name=\"company\""));
        assert!(r.section.contains("type=\"email\""));
        assert!(r.section.contains("Get In Touch"));
        assert!(!r.script.is_empty());
        // No captcha / third-party service is introduced by the submitter.
        assert!(!r.script.contains("http"));
    }

    #[test]
    fn the_templates_json_field_spelling_type_is_honoured_too() {
        let block = json!([{"type":"lead_form","form_title":"Get Early Access",
            "button_text":"Join the Waitlist",
            "fields":[{"name":"email","type":"email","required":true}]}]);
        let r = render(&block, &[], &opts());
        assert!(r.section.contains("name=\"email\""));
        assert!(r.section.contains("type=\"email\""));
        assert!(r.section.contains("required"));
        // The `label` is absent in this shape: it comes from the field name.
        assert!(r.section.contains("<span>Email</span>"));
    }

    #[test]
    fn a_lead_form_with_no_fields_still_renders_the_identity_pair() {
        let block = json!([{"type":"lead_form","form_title":"Contact us","button_text":"Send"}]);
        let r = render(&block, &[], &opts());
        assert!(r.section.contains("name=\"name\""));
        assert!(r.section.contains("name=\"email\""));
    }

    #[test]
    fn the_live_business_card_block_renders_contact_rows() {
        let block = json!([{"type":"business_card","name":"David J Giraudy","title":"Managing Director",
            "company":"Giraudy Capital","phone":"+1 (305) 555-0247","email":"david@giraudycapital.com",
            "website":"https://giraudycapital.com","catchphrase":"Executed with precision."}]);
        let r = render(&block, &[], &opts());
        assert_eq!(r.rendered, vec!["business_card"]);
        assert!(r.section.contains("David J Giraudy"));
        assert!(r.section.contains("Managing Director · Giraudy Capital"));
        assert!(r.section.contains("href=\"tel:+13055550247\""));
        assert!(r
            .section
            .contains("href=\"mailto:david@giraudycapital.com\""));
        assert!(r.section.contains("Executed with precision."));
        assert!(r.script.is_empty());
    }

    #[test]
    fn the_live_hero_and_features_blocks_render_title_subtitle_cta_and_items() {
        let block = json!([
            {"type":"hero","title":"SwiftSoftware","subtitle":"Seven apps. One ecosystem.",
             "cta_url":"#","cta_text":"Explore Our Apps","gradient_angle":"135deg",
             "gradient_colors":"#1e1b4b 0%, #312e81 50%, #6366f1 100%","video_url":null,"hero_image_url":null},
            {"type":"features","items":[{"title":"FunnelSwift","description":"Lead generation."},
                                        {"title":"CoreSwift CRM","description":"Pipeline tracking."}]}]);
        let r = render(&block, &[], &opts());
        assert_eq!(r.rendered, vec!["hero", "features"]);
        assert!(r
            .section
            .contains("linear-gradient(135deg, #1e1b4b 0%, #312e81 50%, #6366f1 100%)"));
        assert!(r.section.contains("Explore Our Apps"));
        assert!(r.section.contains("href=\"#\""));
        assert!(r.section.contains("FunnelSwift"));
        assert!(r.section.contains("Pipeline tracking."));
    }

    #[test]
    fn a_css_injection_attempt_in_the_gradient_is_dropped() {
        let block = json!([{"type":"hero","title":"x",
            "gradient_colors":"red);}</style><script>alert(1)</script>","gradient_angle":"135deg"}]);
        let r = render(&block, &[], &opts());
        assert!(!r.section.contains("script"));
        assert!(!r.section.contains("</style>"));
        assert!(!r.section.contains("linear-gradient(135deg,"));
    }

    #[test]
    fn a_javascript_url_never_becomes_a_link() {
        let block = json!([{"type":"buttons","items":[{"label":"Click","url":"javascript:alert(1)"},
            {"label":"Real","url":"https://example.com"}]}]);
        let r = render(&block, &[], &opts());
        assert!(!r.section.contains("javascript:"));
        assert!(r.section.contains("https://example.com"));
        assert!(r.section.contains("Real"));
    }

    #[test]
    fn stored_text_is_html_escaped() {
        let block =
            json!([{"type":"hero","title":"<img src=x onerror=alert(1)>","subtitle":"a & b"}]);
        let r = render(&block, &[], &opts());
        assert!(!r.section.contains("<img src=x"));
        assert!(r.section.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(r.section.contains("a &amp; b"));
    }

    #[test]
    fn kinetic_buttons_render_and_a_lead_form_button_submits_the_cards_form() {
        let btns = vec![
            CardButton {
                label: "Book a Call".into(),
                url: "https://cal.example.com".into(),
                action_type: "url".into(),
            },
            CardButton {
                label: "Get In Touch".into(),
                url: "".into(),
                action_type: "lead_form".into(),
            },
            CardButton {
                label: "Text Us".into(),
                url: "+13055550100".into(),
                action_type: "sms".into(),
            },
        ];
        let with_form = render(
            &json!([{"type":"lead_form","button_text":"Send"}]),
            &btns,
            &opts(),
        );
        assert!(with_form.rendered.contains(&"kinetic_buttons".to_string()));
        assert!(with_form.section.contains("https://cal.example.com"));
        assert!(with_form.section.contains("form=\"kc-lead-form-1\""));
        assert!(with_form.section.contains("href=\"sms:+13055550100\""));
        // Without a form the lead_form button falls back to its destination (empty here) and is dropped.
        let no_form = render(&json!([]), &btns, &opts());
        assert_eq!(no_form.rendered, vec!["kinetic_buttons"]);
        assert!(!no_form.section.contains("Get In Touch"));
        assert!(no_form.section.contains("Book a Call"));
    }

    #[test]
    fn a_buttons_block_that_carries_items_instead_of_buttons_still_renders() {
        // The guide's "Buttons" block and the wireframe vocabulary both spell the row list `items`.
        let block = json!([{"type":"buttons","items":[{"label":"Book a Call","url":"https://cal.example.com"}]},
                           {"type":"social","items":[{"platform":"linkedin","url":"https://linkedin.com/in/x"}]}]);
        let r = render(&block, &[], &opts());
        assert_eq!(r.rendered, vec!["buttons", "social"]);
        assert!(r.section.contains("href=\"https://cal.example.com\""));
        assert!(r.section.contains("href=\"https://linkedin.com/in/x\""));
    }

    #[test]
    fn templates_json_bio_link_mini_funnel_and_thank_you_render() {
        let block = json!([
            {"type":"bio_link","bio":"Founder & CEO.",
             "social_links":[{"platform":"twitter","url":"https://twitter.com/founder"}]},
            {"type":"mini_funnel","title":"The Playbook","subtitle":"47 strategies",
             "cta_text":"Get it","cta_url":"#"},
            {"type":"thank_you","headline":"You're In!","message":"Check your inbox.",
             "next_step_text":"While You Wait","next_step_body":"Follow us.",
             "secondary_cta_text":"Join","secondary_cta_url":"#",
             "social_links":[{"platform":"instagram","url":"#"}]}]);
        let r = render(&block, &[], &opts());
        assert_eq!(r.rendered, vec!["bio_link", "mini_funnel", "thank_you"]);
        assert!(r.section.contains("Founder &amp; CEO."));
        assert!(r.section.contains("twitter"));
        assert!(r.section.contains("The Playbook"));
        assert!(r.section.contains("You&#39;re In!"));
        assert!(r.section.contains("While You Wait"));
        assert!(r.script.is_empty());
    }

    #[test]
    fn the_form_script_only_ships_when_a_form_rendered_and_shows_the_handlers_answer() {
        let r = render(
            &json!([{"type":"hero","title":"x","cta_text":"a","cta_url":"#"}]),
            &[],
            &opts(),
        );
        assert!(r.script.is_empty());
        // The block CSS ships whenever a block rendered (the markup uses those classes); only the
        // SUBMITTER is conditional on a form existing.
        assert!(r.css.contains(".kblocks{"));
        let f = render(&json!([{"type":"lead_form"}]), &[], &opts());
        assert!(f.script.contains("s.status===201") || f.script.contains("r.status===201"));
        assert!(f.script.contains("j.error"));
        assert!(!f.css.is_empty());
        assert!(f.css.starts_with(".kblocks{"));
        assert!(f.css.ends_with('\n'));
    }

    /// kanban t_567b4c37: a FIRST-PARTY legacy lead form carries the Turnstile widget INSIDE the
    /// form (so its hidden `cf-turnstile-response` input posts with it) and the card script sends
    /// that value as `turnstile_token`. A card rendered with no widget (custom domain) has neither.
    #[test]
    fn a_first_party_lead_form_carries_the_turnstile_widget_inside_the_form() {
        let widget = "<div class=\"cf-turnstile\" data-sitekey=\"test-key\"></div>\n<script src=\"https://challenges.cloudflare.com/turnstile/v0/api.js\" async defer></script>\n";
        let mut o = opts();
        o.turnstile_widget = widget;
        let r = render(&json!([{"type":"lead_form"}]), &[], &o);
        let form_pos = r.section.find("<form").expect("a form renders");
        let widget_pos = r
            .section
            .find("cf-turnstile")
            .expect("widget div is present");
        let btn_pos = r.section.find("type=\"submit\"").expect("submit button");
        assert!(
            form_pos < widget_pos && widget_pos < btn_pos,
            "widget must sit INSIDE the form, before the submit button: {}",
            r.section
        );
        assert!(
            r.section.contains("data-sitekey=\"test-key\""),
            "{}",
            r.section
        );
        assert!(
            r.section
                .contains("https://challenges.cloudflare.com/turnstile/v0/api.js"),
            "widget script present: {}",
            r.section
        );
        assert!(r.script.contains("cf-turnstile-response"), "{}", r.script);
        assert!(r.script.contains("turnstile_token"), "{}", r.script);
        // No widget passed (custom domain / no sitekey): no widget markup, no widget script.
        let plain = render(&json!([{"type":"lead_form"}]), &[], &opts());
        assert!(!plain.section.contains("cf-turnstile"), "{}", plain.section);
        assert!(!plain.section.contains("challenges.cloudflare.com"));
    }
}

#[cfg(test)]
mod t114_social_row_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_cards_own_social_columns_render_as_the_pages_socials_row() {
        let items = vec![
            json!({"platform":"LinkedIn","url":"https://linkedin.com/in/x"}),
            json!({"platform":"X","url":"https://x.com/x"}),
        ];
        let html = social_links_row(&items);
        assert!(html.starts_with("<div class=\"socials\">"), "{html}");
        assert_eq!(html.matches("class=\"s-icon\"").count(), 2, "{html}");
        assert!(html.contains("https://linkedin.com/in/x"), "{html}");
    }

    #[test]
    fn a_social_value_that_must_not_become_a_link_is_dropped_not_rendered() {
        let items = vec![
            json!({"platform":"Bad","url":"javascript:alert(1)"}),
            json!({"platform":"Data","url":"data:text/html,<script>x</script>"}),
        ];
        assert_eq!(social_links_row(&items), "");
    }

    #[test]
    fn a_blank_or_unlabelled_social_entry_produces_nothing() {
        let items = vec![
            json!({"platform":"LinkedIn","url":"   "}),
            json!({"url":"https://x.com/x"}),
            json!({"platform":"X"}),
        ];
        assert_eq!(social_links_row(&items), "");
    }

    #[test]
    fn no_social_columns_is_the_empty_string_so_the_page_is_unchanged() {
        assert_eq!(social_links_row(&[]), "");
    }

    #[test]
    fn a_social_label_is_html_escaped() {
        let items =
            vec![json!({"platform":"<img src=x onerror=alert(1)>","url":"https://x.com/x"})];
        let html = social_links_row(&items);
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("&lt;img"), "{html}");
    }
}

#[cfg(test)]
mod t_fc4d9e05_link_blocks_render {
    use super::*;
    use serde_json::json;

    fn opts<'a>() -> BlockOptions<'a> {
        BlockOptions {
            accent: "#8b5cf6",
            bg: "#0a0a0b",
            text: "#ffffff",
            lead_action: "/k/probe/lead",
            vcard_href: "/k/probe/vcard",
            business_card: false,
            card_name: "",
            card_avatar: "",
            company: "",
            turnstile_widget: "",
            calendar_url: "",
        }
    }

    /// The four link-list types the theme catalogue advertises (all `items:[{label,url}]`) —
    /// measured 2026-11-28: every one rendered ZERO markup on the public card.
    #[test]
    fn every_advertised_link_list_type_renders_every_row() {
        for ty in [
            "link_list",
            "stacked_links",
            "featured_links",
            "project_links",
            "action_stack",
        ] {
            let blocks = json!([{
                "type": ty,
                "items": [
                    {"label": "Palm Bay", "icon": "🌴", "url": "https://palmbaypulse.com"},
                    {"label": "Palm Coast", "url": "palmcoastinsider.com"}
                ]
            }]);
            let r = render(&blocks, &[], &opts());
            assert_eq!(r.rendered, vec![ty.to_string()], "{ty} rendered nothing");
            assert!(
                r.section.contains(">Palm Bay</span>"),
                "{ty}: {}",
                r.section
            );
            assert!(
                r.section.contains("href=\"https://palmbaypulse.com\""),
                "{ty}: {}",
                r.section
            );
            // A bare host typed into the URL box is a link, not a silently dropped row.
            assert!(
                r.section.contains("href=\"https://palmcoastinsider.com\""),
                "{ty}: {}",
                r.section
            );
            assert_eq!(
                r.section.matches("class=\"kbtn kbtn-block klink\"").count(),
                1,
                "{ty}: the first link is filled"
            );
            assert_eq!(
                r.section.matches("klink kbtn-ghost").count(),
                1,
                "{ty}: the rest are secondary"
            );
        }
    }

    #[test]
    fn a_link_row_with_no_url_is_skipped_not_rendered_as_a_dead_link() {
        let blocks = json!([{"type":"link_list","items":[
            {"label":"Real","url":"https://example.com"},
            {"label":"No URL"},
            {"url":"https://example.com/unlabelled"}
        ]}]);
        let r = render(&blocks, &[], &opts());
        assert_eq!(r.section.matches("klink-label").count(), 1, "{}", r.section);
        assert!(r.section.contains(">Real<"), "{}", r.section);
    }

    #[test]
    fn the_three_blocks_on_the_live_card_render_their_own_words() {
        let blocks = json!([
            {"type":"avatar","style":"circle_glow","catchphrase":"David J Giraudy"},
            {"type":"title_block","headline":"David J Giraudy","subtitle":"Account Manager — ZaarHub"},
            {"type":"glass_bio","content":"I look after the city newsletters."}
        ]);
        let r = render(&blocks, &[], &opts());
        assert_eq!(r.rendered, vec!["avatar", "title_block", "glass_bio"]);
        assert!(r.section.contains("kavatar-mono"), "{}", r.section);
        assert!(r.section.contains("David J Giraudy"), "{}", r.section);
        assert!(r.section.contains("Account Manager"), "{}", r.section);
        assert!(r.section.contains("city newsletters"), "{}", r.section);
    }

    #[test]
    fn renders_type_agrees_with_the_renderer_for_every_type_it_names() {
        for ty in [
            "hero",
            "link",
            "link_list",
            "stacked_links",
            "avatar",
            "title_block",
            "glass_bio",
        ] {
            assert!(renders_type(ty), "{ty}");
        }
        assert!(renders_type("stat_row"), "stat_row renders now");
        assert!(renders_type("action_grid_2x2"));
        assert!(renders_type("social_strip"));
        assert!(renders_type("pricing_table"));
        assert!(renders_type("progress_bar"));
        // A decorative type nobody ships a renderer for stays honestly unrendered.
        assert!(!renders_type("concert_header"));
    }

    #[test]
    fn a_bare_host_is_promoted_but_a_dangerous_scheme_is_still_refused() {
        assert_eq!(
            safe_url("zaarhub.com").as_deref(),
            Some("https://zaarhub.com")
        );
        assert_eq!(
            safe_url(" c.swiftsoftware.net/k/david ").as_deref(),
            Some("https://c.swiftsoftware.net/k/david")
        );
        assert_eq!(safe_url("javascript:alert(1)"), None);
        assert_eq!(safe_url("data:text/html,x"), None);
        assert_eq!(safe_url("not a url"), None);
        assert_eq!(
            safe_url("https://ok.example/x"),
            Some("https://ok.example/x".into())
        );
    }
    // ── the drift guard ────────────────────────────────────────────────────────────────────────
    // The defect this module was fixed for was a VOCABULARY drift: the console and the theme
    // catalogue offered block types the public renderer silently dropped. These two tests read the
    // served console source and fail the build if that ever becomes possible again.
    const SPA: &str = include_str!(concat!(env!("OUT_DIR"), "/console_aggregated.txt"));

    fn spa_block_type_ids() -> Vec<String> {
        const DECL: &str = "var MC_BLOCK_TYPES=[";
        let start = SPA
            .find(DECL)
            .expect("the console must declare MC_BLOCK_TYPES")
            + DECL.len();
        let end = SPA[start..]
            .find("];")
            .expect("MC_BLOCK_TYPES must close with ];")
            + start;
        let mut rest = &SPA[start..end];
        let mut ids = Vec::new();
        while let Some(pos) = rest.find("[\"") {
            rest = &rest[pos + 2..];
            match rest.find('"') {
                Some(close) => {
                    ids.push(rest[..close].to_string());
                    rest = &rest[close + 1..];
                }
                None => break,
            }
        }
        ids
    }

    fn spa_alias_targets() -> Vec<String> {
        const DECL: &str = "var MC_ALIAS={";
        let start = SPA.find(DECL).expect("the console must declare MC_ALIAS") + DECL.len();
        let end = SPA[start..]
            .find("};")
            .expect("MC_ALIAS must close with };")
            + start;
        let mut out = Vec::new();
        for part in SPA[start..end].split(',') {
            if let Some((_, v)) = part.split_once(':') {
                let v = v.trim().trim_matches('"');
                if !v.is_empty() {
                    out.push(v.to_string());
                }
            }
        }
        out
    }

    #[test]
    fn every_block_type_the_console_offers_has_a_renderer() {
        let ids = spa_block_type_ids();
        assert!(ids.len() >= 13, "parsed only {:?}", ids);
        for id in &ids {
            assert!(
                renders_type(id),
                "the console offers block type '{id}' but card_blocks cannot draw it"
            );
        }
    }

    #[test]
    fn every_console_alias_points_at_a_type_that_renders() {
        for target in spa_alias_targets() {
            assert!(
                renders_type(&target),
                "a console alias points at '{target}', which the public renderer cannot draw"
            );
        }
    }

    #[test]
    fn every_shipped_catalogue_block_type_has_a_renderer() {
        // The 54-template library lives in `theme_endpoint.rs`'s `list_templates` `json!` array.
        // Every layout block there is spelled `{"type":"…"}` (the template's own `"type": …` has a
        // space after the colon, so it does not collide). Fail the build the moment a template
        // ships a block the public renderer cannot draw.
        const CAT: &str = include_str!("handlers/theme_endpoint.rs");
        let mut types = Vec::new();
        let mut rest = CAT;
        while let Some(pos) = rest.find("{\"type\":\"") {
            rest = &rest[pos + 9..];
            let Some(close) = rest.find('"') else { break };
            let ty = &rest[..close];
            if !ty.is_empty() && !types.contains(&ty.to_string()) {
                types.push(ty.to_string());
            }
            rest = &rest[close + 1..];
        }
        assert!(
            types.len() >= 90,
            "parsed only {} block types from the catalogue: {:?}",
            types.len(),
            types
        );
        for ty in &types {
            assert!(
                renders_type(ty),
                "a shipped template block '{ty}' has no renderer"
            );
        }
    }

    #[test]
    fn a_full_template_lays_out_block_for_block() {
        // `biz_executive` is the card that failed before this fix: its `action_grid_2x2` and
        // `social_strip` rendered nothing. Every one of its five blocks must now produce markup in
        // the same order, and the new layout families must ship their CSS.
        let blocks = json!([
            {"type":"avatar","style":"circle_glow","size":"large","catchphrase":"Executive Profile"},
            {"type":"title_block","headline":"CEO & Founder","subtitle":"@ SwiftSoftware"},
            {"type":"action_grid_2x2","items":[
                {"icon":"📞","label":"Direct Line","action":"tel:"},
                {"icon":"📅","label":"Schedule","action":"cal:"},
                {"icon":"📧","label":"InMail","action":"mailto:"},
                {"icon":"💼","label":"Portfolio","action":"link:"}
            ]},
            {"type":"glass_bio","content":"Building the next generation of multi-tenant SaaS platforms."},
            {"type":"social_strip","platforms":["linkedin","twitter"]}
        ]);
        let r = render(&blocks, &[], &opts());
        assert_eq!(
            r.rendered,
            vec![
                "avatar",
                "title_block",
                "action_grid_2x2",
                "glass_bio",
                "social_strip"
            ],
            "section: {}",
            r.section
        );
        assert!(r.section.contains("Direct Line"), "{}", r.section);
        assert!(r.section.contains("linkedin"), "{}", r.section);
        assert!(
            r.section.contains("Building the next generation"),
            "{}",
            r.section
        );
        assert!(r.css.contains(".kactiongrid"), "{}", r.css);
        assert!(r.css.contains(".kchips"), "{}", r.css);
    }
}

#[cfg(test)]
mod share_image_tests {
    use super::share_image;
    use serde_json::json;

    #[test]
    fn the_first_real_picture_wins() {
        let blocks = json!([
            {"type": "title_block", "headline": "Hello"},
            {"type": "link", "url": "https://example.com", "text": "Not a photo"},
            {"type": "image", "image_url": "/api/v1/public/block-image/abc", "alt_text": "Me"},
            {"type": "image", "image_url": "/api/v1/public/block-image/def", "alt_text": "Later"}
        ]);
        assert_eq!(
            share_image(&blocks).as_deref(),
            Some("/api/v1/public/block-image/abc")
        );
    }

    #[test]
    fn a_hero_photo_and_an_avatar_block_count() {
        let hero = json!([{"type": "hero", "title": "Hi", "hero_image_url": "https://cdn.example.com/hero.jpg"}]);
        assert_eq!(
            share_image(&hero).as_deref(),
            Some("https://cdn.example.com/hero.jpg")
        );
        let av = json!([{"type": "avatar", "image_url": "/api/v1/public/block-image/av1"}]);
        assert_eq!(
            share_image(&av).as_deref(),
            Some("/api/v1/public/block-image/av1")
        );
    }

    #[test]
    fn a_qr_block_is_never_the_page_photo() {
        let blocks = json!([
            {"type": "qr", "image_url": "/api/v1/public/block-image/qr1"},
            {"type": "image", "image_url": "/api/v1/public/block-image/real", "alt_text": "Real"}
        ]);
        assert_eq!(
            share_image(&blocks).as_deref(),
            Some("/api/v1/public/block-image/real")
        );
    }

    #[test]
    fn an_unsafe_url_is_skipped_and_a_card_with_no_picture_is_none() {
        let blocks = json!([
            {"type": "image", "image_url": "javascript:alert(1)", "alt_text": "x"}
        ]);
        assert_eq!(share_image(&blocks), None);
        assert_eq!(share_image(&json!([])), None);
        assert_eq!(
            share_image(&json!([{"type": "bio_link", "link": "x"}])),
            None
        );
    }
}

#[cfg(test)]
mod t_f354491d_calendar_link {
    use super::*;
    use serde_json::json;

    fn opts_with<'a>(calendar_url: &'a str) -> BlockOptions<'a> {
        BlockOptions {
            accent: "#8b5cf6",
            bg: "#0a0a0b",
            text: "#ffffff",
            lead_action: "/k/x/lead",
            vcard_href: "",
            business_card: false,
            card_name: "",
            card_avatar: "",
            company: "",
            turnstile_widget: "",
            calendar_url,
        }
    }

    const BOOKING: &str = "https://booking.coreswiftcrm.com/book/discovery-call?w=swiftsoftware";

    #[test]
    fn a_calendar_link_with_its_own_url_is_a_real_link_not_a_dead_button() {
        let b = json!({"type":"calendar_link","url":"https://cal.com/jane"});
        let html = calendar_link_html(&b, &opts_with("")).expect("must render");
        assert!(
            html.contains(
                "<a class=\"kbtn kbtn-block\" href=\"https://cal.com/jane\" rel=\"noopener\">"
            ),
            "{html}"
        );
        // ONE calendar action — no "Add to <platform>" wording any more (David, 2027-01-01).
        assert!(html.contains("📅 Book a time"), "{html}");
        assert!(!html.contains("Add to"), "{html}");
        assert!(!html.contains("<button"), "{html}");
    }

    #[test]
    fn the_blocks_own_url_wins_over_the_coreswift_booking_page() {
        let b = json!({"type":"calendar_link","url":"https://cal.com/jane"});
        let html = calendar_link_html(&b, &opts_with(BOOKING)).unwrap();
        assert!(html.contains("href=\"https://cal.com/jane\""), "{html}");
        assert!(!html.contains("booking.coreswiftcrm.com"), "{html}");
    }

    #[test]
    fn href_and_link_keys_work_and_a_bare_host_is_promoted() {
        for key in ["href", "link", "url"] {
            let b = json!({"type":"calendar_link","platform":"calendar", key: "cal.com/jane"});
            let html = calendar_link_html(&b, &opts_with("")).expect("must render");
            assert!(
                html.contains("href=\"https://cal.com/jane\""),
                "{key}: {html}"
            );
        }
    }

    #[test]
    fn with_no_url_of_its_own_the_button_opens_the_coreswift_booking_page() {
        for b in [
            json!({"type":"calendar_link"}),
            json!({"type":"calendar_link","label":""}),
            json!({"type":"calendar_link","url":"   "}),
            // A stored third-party platform name is ignored — no "Add to Google", one action.
            json!({"type":"calendar_link","platform":"google"}),
        ] {
            let html = calendar_link_html(&b, &opts_with(BOOKING)).expect("must render");
            assert!(
                html.contains(&format!("href=\"{BOOKING}\" rel=\"noopener\"")),
                "{html}"
            );
            assert!(html.contains("📅 Book a time"), "{html}");
            assert!(!html.contains("Google"), "{html}");
            assert!(!html.contains("Add to"), "{html}");
        }
    }

    #[test]
    fn a_calendar_link_with_no_url_and_no_coreswift_page_draws_nothing() {
        assert_eq!(
            calendar_link_html(&json!({"type":"calendar_link"}), &opts_with("")),
            None
        );
        assert_eq!(
            calendar_link_html(&json!({"type":"calendar_link","url":"   "}), &opts_with("")),
            None
        );
        assert_eq!(
            calendar_link_html(
                &json!({"type":"calendar_link","url":"javascript:alert(1)"}),
                &opts_with("")
            ),
            None
        );
        // A refused explicit URL draws nothing even when a CoreSwift page exists — never a swap.
        assert_eq!(
            calendar_link_html(
                &json!({"type":"calendar_link","url":"javascript:alert(1)"}),
                &opts_with(BOOKING)
            ),
            None
        );
        // And through the whole renderer: the page carries no dead button.
        let r = render(
            &json!([{"type":"calendar_link","label":"Google"}]),
            &[],
            &opts_with(""),
        );
        assert!(r.section.is_empty(), "{}", r.section);
        assert!(!r.rendered.contains(&"calendar_link".to_string()));

        // With the workspace's CoreSwift booking page, the same block renders the real link.
        let r2 = render(&json!([{"type":"calendar_link"}]), &[], &opts_with(BOOKING));
        assert!(
            r2.section.contains(&format!("href=\"{BOOKING}\"")),
            "{}",
            r2.section
        );
        assert!(r2.rendered.contains(&"calendar_link".to_string()));
    }

    #[test]
    fn the_owner_can_type_the_button_text_and_a_hostile_label_is_escaped() {
        let html = calendar_link_html(
            &json!({"type":"calendar_link","button_text":"Pick a slot"}),
            &opts_with(BOOKING),
        )
        .unwrap();
        assert!(html.contains("📅 Pick a slot"), "{html}");
        let esc = calendar_link_html(
            &json!({"url":"https://cal.com/jane","label":"<img src=x onerror=alert(1)>"}),
            &opts_with(""),
        )
        .unwrap();
        assert!(!esc.contains("<img"), "{esc}");
        assert!(esc.contains("&lt;img"), "{esc}");
    }

    #[test]
    fn only_a_block_without_its_own_link_asks_for_the_coreswift_page() {
        // No calendar_link block at all → no resolver call.
        assert!(core_calendar_needed(&json!([{"type":"hero","title":"Hi"}])).is_none());
        // Every calendar_link block already has a link → no resolver call.
        assert!(
            core_calendar_needed(&json!([{"type":"calendar_link","url":"https://cal.com/x"}]))
                .is_none()
        );
        // A block with no link → resolver needed, no calendar named.
        assert_eq!(
            core_calendar_needed(&json!([{"type":"hero"},{"type":"calendar_link"}])),
            Some(None)
        );
        // Blank url counts as no link; the hint names the calendar when the block carries one.
        assert_eq!(
            core_calendar_needed(
                &json!([{"type":"calendar_link","url":"  ","calendar_id":"discovery-call"}])
            ),
            Some(Some("discovery-call".to_string()))
        );
        assert_eq!(
            core_calendar_needed(&json!([{"type":"calendar_link","calendar":"demo"}])),
            Some(Some("demo".to_string()))
        );
    }
}
