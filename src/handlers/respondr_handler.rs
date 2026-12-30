//! MissedCall Respondr campaigns for the mobile app (`GET /api/v1/campaigns?source=respondr`,
//! CAMPAIGNS-API.md).
//!
//! The mobile app asks "does this workspace have a MissedCall Respondr connection, and if so, what
//! are its text-in campaigns?" The account data lives in the sibling MissedCall Respondr app
//! (Automation's lane — FunnelSwift never writes it), so this is a READ-ONLY cross-app call.
//!
//! # The connection
//! There is no BYOK credential here (unlike `incentiveswift_handler`, which reads a pasted API key
//! from `provider_keys`). A MissedCall Respondr account is linked to a FunnelSwift workspace by the
//! OWNER'S EMAIL — the same join key the tag→free-account door (`app_provision.rs`) already uses to
//! mint sibling accounts. We therefore hand the sibling the caller's email (and, for a future
//! stable link, the FunnelSwift `source_tenant_id`) and let IT resolve its own tenant.
//!
//! # The call (mirrors `app_provision::provision_one`)
//! ```text
//! POST {MISSEDCALL_URL}/api/v1/internal/respondr-campaigns
//! x-internal-key: <shared INTERNAL_SYNC_KEY>
//! { "source_tenant_id": "<funnelswift tenant uuid>", "email": "owner@example.com" }
//! ```
//! The sibling's answer is the mobile contract verbatim:
//! ```text
//! 200 { "connected": true, "respondr_number": "(555) 010-0142",
//!       "campaigns": [ { "id": "9", "name": "New customer welcome",
//!                        "summary": "4 texts over 7 days", "keyword": "JOIN",
//!                        "type": "keyword" } ] }
//! 200 { "connected": false }        // no linked account — still 200, never an error
//! ```
//! `summary`/`keyword` come from the campaign's `metadata`; `type` is `campaigns.kind`, so the
//! mobile app can tell campaign kinds apart and never send the wrong message.
//!
//! # Degradation rule (same as the spec)
//! `connected` is REQUIRED by the app ("Try again" without it), so a not-connected account, a
//! sibling that is down, a sibling that has not yet mounted the internal route, and an unparseable
//! reply all collapse to `None` → the handler answers `200 {connected:false}`. Nothing here can
//! turn a sibling outage into a 5xx on OUR door.

use std::time::Duration;

use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::AppResult;
use crate::state::AppState;

/// The sibling route Automation owns (MissedCall Respondr side). Kept as a named const so the
/// contract is one place and the write-up cannot drift from the code.
pub const RESPONDR_CAMPAIGNS_PATH: &str = "/api/v1/internal/respondr-campaigns";

/// Ask MissedCall Respondr for this workspace's campaigns.
///
/// Returns `Some(payload)` with the mobile contract `{connected:true, respondr_number, campaigns}`
/// when the sibling confirms a connection, and `None` on every not-connected / unreachable /
/// malformed answer. Never errors: the spec makes this branch always a 200.
pub async fn campaigns_for_tenant(
    state: &AppState,
    tenant_id: Uuid,
    email: &str,
) -> AppResult<Option<Value>> {
    // Same env-first/loopback-default resolution as the tag→free-account caller.
    let Some(base) = crate::app_provision::base_url("missedcallrespondr") else {
        tracing::warn!("[respondr] no base URL for missedcallrespondr; answering not connected");
        return Ok(None);
    };

    let url = format!("{base}{RESPONDR_CAMPAIGNS_PATH}");
    let body = json!({
        "source_tenant_id": tenant_id.to_string(),
        "email": email.trim(),
    });

    let resp = match reqwest::Client::new()
        .post(&url)
        .header("x-internal-key", &state.internal_sync_key)
        .json(&body)
        .timeout(Duration::from_secs(5))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(url = %url, error = %e, "[respondr] sibling unreachable; answering not connected");
            return Ok(None);
        }
    };

    // Only 2xx is a success, and even a sibling error is "not connected", never our 5xx.
    let status = resp.status();
    let parsed: Value = match resp.json::<Value>().await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(url = %url, status = %status, error = %e, "[respondr] unparseable reply; answering not connected");
            return Ok(None);
        }
    };

    if parsed.get("connected").and_then(Value::as_bool) != Some(true) {
        return Ok(None);
    }

    let respondr_number = parsed
        .get("respondr_number")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default();

    // Coerce each campaign into the mobile contract {id, name, summary, keyword, type}. `id` may
    // arrive as a number or a string (the spec example is a bare number); the app stringifies either
    // way.
    let campaigns = parsed
        .get("campaigns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let id = c
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| c.get("id").map(Value::to_string));
            let name = c.get("name").and_then(Value::as_str).map(str::to_string);
            let (Some(id), Some(name)) = (id, name) else {
                return None;
            };
            Some(json!({
                "id": id,
                "name": name,
                "summary": c.get("summary").cloned().unwrap_or(Value::Null),
                "keyword": c.get("keyword").cloned().unwrap_or(Value::Null),
                // The campaign KIND (MissedCall Respondr `campaigns.kind`, free text). The sibling
                // sends it as `type` (its model field is `kind`); we accept either so the mobile app
                // can distinguish "keyword" from "missed-call-text-back" / "booking" and never send
                // the wrong message for a campaign.
                "type": c
                    .get("type")
                    .cloned()
                    .or_else(|| c.get("kind").cloned())
                    .unwrap_or(Value::Null),
            }))
        })
        .collect::<Vec<_>>();

    Ok(Some(json!({
        "connected": true,
        "respondr_number": respondr_number,
        "campaigns": campaigns,
    })))
}
