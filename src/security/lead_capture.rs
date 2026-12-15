//! The fleet lead-capture input contract (constant).
//!
//! Every surface that captures a lead enforces `/opt/swift/docs/lead-capture-contract.md`
//! identically: same accepted shapes, same normalisation, same refusal sentences. The server is
//! authoritative — the browser only hints. A bad value answers a 422 with the per-field sentence,
//! never a 500, never a silent save, never a dropped lead.
//!
//! This module is the single source of the sentences and the shape rules; every capture door
//! (funnel, web-to-lead, kinetic card, panel create, CSV import) calls into it so the sentences
//! cannot drift.

use serde_json::Value;

pub const EMAIL_SENTENCE: &str = "Please enter an email address like name@example.com.";
pub const DISPOSABLE_EMAIL_SENTENCE: &str =
    "Please use a real email address you check — temporary mailboxes can't receive our reply.";
pub const PHONE_SENTENCE: &str =
    "Please enter a phone number — a phone number can only contain digits.";
pub const NAME_SENTENCE: &str = "Please enter your name.";
pub const BUSINESS_SENTENCE: &str = "Please shorten the business name.";
pub const WEBSITE_SENTENCE: &str = "Please shorten the website address.";
pub const WEBSITE_INVALID_SENTENCE: &str = "Please enter a website address like example.com.";

pub const NAME_MAX_CHARS: usize = 100;
pub const BUSINESS_MAX_CHARS: usize = 200;
pub const WEBSITE_MAX_CHARS: usize = 2048;
pub const EMAIL_MAX_CHARS: usize = 254;

/// Bounds on custom-field storage so an abusive payload cannot store megabytes.
pub const CUSTOM_KEY_MAX_CHARS: usize = 100;
pub const CUSTOM_VALUE_MAX_CHARS: usize = 1000;
pub const CUSTOM_MAX_FIELDS: usize = 100;

/// The STANDARD label→field table (contract §1). Every synonym is case/punctuation-insensitive.
/// Bare `name` maps to `first_name` (the whole string is kept there, contract §1).
const STANDARD: &[(&str, &[&str])] = &[
    (
        "first_name",
        &["first name", "firstname", "given name", "fname", "name"],
    ),
    (
        "last_name",
        &["last name", "lastname", "surname", "family name", "lname"],
    ),
    (
        "email",
        &[
            "email",
            "e-mail",
            "your email",
            "email address",
            "work email",
        ],
    ),
    (
        "phone",
        &[
            "phone",
            "phone number",
            "mobile",
            "cell",
            "cell phone",
            "telephone",
            "tel",
        ],
    ),
    (
        "business_name",
        &[
            "company",
            "company name",
            "business",
            "business name",
            "organisation",
            "organization",
            "employer",
        ],
    ),
    // THE BUSINESS DOMAIN (kanban t_74ce2031). The customer's website, forwarded to ADASwift as the
    // top-level `domain` so the widget snippet is minted with it. "business domain" is the exact
    // phrase the ADASwift account screen uses; bare "website" is the natural label a public form
    // asks. Reserved doors (funnel/kinetic) still skip "website" — it is their hidden bot trap —
    // so a REAL capture there uses "business domain"/"website url"/… which are NOT reserved.
    (
        "website",
        &[
            "website",
            "business domain",
            "business website",
            "website url",
            "company website",
            "web address",
        ],
    ),
];

/// Lower-case a label and collapse non-alphanumerics to single spaces, trimmed — the comparison
/// key both sides of `classify` use, so `"e-mail"` and `"email address"` match their synonyms.
fn normalize_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut last_space = true;
    for ch in label.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Map a field label to its standard field name, or `None` for a custom field.
pub fn classify(label: &str) -> Option<&'static str> {
    let norm = normalize_label(label);
    if norm.is_empty() {
        return None;
    }
    STANDARD
        .iter()
        .find(|(_, synonyms)| synonyms.iter().any(|s| normalize_label(s) == norm))
        .map(|(field, _)| *field)
}

/// The browser autocomplete token for a standard field (contract §3).
pub fn autocomplete_for(field: &str) -> Option<&'static str> {
    match field {
        "first_name" => Some("given-name"),
        "last_name" => Some("family-name"),
        "email" => Some("email"),
        "phone" => Some("tel"),
        "business_name" => Some("organization"),
        "website" => Some("url"),
        _ => None,
    }
}

/// Normalise a text value in the contract's order: trim → collapse repeated whitespace → strip
/// control characters.
pub fn clean_text(raw: &str) -> String {
    let trimmed = raw.trim();
    // collapse repeated whitespace to a single space
    let mut collapsed = String::with_capacity(trimmed.len());
    let mut last_ws = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            if !last_ws {
                collapsed.push(' ');
                last_ws = true;
            }
        } else {
            collapsed.push(ch);
            last_ws = false;
        }
    }
    // strip control characters
    let cleaned: String = collapsed.chars().filter(|c| !c.is_control()).collect();
    cleaned.trim().to_string()
}

/// One `@`, non-empty local part, domain with a dot, TLD ≥ 2, no spaces, ≤ 254 chars. Returns the
/// lower-cased address, or the contract sentence on failure.
pub fn check_email(raw: &str) -> Result<String, &'static str> {
    let value = clean_text(raw).to_lowercase();
    if value.is_empty() || value.len() > EMAIL_MAX_CHARS {
        return Err(EMAIL_SENTENCE);
    }
    if value.chars().any(char::is_whitespace) {
        return Err(EMAIL_SENTENCE);
    }
    let Some((local, domain)) = value.split_once('@') else {
        return Err(EMAIL_SENTENCE);
    };
    if local.is_empty() || domain.contains('@') {
        return Err(EMAIL_SENTENCE);
    }
    if !domain.contains('.') {
        return Err(EMAIL_SENTENCE);
    }
    let tld = domain.rsplit('.').next().unwrap_or("");
    if tld.chars().count() < 2 {
        return Err(EMAIL_SENTENCE);
    }
    Ok(value)
}

/// Domains that exist only to be thrown away. A capture from one of these is not a person. The
/// list is deliberately short and obvious — it is data, not a guess (the sibling IncentiveSwift
/// `anti_fraud` list is the reference, and the task's examples are all here).
const DISPOSABLE_DOMAINS: &[&str] = &[
    "mailinator.com",
    "mailinator.net",
    "guerrillamail.com",
    "guerrillamail.net",
    "guerrillamail.org",
    "guerrillamail.de",
    "grr.la",
    "sharklasers.com",
    "10minutemail.com",
    "10minutemail.net",
    "tempmail.com",
    "temp-mail.org",
    "tempail.com",
    "throwawaymail.com",
    "yopmail.com",
    "yopmail.fr",
    "yopmail.net",
    "getnada.com",
    "nada.email",
    "nada.ltd",
    "dispostable.com",
    "trashmail.com",
    "maildrop.cc",
    "mintemail.com",
    "fakeinbox.com",
    "spam4.me",
    "mailnesia.com",
    "emailondeck.com",
    "discard.email",
    "mailcatch.com",
    "tempinbox.com",
];

/// Refuse a capture address whose domain is a known throwaway/burner provider (2026-12-15). The
/// fleet's own probe domains (`maxxspace.com`, `fldubai.com`, `euploading.com` — resolved by
/// `security::probe_addr::attribution_domain`) are NEVER disposable, so a harness probe must pass.
/// A value with no `@` passes here — `check_email` already refused its shape.
pub fn check_disposable(email: &str) -> Result<(), &'static str> {
    if crate::security::probe_addr::attribution_domain(email).is_some() {
        return Ok(());
    }
    let Some((_, domain)) = email.rsplit_once('@') else {
        return Ok(());
    };
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if DISPOSABLE_DOMAINS
        .iter()
        .any(|bad| d == *bad || d.ends_with(&format!(".{bad}")))
    {
        return Err(DISPOSABLE_EMAIL_SENTENCE);
    }
    Ok(())
}

/// Digits with an optional leading `+`; spaces, dashes, dots and brackets as formatting; at least
/// 7 digits. Returns `+<digits>`, or the contract sentence on failure.
pub fn check_phone(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    let mut digits = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        match ch {
            '+' if i == 0 => {}
            c if c.is_ascii_digit() => digits.push(c),
            ' ' | '-' | '.' | '(' | ')' => {}
            _ => return Err(PHONE_SENTENCE),
        }
    }
    if digits.len() < 7 {
        return Err(PHONE_SENTENCE);
    }
    Ok(format!("+{digits}"))
}

/// A name: 1–100 chars after normalisation, control characters stripped (not refused). The label
/// is accepted for a field-specific sentence, but the contract sentence is the constant.
pub fn check_name(raw: &str, _label: &str) -> Result<String, &'static str> {
    let value = clean_text(raw);
    if value.is_empty() || value.chars().count() > NAME_MAX_CHARS {
        return Err(NAME_SENTENCE);
    }
    Ok(value)
}

/// A business name: optional, ≤ 200 chars, control characters stripped. Empty is legal.
pub fn check_business(raw: &str) -> Result<String, &'static str> {
    let value = clean_text(raw);
    if value.chars().count() > BUSINESS_MAX_CHARS {
        return Err(BUSINESS_SENTENCE);
    }
    Ok(value)
}

/// A website (business domain): optional, ≤ 2048 chars, control characters stripped, and it MUST be a
/// real website. Accepted shapes: a bare host (`example.com`, optionally with a path) or a full
/// `http://`/`https://` URL. The host is letters/digits/dots/hyphens with a dotted alphabetic TLD
/// ≥ 2 chars, so `javascript:`/`data:`/anything without a real host is refused. A bare host is
/// normalised to `https://`. Empty is legal — a lead with no website must still mint its account.
pub fn check_website(raw: &str) -> Result<String, &'static str> {
    let value = clean_text(raw);
    if value.is_empty() {
        return Ok(value);
    }
    if value.chars().count() > WEBSITE_MAX_CHARS {
        return Err(WEBSITE_SENTENCE);
    }
    let lower = value.to_ascii_lowercase();
    // A full http(s) URL keeps its scheme and body; the body must still be a real host (+ path).
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        crate::card_blocks::bare_host_url(rest)
            .map(|_| value)
            .ok_or(WEBSITE_INVALID_SENTENCE)
    } else {
        // A bare host is promoted to https://; the host must be letters/digits/dots/hyphens with a
        // dotted alphabetic TLD, so `javascript:alert(1)` / `data:` / `not a website` can never pass.
        crate::card_blocks::bare_host_url(&value)
            .map(|_| format!("https://{value}"))
            .ok_or(WEBSITE_INVALID_SENTENCE)
    }
}

fn bound(s: String, n: usize) -> String {
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n).collect()
    }
}

/// What a door harvested from a posted body: the standard values plus every unmapped key kept
/// under its own label (scrubbed, never dropped).
#[derive(Debug, Default)]
pub struct Harvest {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub website: Option<String>,
    pub custom_fields: serde_json::Map<String, Value>,
}

/// Harvest standard fields and custom fields from a posted JSON object.
///
/// `reserved` names door-specific keys handled by the caller (`website` bot trap, `product`,
/// `public_key`, `utm_*`, `tag_ids`, …) and are skipped here. Blank values are skipped. A bad
/// standard value answers `Err((field, sentence))`; the caller maps that to a 422.
pub fn harvest(
    map: &serde_json::Map<String, Value>,
    reserved: &[&str],
) -> Result<Harvest, (String, String)> {
    let mut out = Harvest::default();
    for (label, value) in map {
        if reserved.iter().any(|r| r.eq_ignore_ascii_case(label)) {
            continue;
        }
        let text = match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if text.trim().is_empty() {
            continue;
        }
        match classify(label) {
            Some("email") => {
                out.email = Some(
                    check_email(&text)
                        .map_err(|_| ("email".to_string(), EMAIL_SENTENCE.to_string()))?,
                );
            }
            Some("phone") => {
                out.phone = Some(
                    check_phone(&text)
                        .map_err(|_| ("phone".to_string(), PHONE_SENTENCE.to_string()))?,
                );
            }
            Some("first_name") => {
                out.first_name = Some(
                    check_name(&text, label)
                        .map_err(|_| ("first_name".to_string(), NAME_SENTENCE.to_string()))?,
                );
            }
            Some("last_name") => {
                out.last_name = Some(
                    check_name(&text, label)
                        .map_err(|_| ("last_name".to_string(), NAME_SENTENCE.to_string()))?,
                );
            }
            Some("business_name") => {
                out.business_name =
                    Some(check_business(&text).map_err(|_| {
                        ("business_name".to_string(), BUSINESS_SENTENCE.to_string())
                    })?);
            }
            Some("website") => {
                out.website = Some(
                    check_website(&text)
                        .map_err(|_| ("website".to_string(), WEBSITE_SENTENCE.to_string()))?,
                );
            }
            _ => {
                if out.custom_fields.len() >= CUSTOM_MAX_FIELDS {
                    continue;
                }
                let key = bound(clean_text(label), CUSTOM_KEY_MAX_CHARS);
                if key.is_empty() {
                    continue;
                }
                let val = clean_text(&text);
                if val.is_empty() {
                    continue;
                }
                let val = bound(val, CUSTOM_VALUE_MAX_CHARS);
                out.custom_fields.insert(key, Value::String(val));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn email_accepts_and_lowercases() {
        assert_eq!(
            check_email("Ada.Lovelace@Example.COM").unwrap(),
            "ada.lovelace@example.com"
        );
        assert_eq!(check_email("  a@b.co  ").unwrap(), "a@b.co");
    }

    #[test]
    fn email_refuses_the_contract_shapes() {
        for bad in [
            "name@example",    // no dot
            "name@example.c",  // TLD 1 char
            "a b@example.com", // space
            "@example.com",    // empty local
            "a@b",             // no dot
            "a@",              // no domain
            "",                // empty
            "no-at-sign",      // no @
            "a@b@c.com",       // two @
        ] {
            assert_eq!(check_email(bad), Err(EMAIL_SENTENCE), "email {bad:?}");
        }
        // > 254 chars
        let long = format!("{}@example.com", "a".repeat(250));
        assert_eq!(check_email(&long), Err(EMAIL_SENTENCE));
    }

    #[test]
    fn phone_accepts_international_and_stores_plus_digits() {
        assert_eq!(check_phone("+1 (813) 555-0197").unwrap(), "+18135550197");
        assert_eq!(check_phone("305.555.0100").unwrap(), "+3055550100");
        assert_eq!(check_phone(" 3055550100 ").unwrap(), "+3055550100");
    }

    #[test]
    fn phone_refuses_letters_and_short_numbers() {
        for bad in [
            "555-01A9",   // letter
            "123456",     // 6 digits
            "+1 555",     // 4 digits
            "call me",    // no digits
            "+1 (555) x", // stray letter
        ] {
            assert_eq!(check_phone(bad), Err(PHONE_SENTENCE), "phone {bad:?}");
        }
        // a '+' only allowed at the front
        assert_eq!(check_phone("55+50197"), Err(PHONE_SENTENCE));
    }

    #[test]
    fn name_bounds_and_strips_control() {
        assert_eq!(
            check_name("  Ada  Lovelace  ", "name").unwrap(),
            "Ada Lovelace"
        );
        // control chars are stripped, not refused
        assert_eq!(
            check_name("Ada\u{0}Lovelace", "name").unwrap(),
            "AdaLovelace"
        );
        assert_eq!(check_name("", "name"), Err(NAME_SENTENCE));
        assert_eq!(check_name("   ", "name"), Err(NAME_SENTENCE));
        let long = "a".repeat(101);
        assert_eq!(check_name(&long, "name"), Err(NAME_SENTENCE));
        let ok = "a".repeat(100);
        assert_eq!(check_name(&ok, "name").unwrap(), ok);
    }

    #[test]
    fn business_bounds_and_optional() {
        assert_eq!(check_business("Swift Software").unwrap(), "Swift Software");
        assert_eq!(check_business("").unwrap(), "");
        let long = "a".repeat(201);
        assert_eq!(check_business(&long), Err(BUSINESS_SENTENCE));
        let ok = "a".repeat(200);
        assert_eq!(check_business(&ok).unwrap(), ok);
    }

    #[test]
    fn website_accepts_a_real_domain_and_refuses_everything_else() {
        // A bare host is normalised to https://; a full URL keeps its scheme.
        assert_eq!(check_website("example.com").unwrap(), "https://example.com");
        assert_eq!(
            check_website("  https://example.com/shop  ").unwrap(),
            "https://example.com/shop"
        );
        assert_eq!(
            check_website("http://example.com").unwrap(),
            "http://example.com"
        );
        assert_eq!(check_website("").unwrap(), "");
        // Not a domain: no dotted alphabetic TLD.
        assert_eq!(
            check_website("not a website"),
            Err(WEBSITE_INVALID_SENTENCE)
        );
        assert_eq!(
            check_website("javascript:alert(1)"),
            Err(WEBSITE_INVALID_SENTENCE)
        );
        assert_eq!(
            check_website("data:text/html,x"),
            Err(WEBSITE_INVALID_SENTENCE)
        );
        assert_eq!(check_website("example"), Err(WEBSITE_INVALID_SENTENCE));
        // A one-letter TLD is refused; a dotted alphabetic TLD ≥ 2 is accepted.
        assert_eq!(check_website("example.c"), Err(WEBSITE_INVALID_SENTENCE));
        assert_eq!(
            check_website("sub.example.co.uk").unwrap(),
            "https://sub.example.co.uk"
        );
        // Length is still bounded by the sentence.
        let long = "a".repeat(2049);
        assert_eq!(check_website(&long), Err(WEBSITE_SENTENCE));
        let ok = format!("{}.com", "a".repeat(2044));
        assert_eq!(check_website(&ok).unwrap(), format!("https://{ok}"));
    }

    #[test]
    fn classify_maps_every_synonym_and_bare_name() {
        for (label, field) in [
            ("first name", "first_name"),
            ("Firstname", "first_name"),
            ("given name", "first_name"),
            ("fname", "first_name"),
            ("Name", "first_name"), // bare Name -> first_name
            ("last name", "last_name"),
            ("Surname", "last_name"),
            ("family name", "last_name"),
            ("lname", "last_name"),
            ("email", "email"),
            ("E-Mail", "email"),
            ("your email", "email"),
            ("email address", "email"),
            ("work email", "email"),
            ("phone", "phone"),
            ("Phone Number", "phone"),
            ("mobile", "phone"),
            ("Cell Phone", "phone"),
            ("telephone", "phone"),
            ("tel", "phone"),
            ("company", "business_name"),
            ("Company Name", "business_name"),
            ("business", "business_name"),
            ("Business Name", "business_name"),
            ("organisation", "business_name"),
            ("Organization", "business_name"),
            ("employer", "business_name"),
            ("website", "website"),
            ("Business Domain", "website"),
            ("business website", "website"),
            ("Website URL", "website"),
            ("company website", "website"),
            ("web address", "website"),
        ] {
            assert_eq!(classify(label), Some(field), "label {label:?}");
        }
        assert_eq!(classify("What's your goal?"), None);
        assert_eq!(classify("Shirt size"), None);
        assert_eq!(classify(""), None);
    }

    #[test]
    fn harvest_keeps_every_unmapped_key_and_skips_reserved() {
        let body: serde_json::Map<String, Value> = serde_json::Map::from_iter([
            ("email".to_string(), json!("Ada@Example.com")),
            ("phone".to_string(), json!("+1 (813) 555-0197")),
            ("name".to_string(), json!("Ada Lovelace")),
            ("company".to_string(), json!("Analytical Engines")),
            ("What's your goal?".to_string(), json!("ship faster")),
            ("Shirt size".to_string(), json!("M")),
            ("product".to_string(), json!("CoreSwift")),
            ("website".to_string(), json!("spam")),
            ("blank".to_string(), json!("   ")),
        ]);
        let h = harvest(&body, &["product", "website"]).unwrap();
        assert_eq!(h.email.as_deref(), Some("ada@example.com"));
        assert_eq!(h.phone.as_deref(), Some("+18135550197"));
        assert_eq!(h.first_name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(h.business_name.as_deref(), Some("Analytical Engines"));
        assert_eq!(
            h.custom_fields.get("What's your goal?"),
            Some(&json!("ship faster"))
        );
        assert_eq!(h.custom_fields.get("Shirt size"), Some(&json!("M")));
        assert!(!h.custom_fields.contains_key("product"));
        assert!(!h.custom_fields.contains_key("website"));
        assert!(!h.custom_fields.contains_key("blank"));
    }

    #[test]
    fn harvest_captures_the_business_domain_and_keeps_the_trap_reserved() {
        let body: serde_json::Map<String, Value> = serde_json::Map::from_iter([
            ("email".to_string(), json!("ada@example.com")),
            ("Business Domain".to_string(), json!("https://example.com")),
            // "website" is the door's reserved bot trap — it must NOT become the stored domain.
            ("website".to_string(), json!("spam")),
        ]);
        let h = harvest(&body, &["website"]).unwrap();
        assert_eq!(h.website.as_deref(), Some("https://example.com"));
        assert!(!h.custom_fields.contains_key("website"));

        // With no reserved key, a bare "website" label IS the domain, normalised to https://.
        let body: serde_json::Map<String, Value> =
            serde_json::Map::from_iter([("website".to_string(), json!("example.com"))]);
        let h = harvest(&body, &[]).unwrap();
        assert_eq!(h.website.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn harvest_refuses_bad_standard_value_with_the_sentence() {
        let body: serde_json::Map<String, Value> =
            serde_json::Map::from_iter([("phone".to_string(), json!("555-01A9"))]);
        let err = harvest(&body, &[]).unwrap_err();
        assert_eq!(err.0, "phone");
        assert_eq!(err.1, PHONE_SENTENCE);
        let body: serde_json::Map<String, Value> =
            serde_json::Map::from_iter([("email".to_string(), json!("name@example"))]);
        let err = harvest(&body, &[]).unwrap_err();
        assert_eq!(err.0, "email");
        assert_eq!(err.1, EMAIL_SENTENCE);
    }

    #[test]
    fn disposable_domains_are_refused_including_subdomains() {
        for bad in [
            "x@mailinator.com",
            "x@inbox.mailinator.com",
            "x@guerrillamail.com",
            "x@10minutemail.com",
            "x@temp-mail.org",
            "x@yopmail.com",
            "x@sharklasers.com",
        ] {
            assert_eq!(
                check_disposable(bad),
                Err(DISPOSABLE_EMAIL_SENTENCE),
                "disposable {bad:?}"
            );
        }
        for ok in [
            "x@gmail.com",
            "x@yahoo.com",
            "x@swiftsoftware.com",
            "x@zaarhub.com",
        ] {
            assert_eq!(check_disposable(ok), Ok(()), "real {ok:?}");
        }
        // Not an address: check_email already decides, this must not panic or refuse.
        assert_eq!(check_disposable("no-at-sign"), Ok(()));
    }

    #[test]
    fn fleet_probe_domains_are_never_disposable() {
        for d in ["maxxspace.com", "fldubai.com", "euploading.com"] {
            assert_eq!(
                check_disposable(&format!("probe-attr@{}", d)),
                Ok(()),
                "probe domain {d}"
            );
            assert_eq!(
                check_disposable(&format!("x@sub.{}", d)),
                Ok(()),
                "probe subdomain {d}"
            );
        }
    }
}
