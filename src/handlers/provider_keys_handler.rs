//! BYOK provider credentials + the Integration Center catalogue.
//!
//! Fleet standard: /opt/swift/docs/integration-center-standard-2026-09-20.md
//!   available_providers = the catalogue the Integration Center renders (never a hardcoded
//!   array in the SPA); provider_keys = USER/tenant-level BYOK credentials.
//!
//! Keys are user-level and read back MASKED (prefix + last 4) — the raw key never leaves the
//! write path.

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::security::provider_key_crypto::mask;

pub async fn list_provider_keys(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // provider_keys.is_active (DEFAULT true) / created_at (DEFAULT now()) are NULLABLE.
    // is_active is COALESCEd to the schema's own default: a NULL must not render a
    // working key as switched off. created_at has no honest stand-in for an unset
    // value, so it decodes as Option (null) instead of inventing "now".
    let rows: Vec<(
        String,
        String,
        Option<String>,
        bool,
        Option<chrono::DateTime<chrono::Utc>>,
        String,
    )> = sqlx::query_as(
        "SELECT provider, COALESCE(api_key,''), base_url, COALESCE(is_active, true) AS is_active, created_at, kind \
             FROM provider_keys WHERE tenant_id = $1 ORDER BY provider",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await?;
    // provider_keys.api_key is CIPHERTEXT at rest (src/security/provider_key_crypto.rs), so
    // the read-back mask is computed from the decrypted value. The ciphertext is never
    // returned to a client and a row that cannot be decrypted is a hard error, not a silent
    // "****" mask.
    let mut out: Vec<Value> = Vec::with_capacity(rows.len());
    for (provider, api_key, base_url, is_active, created_at, kind) in rows {
        let plain =
            crate::security::provider_key_crypto::decrypt_from_storage(&state.pool, api_key.trim())
                .await?;
        out.push(json!({
            "provider": provider,
            // WHAT MONEY THIS CREDENTIAL CAN MOVE (migration 165): `payout` can only send money to
            // affiliates, `collection` can only take money from customers, `integration` is neither.
            "kind": kind,
            "api_key_masked": mask(&plain),
            // At-rest posture of the SAVED key (kanban t_d1fcda7e family). The mask above comes
            // from the decrypted value and cannot tell a sealed row from a legacy plaintext one,
            // so the panel needs these two measured off the ciphertext COLUMN itself.
            "api_key_set": !api_key.trim().is_empty(),
            "api_key_sealed": crate::security::provider_key_crypto::is_encrypted(api_key.trim()),
            "base_url": base_url,
            "is_active": is_active,
            "created_at": created_at,
        }));
    }
    Ok(Json(json!(out)))
}

pub async fn upsert_provider_key(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let provider = payload["provider"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::Validation("provider required".into()))?;
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    // A credential SAYS what money it can move (migration 165). The Stripe Connect row is the only
    // payout credential; the collection processors keep their own kind; everything else is an
    // integration key. The CHECKs in 165 refuse any other combination, so an operator cannot turn a
    // collector into a payer by renaming a field.
    let kind = if provider == crate::payouts::PROVIDER {
        "payout"
    } else if matches!(provider.as_str(), "stripe" | "nmi" | "epi") {
        "collection"
    } else {
        "integration"
    };

    // CATALOGUE GATE (kanban t_c10c05b6, extended by t_2a019b99). Until the first card this route
    // stored a credential for ANY string the caller sent, and the catalogue carried rows that NO code
    // path in this app can spend — so a customer could paste a real key and nothing would ever read
    // it. Three refusals, all 400:
    //   * a provider that is not in available_providers at all (the form was free text);
    //   * a row flagged coming_soon (migration 100, extended by 101) — nothing reads its key;
    //   * a row carrying credential_note (migration 101) — the credential IS read, but from another
    //     surface (email resolves from tenant_settings / admin_settings, see src/email_provider.rs),
    //     so a provider_keys row for it is unreachable by construction.
    // Each refusal names the reason, so the operator learns where to go instead of seeing a generic
    // error.
    let catalogue: Option<(String, bool, Option<String>)> = sqlx::query_as(
        "SELECT name, COALESCE(coming_soon, false), credential_note \
           FROM available_providers WHERE key = $1",
    )
    .bind(&provider)
    .fetch_optional(&state.pool)
    .await?;
    match catalogue {
        None => {
            return Err(AppError::Validation(format!(
                "'{provider}' is not an integration this app offers — nothing in FunnelSwift reads a key for it."
            )));
        }
        Some((name, true, _)) => {
            return Err(AppError::Validation(format!(
                "{name} is Coming Soon and cannot be connected yet — nothing in FunnelSwift reads its key."
            )));
        }
        Some((name, false, Some(note))) => {
            return Err(AppError::Validation(format!(
                "{name} is not connected from the Integration Center — FunnelSwift reads its credential from {note}, and nothing in this app reads a {name} provider key."
            )));
        }
        Some((_, false, None)) => {}
    }

    // A key is required unless the tenant is only recording a base URL for a provider that
    // already has one (the Integration Center's "update endpoint" flow).
    let api_key_raw = payload["api_key"].as_str().unwrap_or("").trim().to_string();
    let base_url = payload["base_url"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    let mut metadata = payload
        .get("metadata")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));

    let exists: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(api_key,'') FROM provider_keys WHERE tenant_id = $1 AND provider = $2",
    )
    .bind(tenant_id)
    .bind(&provider)
    .fetch_optional(&state.pool)
    .await?;

    // THE MASKED ROUND-TRIP (measured live 2026-11-07 on the sibling payment-provider surface; the
    // predicate is shared). The Integration Center lists every key as `api_key_masked` — prefix,
    // ellipsis, last four — and until this guard a caller that echoed that value back replaced the
    // working credential with the 15-character preview. The mask means what a blank field means on
    // this route: KEEP the stored key. A mask with nothing stored is a 400 naming the mistake,
    // because storing it would create a connection that can never authenticate.
    let api_key = if crate::security::provider_key_crypto::is_mask_like(&api_key_raw) {
        if exists
            .as_ref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
        {
            String::new()
        } else {
            return Err(AppError::Validation(
                "That is the masked preview of a saved key, not the key itself — paste the full credential."
                    .into(),
            ));
        }
    } else {
        api_key_raw
    };

    match (&exists, api_key.is_empty()) {
        (None, true) => {
            return Err(AppError::Validation("api_key required".into()));
        }
        (Some(prev), true) => {
            // Keep the stored secret, only touch base_url / metadata. The stored value is
            // ciphertext at rest, so the read-back mask describes the DECRYPTED credential.
            metadata["key_unchanged"] = json!(true);
            let prev_plain = crate::security::provider_key_crypto::decrypt_from_storage(
                &state.pool,
                prev.trim(),
            )
            .await?;
            sqlx::query(
                "UPDATE provider_keys SET base_url = $3, metadata = metadata || $4::jsonb, \
                 kind = $5, is_active = true, updated_at = NOW() \
                 WHERE tenant_id = $1 AND provider = $2",
            )
            .bind(tenant_id)
            .bind(&provider)
            .bind(&base_url)
            .bind(&metadata)
            .bind(kind)
            .execute(&state.pool)
            .await?;
            ensure_coreswift_sync_default(&state.pool, tenant_id, &provider).await?;
            return Ok((
                StatusCode::OK,
                Json(json!({
                    "message": "Key saved",
                    "provider": provider,
                    "api_key_masked": mask(&prev_plain),
                })),
            ));
        }
        _ => {}
    }

    // The Integration Center's connection cap (kanban t_0aaf0bc5). `max_integrations` counts
    // `provider_keys` rows, so it fires only when this call CREATES a connection: every arm above
    // returned for an existing provider row (key kept or base URL touched), and a tenant can always
    // edit what it already has.
    if exists.is_none() {
        crate::features::enforce_feature_limit(
            &state,
            tenant_id,
            "max_integrations",
            "Integrations",
        )
        .await?;
    }

    // Encrypt BEFORE the write: this column only ever holds 'enc:v1:' ciphertext. The call
    // FAILS CLOSED (500) when PROVIDER_KEY_ENC_SECRET is missing rather than storing the
    // plaintext credential. The response mask is computed from the request value.
    let stored_api_key =
        crate::security::provider_key_crypto::encrypt_for_storage(&state.pool, api_key.trim())
            .await?;

    sqlx::query(
        "INSERT INTO provider_keys (id, tenant_id, provider, api_key, base_url, metadata, is_active, kind) \
         VALUES ($1, $2, $3, $4, $5, $6, true, $7) \
         ON CONFLICT (tenant_id, provider) DO UPDATE SET \
           api_key = EXCLUDED.api_key, base_url = EXCLUDED.base_url, \
           metadata = provider_keys.metadata || EXCLUDED.metadata, \
           kind = EXCLUDED.kind, \
           is_active = true, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(&provider)
    .bind(&stored_api_key)
    .bind(&base_url)
    .bind(&metadata)
    .bind(kind)
    .execute(&state.pool)
    .await?;

    // CONNECTING IS ENOUGH (David, 2026-11-29): "once the connection is made it is supposed to push by
    // default — that is not something you fix one by one in each account." The key IS the switch; this
    // only writes an explicit `enabled` when the workspace has not expressed one, so a deliberate OFF is
    // never reversed behind the workspace's back.
    ensure_coreswift_sync_default(&state.pool, tenant_id, &provider).await?;

    Ok((
        StatusCode::OK,
        Json(json!({
            "message": "Key saved",
            "provider": provider,
            "api_key_masked": mask(&api_key),
        })),
    ))
}

/// A CoreSwift connection IS the lead-sync switch (David, 2026-11-29: "the integration in general is
/// supposed to do that… it is just how it's supposed to be by default once the connection is made").
///
/// Writes an explicit `enabled: true` only when the workspace has not expressed one. A deliberate
/// `{"enabled": false}` is never reversed — switching off stays possible, and stays decided by the
/// workspace rather than by this function.
async fn ensure_coreswift_sync_default(
    pool: &sqlx::PgPool,
    tenant_id: Uuid,
    provider: &str,
) -> AppResult<()> {
    if !provider.eq_ignore_ascii_case("coreswift") {
        return Ok(());
    }
    let existing: Option<Value> =
        sqlx::query_scalar("SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
            .bind(tenant_id)
            .bind(crate::coreswift::SYNC_SETTINGS_KEY)
            .fetch_optional(pool)
            .await?;
    let needs_default = match &existing {
        None => true,
        Some(v) => v.get("enabled").and_then(|e| e.as_bool()).is_none(),
    };
    if !needs_default {
        return Ok(());
    }
    let mut doc = existing.unwrap_or_else(|| json!({}));
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("enabled".into(), json!(true));
    }
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(Uuid::new_v4())
    .bind(tenant_id)
    .bind(crate::coreswift::SYNC_SETTINGS_KEY)
    .bind(&doc)
    .execute(pool)
    .await?;
    tracing::info!(%tenant_id, "coreswift connected: lead sync defaulted ON");
    Ok(())
}

pub async fn delete_provider_key(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider): Path<String>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id).unwrap_or_default();
    let result = sqlx::query("DELETE FROM provider_keys WHERE provider = $1 AND tenant_id = $2")
        .bind(&provider)
        .bind(tenant_id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Key not found".into()));
    }
    Ok(Json(
        json!({ "message": "Key deleted", "provider": provider }),
    ))
}

/// The Integration Center catalogue — read from `available_providers`, never hardcoded.
/// CoreSwift is pinned first (standard §R2 / §UI contract).
pub async fn list_available_providers(
    _auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    // available_providers.requires_base_url (DEFAULT false) / requires_metadata
    // (DEFAULT '[]') are NULLABLE; the catalogue drives whether the Integration Center
    // shows a base-URL field and a metadata editor, so a NULL is COALESCEd to the
    // schema's own default rather than handed to the SPA as null.
    // credential_note (migration 101, kanban t_2a019b99): non-NULL means the credential for this row is
    // read from ANOTHER surface, so the card must not offer a key box and the API refuses one.
    let rows: Vec<(
        String,
        String,
        Option<String>,
        bool,
        Value,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT key, name, description, COALESCE(requires_base_url, false) AS requires_base_url, COALESCE(requires_metadata, '[]'::jsonb) AS requires_metadata, icon, COALESCE(coming_soon, false) AS coming_soon, credential_note, category, signup_url \
         FROM available_providers \
         ORDER BY (key = 'coreswift') DESC, name",
    )
    .fetch_all(&state.pool)
    .await?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(
            |(
                key,
                name,
                description,
                requires_base_url,
                requires_metadata,
                icon,
                coming_soon,
                credential_note,
                category,
                signup_url,
            )| {
                json!({
                    "key": key,
                    "name": name,
                    "description": description.unwrap_or_default(),
                    "requires_base_url": requires_base_url,
                    "requires_metadata": requires_metadata,
                    "icon": icon,
                    "coming_soon": coming_soon,
                    "credential_note": credential_note,
                    "category": category,
                    "signup_url": signup_url,
                    "native": key == "coreswift" || key == "incentiveswift",
                })
            },
        )
        .collect();
    Ok(Json(json!(out)))
}
