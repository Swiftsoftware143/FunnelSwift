//! Privacy Policy and Terms of Service shown as pop-ups over the card, never as pages of
//! their own. Each account writes them once (account-level text in the database) and every
//! card uses them; a card can carry its own text instead (`CardContent.legal`). The defaults
//! below are a starting point to edit, not legal advice.
//!
//! Text format: plain text. A line starting with `# ` is a heading, `- ` a list item, and a
//! blank line starts a new paragraph. Everything is escaped; no HTML.

use std::fmt::Write;

use crate::render::esc;

/// The account's own two texts (from the host's settings). Empty means "use the default".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LegalTexts {
    pub privacy: Option<String>,
    pub terms: Option<String>,
}

pub const MAX_LEN: usize = 20_000;

/// A default Privacy Policy, filled with the business name and contact email.
pub fn default_privacy(business: &str, contact: &str) -> String {
    format!(
        "# Privacy Policy\n\
{business} uses this page to share contact details and to take requests you send.\n\n\
# What we collect\n\
- What you type into a form on this page, such as your name, email or phone number.\n\
- Basic visit information, such as which buttons were tapped and the campaign link you came from. We don't sell it.\n\n\
# How we use it\n\
- To reply to you and do what you asked.\n\
- To send calls or texts only if you agreed to them. Reply STOP to any text to stop them.\n\n\
# Your choices\n\
You can ask us to see, change or delete what we hold about you{contact_line}.\n\n\
# Changes\n\
We may update this policy. The current version is always the one shown here.",
        contact_line = if contact.is_empty() { String::new() } else { format!(" by writing to {contact}") }
    )
}

/// Default Terms of Service.
pub fn default_terms(business: &str) -> String {
    format!(
        "# Terms of Service\n\
This page is run by {business}. By using it you agree to these terms.\n\n\
# Using this page\n\
- Use the forms and links for their purpose. Don't send anything unlawful or misleading.\n\
- Offers, prices and dates shown here can change. The business confirms them with you directly.\n\n\
# Links to other sites\n\
Some buttons open other websites. Their own terms apply there.\n\n\
# Contact\n\
Questions about these terms go to {business} through the contact options on this page."
    )
}

/// Turns the plain-text format into safe HTML.
pub fn to_html(text: &str) -> String {
    let mut h = String::new();
    let mut para: Vec<&str> = Vec::new();
    let mut list = false;
    let flush = |h: &mut String, para: &mut Vec<&str>| {
        if !para.is_empty() {
            let _ = write!(h, "<p>{}</p>", para.iter().map(|l| esc(l.trim())).collect::<Vec<_>>().join(" "));
            para.clear();
        }
    };
    let capped: String = text.chars().take(MAX_LEN).collect();
    for line in capped.lines() {
        let l = line.trim_end();
        if let Some(x) = l.strip_prefix("# ") {
            flush(&mut h, &mut para);
            if list {
                h.push_str("</ul>");
                list = false;
            }
            let _ = write!(h, "<h3>{}</h3>", esc(x.trim()));
        } else if let Some(x) = l.trim_start().strip_prefix("- ") {
            flush(&mut h, &mut para);
            if !list {
                h.push_str("<ul>");
                list = true;
            }
            let _ = write!(h, "<li>{}</li>", esc(x.trim()));
        } else if l.trim().is_empty() {
            flush(&mut h, &mut para);
            if list {
                h.push_str("</ul>");
                list = false;
            }
        } else {
            if list {
                h.push_str("</ul>");
                list = false;
            }
            para.push(l);
        }
    }
    flush(&mut h, &mut para);
    if list {
        h.push_str("</ul>");
    }
    h
}
