//! Save contact: a vCard 3.0 file built from the card. Phones, emails, website, title and
//! company only. Never an address (there is no address field to take one from).

use crate::model::{CardContent, ContactKind};

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace(',', "\\,").replace(';', "\\;")
}

/// Folds lines at 75 octets as the vCard spec asks.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in line.chars() {
        let n = ch.len_utf8();
        if count + n > 75 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(ch);
        count += n;
    }
    out.push_str("\r\n");
    out
}

pub fn vcard(c: &CardContent, page_url: Option<&str>) -> String {
    let h = &c.header;
    let mut lines = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    lines.push(format!("FN:{}", esc(&h.name)));
    let parts: Vec<&str> = h.name.split_whitespace().collect();
    let (given, family) = match parts.len() {
        0 => ("", ""),
        1 => (parts[0], ""),
        _ => (parts[0], *parts.last().unwrap()),
    };
    lines.push(format!("N:{};{};;;", esc(family), esc(given)));
    if let Some(org) = &h.org {
        lines.push(format!("ORG:{}", esc(org)));
    }
    if let Some(t) = &h.title {
        lines.push(format!("TITLE:{}", esc(t)));
    }
    let mut seen_tel = std::collections::HashSet::new();
    for ct in &c.contacts {
        match ct.kind {
            ContactKind::Call | ContactKind::Text | ContactKind::Whatsapp => {
                if seen_tel.insert(ct.value.clone()) {
                    lines.push(format!("TEL;TYPE=CELL,VOICE:{}", esc(&ct.value)));
                }
            }
            ContactKind::Email => lines.push(format!("EMAIL;TYPE=INTERNET:{}", esc(&ct.value))),
            ContactKind::Website => lines.push(format!("URL:{}", esc(&ct.value))),
            ContactKind::Book | ContactKind::Directions => {}
        }
    }
    if let Some(u) = page_url {
        lines.push(format!("URL;TYPE=card:{}", esc(u)));
    }
    if let Some(u) = h.avatar_url.as_ref().filter(|u| u.starts_with("https://")) {
        lines.push(format!("PHOTO;VALUE=URI:{}", esc(u)));
    }
    if let Some(t) = &h.tagline {
        lines.push(format!("NOTE:{}", esc(t)));
    }
    lines.push("END:VCARD".into());
    lines.iter().map(|l| fold(l)).collect()
}

/// A safe file name for the download, e.g. `David-J-Giraudy.vcf`.
pub fn file_name(c: &CardContent) -> String {
    let base: String = c.header.name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' }).collect();
    let base = base.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    format!("{}.vcf", if base.is_empty() { "contact" } else { &base })
}
