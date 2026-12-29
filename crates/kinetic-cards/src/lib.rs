//! # kinetic-cards
//!
//! One locked layout for every FunnelSwift Kinetic card, whoever makes it: the editor, a user
//! through the API, or an agent. The format is hard-wired; only the content changes.
//!
//! * `catalog` holds the 5 card types and all 54 templates (ids unchanged) as data.
//! * `theme` holds the 8 themes as tokens, plus brand-colour handling with contrast checks.
//! * `model` is what a card can say. It has no layout or style fields.
//! * `validate` is the API gate: slots only, one of each action, no street addresses,
//!   phones formatted.
//! * `render` turns content into the public page (server-side, mobile-first, no inline styles).
//! * `vcard` is the Save contact file; `ics` is Add to calendar.
//! * Cards can open other cards of the same account (pop-up or page): RSVP, pitch forms,
//!   thank-you pages. `validate` checks they're in the account and never loop.
//! * `picker` is the editor's "+ Add" list (Contact, Links and media, Your own cards and apps,
//!   Selling); each pick lands in a fixed section.
//! * `legacy` converts today's cards to the new content, keeping template id and content.
//! * `http` (features `axum07` or `axum08`) has the routes, behind the `KineticHost` trait.
//!
//! Features ship on: once the routes are mounted, every card renders on the new layout.

pub mod catalog;
pub mod ics;
pub mod legacy;
pub mod legal;
pub mod model;
pub mod picker;
pub mod render;
pub mod theme;
pub mod validate;
pub mod vcard;

#[cfg(all(feature = "axum07", feature = "axum08"))]
compile_error!("kinetic-cards: enable only one of `axum07` or `axum08`");

#[cfg(feature = "axum07")]
pub use axum07 as axum;
#[cfg(feature = "axum08")]
pub use axum08 as axum;

#[cfg(any(feature = "axum07", feature = "axum08"))]
pub mod http;

pub use catalog::{template, templates, CardType, Layout, TemplateDef};
pub use model::CardContent;
pub use render::{render_page, stylesheet, Assets, RenderOptions};
pub use theme::ThemeId;
pub use validate::{card_refs, validate, validate_json, validate_str, CardSummary, Checked, Ctx, Problem};
pub use render::LinkedCard;

/// Bump when the layout changes, so stored pages and caches can tell.
pub const LAYOUT_VERSION: u16 = 2;
