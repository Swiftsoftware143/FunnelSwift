//! Bot traps for the public form doors (kanban t_78dcb220).
//!
//! Every unauthenticated form door in this app (kinetic cards, funnel / landing pages, web-to-lead
//! embeds, the public support-request form) shares these guards, in this order:
//!
//! 1. **Per-IP per-door rate limit** — 5 submissions per hour per client address, per door name.
//!    An in-memory sliding window (`SlidingLimiter`): a restart forgets the counts, which is fine
//!    for a burst limiter. Over the cap answers 429 with a friendly sentence and `Retry-After`.
//! 2. **Honeypot `website`** — a hidden input no person sees; a filled value answers the ORDINARY
//!    success shape and stores nothing.
//! 3. **Submit timer `form_ts`** — ms epoch stamped when the form rendered. Present and younger
//!    than 3 s, or older than 2 h, answers the ordinary success shape and stores nothing. ABSENT
//!    passes (legacy embeds keep working).
//! 4. **Turnstile** (first-party hosts only): verified server-side when the caller sends a token;
//!    no token passes (legacy / off-domain cards rely on trap + timer + limit).
//! 5. **Spam scoring** — 2+ links, a throwaway email domain, or repeated text: the lead is saved
//!    FLAGGED (`spam_held`, `spam_reason`) for the Spam view, with no alert, no webhook, no
//!    activity entry and no CoreSwift sync.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

/// The sliding window of the per-IP limiter.
pub const WINDOW_SECS: u64 = 3600;
/// Submissions allowed per client address per door inside [`WINDOW_SECS`].
pub const MAX_PER_WINDOW: usize = 5;
/// A form completed faster than this was not filled by a person.
pub const MIN_FILL_MS: i64 = 3_000;
/// A form left open longer than this is treated as stale.
pub const MAX_FILL_MS: i64 = 2 * 60 * 60 * 1000;

/// The one refusal sentence for the rate limiter — friendly, no jargon.
pub const LIMIT_SENTENCE: &str =
    "You've sent several forms from this connection in the last hour. \
Every one of them is with us, so there is nothing to resend — please wait an hour before trying \
again.";
/// The refusal sentence when a Turnstile token is rejected.
pub const TURNSTILE_SENTENCE: &str = "Please complete the human check and try again.";

/// Hosts whose pages may carry the Turnstile widget (the sitekey's own allowed domains).
pub const TURNSTILE_HOSTS: [&str; 4] = [
    "funnelswift.net",
    "app.funnelswift.net",
    "kntcrd.com",
    "swiftsoftware.net",
];

/// True when `host` (a Host header value, port optional) is a first-party host that can render
/// the Turnstile widget. Custom-domain cards are NOT on the sitekey's domain list.
pub fn host_is_first_party(host: &str) -> bool {
    let h = host.split(':').next().unwrap_or("").trim().to_lowercase();
    TURNSTILE_HOSTS.contains(&h.as_str())
}

/// The public Turnstile sitekey, from the environment (absent = the widget is not rendered).
pub fn turnstile_site_key() -> Option<String> {
    std::env::var("TURNSTILE_SITE_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn turnstile_secret() -> Option<String> {
    std::env::var("TURNSTILE_SECRET_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The client address, in the same trust order the sign-in throttle uses.
pub fn client_ip(headers: &HeaderMap) -> String {
    crate::login_throttle::client_identity(headers)
}

// ── per-IP per-door limiter ────────────────────────────────────────────────────────────────────

/// In-memory sliding-window limiter: at most [`MAX_PER_WINDOW`] hits per key per [`WINDOW_SECS`].
#[derive(Default)]
pub struct SlidingLimiter {
    hits: Mutex<HashMap<String, Vec<Instant>>>,
}

impl SlidingLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Ok(())` when this submission is allowed (and counted), `Err(retry_after_secs)` when the
    /// key already used its budget.
    pub fn check(&self, door: &str, ip: &str) -> Result<(), u64> {
        let now = Instant::now();
        let window = Duration::from_secs(WINDOW_SECS);
        let key = format!("{door}|{ip}");
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        // Forget idle keys so the map cannot grow for ever.
        if map.len() > 4096 {
            map.retain(|_, v| v.iter().any(|t| now.duration_since(*t) < window));
        }
        let v = map.entry(key).or_default();
        v.retain(|t| now.duration_since(*t) < window);
        if v.len() >= MAX_PER_WINDOW {
            let oldest = v.first().copied().unwrap_or(now);
            let elapsed = now.duration_since(oldest).as_secs();
            return Err(WINDOW_SECS.saturating_sub(elapsed).max(1));
        }
        v.push(now);
        Ok(())
    }
}

/// The process-wide limiter behind every public form door.
pub fn limiter() -> &'static SlidingLimiter {
    static L: OnceLock<SlidingLimiter> = OnceLock::new();
    L.get_or_init(SlidingLimiter::new)
}

/// Check (and spend) one submission slot for `door` from the caller's address.
pub fn allow(door: &str, headers: &HeaderMap) -> Result<(), u64> {
    limiter().check(door, &client_ip(headers))
}

/// The axum error for an over-limit submission (429 + Retry-After + the friendly sentence).
pub fn limit_error(retry_after_secs: u64) -> crate::error::AppError {
    crate::error::AppError::TooManyRequests {
        retry_after_secs,
        message: LIMIT_SENTENCE.to_string(),
    }
}

// ── honeypot + timer ───────────────────────────────────────────────────────────────────────────

/// True when the hidden honeypot field carries a value.
pub fn trap_filled(v: Option<&str>) -> bool {
    v.map(|s| !s.trim().is_empty()).unwrap_or(false)
}

/// True when the submission passes the timer check. ABSENT or empty -> pass (legacy embeds).
/// Present -> must parse as a ms epoch whose age is between 3 seconds and 2 hours.
pub fn form_ts_ok(raw: Option<&str>) -> bool {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Ok(ts) = s.parse::<i64>() else {
        return false;
    };
    let now_ms = chrono::Utc::now().timestamp_millis();
    let age = now_ms.saturating_sub(ts);
    if age < 0 {
        return false;
    }
    (MIN_FILL_MS..=MAX_FILL_MS).contains(&age)
}

/// Read `form_ts` from a JSON body whether the caller sent a number or a numeric string.
pub fn ts_from_json(v: Option<&serde_json::Value>) -> Option<String> {
    match v {
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        _ => None,
    }
}

// ── spam scoring ───────────────────────────────────────────────────────────────────────────────

/// Cheap content score for a public lead. `Some(reason)` = hold it in the Spam view.
///
/// Rules: a throwaway email domain, two or more links in the free text, or repeated text.
pub fn spam_reason(texts: &[&str], email: Option<&str>) -> Option<String> {
    if let Some(e) = email.map(str::trim).filter(|e| !e.is_empty()) {
        if crate::security::lead_capture::check_disposable(e).is_err() {
            return Some("throwaway email".to_string());
        }
    }
    let joined = texts
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if joined.is_empty() {
        return None;
    }
    let lower = joined.to_lowercase();
    let links = lower.matches("http://").count()
        + lower.matches("https://").count()
        + lower.matches("www.").count();
    if links >= 2 {
        return Some(format!("{links} links"));
    }
    if repeated_text(&lower) {
        return Some("repeated text".to_string());
    }
    None
}

fn repeated_text(lower: &str) -> bool {
    // 1) a stretched character run ("aaaaaaaa") in the original text
    let mut run_char = 0usize;
    let mut prev = None;
    for c in lower.chars() {
        if Some(c) == prev {
            run_char += 1;
        } else {
            run_char = 1;
            prev = Some(c);
        }
        if run_char >= 8 && !c.is_whitespace() {
            return true;
        }
    }
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '.' && c != '@' && c != '-')
        .filter(|t| !t.is_empty())
        .collect();
    // 2) the same word four times in a row ("buy buy buy buy")
    let mut run = 1usize;
    for i in 1..tokens.len() {
        if tokens[i] == tokens[i - 1] {
            run += 1;
            if run >= 4 {
                return true;
            }
        } else {
            run = 1;
        }
    }
    if tokens.len() < 6 {
        return false;
    }
    // 3) one word makes up 60%+ of a long text (>= 8 words)
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for t in &tokens {
        *counts.entry(*t).or_default() += 1;
    }
    let top = counts.values().copied().max().unwrap_or(0);
    if tokens.len() >= 8 && top * 5 >= tokens.len() * 3 {
        return true;
    }
    // 4) the same sentence (3+ words) three or more times
    let mut segs: Vec<String> = lower
        .split(['.', '!', '?', '\n'])
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| s.split_whitespace().count() >= 3)
        .collect();
    let n = segs.len();
    if n >= 3 {
        segs.sort();
        let mut r = 1usize;
        for i in 1..n {
            if segs[i] == segs[i - 1] {
                r += 1;
                if r >= 3 {
                    return true;
                }
            } else {
                r = 1;
            }
        }
    }
    false
}

// ── Turnstile ──────────────────────────────────────────────────────────────────────────────────

const SITEVERIFY: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

/// Verify a Turnstile token server-side. No token -> `true` (legacy callers and off-domain
/// cards carry none; trap + timer + limit still guard them). A token Cloudflare refuses -> `false`.
/// A transport failure to Cloudflare fails OPEN with a warning: a Cloudflare outage must not shut
/// every customer's lead form.
pub async fn turnstile_ok(token: Option<&str>, ip: &str) -> bool {
    let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return true;
    };
    let Some(secret) = turnstile_secret() else {
        tracing::warn!(
            "turnstile: token sent but TURNSTILE_SECRET_KEY is not configured — skipped"
        );
        return true;
    };
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("turnstile: client build failed ({e}) — skipped");
            return true;
        }
    };
    let resp = client
        .post(SITEVERIFY)
        .form(&[
            ("secret", secret.as_str()),
            ("response", token),
            ("remoteip", ip),
        ])
        .send()
        .await;
    match resp {
        Ok(r) => match r.json::<serde_json::Value>().await {
            Ok(v) => {
                let ok = v.get("success").and_then(|s| s.as_bool()).unwrap_or(false);
                if !ok {
                    tracing::info!(
                        codes = %v.get("error-codes").cloned().unwrap_or(serde_json::Value::Null),
                        "turnstile refused a public form token"
                    );
                }
                ok
            }
            Err(e) => {
                tracing::warn!("turnstile: unreadable siteverify body ({e}) — skipped");
                true
            }
        },
        Err(e) => {
            tracing::warn!("turnstile: siteverify unreachable ({e}) — skipped");
            true
        }
    }
}

/// The implicit-render Turnstile widget markup, for a first-party form. The widget inserts its
/// own hidden `cf-turnstile-response` input INSIDE the div, so placing the div inside the form
/// posts the token with the form.
pub fn turnstile_widget_html() -> String {
    match turnstile_site_key() {
        Some(key) => format!(
            "<div class=\"cf-turnstile\" data-sitekey=\"{key}\"></div>\n\
<script src=\"https://challenges.cloudflare.com/turnstile/v0/api.js\" async defer></script>\n"
        ),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn honeypot_is_filled_only_by_a_value() {
        assert!(!trap_filled(None));
        assert!(!trap_filled(Some("")));
        assert!(!trap_filled(Some("   ")));
        assert!(trap_filled(Some("http://spam.example")));
    }

    #[test]
    fn timer_absent_passes_and_bad_ages_fail() {
        assert!(form_ts_ok(None), "legacy embed with no timestamp passes");
        assert!(form_ts_ok(Some("")));
        let now = chrono::Utc::now().timestamp_millis();
        assert!(!form_ts_ok(Some(&now.to_string())), "too fast");
        assert!(!form_ts_ok(Some(&(now - 2_000).to_string())), "under 3s");
        assert!(
            form_ts_ok(Some(&(now - 10_000).to_string())),
            "10s is human"
        );
        assert!(
            form_ts_ok(Some(&(now - 60 * 60 * 1000).to_string())),
            "1h ok"
        );
        assert!(
            !form_ts_ok(Some(&(now - 3 * 60 * 60 * 1000).to_string())),
            "over 2h"
        );
        assert!(!form_ts_ok(Some("not-a-number")));
        assert!(
            !form_ts_ok(Some(&(now + 60_000).to_string())),
            "from the future"
        );
    }

    #[test]
    fn limiter_allows_five_then_refuses_the_sixth() {
        let l = SlidingLimiter::new();
        for i in 0..5 {
            assert!(l.check("door-a", "1.2.3.4").is_ok(), "hit {i}");
        }
        let err = l.check("door-a", "1.2.3.4").unwrap_err();
        assert!(err >= 1 && err <= WINDOW_SECS);
        assert!(
            l.check("door-b", "1.2.3.4").is_ok(),
            "another door is its own bucket"
        );
        assert!(
            l.check("door-a", "5.6.7.8").is_ok(),
            "another address is its own bucket"
        );
    }

    #[test]
    fn spam_scoring_flags_links_disposable_and_repeats() {
        assert!(spam_reason(&["hello there, call me"], None).is_none());
        assert_eq!(
            spam_reason(&["see https://a.example and https://b.example"], None).as_deref(),
            Some("2 links")
        );
        assert_eq!(
            spam_reason(&["hello"], Some("x@mailinator.com")).as_deref(),
            Some("throwaway email")
        );
        assert_eq!(
            spam_reason(&["buy buy buy buy now"], None).as_deref(),
            Some("repeated text")
        );
        assert_eq!(
            spam_reason(
                &["hello there friend. hello there friend. hello there friend."],
                None
            )
            .as_deref(),
            Some("repeated text")
        );
        assert!(spam_reason(&["aaaaaaaaaaaa"], None).is_some());
        assert!(spam_reason(&["I would like a quote for a booking app please"], None).is_none());
    }

    #[test]
    fn first_party_hosts_only() {
        assert!(host_is_first_party("funnelswift.net"));
        assert!(host_is_first_party("app.funnelswift.net:443"));
        assert!(host_is_first_party("KNtcrd.com"));
        assert!(host_is_first_party("swiftsoftware.net"));
        assert!(!host_is_first_party("cards.customer.com"));
        assert!(!host_is_first_party("evilfunnelswift.net"));
    }
}
