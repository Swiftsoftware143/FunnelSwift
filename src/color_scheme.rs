//! Kinetic-card colour-scheme model, gradient/pattern vocabulary, and contrast guardrails.
//!
//! The editor derives a whole palette from ONE base colour (monochromatic or analogous) and writes
//! the five resulting colours into the existing `bg_color` / `accent_color` / `text_color` /
//! `button_bg_color` / `button_text_color` columns; `scheme` + `base_color` record *how* it was
//! derived so the choice round-trips. The server's job here is threefold:
//!
//!   1. a single source of truth for the vocabulary (`SCHEMES` / `GRADIENTS` / `PATTERNS`),
//!   2. a hex/contrast guard that refuses an unreadable card *before* it is written, and
//!   3. the gradient/pattern surface the public renderer turns into CSS.
//!
//! Derivation is server-side ([`derive_palette`]) and the editor's preview mirrors the SAME maths
//! (www-app/modules/cards.js), so what the customer sees is what the endpoint stores.

/// The one scheme the picker can name. `""` means "no scheme" (hand-picked colours).
pub const SCHEMES: [&str; 3] = ["", "monochromatic", "analogous"];

/// The two-stop gradient shapes. `""` means "no explicit gradient" (the renderer keeps its
/// historical accent→background radial so existing cards do not change).
pub const GRADIENTS: [&str; 3] = ["", "linear", "radial"];

/// The curated, low-opacity surface treatments. `""` means "no pattern".
pub const PATTERNS: [&str; 6] = ["", "dots", "grid", "diagonal", "crosshatch", "noise"];

/// A `#rrggbb` (case-insensitive). Anything else is refused, never stored.
pub fn valid_hex(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}

/// Parse `#rrggbb` into its channel tuple. Returns `None` for anything else.
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    if !valid_hex(s) {
        return None;
    }
    let hex = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some((hex(1)?, hex(3)?, hex(5)?))
}

/// WCAG relative luminance of a colour, from its sRGB channels.
pub fn relative_luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let v = f64::from(c) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG contrast ratio between two hex colours. `None` if either is not `#rrggbb`.
pub fn contrast_ratio(a: &str, b: &str) -> Option<f64> {
    let (la, lb) = (
        relative_luminance(parse_hex(a)?),
        relative_luminance(parse_hex(b)?),
    );
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

/// A name a customer can act on, for the field that carried a bad colour.
fn field_label(field: &str) -> &str {
    match field {
        "bg_color" => "Background",
        "text_color" => "Text",
        "accent_color" => "Accent",
        "button_bg_color" => "Button background",
        "button_text_color" => "Button text",
        _ => "Colour",
    }
}

/// Refuse an unreadable card. Checked on the EFFECTIVE colours (what the write would store), so a
/// save can never leave a card whose body text or button label disappears into its own background.
///
/// Thresholds are WCAG: body text is normal-size (4.5:1); the button label is bold/large (3:1);
/// and the accent — which the public page uses as BOTH the button fill and the tagline text — must
/// stay legible against the text it sits behind and the background it sits on (3:1 each).
pub fn check_readable(
    bg: &str,
    text: &str,
    accent: &str,
    button_bg: &str,
    button_text: &str,
) -> Result<(), String> {
    for (field, value) in [
        ("bg_color", bg),
        ("text_color", text),
        ("accent_color", accent),
        ("button_bg_color", button_bg),
        ("button_text_color", button_text),
    ] {
        if value.is_empty() {
            continue; // a caller that clears a colour keeps the stored one; nothing to check.
        }
        if !valid_hex(value) {
            return Err(format!(
                "{} must be a colour like #1f2937, not \u{201c}{}\u{201d}.",
                field_label(field),
                value
            ));
        }
    }

    let pairs: [(&str, &str, &str, f64); 4] = [
        // (fg, bg, what, min ratio)
        (
            "text_color",
            "bg_color",
            "body text against the background",
            4.5,
        ),
        (
            "button_text_color",
            "button_bg_color",
            "button text against the button",
            3.0,
        ),
        (
            "text_color",
            "accent_color",
            "text against the accent (button/tagline)",
            3.0,
        ),
        (
            "accent_color",
            "bg_color",
            "accent against the background",
            3.0,
        ),
    ];
    for (fg_field, bg_field, what, min) in pairs {
        let (fg, bg) = (
            match fg_field {
                "text_color" => text,
                "accent_color" => accent,
                _ => button_text,
            },
            match bg_field {
                "bg_color" => bg,
                "accent_color" => accent,
                _ => button_bg,
            },
        );
        if fg.is_empty() || bg.is_empty() {
            continue;
        }
        match contrast_ratio(fg, bg) {
            Some(ratio) if ratio >= min => {}
            Some(ratio) => {
                return Err(format!(
                    "{} is hard to read here ({:.1}:1 \u{2014} needs at least {:.1}:1). Pick a darker or lighter {}.",
                    what, ratio, min, field_label(fg_field).to_lowercase()
                ));
            }
            None => continue, // bad hex already refused above
        }
    }
    Ok(())
}

/// Fold a client-sent scheme token onto the accepted vocabulary; unknown → the "off" value.
/// "Fill every part" (David, 2026-12-30): derive every card colour from 2 or 3 brand colours.
/// Same maths as the kinetic-cards crate's `palette_fill`, applied to the v1 card's dark ground:
/// the main colour becomes accent, first glow and (readably deepened) the button; the second
/// becomes the button's fade end, the second glow and the panel outline; an optional third tints
/// the page. Text stays white on dark.
pub fn palette_fill_v1(brand: &[String]) -> serde_json::Value {
    use kinetic_cards::theme::{contrast, readable, Rgb};
    let white = Rgb(255, 255, 255);
    let ink = Rgb(10, 12, 20);
    let cols: Vec<Rgb> = brand.iter().filter_map(|h| Rgb::parse(h)).take(3).collect();
    let Some(&main) = cols.first() else {
        return serde_json::json!({});
    };
    let second = cols.get(1).copied().unwrap_or(main.mix(white, 0.25));
    let tint = cols.get(2).copied().unwrap_or(main);
    let bg = Rgb::parse("#121212").unwrap().mix(tint, 0.16);
    let surface = Rgb::parse("#1f2937").unwrap().mix(main, 0.10);
    let button_text = if contrast(white, main).min(contrast(white, second))
        >= contrast(ink, main).min(contrast(ink, second))
    {
        white
    } else {
        ink
    };
    let btn_a = readable(main, button_text, 4.5);
    let btn_b = readable(second, button_text, 4.5);
    let border = surface.mix(second, 0.45);
    serde_json::json!({
        "bg_color": bg.hex(),
        "accent_color": main.hex(),
        "text_color": white.hex(),
        "button_bg_color": btn_a.hex(),
        "button_text_color": button_text.hex(),
        "button_2_color": btn_b.hex(),
        "glow_a": main.hex(),
        "glow_b": second.hex(),
        "border_color": border.hex(),
    })
}

pub fn normalise_scheme(raw: &str) -> &'static str {
    let t = raw.trim().to_ascii_lowercase();
    for s in SCHEMES {
        if t == *s {
            return s;
        }
    }
    ""
}

/// Fold a client-sent gradient token; unknown → off.
pub fn normalise_gradient(raw: &str) -> &'static str {
    let t = raw.trim().to_ascii_lowercase();
    for g in GRADIENTS {
        if t == *g {
            return g;
        }
    }
    ""
}

/// Fold a client-sent pattern token; unknown → off.
pub fn normalise_pattern(raw: &str) -> &'static str {
    let t = raw.trim().to_ascii_lowercase();
    for p in PATTERNS {
        if t == *p {
            return p;
        }
    }
    ""
}

/// The card's MOTION vocabulary (kanban t_c0327f61): how much movement its own public page makes.
/// `off` is a still page, `subtle` is what every card served before the setting existed, and
/// `lively` adds a slow gradient drift. `prefers-reduced-motion: reduce` overrides all three in the
/// stylesheet, because that is an accessibility requirement rather than an owner preference.
pub const MOTIONS: [&str; 3] = ["off", "subtle", "lively"];

/// Fold a client-sent motion token onto the accepted vocabulary.
///
/// Unlike the other surface treatments, an unknown token (including the empty string a cleared
/// select sends) folds to the DEFAULT — `subtle` — and never to a fourth value the page has no CSS
/// class for. Motion is a preference the owner chose for their own page, so the safe answer to
/// "something unreadable arrived" is the look every card already served, not a still page the
/// owner did not ask for.
pub fn normalise_motion(raw: &str) -> &'static str {
    let t = raw.trim().to_ascii_lowercase();
    for m in MOTIONS {
        if t == *m {
            return m;
        }
    }
    "subtle"
}

/// The background `background:` value for the public page.
///
/// An explicit two-stop gradient (both stops valid hex) wins. Otherwise, if a gradient type is set
/// but a stop is missing/invalid, fall back to the historical accent→background radial so a
/// half-filled edit can never blank the page.
pub fn background_css(gradient_type: &str, from: &str, to: &str, accent: &str, bg: &str) -> String {
    if !gradient_type.is_empty() && valid_hex(from) && valid_hex(to) {
        return match gradient_type {
            "linear" => format!("linear-gradient(135deg, {} 0%, {} 100%)", from, to),
            "radial" => format!(
                "radial-gradient(circle at 50% 0%, {} 0%, {} 100%)",
                from, to
            ),
            _ => String::new(),
        };
    }
    format!(
        "radial-gradient(circle at 50% 25%, {}44 0%, {} 70%)",
        accent, bg
    )
}

/// The pattern overlay `background-image:` value (plus the low, fixed opacity the treatment uses).
/// Patterns are CSS-only, monochrome (they inherit `currentColor`/white), and rendered at a
/// deliberately faint opacity so they never fight the text. Returns `(css, opacity)`.
pub fn pattern_css(pattern: &str) -> (String, &'static str) {
    // Each pattern is drawn at a 20px tile and kept subtle via the opacity in the caller. The SVG
    // data-URIs are tiny, URL-encoded, and render nothing unless a colour is set on the element.
    match pattern {
        "dots" => (
            "url(\"data:image/svg+xml,%3Csvg width='20' height='20' xmlns='http://www.w3.org/2000/svg'%3E%3Ccircle cx='3' cy='3' r='1.2' fill='white'/%3E%3C/svg%3E\")".to_string(),
            ".08",
        ),
        "grid" => (
            "url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M24 0H0V24' fill='none' stroke='white' stroke-width='0.6'/%3E%3C/svg%3E\")".to_string(),
            ".06",
        ),
        "diagonal" => (
            "url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M-1 1l2-2M0 24L24 0M23 25l2-2' stroke='white' stroke-width='0.7'/%3E%3C/svg%3E\")".to_string(),
            ".07",
        ),
        "crosshatch" => (
            "url(\"data:image/svg+xml,%3Csvg width='24' height='24' xmlns='http://www.w3.org/2000/svg'%3E%3Cpath d='M24 0H0V24M0 0L24 24M0 24L24 0' fill='none' stroke='white' stroke-width='0.5'/%3E%3C/svg%3E\")".to_string(),
            ".06",
        ),
        "noise" => (
            "url(\"data:image/svg+xml,%3Csvg viewBox='0 0 256 256' xmlns='http://www.w3.org/2000/svg'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='0.8' numOctaves='4' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E\")".to_string(),
            ".05",
        ),
        _ => (String::new(), "0"),
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// The palette derivation (David 2026-12-05). ONE base colour in, a complete readable palette out.
//
// The maths is a straight port of the editor's helpers, and the two sides MUST stay identical:
// `src/color_scheme.rs` is what the endpoint stores, `www-app/modules/cards.js` is what the
// customer sees before pressing Apply. Change one, change the other (the unit tests here pin the
// values both sides are cross-checked against).
//
// Readability is designed in rather than checked afterwards: the background, the accent and the
// button are each placed at a target LUMINANCE (not a guessed lightness), so the same palette is
// legible for every hue — a yellow base and a blue base both come out readable. Without that, a
// green background at 13% lightness is far brighter than a blue one at the same lightness and the
// accent/brand pair failed the contrast guard for a third of the wheel.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// A hue/0-360, saturation/0-1, lightness/0-1 triple.
#[derive(Debug, Clone, Copy)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

/// The five stored colours plus the two gradient stops, as derived from one base colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub bg_color: String,
    pub accent_color: String,
    pub text_color: String,
    pub button_bg_color: String,
    pub button_text_color: String,
    pub gradient_from: String,
    pub gradient_to: String,
}

/// `#rrggbb` → HSL. `None` for anything that is not a hex colour.
pub fn hex_to_hsl(hex: &str) -> Option<Hsl> {
    let (r, g, b) = parse_hex(hex)?;
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return Some(Hsl { h: 0.0, s: 0.0, l });
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let mut h = if max == r {
        ((g - b) / d) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    if h < 0.0 {
        h += 360.0;
    }
    Some(Hsl { h, s, l })
}

/// HSL → `#rrggbb`. Channels are rounded exactly like the editor's `Math.round(v * 255)`.
pub fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let h = wrap_hue(h);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let ch = |v: f64| format!("{:02x}", ((v + m) * 255.0).round() as i64);
    format!("#{}{}{}", ch(r), ch(g), ch(b))
}

fn wrap_hue(h: f64) -> f64 {
    ((h % 360.0) + 360.0) % 360.0
}

/// The lightness at which `hue`/`sat` reaches `target` relative luminance.
///
/// Luminance rises monotonically with lightness at a fixed hue and saturation, so a bounded
/// bisection is exact enough and deterministic — the editor runs the identical bisection.
fn lightness_for_luminance(hue: f64, sat: f64, target: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        let lum = parse_hex(&hsl_to_hex(hue, sat, mid))
            .map(relative_luminance)
            .unwrap_or(0.0);
        if lum < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// Target luminance of the page background, so a card is always dark enough for white-ish text.
const BG_LUMINANCE: f64 = 0.008;
/// Target luminance of the accent (tagline text + button fill): ≥4.5:1 on the background and
/// ≥3.5:1 under the body text.
const ACCENT_LUMINANCE: f64 = 0.22;
/// Target luminance of the button fill: legible under the button label without vanishing.
const BUTTON_LUMINANCE: f64 = 0.06;

/// Derive a complete palette from ONE base colour.
///
/// `scheme` must be `"monochromatic"` or `"analogous"`; anything else is `None` (the caller
/// refuses it in words). Monochromatic steps the base hue's own lightness ladder; analogous moves
/// the accent 30° forward and the surfaces 15-30° back, so the page carries neighbouring hues.
pub fn derive_palette(base: &str, scheme: &str) -> Option<Palette> {
    let base = hex_to_hsl(base)?;
    let h = base.h;
    let s = base.s;
    let (bg_hue, accent_hue, button_hue, bg_sat) = match scheme {
        "monochromatic" => (h, h, h, s.min(0.55)),
        "analogous" => (
            wrap_hue(h - 30.0),
            wrap_hue(h + 30.0),
            wrap_hue(h - 15.0),
            s.min(0.55),
        ),
        _ => return None,
    };
    let bg = hsl_to_hex(
        bg_hue,
        bg_sat,
        lightness_for_luminance(bg_hue, bg_sat, BG_LUMINANCE),
    );
    let accent = hsl_to_hex(
        accent_hue,
        s,
        lightness_for_luminance(accent_hue, s, ACCENT_LUMINANCE),
    );
    let button_bg = hsl_to_hex(
        button_hue,
        bg_sat,
        lightness_for_luminance(button_hue, bg_sat, BUTTON_LUMINANCE),
    );
    let (text, button_text) = if scheme == "monochromatic" {
        (
            hsl_to_hex(h, (s * 0.2).min(0.12), 0.96),
            hsl_to_hex(h, (s * 0.1).min(0.06), 0.98),
        )
    } else {
        ("#ffffff".to_string(), "#ffffff".to_string())
    };
    Some(Palette {
        gradient_from: accent.clone(),
        gradient_to: bg.clone(),
        bg_color: bg,
        accent_color: accent,
        text_color: text,
        button_bg_color: button_bg,
        button_text_color: button_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The motion vocabulary folds to one of exactly three classes, and anything unreadable is the
    /// DEFAULT (the look every card served before the setting existed) — never "off", never a
    /// fourth value the stylesheet has no class for (kanban t_c0327f61).
    #[test]
    fn motion_folds_onto_three_classes_and_defaults_to_subtle() {
        assert_eq!(normalise_motion("off"), "off");
        assert_eq!(normalise_motion(" Lively "), "lively");
        assert_eq!(normalise_motion("SUBTLE"), "subtle");
        // Unreadable input is the default, not a still page.
        for raw in ["", "  ", "wobble", "0", "true", "reduce"] {
            assert_eq!(normalise_motion(raw), "subtle", "input {raw:?}");
        }
        assert_eq!(MOTIONS.len(), 3);
    }

    /// The port must agree with the editor's own helpers, to the byte. These are the values the
    /// JS side produces for the same input (checked against the module while shipping this).
    #[test]
    fn the_port_matches_the_editor_maths() {
        let mono = derive_palette("#6366f1", "monochromatic").expect("a valid base derives");
        assert_eq!(mono.bg_color, "#101139");
        assert_eq!(mono.accent_color, "#7072f2");
        assert_eq!(mono.text_color, "#f4f4f6");
        assert_eq!(mono.button_bg_color, "#3134aa");
        assert_eq!(mono.button_text_color, "#fafafa");
        assert_eq!(mono.gradient_from, "#7072f2");
        assert_eq!(mono.gradient_to, "#101139");

        let analog = derive_palette("#6366f1", "analogous").expect("a valid base derives");
        assert_eq!(analog.bg_color, "#0a1724");
        assert_eq!(analog.accent_color, "#a45df0");
        assert_eq!(analog.text_color, "#ffffff");
        assert_eq!(analog.button_bg_color, "#274288");
        assert_eq!(analog.gradient_from, "#a45df0");
    }

    /// Round-tripping a hex through HSL returns the same colour.
    #[test]
    fn hsl_round_trip_is_lossless() {
        for hex in [
            "#6366f1", "#0f172a", "#eab308", "#22c55e", "#7f7f7f", "#ffffff",
        ] {
            let hsl = hex_to_hsl(hex).expect("valid hex parses");
            assert_eq!(hsl_to_hex(hsl.h, hsl.s, hsl.l), hex);
        }
    }

    /// Every hue and saturation derives a palette that PASSES the same guard the save path
    /// enforces — the endpoint's happy path can never emit a card the app would refuse.
    #[test]
    fn every_base_colour_derives_a_readable_palette() {
        for hue in (0..360).step_by(15) {
            for sat in [0.0, 0.3, 0.7, 1.0] {
                let base = hsl_to_hex(f64::from(hue), sat, 0.5);
                for scheme in ["monochromatic", "analogous"] {
                    let p = derive_palette(&base, scheme)
                        .unwrap_or_else(|| panic!("{base} {scheme} failed to derive"));
                    check_readable(
                        &p.bg_color,
                        &p.text_color,
                        &p.accent_color,
                        &p.button_bg_color,
                        &p.button_text_color,
                    )
                    .unwrap_or_else(|e| panic!("{base} {scheme}: {e}"));
                }
            }
        }
    }

    /// The refusal arm is real: an unreadable pair is refused with the pair named.
    #[test]
    fn an_unreadable_pair_is_refused_in_words() {
        let err = check_readable("#101139", "#121218", "#7072f2", "#3134aa", "#fafafa")
            .expect_err("near-black text on a near-black background is unreadable");
        assert!(err.contains("body text against the background"), "{err}");
        assert!(err.contains(":1"), "{err}");
    }

    /// Unknown scheme / bad base are not silently guessed.
    #[test]
    fn unknown_inputs_derive_nothing() {
        assert!(derive_palette("#6366f1", "complementary").is_none());
        assert!(derive_palette("#6366f1", "").is_none());
        assert!(derive_palette("indigo", "monochromatic").is_none());
        assert!(derive_palette("#fff", "monochromatic").is_none());
    }
}
