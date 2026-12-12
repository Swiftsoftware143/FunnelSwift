//! The three payment-processor slots, their sealed companion credentials, and the ONE active
//! processor per workspace (kanban t_a1329c01 — the CoreSwift pattern from t_4241f51d).
//!
//! Why this exists. Every money path in this app was built around ONE provider (Stripe), and the
//! owner is now choosing between Stripe direct, NMI and Electronic Payments (EPI). Rather than bake a
//! processor into code, the choice is a SETTING: each workspace may hold all three slots, exactly one
//! is active for checkout, and switching is one request — never a deploy.
//!
//! Storage is the app's own BYOK store: `provider_keys`. The primary secret is `api_key` (sealed by
//! `security::provider_key_crypto`, `enc:v1:` + pgp_sym under PROVIDER_KEY_ENC_SECRET) and the
//! companions a provider needs beside it (Stripe's publishable key and webhook signing secret, NMI's
//! tokenization key and signing key, EPI's signing secret) are sealed ONE VALUE AT A TIME into
//! `provider_keys.secrets`. A read never returns either in clear: `api_key_masked` /
//! `secrets_masked` are what the console gets, and the plaintext only exists inside this process for
//! the length of one provider call.
//!
//! Deliberately out of scope: prices, charging, subscriptions.

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::security::provider_key_crypto as crypto;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::Row;
use std::collections::BTreeMap;
use uuid::Uuid;

/// The three processors this app can hold, in the order the console shows them.
pub const PROVIDERS: [&str; 3] = ["stripe", "nmi", "epi"];

/// The second rail at the till: PayPal. NOT a card processor — it is the full-list way to pay and is
/// never the `active` card processor (`active_for`/`set_active` stay card-only). Its credential is a
/// slot like every other (`client_id:client_secret` in `api_key`, the webhook id in `secrets`).
pub const PAYPAL: &str = "paypal";

/// The buyer-facing console, and the base of the webhook addresses shown to the operator.
pub const DEFAULT_APP_URL: &str = "https://app.funnelswift.net";

/// The refusal a checkout owes a buyer when no processor is set up. The card pins this sentence; it is
/// deliberately a sentence, not an error code, and it is used only where NOTHING was attempted.
pub const NOT_SET_UP: &str = "Payments are not set up for this workspace yet";

/// One slot's non-secret shape: what the console must ask for, in words.
pub struct ProviderSpec {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub requires_base_url: bool,
    /// NON-SECRET companions (stored in `metadata`).
    pub requires_metadata: &'static [&'static str],
    /// SECRET companions (stored sealed in `secrets`).
    pub requires_secrets: &'static [&'static str],
}

pub const CATALOGUE: [ProviderSpec; 4] = [
    ProviderSpec {
        key: "stripe",
        name: "Stripe",
        description: "Your own Stripe account, charged directly (no reseller in between). Paste the \
                      secret key, the publishable key and the webhook signing secret from \
                      Stripe → Developers → Webhooks.",
        requires_base_url: false,
        requires_metadata: &[],
        requires_secrets: &["publishable_key", "webhook_signing_secret"],
    },
    ProviderSpec {
        key: "nmi",
        name: "NMI",
        description: "Network Merchants (NMI) gateway. Paste the API security key, the Collect.js \
                      tokenization key and the webhook signing key shown under Settings → Webhooks.",
        requires_base_url: true,
        requires_metadata: &["username"],
        requires_secrets: &["tokenization_key", "webhook_signing_secret"],
    },
    ProviderSpec {
        key: "epi",
        name: "Electronic Payments (EPI)",
        description: "Electronic Payments Inc — the Merchant360 gateway (Cygma). Paste the m360 API \
                      key (m360_live_… / m360_test_…) and the webhook signing secret (whsec_…) from \
                      Merchant360 → Developers & API.",
        requires_base_url: true,
        requires_metadata: &["terminal_id"],
        requires_secrets: &["webhook_signing_secret"],
    },
    ProviderSpec {
        key: "paypal",
        name: "PayPal",
        description: "The second way to pay at the till. PayPal pays the full list price — the 5% card \
                      discount does not apply. Paste the REST app's client id and secret as \
                      client_id:client_secret, and the webhook id PayPal shows under Developer → Webhooks.",
        requires_base_url: true,
        requires_metadata: &[],
        requires_secrets: &["webhook_id"],
    },
];

pub fn spec(provider: &str) -> Option<&'static ProviderSpec> {
    CATALOGUE.iter().find(|s| s.key == provider)
}

/// A CARD processor this app can hold (stripe/nmi/epi). PayPal is not here: it is never the `active`
/// card choice, only the second rail.
pub fn is_known(provider: &str) -> bool {
    PROVIDERS.contains(&provider)
}

/// A slot the app can store a credential for: a card processor OR the PayPal rail.
pub fn is_known_slot(provider: &str) -> bool {
    is_known(provider) || provider == PAYPAL
}

pub fn provider_name(provider: &str) -> &'static str {
    spec(provider)
        .map(|s| s.name)
        .unwrap_or("That payment processor")
}

/// The platform operator's workspace: the tenant of the account whose user carries the platform
/// admin role — the same predicate `checkout_handler::resolve_plan_provider` uses for its fallback
/// arm. A workspace with no selection of its own inherits that selection, and a workspace with no key
/// of its own may use the platform's key FOR THE SAME PROCESSOR — never a different one.
///
/// Read in the SERVICE scope: under RLS a tenant-scoped request can see only its own `users` rows, so
/// the platform's own row would be invisible to a real buyer (measured on the sibling app: a
/// configured credential still read "not set up"). The service scope is the one cross-tenant read
/// this predicate is allowed, and it names ONE row.
pub async fn platform_tenant(db: &sqlx::PgPool) -> Option<Uuid> {
    crate::db::service_scope(async {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT tenant_id FROM users WHERE role = 'admin' ORDER BY created_at LIMIT 1",
        )
        .fetch_optional(db)
        .await
        .ok()
        .flatten()
    })
    .await
}

/// The platform's own chosen card processor, if any. Service-scoped like [`platform_tenant`].
pub async fn platform_active(db: &sqlx::PgPool) -> Option<String> {
    let platform = platform_tenant(db).await?;
    chosen_for(db, platform).await
}

/// Load the platform's stored slot for one processor, service-scoped. `None` when never stored or
/// the credential is unusable.
pub async fn load_platform(db: &sqlx::PgPool, provider: &str) -> Option<Slot> {
    let platform = platform_tenant(db).await?;
    crate::db::service_scope(load(db, platform, provider))
        .await
        .ok()
        .flatten()
        .filter(Slot::configured)
}

/// A slot as this process holds it: plaintext secrets in memory, never serialised directly.
#[derive(Clone)]
pub struct Slot {
    pub provider: String,
    pub tenant_id: Uuid,
    /// The primary credential: Stripe secret key, NMI security key, EPI (m360) API key.
    pub api_key: String,
    /// Sealed-at-rest, decrypted here: publishable key / tokenization key / webhook signing secret.
    pub secrets: BTreeMap<String, String>,
    /// NON-SECRET companions only (NMI username, EPI terminal id).
    pub metadata: Value,
    pub base_url: Option<String>,
    pub is_active: bool,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A slot must never leak its secrets through a `{:?}` in a log line.
        f.debug_struct("Slot")
            .field("provider", &self.provider)
            .field("tenant_id", &self.tenant_id)
            .field("api_key_len", &self.api_key.len())
            .field("secret_fields", &self.secrets.keys().collect::<Vec<_>>())
            .field("is_active", &self.is_active)
            .finish()
    }
}

impl Slot {
    /// Is this slot usable for checkout? A stored credential the operator switched OFF is stored,
    /// not spendable.
    pub fn configured(&self) -> bool {
        self.is_active && !self.api_key.trim().is_empty()
    }

    pub fn secret(&self, field: &str) -> Option<&str> {
        self.secrets
            .get(field)
            .map(String::as_str)
            .filter(|v| !v.trim().is_empty())
    }

    pub fn masked_api_key(&self) -> String {
        crypto::mask(&self.api_key)
    }

    /// What a read may show of the companion credentials: the app's ONE mask shape.
    pub fn masked_secrets(&self) -> Value {
        let mut out = Map::new();
        for (k, v) in &self.secrets {
            if !v.trim().is_empty() {
                out.insert(k.clone(), json!(crypto::mask(v)));
            }
        }
        Value::Object(out)
    }
}

fn jsonb(row: &sqlx::postgres::PgRow, column: &str) -> Value {
    row.get::<Option<Value>, _>(column).unwrap_or(json!({}))
}

/// One slot for one workspace, or `None` when the workspace never stored it.
///
/// The `api_key` column and every companion value are ciphertext at rest; they are opened HERE and
/// only the mask ever leaves this process. A value that cannot be opened is treated as "no
/// credential" (the read never fails, so a legacy row cannot lock the console out) and is logged.
pub async fn load(
    db: &sqlx::PgPool,
    tenant_id: Uuid,
    provider: &str,
) -> Result<Option<Slot>, sqlx::Error> {
    let row = sqlx::query(
        "SELECT tenant_id, provider, api_key, secrets, metadata, base_url, COALESCE(is_active, true) AS is_active \
           FROM provider_keys WHERE tenant_id = $1 AND provider = $2",
    )
    .bind(tenant_id)
    .bind(provider)
    .fetch_optional(db)
    .await?;

    let Some(r) = row else { return Ok(None) };
    // try_get, not get: this app's guard refuses a bare `Uuid` decode of a column it cannot
    // prove NOT NULL (a NULL would panic and drop the request with no status line).
    let tid: Uuid = r.try_get("tenant_id")?;
    let sealed_key: String = r.try_get("api_key")?;
    let mut secrets = BTreeMap::new();
    if let Value::Object(map) = jsonb(&r, "secrets") {
        for (field, stored) in map {
            if let Some(sealed) = stored.as_str().filter(|s| !s.trim().is_empty()) {
                match crypto::decrypt_from_storage(db, sealed).await {
                    Ok(plain) if !plain.trim().is_empty() => {
                        secrets.insert(field, plain);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        // Never the value: only the field name and the error class.
                        tracing::warn!(%tid, provider, field = %field, error = %e,
                            "payment processor: a companion credential could not be opened; treating it as absent");
                    }
                }
            }
        }
    }
    let api_key = crypto::decrypt_from_storage(db, sealed_key.trim())
        .await
        .unwrap_or_default();

    Ok(Some(Slot {
        provider: r.get::<String, _>("provider"),
        tenant_id: tid,
        api_key,
        secrets,
        metadata: jsonb(&r, "metadata"),
        base_url: r
            .get::<Option<String>, _>("base_url")
            .map(|b| b.trim().to_string())
            .filter(|b| !b.is_empty()),
        is_active: r.get::<bool, _>("is_active"),
    }))
}

/// The processor a workspace's own setting names, if it names a known card processor.
pub async fn chosen_for(db: &sqlx::PgPool, tenant_id: Uuid) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT active_provider FROM payment_processor_settings WHERE tenant_id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .map(|p| p.trim().to_ascii_lowercase())
    .filter(|p| is_known(p))
}

/// The processor this workspace chose, falling back to the platform's own choice. `None` = nobody
/// chose.
pub async fn active_for(db: &sqlx::PgPool, tenant_id: Uuid) -> Option<(String, &'static str)> {
    if let Some(p) = chosen_for(db, tenant_id).await {
        return Some((p, "workspace"));
    }
    let platform = platform_tenant(db).await?;
    if platform == tenant_id {
        return None;
    }
    chosen_for(db, platform).await.map(|p| (p, "platform"))
}

/// The one answer a checkout needs: WHICH processor, and the credential that will be used.
pub struct Resolved {
    pub provider: String,
    pub slot: Slot,
    /// `workspace` (its own key) or `platform` (the operator's key for the SAME processor).
    pub credential_source: &'static str,
}

/// Resolve the active processor and its credential for a workspace, or refuse IN WORDS.
///
/// Never falls back to a DIFFERENT processor: a workspace that chose NMI is never charged through a
/// Stripe key that happens to be lying around. That is the defect this function exists to prevent.
pub async fn resolve_for_checkout(
    db: &sqlx::PgPool,
    tenant_id: Uuid,
) -> Result<Resolved, AppError> {
    let (provider, _setting_source) = active_for(db, tenant_id).await.ok_or_else(|| {
        AppError::ServiceUnavailable(format!(
            "{NOT_SET_UP}: no payment processor has been chosen for this workspace. Nothing was charged."
        ))
    })?;

    if let Some(slot) = load(db, tenant_id, &provider)
        .await?
        .filter(Slot::configured)
    {
        return Ok(Resolved {
            provider,
            slot,
            credential_source: "workspace",
        });
    }

    if let Some(platform) = platform_tenant(db).await {
        if platform != tenant_id {
            if let Some(slot) = load(db, platform, &provider)
                .await?
                .filter(Slot::configured)
            {
                return Ok(Resolved {
                    provider,
                    slot,
                    credential_source: "platform",
                });
            }
        }
    }

    Err(AppError::ServiceUnavailable(format!(
        "{NOT_SET_UP}: {} is the chosen processor but its keys are missing. Nothing was charged.",
        provider_name(&provider)
    )))
}

/// Resolve a NAMED provider's credential for a workspace — the PayPal rail calls this directly, while
/// the card rail calls [`resolve_for_checkout`] (the active processor). Workspace key first, then the
/// platform's key for the SAME provider. Refuses in words; the refusal never names a gateway the
/// buyer has not already chosen between.
pub async fn resolve_slot(
    db: &sqlx::PgPool,
    tenant_id: Uuid,
    provider: &str,
) -> Result<Resolved, AppError> {
    if !is_known_slot(provider) {
        return Err(AppError::ServiceUnavailable(
            "That is not a payment method this app can charge. Nothing was charged.".to_string(),
        ));
    }

    if let Some(slot) = load(db, tenant_id, provider)
        .await?
        .filter(Slot::configured)
    {
        return Ok(Resolved {
            provider: provider.to_string(),
            slot,
            credential_source: "workspace",
        });
    }

    if let Some(slot) = load_platform(db, provider).await {
        return Ok(Resolved {
            provider: provider.to_string(),
            slot,
            credential_source: "platform",
        });
    }

    Err(AppError::ServiceUnavailable(if provider == PAYPAL {
        "PayPal is not open on this workspace yet — an operator must connect it before a buyer can \
         pay this way. Nothing was charged."
            .to_string()
    } else {
        format!(
            "{NOT_SET_UP}: {} is not connected. Nothing was charged.",
            provider_name(provider)
        )
    }))
}

/// Only an account administrator may read or change payment credentials: the role set this app
/// already treats as a workspace admin (see `handlers::api_keys`), or the platform operator.
pub fn require_account_admin(auth: &AuthUser) -> AppResult<()> {
    if auth.is_admin || matches!(auth.role.as_str(), "admin" | "company_admin" | "owner") {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "Only an account administrator can read or change this workspace's payment processors."
                .into(),
        ))
    }
}

fn app_base_url() -> String {
    std::env::var("PUBLIC_APP_URL")
        .ok()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_APP_URL.to_string())
}

/// `GET /api/v1/payment-processors` — the three slots, their masked credentials, and which one is
/// active.
pub async fn list_processors(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Value>> {
    require_account_admin(&auth)?;
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Unauthorized("This session carries no workspace.".to_string()))?;
    let active = active_for(&state.pool, tenant_id).await;
    let app = app_base_url();

    let mut items = Vec::new();
    for spec in CATALOGUE.iter() {
        let slot = load(&state.pool, tenant_id, spec.key).await?;
        items.push(json!({
            "provider": spec.key,
            "name": spec.name,
            "description": spec.description,
            "requires_base_url": spec.requires_base_url,
            "requires_metadata": spec.requires_metadata,
            "requires_secrets": spec.requires_secrets,
            "configured": slot.as_ref().map(Slot::configured).unwrap_or(false),
            "enabled": slot.as_ref().map(|sl| sl.is_active).unwrap_or(false),
            "api_key_masked": slot.as_ref().map(Slot::masked_api_key).unwrap_or_default(),
            "secrets_masked": slot.as_ref().map(Slot::masked_secrets).unwrap_or_else(|| json!({})),
            "metadata": slot.as_ref().map(|sl| sl.metadata.clone()).unwrap_or_else(|| json!({})),
            "base_url": slot.as_ref().and_then(|sl| sl.base_url.clone()),
            "active": active.as_ref().map(|(a, _)| a == spec.key).unwrap_or(false),
            "webhook_url": format!("{}/api/v1/payment-webhooks/{}", app.trim_end_matches('/'), spec.key),
        }));
    }

    Ok(Json(json!({
        "active": active.as_ref().map(|(a, _)| a.clone()),
        "active_source": active.as_ref().map(|(_, src)| *src),
        "not_configured_sentence": NOT_SET_UP,
        "count": items.len(),
        "items": items,
    })))
}

#[derive(Debug, Deserialize)]
pub struct SetActiveRequest {
    pub provider: String,
}

/// `PUT /api/v1/payment-processors` — choose THE processor checkout uses. A setting, not a deploy.
///
/// Refused unless that slot is actually configured: choosing an empty slot would silently turn card
/// payments off, and the operator would find out from a buyer.
pub async fn set_active(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<SetActiveRequest>,
) -> AppResult<Json<Value>> {
    require_account_admin(&auth)?;
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Unauthorized("This session carries no workspace.".to_string()))?;
    let provider = req.provider.trim().to_ascii_lowercase();
    if !is_known(&provider) {
        return Err(AppError::Validation(
            "Choose one of: stripe, nmi, epi. Nothing was changed.".to_string(),
        ));
    }

    let slot = load(&state.pool, tenant_id, &provider)
        .await?
        .filter(Slot::configured)
        .ok_or_else(|| {
            AppError::Validation(format!(
                "{} is not connected on this workspace yet: paste its keys first, then choose it. \
                 Nothing was changed.",
                provider_name(&provider)
            ))
        })?;

    sqlx::query(
        "INSERT INTO payment_processor_settings (tenant_id, active_provider, updated_at) \
         VALUES ($1, $2, NOW()) \
         ON CONFLICT (tenant_id) DO UPDATE \
            SET active_provider = EXCLUDED.active_provider, updated_at = NOW()",
    )
    .bind(tenant_id)
    .bind(&provider)
    .execute(&state.pool)
    .await?;

    // The row above is the setting; this line is what makes a switch visible in the log beside the
    // receiver's own 409 (which names the active processor).
    tracing::info!(
        tenant = %tenant_id,
        processor = %provider,
        masked_key = %slot.masked_api_key(),
        "active payment processor switched"
    );

    Ok(Json(json!({
        "active": provider,
        "active_source": "workspace",
        "configured": true,
    })))
}

#[derive(Debug, Deserialize)]
pub struct SaveSlotRequest {
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub metadata: Option<Value>,
    #[serde(default)]
    pub secrets: Option<Value>,
    #[serde(default)]
    pub is_active: Option<bool>,
}

/// Merge newly submitted companion credentials into the stored sealed map.
///
/// Rules, all of them load-bearing for a real console:
///  * an EMPTY value is ignored — opening the "replace key" dialog and leaving the webhook secret
///    blank must not erase the secret that is already working;
///  * a value that equals the MASK of what is stored keeps the stored secret (the client
///    round-trips what it was shown);
///  * everything else is sealed before it is written, and a missing master key FAILS CLOSED.
async fn merge_secrets(
    db: &sqlx::PgPool,
    existing: &Value,
    submitted: Option<&Value>,
) -> AppResult<Value> {
    let mut out = Map::new();
    if let Value::Object(map) = existing {
        for (field, sealed) in map {
            if let Some(sealed) = sealed.as_str().filter(|s| !s.trim().is_empty()) {
                out.insert(field.clone(), json!(sealed));
            }
        }
    }
    if let Some(Value::Object(map)) = submitted {
        for (field, value) in map {
            let Some(plain) = value.as_str().map(str::trim).filter(|v| !v.is_empty()) else {
                continue;
            };
            let already_masked = match existing.get(field).and_then(|v| v.as_str()) {
                Some(sealed) if !sealed.trim().is_empty() => {
                    match crypto::decrypt_from_storage(db, sealed).await {
                        Ok(opened) => !opened.trim().is_empty() && crypto::mask(&opened) == plain,
                        Err(_) => false,
                    }
                }
                _ => false,
            };
            if already_masked {
                continue;
            }
            let sealed = crypto::encrypt_for_storage(db, plain).await?;
            out.insert(field.clone(), json!(sealed));
        }
    }
    Ok(Value::Object(out))
}

/// `PUT /api/v1/payment-processors/:provider` — save ONE slot's credentials.
///
/// The same round-trip rules the Provider Keys screen already enforces: a blank primary key keeps
/// the stored one, and the value the console shows back (a mask) is never stored as a credential.
pub async fn save_slot(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Json(req): Json<SaveSlotRequest>,
) -> AppResult<Json<Value>> {
    require_account_admin(&auth)?;
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::Unauthorized("This session carries no workspace.".to_string()))?;
    let provider = provider.trim().to_ascii_lowercase();
    let spec = spec(&provider).ok_or_else(|| {
        AppError::Validation(
            "That is not a payment method this app supports — choose stripe, nmi, epi or paypal."
                .to_string(),
        )
    })?;

    let existing = sqlx::query(
        "SELECT COALESCE(api_key,'') AS api_key, COALESCE(secrets,'{}'::jsonb) AS secrets, \
                COALESCE(metadata,'{}'::jsonb) AS metadata, COALESCE(base_url,'') AS base_url \
           FROM provider_keys WHERE tenant_id = $1 AND provider = $2",
    )
    .bind(tenant_id)
    .bind(&provider)
    .fetch_optional(&state.pool)
    .await?;

    let stored_key: String = existing
        .as_ref()
        .map(|r| r.get::<String, _>("api_key"))
        .unwrap_or_default();
    let stored_secrets: Value = existing
        .as_ref()
        .map(|r| r.get::<Value, _>("secrets"))
        .unwrap_or_else(|| json!({}));
    let stored_metadata: Value = existing
        .as_ref()
        .map(|r| r.get::<Value, _>("metadata"))
        .unwrap_or_else(|| json!({}));
    let has_stored_key = !stored_key.trim().is_empty();

    let submitted_key = req.api_key.as_deref().unwrap_or("").trim().to_string();
    let new_key_plain: Option<String> = if submitted_key.is_empty() {
        // Blank means KEEP. A first save with no key is refused, in words.
        if !has_stored_key {
            return Err(AppError::Validation(format!(
                "Paste the {} key first — nothing was saved.",
                spec.name
            )));
        }
        None
    } else if crypto::is_mask_like(&submitted_key) {
        if !has_stored_key {
            return Err(AppError::Validation(
                "That is the masked preview of a saved key, not the key itself — paste the full credential."
                    .to_string(),
            ));
        }
        None
    } else {
        Some(submitted_key)
    };

    let stored_api_key = match new_key_plain {
        Some(plain) => crypto::encrypt_for_storage(&state.pool, &plain).await?,
        None => stored_key.clone(),
    };

    let sealed_secrets = merge_secrets(&state.pool, &stored_secrets, req.secrets.as_ref()).await?;

    let mut metadata = if stored_metadata.is_object() {
        stored_metadata.clone()
    } else {
        json!({})
    };
    if let Some(Value::Object(map)) = req.metadata.clone() {
        if let Some(obj) = metadata.as_object_mut() {
            for (k, v) in map {
                // An empty string clears a non-secret field; anything else sets it.
                obj.insert(k, v);
            }
        }
    }

    let base_url = req
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_string)
        .or_else(|| {
            existing
                .as_ref()
                .map(|r| r.get::<String, _>("base_url").trim().to_string())
                .filter(|b| !b.is_empty())
        });

    let keep_active = req.is_active.unwrap_or(true);

    sqlx::query(
        "INSERT INTO provider_keys (id, tenant_id, provider, api_key, base_url, metadata, is_active, secrets) \
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, provider) DO UPDATE SET \
           api_key = EXCLUDED.api_key, base_url = EXCLUDED.base_url, \
           metadata = provider_keys.metadata || EXCLUDED.metadata, \
           is_active = EXCLUDED.is_active, secrets = EXCLUDED.secrets, updated_at = NOW()",
    )
    .bind(tenant_id)
    .bind(&provider)
    .bind(&stored_api_key)
    .bind(&base_url)
    .bind(&metadata)
    .bind(keep_active)
    .bind(&sealed_secrets)
    .execute(&state.pool)
    .await?;

    let slot = load(&state.pool, tenant_id, &provider).await?;
    tracing::info!(
        tenant = %tenant_id,
        processor = %provider,
        masked_key = %slot.as_ref().map(Slot::masked_api_key).unwrap_or_default(),
        "payment processor slot saved"
    );

    Ok(Json(json!({
        "message": "Saved",
        "provider": provider,
        "api_key_masked": slot.as_ref().map(Slot::masked_api_key).unwrap_or_default(),
        "secrets_masked": slot.as_ref().map(Slot::masked_secrets).unwrap_or_else(|| json!({})),
        "configured": slot.as_ref().map(Slot::configured).unwrap_or(false),
    })))
}

/// Every workspace that has a signing secret for this provider, with that secret decrypted.
///
/// A provider's shared endpoint has no tenant in the URL, so the tenant is identified by WHOSE secret
/// verifies the signature — the same rule Stripe's own multi-tenant relays use. Bounded by the number
/// of workspaces that configured the processor (a handful), and each row is sealed at rest.
pub struct Candidate {
    pub tenant_id: Uuid,
    pub signing_secret: String,
}

pub async fn signing_candidates(
    db: &sqlx::PgPool,
    provider: &str,
) -> Result<Vec<Candidate>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT tenant_id, secrets->>'webhook_signing_secret' AS sealed \
           FROM provider_keys \
          WHERE provider = $1 AND COALESCE(is_active, true) \
            AND COALESCE(secrets->>'webhook_signing_secret', '') <> ''",
    )
    .bind(provider)
    .fetch_all(db)
    .await?;

    let mut out = Vec::new();
    for r in rows {
        let Ok(tenant_id) = r.try_get::<Uuid, _>("tenant_id") else {
            continue;
        };
        let sealed: String = r.get::<Option<String>, _>("sealed").unwrap_or_default();
        match crypto::decrypt_from_storage(db, sealed.trim()).await {
            Ok(secret) if !secret.trim().is_empty() => out.push(Candidate {
                tenant_id,
                signing_secret: secret,
            }),
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(%tenant_id, provider, error = %e,
                    "payment webhook: a signing secret could not be opened; skipping that workspace");
            }
        }
    }
    Ok(out)
}

/// Record a VERIFIED event. Answers `false` when this exact delivery was already stored (a replay).
///
/// Nothing here changes money: an event is evidence, not an instruction.
#[allow(clippy::too_many_arguments)]
pub async fn record_event(
    db: &sqlx::PgPool,
    tenant_id: Uuid,
    provider: &str,
    event_id: Option<&str>,
    event_type: Option<&str>,
    replay_key: Option<&str>,
    payload: &Value,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO payment_processor_webhook_events \
             (tenant_id, provider, event_id, event_type, signature_verified, replay_key, payload) \
         VALUES ($1, $2, $3, $4, true, $5, $6) \
         ON CONFLICT (tenant_id, provider, replay_key) WHERE replay_key IS NOT NULL DO NOTHING",
    )
    .bind(tenant_id)
    .bind(provider)
    .bind(event_id)
    .bind(event_type)
    .bind(replay_key)
    .bind(payload)
    .execute(db)
    .await?;

    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(provider: &str, key: &str) -> Slot {
        Slot {
            provider: provider.to_string(),
            tenant_id: Uuid::from_u128(1),
            api_key: key.to_string(),
            secrets: BTreeMap::new(),
            metadata: json!({}),
            base_url: None,
            is_active: true,
        }
    }

    #[test]
    fn a_disabled_or_empty_slot_is_not_configured() {
        let mut s = slot("stripe", "sk_test_probe");
        assert!(s.configured());
        s.is_active = false;
        assert!(!s.configured());
        let empty = slot("nmi", "  ");
        assert!(!empty.configured());
    }

    #[test]
    fn a_debug_line_never_carries_a_secret() {
        let mut s = slot("stripe", "sk_live_probe_value");
        s.secrets
            .insert("webhook_signing_secret".into(), "whsec_topsecret".into());
        let printed = format!("{s:?}");
        assert!(!printed.contains("whsec_topsecret"));
        assert!(!printed.contains("sk_live_probe_value"));
        assert!(printed.contains("api_key_len"));
    }

    #[test]
    fn the_catalogue_is_the_three_named_processors() {
        assert!(is_known("stripe") && is_known("nmi") && is_known("epi"));
        assert!(!is_known("mintbird"));
        assert_eq!(provider_name("epi"), "Electronic Payments (EPI)");
        assert_eq!(PROVIDERS, ["stripe", "nmi", "epi"]);
        let epi = spec("epi").expect("epi");
        assert!(epi.requires_base_url);
        assert_eq!(epi.requires_metadata, &["terminal_id"]);
        assert_eq!(epi.requires_secrets, &["webhook_signing_secret"]);
        let stripe = spec("stripe").expect("stripe");
        assert_eq!(
            stripe.requires_secrets,
            &["publishable_key", "webhook_signing_secret"]
        );
    }

    #[test]
    fn paypal_is_a_rail_never_a_card_processor() {
        assert!(is_known_slot("paypal"));
        assert!(!is_known("paypal"), "PayPal is not a card processor");
        assert_eq!(provider_name("paypal"), "PayPal");
        let paypal = spec("paypal").expect("paypal");
        assert_eq!(paypal.requires_secrets, &["webhook_id"]);
        // The active-processor choice still refuses PayPal.
        assert_eq!(PROVIDERS, ["stripe", "nmi", "epi"]);
    }
}
