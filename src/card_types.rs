//! THE value space of `kinetic_cards.template_type` — decided ONCE, here.
//!
//! ## Decision (kanban t_747b4dd6, 2026-09-25)
//!
//! `kinetic_cards.template_type` stores the **card type** (the card kind), written in the
//! UNDERSCORE ids the card editor's *Template Type* select declares — the list below, which is
//! mirrored by the single declaration `var CARD_TYPES=[…]` in `www-app/index.html` (a unit test in
//! this file fails the build if the two ever drift apart).
//!
//! The OTHER vocabulary measured in the column — the HYPHENATED card kinds API clients send in
//! `type`/`card_type` (`bio-link`, `business-card`, …) — is an **alias space**, not a second
//! value space, and cannot own the column:
//!
//!  1. it cannot represent values that already exist: the column DEFAULT is `'default'`, and
//!     `default` / `thank_you` have no hyphenated counterpart anywhere in the app.
//!     Canonicalising the column onto it would mean inventing ids.
//!  2. every reader already speaks the underscore ids: the editor select (`www-app/index.html`),
//!     the card badge map, the template-library filter, `admin_handler.rs`'s
//!     `COALESCE(kc.template_type,'default')`, and `card_analytics_handler.rs`'s `card_type` alias.
//!  3. the plan gate does too: `kinetic_handler.rs`'s `create_card` compares `has_mini_funnels`
//!     against the canonical micro-page id, so a client that sent the retired `type:"mini-funnel"`
//!     spelling is normalised into the gated type instead of storing a gated value for free.
//!
//! Aliases are therefore normalised on the way IN (`create_card` / `update_card`) and the rows that
//! were already hyphenated are canonicalised once by `migrations/057_canonical_card_template_type.sql`.
//! A value that is neither canonical nor a known alias (e.g. the plan matrix's `digital-card`, which
//! no code writes or reads) is **stored unchanged**: inventing a mapping for a spelling the app's own
//! text does not name is the failure mode this card exists to prevent, and the editor appends any
//! unknown stored value to its select so it stays representable.
//!
//! ## The Micro Page collapse (kanban t_1175decc, David 2026-12-11)
//!
//! The product now has exactly three page types — Bio Link, Digital Business Card, Micro Page. The
//! retired products "Mini Funnel" and "Hero Page" are STYLES a micro page can be (an offer page or a
//! hero page), so their stored ids (`mini_funnel`, `hero`, plus the `hero_page` spelling) are
//! migrated onto `mini_page` by `migrations/181_consolidate_page_types.sql`, and every spelling a
//! client could still send is aliased to `mini_page` below so nothing new is ever generated with the
//! old ids. Their `/f/` and `/h/` URL prefixes are gone: a micro page publishes at `/m/`.
//!
//! ## Census — every writer and reader of the column (HEAD of the t_747b4dd6 branch)
//!
//! Writers (both through [`stored`]):
//!   * `handlers::kinetic_handler::create_card` — INSERT, `template_type` from
//!     `body["template_type"]` else `body["type"]`/`body["card_type"]` else [`DEFAULT_CARD_TYPE`].
//!   * `handlers::kinetic_handler::update_card` — UPDATE, `template_type=COALESCE($17,template_type)`
//!     from `body["template_type"]` only (an absent key leaves the column alone).
//!
//! Readers:
//!   * `handlers::kinetic_handler::list_cards` — SELECT → JSON `template_type` (the SPA list + editor).
//!   * `www-app/index.html` — `CARD_TYPES` (source of truth for the select, badges and the preview's
//!     archetype styling), `cardTemplates()`'s append clause, `SC2`'s save body.
//!   * `handlers::admin_handler` — `COALESCE(kc.template_type,'default') as template_type`
//!     (rendered unchanged by `www-admin/index.html`).
//!   * `handlers::card_analytics_handler` — `k.template_type as card_type` (same column, same space;
//!     the JSON key keeps its name — see the comment at that SELECT).
//!   * `handlers::kinetic_handler::render_card` — reads the column into nothing: the dead binding was
//!     deleted, the public page renders from theme/colors/`layout_blocks`.
//!   * `features::enforce_template_access` / the `has_mini_funnels` gate — classify the value written
//!     by the two writers above.

/// The canonical card types — the ONE declaration of this column's value space in this service.
/// Mirrored by `var CARD_TYPES=[…]` in `www-app/index.html`; `spa_declares_the_same_ids` asserts it.
pub const CARD_TYPES: &[&str] = &[
    "default",
    "bio_link",
    "business_card",
    "mini_page",
    "thank_you",
];

/// Every non-canonical spelling measured in a client's `type`/`card_type` (left) → canonical id.
/// The first three are the hyphenated card kinds of the fleet's card APIs and of the theme
/// catalogue's per-theme `card_type`; the `mini-funnel`/`hero-page`/`mini_funnel`/`hero`/`hero_page`
/// spellings are the RETIRED page types folded into the micro page (kanban t_1175decc), and the last
/// three are the short aliases the SPA's own card-badge map used before this card. Matching is
/// case-insensitive and ignores surrounding whitespace.
pub const CARD_TYPE_ALIASES: &[(&str, &str)] = &[
    ("bio-link", "bio_link"),
    ("business-card", "business_card"),
    ("mini-page", "mini_page"),
    ("mini-funnel", "mini_page"),
    ("hero-page", "mini_page"),
    ("mini_funnel", "mini_page"),
    ("hero", "mini_page"),
    ("hero_page", "mini_page"),
    ("bio", "bio_link"),
    ("business", "business_card"),
    ("mini", "mini_page"),
];

/// The card type stored when a write carries neither `template_type` nor `type`/`card_type`.
/// (This is the previous fallback — the card kind that a bare "links only" POST means — now spelled
/// in the canonical space; before this card it was stored as the hyphenated `bio-link`.)
pub const DEFAULT_CARD_TYPE: &str = "bio_link";

/// The plan-gated card type (`plans.has_mini_funnels`, checked in `create_card`). The column's id is
/// `mini_page` — the product calls it a **Micro Page** (kanban t_1175decc).
pub const MICRO_PAGE: &str = "mini_page";

/// The URL prefix a card of this type is published under.
///
/// The public router mounts the same renderer at `/k/:slug`, `/b/:slug`, `/c/:slug` and `/m/:slug`
/// (`api_router`), and the console labels each type with that prefix. A QR code has to encode the
/// address a scanner should OPEN, so the prefix must be the type's own instead of an assumed `/k/`
/// (cron 2026-10-21 — nothing published a scannable code before, so there was no caller to get it
/// wrong). The retired `/f/` and `/h/` prefixes are gone: their types read as `/m/` now.
pub fn url_prefix(template_type: &str) -> &'static str {
    match canonical(template_type).unwrap_or(DEFAULT_CARD_TYPE) {
        "bio_link" => "b",
        "business_card" => "c",
        "mini_page" => "m",
        _ => "k",
    }
}

/// The canonical id for `raw`, or `None` for a value that is neither canonical nor a known alias
/// (the caller keeps such a value verbatim — see the module doc).
pub fn canonical(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(hit) = CARD_TYPES.iter().find(|id| **id == lower) {
        return Some(hit);
    }
    CARD_TYPE_ALIASES
        .iter()
        .find(|(alias, _)| *alias == lower)
        .map(|(_, id)| *id)
}

/// The value to STORE for a card write.
///
/// Precedence matches the editor and the API contract it replaced: an explicit `template_type`
/// (what the editor's *Template Type* select sends) wins; otherwise the card kind the client sent
/// as `type`/`card_type`; otherwise [`DEFAULT_CARD_TYPE`]. The winner is canonicalised, and a value
/// that is neither canonical nor a known alias is stored unchanged.
pub fn stored(template_type: Option<&str>, kind: Option<&str>) -> String {
    let raw = template_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| kind.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or(DEFAULT_CARD_TYPE);
    canonical(raw)
        .map(str::to_string)
        .unwrap_or_else(|| raw.to_string())
}

/// Whether a stored `template_type` renders as a DIGITAL BUSINESS CARD on the public page.
///
/// The canonical id is `business_card`. The legacy theme id `biz_executive` (the value the old
/// theme catalogue wrote before the value-space decision — three live `/david` cards) renders the
/// SAME fixed shape, so the page treats it as a business card WITHOUT canonicalising the stored
/// value: `stored()` deliberately keeps an unknown value verbatim, and the editor appends any
/// unknown stored value to its select so it stays representable (see the module doc).
pub fn is_business_card(raw: &str) -> bool {
    matches!(canonical(raw), Some("business_card"))
        || raw.trim().eq_ignore_ascii_case("biz_executive")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ids declared by the SPA's `CARD_TYPES`, parsed out of the source that is actually served.
    const SPA: &str = include_str!(concat!(env!("OUT_DIR"), "/console_aggregated.txt"));

    fn spa_declared_ids() -> Vec<String> {
        const DECL: &str = "var CARD_TYPES=[";
        let start = SPA
            .find(DECL)
            .expect("the served console must declare `var CARD_TYPES=[...]`")
            + DECL.len();
        let end = SPA[start..]
            .find("];")
            .expect("the CARD_TYPES declaration must be closed with `];`")
            + start;
        let mut rest = &SPA[start..end];
        let mut ids = Vec::new();
        while let Some(pos) = rest.find("v:\"") {
            rest = &rest[pos + 3..];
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

    #[test]
    fn spa_declares_the_same_ids() {
        let spa = spa_declared_ids();
        assert_eq!(
            spa,
            CARD_TYPES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "the console's CARD_TYPES and card_types::CARD_TYPES have drifted apart"
        );
    }

    #[test]
    fn aliases_point_at_canonical_ids_and_nothing_else_does() {
        for (alias, id) in CARD_TYPE_ALIASES {
            assert!(
                CARD_TYPES.contains(id),
                "alias {alias} -> {id} is not canonical"
            );
            assert!(
                !CARD_TYPES.contains(alias),
                "alias {alias} is already a canonical id"
            );
            assert_eq!(canonical(alias), Some(*id));
        }
    }

    #[test]
    fn canonical_is_idempotent_and_measures_the_live_spellings() {
        for id in CARD_TYPES {
            assert_eq!(canonical(id), Some(*id));
            assert_eq!(canonical(&id.to_uppercase()), Some(*id));
            assert_eq!(canonical(&format!("  {id}  ")), Some(*id));
        }
        // the two vocabularies measured in the live DB (2026-09-25)
        assert_eq!(canonical("bio-link"), Some("bio_link"));
        assert_eq!(canonical("business_card"), Some("business_card"));
        // the retired page types all fold into the micro page (kanban t_1175decc)
        assert_eq!(canonical("mini-funnel"), Some("mini_page"));
        assert_eq!(canonical("hero-page"), Some("mini_page"));
        assert_eq!(canonical("mini_funnel"), Some("mini_page"));
        assert_eq!(canonical("hero"), Some("mini_page"));
        assert_eq!(canonical("hero_page"), Some("mini_page"));
        // neither canonical nor a known alias -> kept verbatim by `stored`
        assert_eq!(canonical("digital-card"), None);
        assert_eq!(canonical(""), None);
    }

    #[test]
    fn stored_precedence_and_fallback() {
        assert_eq!(
            stored(Some("business_card"), Some("bio-link")),
            "business_card"
        );
        assert_eq!(stored(Some("  "), Some("bio-link")), "bio_link");
        assert_eq!(stored(None, Some("mini-funnel")), "mini_page");
        assert_eq!(stored(None, Some("hero")), "mini_page");
        assert_eq!(stored(None, None), DEFAULT_CARD_TYPE);
        assert_eq!(stored(None, Some("digital-card")), "digital-card");
    }

    #[test]
    fn is_business_card_names_both_the_canonical_id_and_the_legacy_theme_id() {
        assert!(is_business_card("business_card"));
        assert!(is_business_card("business-card"));
        assert!(is_business_card("business"));
        assert!(is_business_card("  business_card  "));
        // the legacy theme id renders the same fixed shape but is NOT canonicalised on write
        assert!(is_business_card("biz_executive"));
        assert!(!is_business_card("bio_link"));
        assert!(!is_business_card("mini_page"));
        assert!(!is_business_card("default"));
        assert!(!is_business_card(""));
    }

    #[test]
    fn url_prefix_publishes_a_micro_page_at_m() {
        assert_eq!(url_prefix("bio_link"), "b");
        assert_eq!(url_prefix("business_card"), "c");
        assert_eq!(url_prefix("mini_page"), "m");
        // the retired page types read as a micro page and publish at /m/, never /f/ /h/
        assert_eq!(url_prefix("mini_funnel"), "m");
        assert_eq!(url_prefix("hero"), "m");
        assert_eq!(url_prefix("hero_page"), "m");
        assert_eq!(url_prefix("mini-funnel"), "m");
        assert_eq!(url_prefix("hero-page"), "m");
        // canonical ids with no prefix of their own keep the original /k/ fallback
        assert_eq!(url_prefix("default"), "k");
        assert_eq!(url_prefix("thank_you"), "k");
        // an unknown value falls back to the default card type's prefix (bio_link -> /b/)
        assert_eq!(url_prefix("digital-card"), "b");
        assert_eq!(url_prefix(""), "b");
    }

    /// The plan matrix's dead `features.card_types` blurb (kanban t_cbd500ca: RETIRED, migration 063).
    /// Kept as the negative case of this file's ONE value space: no element of it is a canonical id,
    /// `digital-card` is not producible at all, and the other two are aliases that `stored()` would
    /// normalise into `bio_link`/`mini_page` - so the blurb can never be compared verbatim against
    /// `CARD_TYPES`. Every canonical id is an underscore id; every element of the blurb is hyphenated.
    const RETIRED_PLAN_CARD_TYPES: &[&str] = &["bio-link", "digital-card", "mini-page"];

    #[test]
    fn the_retired_plan_matrix_blurb_is_not_a_card_type_space() {
        for raw in RETIRED_PLAN_CARD_TYPES {
            assert!(
                CARD_TYPES.iter().all(|id| *id != *raw),
                "{raw} is a canonical card id - the retired blurb was right after all"
            );
            assert!(
                raw.contains('-'),
                "{raw} is not in the retired hyphenated spelling"
            );
        }
        assert!(
            CARD_TYPES.iter().all(|id| !id.contains('-')),
            "every canonical card id is an underscore id"
        );
        // the blurb offers a card type this service cannot produce...
        assert_eq!(canonical("digital-card"), None);
        // ...and a plan gate reading the blurb verbatim would match neither alias.
        assert_eq!(stored(Some("bio-link"), None), "bio_link");
        assert_eq!(stored(Some("mini-page"), None), "mini_page");
    }
}
