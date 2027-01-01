//! The routes. Mount with `.merge(kinetic_cards::http::router(kc))`.
//!
//! | Method | Path                                   | What it does                                        |
//! |--------|----------------------------------------|-----------------------------------------------------|
//! | GET    | `{public}/{slug}`                      | the card page (`?sent=1` thank-you, `?embed=1` pop-up) |
//! | GET    | `{public}/{slug}/contact.vcf`          | Save contact                                         |
//! | GET    | `{public}/{slug}/event.ics`            | Add to calendar (cards with an event block)          |
//! | GET    | `{public}/{slug}/qr.svg`               | QR code of the card's address (print it for the door) |
//! | POST   | `{public}/{slug}/lead`                 | the lead form (form-encoded; JSON reply if asked)    |
//! | GET    | `{assets}/kinetic.css`, `kinetic.js`   | shared stylesheet (all 8 themes) and script          |
//! | GET    | `{api}/catalog`                        | types, templates, slots, limits, themes (for agents) |
//! | POST   | `{api}/validate`                       | check content without saving                         |
//! | POST   | `{api}/preview`                        | render posted content to HTML (editor preview)       |
//! | PUT    | `{api}/cards/{id}/content`             | validate and save (owner only)                       |
//! | POST   | `{api}/picker`                         | editor "+ Add": the four groups, what fits this card |
//! | POST   | `{api}/picker/apply`                   | add one picked item to posted content, checked       |
//! | POST   | `{api}/picker/remove`                  | the editor's ×: remove one row or section, checked   |
//! | GET    | `{api}/integrations/incentiveswift`    | editor: connected? + campaign dropdown, or the connect links |
//! | GET    | `{assets}/kinetic-editor.js`, `.css`   | the editor's section list (reorder, add, remove)     |
//! | GET    | `{assets}/kinetic-preview.js`, `.wasm` | instant live preview (this crate in WebAssembly)     |
//!
//! Default bases: public `/k`, assets `/k/_kc`, api `/api/kinetic`. Mount the public routes a
//! second time under `/c`, `/b` and `/m` if those prefixes are live (see INSTALL.md).

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use serde_json::json;

use crate::axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post, put},
    Form, Json, Router,
};
use crate::catalog::{self, CardType};
use crate::model::{BlockKind, CardContent};
use crate::render::{self, Assets, RenderOptions};
use crate::theme::ThemeId;
use crate::model::Block;
use crate::render::{BookingView, LinkedCard};
use crate::validate::{self, limits, CardSummary, Ctx};
use crate::vcard;

/// A card as the host stores it.
#[derive(Debug, Clone)]
pub struct StoredCard {
    pub id: String,
    pub slug: String,
    pub content: CardContent,
    /// Free plans show "Powered by FunnelSwift · Claim your own ...".
    pub show_powered_by: bool,
}

/// The signed-in person (or API key / agent) saving a card.
#[derive(Debug, Clone)]
pub struct Editor {
    pub user_id: String,
    pub premium_themes: bool,
    /// Calling code for numbers typed without `+`. "1" for the US.
    pub calling_code: String,
}

#[derive(Debug, Clone, Default)]
pub struct Lead {
    pub name: Option<String>,
    pub email: Option<String>,
    /// E.164.
    pub phone: Option<String>,
    pub message: Option<String>,
    pub company: Option<String>,
    /// RSVP head count, including the person.
    pub guests: Option<u8>,
    /// "What are you pitching?"
    pub topic: Option<String>,
    /// Deck or website (checked to be a web link).
    pub link: Option<String>,
    /// Review request: the stars picked (1 to 5).
    pub rating: Option<u8>,
    pub consent: bool,
    /// The consent line the person ticked, exactly as shown (keep it with the lead).
    pub consent_text: Option<String>,
    /// The UTM tags the visitor arrived with (from the card's link or QR code).
    pub utm: crate::model::Utm,
}

/// A picture the owner uploaded in the editor, already cropped there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageKind {
    /// Round photo (square crop).
    Avatar,
    Logo,
    /// Wide band at the top. Hidden when there's none.
    Cover,
    /// Link preview picture (1200 x 630).
    Share,
}

/// One IncentiveSwift campaign of the account, as the Integration Center lists it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct IncentiveCampaign {
    pub id: String,
    /// What the owner sees in the dropdown.
    pub name: String,
    /// The campaign's public claim page (IncentiveSwift's own, mobile ready).
    pub url: String,
}

/// IncentiveSwift's state in FunnelSwift's Integration Center for one account.
#[derive(Debug, Clone, PartialEq)]
pub enum IncentiveStatus {
    NotConnected,
    Connected(Vec<IncentiveCampaign>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CheckInResult {
    /// Found their RSVP and marked it attended.
    CheckedIn { name: Option<String>, guests: Option<u8> },
    /// No RSVP, checked in as a walk-in (only when the card allows walk-ins).
    WalkIn,
    /// No RSVP and walk-ins aren't allowed.
    NotFound,
}

/// Implement once in FunnelSwift with its own DB pool and session code.
pub trait KineticHost: Clone + Send + Sync + 'static {
    fn card_by_slug(&self, slug: &str) -> impl Future<Output = Option<StoredCard>> + Send;
    /// Who is calling the editor API (session cookie, API key or agent token). `None` = 401.
    fn editor(&self, headers: &HeaderMap) -> impl Future<Output = Option<Editor>> + Send;
    /// The card, only if this editor may change it. `None` = 404 (don't reveal other cards).
    fn card_for_editor(&self, editor: &Editor, card_id: &str) -> impl Future<Output = Option<StoredCard>> + Send;
    /// Save the content. Also store `links_to` (the card ids this card opens) next to it:
    /// `account_cards` hands it back so the loop check can follow links between cards.
    fn save_content(&self, editor: &Editor, card_id: &str, content: &CardContent, links_to: &[String]) -> impl Future<Output = Result<(), String>> + Send;
    /// Every card in the editor's account (id, slug, name, links_to). Used to check links
    /// between cards: same account only, no loops.
    fn account_cards(&self, editor: &Editor) -> impl Future<Output = Vec<CardSummary>> + Send;
    /// Slugs for the given card ids, only for cards in the same account as `card`. Anything
    /// else must be left out (that's what keeps links inside one account).
    fn linked_slugs(&self, card: &StoredCard, ids: &[String]) -> impl Future<Output = Vec<(String, String)>> + Send;
    fn save_lead(&self, card: &StoredCard, lead: Lead) -> impl Future<Output = Result<(), String>> + Send;
    /// IncentiveSwift, read from the Integration Center for the editor's account: drives the
    /// campaign dropdown and the "Connect IncentiveSwift first" message. Default: not connected.
    fn incentive_for_editor(&self, _editor: &Editor) -> impl Future<Output = IncentiveStatus> + Send {
        async { IncentiveStatus::NotConnected }
    }
    /// The same, for the account that owns `card` (used when the card is viewed, to link the
    /// Claim reward button to the campaign page). Cache it; it's called on every view of a
    /// card with a reward.
    fn incentive_for_card(&self, _card: &StoredCard) -> impl Future<Output = IncentiveStatus> + Send {
        async { IncentiveStatus::NotConnected }
    }
    /// Event check-in: find this person's RSVP on `rsvp_card_id` (same account as `card`) by
    /// email or phone and mark it attended. Walk-ins only when `allow_walk_in`.
    fn check_in(&self, _card: &StoredCard, _rsvp_card_id: &str, _lead: &Lead, _allow_walk_in: bool) -> impl Future<Output = Result<CheckInResult, String>> + Send {
        async { Err("Check-in isn't connected yet. Please see the host at the door.".to_string()) }
    }
    /// Book a call: the CoreSwift booking page for this calendar and its next open times.
    /// `None` hides the booking block (the main button then hides too if it has no link).
    fn booking(&self, _card: &StoredCard, _calendar_id: &str) -> impl Future<Output = Option<BookingView>> + Send {
        async { None }
    }
    /// The account's Privacy Policy and Terms text for this card's account (one set per
    /// account, edited once in settings). `Some` makes the footer open them as pop-ups; empty
    /// fields use the default text. `None` keeps the plain links to `privacy_url`/`terms_url`.
    fn legal_texts(&self, _card: &StoredCard) -> impl Future<Output = Option<crate::legal::LegalTexts>> + Send {
        async { None }
    }
    /// The same texts for the editor's Legal settings, and saving them.
    fn account_legal(&self, _editor: &Editor) -> impl Future<Output = crate::legal::LegalTexts> + Send {
        async { crate::legal::LegalTexts::default() }
    }
    fn save_account_legal(&self, _editor: &Editor, _texts: &crate::legal::LegalTexts) -> impl Future<Output = Result<(), String>> + Send {
        async { Err("Legal text settings aren't set up yet.".to_string()) }
    }
    /// The account's brand palette (2-3 hex colours, saved once in the editor's Colours panel).
    fn brand_palette(&self, _editor: &Editor) -> impl Future<Output = Option<Vec<String>>> + Send {
        async { None }
    }
    /// The same palette for a live card (look it up by the card's account).
    fn brand_palette_for_card(&self, _card: &StoredCard) -> impl Future<Output = Option<Vec<String>>> + Send {
        async { None }
    }
    /// Save the palette (already cleaned: 0, 2 or 3 `#rrggbb` values; empty = remove it).
    fn save_brand_palette(&self, _editor: &Editor, _palette: &[String]) -> impl Future<Output = Result<(), String>> + Send {
        async { Err("Brand palette isn't set up yet.".to_string()) }
    }
    /// A visit, with the UTM tags it came with (empty when none). For the analytics home.
    fn card_visited(&self, _card: &StoredCard, _utm: &crate::model::Utm) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// One tap on a button or row: `key` is `buttons.primary`, `buttons.0`, `contacts.2`,
    /// `links.0`, `socials`, `save_contact` or `claim` (the editor's entry keys).
    fn card_tapped(&self, _card: &StoredCard, _key: &str) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Tap counts per key, for the editor's badges and the analytics home.
    fn tap_counts(&self, _editor: &Editor, _card_id: &str) -> impl Future<Output = HashMap<String, u64>> + Send {
        async { HashMap::new() }
    }
    /// Autosaved draft (not live). Store it next to the live content (`content_draft`).
    fn load_draft(&self, _editor: &Editor, _card_id: &str) -> impl Future<Output = Option<CardContent>> + Send {
        async { None }
    }
    fn save_draft(&self, _editor: &Editor, _card_id: &str, _draft: &CardContent) -> impl Future<Output = Result<(), String>> + Send {
        async { Err("Drafts aren't set up yet.".to_string()) }
    }
    /// After Publish copied the draft to the live card: clear the draft.
    fn draft_published(&self, _editor: &Editor, _card_id: &str) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Custom link name. Return `Err("That link name is taken.")` when another card has it.
    fn set_slug(&self, _editor: &Editor, _card_id: &str, _slug: &str) -> impl Future<Output = Result<(), String>> + Send {
        async { Err("Changing the link name isn't set up yet.".to_string()) }
    }
    /// Duplicate card: a new card in the same account with this content and slug (draft or live,
    /// as the app prefers). Return the new card.
    fn duplicate_card(&self, _editor: &Editor, _from: &StoredCard, _slug: &str) -> impl Future<Output = Result<StoredCard, String>> + Send {
        async { Err("Duplicating isn't set up yet.".to_string()) }
    }
    /// Store an uploaded picture (already cropped in the editor; JPEG, PNG or WebP, checked here)
    /// and return its https address.
    fn store_image(&self, _editor: &Editor, _card_id: &str, _kind: ImageKind, _mime: &str, _bytes: Vec<u8>) -> impl Future<Output = Result<String, String>> + Send {
        async { Err("Photo upload isn't set up yet.".to_string()) }
    }
    /// Optional: page view counter.
    fn card_viewed(&self, _card: &StoredCard, _headers: &HeaderMap) -> impl Future<Output = ()> + Send {
        async {}
    }
    /// Optional: trusted head HTML (analytics) for a card.
    fn extra_head_html(&self, _card: &StoredCard) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub public_base: String,
    pub assets_base: String,
    pub api_base: String,
    /// `https://funnelswift.net` (or the card's custom domain). Used for canonical links.
    pub public_origin: Option<String>,
    pub privacy_url: Option<String>,
    pub terms_url: Option<String>,
    pub claim_url: String,
    pub brand_name: String,
    pub sms_consent: String,
    /// Inline SVG per network for the round social icons (the app's own licensed icon set).
    /// Empty = short letters in each circle.
    pub social_icons: HashMap<crate::model::Network, String>,
    /// FunnelSwift's Integration Center page (where IncentiveSwift gets connected).
    pub integration_center_url: String,
    /// IncentiveSwift's free sign-up page. No prices on it from here.
    pub incentive_signup_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            public_base: "/k".into(),
            assets_base: "/k/_kc".into(),
            api_base: "/api/kinetic".into(),
            public_origin: None,
            privacy_url: Some("/privacy".into()),
            terms_url: Some("/terms".into()),
            claim_url: "/signup".into(),
            brand_name: "FunnelSwift".into(),
            sms_consent: Ctx::default().default_sms_consent,
            social_icons: HashMap::new(),
            integration_center_url: "/integrations".into(),
            incentive_signup_url: "https://incentiveswift.com/signup".into(),
        }
    }
}

struct Inner<H> {
    host: H,
    cfg: Config,
    css: String,
}

pub struct Kinetic<H> {
    inner: Arc<Inner<H>>,
}

impl<H> Clone for Kinetic<H> {
    fn clone(&self) -> Self {
        Kinetic { inner: self.inner.clone() }
    }
}

impl<H: KineticHost> Kinetic<H> {
    pub fn new(host: H, cfg: Config) -> Self {
        // Parse the catalog now, so a bad catalog stops start-up instead of a card view.
        let _ = catalog::templates();
        Kinetic { inner: Arc::new(Inner { host, cfg, css: render::stylesheet() }) }
    }

    pub fn host(&self) -> &H {
        &self.inner.host
    }

    fn linked(&self, pairs: Vec<(String, String)>) -> HashMap<String, LinkedCard> {
        let base = &self.inner.cfg.public_base;
        pairs
            .into_iter()
            .map(|(id, slug)| (id, LinkedCard { url: format!("{base}/{slug}"), embed_url: format!("{base}/{slug}?embed=1") }))
            .collect()
    }

    /// Render options for a stored card, with its links to other cards resolved.
    pub async fn options(&self, card: &StoredCard, form_sent: bool, embed: bool) -> RenderOptions {
        let ids = validate::card_refs(&card.content);
        let pairs = if ids.is_empty() { Vec::new() } else { self.inner.host.linked_slugs(card, &ids).await };
        let mut o = self.options_for(card, form_sent);
        o.cards = self.linked(pairs);
        o.embed = embed;
        o.palette = self.inner.host.brand_palette_for_card(card).await.filter(|p| p.len() >= 2);
        o.legal = self.inner.host.legal_texts(card).await;
        if let Some(cal) = card.content.blocks.iter().find_map(|b| if let Block::Booking(x) = b { Some(x.calendar_id.clone()) } else { None }) {
            o.booking = self.inner.host.booking(card, &cal).await;
        }
        let rewards = reward_ids(&card.content);
        if !rewards.is_empty() {
            if let IncentiveStatus::Connected(list) = self.inner.host.incentive_for_card(card).await {
                o.rewards = list
                    .into_iter()
                    .filter(|x| rewards.contains(&x.id) && (x.url.starts_with("https://") || x.url.starts_with("http://")))
                    .map(|x| {
                        let sep = if x.url.contains('?') { '&' } else { '?' };
                        (x.id, format!("{}{sep}src=kinetic&card={}", x.url, card.id))
                    })
                    .collect();
            }
        }
        o
    }

    pub fn options_for(&self, card: &StoredCard, form_sent: bool) -> RenderOptions {
        let c = &self.inner.cfg;
        let path = format!("{}/{}", c.public_base, card.slug);
        RenderOptions {
            assets: Assets::Linked {
                css_url: format!("{}/kinetic.css?v={}", c.assets_base, crate::LAYOUT_VERSION),
                js_url: format!("{}/kinetic.js?v={}", c.assets_base, crate::LAYOUT_VERSION),
            },
            page_url: c.public_origin.as_ref().map(|o| format!("{o}{path}")),
            vcard_url: format!("{path}/contact.vcf"),
            lead_url: format!("{path}/lead"),
            privacy_url: c.privacy_url.clone(),
            terms_url: c.terms_url.clone(),
            claim_url: card.show_powered_by.then(|| c.claim_url.clone()),
            brand_name: c.brand_name.clone(),
            extra_head_html: self.inner.host.extra_head_html(card),
            lang: "en".into(),
            form_sent,
            cards: HashMap::new(),
            ics_url: format!("{path}/event.ics"),
            embed: false,
            booking: None,
            rewards: HashMap::new(),
            notice: None,
            review_rating: None,
            social_icons: c.social_icons.clone(),
            now: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs() as i64),
            incoming_utm: Vec::new(),
            age_ok: false,
            legal: None,
            tap_url: (!card.id.is_empty()).then(|| format!("{path}/tap")),
            web_fonts: true,
            palette: None,
            og_image_fallbacks: Vec::new(),
        }
    }

    pub async fn ctx_for(&self, e: &Editor, this_card: Option<&str>) -> Ctx {
        Ctx {
            premium_themes: e.premium_themes,
            default_calling_code: e.calling_code.clone(),
            default_sms_consent: self.inner.cfg.sms_consent.clone(),
            this_card_id: this_card.map(str::to_string),
            preview: false,
            own_cards: Some(self.inner.host.account_cards(e).await),
            incentive: Some(match self.inner.host.incentive_for_editor(e).await {
                IncentiveStatus::NotConnected => validate::Incentive::NotConnected,
                IncentiveStatus::Connected(l) => validate::Incentive::Campaigns(l.into_iter().map(|x| x.id).collect()),
            }),
            palette: self.inner.host.brand_palette(e).await.filter(|p| p.len() >= 2),
        }
    }
}

/// The `utm_*` values of a query or form, cleaned (letters, digits, - _ . +; 100 characters).
pub fn utm_from(q: &HashMap<String, String>) -> Vec<(String, String)> {
    ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content"]
        .iter()
        .filter_map(|k| {
            let v: String = q.get(*k)?.trim().replace(' ', "_").chars().filter(|c| c.is_ascii_alphanumeric() || "-_.+".contains(*c)).take(100).collect();
            (!v.is_empty()).then(|| (k.to_string(), v))
        })
        .collect()
}

fn utm_struct(v: &[(String, String)]) -> crate::model::Utm {
    let g = |k: &str| v.iter().find(|(x, _)| x == k).map(|(_, y)| y.clone());
    crate::model::Utm { source: g("utm_source"), medium: g("utm_medium"), campaign: g("utm_campaign"), term: g("utm_term"), content: g("utm_content") }
}

/// Small base64 decoder (standard alphabet, padding optional), for uploads.
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for ch in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, c) in ch.iter().enumerate() {
            n |= val(*c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if ch.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if ch.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// JPEG, PNG or WebP, by the file's first bytes (not by what the browser says).
pub fn image_mime(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A custom link name: 3 to 40 of a-z, 0-9 and dashes, not starting or ending with a dash.
pub fn slug_ok(s: &str) -> Result<(), &'static str> {
    const RESERVED: [&str; 10] = ["admin", "api", "login", "signup", "settings", "help", "_kc", "new", "edit", "www"];
    if !(3..=40).contains(&s.len()) || !s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') || s.starts_with('-') || s.ends_with('-') {
        return Err("Use 3 to 40 lowercase letters, numbers and dashes.");
    }
    if RESERVED.contains(&s) {
        return Err("That link name is kept for the app. Try another.");
    }
    Ok(())
}

/// Campaign ids the card's rewards use (Claim blocks and Reward buttons).
pub fn reward_ids(c: &CardContent) -> Vec<String> {
    let mut v: Vec<String> = c
        .blocks
        .iter()
        .filter_map(|b| if let Block::Claim(x) = b { Some(x.campaign_id.clone()) } else { None })
        .chain(c.primary.iter().chain(c.secondary.iter()).filter(|a| a.kind == crate::model::ActionKind::Reward).filter_map(|a| a.value.clone()))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// `:id` on axum 0.7, `{id}` on axum 0.8.
fn param(name: &str) -> String {
    if cfg!(feature = "axum08") {
        format!("{{{name}}}")
    } else {
        format!(":{name}")
    }
}

/// Assets + editor/agent API routes, WITHOUT the public card page and lead form. The host app
/// keeps its own `/k/:slug` page and `/k/:slug/lead` handlers (which dispatch to v2 when a card
/// has migrated content) so a pre-backfill install keeps serving every legacy card. Everything
/// here — Save contact, Add to calendar, door QR, tap beacon, and the full editor API — is
/// mounted with no overlap against those two host routes.
pub fn editor_router<H: KineticHost, S>(k: Kinetic<H>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    routes(&k).with_state(k)
}

/// The shared route table, built on `Router<Kinetic<H>>` (the concrete state the handlers read).
/// `editor_router` and `router` re-type it to their caller's `S` with `.with_state`.
fn routes<H: KineticHost>(k: &Kinetic<H>) -> Router<Kinetic<H>> {
    let c = &k.inner.cfg;
    let (p, a, api) = (c.public_base.clone(), c.assets_base.clone(), c.api_base.clone());
    Router::<Kinetic<H>>::new()
        .route(&format!("{a}/kinetic.css"), get(css_h::<H>))
        .route(&format!("{a}/kinetic.js"), get(js_h))
        .route(&format!("{a}/kinetic-editor.js"), get(|| async { ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"))], render::EDITOR_JS) }))
        .route(&format!("{a}/kinetic-preview.js"), get(|| async { ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8"))], render::PREVIEW_JS) }))
        .route(&format!("{a}/kinetic-preview.wasm"), get(|| async { ([(header::CONTENT_TYPE, HeaderValue::from_static("application/wasm"))], render::PREVIEW_WASM) }))
        .route(&format!("{a}/kinetic-editor.css"), get(|| async { ([(header::CONTENT_TYPE, HeaderValue::from_static("text/css; charset=utf-8"))], render::EDITOR_CSS) }))
        .route(&format!("{p}/{}/contact.vcf", param("slug")), get(vcf_h::<H>))
        .route(&format!("{p}/{}/event.ics", param("slug")), get(ics_h::<H>))
        .route(&format!("{p}/{}/qr.svg", param("slug")), get(qr_h::<H>))
        .route(&format!("{p}/{}/tap", param("slug")), post(tap_h::<H>))
        .route(&format!("{api}/catalog"), get(catalog_h))
        .route(&format!("{api}/validate"), post(validate_h::<H>))
        .route(&format!("{api}/preview"), post(preview_h::<H>))
        .route(&format!("{api}/cards/{}/content", param("id")), put(save_h::<H>))
        .route(&format!("{api}/integrations/incentiveswift"), get(incentive_h::<H>))
        .route(&format!("{api}/cards/{}/taps", param("id")), get(taps_h::<H>))
        .route(&format!("{api}/cards/{}/draft", param("id")), get(draft_get_h::<H>).put(draft_put_h::<H>))
        .route(&format!("{api}/cards/{}/publish", param("id")), post(publish_h::<H>))
        .route(&format!("{api}/cards/{}/slug", param("id")), put(slug_h::<H>))
        .route(&format!("{api}/cards/{}/duplicate", param("id")), post(duplicate_h::<H>))
        .route(&format!("{api}/cards/{}/image", param("id")), post(image_h::<H>))
        .route(&format!("{api}/legal"), get(legal_get_h::<H>).put(legal_put_h::<H>))
        .route(&format!("{api}/palette"), get(palette_get_h::<H>).put(palette_put_h::<H>))
        .route(&format!("{api}/palette/fill"), post(palette_fill_h::<H>))
        .route(&format!("{api}/picker"), post(picker_h::<H>))
        .route(&format!("{api}/picker/apply"), post(picker_apply_h::<H>))
        .route(&format!("{api}/picker/remove"), post(picker_remove_h::<H>))
}

pub fn router<H: KineticHost, S>(k: Kinetic<H>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let p = k.inner.cfg.public_base.clone();
    routes(&k)
        .route(&format!("{p}/{}", param("slug")), get(page_h::<H>))
        .route(&format!("{p}/{}/lead", param("slug")), post(lead_handler::<H>))
        .with_state(k)
}

fn cache(v: &'static str) -> (header::HeaderName, HeaderValue) {
    (header::CACHE_CONTROL, HeaderValue::from_static(v))
}

async fn css_h<H: KineticHost>(State(k): State<Kinetic<H>>) -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/css; charset=utf-8")), cache("public, max-age=86400")], k.inner.css.clone()).into_response()
}

async fn js_h() -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8")), cache("public, max-age=86400")], render::JS).into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Html("<!doctype html><title>Not found</title><p>This card doesn't exist.</p>")).into_response()
}

async fn page_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>, Query(q): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    let Some(card) = k.inner.host.card_by_slug(&slug).await else { return not_found() };
    let embed = q.get("embed").map(|v| v == "1").unwrap_or(false);
    if !embed {
        k.inner.host.card_viewed(&card, &headers).await;
    }
    let mut opts = k.options(&card, q.get("sent").map(|v| v == "1").unwrap_or(false), embed).await;
    opts.incoming_utm = utm_from(&q);
    opts.age_ok = q.get("age_ok").map(|v| v == "1").unwrap_or(false);
    if !embed {
        let u = utm_struct(&opts.incoming_utm);
        k.inner.host.card_visited(&card, &u).await;
    }
    opts.review_rating = q.get("rate").and_then(|v| v.parse::<u8>().ok()).filter(|v| (1..=5).contains(v));
    opts.notice = match q.get("n").map(String::as_str) {
        Some("checked") => Some("You're checked in. Enjoy the event.".into()),
        Some("walkin") => Some("You're checked in as a walk-in. Welcome!".into()),
        _ => None,
    };
    let html = render::render_page(&card.content, &opts);
    let mut resp = ([cache("public, max-age=60"), (header::HeaderName::from_static("x-kinetic-layout"), HeaderValue::from_static("2"))], Html(html)).into_response();
    if embed {
        // The pop-up version may only be framed by the same site.
        resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("frame-ancestors 'self'"));
    }
    resp
}

async fn qr_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>, Query(q): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    let Some(card) = k.inner.host.card_by_slug(&slug).await else { return not_found() };
    let path = format!("{}/{}", k.inner.cfg.public_base, card.slug);
    let origin = k.inner.cfg.public_origin.clone().or_else(|| headers.get(header::HOST).and_then(|h| h.to_str().ok()).map(|h| format!("https://{h}")));
    let Some(origin) = origin else { return not_found() };
    // UTM tags on the QR (?utm_source=flyer...) so scans show up by source in the analytics.
    let utm = utm_from(&q);
    let query = utm.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join("&");
    let target = if query.is_empty() { format!("{origin}{path}") } else { format!("{origin}{path}?{query}") };
    let Ok(code) = qrcode::QrCode::new(target.as_bytes()) else { return not_found() };
    let svg = code.render::<qrcode::render::svg::Color>().min_dimensions(512, 512).quiet_zone(true).build();
    let mut res = ([(header::CONTENT_TYPE, HeaderValue::from_static("image/svg+xml")), cache("public, max-age=3600")], svg).into_response();
    if q.get("download").map(|v| v == "1").unwrap_or(false) {
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}-qr.svg\"", card.slug)) {
            res.headers_mut().insert(header::CONTENT_DISPOSITION, v);
        }
    }
    res
}

async fn ics_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>) -> Response {
    let Some(card) = k.inner.host.card_by_slug(&slug).await else { return not_found() };
    let page = k.options_for(&card, false).page_url;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let Some(body) = crate::ics::ics(&card.content, &card.id, page.as_deref(), now) else { return not_found() };
    let name = vcard::file_name(&card.content).replace(".vcf", ".ics");
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("text/calendar; charset=utf-8")),
            (header::CONTENT_DISPOSITION, HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).unwrap_or(HeaderValue::from_static("attachment"))),
        ],
        body,
    )
        .into_response()
}

async fn vcf_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>) -> Response {
    let Some(card) = k.inner.host.card_by_slug(&slug).await else { return not_found() };
    let opts = k.options_for(&card, false);
    let body = vcard::vcard(&card.content, opts.page_url.as_deref());
    let disp = format!("attachment; filename=\"{}\"", vcard::file_name(&card.content));
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("text/vcard; charset=utf-8")),
            (header::CONTENT_DISPOSITION, HeaderValue::from_str(&disp).unwrap_or(HeaderValue::from_static("attachment"))),
        ],
        body,
    )
        .into_response()
}

fn wants_json(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT).and_then(|v| v.to_str().ok()).map(|v| v.contains("application/json")).unwrap_or(false)
}

pub async fn lead_handler<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>, headers: HeaderMap, Form(f): Form<HashMap<String, String>>) -> Response {
    let Some(card) = k.inner.host.card_by_slug(&slug).await else { return not_found() };
    let json_reply = wants_json(&headers);
    let back = format!("{}/{}", k.inner.cfg.public_base, card.slug);
    let fail = |msg: &str| -> Response {
        if json_reply {
            (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "ok": false, "error": msg }))).into_response()
        } else {
            Redirect::to(&format!("{back}#kc-form")).into_response()
        }
    };
    let Some(form) = card.content.form.clone() else { return fail("This card has no form.") };
    // Bots fill the hidden fields. Pretend it worked (kanban t_78dcb220: `website` is the shared
    // trap name; `company_website` is the older one the v2 card has always carried — both are
    // hidden from people, and a filled value answers the ORDINARY success shape and stores nothing).
    let trapped = f
        .get("company_website")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
        || f.get("website").map(|v| !v.trim().is_empty()).unwrap_or(false);
    // The submit timer: absent -> legacy embed, passes; present -> must be a human-plausible age.
    let timer_bad = !form_ts_ok(f.get("form_ts").map(String::as_str));
    if trapped || timer_bad {
        return if json_reply { Json(json!({ "ok": true })).into_response() } else { Redirect::to(&format!("{back}?sent=1#kc-form")).into_response() };
    }
    let val = |k: &str, max: usize| f.get(k).map(|v| validate::collapse_ws(v)).filter(|v| !v.is_empty()).map(|v| v.chars().take(max).collect::<String>());
    let mut lead = Lead { name: val("name", 80), message: f.get("message").map(|m| m.trim().chars().take(1000).collect()).filter(|m: &String| !m.is_empty()), ..Default::default() };
    if form.fields.name && lead.name.is_none() {
        return fail("Please add your name.");
    }
    if let Some(e) = val("email", 120) {
        if !validate::is_email(&e.to_ascii_lowercase()) {
            return fail("That email doesn't look right.");
        }
        lead.email = Some(e.to_ascii_lowercase());
    }
    if let Some(p) = val("phone", 24) {
        match validate::normalize_phone(&p, "1") {
            Some(n) => lead.phone = Some(n),
            None => return fail("That phone number doesn't look right."),
        }
    }
    if form.fields.company {
        lead.company = val("company", 80);
    }
    lead.utm = utm_struct(&utm_from(&f));
    if form.fields.guests {
        match f.get("guests").and_then(|g| g.trim().parse::<u8>().ok()) {
            Some(n) if n >= 1 && n <= form.fields.max_guests.max(1) => lead.guests = Some(n),
            _ => return fail("Pick how many people are coming."),
        }
    }
    if form.fields.topic {
        lead.topic = val("topic", 120);
        if lead.topic.is_none() {
            return fail("Please fill in what you're pitching.");
        }
    }
    if form.fields.link {
        if let Some(l) = val("link", 300) {
            match validate::normalize_url(&l) {
                Ok(u) if u.starts_with("http") => lead.link = Some(u),
                _ => return fail("That link doesn't look right."),
            }
        }
    }
    if let Some(r) = f.get("rating").and_then(|v| v.trim().parse::<u8>().ok()).filter(|v| (1..=5).contains(v)) {
        lead.rating = Some(r);
    }
    if form.fields.phone && lead.phone.is_none() && !(form.fields.email && lead.email.is_some()) {
        return fail("Please add your phone number.");
    }
    if form.fields.email && lead.email.is_none() && lead.phone.is_none() {
        return fail("Please add your email.");
    }
    if let Some(text) = &form.consent {
        lead.consent = f.get("consent").map(|v| v == "yes" || v == "on").unwrap_or(false);
        if !lead.consent {
            return fail("Please tick the consent box.");
        }
        lead.consent_text = Some(text.clone());
    }
    // Thank-you card, if the form names one in the same account.
    let next = match &form.thank_you {
        Some(id) => k.inner.host.linked_slugs(&card, std::slice::from_ref(id)).await.into_iter().find(|(i, _)| i == id).map(|(_, slug)| format!("{}/{slug}", k.inner.cfg.public_base)),
        None => None,
    };
    // Event check-in: not a lead. Find the RSVP and mark it attended.
    if let Some((rsvp, walk)) = card.content.blocks.iter().find_map(|b| if let Block::CheckIn(x) = b { Some((x.rsvp_card.clone(), x.allow_walk_in)) } else { None }) {
        let (msg, key) = match k.inner.host.check_in(&card, &rsvp, &lead, walk).await {
            Ok(CheckInResult::CheckedIn { name, guests }) => {
                let who = name.map(|n| format!(", {n}")).unwrap_or_default();
                let party = guests.filter(|g| *g > 1).map(|g| format!(" Party of {g}.")).unwrap_or_default();
                (format!("You're checked in{who}.{party} Enjoy the event."), "checked")
            }
            Ok(CheckInResult::WalkIn) => ("You're checked in as a walk-in. Welcome!".to_string(), "walkin"),
            Ok(CheckInResult::NotFound) => return fail("We couldn't find an RSVP with that. Please see the host at the door."),
            Err(e) => return fail(&e),
        };
        return if json_reply {
            Json(json!({ "ok": true, "message": msg })).into_response()
        } else {
            Redirect::to(&format!("{back}?sent=1&n={key}#kc-form")).into_response()
        };
    }
    if k.inner.host.save_lead(&card, lead.clone()).await.is_err() {
        return fail("Couldn't save that. Try again in a minute.");
    }
    if json_reply {
        return Json(json!({ "ok": true, "next": next })).into_response();
    }
    match next {
        Some(n) => Redirect::to(&n).into_response(),
        None => Redirect::to(&format!("{back}?sent=1#kc-form")).into_response(),
    }
}

/// Everything an agent needs to fill a card: types, templates with their blocks, themes, limits.
pub fn catalog_json() -> serde_json::Value {
    let types: Vec<_> = CardType::ALL
        .iter()
        .map(|t| {
            json!({
                "type": t,
                "label": t.label(),
                "templates": catalog::templates_of(*t).map(|d| json!({
                    "id": d.id, "name": d.name, "summary": d.summary, "layout": d.layout,
                    "header": d.header, "contacts": d.contacts, "form": d.form,
                    "blocks": d.blocks, "max_links": d.max_links, "default_theme": d.default_theme,
                    "sections": d.sections(),
                    "sample": d.sample,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let themes: Vec<_> = ThemeId::ALL.iter().map(|t| json!({ "id": t, "label": t.tokens().label, "premium": t.is_premium() })).collect();
    json!({
        "layout_version": crate::LAYOUT_VERSION,
        "rules": [
            "Send content only. Layout, order, sizes, colours and fonts come from the template; keys like style, width, align, order, css or html are refused.",
            "One main button (primary), up to 2 more (secondary). The same label or the same link twice is refused.",
            "Phone and email go in contacts. Street addresses are refused; use a directions contact with a map link.",
            "Blocks must be ones the template lists. They are shown in the template's order.",
            "brand_color is one hex colour; it is adjusted so text on it stays readable.",
            "A button (kind card, value = card id) or link row (card = card id) can open another card from the same account, open: popup or page. Links back to the same card or in a circle are refused.",
            "form.thank_you is a card id from the same account; people go there after sending the form.",
            "The editor's \"+ Add\" picker: POST picker (what fits this card) and POST picker/apply { content, pick: { item, title?, value?, network?, open? } }. Items: call, text, email, whatsapp, save_contact, website, video, audio, file_download, social_icon, open_card, book_call, call_back, claim_reward, leave_review, buy_or_pay, directions.",
            "section_order lists the middle sections in the owner's order (buttons, contacts, links, socials, block kinds). The header stays first; Save contact and the footer stay last. Sections not listed go at the bottom.",
            "socials_as: icons (small round icons, default) or rows. Only networks with a link show.",
            "Rewards (claim block, or a button with kind reward) link out to an IncentiveSwift campaign: pick the id from GET integrations/incentiveswift. IncentiveSwift must be connected in the Integration Center. No form on the card for it.",
            "claim needs campaign_id (IncentiveSwift); review needs the Google review_url; check_in needs rsvp_card (an RSVP card id); booking needs calendar_id (CoreSwift). Each of these sits on a card with an inline form, except booking.",
        ],
        "section_order": ["header", "primary + secondary", "contacts", "blocks (template order)", "links", "socials", "save contact (business cards)", "footer"],
        "block_kinds": BlockKind::ALL.iter().map(|b| b.as_str()).collect::<Vec<_>>(),
        "limits": {
            "name": limits::NAME, "title": limits::TITLE, "org": limits::ORG, "tagline": limits::TAGLINE, "about": limits::ABOUT,
            "badges": limits::BADGES, "label": limits::LABEL, "link_title": limits::LINK_TITLE, "description": limits::DESCRIPTION,
            "secondary": limits::SECONDARY, "contacts": limits::CONTACTS, "socials": limits::SOCIALS,
        },
        "types": types,
        "themes": themes,
        "picker": crate::picker::Group::ALL.iter().map(|g| json!({
            "group": g, "label": g.label(),
            "items": crate::picker::Item::ALL.iter().filter(|i| i.group() == *g).map(|i| json!({
                "key": i.key(), "label": i.label(), "help": i.help(), "ask": i.ask(), "asks_title": i.asks_title(), "section": i.section(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

#[derive(serde::Deserialize)]
struct PickerBody {
    content: serde_json::Value,
    #[serde(default)]
    pick: Option<crate::picker::Pick>,
    #[serde(default)]
    card_id: Option<String>,
    /// For remove: the entry key (`contacts.2`, `links.0`, `gallery`...).
    #[serde(default)]
    key: Option<String>,
}

fn picker_reply(content: &CardContent, ctx: &Ctx) -> serde_json::Value {
    let t = catalog::template(&content.template);
    json!({
        "groups": t.map(|t| crate::picker::menu(content, t)).unwrap_or(json!([])),
        // For Open card and Leave a review: the account's other cards.
        "cards": ctx.own_cards.iter().flatten().filter(|c| Some(&c.id) != ctx.this_card_id.as_ref()).map(|c| json!({ "id": c.id, "name": c.name, "slug": c.slug })).collect::<Vec<_>>(),
        "sections": t.map(|t| render::section_sequence(content, t)).unwrap_or_default(),
        // The editor list: one line per contact row and link row, each movable on its own.
        "entries": t.map(|t| render::expand_order(content, t).into_iter().map(|k| json!({ "label": render::entry_label(content, &k), "key": k })).collect::<Vec<_>>()).unwrap_or_default(),
    })
}

/// The account's legal texts, with the defaults to start from.
async fn legal_get_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let t = k.inner.host.account_legal(&e).await;
    Json(json!({
        "privacy": t.privacy, "terms": t.terms,
        "default_privacy": crate::legal::default_privacy("Your business", ""),
        "default_terms": crate::legal::default_terms("Your business"),
        "format": "Plain text: '# ' starts a heading, '- ' a list item, a blank line a new paragraph.",
    }))
    .into_response()
}

#[derive(serde::Deserialize)]
struct LegalBody {
    #[serde(default)]
    privacy: Option<String>,
    #[serde(default)]
    terms: Option<String>,
}

async fn legal_put_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(b): Json<LegalBody>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let clean = |s: Option<String>| s.map(|t| t.chars().filter(|c| !c.is_control() || *c == '\n').take(crate::legal::MAX_LEN).collect::<String>()).filter(|t| !t.trim().is_empty());
    let t = crate::legal::LegalTexts { privacy: clean(b.privacy), terms: clean(b.terms) };
    match k.inner.host.save_account_legal(&e, &t).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(m) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": m }))).into_response(),
    }
}

/// The account's brand palette.
async fn palette_get_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    Json(json!({ "palette": k.inner.host.brand_palette(&e).await.unwrap_or_default() })).into_response()
}

#[derive(serde::Deserialize)]
struct PaletteBody {
    #[serde(default)]
    palette: Vec<String>,
    /// For `/palette/fill`: the theme the colours are worked out for.
    #[serde(default)]
    theme: Option<crate::theme::ThemeId>,
}

/// Save the palette for every card in the account. `[]` removes it.
async fn palette_put_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(b): Json<PaletteBody>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let p = match crate::model::clean_palette(&b.palette) {
        Ok(p) => p,
        Err(m) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "problems": [{ "path": "palette", "code": "bad_palette", "message": m }] }))).into_response(),
    };
    match k.inner.host.save_brand_palette(&e, &p).await {
        Ok(()) => Json(json!({ "ok": true, "palette": p })).into_response(),
        Err(m) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": m }))).into_response(),
    }
}

/// Every colour worked out from a palette, for "Fill every part" (no save).
async fn palette_fill_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(b): Json<PaletteBody>) -> Response {
    if let Err(r) = editor_or_401(&k, &headers).await {
        return r;
    }
    let p = match crate::model::clean_palette(&b.palette) {
        Ok(p) if p.len() >= 2 => p,
        Ok(_) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "problems": [{ "path": "palette", "code": "bad_palette", "message": "Use 2 or 3 brand colours." }] }))).into_response(),
        Err(m) => return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "problems": [{ "path": "palette", "code": "bad_palette", "message": m }] }))).into_response(),
    };
    let t = b.theme.unwrap_or(crate::theme::ThemeId::Midnight).tokens();
    Json(json!({ "colors": crate::theme::palette_fill(&t, &p) })).into_response()
}

/// One tap (sent by kinetic.js with sendBeacon). Body: the key, as plain text.
async fn tap_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(slug): Path<String>, body: String) -> Response {
    let key = body.trim();
    if key.is_empty() || key.len() > 40 || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Some(card) = k.inner.host.card_by_slug(&slug).await {
        k.inner.host.card_tapped(&card, key).await;
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn owned<H: KineticHost>(k: &Kinetic<H>, headers: &HeaderMap, id: &str) -> Result<(Editor, StoredCard), Response> {
    let e = editor_or_401(k, headers).await?;
    match k.inner.host.card_for_editor(&e, id).await {
        Some(c) => Ok((e, c)),
        None => Err((StatusCode::NOT_FOUND, Json(json!({ "error": "No such card." }))).into_response()),
    }
}

async fn taps_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    Json(json!({ "taps": k.inner.host.tap_counts(&e, &card.id).await })).into_response()
}

async fn draft_get_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let draft = k.inner.host.load_draft(&e, &card.id).await;
    Json(json!({ "has_draft": draft.is_some(), "content": draft.unwrap_or(card.content) })).into_response()
}

/// Autosave. A draft may be unfinished, so it's saved if it reads as a card; the problems it
/// still has come back with it, and Publish runs the full check.
async fn draft_put_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, Json(body): Json<serde_json::Value>) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, Some(&card.id)).await;
    let draft: CardContent = match serde_json::from_value(body.clone()) {
        Ok(c) => c,
        Err(err) => return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "content".into(), code: "invalid", message: err.to_string() }]),
    };
    if draft.template != card.content.template && catalog::template(&draft.template).map(|t| t.card_type) != catalog::template(&card.content.template).map(|t| t.card_type) {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "template".into(), code: "type_locked", message: "A card keeps its type.".into() }]);
    }
    let pending = validate::validate_json(&body, &ctx).err().unwrap_or_default();
    match k.inner.host.save_draft(&e, &card.id, &draft).await {
        Ok(()) => Json(json!({ "ok": true, "saved": "draft", "problems": pending })).into_response(),
        Err(m) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": m }))).into_response(),
    }
}

/// Publish: the draft (or the posted content) goes live after the full check.
async fn publish_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, body: Option<Json<serde_json::Value>>) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, Some(&card.id)).await;
    let source = match body {
        Some(Json(v)) if !v.is_null() => v,
        _ => match k.inner.host.load_draft(&e, &card.id).await {
            Some(d) => json!(d),
            None => return Json(json!({ "ok": true, "published": false, "message": "Nothing new to publish." })).into_response(),
        },
    };
    let ok = match validate::validate_json(&source, &ctx) {
        Ok(ok) => ok,
        Err(p) => return problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    };
    let links = validate::card_refs(&ok.content);
    if let Err(m) = k.inner.host.save_content(&e, &card.id, &ok.content, &links).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": m }))).into_response();
    }
    k.inner.host.draft_published(&e, &card.id).await;
    Json(json!({ "ok": true, "published": true, "content": ok.content, "warnings": ok.warnings })).into_response()
}

#[derive(serde::Deserialize)]
struct SlugBody {
    slug: String,
}

async fn slug_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, Json(b): Json<SlugBody>) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let slug = b.slug.trim().to_ascii_lowercase();
    if let Err(m) = slug_ok(&slug) {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "slug".into(), code: "bad_slug", message: m.into() }]);
    }
    match k.inner.host.set_slug(&e, &card.id, &slug).await {
        Ok(()) => Json(json!({ "ok": true, "slug": slug, "url": format!("{}{}/{}", k.inner.cfg.public_origin.clone().unwrap_or_default(), k.inner.cfg.public_base, slug) })).into_response(),
        Err(m) => problems(StatusCode::CONFLICT, vec![validate::Problem { path: "slug".into(), code: "slug_taken", message: m }]),
    }
}

async fn duplicate_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, Json(b): Json<SlugBody>) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let slug = b.slug.trim().to_ascii_lowercase();
    if let Err(m) = slug_ok(&slug) {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "slug".into(), code: "bad_slug", message: m.into() }]);
    }
    match k.inner.host.duplicate_card(&e, &card, &slug).await {
        Ok(n) => Json(json!({ "ok": true, "id": n.id, "slug": n.slug })).into_response(),
        Err(m) => problems(StatusCode::CONFLICT, vec![validate::Problem { path: "slug".into(), code: "duplicate_failed", message: m }]),
    }
}

#[derive(serde::Deserialize)]
struct ImageBody {
    kind: ImageKind,
    /// base64, or a whole `data:image/...;base64,` address.
    data: String,
}

/// Picture upload. The editor crops first (square photo, wide cover, 1200 x 630 preview).
async fn image_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, Json(b): Json<ImageBody>) -> Response {
    let (e, card) = match owned(&k, &headers, &id).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let raw = b.data.split_once("base64,").map(|(_, d)| d).unwrap_or(&b.data);
    if raw.len() > 4_200_000 {
        return problems(StatusCode::PAYLOAD_TOO_LARGE, vec![validate::Problem { path: "data".into(), code: "too_big", message: "Pictures can be up to 3 MB.".into() }]);
    }
    let Some(bytes) = b64_decode(raw) else {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "data".into(), code: "bad_image", message: "That file couldn't be read.".into() }]);
    };
    let Some(mime) = image_mime(&bytes) else {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "data".into(), code: "bad_image", message: "Use a JPEG, PNG or WebP picture.".into() }]);
    };
    match k.inner.host.store_image(&e, &card.id, b.kind, mime, bytes).await {
        Ok(url) => {
            let field = match b.kind {
                ImageKind::Avatar => "header.avatar_url",
                ImageKind::Logo => "header.logo_url",
                ImageKind::Cover => "header.cover_url",
                ImageKind::Share => "share.image_url",
            };
            Json(json!({ "ok": true, "url": url, "field": field })).into_response()
        }
        Err(m) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": m }))).into_response(),
    }
}

/// The editor's "+ Add" picker for the posted content (what fits, and why not).
async fn picker_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(body): Json<PickerBody>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, body.card_id.as_deref()).await;
    let content: CardContent = match serde_json::from_value(body.content) {
        Ok(c) => c,
        Err(err) => return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "content".into(), code: "invalid", message: err.to_string() }]),
    };
    Json(picker_reply(&content, &ctx)).into_response()
}

/// Add one picked item, then run the full check. The editor saves the returned content
/// (PUT .../content) or keeps editing it.
async fn picker_apply_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(body): Json<PickerBody>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, body.card_id.as_deref()).await;
    let Some(pick) = body.pick else {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "pick".into(), code: "required", message: "Say what to add.".into() }]);
    };
    let mut content = match validate::validate_json(&body.content, &ctx) {
        Ok(ok) => ok.content,
        Err(p) => return problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    };
    let Some(t) = catalog::template(&content.template) else {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "template".into(), code: "unknown_template", message: "Unknown template.".into() }]);
    };
    let section = match crate::picker::apply(&mut content, t, &pick) {
        Ok(s) => s,
        Err(p) => return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![p]),
    };
    match validate::validate(content, &ctx) {
        Ok(ok) => {
            let mut reply = picker_reply(&ok.content, &ctx);
            reply["ok"] = json!(true);
            reply["section"] = json!(section);
            reply["content"] = json!(ok.content);
            reply["warnings"] = json!(ok.warnings);
            Json(reply).into_response()
        }
        Err(p) => problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    }
}

/// The editor's ×: remove one entry, keep the rest of the order, run the full check.
async fn picker_remove_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Json(body): Json<PickerBody>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, body.card_id.as_deref()).await;
    let mut content = match validate::validate_json(&body.content, &ctx) {
        Ok(ok) => ok.content,
        Err(p) => return problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    };
    let Some(t) = catalog::template(&content.template) else {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![validate::Problem { path: "template".into(), code: "unknown_template", message: "Unknown template.".into() }]);
    };
    if let Err(p) = crate::picker::remove(&mut content, t, body.key.as_deref().unwrap_or("")) {
        return problems(StatusCode::UNPROCESSABLE_ENTITY, vec![p]);
    }
    match validate::validate(content, &ctx) {
        Ok(ok) => {
            let mut reply = picker_reply(&ok.content, &ctx);
            reply["ok"] = json!(true);
            reply["content"] = json!(ok.content);
            Json(reply).into_response()
        }
        Err(p) => problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    }
}

/// For the editor's Claim reward block: the campaign dropdown, or the connect message.
async fn incentive_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap) -> Response {
    let Some(e) = k.inner.host.editor(&headers).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "Sign in first." }))).into_response();
    };
    let cfg = &k.inner.cfg;
    match k.inner.host.incentive_for_editor(&e).await {
        IncentiveStatus::Connected(list) => Json(json!({
            "connected": true,
            "campaigns": list.iter().map(|x| json!({ "id": x.id, "name": x.name })).collect::<Vec<_>>(),
            "integration_center_url": cfg.integration_center_url,
        }))
        .into_response(),
        IncentiveStatus::NotConnected => Json(json!({
            "connected": false,
            "message": validate::CONNECT_INCENTIVE,
            "integration_center_url": cfg.integration_center_url,
            "signup_url": cfg.incentive_signup_url,
        }))
        .into_response(),
    }
}

async fn catalog_h() -> Response {
    ([cache("public, max-age=300")], Json(catalog_json())).into_response()
}

fn problems(status: StatusCode, list: Vec<validate::Problem>) -> Response {
    (status, Json(json!({ "ok": false, "problems": list }))).into_response()
}

async fn editor_or_401<H: KineticHost>(k: &Kinetic<H>, headers: &HeaderMap) -> Result<Editor, Response> {
    k.inner.host.editor(headers).await.ok_or_else(|| (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "error": "Sign in first" }))).into_response())
}

async fn validate_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, Json(body): Json<serde_json::Value>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    match validate::validate_json(&body, &k.ctx_for(&e, q.get("card_id").map(String::as_str)).await) {
        Ok(ok) => Json(json!({ "ok": true, "content": ok.content, "warnings": ok.warnings })).into_response(),
        Err(p) => problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    }
}

async fn preview_h<H: KineticHost>(State(k): State<Kinetic<H>>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, Json(body): Json<serde_json::Value>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let ctx = k.ctx_for(&e, q.get("card_id").map(String::as_str)).await;
    let own = ctx.own_cards.clone().unwrap_or_default();
    match validate::validate_json(&body, &ctx) {
        Ok(ok) => {
            let card = StoredCard { id: String::new(), slug: "preview".into(), content: ok.content, show_powered_by: true };
            let mut o = k.options_for(&card, false);
            o.cards = k.linked(own.into_iter().map(|c| (c.id, c.slug)).collect());
            if let IncentiveStatus::Connected(list) = k.inner.host.incentive_for_editor(&e).await {
                o.rewards = list.into_iter().map(|x| (x.id, x.url)).collect();
            }
            o.assets = Assets::Inline;
            o.extra_head_html = None;
            ([cache("no-store")], Html(render::render_page(&card.content, &o))).into_response()
        }
        Err(p) => problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    }
}

async fn save_h<H: KineticHost>(State(k): State<Kinetic<H>>, Path(id): Path<String>, headers: HeaderMap, Json(body): Json<serde_json::Value>) -> Response {
    let e = match editor_or_401(&k, &headers).await {
        Ok(e) => e,
        Err(r) => return r,
    };
    let Some(existing) = k.inner.host.card_for_editor(&e, &id).await else {
        return (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": "No such card" }))).into_response();
    };
    let checked = match validate::validate_json(&body, &k.ctx_for(&e, Some(&existing.id)).await) {
        Ok(ok) => ok,
        Err(p) => return problems(StatusCode::UNPROCESSABLE_ENTITY, p),
    };
    // Changing card type means a new card; changing template inside the same type is fine.
    let old_t = catalog::template(&existing.content.template).map(|t| t.layout);
    let new_t = catalog::template(&checked.content.template).map(|t| t.layout);
    if old_t.is_some() && old_t != new_t {
        return problems(
            StatusCode::UNPROCESSABLE_ENTITY,
            vec![validate::Problem { path: "template".into(), code: "type_change", message: "Pick a template of the same card type, or make a new card.".into() }],
        );
    }
    let links_to = validate::card_refs(&checked.content);
    match k.inner.host.save_content(&e, &id, &checked.content, &links_to).await {
        Ok(()) => Json(json!({ "ok": true, "content": checked.content, "warnings": checked.warnings })).into_response(),
        Err(msg) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "ok": false, "error": msg }))).into_response(),
    }
}

/// The submit timer (kanban t_78dcb220): the rendered form stamps `form_ts` (ms epoch). Absent or
/// empty passes (legacy embeds); present must be a plausible human fill age: 3 s to 2 h.
fn form_ts_ok(raw: Option<&str>) -> bool {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Ok(ts) = s.parse::<i64>() else {
        return false;
    };
    let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return true;
    };
    let now_ms = now.as_millis() as i64;
    let age = now_ms.saturating_sub(ts);
    age >= 3_000 && age <= 2 * 60 * 60 * 1000
}
