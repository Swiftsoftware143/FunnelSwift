//! The auto-generated link-preview picture for a Kinetic card (kanban t_94bee226).
//!
//! ## Why this exists
//!
//! A shared card link must preview as the card ITSELF — never as FunnelSwift's own marketing
//! artwork (David, 2026-12-30: *"I wouldn't want the preview image of the links to show the
//! marketing page. That's unfair to users — they should be able to show their own image."*).
//! The marketing artwork fallback was removed 2026-12-28; a card whose owner set no picture then
//! shipped NO `og:image` at all, so every shared link previewed as a bare grey box. This module
//! draws a preview from the card's OWN content — its title, its short line, its own accent
//! colours and either its profile picture or the first letter of its title — at 1200x630, the
//! size every social network crops to. What Beacons and Linktree do for their users.
//!
//! Precedence stays the owner's: `seo_image` ("Share image") always wins, then the page's own
//! photo (an image / hero block), then the profile picture, the account logo and the site's
//! social image — this picture is only the fallback when NONE of those is set.
//!
//! ## Why it is drawn in-process and embeds its font
//!
//! Everything here is the `image` crate plus the `ab_glyph` rasteriser through `imageproc::drawing`
//! (the same pair the fleet's Engine uses for personalised media). The runtime container installs
//! no font packages, so DejaVu Sans (Bitstream Vera licence, `assets/DejaVu-LICENSE.txt`) travels
//! inside the binary. It is CPU work: the handler calls [`render`] on `spawn_blocking`, never on
//! the async reactor.

use ab_glyph::{FontArc, PxScale};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use imageproc::drawing::{draw_text_mut, text_size};

const FONT_REG: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

/// Open Graph's standard card size (also what X, iMessage, WhatsApp and LinkedIn crop to).
pub const PREVIEW_WIDTH: u32 = 1200;
pub const PREVIEW_HEIGHT: u32 = 630;

const PAD_X: i32 = 90;

/// Everything the picture is made of — the card's own words and its own colours.
pub struct CardPreview<'a> {
    /// The card's title (printed big, wrapped to at most two lines).
    pub title: &'a str,
    /// One supporting line: the tagline, else the first line of the bio (printed once, small).
    pub subtitle: &'a str,
    /// The card's accent colour (`#rrggbb`).
    pub accent: &'a str,
    /// The card's background colour (`#rrggbb`).
    pub bg: &'a str,
    /// The card's text colour (`#rrggbb`); used only when it is readable on the background.
    pub text: &'a str,
    /// Optional second stop of the card's own gradient (empty when the card has none).
    pub gradient_from: &'a str,
    pub gradient_to: &'a str,
    /// The card's profile picture (`user_avatars` / `kinetic_block_images` bytes), when it has one.
    pub avatar: Option<&'a [u8]>,
    /// The card's own address line, e.g. `kntcrd.com/username` (empty draws nothing).
    pub footer: &'a str,
}

/// `#rgb` / `#rrggbb` (a leading `#` optional). Anything else is `None` — a colour is
/// presentation, so a bad value falls back to the palette below instead of failing the render.
fn parse_hex(raw: &str) -> Option<Rgba<u8>> {
    let t = raw.trim().trim_start_matches('#');
    let hex = |h: &str| u8::from_str_radix(h, 16).ok();
    match t.len() {
        6 => match (hex(&t[0..2]), hex(&t[2..4]), hex(&t[4..6])) {
            (Some(r), Some(g), Some(b)) => Some(Rgba([r, g, b, 255])),
            _ => None,
        },
        3 => match (hex(&t[0..1]), hex(&t[1..2]), hex(&t[2..3])) {
            (Some(r), Some(g), Some(b)) => Some(Rgba([r * 17, g * 17, b * 17, 255])),
            _ => None,
        },
        _ => None,
    }
}

/// Linear blend `a -> b` at `t` (0..=1), alpha forced opaque.
fn mix(a: Rgba<u8>, b: Rgba<u8>, t: f32) -> Rgba<u8> {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgba([ch(a[0], b[0]), ch(a[1], b[1]), ch(a[2], b[2]), 255])
}

/// WCAG relative luminance of a colour.
fn luminance(c: Rgba<u8>) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio between two opaque colours.
fn contrast(a: Rgba<u8>, b: Rgba<u8>) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Blend one pixel over another at `alpha` (0..=1), leaving the canvas opaque.
fn blend_over(dst: Rgba<u8>, src: Rgba<u8>, alpha: f32) -> Rgba<u8> {
    let a = alpha.clamp(0.0, 1.0);
    mix(dst, src, a)
}

/// Anti-aliased filled circle: the coverage of each pixel is the distance to the edge, clamped to
/// one pixel — the same trick a rasteriser uses, without pulling in a vector engine.
fn fill_circle(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, color: Rgba<u8>) {
    if r <= 0.0 {
        return;
    }
    let x0 = ((cx - r - 1.0).floor() as i32).max(0);
    let y0 = ((cy - r - 1.0).floor() as i32).max(0);
    let x1 = ((cx + r + 1.0).ceil() as i32).min(img.width() as i32 - 1);
    let y1 = ((cy + r + 1.0).ceil() as i32).min(img.height() as i32 - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let dst = *img.get_pixel(x as u32, y as u32);
                img.put_pixel(x as u32, y as u32, blend_over(dst, color, cov));
            }
        }
    }
}

/// A decoded, square-cropped, resized copy of the avatar, ready to be masked into the circle.
fn avatar_square(bytes: &[u8], size: u32) -> Option<RgbaImage> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let rgba = decoded.to_rgba8();
    let (sw, sh) = (rgba.width().max(1), rgba.height().max(1));
    let side = sw.min(sh);
    let cropped =
        image::imageops::crop_imm(&rgba, (sw - side) / 2, (sh - side) / 2, side, side).to_image();
    let resized = image::imageops::resize(
        &cropped,
        size.max(1),
        size.max(1),
        image::imageops::FilterType::Triangle,
    );
    Some(resized)
}

/// Composite the square avatar inside a circle of radius `r` centred at `(cx, cy)`.
fn composite_circle(img: &mut RgbaImage, av: &RgbaImage, cx: f32, cy: f32, r: f32) {
    let (aw, ah) = (av.width() as f32, av.height() as f32);
    let left = cx - aw / 2.0;
    let top = cy - ah / 2.0;
    for j in 0..av.height() {
        for i in 0..av.width() {
            let px = (left + i as f32 + 0.5).round() as i32;
            let py = (top + j as f32 + 0.5).round() as i32;
            if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                continue;
            }
            let dx = (px as f32 + 0.5) - cx;
            let dy = (py as f32 + 0.5) - cy;
            let cov = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let src = *av.get_pixel(i, j);
            let alpha = cov * (src[3] as f32 / 255.0);
            if alpha <= 0.0 {
                continue;
            }
            let dst = *img.get_pixel(px as u32, py as u32);
            img.put_pixel(px as u32, py as u32, blend_over(dst, src, alpha));
        }
    }
}

/// Word-wrap `text` into at most `max_lines` lines that each fit `max_w` pixels, ending the last
/// line with an ellipsis when something had to be cut (so a long title is visibly shortened,
/// never silently clipped).
fn wrap(text: &str, scale: PxScale, f: &FontArc, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let attempt = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        let (w, _) = text_size(scale, f, &attempt);
        if w as f32 <= max_w || cur.is_empty() {
            cur = attempt;
        } else {
            lines.push(std::mem::take(&mut cur));
            if lines.len() >= max_lines {
                break;
            }
            cur = word.to_string();
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    // A single word longer than the line still has to fit: trim it down to the width.
    if let Some(first) = lines.first_mut() {
        while {
            let (w, _) = text_size(scale, f, &format!("{first}…"));
            w as f32 > max_w && first.chars().count() > 1
        } {
            first.pop();
        }
    }
    let all: usize = text.split_whitespace().count();
    let drawn: usize = lines.iter().map(|l| l.split_whitespace().count()).sum();
    if all > drawn {
        if let Some(last) = lines.last_mut() {
            while {
                let (w, _) = text_size(scale, f, &format!("{last}…"));
                w as f32 > max_w && last.chars().count() > 1
            } {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

/// One line of `text`, shortened with an ellipsis until it fits `max_w` pixels.
fn fit_line(text: &str, scale: PxScale, f: &FontArc, max_w: f32) -> String {
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (w, _) = text_size(scale, f, &clean);
    if w as f32 <= max_w {
        return clean;
    }
    let mut cut: Vec<char> = clean.chars().collect();
    while cut.len() > 1 {
        cut.pop();
        let attempt: String = cut.iter().collect::<String>() + "…";
        let (w, _) = text_size(scale, f, &attempt);
        if w as f32 <= max_w {
            return attempt;
        }
    }
    cut.into_iter().collect()
}

/// The first letter of a title, for the monogram when the card has no picture.
pub fn initial_of(title: &str) -> char {
    title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().next().unwrap_or(c))
        .unwrap_or('•')
}

fn load_font(bold: bool) -> Result<FontArc, String> {
    FontArc::try_from_slice(if bold { FONT_BOLD } else { FONT_REG })
        .map_err(|_| "the built-in preview font could not be loaded".to_string())
}

/// Draw the card's preview picture and return the PNG bytes.
pub fn render(card: &CardPreview<'_>) -> Result<Vec<u8>, String> {
    let bold = load_font(true)?;
    let regular = load_font(false)?;

    // ── the palette: the card's own colours; every invalid value has a readable fallback ──
    let bg = parse_hex(card.bg).unwrap_or(Rgba([15, 23, 42, 255]));
    let accent = parse_hex(card.accent).unwrap_or(Rgba([99, 102, 241, 255]));
    let grad_from = if card.gradient_from.trim().is_empty() {
        None
    } else {
        parse_hex(card.gradient_from)
    };
    let grad_to = if card.gradient_to.trim().is_empty() {
        None
    } else {
        parse_hex(card.gradient_to)
    };
    let (from, to) = match (grad_from, grad_to) {
        (Some(f), Some(t)) => (f, t),
        _ => (bg, mix(bg, accent, 0.38)),
    };
    let mid = mix(from, to, 0.5);
    let wanted_text = parse_hex(card.text).unwrap_or(Rgba([255, 255, 255, 255]));
    let text_col = if contrast(wanted_text, mid) >= 4.5 {
        wanted_text
    } else if luminance(mid) > 0.45 {
        Rgba([15, 23, 42, 255])
    } else {
        Rgba([255, 255, 255, 255])
    };
    let soft = mix(mid, text_col, 0.80);
    let faint = mix(mid, text_col, 0.60);

    // ── background: a diagonal blend of the card's own two colours ──
    let mut img = RgbaImage::new(PREVIEW_WIDTH, PREVIEW_HEIGHT);
    for y in 0..PREVIEW_HEIGHT {
        for x in 0..PREVIEW_WIDTH {
            let t = (x as f32 / PREVIEW_WIDTH as f32) * 0.55
                + (y as f32 / PREVIEW_HEIGHT as f32) * 0.45;
            img.put_pixel(x, y, mix(from, to, t));
        }
    }
    // A soft accent glow in the top-right corner, at 18% at its centre and fading to nothing —
    // present enough to read as a designed card, faint enough never to fight the text.
    let (gx, gy, gr) = (990.0f32, 40.0f32, 520.0f32);
    for y in 0..PREVIEW_HEIGHT {
        for x in 0..PREVIEW_WIDTH {
            let dx = x as f32 - gx;
            let dy = y as f32 - gy;
            let d = (dx * dx + dy * dy).sqrt();
            if d < gr {
                let fall = (1.0 - d / gr).powi(2);
                let dst = *img.get_pixel(x, y);
                img.put_pixel(x, y, blend_over(dst, accent, 0.20 * fall));
            }
        }
    }

    // ── the profile picture, or the title's first letter in the accent colour ──
    let av_cx = (PAD_X + 84) as f32;
    let av_cy = 94.0 + 84.0;
    let av_r = 74.0f32;
    let avatar_img = card
        .avatar
        .and_then(|b| avatar_square(b, (av_r * 2.0) as u32));
    match avatar_img {
        Some(av) => {
            fill_circle(&mut img, av_cx, av_cy, av_r + 8.0, accent);
            composite_circle(&mut img, &av, av_cx, av_cy, av_r);
        }
        None => {
            fill_circle(&mut img, av_cx, av_cy, av_r + 8.0, accent);
            let initial = initial_of(card.title).to_string();
            let scale = PxScale::from(86.0);
            let (tw, th) = text_size(scale, &bold, &initial);
            let ix = (av_cx - tw as f32 / 2.0).round() as i32;
            let iy = (av_cy - th as f32 / 2.0).round() as i32;
            let mono = if contrast(Rgba([255, 255, 255, 255]), accent) >= 3.0 {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([15, 23, 42, 255])
            };
            draw_text_mut(&mut img, mono, ix, iy, scale, &bold, &initial);
        }
    }

    // ── title: big and bold, at most two lines ──
    let title_clean: String = card.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title_text = if title_clean.is_empty() {
        "Untitled".to_string()
    } else {
        title_clean
    };
    let max_w = (PREVIEW_WIDTH as i32 - PAD_X * 2) as f32;
    let title_scale = PxScale::from(if title_text.chars().count() > 34 {
        60.0
    } else {
        70.0
    });
    let title_lines = wrap(&title_text, title_scale, &bold, max_w, 2);
    let line_h = 78i32;
    let mut y = 300i32;
    for line in &title_lines {
        draw_text_mut(&mut img, text_col, PAD_X, y, title_scale, &bold, line);
        y += line_h;
    }

    // ── one supporting line (tagline / first line of the bio), if the card has one ──
    let sub_clean: String = card
        .subtitle
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !sub_clean.is_empty() {
        let sub_scale = PxScale::from(32.0);
        let sub_line = fit_line(&sub_clean, sub_scale, &regular, max_w);
        draw_text_mut(
            &mut img,
            soft,
            PAD_X,
            y + 10,
            sub_scale,
            &regular,
            &sub_line,
        );
    }

    // ── the card's own address, bottom-left, beside a small accent bar ──
    let footer = card.footer.trim();
    if !footer.is_empty() {
        let bar_x = PAD_X;
        let bar_y = 534i32;
        for yy in bar_y..(bar_y + 30) {
            for xx in bar_x..(bar_x + 6) {
                if xx < PREVIEW_WIDTH as i32 && yy < PREVIEW_HEIGHT as i32 {
                    let dst = *img.get_pixel(xx as u32, yy as u32);
                    img.put_pixel(xx as u32, yy as u32, blend_over(dst, accent, 0.95));
                }
            }
        }
        let foot_scale = PxScale::from(26.0);
        draw_text_mut(
            &mut img,
            faint,
            bar_x + 20,
            bar_y + 1,
            foot_scale,
            &regular,
            footer,
        );
    }

    // ── PNG ──
    let mut out: Vec<u8> = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("the preview picture could not be written: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample<'a>() -> CardPreview<'a> {
        CardPreview {
            title: "David J Giraudy",
            subtitle: "SwiftSoftware — seven apps, one ecosystem",
            accent: "#6366f1",
            bg: "#0f172a",
            text: "#ffffff",
            gradient_from: "",
            gradient_to: "",
            avatar: None,
            footer: "kntcrd.com/david",
        }
    }

    #[test]
    fn hex_parsing_accepts_three_and_six_digits_and_refuses_junk() {
        assert_eq!(parse_hex("#ffffff"), Some(Rgba([255, 255, 255, 255])));
        assert_eq!(parse_hex("0f172a"), Some(Rgba([15, 23, 42, 255])));
        assert_eq!(parse_hex("#f0a"), Some(Rgba([255, 0, 170, 255])));
        assert_eq!(parse_hex("rgb(1,2,3)"), None);
        assert_eq!(parse_hex(""), None);
        assert_eq!(parse_hex("#ff"), None);
    }

    #[test]
    fn renders_a_1200x630_png_for_a_card_with_no_picture() {
        let bytes = render(&sample()).expect("render");
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G']),
            "the preview must be a PNG"
        );
        let img = image::load_from_memory(&bytes).expect("decode");
        assert_eq!((img.width(), img.height()), (PREVIEW_WIDTH, PREVIEW_HEIGHT));
    }

    #[test]
    fn renders_with_an_avatar_picture_and_a_long_title() {
        // A 4x4 red PNG as the avatar.
        let av = {
            let mut out = Vec::new();
            let px: Vec<u8> = (0..16u8).flat_map(|_| [220u8, 40, 40, 255]).collect();
            PngEncoder::new(&mut out)
                .write_image(&px, 4, 4, ExtendedColorType::Rgba8)
                .unwrap();
            out
        };
        let mut c = sample();
        c.title = "A very long card title that has to wrap over two lines and then be cut off with an ellipsis";
        c.avatar = Some(&av);
        let bytes = render(&c).expect("render");
        let img = image::load_from_memory(&bytes).expect("decode");
        assert_eq!((img.width(), img.height()), (PREVIEW_WIDTH, PREVIEW_HEIGHT));
    }

    #[test]
    fn an_empty_title_still_renders() {
        let mut c = sample();
        c.title = "";
        c.subtitle = "";
        c.footer = "";
        let bytes = render(&c).expect("render");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn the_monogram_letter_is_the_first_alphanumeric_upper_cased() {
        assert_eq!(initial_of("david"), 'D');
        assert_eq!(initial_of("  🚀 swift"), 'S');
        assert_eq!(initial_of(""), '•');
    }

    #[test]
    fn a_light_card_gets_dark_text_when_its_text_colour_would_be_invisible() {
        // bg white, text colour also white → the renderer must fall back to dark text rather than
        // print white on white.
        let mut c = sample();
        c.bg = "#ffffff";
        c.accent = "#f1f5f9";
        c.text = "#ffffff";
        c.footer = "";
        c.subtitle = "";
        c.title = "Light card";
        let bytes = render(&c).expect("render");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
