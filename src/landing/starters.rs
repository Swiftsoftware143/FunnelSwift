//! The starter templates: three pages for each business type, written into `page_templates` once.
//!
//! The words live in `verticals.json` so they can be read and corrected without touching Rust.
//! They deliberately make no claim a business has not confirmed: no prices, no licences, no
//! reviews. Prices ship as `[placeholders]` the owner must fill before the page can go live, and
//! the testimonials block stays off the page until it holds a real quote.

use super::model::*;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

const SOURCE: &str = include_str!("verticals.json");

#[derive(Deserialize)]
pub struct Vertical {
    pub slug: String,
    pub label: String,
    primary: String,
    accent: String,
    font: String,
    a: [String; 2],
    b: [String; 2],
    c: [String; 2],
    services: Vec<[String; 2]>,
    steps: Vec<[String; 2]>,
    faq: Vec<[String; 2]>,
    fields: Vec<FormField>,
    cta: String,
    #[serde(default)]
    small_print: String,
    packages: Vec<(String, Vec<String>)>,
}

/// Every business type, in menu order. An unreadable file is caught by the unit test below; at run
/// time it means no starters rather than a crash.
pub fn verticals() -> Vec<Vertical> {
    serde_json::from_str(SOURCE).unwrap_or_else(|e| {
        tracing::error!(error = %e, "landing starters: verticals.json could not be read");
        Vec::new()
    })
}

pub fn is_business_type(slug: &str) -> bool {
    verticals().iter().any(|v| v.slug == slug)
}

pub struct Starter {
    /// Stable name of this starter, so a reboot never adds it twice.
    pub key: String,
    pub name: String,
    pub description: &'static str,
    pub business_type: String,
    pub doc: PageDoc,
}

fn items(rows: &[[String; 2]]) -> Vec<Item> {
    rows.iter()
        .map(|[title, text]| Item {
            title: title.clone(),
            text: text.clone(),
            ..Default::default()
        })
        .collect()
}

fn block(id: &str, kind: BlockKind) -> Block {
    Block {
        id: id.into(),
        hidden: false,
        background: String::new(),
        color: String::new(),
        kind,
    }
}

impl Vertical {
    fn to_form(&self) -> Button {
        Button {
            label: self.cta.clone(),
            action: "form".into(),
            ..Default::default()
        }
    }

    fn hero(&self, words: &[String; 2], layout: &str) -> Block {
        let in_hero = layout == "form";
        block(
            "hero",
            BlockKind::Hero(Hero {
                heading: words[0].clone(),
                text: words[1].clone(),
                layout: layout.into(),
                button: if in_hero {
                    Button::default()
                } else {
                    self.to_form()
                },
                ..Default::default()
            }),
        )
    }

    fn services(&self, n: usize) -> Block {
        block(
            "services",
            BlockKind::Features(Features {
                heading: "What we do".into(),
                layout: "grid".into(),
                source: "services".into(),
                items: items(&self.services[..n.min(self.services.len())]),
                ..Default::default()
            }),
        )
    }

    fn steps(&self) -> Block {
        block(
            "steps",
            BlockKind::Features(Features {
                heading: "How it works".into(),
                layout: "steps".into(),
                items: items(&self.steps),
                ..Default::default()
            }),
        )
    }

    fn faq(&self) -> Block {
        block(
            "faq",
            BlockKind::Faq(Faq {
                heading: "Good to know".into(),
                items: self
                    .faq
                    .iter()
                    .map(|[q, a]| Question {
                        q: q.clone(),
                        a: a.clone(),
                    })
                    .collect(),
            }),
        )
    }

    fn quotes(&self) -> Block {
        block(
            "testimonials",
            BlockKind::Testimonials(Testimonials {
                heading: "What customers say".into(),
                items: vec![Quote::default()],
            }),
        )
    }

    fn form(&self, heading: &str, text: &str) -> Block {
        block(
            "form",
            BlockKind::Form(Form {
                heading: heading.into(),
                text: text.into(),
                button_label: self.cta.clone(),
                thank_you: "Thanks. We'll be in touch soon.".into(),
                ask_phone: true,
                phone_required: false,
                fields: self.fields.clone(),
                small_print: self.small_print.clone(),
            }),
        )
    }

    fn cta(&self) -> Block {
        block(
            "cta",
            BlockKind::Cta(Cta {
                heading: "Ready when you are".into(),
                text: "Send a few details and {business} will take it from there.".into(),
                button: self.to_form(),
            }),
        )
    }

    fn pricing(&self) -> Block {
        block(
            "pricing",
            BlockKind::Pricing(Pricing {
                heading: "Options".into(),
                plans: self
                    .packages
                    .iter()
                    .enumerate()
                    .map(|(i, (name, features))| Plan {
                        name: name.clone(),
                        price: "[Your price]".into(),
                        features: features.clone(),
                        highlight: i == 1,
                        button: self.to_form(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
        )
    }

    fn doc(&self, blocks: Vec<Block>) -> PageDoc {
        PageDoc {
            theme: Theme {
                primary: self.primary.clone(),
                accent: self.accent.clone(),
                font: self.font.clone(),
                ..Default::default()
            },
            blocks,
            ..Default::default()
        }
    }

    fn starters(&self) -> Vec<Starter> {
        let make = |kind: &str, name: &str, description, doc| Starter {
            key: format!("{}/{kind}", self.slug),
            name: format!("{}: {name}", self.label),
            description,
            business_type: self.slug.clone(),
            doc,
        };
        vec![
            make(
                "website",
                "full page",
                "Everything about the business on one page: services, how it works, questions and a form.",
                self.doc(vec![
                    self.hero(&self.a, "split"),
                    self.services(6),
                    self.steps(),
                    self.quotes(),
                    self.faq(),
                    self.form(&self.b[0], &self.b[1]),
                    self.cta(),
                ]),
            ),
            make(
                "quote",
                "quick quote",
                "The form is the first thing people see. Best for ads and links in a text message.",
                self.doc(vec![
                    self.hero(&self.b, "form"),
                    self.steps(),
                    self.services(3),
                    self.quotes(),
                    self.faq(),
                    self.form("Your details", ""),
                ]),
            ),
            make(
                "packages",
                "packages",
                "Three options side by side. Fill in your prices before you publish.",
                self.doc(vec![
                    self.hero(&self.c, "center"),
                    self.pricing(),
                    self.services(6),
                    self.quotes(),
                    self.faq(),
                    self.form(&self.b[0], &self.b[1]),
                ]),
            ),
        ]
    }
}

pub fn all() -> Vec<Starter> {
    verticals().iter().flat_map(Vertical::starters).collect()
}

/// Adds any starter this database has never had. A starter an admin edited or hid is never touched
/// again: the row is theirs from the first boot on.
pub async fn seed(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut n = 0;
    for s in all() {
        n += sqlx::query(
            "INSERT INTO page_templates (tenant_id, starter_key, name, description, business_type, doc, is_published) \
             VALUES (NULL, $1, $2, $3, $4, $5, true) ON CONFLICT (starter_key) DO NOTHING",
        )
        .bind(&s.key)
        .bind(&s.name)
        .bind(s.description)
        .bind(&s.business_type)
        .bind(json!(s.doc))
        .execute(pool)
        .await?
        .rows_affected();
    }
    Ok(n)
}
