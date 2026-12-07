//! A redacting HTTP trace layer.
//!
//! The stock `TraceLayer::new_for_http()` records nothing but method/uri/version today, so there
//! is nothing to leak — but the moment header capture is switched on (or a future edit adds it) a
//! bearer token, session cookie or password lands verbatim in every request's debug line, and the
//! audit (2026-12-07) flagged exactly this: a default TraceLayer with no redaction denylist.
//!
//! This module supplies a `MakeSpan` and an `OnResponse` that DO capture headers — so a request is
//! actually debuggable — while substituting `[REDACTED]` for any header whose NAME is in the
//! denylist. The denylist is a NAME list (never a value scan): the value of a sensitive header is
//! dropped wholesale, so it can never leak even if the header name is misspelled.

use axum::http::{HeaderMap, HeaderValue, Request, Response};
use std::time::Duration;
use tower_http::trace::{MakeSpan, OnResponse};
use tracing::{Level, Span};

const REDACTED: &str = "[REDACTED]";

/// Header/field names whose VALUE must never be logged. Matching is case-insensitive substring:
/// `Authorization`, `x-api-key`, `X-CSRF-Token`, `password` and `api_key` are all caught.
/// Over-redaction is safe (a redacted value is never a leak); under-redaction is the bug.
const SENSITIVE_NAMES: &[&str] = &[
    "authorization",
    "cookie",
    "password",
    "api_key",
    "api-key",
    "key_sealed",
    "token",
    "secret",
    "email",
    "phone",
];

/// True when a header (or tracing field) named `name` must have its value redacted.
pub fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_NAMES.iter().any(|s| lower.contains(s))
}

/// Clone `headers`, replacing the VALUE of every sensitive header with `[REDACTED]`.
pub fn redact_headers(headers: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::with_capacity(headers.len());
    for (name, value) in headers.iter() {
        let v = if is_sensitive_name(name.as_str()) {
            HeaderValue::from_static(REDACTED)
        } else {
            value.clone()
        };
        out.append(name.clone(), v);
    }
    out
}

/// The span builder for the redacting trace layer. Keeps the default field shape
/// (`method`, `uri`, `version`) and adds `headers` with sensitive values redacted.
#[derive(Clone, Debug, Default)]
pub struct RedactMakeSpan;

impl<B> MakeSpan<B> for RedactMakeSpan {
    fn make_span(&mut self, request: &Request<B>) -> Span {
        let headers = redact_headers(request.headers());
        tracing::span!(
            target: "tower_http::trace",
            Level::DEBUG,
            "request",
            method = %request.method(),
            uri = %request.uri(),
            version = ?request.version(),
            headers = ?headers,
        )
    }
}

/// The response recorder: the same `finished processing request` event as the default, but
/// response headers are redacted (a `Set-Cookie` carries the session cookie).
#[derive(Clone, Debug, Default)]
pub struct RedactOnResponse;

impl<B> OnResponse<B> for RedactOnResponse {
    fn on_response(self, response: &Response<B>, latency: Duration, _span: &Span) {
        let headers = redact_headers(response.headers());
        let latency = format!("{} ms", latency.as_millis());
        tracing::debug!(
            target: "tower_http::trace",
            latency = %latency,
            status = %response.status().as_u16(),
            response_headers = ?headers,
            "finished processing request"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_names_are_caught_case_insensitively() {
        for name in [
            "authorization",
            "Authorization",
            "AUTHORIZATION",
            "cookie",
            "Cookie",
            "password",
            "x-api-key",
            "X-API-Key",
            "api_key",
            "x-webhook-secret",
            "X-CSRF-Token",
            "x-access-token",
            "x-user-email",
            "x-user-phone",
        ] {
            assert!(is_sensitive_name(name), "{name} must be redacted");
        }
    }

    #[test]
    fn harmless_names_are_left_alone() {
        for name in [
            "user-agent",
            "accept",
            "content-type",
            "x-request-id",
            "origin",
        ] {
            assert!(!is_sensitive_name(name), "{name} must not be redacted");
        }
    }

    #[test]
    fn redact_headers_replaces_values_not_names() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            HeaderValue::from_static("Bearer fs_secret"),
        );
        headers.insert("user-agent", HeaderValue::from_static("probe"));
        headers.insert("x-api-key", HeaderValue::from_static("secret-value"));

        let out = redact_headers(&headers);

        assert_eq!(out.get("authorization").unwrap(), "[REDACTED]");
        assert_eq!(out.get("x-api-key").unwrap(), "[REDACTED]");
        assert_eq!(out.get("user-agent").unwrap(), "probe");
    }
}
