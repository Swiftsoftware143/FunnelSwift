//! Canonical CoreSwift spoke endpoints (fleet standard 2026-09-20 §Canonical spoke endpoints).
//!
//!   GET  /api/v1/integrations/coreswift/status  -> {"connected": bool, "base_url": "..."}
//!   GET  /api/v1/integrations/coreswift/lists   -> proxy hub GET /api/external/lists
//!   POST /api/v1/integrations/coreswift/push    -> proxy hub POST /api/external/contacts
//!
//! Every one of these delegates to `crate::coreswift` — the single CoreSwift implementation in
//! this repo. There is no second CoreSwift client.

use axum::{
    extract::{Path, State},
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::coreswift::{self, LeadPayload};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

fn tenant_of(auth: &AuthUser) -> AppResult<Uuid> {
    Uuid::parse_str(&auth.tenant_id).map_err(|_| AppError::BadRequest("Invalid tenant".into()))
}

/// GET /api/v1/integrations/coreswift/status
pub async fn coreswift_status(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let conn = coreswift::resolve_conn(&state.pool, tenant_id)
        .await
        .map_err(AppError::Internal)?;

    let (connected, base_url, key_preview) = match conn {
        Some(c) => (true, c.base_url.clone(), Some(c.key_preview())),
        None => (
            false,
            coreswift::resolved_base_url(&state.pool, None).await,
            None,
        ),
    };

    // The workspace's OWN switch, so the Integration Center can render the real state instead of
    // guessing (kanban t_934b3a07). `enabled` is what every capture door honours.
    let sync = coreswift::load_sync_settings(&state.pool, tenant_id).await;
    // Can this workspace connect itself? TRUE when this app and CoreSwift hold the same company (a
    // portfolio company, or a workspace whose address already owns a hub account). The console uses
    // it to offer "connect for me" instead of a key box — and, when it is FALSE, to say in plain
    // words that a CoreSwift account is the prerequisite (kanban t_b7ec3e0d).
    let can_auto_connect = coreswift::hub_account(&state.pool, tenant_id)
        .await
        .ok()
        .flatten()
        .is_some();
    // The last automatic attempt, if any, so the screen can explain a state it did not just create.
    let auto_detail: Option<Value> =
        sqlx::query_scalar("SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
            .bind(tenant_id)
            .bind(coreswift::AUTOCONNECT_LEDGER_KEY)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();

    Ok(Json(json!({
        "provider": "coreswift",
        "name": "CoreSwift CRM",
        "connected": connected,
        "base_url": base_url,
        "key_preview": key_preview,
        "direction": "inbound",
        "description": "Push leads into CoreSwift CRM",
        "can_auto_connect": can_auto_connect,
        "auto_connect_last": auto_detail,
        "sync": {
            "enabled": sync.enabled,
            "list_id": sync.list_id,
            "tags": sync.tags,
            "mapping": sync.mapping.iter().map(|m| serde_json::json!({"from": m.from, "to": m.to})).collect::<Vec<_>>(),
        },
    })))
}

/// GET /api/v1/integrations/coreswift/events — the per-event delivery state (contract §3/§5).
///
/// WHY (F-B, kanban t_5a156c82): every capture's CoreSwift hand-off now lives in
/// `coreswift_push_queue`, so "did this lead reach my CRM, and if not, why" has to be answerable
/// from the console — not by reading the app log. The read is tenant-scoped by the caller's token,
/// newest first, and carries the stable `event_id` a person can quote to support.
pub async fn coreswift_events(
    auth: AuthUser,
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let limit: i64 = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(20)
        .clamp(1, 100);

    let events: Vec<Value> = sqlx::query_scalar(
        "SELECT json_build_object(
                    'id', id,
                    'event_id', event_id,
                    'lead_id', lead_id,
                    'kind', kind,
                    'event', event,
                    'status', status,
                    'attempt', attempt,
                    'max_attempts', max_attempts,
                    'next_retry_at', next_retry_at,
                    'last_error', last_error,
                    'created_at', created_at,
                    'sent_at', sent_at)
           FROM coreswift_push_queue
          WHERE tenant_id = $1
          ORDER BY created_at DESC, id DESC
          LIMIT $2",
    )
    .bind(tenant_id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::Database)?;

    // Two numbers the screen shows above the table: how much is still moving, and how much has
    // stopped. Both are a read of the same rows, so they can never disagree with the list.
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM coreswift_push_queue \
          WHERE tenant_id = $1 AND status IN ('pending', 'sending')",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    let failed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM coreswift_push_queue \
          WHERE tenant_id = $1 AND status = 'failed'",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    Ok(Json(json!({
        "events": events,
        "returned": events.len(),
        "queued": queued,
        "failed": failed,
        "ladder": coreswift::PUSH_LADDER_SECS,
        "max_attempts": coreswift::PUSH_MAX_ATTEMPTS,
    })))
}

/// POST /api/v1/integrations/coreswift/connect — connect this workspace to CoreSwift without a key.
///
/// WHY (kanban t_b7ec3e0d): for a company we own BOTH SIDES of, asking the customer to hunt for an
/// API key defeats the point of the integration. This pass signs in as the company (the fleet's
/// derived portfolio credential), mints ONE named hub key through CoreSwift's own console door,
/// stores it sealed with this app's at-rest key, and VERIFIES it by reading the hub's lists before
/// reporting success. It is idempotent (a workspace that already holds a key answers
/// `already_connected`) and it never creates a hub workspace: the account is the prerequisite, not
/// something this door invents.
pub async fn coreswift_connect(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let outcome =
        coreswift::auto_connect(&state.pool, tenant_id, &state.internal_sync_key, true).await;
    let connected = matches!(
        outcome.status,
        coreswift::AutoStatus::Connected | coreswift::AutoStatus::AlreadyConnected
    );
    Ok(Json(json!({
        "provider": "coreswift",
        "status": outcome.status.as_str(),
        "detail": outcome.detail,
        "key_preview": outcome.key_prefix,
        "connected": connected,
    })))
}

/// PUT /api/v1/integrations/coreswift/sync — the WRITE door for the lead-sync switch.
///
/// WHY (2026-11-28): the switch was reachable only as a generic `PUT /api/v1/settings {key,value}`
/// write, so a customer trying the obvious `/integrations/coreswift…` shapes got 404 four times and
/// concluded the feature did not exist. This is the same document, validated the same way, on the
/// route the Integration Center actually calls — one writer, no second storage.
///
/// `enabled: true` with no resolvable hub credential is REFUSED in words: an "on" switch with no key
/// turns every capture into a silent `skipped`, which reads to the customer as "the sync is broken".
pub async fn coreswift_sync_put(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let Some(obj) = body.as_object() else {
        return Err(AppError::BadRequest(
            "expected {\"enabled\": true|false, \"list_id\": \"<hub list id>\"|\"\", \"tags\": [\"...\"]}"
                .into(),
        ));
    };
    let enabled = obj.get("enabled").and_then(|v| v.as_bool());
    let Some(enabled) = enabled else {
        return Err(AppError::BadRequest(
            "coreswift_sync: `enabled` must be true or false".into(),
        ));
    };
    // A list id the hub cannot parse is refused rather than dropped: silently storing a bad id would
    // put every future lead OUTSIDE the list the workspace chose. An EMPTY string is not a bad id —
    // the console's "No list — the CRM decides" option submits exactly "", so `""` means NONE. This
    // arm lives in `coreswift::parse_list_id` because the generic `PUT /api/v1/settings` validator
    // enforces the same document: one reader, so the two doors cannot drift apart again.
    let list_id = coreswift::parse_list_id(obj.get("list_id")).map_err(AppError::BadRequest)?;
    if enabled {
        let conn = coreswift::resolve_conn(&state.pool, tenant_id)
            .await
            .map_err(AppError::Internal)?;
        if conn.is_none() {
            return Err(AppError::BadRequest(
                "Connect CoreSwift first: lead sync cannot be switched on while this workspace has no \
                 CoreSwift key."
                    .into(),
            ));
        }
    }

    // Normalise through the SAME reader the capture doors use, so the writer and the reader cannot
    // disagree about what was stored.
    let normalised = crate::coreswift::sync_settings_from_value(&json!({
        "enabled": enabled,
        "list_id": list_id,
        "tags": obj.get("tags").cloned().unwrap_or_else(|| json!([])),
        "mapping": obj.get("mapping").cloned().unwrap_or_else(|| json!([])),
    }));
    let stored = json!({
        "enabled": normalised.enabled,
        "list_id": normalised.list_id,
        "tags": normalised.tags,
        "mapping": normalised
            .mapping
            .iter()
            .map(|m| json!({"from": m.from, "to": m.to}))
            .collect::<Vec<_>>(),
    });
    sqlx::query(
        // `id` has no default on this table (measured live 2026-11-28: the first save answered a
        // 500 "null value in column id"), so it is minted exactly as settings_handler does.
        "INSERT INTO tenant_settings (id, tenant_id, key, value) \
         VALUES (gen_random_uuid(), $1, $2, $3) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(tenant_id)
    .bind(coreswift::SYNC_SETTINGS_KEY)
    .bind(&stored)
    .execute(&state.pool)
    .await?;

    tracing::info!(%tenant_id, enabled = normalised.enabled, "coreswift lead-sync switch written");
    Ok(Json(json!({
        "message": "Lead sync updated",
        "sync": {
            "enabled": normalised.enabled,
            "list_id": normalised.list_id,
            "tags": normalised.tags,
        },
    })))
}

/// GET /api/v1/integrations/coreswift/mappings — the workspace's tag→list routing rules.
///
/// One workspace can feed two populations that must not share a nurture list (kanban t_83b97e41):
/// a lead tagged "Driver Applicant" lands in one CoreSwift list, a lead tagged "Attorney" in
/// another. The response is `{"mappings":[{lead_tag, coreswift_list_id, coreswift_tags, enabled,
/// priority}]}` in priority order (array index + 1). No list ids are exposed here beyond what the
/// workspace already stored.
pub async fn coreswift_mappings_get(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let rules = coreswift::load_tag_routing(&state.pool, tenant_id).await;
    Ok(Json(coreswift::tag_routing_to_value(&rules)))
}

/// PUT /api/v1/integrations/coreswift/mappings — replace the routing set ATOMICALLY. The payload is
/// `{"mappings":[{lead_tag, coreswift_list_id, coreswift_tags, enabled}]}`; array order IS the
/// priority order (first match wins). A list id that is not a uuid is refused in words, so a writer
/// can never believe a rule landed when the CRM would ignore its list. Same tenant_settings family
/// as `coreswift_sync`, key `coreswift_mappings`.
pub async fn coreswift_mappings_put(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let rules = coreswift::validate_mappings_doc(&body).map_err(AppError::BadRequest)?;
    // Stored as a bare array (the canonical document); the surface wraps it in {"mappings": ...}.
    let stored = json!(rules
        .iter()
        .map(|r| json!({
            "lead_tag": r.lead_tag,
            "coreswift_list_id": r.coreswift_list_id,
            "coreswift_tags": r.coreswift_tags,
            "enabled": r.enabled,
        }))
        .collect::<Vec<_>>());
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) \
         VALUES (gen_random_uuid(), $1, $2, $3) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(tenant_id)
    .bind(coreswift::MAPPINGS_SETTINGS_KEY)
    .bind(&stored)
    .execute(&state.pool)
    .await?;

    tracing::info!(%tenant_id, count = rules.len(), "coreswift tag routing written");
    Ok(Json(coreswift::tag_routing_to_value(&rules)))
}

/// GET /api/v1/integrations/coreswift/lists — proxy for the hub's list picker.
pub async fn coreswift_lists(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let conn = coreswift::resolve_conn(&state.pool, tenant_id)
        .await
        .map_err(AppError::Internal)?
        .ok_or_else(|| AppError::BadRequest("CoreSwift is not connected".into()))?;

    // 424, not 500: CoreSwift was reached and refused (or could not be reached). This used to be
    // `Internal`, whose arm discards the reason — so the tenant's Integration Center showed a 5xx
    // with no cause. The reason now reaches the caller in CoreSwift's own words.
    let lists = coreswift::hub_lists(&conn)
        .await
        .map_err(AppError::UpstreamRefused)?;
    Ok(Json(json!({
        "provider": "coreswift",
        "base_url": conn.base_url,
        "lists": lists,
    })))
}

/// GET /api/v1/integrations/coreswift/contact-fields — the field mapper's LIVE right-hand column.
///
/// WHY (F-C, kanban t_93d4e854): the mapper's destination was a free-text box, so the only way to
/// learn a valid CoreSwift field name was to go and look in the CRM, and a typo silently created a
/// second custom field. The catalogue now comes from the hub's own
/// `GET /api/external/contact-fields` with the workspace's own key, so a field created in CoreSwift
/// shows up on the next open with no rebuild.
///
/// It answers 200 in every case and says what it could NOT do in `reason`: the screen must keep
/// working as free text when no key is connected or the hub is down, and a sentence a person can
/// read is more useful there than a 4xx the console would paint as a fault. `fields` is always an
/// array; there is no hardcoded fallback list.
pub async fn coreswift_contact_fields(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let conn = match coreswift::resolve_conn(&state.pool, tenant_id).await {
        Ok(Some(conn)) => conn,
        Ok(None) => {
            return Ok(Json(json!({
                "provider": "coreswift",
                "available": false,
                "fields": [],
                "total": 0,
                "reason": "CoreSwift is not connected, so there is no live field list to show. Type the field name yourself, or connect CoreSwift in the Integration Center above and reopen this page.",
            })))
        }
        Err(e) => {
            return Ok(Json(json!({
                "provider": "coreswift",
                "available": false,
                "fields": [],
                "total": 0,
                "reason": format!("This workspace's CoreSwift connection could not be read: {e}"),
            })))
        }
    };

    match coreswift::hub_contact_fields(&conn).await {
        Ok(catalogue) => {
            let fields = catalogue
                .get("fields")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            Ok(Json(json!({
                "provider": "coreswift",
                "available": true,
                "base_url": conn.base_url,
                "fields": fields,
                "total": fields.len(),
            })))
        }
        Err(e) => Ok(Json(json!({
            "provider": "coreswift",
            "available": false,
            "fields": [],
            "total": 0,
            "reason": format!("CoreSwift's field list could not be read right now: {e}. Type the field name yourself, or try again in a moment."),
        }))),
    }
}

/// POST /api/v1/integrations/coreswift/push — manual fallback for the automatic capture push.
pub async fn coreswift_push(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;
    let has_identity = ["email", "phone", "name"]
        .iter()
        .any(|k| payload.get(k).and_then(|v| v.as_str()).is_some());
    if !has_identity {
        return Err(AppError::BadRequest(
            "email, phone or name is required".into(),
        ));
    }

    if coreswift::resolve_conn(&state.pool, tenant_id)
        .await
        .map_err(AppError::Internal)?
        .is_none()
    {
        return Err(AppError::BadRequest(
            "CoreSwift is not connected — store a csk_ key first".into(),
        ));
    }

    let mut fields = serde_json::Map::new();
    if let Some(f) = payload.get("fields").and_then(|v| v.as_object()) {
        for (k, v) in f {
            fields.insert(k.clone(), v.clone());
        }
    }
    let tags: Vec<String> = payload
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let lead = LeadPayload {
        email: payload
            .get("email")
            .and_then(|v| v.as_str())
            .map(String::from),
        phone: payload
            .get("phone")
            .and_then(|v| v.as_str())
            .map(String::from),
        name: payload
            .get("name")
            .and_then(|v| v.as_str())
            .or_else(|| payload.get("first_name").and_then(|v| v.as_str()))
            .map(String::from),
        company: payload
            .get("company")
            .and_then(|v| v.as_str())
            .map(String::from),
        tags,
        source: Some("manual".to_string()),
        // `list_id` is a RESERVED top-level key on `POST /api/external/contacts`. It used to be
        // smuggled into `custom_fields`, where the hub could not read it — so "push into this list"
        // silently created the contact OUTSIDE the list. kanban t_934b3a07.
        list_id: payload
            .get("list_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from),
        fields,
    };

    // Same class as `coreswift_lists`: the hub was reached and refused, so the push reports the
    // provider's own reason behind a 424 rather than a bare 500.
    let pushed = coreswift::push_lead_to_coreswift(&state.pool, tenant_id, lead)
        .await
        .map_err(AppError::UpstreamRefused)?;

    Ok(Json(json!({
        "provider": "coreswift",
        "status": if pushed { "pushed" } else { "skipped" },
        "message": if pushed {
            "Lead pushed to CoreSwift CRM".to_string()
        } else {
            "Nothing to push (no email/phone/name)".to_string()
        },
    })))
}

/// POST /api/v1/provider-keys/:provider/test — live probe of a stored BYOK credential.
/// For `coreswift` this is a REAL hub call (lists). For the others it reports whether a key is
/// stored without claiming a validation the app cannot perform.
pub async fn test_provider_connection(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant_id = tenant_of(&auth)?;

    if provider == "coreswift" {
        let Some(conn) = coreswift::resolve_conn(&state.pool, tenant_id)
            .await
            .map_err(AppError::Internal)?
        else {
            return Ok(Json(json!({
                "provider": provider,
                "valid": false,
                "detail": "No CoreSwift key stored for this tenant",
            })));
        };
        return match coreswift::hub_lists(&conn).await {
            Ok(lists) => {
                let count = lists
                    .get("lists")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                Ok(Json(json!({
                    "provider": provider,
                    "valid": true,
                    "base_url": conn.base_url,
                    "detail": format!("CoreSwift hub reachable — {count} list(s) visible to this key"),
                })))
            }
            Err(e) => Ok(Json(json!({
                "provider": provider,
                "valid": false,
                "base_url": conn.base_url,
                "detail": e,
            }))),
        };
    }

    let stored: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(api_key, '') FROM provider_keys \
         WHERE tenant_id = $1 AND provider = $2 AND is_active = true LIMIT 1",
    )
    .bind(tenant_id)
    .bind(&provider)
    .fetch_optional(&state.pool)
    .await?;
    // The stored value is ciphertext at rest: "has a key" means the DECRYPTED value is
    // non-empty, which also proves the master key can read what the app wrote.
    let has_key = match stored.as_deref() {
        Some(k) if !k.trim().is_empty() => {
            !crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, k.trim())
                .await?
                .trim()
                .is_empty()
        }
        _ => false,
    };
    Ok(Json(json!({
        "provider": provider,
        "valid": has_key,
        "detail": if has_key {
            "Key stored for this tenant (no provider-side probe available in FunnelSwift)"
        } else {
            "No key stored for this tenant"
        },
    })))
}
