//! The template library: 54 templates across 5 card types. Each template is data
//! (`templates/catalog.json`) on top of one of 4 locked layouts. A template chooses its header
//! style, how contacts show, which blocks it has and their order, its default theme and its
//! sample content. It can't change spacing, widths or the order of the fixed sections.

use std::collections::HashSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::model::{BlockKind, CardContent};
use crate::theme::ThemeId;

/// The 5 types shown in the Create card picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardType {
    BusinessCard,
    BioLink,
    MicroPage,
    Starter,
    BlankCanvas,
    /// New one-job cards, in three categories after the main ones. All use the Form Page
    /// layout and are usually opened from a bio link or business card as a pop-up.
    /// Events: RSVP, door check-in.
    Events,
    /// Forms & Booking: presenter pitch, book a call.
    FormsBooking,
    /// Offers & Reviews: offer claim, review request.
    OffersReviews,
}

impl CardType {
    /// Picker and library order: the main types first, then Starter and Blank Canvas, then
    /// the new categories.
    pub const ALL: [CardType; 8] = [
        CardType::BusinessCard,
        CardType::BioLink,
        CardType::MicroPage,
        CardType::Starter,
        CardType::BlankCanvas,
        CardType::Events,
        CardType::FormsBooking,
        CardType::OffersReviews,
    ];

    /// True for the 5 original types.
    pub fn is_main(self) -> bool {
        matches!(self, CardType::BusinessCard | CardType::BioLink | CardType::MicroPage | CardType::Starter | CardType::BlankCanvas)
    }

    pub fn label(self) -> &'static str {
        match self {
            CardType::BusinessCard => "Business Card",
            CardType::BioLink => "Bio Link",
            CardType::MicroPage => "Micro Page",
            CardType::Starter => "Starter",
            CardType::BlankCanvas => "Blank Canvas",
            CardType::Events => "Events",
            CardType::FormsBooking => "Forms & Booking",
            CardType::OffersReviews => "Offers & Reviews",
        }
    }
}

/// The 4 locked page layouts. Section order for all of them:
///
/// 1. header  2. main button (+ up to 2 more)  3. contact rows  4. blocks, in the template's
/// order  5. link rows  6. socials  7. Save contact (business cards)  8. footer
///
/// A section with no content is left out and the next one moves up. Nothing else moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    BusinessCard,
    BioLink,
    MicroPage,
    /// Micro Page · Offer: funnels. Form sits inline, offer and countdown up top.
    Offer,
    /// Form Page: header, event details or a short brief, the form, footer. Form inline, always.
    FormPage,
}

impl Layout {
    pub fn as_str(self) -> &'static str {
        match self {
            Layout::BusinessCard => "business_card",
            Layout::BioLink => "bio_link",
            Layout::MicroPage => "micro_page",
            Layout::Offer => "offer",
            Layout::FormPage => "form_page",
        }
    }
    /// Words for the "Claim your own ..." badge.
    pub fn claim_label(self) -> &'static str {
        match self {
            Layout::BusinessCard => "Digital Business Card",
            Layout::BioLink => "Bio Link",
            Layout::MicroPage | Layout::Offer => "Micro Page",
            Layout::FormPage => "Form Page",
        }
    }
    pub fn has_save_contact(self) -> bool {
        self == Layout::BusinessCard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeaderStyle {
    /// Round photo (initials if none).
    Avatar,
    /// Round photo with a glowing accent ring.
    AvatarRing,
    /// Rounded-square headshot.
    Photo,
    /// Frosted panel around the headshot (luxury).
    Glass,
    /// Logo mark instead of a face.
    Logo,
    /// Wide cover image band, photo overlapping its bottom edge. No cover = no band.
    Cover,
    /// Monospace name with a prompt and caret.
    Terminal,
    /// 3D book cover.
    Book,
    /// Square album or show art.
    Album,
    /// Photo with a pulsing "live" ring.
    Live,
    /// App screenshot in a phone frame.
    Phone,
    /// Big headline (micro pages): name is the headline, tagline the sub-headline.
    Hero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContactStyle {
    /// Full-width rows: icon, title, value.
    #[default]
    Rows,
    /// 2-column grid of equal tiles.
    Tiles,
    /// 3 equal one-tap tiles in a row (Call, Directions, Book).
    Quick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GalleryStyle {
    /// Equal squares, 2 per row.
    #[default]
    Grid,
    /// One wide image at a time, swipe for the next.
    Carousel,
    /// Before / after pairs side by side.
    Pairs,
    /// Edge-to-edge portfolio, 1 per row.
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FormPlacement {
    /// Opens as a bottom sheet from the main button.
    #[default]
    Sheet,
    /// Sits on the page where the template's `form` block is.
    Inline,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateDef {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub card_type: CardType,
    pub layout: Layout,
    /// One line for the template picker.
    pub summary: String,
    pub header: HeaderStyle,
    #[serde(default)]
    pub contacts: ContactStyle,
    #[serde(default)]
    pub gallery: GalleryStyle,
    #[serde(default)]
    pub form: FormPlacement,
    /// Allowed blocks, in the order they show. Blank Canvas templates allow all of them.
    pub blocks: Vec<BlockKind>,
    #[serde(default = "default_max_links")]
    pub max_links: usize,
    pub default_theme: ThemeId,
    /// Gentle entrance animation on the header (logo float, ring pulse). Off for people who
    /// ask their phone for reduced motion.
    #[serde(default)]
    pub motion: bool,
    /// Demo content for the picker and gallery. Users start from it.
    pub sample: CardContent,
}

fn default_max_links() -> usize {
    12
}

impl TemplateDef {
    /// Blocks any card can take from the "+ Add" picker, whatever the template lists:
    /// Claim reward (IncentiveSwift), Book a call (CoreSwift) and a video or audio player.
    /// They land at the bottom until moved.
    pub const ANY_CARD: [BlockKind; 3] = [BlockKind::Media, BlockKind::Booking, BlockKind::Claim];
    pub fn allows(&self, k: BlockKind) -> bool {
        self.blocks.contains(&k) || Self::ANY_CARD.contains(&k)
    }
    /// The middle sections the editor lists (movable), in the template's order. A form shown
    /// as a pop-up sheet isn't a section (its button is), so it's left out then.
    pub fn sections(&self) -> Vec<String> {
        let mut v = vec!["buttons".to_string(), "contacts".to_string()];
        v.extend(self.addable().into_iter().filter(|k| *k != BlockKind::Form || self.form == FormPlacement::Inline).map(|k| k.as_str().to_string()));
        v.push("links".into());
        v.push("socials".into());
        v
    }
    /// The blocks an owner can add to this card, in the template's order.
    pub fn addable(&self) -> Vec<BlockKind> {
        let mut v = self.blocks.clone();
        for k in Self::ANY_CARD {
            if !v.contains(&k) {
                v.push(k);
            }
        }
        v
    }
    /// Position of a block kind in this template's order (for sorting).
    pub fn block_rank(&self, k: BlockKind) -> usize {
        self.blocks.iter().position(|b| *b == k).unwrap_or(usize::MAX)
    }
}

const CATALOG_JSON: &str = include_str!("../templates/catalog.json");

#[derive(Deserialize)]
struct CatalogFile {
    templates: Vec<TemplateDef>,
}

/// All templates, in picker order. Parsed once; a broken catalog fails at start-up.
pub fn templates() -> &'static [TemplateDef] {
    static CELL: OnceLock<Vec<TemplateDef>> = OnceLock::new();
    CELL.get_or_init(|| {
        let file: CatalogFile = serde_json::from_str(CATALOG_JSON).expect("templates/catalog.json is not valid");
        let mut out = file.templates;
        for t in &mut out {
            t.sample.template = t.id.clone();
            if t.card_type == CardType::BlankCanvas {
                t.blocks = BlockKind::ALL.to_vec();
            }
        }
        let mut seen = HashSet::new();
        for t in &out {
            assert!(seen.insert(t.id.clone()), "duplicate template id {}", t.id);
        }
        out
    })
}

pub fn template(id: &str) -> Option<&'static TemplateDef> {
    templates().iter().find(|t| t.id == id)
}

/// Templates grouped by type, in picker order (`CardType::ALL`, then catalog order).
pub fn library() -> Vec<(CardType, Vec<&'static TemplateDef>)> {
    CardType::ALL.iter().map(|t| (*t, templates_of(*t).collect())).collect()
}

pub fn templates_of(card_type: CardType) -> impl Iterator<Item = &'static TemplateDef> {
    templates().iter().filter(move |t| t.card_type == card_type)
}
