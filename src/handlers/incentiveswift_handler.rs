use crate::auth::middleware::AuthUser;
use crate::error::AppResult;
use crate::security::provider_key_crypto;
use crate::state::AppState;
use axum::{extract::State, Json};
use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

/// Returns IncentiveSwift connection config for the FunnelSwift mobile app.
/// Looks up the user's IncentiveSwift API key in the app's per-product credential store
/// (`provider_keys`, provider = 'incentiveswift'), the same store the CoreSwift connection uses
/// and the row the Integration Center edits (kanban t_0aaf0bc5 — the `target_software` table it
/// used to read was retired: 0 rows, no dispatcher, and it duplicated both `webhooks` and this).
///
/// CREDENTIAL CONTRACT (kanban t_63840ff2)
/// --------------------------------------
/// `provider_keys.api_key` is CIPHERTEXT at rest, so it is decrypted here — a ciphertext can
/// never be a usable bearer. This endpoint is a deliberate CONFIG HAND-OFF, not a read-back: the
/// caller is the tenant's own authenticated device and the key being handed over is that tenant's
/// own credential, which the app then uses as `Authorization: Bearer <key>` when it calls
/// IncentiveSwift directly (FunnelSwift-Mobile `getIncentiveSwiftConfig` -> `getCampaigns`,
/// CampaignsPicker). Masking it would silently break campaign loading, so the plaintext stays on
/// THIS response only, while `api_key_masked` carries the same shape every other credential
/// surface uses. No other endpoint returns the key, and the ciphertext is never returned.
pub async fn get_incentiveswift_config(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| crate::error::AppError::BadRequest("Invalid tenant".into()))?;

    let base_url =
        std::env::var("IS_BASE_URL").unwrap_or_else(|_| "https://incentiveswift.com".to_string());

    // Look up the tenant's IncentiveSwift connection. This is the Integration Center's own
    // credential store, so the tenant manages it on the Integrations screen — no name matching.
    let row = sqlx::query(
        "SELECT api_key, is_active FROM provider_keys WHERE tenant_id = $1 AND provider = 'incentiveswift' AND is_active = true LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;

    let stored: Option<String> = row
        .as_ref()
        .and_then(|r| r.try_get("api_key").unwrap_or(None));
    let is_active = row
        .as_ref()
        .map(|r| r.try_get::<bool, _>("is_active").unwrap_or(false))
        .unwrap_or(false);

    // Decrypt for USE (never return the stored bytes).
    let key = provider_key_crypto::decrypt_optional(&state.pool, stored.as_deref()).await?;
    let has_key = key.as_ref().map(|k| !k.is_empty()).unwrap_or(false);
    let campaigns_url = format!("{}/api/v1/campaigns", base_url);

    Ok(Json(json!({
        "connected": has_key && is_active,
        "api_key": key.clone().unwrap_or_default(),
        "api_key_masked": key
            .as_deref()
            .map(provider_key_crypto::mask)
            .unwrap_or_default(),
        "base_url": base_url,
        "campaigns_url": campaigns_url,
        "enabled": true
    })))
}

/// Shared server-side campaign fetch: looks up the tenant's IncentiveSwift key, calls
/// `/api/v1/campaigns`, and returns name/status/type/slug + the public play link. `Ok(None)` means
/// the workspace has no active IncentiveSwift connection; `Ok(Some(campaigns))` is a connected
/// account (possibly with zero campaigns). Never returns the raw key. Used by both the
/// authenticated console route and the public funnel "Claim reward" dropdown.
pub async fn campaigns_for_tenant(
    state: &AppState,
    tenant_id: Uuid,
) -> AppResult<Option<Vec<Value>>> {
    let base_url =
        std::env::var("IS_BASE_URL").unwrap_or_else(|_| "https://incentiveswift.com".to_string());
    // The public play host is where a recipient actually opens the campaign; it is NOT always the API
    // host (`incentiveswift.com` answers the API, the app host serves /play/<slug>).
    let public_url = std::env::var("IS_PUBLIC_URL")
        .unwrap_or_else(|_| "https://app.incentiveswift.com".to_string());

    let row = sqlx::query(
        "SELECT api_key FROM provider_keys WHERE tenant_id = $1 AND provider = 'incentiveswift' AND is_active = true LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(&state.pool)
    .await?;
    let stored: Option<String> = row.and_then(|r| r.try_get("api_key").unwrap_or(None));
    let key = provider_key_crypto::decrypt_optional(&state.pool, stored.as_deref()).await?;
    let Some(key) = key.filter(|k| !k.trim().is_empty()) else {
        return Ok(None);
    };

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let response = match client
        .get(format!("{base_url}/api/v1/campaigns"))
        .bearer_auth(&key)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(Some(vec![])),
    };

    let body: Value = response.json().await.unwrap_or_else(|_| json!([]));
    let list = body
        .get("campaigns")
        .and_then(|v| v.as_array())
        .cloned()
        .or_else(|| body.as_array().cloned())
        .unwrap_or_default();

    let campaigns: Vec<Value> = list
        .into_iter()
        .map(|c| {
            let slug = c.get("slug").and_then(|v| v.as_str()).unwrap_or("");
            json!({
                "id": c.get("id").cloned().unwrap_or(Value::Null),
                "name": c.get("name").cloned().unwrap_or(Value::Null),
                "status": c.get("status").cloned().unwrap_or(Value::Null),
                "type": c.get("type").cloned().unwrap_or(Value::Null),
                "slug": slug,
                "link": if slug.is_empty() { Value::Null } else { json!(format!("{public_url}/play/{slug}")) },
            })
        })
        .collect();

    Ok(Some(campaigns))
}

/// `GET /api/v1/incentiveswift/campaigns` — the tenant's IncentiveSwift campaigns, AS SHAREABLE LINKS.
///
/// Why this exists next to `/config`: that endpoint hands the raw credential to the MOBILE app so it
/// can call IncentiveSwift itself. A web screen has no business holding a bearer that reads the whole
/// loyalty account, so this route does the call server-side and returns only what a screen shows —
/// name, status, type, slug and the public play link. It is TENANT-SCOPED by construction: the key is
/// looked up for the caller's own tenant, so one workspace can never see another's campaigns, and a
/// workspace with no connection is refused with a sentence that names the fix instead of an empty list
/// that looks like "you have no campaigns".
pub async fn list_incentiveswift_campaigns(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| crate::error::AppError::BadRequest("Invalid tenant".into()))?;

    match campaigns_for_tenant(&state, tenant_id).await? {
        None => Err(crate::error::AppError::Validation(
            "Connect IncentiveSwift first — paste its API key on the Integrations screen. Campaign \
             links appear here once it is connected."
                .into(),
        )),
        Some(campaigns) => Ok(Json(json!({
            "connected": true,
            "count": campaigns.len(),
            "campaigns": campaigns,
        }))),
    }
}
