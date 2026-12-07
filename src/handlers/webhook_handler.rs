use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::json;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::features;
use crate::models::webhook::*;
use crate::state::AppState;

/// `webhooks.name` is `varchar(255)`. The webhook screen is a PANEL door, so a name the column
/// cannot hold is REFUSED with a 422 that names the field instead of reaching the INSERT.
///
/// MEASURED LIVE 2026-11-27 at the origin: `POST /api/v1/webhooks` answered
/// `500 {"error":"Database error"}` for a 300-character `name` and for a `name` holding U+0000, and
/// `PUT /api/v1/webhooks/{id}` did the same on the edit screen — both saved nothing and named no
/// field. The `secret` is a machine value, so the ONE byte no text column can store is SCRUBBED from
/// it rather than refused (the rest of the pasted secret is what the operator meant).
const WEBHOOK_NAME_CHARS: usize = 255;

/// Refuse a webhook name the column cannot hold, naming it, instead of failing inside the INSERT.
fn check_webhook_name(name: &str) -> AppResult<()> {
    crate::security::display_name::check_len(name, WEBHOOK_NAME_CHARS, "name")
        .map_err(AppError::UnprocessableEntity)
}

/// SSRF guard: webhook URLs must be http(s), must not target loopback/private/link-local
/// addresses, the cloud metadata endpoint, or internal hostnames, and must be resolvable.
///
/// `pub(crate)` since kanban t_431faa99: the delivery engine re-runs this on EVERY attempt, not
/// only when the webhook is saved, because a hostname that resolved publicly at create time can be
/// re-pointed at a private address before the first event fires.
pub(crate) fn validate_webhook_url(url: &str) -> AppResult<()> {
    use std::net::ToSocketAddrs;

    let parsed =
        reqwest::Url::parse(url).map_err(|_| AppError::BadRequest("Invalid webhook URL".into()))?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => {
            return Err(AppError::BadRequest(
                "Webhook URL must use http or https".into(),
            ))
        }
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::BadRequest("Webhook URL is missing a host".into()))?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".internal")
        || host_lower == "metadata.google.internal"
    {
        return Err(AppError::BadRequest(
            "Webhook URL points to a forbidden host".into(),
        ));
    }

    let port = parsed.port_or_known_default().unwrap_or(443);
    let mut resolved_any = false;
    if let Ok(addrs) = (host, port).to_socket_addrs() {
        for addr in addrs {
            resolved_any = true;
            match addr.ip() {
                std::net::IpAddr::V4(v4)
                    if v4.is_private()
                        || v4.is_loopback()
                        || v4.is_link_local()
                        || v4.is_unspecified()
                        || v4.is_broadcast() =>
                {
                    return Err(AppError::BadRequest(
                        "Webhook URL resolves to a private/loopback address".into(),
                    ))
                }
                std::net::IpAddr::V6(v6) if v6.is_loopback() || v6.is_unspecified() => {
                    return Err(AppError::BadRequest(
                        "Webhook URL resolves to a private/loopback address".into(),
                    ))
                }
                _ => {}
            }
        }
    }
    if !resolved_any {
        return Err(AppError::BadRequest(
            "Webhook URL could not be resolved".into(),
        ));
    }
    Ok(())
}

/// The newest delivery attempt of ONE webhook, as the list screen prints it (see `list_webhooks`).
#[derive(Debug, sqlx::FromRow)]
struct LatestDelivery {
    webhook_id: Uuid,
    status: String,
    status_code: Option<i32>,
    event: String,
    delivered_at: chrono::NaiveDateTime,
    attempt: i32,
    max_attempts: i32,
}

/// `GET /api/v1/webhooks` — the workspace's own endpoints, each carrying the outcome of its MOST
/// RECENT delivery.
///
/// WHY (measured live 2026-11-28): this workspace's only webhook had recorded **24 failed attempts in
/// 24 hours** — every `lead.created`, three attempts each, all `404` from the receiving endpoint —
/// while the console's Status column read `Active` and looked as healthy as a working row. The
/// failures were visible only inside the per-row Log drawer, so a customer's integration could be
/// dead for days with nothing on the screen they actually look at saying so.
///
/// `last_delivery` is the newest `webhook_delivery_log` row for that webhook, or `null` when nothing
/// has ever been attempted (the console then claims nothing). The read is bound to the SAME tenant id
/// as the list, so one workspace can never see another's attempt outcome.
pub async fn list_webhooks(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<serde_json::Value>>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let webhooks = sqlx::query_as::<_, Webhook>(
        "SELECT * FROM webhooks WHERE tenant_id = $1 ORDER BY created_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    // ONE row per webhook: its newest attempt. `DISTINCT ON` pinned to the same leading ORDER BY key
    // is what makes this a single round trip instead of one query per row on the screen.
    let latest = sqlx::query_as::<_, LatestDelivery>(
        "SELECT DISTINCT ON (webhook_id) webhook_id, status, status_code, event, \
                delivered_at, attempt, max_attempts \
         FROM webhook_delivery_log WHERE tenant_id = $1 \
         ORDER BY webhook_id, delivered_at DESC",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;

    let mut by_webhook: std::collections::HashMap<Uuid, serde_json::Value> =
        std::collections::HashMap::new();
    for row in latest {
        by_webhook.insert(
            row.webhook_id,
            json!({
                "status": row.status,
                "status_code": row.status_code,
                "event": row.event,
                "delivered_at": row.delivered_at,
                "attempt": row.attempt,
                "max_attempts": row.max_attempts,
            }),
        );
    }

    let out: Vec<serde_json::Value> = webhooks
        .into_iter()
        .map(|webhook| {
            // The stored secret is ciphertext and is never serialized (models::webhook::Webhook
            // skips it). The console only needs to know whether one is configured.
            let secret_set = webhook
                .secret
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            let mut value =
                serde_json::to_value(&webhook).unwrap_or_else(|_| json!({ "id": webhook.id }));
            let last = by_webhook
                .remove(&webhook.id)
                .unwrap_or(serde_json::Value::Null);
            if let Some(object) = value.as_object_mut() {
                object.insert("secret_set".to_string(), json!(secret_set));
                object.insert("last_delivery".to_string(), last);
            }
            value
        })
        .collect();

    Ok(Json(out))
}

pub async fn create_webhook(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<CreateWebhookRequest>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
    check_webhook_name(&req.name)?;
    validate_webhook_url(&req.url)?;
    features::enforce_feature_flag(&state, tenant_id, "has_webhooks", "Webhooks").await?;
    features::enforce_feature_limit(&state, tenant_id, "max_webhooks", "Webhooks").await?;
    let webhook_id = Uuid::new_v4();

    // Contract v1: a signing secret is a customer credential, so it is sealed BEFORE the write
    // through the app's ONE credential choke point (the same `enc:v1:` envelope as the CoreSwift
    // key). `encrypt_for_storage` fails closed when the master key is not configured, so a
    // plaintext secret can never reach the column — the CHECK in migration 159 is the second fence.
    let secret_plain = req
        .secret
        .as_deref()
        .map(crate::security::lead_fields::strip_nul)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let sealed_secret =
        crate::security::provider_key_crypto::encrypt_for_storage(&state.pool, &secret_plain)
            .await?;
    let (secret, secret_key_version) = if sealed_secret.is_empty() {
        (None, None)
    } else {
        (Some(sealed_secret), Some(1i32))
    };

    sqlx::query(
        "INSERT INTO webhooks (id, tenant_id, name, url, events, secret, secret_key_version, is_active) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(webhook_id)
    .bind(tenant_id)
    .bind(&req.name)
    .bind(&req.url)
    .bind(serde_json::to_value(&req.events).map_err(|e| AppError::Internal(format!("Events serialize error: {e}")))?)
    .bind(secret.as_deref())
    .bind(secret_key_version)
    // kanban t_ae907da8: the Add form's Active toggle used to be dropped on the floor (the key was
    // not in the request struct, so serde ignored it and every webhook was created active).
    .bind(req.is_active.unwrap_or(true))
    .execute(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({"id": webhook_id, "message": "Webhook created"})),
    ))
}

/// `PUT /api/v1/webhooks/:id` — the Webhook editor's Save (kanban t_ae907da8).
///
/// The route was never registered (only DELETE lived on this path), so the console's editor could
/// not save anything; the arm taken was WIRE, not REMOVE: the screen's list + Add + Test paths are
/// all live and the resource is plan-gated (`has_webhooks` / `max_webhooks`), so deleting the
/// editor would have left the only editable field of a sold feature unreachable.
///
/// Two deliberate properties:
/// * an absent key KEEPS the stored value, so a no-touch save is a no-op that still answers 200
///   (measured: nothing in the console's form is required to change to press Save);
/// * the URL is validated only when the request actually CHANGES it. Re-validating the stored URL on
///   every save would refuse to rename a webhook whose hostname has stopped resolving — the same
///   "read path wedged by a write guard" shape as the max_cards defect on t_8ccc8e6a.
pub async fn update_webhook(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateWebhookRequest>,
) -> AppResult<Json<Webhook>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    if let Some(name) = req.name.as_deref() {
        check_webhook_name(name)?;
    }
    if let Some(url) = req.url.as_deref() {
        validate_webhook_url(url)?;
    }

    let existing =
        sqlx::query_as::<_, Webhook>("SELECT * FROM webhooks WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Webhook not found".into()))?;

    let name = req.name.unwrap_or(existing.name);
    let url = req.url.unwrap_or(existing.url);
    let events = match req.events {
        Some(events) => serde_json::to_value(&events)
            .map_err(|e| AppError::Internal(format!("Events serialize error: {e}")))?,
        None => existing.events,
    };
    let is_active = req.is_active.unwrap_or(existing.is_active);

    // An ABSENT `secret` keeps the stored one (a no-touch save never blanks a credential), an
    // empty value CLEARS it, and anything else is sealed. The console never shows the stored
    // value, so it has nothing to send back.
    let (secret, secret_key_version) = match req.secret.as_deref() {
        None => (existing.secret, existing.secret_key_version),
        Some(raw) => {
            let plain = crate::security::lead_fields::strip_nul(raw);
            let plain = plain.trim();
            if plain.is_empty() {
                (None, None)
            } else {
                let sealed =
                    crate::security::provider_key_crypto::encrypt_for_storage(&state.pool, plain)
                        .await?;
                (Some(sealed), Some(1i32))
            }
        }
    };

    let updated = sqlx::query_as::<_, Webhook>(
        "UPDATE webhooks SET name = $1, url = $2, events = $3, is_active = $4, \
         secret = $5, secret_key_version = $6, updated_at = NOW() \
         WHERE id = $7 AND tenant_id = $8 \
         RETURNING *",
    )
    .bind(&name)
    .bind(&url)
    .bind(events)
    .bind(is_active)
    .bind(secret.as_deref())
    .bind(secret_key_version)
    .bind(id)
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(updated))
}

pub async fn delete_webhook(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let result = sqlx::query("DELETE FROM webhooks WHERE id = $1 AND tenant_id = $2")
        .bind(id)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Webhook not found".into()));
    }

    Ok(Json(json!({"message": "Webhook deleted"})))
}

pub async fn test_webhook(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<serde_json::Value>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let webhook =
        sqlx::query_as::<_, Webhook>("SELECT * FROM webhooks WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| AppError::NotFound("Webhook not found".into()))?;

    validate_webhook_url(&webhook.url)?;

    // The manual Test uses the SAME contract body and the SAME pair of signature headers as a real
    // delivery, so pressing Test tells the customer whether their receiver's verification code
    // actually works. A stored secret that cannot be opened is an honest failure, never an
    // unsigned request that would "pass" while the real delivery is refused.
    let secret = match webhook.secret.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(stored) => Some(
            crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, stored.trim())
                .await
                .map_err(|e| {
                    AppError::Internal(format!(
                        "the stored signing secret could not be opened: {e}"
                    ))
                })?,
        ),
        None => None,
    };

    // Disable redirects and re-run the SSRF guard at dial time, through the app's ONE client
    // constructor: a public URL saved earlier can be re-pointed at an internal address later.
    let client = crate::security::ssrf_client::ssrf_safe_client(
        &webhook.url,
        std::time::Duration::from_secs(10),
    )
    .map_err(AppError::Internal)?;

    let event_id = Uuid::new_v4();
    let now = chrono::Utc::now().to_rfc3339();
    let payload = json!({
        // Contract v1 shape, with the event named "test" so no receiver mistakes it for a lead.
        "event": "test",
        "event_id": event_id.to_string(),
        "workspace_id": tenant_id.to_string(),
        "occurred_at": now,
        "person": {},
        "data": { "message": "This is a test webhook from FunnelSwift" },
        "tags": [],
        "source_app": crate::webhooks::SOURCE_APP,
        "metadata": { "webhook_id": webhook.id.to_string(), "test": true },
        // Legacy fields the old test body carried.
        "id": event_id.to_string(),
        "tenant_id": tenant_id.to_string(),
        "created_at": now,
        "message": "This is a test webhook from FunnelSwift",
    });
    let body = serde_json::to_vec(&payload)
        .map_err(|e| AppError::Internal(format!("test payload serialize error: {e}")))?;
    let mut request = client
        .post(&webhook.url)
        .header("content-type", "application/json")
        .header("x-funnelswift-event", "test")
        .header("x-funnelswift-delivery", event_id.to_string())
        .header("x-event-id", event_id.to_string());
    if let Some(sig) = secret
        .as_deref()
        .and_then(|s| crate::webhooks::sign(s, &body))
    {
        request = request
            .header("x-event-signature", sig.clone())
            .header("x-funnelswift-signature", sig);
    }

    match request.body(body).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            // Never echo the response body back to the caller (SSRF data-exfil guard).
            Ok(Json(json!({
                "status": status,
                "message": "Webhook test completed"
            })))
        }
        Err(e) => Ok(Json(json!({
            "status": "error",
            "error": e.to_string(),
            "message": "Webhook test failed"
        }))),
    }
}

/// `GET /api/v1/webhooks/:id/deliveries` — the delivery log of ONE webhook (kanban t_431faa99).
///
/// Authorisation is the scoping read: a webhook id belonging to another workspace answers 404
/// rather than an empty list, so this route cannot be walked to probe for ids.
///
/// Deliberately NOT plan-gated, unlike `create_webhook`: a log row can only be created through the
/// gated writer, so gating the read itself would add nothing except an unexplained 402 for a
/// workspace that was downgraded AFTER its deliveries were made — the "read path wedged by a write
/// guard" shape this file has already been burned by (max_cards, t_8ccc8e6a).
pub async fn list_deliveries(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<WebhookDelivery>>> {
    let tenant_id: Uuid = auth
        .tenant_id
        .parse()
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;

    let owned: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM webhooks WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(tenant_id)
            .fetch_optional(&state.pool)
            .await?;
    if owned.is_none() {
        return Err(AppError::NotFound("Webhook not found".into()));
    }

    let rows = sqlx::query_as::<_, WebhookDelivery>(
        "SELECT id, event_id, webhook_id, tenant_id, event, status, status_code, attempt, \
         max_attempts, request_body, response_body, last_error, delivered_at, next_retry_at \
         FROM webhook_delivery_log WHERE webhook_id = $1 \
         ORDER BY delivered_at DESC LIMIT 50",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// `GET /api/v1/webhook-events` — the event names this build can actually emit (kanban
/// t_431faa99). Served so the console's Events field and the served guide name the same list the
/// dispatcher matches against, instead of a free-text placeholder that could drift back into
/// advertising an event nothing sends.
pub async fn list_events() -> Json<serde_json::Value> {
    Json(json!({ "events": crate::webhooks::EVENTS }))
}
