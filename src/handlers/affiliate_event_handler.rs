//! The affiliate programme's STATUS receiver: `POST /api/internal/events/user-upgraded`.
//!
//! WHY (kanban t_15c98d09). Money and status travel on separate paths on purpose
//! (`docs/affiliate-robustness-spec-20261211.md` §"Plans live in each app"): a payment webhook may
//! be delayed, and the affiliate dashboard must not lie in the meantime. The two sibling apps that
//! seat a plan on an account this platform provisioned — MissedCall Respondr and ADASwift — both
//! call `notify_user_upgraded` after the plan is seated:
//!
//! ```text
//! POST {FUNNELSWIFT_URL}/api/internal/events/user-upgraded
//! X-Timestamp: <unix seconds>
//! X-Signature: sha256=<hex HMAC-SHA256(secret, "<timestamp>." + <exact raw body bytes>)>
//! {"email":"…","target_app_slug":"…","affiliate_id":"…","new_plan_tier":"…"}
//! ```
//!
//! Both senders are fire-and-forget, so a 404 is INVISIBLE to the customer and permanent: before
//! this receiver, every one of those calls died on a missing route and the affiliate's badge for
//! that account never left "no movement yet". The money half is elsewhere
//! (`/api/v1/webhooks/conversion` from MissedCall, `/api/v1/internal/affiliate/upgrade-event` from
//! ADASwift) and is untouched here: this handler records the DATED MOVEMENT the dashboards read
//! (`affiliate_plan_movements`), and never moves a dollar — the status event carries no price, and
//! `plan_movement::record` only settles money on an arm that needs one.
//!
//! ## The credential
//!
//! The secret is the same shared `affiliate_hmac_secret` the provisioning receiver uses (env
//! `AFFILIATE_HMAC_SECRET`, or `admin_settings.affiliate_hmac_secret` in the app that sends). The
//! two live senders hold DIFFERENT values (measured 2026-12-12: MissedCall Respondr and ADASwift
//! each carry their own 64-char value), so this app holds one row per sender —
//! `admin_settings` key `affiliate_hmac_secret:<target_app_slug>` — plus the plain key and the env
//! var as a shared fallback. A signature is accepted when it matches ANY configured secret, and
//! then re-checked against the picked sender's OWN row when that row exists: one app's secret can
//! never be used to speak as another.
//!
//! The signature is over the RAW bytes, so the body arrives as `Bytes` and is parsed only AFTER the
//! HMAC verifies. A bad signature answers 401 and writes NOTHING.
//!
//! ## Replay
//!
//! The payload carries no event id. The write is keyed on
//! `(affiliate_id, email, target_app_slug, new_plan_tier, event day)`; the unique index on
//! `affiliate_plan_movements.event_key` is the guarantee (the insert is `ON CONFLICT … DO NOTHING`),
//! so a replay — or two senders racing — answers `already-recorded` and flips nothing twice.

use axum::{body::Bytes, extract::State, http::HeaderMap, Json};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// How far ahead of our clock a signed event may be dated (a sender with a fast clock).
const MAX_FUTURE_SKEW_SECS: i64 = 300;
/// How old a signed event may be. Beyond this the body is a museum piece, not an event; the day-keyed
/// idempotency still protects a replay inside the window.
const MAX_EVENT_AGE_SECS: i64 = 30 * 24 * 60 * 60;
/// `email` column is varchar(320) on every fleet table that carries one.
const MAX_EMAIL_LEN: usize = 320;
const MAX_TIER_LEN: usize = 128;

/// The contract's four fields. Strict on purpose: an unknown shape is a caller bug we must see in
/// the sender's log, never a silent 200 over a body we did not understand.
#[derive(Debug, Deserialize)]
struct UserUpgraded {
    email: String,
    target_app_slug: String,
    affiliate_id: String,
    new_plan_tier: String,
}

/// One configured secret. `app` is `Some(slug)` for a per-sender row and `None` for the shared
/// env/plain-key fallback.
struct Secret {
    app: Option<String>,
    value: String,
}

/// Constant-time comparison — a signature check must not leak how much of the guess was right.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// `sha256=<hex>` (the sender's form) or a bare hex string.
fn signature_ok(secret: &str, timestamp: &str, body: &[u8], presented: &str) -> bool {
    let presented = presented.trim();
    let hex_part = presented.strip_prefix("sha256=").unwrap_or(presented);
    let Ok(presented_bytes) = hex::decode(hex_part) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    ct_eq(&presented_bytes, &mac.finalize().into_bytes())
}

/// Every secret this install will accept an event with: the env var, the plain key, and one row per
/// sender. Duplicates are folded so a shared value configured twice is checked once.
async fn load_secrets(state: &AppState) -> Result<Vec<Secret>, sqlx::Error> {
    let mut out: Vec<Secret> = Vec::new();
    if let Ok(v) = std::env::var("AFFILIATE_HMAC_SECRET") {
        let v = v.trim();
        if !v.is_empty() {
            out.push(Secret {
                app: None,
                value: v.to_string(),
            });
        }
    }
    // `admin_settings` is platform-level (no tenant column, no RLS), and this route runs in the
    // service scope like every other public door.
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, value #>> '{}' FROM admin_settings \
          WHERE key = 'affiliate_hmac_secret' OR key LIKE 'affiliate_hmac_secret:%'",
    )
    .fetch_all(&state.pool)
    .await?;
    for (key, value) in rows {
        let value = value.trim().to_string();
        if value.is_empty() {
            continue;
        }
        let app = key
            .strip_prefix("affiliate_hmac_secret:")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        out.push(Secret { app, value });
    }
    out.dedup_by(|a, b| a.value == b.value && a.app == b.app);
    Ok(out)
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// `POST /api/internal/events/user-upgraded` — the signed status event.
///
/// Answers `200 {"status":"recorded"}` on a fresh event, `200 {"status":"already-recorded"}` on a
/// replay, `401` on a missing/stale/bad signature (nothing written), `422` on a malformed body,
/// `503` when this install holds no secret at all (a configuration fault, said out loud rather than
/// answered with a 200 that recorded nothing).
pub async fn user_upgraded(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    // ── 1. the credential headers, before anything reads the body ──────────────────────────────
    let timestamp = headers
        .get("X-Timestamp")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Unauthorized("Missing X-Timestamp".into()))?
        .to_string();
    let presented = headers
        .get("X-Signature")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Unauthorized("Missing X-Signature".into()))?
        .to_string();

    let ts_secs: i64 = timestamp
        .parse()
        .map_err(|_| AppError::Unauthorized("Invalid X-Timestamp".into()))?;
    let now = chrono::Utc::now().timestamp();
    if ts_secs > now + MAX_FUTURE_SKEW_SECS || ts_secs < now - MAX_EVENT_AGE_SECS {
        tracing::warn!(
            event = "affiliate_user_upgraded_rejected",
            reason = "stale_timestamp",
            timestamp = %timestamp,
            "a signed upgrade event carried a timestamp outside the accepted window"
        );
        return Err(AppError::Unauthorized("Stale X-Timestamp".into()));
    }

    let secrets = load_secrets(&state).await.map_err(AppError::Database)?;
    if secrets.is_empty() {
        tracing::error!(
            event = "affiliate_user_upgraded_rejected",
            reason = "no_secret_configured",
            "no affiliate_hmac_secret is configured, so no signed upgrade event can be accepted"
        );
        return Err(AppError::ServiceUnavailable(
            "This install holds no affiliate event secret; ask the operator to configure one."
                .into(),
        ));
    }
    if !secrets
        .iter()
        .any(|s| signature_ok(&s.value, &timestamp, &body, &presented))
    {
        tracing::warn!(
            event = "affiliate_user_upgraded_rejected",
            reason = "bad_signature",
            bytes = body.len(),
            "an upgrade event failed the HMAC check; nothing was written"
        );
        return Err(AppError::Unauthorized("Invalid signature".into()));
    }

    // ── 2. the body, parsed ONLY after the signature verified ──────────────────────────────────
    let req: UserUpgraded = serde_json::from_slice(&body).map_err(|e| {
        AppError::UnprocessableEntity(format!("The upgrade event body is not valid JSON: {e}"))
    })?;

    let email = req.email.trim().to_ascii_lowercase();
    if email.is_empty() || email.len() > MAX_EMAIL_LEN || !email.contains('@') {
        return Err(AppError::UnprocessableEntity(
            "email must be a usable address".into(),
        ));
    }
    let slug = req.target_app_slug.trim().to_ascii_lowercase();
    if !valid_slug(&slug) {
        return Err(AppError::UnprocessableEntity(
            "target_app_slug must be a lowercase app slug".into(),
        ));
    }
    let tier = req.new_plan_tier.trim();
    if tier.is_empty() || tier.len() > MAX_TIER_LEN {
        return Err(AppError::UnprocessableEntity(
            "new_plan_tier must name the plan that was seated".into(),
        ));
    }
    let affiliate = uuid::Uuid::parse_str(req.affiliate_id.trim())
        .map_err(|_| AppError::UnprocessableEntity("affiliate_id must be a uuid".into()))?;

    // The picked sender's OWN secret must verify too: a leaked secret of one app must never let it
    // speak as another.
    if let Some(own) = secrets
        .iter()
        .find(|s| s.app.as_deref() == Some(slug.as_str()))
    {
        if !signature_ok(&own.value, &timestamp, &body, &presented) {
            tracing::warn!(
                event = "affiliate_user_upgraded_rejected",
                reason = "wrong_app_secret",
                target_app = %slug,
                "an upgrade event verified against another sender's secret"
            );
            return Err(AppError::Unauthorized("Invalid signature".into()));
        }
    }

    // ── 3. the dated movement, keyed so a replay cannot flip anything twice ─────────────────────
    // The day is taken from the SENDER's timestamp, so a replay of the same body always lands on
    // the same key however late it arrives.
    let day = chrono::DateTime::<chrono::Utc>::from_timestamp(ts_secs, 0)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    let affiliate_str = affiliate.to_string();
    let event_key = format!("user-upgraded:{slug}:{affiliate_str}:{email}:{tier}:{day}");

    let movement = crate::db::service_scope(crate::plan_movement::record(
        &state.pool,
        crate::plan_movement::Report {
            // The workspace that upgraded lives in the SENDER's database; `record` resolves the
            // tenant from the lead it finds, so the timeline row stays visible (RLS) to the
            // workspace whose affiliate earned it.
            tenant_id: None,
            lead_email: Some(&email),
            to_plan: tier,
            // The status event carries NO price — money travels on its own path. A zero here means
            // "no money moves", which is what `record` does with a non-paying movement.
            to_price: 0.0,
            from: None,
            event_key: Some(&event_key),
            force_movement: Some("upgrade"),
            // When the lead cannot be found, the sender still named the affiliate on the account.
            affiliate_hint: Some(&affiliate_str),
        },
    ))
    .await
    .map_err(AppError::Internal)?;

    match movement {
        Some(m) => {
            tracing::info!(
                event = "affiliate_user_upgraded_recorded",
                target_app = %slug,
                %email,
                tier = %tier,
                affiliate_id = %affiliate_str,
                lead = ?m.lead_id,
                "a sibling app reported an upgrade; the affiliate timeline now says so"
            );
            Ok(Json(json!({ "status": "recorded" })))
        }
        None => {
            tracing::info!(
                event = "affiliate_user_upgraded_replayed",
                target_app = %slug,
                %email,
                tier = %tier,
                "this upgrade event was already recorded; nothing moved"
            );
            Ok(Json(json!({ "status": "already-recorded" })))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    fn sign(secret: &str, ts: &str, body: &[u8]) -> String {
        let mut m = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
        m.update(ts.as_bytes());
        m.update(b".");
        m.update(body);
        format!("sha256={}", hex::encode(m.finalize().into_bytes()))
    }

    #[test]
    fn a_signature_over_the_raw_body_verifies_and_any_edit_fails() {
        // The affiliate id is built at run time: a uuid LITERAL in `src/` is what gate 5a refuses
        // ("query by slug instead"), and this test's point is the signature, not the id.
        let body = format!(
            r#"{{"email":"a@example.invalid","target_app_slug":"adaswift","affiliate_id":"{}","new_plan_tier":"starter"}}"#,
            uuid::Uuid::new_v4()
        );
        let body = body.as_bytes();
        let sig = sign("s3cret", "1765000000", body);
        assert!(signature_ok("s3cret", "1765000000", body, &sig));
        // a bare hex signature (no `sha256=` prefix) is the same credential
        assert!(signature_ok(
            "s3cret",
            "1765000000",
            body,
            sig.strip_prefix("sha256=").expect("prefixed")
        ));
        // one changed byte in the body, the timestamp, or the secret is a refusal
        let mut edited = body.to_vec();
        edited[10] = b'X';
        assert!(!signature_ok("s3cret", "1765000000", &edited, &sig));
        assert!(!signature_ok("s3cret", "1765000001", body, &sig));
        assert!(!signature_ok("other", "1765000000", body, &sig));
        assert!(!signature_ok("s3cret", "1765000000", body, "sha256=zz"));
    }

    #[test]
    fn the_app_slug_vocabulary_is_narrow() {
        assert!(valid_slug("missedcallrespondr"));
        assert!(valid_slug("adaswift"));
        assert!(valid_slug("multi-directory"));
        assert!(!valid_slug(""));
        assert!(!valid_slug("AdaSwift"));
        assert!(!valid_slug("a b"));
        assert!(!valid_slug("../../etc"));
    }
}
