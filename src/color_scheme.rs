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
//! Derivation itself lives in the editor (www-app/modules/cards.js): it is a picker, not a write.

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
