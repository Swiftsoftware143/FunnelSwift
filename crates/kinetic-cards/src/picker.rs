//! The "+ Add" picker in the card editor: one list of things an owner can add, in four groups.
//! Each pick lands in a fixed section of the locked layout (a contact row, a link row, a block,
//! a social icon, the form), so the editor never places anything itself. `apply` makes the
//! change; the full `validate` still runs on save, so every value is checked the same way.

use serde::{Deserialize, Serialize};

use crate::catalog::{FormPlacement, TemplateDef};
use crate::model::*;
use crate::validate::Problem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Contact,
    LinksMedia,
    YourCards,
    Selling,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Contact, Group::LinksMedia, Group::YourCards, Group::Selling];
    pub fn label(self) -> &'static str {
        match self {
            Group::Contact => "Contact",
            Group::LinksMedia => "Links and media",
            Group::YourCards => "Your own cards and apps",
            Group::Selling => "Selling",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    Call,
    Text,
    Email,
    Whatsapp,
    SaveContact,
    Website,
    Video,
    Audio,
    FileDownload,
    SocialIcon,
    OpenCard,
    BookCall,
    CallBack,
    ClaimReward,
    LeaveReview,
    BuyOrPay,
    Directions,
}

/// What the editor asks for before adding an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// Nothing to type.
    None,
    Phone,
    Email,
    /// A web link.
    Url,
    /// A YouTube/Vimeo/Spotify/SoundCloud/Apple link or an uploaded .mp4/.mp3 file link.
    MediaUrl,
    /// Google Maps or Apple Maps link (never a typed address).
    MapUrl,
    /// One of the account's cards (`account_cards`).
    Card,
    /// One of the account's Review Request cards.
    ReviewCard,
    /// The CoreSwift calendar id.
    Calendar,
    /// An IncentiveSwift campaign (`GET {api}/integrations/incentiveswift`).
    Campaign,
    /// A network plus its profile link.
    Social,
}

impl Item {
    pub const ALL: [Item; 17] = [
        Item::Call,
        Item::Text,
        Item::Email,
        Item::Whatsapp,
        Item::SaveContact,
        Item::Website,
        Item::Video,
        Item::Audio,
        Item::FileDownload,
        Item::SocialIcon,
        Item::OpenCard,
        Item::BookCall,
        Item::CallBack,
        Item::ClaimReward,
        Item::LeaveReview,
        Item::BuyOrPay,
        Item::Directions,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Item::Call => "call",
            Item::Text => "text",
            Item::Email => "email",
            Item::Whatsapp => "whatsapp",
            Item::SaveContact => "save_contact",
            Item::Website => "website",
            Item::Video => "video",
            Item::Audio => "audio",
            Item::FileDownload => "file_download",
            Item::SocialIcon => "social_icon",
            Item::OpenCard => "open_card",
            Item::BookCall => "book_call",
            Item::CallBack => "call_back",
            Item::ClaimReward => "claim_reward",
            Item::LeaveReview => "leave_review",
            Item::BuyOrPay => "buy_or_pay",
            Item::Directions => "directions",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Item::Call => "Call",
            Item::Text => "Text",
            Item::Email => "Email",
            Item::Whatsapp => "WhatsApp",
            Item::SaveContact => "Save contact",
            Item::Website => "Website link",
            Item::Video => "Video",
            Item::Audio => "Audio",
            Item::FileDownload => "File download",
            Item::SocialIcon => "Social icons",
            Item::OpenCard => "Open card",
            Item::BookCall => "Book a call",
            Item::CallBack => "Get a call back",
            Item::ClaimReward => "Claim reward",
            Item::LeaveReview => "Leave a review",
            Item::BuyOrPay => "Buy or pay",
            Item::Directions => "Directions",
        }
    }

    /// One line under the label in the picker.
    pub fn help(self) -> &'static str {
        match self {
            Item::Call => "Taps to dial.",
            Item::Text => "Opens a text message.",
            Item::Email => "Opens a new email.",
            Item::Whatsapp => "Opens a WhatsApp chat.",
            Item::SaveContact => "Downloads your contact file. Always at the bottom.",
            Item::Website => "Any web address.",
            Item::Video => "YouTube, Vimeo or an uploaded video, played on the card.",
            Item::Audio => "A podcast episode or song player.",
            Item::FileDownload => "A PDF, menu, price sheet or CV.",
            Item::SocialIcon => "Small round icons. Only the ones you fill in show.",
            Item::OpenCard => "Opens another of your cards as a pop-up or a page.",
            Item::BookCall => "Your open times from the CoreSwift calendar.",
            Item::CallBack => "A short form that sends their number to you.",
            Item::ClaimReward => "Links to your IncentiveSwift campaign.",
            Item::LeaveReview => "Opens your review request card.",
            Item::BuyOrPay => "A checkout link for a product or deposit.",
            Item::Directions => "Opens maps to a meeting spot. Never a home address.",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Item::Call | Item::Text | Item::Email | Item::Whatsapp | Item::SaveContact => Group::Contact,
            Item::Website | Item::Video | Item::Audio | Item::FileDownload | Item::SocialIcon => Group::LinksMedia,
            Item::OpenCard | Item::BookCall | Item::CallBack | Item::ClaimReward | Item::LeaveReview => Group::YourCards,
            Item::BuyOrPay | Item::Directions => Group::Selling,
        }
    }

    pub fn ask(self) -> Ask {
        match self {
            Item::Call | Item::Text | Item::Whatsapp => Ask::Phone,
            Item::Email => Ask::Email,
            Item::SaveContact | Item::CallBack => Ask::None,
            Item::Website | Item::FileDownload | Item::BuyOrPay => Ask::Url,
            Item::Video | Item::Audio => Ask::MediaUrl,
            Item::SocialIcon => Ask::Social,
            Item::OpenCard => Ask::Card,
            Item::BookCall => Ask::Calendar,
            Item::ClaimReward => Ask::Campaign,
            Item::LeaveReview => Ask::ReviewCard,
            Item::Directions => Ask::MapUrl,
        }
    }

    /// Whether the editor asks for a title too (shown on the row or block).
    pub fn asks_title(self) -> bool {
        matches!(self, Item::Website | Item::FileDownload | Item::OpenCard | Item::BuyOrPay | Item::ClaimReward | Item::Video | Item::Audio | Item::LeaveReview)
    }

    /// The section the item lands in (a `section_order` key, or `save_contact`).
    pub fn section(self) -> &'static str {
        match self {
            Item::Call | Item::Text | Item::Email | Item::Whatsapp | Item::Directions => "contacts",
            Item::SaveContact => "save_contact",
            Item::Website | Item::FileDownload | Item::OpenCard | Item::LeaveReview | Item::BuyOrPay => "links",
            Item::Video | Item::Audio => "media",
            Item::SocialIcon => "socials",
            Item::BookCall => "booking",
            Item::CallBack => "buttons",
            Item::ClaimReward => "claim",
        }
    }

    pub fn from_key(k: &str) -> Option<Item> {
        Item::ALL.into_iter().find(|i| i.key() == k)
    }
}

/// What the owner picked and typed.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub item: String,
    /// Row title, block title or reward text (see `asks_title`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The phone, email, link, card id, calendar id or campaign id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// For a social icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    /// For Open card: pop-up (default) or page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenMode>,
    /// Link rows: only show between these dates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<ShowWindow>,
    /// Link rows: UTM tags for this link (each one replaces the card's default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm: Option<Utm>,
}

/// Whether an item takes show-between dates and its own UTM tags (web link rows).
pub fn takes_link_extras(item: Item) -> bool {
    matches!(item, Item::Website | Item::FileDownload | Item::BuyOrPay | Item::OpenCard | Item::LeaveReview)
}

/// Whether the item can be added to this card right now, and why not.
pub fn availability(c: &CardContent, t: &TemplateDef, item: Item) -> Result<(), &'static str> {
    match item {
        Item::SaveContact if !t.layout.has_save_contact() => Err("Save contact is on business cards only."),
        Item::SaveContact if c.save_contact => Err("Save contact is already on the card, at the bottom."),
        Item::CallBack if c.form.is_some() => Err("This card already has a form."),
        Item::Video | Item::Audio if c.blocks.iter().any(|b| b.kind() == BlockKind::Media) => Err("A card has one player. Remove the one there first."),
        Item::BookCall if c.blocks.iter().any(|b| b.kind() == BlockKind::Booking) => Err("Booking is already on the card."),
        Item::ClaimReward if c.blocks.iter().any(|b| b.kind() == BlockKind::Claim) => Err("A reward is already on the card."),
        _ => Ok(()),
    }
}

/// The picker as the editor shows it, for one card.
pub fn menu(c: &CardContent, t: &TemplateDef) -> serde_json::Value {
    serde_json::json!(Group::ALL
        .iter()
        .map(|g| serde_json::json!({
            "group": g,
            "label": g.label(),
            "items": Item::ALL.iter().filter(|i| i.group() == *g).map(|i| {
                let why = availability(c, t, *i).err();
                serde_json::json!({
                    "key": i.key(), "label": i.label(), "help": i.help(), "ask": i.ask(),
                    "asks_title": i.asks_title(), "section": i.section(),
                    "available": why.is_none(), "why_not": why,
                })
            }).collect::<Vec<_>>(),
        }))
        .collect::<Vec<_>>())
}

fn problem(path: &str, code: &'static str, msg: &str) -> Problem {
    Problem { path: path.into(), code, message: msg.into() }
}

/// Add the pick to the card. Returns the section it landed in. Run `validate` afterwards (the
/// apply endpoint does), which formats and checks the value like any other save.
pub fn apply(c: &mut CardContent, t: &TemplateDef, pick: &Pick) -> Result<&'static str, Problem> {
    let item = Item::from_key(pick.item.trim()).ok_or_else(|| problem("item", "unknown_item", "That isn't in the picker."))?;
    availability(c, t, item).map_err(|m| problem("item", "not_available", m))?;
    let value = pick.value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let title = pick.title.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let need = |v: &Option<String>, what: &str| v.clone().ok_or_else(|| problem("value", "required", what));
    // Whatever is added lands at the bottom of the middle: pin the current order first, so the
    // template's own order doesn't pull a new block up the card.
    if c.section_order.is_empty() {
        c.section_order = crate::render::expand_order(c, t);
    }
    let (nc, nl) = (c.contacts.len(), c.links.len());
    let (sched, utm) = (pick.schedule.clone().filter(|w| w.from.is_some() || w.until.is_some()), pick.utm.clone().filter(|u| !u.is_empty()));
    let row = |title: String, url: String, card: Option<String>, open: Option<OpenMode>, icon: Icon| {
        let web = !url.is_empty();
        LinkRow { title, url, card, open, description: None, icon: Some(icon), featured: false, schedule: sched.clone(), utm: if web { utm.clone() } else { None } }
    };
    match item {
        Item::Call | Item::Text | Item::Whatsapp | Item::Email | Item::Directions => {
            let kind = match item {
                Item::Call => ContactKind::Call,
                Item::Text => ContactKind::Text,
                Item::Whatsapp => ContactKind::Whatsapp,
                Item::Email => ContactKind::Email,
                _ => ContactKind::Directions,
            };
            let what = match item {
                Item::Email => "Type the email address.",
                Item::Directions => "Paste a Google Maps or Apple Maps link to the meeting spot.",
                _ => "Type the phone number.",
            };
            c.contacts.push(Contact { kind, value: need(&value, what)?, label: None });
        }
        Item::SaveContact => c.save_contact = true,
        Item::Website => c.links.push(row(title.unwrap_or_else(|| "Website".into()), need(&value, "Paste the web address.")?, None, None, Icon::Globe)),
        Item::FileDownload => c.links.push(row(title.unwrap_or_else(|| "Download".into()), need(&value, "Paste the file's link.")?, None, None, Icon::Download)),
        Item::BuyOrPay => c.links.push(row(title.unwrap_or_else(|| "Buy now".into()), need(&value, "Paste the checkout link.")?, None, None, Icon::Cart)),
        Item::OpenCard => {
            let id = need(&value, "Pick the card to open.")?;
            c.links.push(row(title.ok_or_else(|| problem("title", "required", "Give the row a title, e.g. RSVP to the mixer."))?, String::new(), Some(id), Some(pick.open.unwrap_or_default()), Icon::Link));
        }
        Item::LeaveReview => {
            let id = need(&value, "Pick your review request card.")?;
            c.links.push(row(title.unwrap_or_else(|| "Leave a review".into()), String::new(), Some(id), Some(OpenMode::Popup), Icon::Star));
        }
        Item::Video | Item::Audio => c.blocks.push(Block::Media(Media { title, url: need(&value, "Paste the video or audio link.")? })),
        Item::SocialIcon => {
            let network = pick.network.ok_or_else(|| problem("network", "required", "Pick the network."))?;
            let url = need(&value, "Paste your profile link.")?;
            match c.socials.iter_mut().find(|s| s.network == network) {
                Some(s) => s.url = url,
                None => c.socials.push(Social { network, url }),
            }
        }
        Item::BookCall => c.blocks.push(Block::Booking(Booking { title: Some("Book a call".into()), calendar_id: need(&value, "Pick the CoreSwift calendar.")?, duration_label: None })),
        Item::ClaimReward => c.blocks.push(Block::Claim(Claim {
            title: None,
            reward: title.ok_or_else(|| problem("title", "required", "Say what the reward is, e.g. 20% off your first visit."))?,
            details: None,
            expires: None,
            campaign_id: need(&value, "Pick the IncentiveSwift campaign.")?,
            button: None,
        })),
        Item::CallBack => {
            c.form = Some(LeadForm {
                title: "Get a call back".into(),
                intro: Some("Leave your number and I'll call you back.".into()),
                button: Some("Call me back".into()),
                fields: FormFields { name: true, phone: true, ..Default::default() },
                consent: None, // the standard call/text consent line is added on save
                success: Some("Thanks. I'll call you back soon.".into()),
                thank_you: None,
            });
            if t.form == FormPlacement::Inline {
                if !c.blocks.iter().any(|b| b.kind() == BlockKind::Form) {
                    c.blocks.push(Block::Form(Default::default()));
                }
                push_key(c, "form");
                return Ok("form");
            }
            let a = Action { label: "Get a call back".into(), kind: ActionKind::Form, value: None, open: None, schedule: None, utm: None };
            if c.primary.is_none() {
                c.primary = Some(a);
            } else {
                c.secondary.push(a);
            }
        }
    }
    let key = if c.contacts.len() > nc {
        format!("contacts.{nc}")
    } else if c.links.len() > nl {
        format!("links.{nl}")
    } else {
        item.section().to_string()
    };
    if key != "save_contact" {
        push_key(c, &key);
    }
    Ok(item.section())
}

fn push_key(c: &mut CardContent, key: &str) {
    if !c.section_order.iter().any(|k| k == key) {
        c.section_order.push(key.to_string());
    }
}

/// The editor's × on one entry of `render::expand_order` (a single contact row, a single link
/// row, or a whole section). Removes the content itself and keeps the rest of the order.
pub fn remove(c: &mut CardContent, t: &TemplateDef, key: &str) -> Result<(), Problem> {
    if c.section_order.is_empty() {
        c.section_order = crate::render::expand_order(c, t);
    }
    match crate::render::item_key(key) {
        Some((g, n)) => {
            let len = if g == "contacts" { c.contacts.len() } else { c.links.len() };
            if n >= len {
                return Err(problem("key", "unknown_section", "That row isn't on the card."));
            }
            if g == "contacts" {
                c.contacts.remove(n);
            } else {
                c.links.remove(n);
            }
            // Later rows of the same kind move up one.
            c.section_order = c
                .section_order
                .iter()
                .filter(|k| k.as_str() != key)
                .map(|k| match crate::render::item_key(k) {
                    Some((g2, m)) if g2 == g && m > n => format!("{g}.{}", m - 1),
                    _ => k.clone(),
                })
                .collect();
            return Ok(());
        }
        None => match key {
            "buttons" => {
                c.primary = None;
                c.secondary.clear();
            }
            "contacts" => c.contacts.clear(),
            "links" => c.links.clear(),
            "socials" => c.socials.clear(),
            "save_contact" => c.save_contact = false,
            "form" => {
                c.blocks.retain(|b| b.kind() != BlockKind::Form);
                c.form = None;
                c.secondary.retain(|a| a.kind != ActionKind::Form);
                if c.primary.as_ref().map(|a| a.kind == ActionKind::Form).unwrap_or(false) {
                    c.primary = if c.secondary.is_empty() { None } else { Some(c.secondary.remove(0)) };
                }
            }
            k => {
                let before = c.blocks.len();
                c.blocks.retain(|b| b.kind().as_str() != k);
                if c.blocks.len() == before {
                    return Err(problem("key", "unknown_section", "That section isn't on the card."));
                }
            }
        },
    }
    c.section_order.retain(|k| k != key && !(matches!(key, "contacts" | "links") && k.starts_with(&format!("{key}."))));
    Ok(())
}

/// The values an entry was made from, so the editor can open it for editing. `None` for
/// entries the picker doesn't make (they're edited in their own panel).
pub fn to_pick(c: &CardContent, key: &str) -> Option<Pick> {
    let p = |item: Item, title: Option<String>, value: Option<String>| Pick { item: item.key().into(), title, value, ..Default::default() };
    match crate::render::item_key(key) {
        Some(("contacts", n)) => {
            let x = c.contacts.get(n)?;
            let item = match x.kind {
                ContactKind::Call => Item::Call,
                ContactKind::Text => Item::Text,
                ContactKind::Whatsapp => Item::Whatsapp,
                ContactKind::Email => Item::Email,
                ContactKind::Directions => Item::Directions,
                _ => return None,
            };
            Some(p(item, None, Some(x.value.clone())))
        }
        Some(("links", n)) => {
            let l = c.links.get(n)?;
            let item = match (&l.card, l.icon) {
                (Some(_), Some(Icon::Star)) => Item::LeaveReview,
                (Some(_), _) => Item::OpenCard,
                (None, Some(Icon::Download)) => Item::FileDownload,
                (None, Some(Icon::Cart)) => Item::BuyOrPay,
                _ => Item::Website,
            };
            let value = l.card.clone().or_else(|| Some(l.url.clone()));
            Some(Pick { open: l.open, schedule: l.schedule.clone(), utm: l.utm.clone(), ..p(item, Some(l.title.clone()), value) })
        }
        _ => c.blocks.iter().find(|b| b.kind().as_str() == key).and_then(|b| match b {
            Block::Media(m) => {
                let audio = crate::render::media_file(&m.url) == Some(false) || ["spotify.", "soundcloud.", "podcasts.apple", "music.apple"].iter().any(|h| m.url.contains(h));
                Some(p(if audio { Item::Audio } else { Item::Video }, m.title.clone(), Some(m.url.clone())))
            }
            Block::Booking(x) => Some(p(Item::BookCall, None, Some(x.calendar_id.clone()))),
            Block::Claim(x) => Some(p(Item::ClaimReward, Some(x.reward.clone()), Some(x.campaign_id.clone()))),
            _ => None,
        }),
    }
}

/// Edit one entry in place (the preview redraws as the owner types). The item can change
/// within its section: a Call row can become a WhatsApp row, a website link a checkout link.
pub fn update(c: &mut CardContent, t: &TemplateDef, key: &str, pick: &Pick) -> Result<(), Problem> {
    let item = Item::from_key(pick.item.trim()).ok_or_else(|| problem("item", "unknown_item", "That isn't in the picker."))?;
    let mut tmp = c.clone();
    tmp.contacts.clear();
    tmp.links.clear();
    tmp.section_order = vec!["buttons".into()];
    match crate::render::item_key(key) {
        Some((g, n)) => {
            if item.section() != g {
                return Err(problem("item", "wrong_section", "That can't replace this row. Add it as a new one instead."));
            }
            apply(&mut tmp, t, pick)?;
            if g == "contacts" {
                let x = tmp.contacts.pop().ok_or_else(|| problem("item", "not_available", "That couldn't be made."))?;
                *c.contacts.get_mut(n).ok_or_else(|| problem("key", "unknown_section", "That row isn't on the card."))? = x;
            } else {
                let mut x = tmp.links.pop().ok_or_else(|| problem("item", "not_available", "That couldn't be made."))?;
                let old = c.links.get_mut(n).ok_or_else(|| problem("key", "unknown_section", "That row isn't on the card."))?;
                x.featured = old.featured;
                x.description = old.description.clone();
                *old = x;
            }
        }
        None => {
            if item.section() != key {
                return Err(problem("item", "wrong_section", "That can't replace this section."));
            }
            tmp.blocks.retain(|b| b.kind().as_str() != key);
            apply(&mut tmp, t, pick)?;
            let nb = tmp.blocks.into_iter().find(|b| b.kind().as_str() == key).ok_or_else(|| problem("item", "not_available", "That couldn't be made."))?;
            let slot = c.blocks.iter_mut().find(|b| b.kind().as_str() == key).ok_or_else(|| problem("key", "unknown_section", "That section isn't on the card."))?;
            *slot = nb;
        }
    }
    Ok(())
}
