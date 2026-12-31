//! Turns a [`PageDoc`] into one self-contained, mobile-first HTML page. Every value is escaped on
//! its way into the markup; the document never carries HTML.

use super::model::*;
use super::palette;
use crate::templates::html_escape as e;
use std::fmt::Write;

const CSS: &str = include_str!("page.css");
const JS: &str = include_str!("page.js");

/// Where the page is being shown.
pub enum Mode<'a> {
    /// The public page. `paused` shows a closed notice where the form was.
    Live { slug: &'a str, paused: bool },
    /// The editor's preview: no script, and unfinished blocks say what they need.
    Preview,
    /// A private demo for one business: noindex, a notice on top, and a form that sends nothing.
    Demo { business: &'a str },
}

pub struct Ctx<'a> {
    pub mode: Mode<'a>,
    /// The page's own public address, for the canonical and share tags.
    pub canonical: Option<&'a str>,
    /// Absolute origin for a picture stored here, so share previews can fetch it.
    pub origin: &'a str,
    pub noindex: bool,
    /// Analytics tags the platform injects into every public page.
    pub head: &'a str,
}

/// Ten bare digits read as (305) 555-0100; anything already punctuated stays as typed.
fn spoken(phone: &str) -> String {
    if phone.len() == 10 && phone.bytes().all(|b| b.is_ascii_digit()) {
        format!("({}) {}-{}", &phone[..3], &phone[3..6], &phone[6..])
    } else {
        phone.to_string()
    }
}

/// A picture address as a share-preview fetcher needs it: with its origin.
fn absolute(origin: &str, url: &str) -> String {
    if url.starts_with('/') {
        format!("{origin}{url}")
    } else {
        url.to_string()
    }
}

fn first_text(doc: &PageDoc) -> (String, String) {
    doc.visible()
        .find_map(|b| match &b.kind {
            BlockKind::Hero(h) => Some((h.heading.clone(), h.text.clone())),
            _ => None,
        })
        .unwrap_or_default()
}

fn button(b: &Button, doc: &PageDoc, has_form: bool, class: &str) -> String {
    let Some(href) = b.href(&doc.brand.phone, has_form) else {
        return String::new();
    };
    let away = if href.starts_with("http") {
        " target=\"_blank\" rel=\"noopener\""
    } else {
        ""
    };
    format!(
        "<a class=\"{class}\" href=\"{}\"{away}>{}</a>",
        e(&href),
        e(&b.label)
    )
}

fn heading(tag: &str, s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("<{tag}>{}</{tag}>", e(s))
    }
}

fn lead(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("<p class=\"lead\">{}</p>", e(s))
    }
}

fn picture(url: &str, alt: &str) -> String {
    if url.is_empty() {
        String::new()
    } else {
        format!(
            "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
            e(url),
            e(alt)
        )
    }
}

fn form_box(f: &Form, doc: &PageDoc, mode: &Mode, with_heading: bool) -> String {
    let primary = &doc.theme.primary;
    // The form always sits on white, so its button must stand out from white.
    let btn = if palette::contrast(primary, "#ffffff") >= 1.6 {
        primary.as_str()
    } else {
        "#16202e"
    };
    let mut h = format!(
        "<div class=\"fbox\" id=\"form\" style=\"--fbtn:{btn};--fbtn-ink:{}\">",
        palette::ink_on(btn)
    );
    if with_heading {
        h += &heading("h2", &f.heading);
        if !f.text.is_empty() {
            let _ = write!(h, "<p class=\"sm\">{}</p>", e(&f.text));
        }
    }
    if let Mode::Live { paused: true, .. } = mode {
        return h + "<p>This form is closed and is no longer accepting responses.</p></div>";
    }
    let thanks = if f.thank_you.is_empty() {
        "Thanks. We'll be in touch soon."
    } else {
        &f.thank_you
    };
    let _ = write!(
        h,
        "<form id=\"lp-form\" novalidate data-thanks=\"{}\">",
        e(thanks)
    );
    h += "<div class=\"hp\" aria-hidden=\"true\"><label for=\"lp-website\">Website</label><input id=\"lp-website\" type=\"text\" tabindex=\"-1\" autocomplete=\"off\"></div>";
    let mut field =
        |n: usize, key: &str, label: &str, required: bool, control: &dyn Fn(&str) -> String| {
            let opt = if required {
                ""
            } else {
                " <span class=\"opt\">(optional)</span>"
            };
            let attrs = format!(
                "id=\"lp-{n}\" data-k=\"{}\" data-q=\"{}\"{}",
                e(key),
                e(label),
                if required { " required" } else { "" }
            );
            let _ = write!(
                h,
                "<label for=\"lp-{n}\">{}{opt}</label>{}",
                e(label),
                control(&attrs)
            );
        };
    field(0, "name", "Your name", false, &|a| {
        format!("<input {a} type=\"text\" autocomplete=\"name\" maxlength=\"100\">")
    });
    field(1, "email", "Email", true, &|a| {
        format!("<input {a} type=\"email\" autocomplete=\"email\" maxlength=\"200\">")
    });
    if f.ask_phone {
        field(2, "phone", "Phone", f.phone_required, &|a| {
            format!("<input {a} type=\"tel\" autocomplete=\"tel\" maxlength=\"50\">")
        });
    }
    for (i, q) in f.fields.iter().enumerate() {
        field(
            i + 3,
            &q.label,
            &q.label,
            q.required,
            &|a| match q.kind.as_str() {
                "textarea" => format!("<textarea {a} maxlength=\"1000\"></textarea>"),
                "date" => format!("<input {a} type=\"date\">"),
                "select" => format!(
                    "<select {a}><option value=\"\">Choose one</option>{}</select>",
                    q.options
                        .iter()
                        .map(|o| format!("<option>{}</option>", e(o)))
                        .collect::<String>()
                ),
                _ => format!("<input {a} type=\"text\" maxlength=\"300\">"),
            },
        );
    }
    let send = if f.button_label.is_empty() {
        "Send"
    } else {
        &f.button_label
    };
    let _ = write!(h, "<button class=\"btn\" id=\"lp-send\" type=\"submit\">{}</button><p class=\"err\" id=\"lp-err\" role=\"alert\"></p>", e(send));
    if !f.small_print.is_empty() {
        let _ = write!(h, "<p class=\"sm\">{}</p>", e(&f.small_print));
    }
    h + "</form></div>"
}

fn todo(mode: &Mode, s: &str) -> String {
    if matches!(mode, Mode::Preview) {
        format!("<p class=\"todo\">{s}</p>")
    } else {
        String::new()
    }
}

/// One block. An empty string leaves the whole section out.
fn block(b: &Block, doc: &PageDoc, mode: &Mode, form_in_hero: bool) -> String {
    let has_form = doc.form().is_some();
    match &b.kind {
        BlockKind::Hero(h) => {
            let mut text = String::new();
            if !h.eyebrow.is_empty() {
                let _ = write!(text, "<p class=\"eyebrow\">{}</p>", e(&h.eyebrow));
            }
            text += &heading("h1", &h.heading);
            text += &lead(&h.text);
            let acts = button(&h.button, doc, has_form, "btn")
                + &button(&h.button2, doc, has_form, "btn o");
            if !acts.is_empty() {
                let _ = write!(text, "<div class=\"acts\">{acts}</div>");
            }
            let (class, side) = match (form_in_hero, doc.form()) {
                (true, Some(f)) => ("", form_box(f, doc, mode, true)),
                _ if !h.image.is_empty() => {
                    // The first picture a visitor sees must not wait to be scrolled to.
                    let img = picture(&h.image, &h.image_alt).replace(" loading=\"lazy\"", "");
                    (" pic", format!("<figure>{img}</figure>"))
                }
                _ => ("", String::new()),
            };
            format!("<div class=\"w{class}\"><div>{text}</div>{side}</div>")
        }
        BlockKind::Features(f) => {
            let items: String = f
                .items
                .iter()
                .filter(|i| !(i.title.is_empty() && i.text.is_empty()))
                .map(|i| {
                    let p = if i.text.is_empty() {
                        String::new()
                    } else {
                        format!("<p>{}</p>", e(&i.text))
                    };
                    let img = picture(&i.image, &i.image_alt);
                    format!("<li>{img}<div>{}{p}</div></li>", heading("h3", &i.title))
                })
                .collect();
            if items.is_empty() && f.heading.is_empty() {
                return String::new();
            }
            let list = if f.layout == "steps" {
                format!("<ol class=\"steps\">{items}</ol>")
            } else {
                format!("<ul class=\"grid f\">{items}</ul>")
            };
            format!(
                "<div class=\"w\">{}{}{list}</div>",
                heading("h2", &f.heading),
                lead(&f.text)
            )
        }
        BlockKind::Pricing(p) => {
            if p.plans.is_empty() {
                return String::new();
            }
            let plans: String = p
                .plans
                .iter()
                .map(|x| {
                    let price = if x.price.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "<p class=\"price\">{} <small>{}</small></p>",
                            e(&x.price),
                            e(&x.period)
                        )
                    };
                    let feats: String = x
                        .features
                        .iter()
                        .map(|f| format!("<li>{}</li>", e(f)))
                        .collect();
                    let feats = if feats.is_empty() {
                        feats
                    } else {
                        format!("<ul>{feats}</ul>")
                    };
                    format!(
                        "<div class=\"plan{}\">{}{price}{feats}{}</div>",
                        if x.highlight { " hi" } else { "" },
                        heading("h3", &x.name),
                        button(&x.button, doc, has_form, "btn")
                    )
                })
                .collect();
            let note = if p.note.is_empty() {
                String::new()
            } else {
                format!("<p class=\"note\">{}</p>", e(&p.note))
            };
            format!(
                "<div class=\"w\">{}{}<div class=\"plans\">{plans}</div>{note}</div>",
                heading("h2", &p.heading),
                lead(&p.text)
            )
        }
        BlockKind::Faq(f) => {
            let items: String = f
                .items
                .iter()
                .filter(|i| !i.q.is_empty() && !i.a.is_empty())
                .map(|i| {
                    format!(
                        "<details><summary>{}</summary><p>{}</p></details>",
                        e(&i.q),
                        e(&i.a)
                    )
                })
                .collect();
            if items.is_empty() {
                return String::new();
            }
            format!(
                "<div class=\"w\">{}<div class=\"faq\">{items}</div></div>",
                heading("h2", &f.heading)
            )
        }
        BlockKind::Testimonials(t) => {
            let items: String = t
                .items
                .iter()
                .filter(|i| !i.quote.is_empty())
                .map(|i| {
                    let who = if i.name.is_empty() { String::new() } else { format!("<b>{}</b>", e(&i.name)) };
                    format!(
                        "<figure><blockquote>{}</blockquote><figcaption>{}<span>{who}{}</span></figcaption></figure>",
                        e(&i.quote),
                        picture(&i.photo, ""),
                        e(&i.detail)
                    )
                })
                .collect();
            let body = if items.is_empty() {
                todo(mode, "Add a real customer's words here. This block stays off your page until you do.")
            } else {
                format!("<div class=\"quotes\">{items}</div>")
            };
            if body.is_empty() {
                return body;
            }
            format!("<div class=\"w\">{}{body}</div>", heading("h2", &t.heading))
        }
        BlockKind::Form(f) => {
            if form_in_hero {
                return String::new();
            }
            format!(
                "<div class=\"w\"><div>{}{}</div>{}</div>",
                heading("h2", &f.heading),
                lead(&f.text),
                form_box(f, doc, mode, false)
            )
        }
        BlockKind::Cta(c) => {
            let act = button(&c.button, doc, has_form, "btn");
            let act = if act.is_empty() {
                act
            } else {
                format!("<div class=\"acts\">{act}</div>")
            };
            format!(
                "<div class=\"w\"><div>{}{}</div>{act}</div>",
                heading("h2", &c.heading),
                lead(&c.text)
            )
        }
    }
}

pub fn page(doc: &PageDoc, ctx: &Ctx) -> String {
    let t = &doc.theme;
    let mode = &ctx.mode;
    let tint = palette::tint(&t.background, &t.primary);
    // The form moves up beside the first headline when that headline asks for it.
    let form_in_hero = doc.form().is_some()
        && doc
            .visible()
            .any(|b| matches!(&b.kind, BlockKind::Hero(h) if h.layout == "form"));

    let mut body = String::new();
    let mut last = String::new();
    let mut hero_form_used = false;
    for b in doc.visible() {
        let (here, class, own) = match &b.kind {
            BlockKind::Hero(h) => {
                let here = form_in_hero && h.layout == "form" && !hero_form_used;
                hero_form_used |= here;
                // Without a picture the headline sits on the main colour, so the page still opens
                // with something to look at.
                let own = match h.layout.as_str() {
                    "center" => tint.clone(),
                    _ if h.image.is_empty() || here => t.primary.clone(),
                    _ => t.background.clone(),
                };
                (
                    here,
                    format!(
                        "hero {}",
                        if here {
                            "form"
                        } else if h.layout == "form" {
                            "split"
                        } else {
                            &h.layout
                        }
                    ),
                    own,
                )
            }
            BlockKind::Cta(_) => (false, "cta".into(), t.primary.clone()),
            kind => {
                // Neighbours never share a ground, so each section reads as its own.
                let own = if last == t.background {
                    &tint
                } else {
                    &t.background
                };
                let form = matches!(kind, BlockKind::Form(_));
                (
                    form && form_in_hero,
                    if form { "fs".into() } else { String::new() },
                    own.clone(),
                )
            }
        };
        let html = block(b, doc, mode, here);
        if html.is_empty() {
            continue;
        }
        let bg = if b.background.is_empty() {
            &own
        } else {
            &b.background
        };
        last.clone_from(bg);
        let ink = if b.color.is_empty() {
            &t.text
        } else {
            &b.color
        };
        let _ = write!(
            body,
            "<section class=\"s {class}\" data-b=\"{}\" style=\"{}\">{html}</section>",
            e(&b.id),
            palette::section(bg, ink, &t.primary, &t.accent)
        );
    }

    let name = &doc.brand.name;
    let phone = tel(&doc.brand.phone);
    let logo = if doc.brand.logo.is_empty() {
        format!("<span>{}</span>", e(name))
    } else {
        format!(
            "<img src=\"{}\" alt=\"{}\" onerror=\"this.replaceWith(this.alt)\">",
            e(&doc.brand.logo),
            e(name)
        )
    };
    let call = phone
        .as_deref()
        .map(|p| format!("<a href=\"{p}\">{}</a>", e(&spoken(&doc.brand.phone))))
        .unwrap_or_default();
    let header = if name.is_empty() && doc.brand.logo.is_empty() && call.is_empty() {
        String::new()
    } else {
        format!("<header class=\"top\"><div class=\"w\"><div class=\"brand\">{logo}</div>{call}</div></header>")
    };
    let paused = matches!(mode, Mode::Live { paused: true, .. });
    let bar = match (&phone, doc.form().filter(|_| !paused)) {
        (Some(p), f) => format!(
            "<nav class=\"bar\" aria-label=\"Contact\"><a class=\"btn o\" href=\"{p}\">Call</a>{}</nav>",
            f.map(|f| {
                let l = if f.button_label.is_empty() { "Contact us" } else { &f.button_label };
                format!("<a class=\"btn\" href=\"#form\">{}</a>", e(l))
            })
            .unwrap_or_default()
        ),
        _ => String::new(),
    };
    let foot = if name.is_empty() && call.is_empty() {
        String::new()
    } else {
        format!(
            "<footer class=\"foot\"><div class=\"w\"><span>{}</span>{call}</div></footer>",
            e(name)
        )
    };
    let notice = match mode {
        Mode::Demo { business } => {
            format!("<p class=\"demo\">Demo prepared for {}</p>", e(business))
        }
        _ => String::new(),
    };

    // ── head ──────────────────────────────────────────────────────────────────────────────
    let (h_title, h_text) = first_text(doc);
    let pick = |a: &str, b: &str, c: &str| {
        [a, b, c]
            .iter()
            .find(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    let title = match mode {
        Mode::Demo { business } => format!("Demo page for {business}"),
        _ => pick(&doc.seo.title, &h_title, name),
    };
    let desc: String = pick(&doc.seo.description, &h_text, "")
        .replace('\n', " ")
        .chars()
        .take(300)
        .collect();
    let mut head = String::new();
    if ctx.noindex || doc.seo.noindex || !matches!(mode, Mode::Live { .. }) {
        head += "<meta name=\"robots\" content=\"noindex,nofollow\">\n";
    }
    let mut meta = |attr: &str, key: &str, v: &str| {
        if !v.is_empty() {
            let _ = writeln!(head, "<meta {attr}=\"{key}\" content=\"{}\">", e(v));
        }
    };
    meta("name", "description", &desc);
    meta("property", "og:type", "website");
    meta("property", "og:title", &title);
    meta("property", "og:description", &desc);
    meta("property", "og:site_name", name);
    let hero_image = doc.visible().find_map(|b| match &b.kind {
        BlockKind::Hero(h) if !h.image.is_empty() => Some(h.image.as_str()),
        _ => None,
    });
    let share = pick(&doc.seo.og_image, hero_image.unwrap_or(""), &doc.brand.logo);
    if !share.is_empty() {
        let share = absolute(ctx.origin, &share);
        meta("property", "og:image", &share);
        meta("name", "twitter:image", &share);
    }
    meta(
        "name",
        "twitter:card",
        if share.is_empty() {
            "summary"
        } else {
            "summary_large_image"
        },
    );
    if let Some(c) = ctx.canonical {
        meta("property", "og:url", c);
        let _ = writeln!(head, "<link rel=\"canonical\" href=\"{}\">", e(c));
    }

    let (h, b, heavy, track, r) = match t.font.as_str() {
        "classic" => ("Georgia,'Iowan Old Style','Times New Roman',serif", "Georgia,'Iowan Old Style','Times New Roman',serif", 700, "-.01em", "4px"),
        "friendly" => ("ui-rounded,'SF Pro Rounded','Hiragino Maru Gothic ProN',Quicksand,Nunito,system-ui,sans-serif", "system-ui,-apple-system,'Segoe UI',Roboto,sans-serif", 800, "-.02em", "16px"),
        _ => ("system-ui,-apple-system,'Segoe UI',Roboto,'Helvetica Neue',sans-serif", "system-ui,-apple-system,'Segoe UI',Roboto,'Helvetica Neue',sans-serif", 800, "-.03em", "8px"),
    };
    let vars = palette::section(&t.background, &t.text, &t.primary, &t.accent);
    let (attrs, js) = match mode {
        Mode::Live { slug, .. } => (format!(" data-slug=\"{}\"", e(slug)), JS),
        Mode::Demo { .. } => (" data-demo".to_string(), JS),
        Mode::Preview => (String::new(), ""),
    };
    let bar_class = if bar.is_empty() {
        ""
    } else {
        " class=\"hasbar\""
    };
    let title_tag = if title.is_empty() {
        "Page".to_string()
    } else {
        e(&title)
    };
    let analytics = if matches!(mode, Mode::Live { .. }) {
        ctx.head
    } else {
        ""
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{title_tag}</title>\n{head}\
         <style>:root{{--head:{h};--body:{b};--heavy:{heavy};--track:{track};--r:{r};{vars}}}\n{CSS}</style>\n{analytics}\
         </head>\n<body{attrs}{bar_class}>\n{notice}{header}<main>{body}</main>{foot}{bar}\n<script>{js}</script>\n</body>\n</html>"
    )
}

/// A short standalone page: an expired demo, a page that isn't published yet.
pub fn message(title: &str, text: &str) -> String {
    let t = Theme::default();
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"UTF-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex,nofollow\"><title>{0}</title><style>:root{{--head:system-ui,sans-serif;--body:system-ui,sans-serif;--heavy:800;--track:-.02em;--r:8px;{2}}}{CSS}</style></head><body><main class=\"s\"><div class=\"w\"><h2>{0}</h2><p class=\"lead\">{1}</p></div></main></body></html>",
        e(title),
        e(text),
        palette::section(&t.background, &t.text, &t.primary, &t.accent)
    )
}
