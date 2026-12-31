//! Colours that stay readable whatever the owner (or a prospect's website) picked. Every text
//! colour on a page is derived here and meets WCAG AA (4.5:1) on the ground it sits on.

type Rgb = [f64; 3];

const MIN: f64 = 4.5;

fn rgb(hex: &str) -> Rgb {
    let p = |a: usize| {
        hex.get(a..a + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .unwrap_or(0) as f64
    };
    [p(1), p(3), p(5)]
}

fn hex(c: Rgb) -> String {
    let b = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn luminance(c: Rgb) -> f64 {
    let f = |v: f64| {
        let v = v / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

pub fn contrast(a: &str, b: &str) -> f64 {
    let (x, y) = (luminance(rgb(a)), luminance(rgb(b)));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// White or near-black, whichever reads better on `bg`; true black on the few mid greys where
/// near-black falls short. One of white and black always passes.
pub fn ink_on(bg: &str) -> &'static str {
    if contrast(bg, "#ffffff") >= contrast(bg, "#000000") {
        "#ffffff"
    } else if contrast(bg, "#111820") >= MIN {
        "#111820"
    } else {
        "#000000"
    }
}

/// `color` moved toward the readable ink until it passes on `bg`.
pub fn readable(color: &str, bg: &str) -> String {
    let (c, ink) = (rgb(color), rgb(ink_on(bg)));
    (0..=20)
        .map(|i| hex(mix(c, ink, i as f64 / 20.0)))
        .find(|h| contrast(h, bg) >= MIN)
        .unwrap_or_else(|| ink_on(bg).to_string())
}

/// The CSS variables of one section.
pub fn section(bg: &str, text: &str, primary: &str, accent: &str) -> String {
    // The page's text colour where it reads well; clean white or near-black where it doesn't.
    let ink = if contrast(text, bg) >= MIN {
        text.to_string()
    } else {
        ink_on(bg).to_string()
    };
    let muted = readable(&hex(mix(rgb(&ink), rgb(bg), 0.32)), bg);
    let card = hex(mix(rgb(bg), rgb(&ink), 0.045));
    let line = hex(mix(rgb(bg), rgb(&ink), 0.16));
    // On a ground close to the main colour the button takes the accent, or the ink when the accent
    // would not stand out either, so it never disappears.
    let btn = if contrast(primary, bg) >= 1.6 {
        primary.to_string()
    } else if contrast(accent, bg) >= 3.0 {
        accent.to_string()
    } else {
        ink.clone()
    };
    format!(
        "--bg:{bg};--ink:{ink};--muted:{muted};--card:{card};--card-muted:{};--line:{line};--btn:{btn};--btn-ink:{};--p:{}",
        readable(&muted, &card),
        ink_on(&btn),
        readable(primary, bg),
    )
}

/// The page colour with a little of the main colour in it, for every other section.
pub fn tint(bg: &str, primary: &str) -> String {
    hex(mix(rgb(bg), rgb(primary), 0.06))
}
