//! The ONE outbound HTTP client constructor.
//!
//! Every operator-configured URL this app dials — the CoreSwift hub, the mail providers — must
//! build its client HERE, not with a bare `reqwest::Client::new()`, so a URL that resolved
//! publicly when it was saved cannot be re-pointed at a private address before the dial, and a
//! response can never bounce a redirect into an internal host (the audit's Stage A2).
//!
//! The SSRF predicate is the guard already proven on the webhook delivery path
//! (`handlers::webhook_handler::validate_webhook_url`): it re-resolves the host and refuses
//! loopback/private/link-local/unspecified/broadcast addresses, reserved internal hostnames and
//! the cloud metadata endpoint. Redirects are off and the whole request is bounded by `timeout`.
//!
//! No behaviour change for a well-formed, publicly-resolving operator URL: the guard only refuses
//! the URLs the webhook path already refuses, and the timeout is the caller's existing bound.

use std::time::Duration;

/// Build the app's one SSRF-safe client for `url`. Returns the client, or a refusal sentence.
pub(crate) fn ssrf_safe_client(url: &str, timeout: Duration) -> Result<reqwest::Client, String> {
    crate::handlers::webhook_handler::validate_webhook_url(url)
        .map_err(|e| format!("refused by the SSRF guard: {e}"))?;
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| format!("http client error: {e}"))
}
