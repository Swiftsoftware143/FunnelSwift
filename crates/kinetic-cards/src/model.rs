//! What a card *says*. There is no field here for where anything goes, how wide it is, its
//! colour, font, spacing or order: the template decides all of that. Unknown fields are
//! refused, so an agent can't sneak `style`, `width` or `html` in.

use serde::{Deserialize, Serialize};

use crate::theme::ThemeId;

fn yes() -> bool {
    true
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// Everything a card holds. Sent by the editor, by users through the API and by agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct CardContent {
    /// One of the 54 template ids, e.g. `biz_executive`. Never changes on migration.
    pub template: String,
    /// One of the 8 themes. Empty = the template's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeId>,
    /// One hex colour (`#1a7f99`). Replaces the theme accent; adjusted for contrast.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand_color: Option<String>,
    /// The owner's own colours for each part of the card (hex). The theme is the starting
    /// point; any colour set here replaces the theme's. Only colours: layout stays locked.
    #[serde(default, skip_serializing_if = "Colors::is_empty")]
    pub colors: Colors,
    /// The account's brand palette (2-3 colours, saved once for all its cards) fills every
    /// colour this card doesn't set itself. `true` = this card keeps its theme colours instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignore_palette: bool,
    /// Font pair from a short list. Empty = the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typeface: Option<Typeface>,
    /// Button corners for the whole card. Empty = the theme's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_shape: Option<ButtonShape>,
    /// Link preview (title, description, image) for texts and posts.
    #[serde(default, skip_serializing_if = "Share::is_empty")]
    pub share: Share,
    /// This card's own Privacy Policy and Terms text. Empty = the account's (or the default).
    #[serde(default, skip_serializing_if = "Legal::is_empty")]
    pub legal: Legal,
    /// Ask visitors to confirm their age before the card shows. Stores no birth date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_gate: Option<AgeGate>,
    /// UTM tags added to every outgoing web link on the card (buttons can override).
    #[serde(default, skip_serializing_if = "Utm::is_empty")]
    pub utm: Utm,
    pub header: Header,
    /// The one main button. Full width, always right under the header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<Action>,
    /// Up to 2 more buttons under the main one (e.g. "Order online" next to "Reserve",
    /// or both app stores). Same size, outline style.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary: Vec<Action>,
    /// Call, text, email, website, booking, directions. Never a street address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<Contact>,
    /// Content blocks. The template says which kinds it has and in what order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    /// Link rows. Same row every time: icon, title, optional one-line description.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<LinkRow>,
    /// Only the networks added here show. Nothing added = no social section at all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub socials: Vec<Social>,
    /// How socials show: a row of small round icons (default) or full link rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socials_as: Option<SocialStyle>,
    /// The lead form (call-back, sign-up, waitlist...). Opens as a sheet or sits inline,
    /// depending on the template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<LeadForm>,
    /// Business cards only. On by default.
    #[serde(default = "yes")]
    pub save_contact: bool,
    /// The order of the middle of the card, as the owner arranged it in the editor:
    /// `buttons`, `contacts`, `links`, `socials` and block kinds (`stats`, `gallery`, `form`...).
    /// The header always stays first; Save contact and the footer always stay last.
    /// Empty = the template's order. A section that's on the card but not in the list goes
    /// at the bottom (that's how "+ Add" works). Order only: sizes and spacing never change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub section_order: Vec<String>,
}

/// Section keys for `section_order` that aren't blocks.
pub const FIXED_SECTIONS: [&str; 4] = ["buttons", "contacts", "links", "socials"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Header {
    /// Person or business name. The only required field on a card.
    pub name: String,
    /// Job title or role, e.g. "Account Manager / Founder".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Company, shown after the title: "Account Manager · ZaarHub".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    /// One line under the name. Micro pages use it as the sub-headline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tagline: Option<String>,
    /// Short paragraph, 280 characters at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_url: Option<String>,
    /// Cover, album art, book cover, app screenshot, hero photo (the template decides which).
    /// No image = no empty band: the card starts at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    /// A small pill: "Open now", "Live now", "Available for hire", "Coming soon".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    /// Up to 4 short chips under the name: agency, certification, rate, MRR.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Info,
    Live,
    Open,
    Available,
    Soon,
    Busy,
}

/// A button. Every button on every card is the same component: full width, 52px tall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub label: String,
    pub kind: ActionKind,
    /// URL, phone number or email, by kind. For `card`: the id of another card in the same
    /// account. Not used for `form` or `calendar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// `card` buttons only: open the other card as a pop-up over this one, or as its own page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenMode>,
    /// Only show between these dates (a sale, an event). Hidden outside them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<ShowWindow>,
    /// UTM tags for this button only. Each one set here replaces the card's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm: Option<Utm>,
}

/// When a button or link row shows. `YYYY-MM-DD` (the whole day, in the card's time zone
/// offset if given as RFC 3339, else UTC) or a full RFC 3339 time.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// UTM tags added to outgoing web links (never to phone, text, email or map links, and never
/// over a tag the link already has).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Utm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medium: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

impl Utm {
    pub fn is_empty(&self) -> bool {
        self.pairs().is_empty()
    }
    /// `(utm_source, value)` pairs that are set, in the usual order.
    pub fn pairs(&self) -> Vec<(&'static str, &str)> {
        [("utm_source", &self.source), ("utm_medium", &self.medium), ("utm_campaign", &self.campaign), ("utm_term", &self.term), ("utm_content", &self.content)]
            .into_iter()
            .filter_map(|(k, v)| v.as_deref().filter(|v| !v.is_empty()).map(|v| (k, v)))
            .collect()
    }
    /// This button's tags over the card's: a field set here wins.
    pub fn over(&self, base: &Utm) -> Utm {
        Utm {
            source: self.source.clone().or_else(|| base.source.clone()),
            medium: self.medium.clone().or_else(|| base.medium.clone()),
            campaign: self.campaign.clone().or_else(|| base.campaign.clone()),
            term: self.term.clone().or_else(|| base.term.clone()),
            content: self.content.clone().or_else(|| base.content.clone()),
        }
    }
    pub fn fields_mut(&mut self) -> [(&'static str, &mut Option<String>); 5] {
        [("source", &mut self.source), ("medium", &mut self.medium), ("campaign", &mut self.campaign), ("term", &mut self.term), ("content", &mut self.content)]
    }
}

/// The card's look choices besides colour: a short list, so every card stays tidy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Typeface {
    /// Clean system sans (fast, no download).
    Modern,
    /// Book serif headings.
    Classic,
    Inter,
    Poppins,
    Montserrat,
    PlayfairDisplay,
    DmSerifDisplay,
    SpaceGrotesk,
}

impl Typeface {
    pub const ALL: [Typeface; 8] = [Typeface::Modern, Typeface::Classic, Typeface::Inter, Typeface::Poppins, Typeface::Montserrat, Typeface::PlayfairDisplay, Typeface::DmSerifDisplay, Typeface::SpaceGrotesk];
    pub fn label(self) -> &'static str {
        match self {
            Typeface::Modern => "Modern",
            Typeface::Classic => "Classic",
            Typeface::Inter => "Inter",
            Typeface::Poppins => "Poppins",
            Typeface::Montserrat => "Montserrat",
            Typeface::PlayfairDisplay => "Playfair Display",
            Typeface::DmSerifDisplay => "DM Serif Display",
            Typeface::SpaceGrotesk => "Space Grotesk",
        }
    }
    /// (heading stack, body stack, Google Fonts family query or None).
    pub fn stacks(self) -> (&'static str, &'static str, Option<&'static str>) {
        const SANS: &str = "ui-sans-serif, system-ui, -apple-system, \"Segoe UI\", Roboto, Arial, sans-serif";
        const SERIF: &str = "\"Iowan Old Style\", \"Palatino Linotype\", Palatino, Georgia, serif";
        match self {
            Typeface::Modern => (SANS, SANS, None),
            Typeface::Classic => (SERIF, SANS, None),
            Typeface::Inter => ("Inter, ui-sans-serif, system-ui, sans-serif", "Inter, ui-sans-serif, system-ui, sans-serif", Some("Inter:wght@400;600;700")),
            Typeface::Poppins => ("Poppins, ui-sans-serif, system-ui, sans-serif", "Poppins, ui-sans-serif, system-ui, sans-serif", Some("Poppins:wght@400;600;700")),
            Typeface::Montserrat => ("Montserrat, ui-sans-serif, system-ui, sans-serif", "Montserrat, ui-sans-serif, system-ui, sans-serif", Some("Montserrat:wght@400;600;700")),
            Typeface::PlayfairDisplay => ("\"Playfair Display\", Georgia, serif", SANS, Some("Playfair+Display:wght@600;700")),
            Typeface::DmSerifDisplay => ("\"DM Serif Display\", Georgia, serif", SANS, Some("DM+Serif+Display")),
            Typeface::SpaceGrotesk => ("\"Space Grotesk\", ui-sans-serif, sans-serif", "\"Space Grotesk\", ui-sans-serif, sans-serif", Some("Space+Grotesk:wght@400;600;700")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ButtonShape {
    /// The theme's own corners.
    #[default]
    Rounded,
    Pill,
    Square,
}

/// What shows when the card's link is sent in a text or posted (link preview).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    /// Defaults to the name and title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 1200 x 630 works best. Defaults to the cover or photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
}

impl Share {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.description.is_none() && self.image_url.is_none()
    }
}

/// How a linked card opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OpenMode {
    /// A sheet over the current card. Closing it brings you back.
    #[default]
    Popup,
    /// Goes to the other card's page.
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Link,
    Call,
    Text,
    Whatsapp,
    Email,
    Book,
    /// Opens the card's lead form.
    Form,
    Download,
    AppStore,
    PlayStore,
    /// Opens another card from the same account (RSVP, pitch form, thank you...).
    Card,
    /// Downloads the event's calendar file. Needs an `event` block on the card.
    Calendar,
    /// Links out to an IncentiveSwift campaign. `value` = the campaign id, picked from the
    /// account's IncentiveSwift campaigns (Integration Center). The visitor fills in
    /// IncentiveSwift's own claim page, so they only fill one form.
    Reward,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub kind: ContactKind,
    /// Phone, email, URL or map link, by kind. A map link is only ever shown as "Directions".
    pub value: String,
    /// Optional row title. Defaults: Call, Text, Email, Website, Book a time, Directions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactKind {
    Call,
    Text,
    Whatsapp,
    Email,
    Website,
    Book,
    Directions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkRow {
    pub title: String,
    /// A web link. Leave empty when `card` is set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Or: the id of another card in the same account. The row opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Picked from a fixed set; empty = chosen from the link (globe, play, cart...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    /// At most one link per card is highlighted. Same size as the others.
    #[serde(default, skip_serializing_if = "is_false")]
    pub featured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<ShowWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm: Option<Utm>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    Link,
    Globe,
    Phone,
    Chat,
    Mail,
    Calendar,
    Map,
    Download,
    Play,
    Music,
    Mic,
    Book,
    Cart,
    Star,
    Gift,
    Briefcase,
    User,
    Chart,
    Sparkle,
    Heart,
    Ticket,
    Home,
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SocialStyle {
    /// A centred row of equal round icons.
    #[default]
    Icons,
    /// One link row per network, with the handle under the name.
    Rows,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Social {
    pub network: Network,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Linkedin,
    X,
    Instagram,
    Facebook,
    Tiktok,
    Youtube,
    Threads,
    Github,
    Pinterest,
    Spotify,
    AppleMusic,
    Soundcloud,
    ApplePodcasts,
    Twitch,
    Discord,
    Telegram,
    Medium,
    Substack,
    Behance,
    Dribbble,
    Zillow,
    Realtor,
    ProductHunt,
    Google,
    Yelp,
}

impl Network {
    pub fn label(self) -> &'static str {
        match self {
            Network::Linkedin => "LinkedIn",
            Network::X => "X",
            Network::Instagram => "Instagram",
            Network::Facebook => "Facebook",
            Network::Tiktok => "TikTok",
            Network::Youtube => "YouTube",
            Network::Threads => "Threads",
            Network::Github => "GitHub",
            Network::Pinterest => "Pinterest",
            Network::Spotify => "Spotify",
            Network::AppleMusic => "Apple Music",
            Network::Soundcloud => "SoundCloud",
            Network::ApplePodcasts => "Apple Podcasts",
            Network::Twitch => "Twitch",
            Network::Discord => "Discord",
            Network::Telegram => "Telegram",
            Network::Medium => "Medium",
            Network::Substack => "Substack",
            Network::Behance => "Behance",
            Network::Dribbble => "Dribbble",
            Network::Zillow => "Zillow",
            Network::Realtor => "Realtor.com",
            Network::ProductHunt => "Product Hunt",
            Network::Google => "Google",
            Network::Yelp => "Yelp",
        }
    }

    /// Short letters for the round icon when the host has no icon set plugged in.
    pub fn monogram(self) -> &'static str {
        match self {
            Network::Linkedin => "Li",
            Network::X => "X",
            Network::Instagram => "Ig",
            Network::Facebook => "Fb",
            Network::Tiktok => "Tt",
            Network::Youtube => "Yt",
            Network::Threads => "Th",
            Network::Github => "Gh",
            Network::Pinterest => "Pi",
            Network::Spotify => "Sp",
            Network::AppleMusic => "Am",
            Network::Soundcloud => "Sc",
            Network::ApplePodcasts => "Po",
            Network::Twitch => "Tw",
            Network::Discord => "Di",
            Network::Telegram => "Te",
            Network::Medium => "Me",
            Network::Substack => "Su",
            Network::Behance => "Be",
            Network::Dribbble => "Dr",
            Network::Zillow => "Zi",
            Network::Realtor => "Re",
            Network::ProductHunt => "Ph",
            Network::Google => "G",
            Network::Yelp => "Ye",
        }
    }

    pub const ALL: [Network; 25] = [
        Network::Linkedin, Network::X, Network::Instagram, Network::Facebook, Network::Tiktok, Network::Youtube,
        Network::Threads, Network::Github, Network::Pinterest, Network::Spotify, Network::AppleMusic, Network::Soundcloud,
        Network::ApplePodcasts, Network::Twitch, Network::Discord, Network::Telegram, Network::Medium, Network::Substack,
        Network::Behance, Network::Dribbble, Network::Zillow, Network::Realtor, Network::ProductHunt, Network::Google, Network::Yelp,
    ];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeadForm {
    /// Sheet title and inline heading, e.g. "Get a call back".
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<String>,
    /// Submit button. Defaults to the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(default)]
    pub fields: FormFields,
    /// Consent line next to the checkbox. Required when the phone field is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<String>,
    /// After a successful send, open this card (the account's Thank You card). Same account only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thank_you: Option<String>,
}

/// The fields a form can ask for. A fixed set, always in this order:
/// name, email, phone, company, guests, topic, link, message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormFields {
    #[serde(default = "yes")]
    pub name: bool,
    #[serde(default = "yes")]
    pub email: bool,
    #[serde(default)]
    pub phone: bool,
    #[serde(default)]
    pub message: bool,
    /// Company or organisation.
    #[serde(default, skip_serializing_if = "is_false")]
    pub company: bool,
    /// RSVP: "How many people, including you?" 1 to `max_guests`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub guests: bool,
    #[serde(default = "default_max_guests")]
    pub max_guests: u8,
    /// A short one-line answer, e.g. "What are you pitching?".
    #[serde(default, skip_serializing_if = "is_false")]
    pub topic: bool,
    /// A link, e.g. "Deck or website".
    #[serde(default, skip_serializing_if = "is_false")]
    pub link: bool,
    /// Wording for the topic, link and message fields. Defaults: "Topic", "Link", "Message".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_label: Option<String>,
}

fn default_max_guests() -> u8 {
    6
}

impl Default for FormFields {
    fn default() -> Self {
        FormFields {
            name: true,
            email: true,
            phone: false,
            message: false,
            company: false,
            guests: false,
            max_guests: 6,
            topic: false,
            link: false,
            topic_label: None,
            link_label: None,
            message_label: None,
        }
    }
}

// ------------------------------------------------------------------ blocks

/// One content block. `type` picks the kind; the template decides where it sits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Stats(Stats),
    Tags(Tags),
    Features(Features),
    Gallery(Gallery),
    Media(Media),
    Schedule(Schedule),
    Countdown(Countdown),
    Offer(Offer),
    Pricing(Pricing),
    Testimonials(Testimonials),
    Logos(Logos),
    People(People),
    Steps(Steps),
    Faq(Faq),
    Products(Products),
    Progress(Progress),
    Rating(Rating),
    Quiz(Quiz),
    RoiCalculator(RoiCalculator),
    /// Date, time and place of an event, with Add to calendar.
    Event(Event),
    /// A reward someone claims with their email. The code comes from IncentiveSwift.
    Claim(Claim),
    /// "How was it?" Happy: Google review link. Unhappy: a private note to the owner, and
    /// the Google link is still offered (Google's rules don't allow hiding it).
    Review(Review),
    /// Door check-in for an RSVP card. Guests scan the door QR and check in with their email.
    CheckIn(CheckIn),
    /// Next open times from the CoreSwift calendar, and a link to all of them.
    Booking(Booking),
    /// Where the lead form sits on templates that show it inline. Content comes from `form`.
    Form(FormSpot),
}

/// The kind of a block, without its content. Templates list these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Stats,
    Tags,
    Features,
    Gallery,
    Media,
    Schedule,
    Countdown,
    Offer,
    Pricing,
    Testimonials,
    Logos,
    People,
    Steps,
    Faq,
    Products,
    Progress,
    Rating,
    Quiz,
    RoiCalculator,
    Event,
    Claim,
    Review,
    CheckIn,
    Booking,
    Form,
}

impl BlockKind {
    pub const ALL: [BlockKind; 25] = [
        BlockKind::Event,
        BlockKind::Claim,
        BlockKind::Review,
        BlockKind::CheckIn,
        BlockKind::Booking,
        BlockKind::Rating,
        BlockKind::Countdown,
        BlockKind::Offer,
        BlockKind::Stats,
        BlockKind::Progress,
        BlockKind::Tags,
        BlockKind::Media,
        BlockKind::Features,
        BlockKind::Products,
        BlockKind::Gallery,
        BlockKind::Schedule,
        BlockKind::Steps,
        BlockKind::People,
        BlockKind::Pricing,
        BlockKind::Quiz,
        BlockKind::RoiCalculator,
        BlockKind::Testimonials,
        BlockKind::Logos,
        BlockKind::Faq,
        BlockKind::Form,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::Stats => "stats",
            BlockKind::Tags => "tags",
            BlockKind::Features => "features",
            BlockKind::Gallery => "gallery",
            BlockKind::Media => "media",
            BlockKind::Schedule => "schedule",
            BlockKind::Countdown => "countdown",
            BlockKind::Offer => "offer",
            BlockKind::Pricing => "pricing",
            BlockKind::Testimonials => "testimonials",
            BlockKind::Logos => "logos",
            BlockKind::People => "people",
            BlockKind::Steps => "steps",
            BlockKind::Faq => "faq",
            BlockKind::Products => "products",
            BlockKind::Progress => "progress",
            BlockKind::Rating => "rating",
            BlockKind::Quiz => "quiz",
            BlockKind::RoiCalculator => "roi_calculator",
            BlockKind::Event => "event",
            BlockKind::Claim => "claim",
            BlockKind::Review => "review",
            BlockKind::CheckIn => "check_in",
            BlockKind::Booking => "booking",
            BlockKind::Form => "form",
        }
    }
}

impl Block {
    pub fn kind(&self) -> BlockKind {
        match self {
            Block::Stats(_) => BlockKind::Stats,
            Block::Tags(_) => BlockKind::Tags,
            Block::Features(_) => BlockKind::Features,
            Block::Gallery(_) => BlockKind::Gallery,
            Block::Media(_) => BlockKind::Media,
            Block::Schedule(_) => BlockKind::Schedule,
            Block::Countdown(_) => BlockKind::Countdown,
            Block::Offer(_) => BlockKind::Offer,
            Block::Pricing(_) => BlockKind::Pricing,
            Block::Testimonials(_) => BlockKind::Testimonials,
            Block::Logos(_) => BlockKind::Logos,
            Block::People(_) => BlockKind::People,
            Block::Steps(_) => BlockKind::Steps,
            Block::Faq(_) => BlockKind::Faq,
            Block::Products(_) => BlockKind::Products,
            Block::Progress(_) => BlockKind::Progress,
            Block::Rating(_) => BlockKind::Rating,
            Block::Quiz(_) => BlockKind::Quiz,
            Block::RoiCalculator(_) => BlockKind::RoiCalculator,
            Block::Event(_) => BlockKind::Event,
            Block::Claim(_) => BlockKind::Claim,
            Block::Review(_) => BlockKind::Review,
            Block::CheckIn(_) => BlockKind::CheckIn,
            Block::Booking(_) => BlockKind::Booking,
            Block::Form(_) => BlockKind::Form,
        }
    }
}

macro_rules! titled {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            /// Small section heading. Optional; the template has a sensible default.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub title: Option<String>,
            $($(#[$fm])* pub $f: $t),*
        }
    };
}

titled!(
    /// Up to 4 numbers: "$2.1M raised", "12 yrs", "4.9 rating".
    Stats { items: Vec<Stat> }
);
titled!(Tags { items: Vec<String> });
titled!(Features { items: Vec<Feature> });
titled!(Gallery { items: Vec<Image> });
titled!(
    /// YouTube, Vimeo, Spotify, SoundCloud or Apple link. Embedded where the service allows.
    Media { url: String }
);
titled!(Schedule { items: Vec<Slot> });
titled!(
    /// `ends_at` as RFC 3339, e.g. `2027-02-01T18:00:00-05:00`.
    Countdown { ends_at: String, #[serde(default, skip_serializing_if = "Option::is_none")] label: Option<String> }
);
titled!(
    /// The card owner's own offer price, e.g. a flash sale. Text as written by the owner.
    Offer {
        price_now: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] price_was: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] note: Option<String>
    }
);
titled!(Pricing { items: Vec<Tier> });
titled!(Testimonials { items: Vec<Quote> });
titled!(Logos { items: Vec<Image> });
titled!(People { items: Vec<Person> });
titled!(Steps { items: Vec<Step> });
titled!(Faq { items: Vec<Qa> });
titled!(Products { items: Vec<Product> });
titled!(
    Progress {
        current: f64,
        goal: f64,
        /// e.g. "$" for money, empty for people or steps.
        #[serde(default, skip_serializing_if = "Option::is_none")] prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] label: Option<String>
    }
);
titled!(
    Rating {
        stars: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")] count: Option<u32>,
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] url: Option<String>
    }
);
titled!(
    Quiz {
        question: String,
        options: Vec<String>,
        /// Where each answer goes; `?answer=N` is added.
        url: String
    }
);
titled!(
    RoiCalculator {
        #[serde(default = "default_currency")] currency: String,
        #[serde(default = "default_leads")] leads_per_month: u32,
        #[serde(default = "default_close")] close_rate_pct: f32,
        #[serde(default = "default_deal")] deal_value: u32
    }
);

titled!(
    /// When and where. `starts_at` / `ends_at` as RFC 3339 with the offset, e.g.
    /// `2027-03-12T18:30:00-05:00`. The place is a venue name and city, never a street
    /// address; give `map_url` for directions and `online_url` for a stream.
    Event {
        starts_at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] ends_at: Option<String>,
        /// What people see next to the time, e.g. "Eastern". Optional.
        #[serde(default, skip_serializing_if = "Option::is_none")] time_zone_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] venue: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] map_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] online_url: Option<String>,
        /// RSVP by, shown under the time ("RSVP by Mar 5").
        #[serde(default, skip_serializing_if = "Option::is_none")] rsvp_by: Option<String>,
        /// Seats left or capacity text, e.g. "40 seats".
        #[serde(default, skip_serializing_if = "Option::is_none")] capacity: Option<String>
    }
);

titled!(
    /// The owner's reward, e.g. "20% off your first visit", with a "Claim my reward" button
    /// that links out to the IncentiveSwift campaign. No form on the card: the visitor fills
    /// in IncentiveSwift's claim page once, and the lead comes back to FunnelSwift from there.
    Claim {
        reward: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] details: Option<String>,
        /// "Ends Feb 28". Text as the owner wrote it.
        #[serde(default, skip_serializing_if = "Option::is_none")] expires: Option<String>,
        /// The IncentiveSwift campaign id (picked from the Integration Center dropdown).
        campaign_id: String,
        /// Button label. Default "Claim my reward".
        #[serde(default, skip_serializing_if = "Option::is_none")] button: Option<String>
    }
);
titled!(
    Review {
        question: String,
        /// The business's Google review link (g.page/r/.../review or search.google.com/local/writereview).
        review_url: String,
        /// Stars at or above this go to Google first. Default 4.
        #[serde(default = "default_threshold")] threshold: u8
    }
);
titled!(
    /// Check-in for the RSVP card `rsvp_card` (a card id in the same account).
    CheckIn {
        rsvp_card: String,
        /// Let people without an RSVP check in as walk-ins.
        #[serde(default)] allow_walk_in: bool
    }
);
titled!(
    /// A CoreSwift calendar. The host turns it into the next open times and the booking page.
    Booking {
        calendar_id: String,
        /// "30 minutes", shown with the times.
        #[serde(default, skip_serializing_if = "Option::is_none")] duration_label: Option<String>
    }
);

fn default_threshold() -> u8 {
    4
}

fn default_currency() -> String {
    "$".into()
}
fn default_leads() -> u32 {
    100
}
fn default_close() -> f32 {
    10.0
}
fn default_deal() -> u32 {
    1500
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct FormSpot {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stat {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub url: String,
    #[serde(default)]
    pub alt: String,
    /// Optional caption ("Before", "After", "Kitchen").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub when: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub name: String,
    pub price: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub highlight: bool,
    /// Where "Choose <name>" goes. Empty = the main button's target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub quote: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Qa {
    pub q: String,
    pub a: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// Brand colours for every part of the card. Each is a hex colour or left empty (theme's own).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    /// Page background, top of the gradient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_top: Option<String>,
    /// Page background, bottom of the gradient. Same as top for a flat colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_bottom: Option<String>,
    /// Card and section panels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// Main button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_text: Option<String>,
    /// Other buttons and rows (contact rows, links, Save contact).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_text: Option<String>,
    /// Name and section headings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// Body text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Icons in rows and tiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Main button fades to this colour (from `button`). Empty = the theme's own sheen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_2: Option<String>,
    /// The two soft glows behind the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow_a: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow_b: Option<String>,
    /// Outline of panels and rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    /// How solid the panels are, 40 (very see-through) to 100 (solid). Theme default 84.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_opacity: Option<u8>,
    /// Shadow strength under panels and rows, 0 (none) to 100. Theme default 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<u8>,
}

impl Colors {
    /// These colours on top of `base`: every field set here wins, the rest come from `base`.
    pub fn over(&self, base: &Colors) -> Colors {
        let mut out = base.clone();
        for ((_, dst), (_, src)) in out.fields_mut().into_iter().zip(self.fields()) {
            if src.is_some() {
                *dst = src.clone();
            }
        }
        if self.panel_opacity.is_some() {
            out.panel_opacity = self.panel_opacity;
        }
        if self.shadow.is_some() {
            out.shadow = self.shadow;
        }
        out
    }
    /// The colour (hex) fields, in the editor's order. `panel_opacity` and `shadow` are numbers.
    pub const FIELDS: [&'static str; 14] = ["page_top", "page_bottom", "glow_a", "glow_b", "surface", "border", "button", "button_2", "button_text", "secondary", "secondary_text", "heading", "text", "icon"];
    pub fn is_empty(&self) -> bool {
        self.fields().iter().all(|(_, v)| v.is_none()) && self.panel_opacity.is_none() && self.shadow.is_none()
    }
    pub fn fields(&self) -> [(&'static str, &Option<String>); 14] {
        [
            ("page_top", &self.page_top),
            ("page_bottom", &self.page_bottom),
            ("surface", &self.surface),
            ("button", &self.button),
            ("button_text", &self.button_text),
            ("secondary", &self.secondary),
            ("secondary_text", &self.secondary_text),
            ("heading", &self.heading),
            ("text", &self.text),
            ("icon", &self.icon),
            ("button_2", &self.button_2),
            ("glow_a", &self.glow_a),
            ("glow_b", &self.glow_b),
            ("border", &self.border),
        ]
    }
    pub fn fields_mut(&mut self) -> [(&'static str, &mut Option<String>); 14] {
        [
            ("page_top", &mut self.page_top),
            ("page_bottom", &mut self.page_bottom),
            ("surface", &mut self.surface),
            ("button", &mut self.button),
            ("button_text", &mut self.button_text),
            ("secondary", &mut self.secondary),
            ("secondary_text", &mut self.secondary_text),
            ("heading", &mut self.heading),
            ("text", &mut self.text),
            ("icon", &mut self.icon),
            ("button_2", &mut self.button_2),
            ("glow_a", &mut self.glow_a),
            ("glow_b", &mut self.glow_b),
            ("border", &mut self.border),
        ]
    }
    /// Plain name for the editor's Colours panel.
    pub fn label(field: &str) -> &'static str {
        match field {
            "page_top" => "Page background (top)",
            "page_bottom" => "Page background (bottom)",
            "surface" => "Cards and sections",
            "button" => "Main button",
            "button_text" => "Main button text",
            "secondary" => "Other buttons and rows",
            "secondary_text" => "Other buttons and rows text",
            "heading" => "Name and headings",
            "text" => "Body text",
            "icon" => "Icons",
            "button_2" => "Main button fades to",
            "glow_a" => "Glow behind the card (1)",
            "glow_b" => "Glow behind the card (2)",
            "border" => "Outlines",
            "panel_opacity" => "Panels: see-through to solid",
            "shadow" => "Shadow strength",
            _ => "Colour",
        }
    }
}

/// Age gate: a yes/no screen before the card. Self-confirmed only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgeGate {
    #[serde(rename = "18")]
    Over18,
    #[serde(rename = "21")]
    Over21,
}

impl AgeGate {
    pub fn years(self) -> u8 {
        match self {
            AgeGate::Over18 => 18,
            AgeGate::Over21 => 21,
        }
    }
}

/// Per-card legal text (plain text: `# ` headings, `- ` lists, blank lines between paragraphs).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Legal {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<String>,
}

impl Legal {
    pub fn is_empty(&self) -> bool {
        self.privacy.is_none() && self.terms.is_none()
    }
}

/// An account's brand palette: 2 or 3 hex colours, entered once and used by every card.
pub fn clean_palette(v: &[String]) -> Result<Vec<String>, String> {
    let out: Vec<String> = v.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).map(String::from).collect();
    if out.is_empty() {
        return Ok(out);
    }
    if !(2..=3).contains(&out.len()) {
        return Err("Use 2 or 3 brand colours.".into());
    }
    out.iter()
        .map(|h| crate::theme::Rgb::parse(h).map(|c| c.hex()).ok_or_else(|| format!("{h} isn't a hex colour, like #1a7f99.")))
        .collect()
}
