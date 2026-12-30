//! The 8 themes, as tokens. Every colour on a card comes from these tokens, so a card can't end
//! up with a button colour the theme didn't plan for. A business's brand colour replaces only
//! the accent, and is nudged until it passes contrast on that theme.

use serde::{Deserialize, Serialize};

/// Theme names exactly as FunnelSwift stores them today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    Midnight,
    Ocean,
    Rose,
    EmeraldGlass,
    GhostWhite,
    GoldPremium,
    CyberDark,
    SunsetKinetic,
}

impl ThemeId {
    pub const ALL: [ThemeId; 8] = [
        ThemeId::Midnight,
        ThemeId::Ocean,
        ThemeId::Rose,
        ThemeId::EmeraldGlass,
        ThemeId::GhostWhite,
        ThemeId::GoldPremium,
        ThemeId::CyberDark,
        ThemeId::SunsetKinetic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeId::Midnight => "midnight",
            ThemeId::Ocean => "ocean",
            ThemeId::Rose => "rose",
            ThemeId::EmeraldGlass => "emerald_glass",
            ThemeId::GhostWhite => "ghost_white",
            ThemeId::GoldPremium => "gold_premium",
            ThemeId::CyberDark => "cyber_dark",
            ThemeId::SunsetKinetic => "sunset_kinetic",
        }
    }

    pub fn parse(s: &str) -> Option<ThemeId> {
        ThemeId::ALL.into_iter().find(|t| t.as_str() == s)
    }

    pub fn is_premium(self) -> bool {
        !matches!(self, ThemeId::Midnight | ThemeId::Ocean | ThemeId::Rose)
    }

    pub fn tokens(self) -> Theme {
        theme(self)
    }
}

/// Font stacks only (no web-font downloads, so cards stay fast on a phone signal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FontStack {
    Sans,
    Serif,
    Mono,
}

impl FontStack {
    pub fn css(self) -> &'static str {
        match self {
            FontStack::Sans => "ui-sans-serif, system-ui, -apple-system, \"Segoe UI\", Roboto, \"Helvetica Neue\", Arial, sans-serif",
            FontStack::Serif => "\"Iowan Old Style\", \"Palatino Linotype\", Palatino, Georgia, \"Times New Roman\", serif",
            FontStack::Mono => "ui-monospace, \"SF Mono\", \"Cascadia Code\", Menlo, Consolas, monospace",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Theme {
    pub id: ThemeId,
    pub label: &'static str,
    pub premium: bool,
    /// Page background, top and bottom of the gradient. Fills the whole screen, always.
    pub bg_top: &'static str,
    pub bg_bottom: &'static str,
    /// Rows, tiles, panels.
    pub surface: &'static str,
    pub surface_2: &'static str,
    pub border: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    /// Main button fill and highlights.
    pub accent: &'static str,
    /// Text on the main button.
    pub accent_text: &'static str,
    pub radius_px: u8,
    pub heading_font: FontStack,
    pub body_font: FontStack,
    /// Frosted rows (backdrop blur). Colours above are what's under the blur, for contrast.
    pub glass: bool,
}

fn theme(id: ThemeId) -> Theme {
    let base = |label, bg_top, bg_bottom, surface, surface_2, border, text, muted, accent, accent_text| Theme {
        id,
        label,
        premium: id.is_premium(),
        bg_top,
        bg_bottom,
        surface,
        surface_2,
        border,
        text,
        muted,
        accent,
        accent_text,
        radius_px: 14,
        heading_font: FontStack::Sans,
        body_font: FontStack::Sans,
        glass: false,
    };
    match id {
        ThemeId::Midnight => base("Midnight", "#151a3a", "#0b0e22", "#1c2248", "#252c5a", "#323b72", "#f3f5ff", "#b4bce0", "#5b5ff0", "#ffffff"),
        ThemeId::Ocean => base("Ocean", "#0c3346", "#06202d", "#103d52", "#154a63", "#22607c", "#ecfaff", "#a9d3e2", "#0e7490", "#ffffff"),
        ThemeId::Rose => base("Rose", "#3a1324", "#220a15", "#45182c", "#541e36", "#6e2a48", "#fff1f5", "#f2b8cb", "#e11d48", "#ffffff"),
        ThemeId::EmeraldGlass => Theme {
            glass: true,
            radius_px: 18,
            ..base("Emerald Glass", "#075442", "#02261e", "#0d4436", "#125242", "#1f6d58", "#ecfdf5", "#addfca", "#34d399", "#03261c")
        },
        ThemeId::GhostWhite => Theme {
            radius_px: 12,
            ..base("Ghost White", "#f8f9fc", "#eceff5", "#ffffff", "#f3f5f9", "#dfe3eb", "#111827", "#4b5563", "#111827", "#ffffff")
        },
        ThemeId::GoldPremium => Theme {
            heading_font: FontStack::Serif,
            radius_px: 10,
            ..base("Gold Premium", "#1b160c", "#0b0906", "#211b10", "#2a2214", "#6b5622", "#fbf6e9", "#d3c6a0", "#d4a537", "#1a1405")
        },
        ThemeId::CyberDark => Theme {
            heading_font: FontStack::Mono,
            radius_px: 8,
            ..base("Cyber Dark", "#0b0f1c", "#04050a", "#10162a", "#161e38", "#24345a", "#e6fbff", "#98bccf", "#22d3ee", "#03141a")
        },
        ThemeId::SunsetKinetic => Theme {
            radius_px: 18,
            ..base("Sunset Kinetic", "#5c1834", "#22091f", "#3d1232", "#4c173d", "#6c2550", "#fff7ed", "#f9cfb0", "#fb7a2c", "#1f0a00")
        },
    }
}

// ---------------------------------------------------------------- colour maths

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn parse(hex: &str) -> Option<Rgb> {
        let h = hex.trim().trim_start_matches('#');
        let h: String = match h.len() {
            3 => h.chars().flat_map(|c| [c, c]).collect(),
            6 => h.to_string(),
            _ => return None,
        };
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(&h, 16).ok()?;
        Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// WCAG relative luminance.
    pub fn luminance(self) -> f64 {
        let ch = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(self.0) + 0.7152 * ch(self.1) + 0.0722 * ch(self.2)
    }

    fn to_hsl(self) -> (f64, f64, f64) {
        let (r, g, b) = (self.0 as f64 / 255.0, self.1 as f64 / 255.0, self.2 as f64 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        if (max - min).abs() < f64::EPSILON {
            return (0.0, 0.0, l);
        }
        let d = max - min;
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, s, l)
    }

    fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
        if s == 0.0 {
            let v = (l * 255.0).round() as u8;
            return Rgb(v, v, v);
        }
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let f = |mut t: f64| {
            if t < 0.0 {
                t += 1.0
            }
            if t > 1.0 {
                t -= 1.0
            }
            let v = if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            };
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Rgb(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
    }

    /// Same lightness and saturation, hue turned by `deg`.
    pub fn rotate(self, deg: f64) -> Rgb {
        let (h, s, l) = self.to_hsl();
        Rgb::from_hsl((h + deg / 360.0).rem_euclid(1.0), s, l)
    }

    fn with_lightness(self, l: f64) -> Rgb {
        let (h, s, _) = self.to_hsl();
        Rgb::from_hsl(h, s, l.clamp(0.0, 1.0))
    }

    pub fn mix(self, other: Rgb, t: f64) -> Rgb {
        let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
        Rgb(m(self.0, other.0), m(self.1, other.1), m(self.2, other.2))
    }
}

/// WCAG contrast ratio, 1.0 to 21.0.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn contrast_hex(a: &str, b: &str) -> f64 {
    contrast(Rgb::parse(a).expect("bad colour"), Rgb::parse(b).expect("bad colour"))
}

/// The accent actually used: the theme's, or the brand colour adjusted for this theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Accent {
    pub fill: String,
    pub text: String,
    /// Softer version for the featured row border and focus ring.
    pub soft: String,
    /// Second stop of the main button's gradient (a touch lighter where text allows).
    pub hi: String,
    /// A neighbouring hue, for background glows and section tints only (never text).
    pub alt: String,
    /// True when the brand colour had to be lightened or darkened to stay readable.
    pub adjusted: bool,
}

const WHITE: Rgb = Rgb(255, 255, 255);
const INK: Rgb = Rgb(10, 12, 20);

/// Picks the accent for a card. The rules every accent meets:
/// * text on the button: at least 4.5:1 (WCAG AA for normal text)
/// * the button against the page: at least 3:1 (WCAG AA for controls)
pub fn accent_for(theme: &Theme, brand: Option<&str>) -> Accent {
    let page = Rgb::parse(theme.bg_bottom).unwrap();
    let surface = Rgb::parse(theme.surface).unwrap();
    let Some(brand) = brand.and_then(Rgb::parse) else {
        let fill = Rgb::parse(theme.accent).unwrap();
        let text = Rgb::parse(theme.accent_text).unwrap();
        return Accent {
            fill: theme.accent.to_string(),
            text: theme.accent_text.to_string(),
            soft: fill.mix(surface, 0.55).hex(),
            hi: accent_hi(fill, text, page).hex(),
            alt: fill.rotate(38.0).hex(),
            adjusted: false,
        };
    };
    let page_is_dark = page.luminance() < 0.2;
    let (_, _, l0) = brand.to_hsl();
    // Walk lightness away from the page until the button stands out, then pick the text colour.
    let mut best = None;
    for step in 0..=40 {
        let delta = step as f64 * 0.02;
        let l = if page_is_dark { l0 + delta } else { l0 - delta };
        if !(0.0..=1.0).contains(&l) {
            break;
        }
        let c = brand.with_lightness(l);
        let text = if contrast(c, WHITE) >= contrast(c, INK) { WHITE } else { INK };
        if contrast(c, page) >= 3.0 && contrast(c, text) >= 4.5 {
            best = Some((c, text, step != 0));
            break;
        }
    }
    // Fallback for colours that can never work on this page (e.g. mid grey on mid grey):
    // keep the hue, move to the theme accent's lightness.
    let (fill, text, adjusted) = best.unwrap_or_else(|| {
        let (_, _, la) = Rgb::parse(theme.accent).unwrap().to_hsl();
        let c = brand.with_lightness(la);
        let text = if contrast(c, WHITE) >= contrast(c, INK) { WHITE } else { INK };
        if contrast(c, page) >= 3.0 && contrast(c, text) >= 4.5 {
            (c, text, true)
        } else {
            (Rgb::parse(theme.accent).unwrap(), Rgb::parse(theme.accent_text).unwrap(), true)
        }
    });
    Accent { fill: fill.hex(), text: text.hex(), soft: fill.mix(surface, 0.55).hex(), hi: accent_hi(fill, text, page).hex(), alt: fill.rotate(38.0).hex(), adjusted }
}

/// The lighter end of the main button's gradient, as light as the button text allows.
fn accent_hi(fill: Rgb, text: Rgb, page: Rgb) -> Rgb {
    for t in [0.18, 0.14, 0.10, 0.06] {
        let c = fill.mix(WHITE, t);
        if contrast(c, text) >= 4.5 && contrast(c, page) >= 3.0 {
            return c;
        }
    }
    let c = fill.mix(INK, 0.12);
    if contrast(c, text) >= 4.5 { c } else { fill }
}

/// Surface colours with a little depth, computed here so the tests can check their contrast.
#[derive(Debug, Clone)]
pub struct Depth {
    /// Top of each panel's gradient (a touch lighter than `surface`).
    pub surface_hi: String,
    /// Contact rows: the surface with a hint of the accent.
    pub tint_a: String,
    /// Link rows and blocks: the surface with a hint of the neighbouring hue.
    pub tint_b: String,
}

pub fn depth(t: &Theme, a: &Accent) -> Depth {
    let surface = Rgb::parse(t.surface).unwrap();
    let text = Rgb::parse(t.text).unwrap();
    let light = Rgb::parse(t.bg_bottom).unwrap().luminance() > 0.5;
    let hi = if light { surface.mix(Rgb(255, 255, 255), 0.6) } else { surface.mix(text, 0.06) };
    let fill = Rgb::parse(&a.fill).unwrap();
    let alt = Rgb::parse(&a.alt).unwrap();
    let k = if light { 0.05 } else { 0.10 };
    Depth { surface_hi: hi.hex(), tint_a: surface.mix(fill, k).hex(), tint_b: surface.mix(alt, k * 0.8).hex() }
}

/// CSS custom properties for one theme, keyed by `[data-kc-theme=...]`.
fn accent_vars(t: &Theme, a: &Accent) -> String {
    let d = depth(t, a);
    format!(
        "--kc-accent:{};--kc-accent-text:{};--kc-accent-soft:{};--kc-accent-hi:{};--kc-accent-2:{};--kc-surface-hi:{};--kc-tint-a:{};--kc-tint-b:{};--kc-glow:{}%",
        a.fill, a.text, a.soft, a.hi, a.alt, d.surface_hi, d.tint_a, d.tint_b, glow_pct(t, a)
    )
}

pub fn theme_css(t: &Theme) -> String {
    let a = accent_for(t, None);
    format!(
        "[data-kc-theme=\"{id}\"]{{--kc-bg-top:{bt};--kc-bg-bottom:{bb};--kc-surface:{s};--kc-surface-2:{s2};\
--kc-border:{b};--kc-text:{tx};--kc-muted:{m};{acc};\
--kc-radius:{r}px;--kc-font-head:{fh};--kc-font-body:{fb};--kc-blur:{blur};color-scheme:{scheme}}}\n",
        acc = accent_vars(t, &a),
        id = t.id.as_str(),
        bt = t.bg_top,
        bb = t.bg_bottom,
        s = t.surface,
        s2 = t.surface_2,
        b = t.border,
        tx = t.text,
        m = t.muted,
        r = t.radius_px,
        fh = t.heading_font.css(),
        fb = t.body_font.css(),
        blur = if t.glass { "16px" } else { "0px" },
        scheme = if Rgb::parse(t.bg_bottom).unwrap().luminance() < 0.2 { "dark" } else { "light" },
    )
}

/// How strongly the accent glows into the page background: 26% on dark pages, 8% on light
/// ones, lowered further for bright brand colours until text on the glow still passes 4.5:1.
pub fn glow_pct(t: &Theme, a: &Accent) -> u8 {
    let top = Rgb::parse(t.bg_top).unwrap();
    let (text, muted) = (Rgb::parse(t.text).unwrap(), Rgb::parse(t.muted).unwrap());
    let (fill, alt) = (Rgb::parse(&a.fill).unwrap(), Rgb::parse(&a.alt).unwrap());
    let mut g: u8 = if Rgb::parse(t.bg_bottom).unwrap().luminance() > 0.5 { 8 } else { 26 };
    while g > 0 {
        let k = g as f64 / 100.0;
        let ok = [top.mix(fill, k), top.mix(alt, k * 0.8)].iter().all(|p| contrast(text, *p) >= 4.5 && contrast(muted, *p) >= 4.5);
        if ok {
            break;
        }
        g -= 2;
    }
    g
}

/// Glow strength for chosen glow colours: 26% on dark pages, 10% on light ones, lowered until
/// text on the glow still reads at 4.5:1.
pub fn glow_safe(top: Rgb, text: Rgb, ga: Rgb, gb: Rgb, light: bool) -> u8 {
    let mut g: u8 = if light { 10 } else { 26 };
    while g > 0 {
        let k = g as f64 / 100.0;
        if [top.mix(ga, k), top.mix(gb, k * 0.8)].iter().all(|p| contrast(text, *p) >= 4.5) {
            break;
        }
        g -= 2;
    }
    g
}

/// All 8 themes as one CSS block (part of the shared stylesheet).
pub fn all_themes_css() -> String {
    ThemeId::ALL.iter().map(|t| theme_css(&t.tokens())).collect()
}

/// The brand override for one card, as a `:root` rule. Empty when there's no brand colour.
pub fn brand_css(t: &Theme, brand: Option<&str>) -> String {
    if brand.is_none() {
        return String::new();
    }
    let a = accent_for(t, brand);
    format!("[data-kc-theme=\"{}\"]{{{}}}", t.id.as_str(), accent_vars(t, &a))
}

/// The colours actually used for a card: theme tokens with the owner's colours on top.
#[derive(Debug, Clone)]
pub struct Resolved {
    pub page_top: Rgb,
    pub page_bottom: Rgb,
    pub surface: Rgb,
    pub button: Rgb,
    pub button_text: Rgb,
    pub secondary: Rgb,
    pub secondary_text: Rgb,
    pub heading: Rgb,
    pub text: Rgb,
    /// Where the main button fades to. Same as `button` when no fade is set.
    pub button_2: Rgb,
}

pub fn resolve(t: &Theme, brand: Option<&str>, c: &crate::model::Colors) -> Resolved {
    let p = |v: &Option<String>| v.as_deref().and_then(Rgb::parse);
    let a = accent_for(t, brand);
    let tok = |s: &str| Rgb::parse(s).unwrap();
    let surface = p(&c.surface).unwrap_or(tok(t.surface));
    let text = p(&c.text).unwrap_or(tok(t.text));
    let button = p(&c.button).unwrap_or(tok(&a.fill));
    let secondary = p(&c.secondary).unwrap_or(surface);
    Resolved {
        page_top: p(&c.page_top).unwrap_or(tok(t.bg_top)),
        page_bottom: p(&c.page_bottom).or(p(&c.page_top)).unwrap_or(tok(t.bg_bottom)),
        surface,
        button,
        button_text: p(&c.button_text).unwrap_or(if c.button.is_some() { best_text(button) } else { tok(&a.text) }),
        secondary,
        secondary_text: p(&c.secondary_text).unwrap_or(if c.secondary.is_some() { best_text(secondary) } else { text }),
        heading: p(&c.heading).unwrap_or(text),
        text,
        button_2: p(&c.button_2).unwrap_or(button),
    }
}

/// White or near-black, whichever reads better on `bg`.
pub fn best_text(bg: Rgb) -> Rgb {
    if contrast(bg, WHITE) >= contrast(bg, INK) { WHITE } else { INK }
}

/// The nearest colour to `fg` that reads at `min`:1 on `bg` (moved toward white or black).
pub fn readable(fg: Rgb, bg: Rgb, min: f64) -> Rgb {
    if contrast(fg, bg) >= min {
        return fg;
    }
    let target = best_text(bg);
    let mut t = 0.0;
    let mut out = fg;
    while t <= 1.0 {
        out = fg.mix(target, t);
        if contrast(out, bg) >= min {
            return out;
        }
        t += 0.05;
    }
    out
}

/// CSS for the owner's colours, keyed on the card's theme like the theme itself. Empty when
/// no colour is set.
pub fn colors_css(t: &Theme, brand: Option<&str>, c: &crate::model::Colors) -> String {
    if c.is_empty() {
        return String::new();
    }
    let r = resolve(t, brand, c);
    let sel = format!("[data-kc-theme=\"{}\"]", t.id.as_str());
    let mut vars = String::new();
    if c.page_top.is_some() || c.page_bottom.is_some() {
        vars.push_str(&format!("--kc-bg-top:{};--kc-bg-bottom:{};", r.page_top.hex(), r.page_bottom.hex()));
    }
    if c.surface.is_some() {
        let s2 = r.surface.mix(r.text, 0.08);
        vars.push_str(&format!("--kc-surface:{0};--kc-surface-hi:{0};--kc-surface-2:{1};--kc-tint-a:{0};--kc-tint-b:{0};--kc-border:{2};", r.surface.hex(), s2.hex(), r.surface.mix(r.text, 0.16).hex()));
    }
    if c.text.is_some() {
        vars.push_str(&format!("--kc-text:{};--kc-muted:{};", r.text.hex(), r.text.mix(r.surface, 0.3).hex()));
    }
    if c.button.is_some() || c.button_text.is_some() {
        let hi = r.button.mix(WHITE, 0.18);
        vars.push_str(&format!("--kc-accent:{};--kc-accent-hi:{};--kc-accent-text:{};", r.button.hex(), hi.hex(), r.button_text.hex()));
    }
    let mut css = format!("{sel}{{{vars}}}\n");
    if c.secondary.is_some() || c.secondary_text.is_some() {
        css.push_str(&format!(
            "{sel} .kc-btn--secondary,{sel} .kc-row,{sel} .kc-tile,{sel} .kc-social{{background:{};color:{}}}\n",
            r.secondary.hex(),
            r.secondary_text.hex()
        ));
        css.push_str(&format!("{sel} .kc-row-sub,{sel} .kc-tile-sub{{color:{}}}\n", r.secondary_text.mix(r.secondary, 0.3).hex()));
    }
    if let Some(h) = c.heading.as_deref().and_then(Rgb::parse) {
        css.push_str(&format!("{sel} .kc-name,{sel} .kc-sec-title,{sel} .kc-form-title{{color:{}}}\n", h.hex()));
    }
    if let Some(i) = c.icon.as_deref().and_then(Rgb::parse) {
        css.push_str(&format!("{sel} .kc-ico{{color:{}}}\n", i.hex()));
    }
    // Depth controls: glows, button fade, outlines, see-through and shadow. These set the
    // variables the depth layer of kinetic.css reads, so the layout never changes.
    let mut depth = String::new();
    let hexv = |v: &Option<String>| v.as_deref().and_then(Rgb::parse);
    if let Some(g) = hexv(&c.glow_a) {
        depth.push_str(&format!("--kc-glow-a:{};", g.hex()));
    }
    if let Some(g) = hexv(&c.glow_b) {
        depth.push_str(&format!("--kc-glow-b:{};", g.hex()));
    }
    if c.glow_a.is_some() || c.glow_b.is_some() || c.page_top.is_some() || c.text.is_some() {
        // Same rule as the themes: as strong as it can be while text on the glow reads at 4.5:1.
        let acc = accent_for(t, brand);
        let ga = hexv(&c.glow_a).unwrap_or(Rgb::parse(&acc.fill).unwrap());
        let gb = hexv(&c.glow_b).unwrap_or(Rgb::parse(&acc.alt).unwrap());
        let light = r.page_bottom.luminance() > 0.5;
        depth.push_str(&format!("--kc-glow:{}%;", glow_safe(r.page_top, r.text, ga, gb, light)));
    }
    if let Some(b) = hexv(&c.border) {
        depth.push_str(&format!("--kc-border:{};", b.hex()));
    }
    if let Some(b2) = hexv(&c.button_2) {
        depth.push_str(&format!("--kc-btn-a:{};--kc-btn-b:{};--kc-btn-stop:100%;", r.button.hex(), b2.hex()));
    }
    if let Some(o) = c.panel_opacity {
        let o = o.clamp(PANEL_MIN, 100);
        depth.push_str(&format!("--kc-panel:{}%;--kc-panel-hi:{}%;", o, (o + 4).min(100)));
    }
    if let Some(sh) = c.shadow {
        depth.push_str(&format!("--kc-shadow:{:.2};", f64::from(sh.min(100)) / 100.0));
    }
    if !depth.is_empty() {
        css.push_str(&format!("{sel}{{{depth}}}\n"));
    }
    css
}

/// The colours a card actually shows: its own colours over the account's brand palette
/// (unless the card ignores the palette, or the account has none).
pub fn effective_colors(t: &Theme, c: &crate::model::CardContent, palette: Option<&[String]>) -> crate::model::Colors {
    match palette {
        Some(p) if !c.ignore_palette && p.len() >= 2 => c.colors.over(&palette_fill(t, p)),
        _ => c.colors.clone(),
    }
}

/// Lowest panel opacity allowed. Below this, body text over a strong glow stops reading.
pub const PANEL_MIN: u8 = 40;

/// Fill every colour from 2 or 3 brand colours. `brand[0]` is the main colour (main button,
/// first glow, icons), `brand[1]` the second (button fade, second glow, outlines), and
/// `brand[2]` (optional) tints the page. Text colours are picked to read on what they sit
/// on, so the result passes the contrast check. Colours that are not valid hex are skipped.
pub fn palette_fill(t: &Theme, brand: &[String]) -> crate::model::Colors {
    let cols: Vec<Rgb> = brand.iter().filter_map(|h| Rgb::parse(h)).take(3).collect();
    let mut c = crate::model::Colors::default();
    let Some(&main) = cols.first() else { return c };
    let second = cols.get(1).copied().unwrap_or(main.mix(WHITE, 0.25));
    let base_top = Rgb::parse(t.bg_top).unwrap();
    let base_bottom = Rgb::parse(t.bg_bottom).unwrap();
    let base_surface = Rgb::parse(t.surface).unwrap();
    let dark = base_top.luminance() < 0.4;
    // The page stays as light or dark as the theme, leaning toward the third colour (or the main).
    let page_tint = cols.get(2).copied().unwrap_or(main);
    let page_top = base_top.mix(page_tint, if dark { 0.16 } else { 0.08 });
    let page_bottom = base_bottom.mix(page_tint, if dark { 0.06 } else { 0.03 });
    let surface = base_surface.mix(main, if dark { 0.10 } else { 0.05 });
    let text = Rgb::parse(t.text).unwrap();
    let text = readable(text, surface, 7.0);
    // Both ends of the button fade must read with one text colour: take whichever of white or
    // near-black reads better on the weaker end, then deepen (or lighten) the button colours
    // just enough to reach 4.5:1. The glows keep the exact brand colours.
    let button_text = if contrast(WHITE, main).min(contrast(WHITE, second)) >= contrast(INK, main).min(contrast(INK, second)) { WHITE } else { INK };
    let btn_a = readable(main, button_text, 4.5);
    let btn_b = readable(second, button_text, 4.5);
    let heading = readable(main.mix(text, 0.35), page_top, 4.5);
    let icon = readable(main, surface, 3.0);
    let set = |v: Rgb| Some(v.hex());
    c.page_top = set(page_top);
    c.page_bottom = set(page_bottom);
    c.surface = set(surface);
    c.text = set(text);
    c.heading = set(heading);
    c.button = set(btn_a);
    c.button_2 = set(btn_b);
    c.button_text = set(button_text);
    c.glow_a = set(main);
    c.glow_b = set(second);
    c.border = set(surface.mix(second, 0.45));
    c.icon = set(icon);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_round_trips() {
        assert_eq!(Rgb::parse("#fff"), Some(Rgb(255, 255, 255)));
        assert_eq!(Rgb::parse("1a7f99").unwrap().hex(), "#1a7f99");
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(Rgb::parse("#zzzzzz"), None);
        assert!((contrast(WHITE, Rgb(0, 0, 0)) - 21.0).abs() < 0.01);
    }

    #[test]
    fn theme_names_match_funnelswift() {
        let names: Vec<_> = ThemeId::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(
            names,
            ["midnight", "ocean", "rose", "emerald_glass", "ghost_white", "gold_premium", "cyber_dark", "sunset_kinetic"]
        );
        let free: Vec<_> = ThemeId::ALL.iter().filter(|t| !t.is_premium()).map(|t| t.as_str()).collect();
        assert_eq!(free, ["midnight", "ocean", "rose"]);
    }
}
