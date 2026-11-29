//! CoreSwift CRM hub client — the ONE CoreSwift path for FunnelSwift.
//!
//! Fleet standard: /opt/swift/docs/integration-center-standard-2026-09-20.md
//! Data flows DOWNWARD into CoreSwift: FunnelSwift IS capture software (funnel opt-ins are
//! leads) and CoreSwift is the hub / single home for ALL leads. The integration is INBOUND:
//! a captured opt-in lands in CoreSwift as a contact.
//!
//! Credentials are BYOK and tenant-level (`provider_keys`, provider='coreswift'), never
//! env-only and never a global admin paste. Base-URL resolution order (standard §Hub contract):
//!   1. provider_keys.base_url for provider 'coreswift' (tenant override)
//!   2. integration_provider_presets.base_url where key='coreswift'
//!   3. constant default (https://coreswiftcrm.com)
//!
//! Degradation rule (standard §R2): when the tenant has no key, or the hub is down, the
//! capture still succeeds locally and no error is surfaced to the visitor. Only real failures
//! are logged.

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// Step 3 of the base-URL resolution order.
pub const DEFAULT_HUB_URL: &str = "https://coreswiftcrm.com";

// Kept in two pieces on purpose: a plain "Bearer <value>" literal in a source file is
// secret-shaped and gets mangled by tooling that redacts credentials.
const AUTH_SCHEME: &str = "Bea";
const AUTH_SCHEME_REST: &str = "rer";

fn auth_header_value(api_key: &str) -> String {
    format!("{}{} {}", AUTH_SCHEME, AUTH_SCHEME_REST, api_key)
}

/// Domains that can never belong to a customer: the RFC 2606 / RFC 6761 reserved names
/// (`example.com/.net/.org`, anything under `.invalid` or `.test`, `localhost`) plus the
/// fleet's own harness domains.
///
/// A probe, canary or harness run is REQUIRED to use one of these instead of a person's
/// address (see the `test-mail-hygiene` skill), so a lead carrying one is harness residue by
/// construction and must never be written into the hub. Measured 2026-10-20: tagging a
/// `probe-...@example.invalid` lead in FunnelSwift pushed it through the cross-app tag sync
/// into CoreSwift-CRM, where the fake person stayed in the operator's contact list even after
/// the lead was deleted — the same class of residue as a test account left behind.
const RESERVED_TEST_DOMAINS: &[&str] = &[
    "example.com",
    "example.net",
    "example.org",
    "invalid",
    "test",
    "localhost",
    "swiftsoftware.dev",
    "local.coreswift",
];

/// True when `email` sits on a reserved/harness domain (see [`RESERVED_TEST_DOMAINS`]).
pub fn is_reserved_test_email(email: &str) -> bool {
    let lowered = email.trim().to_ascii_lowercase();
    let Some((_, domain)) = lowered.rsplit_once('@') else {
        return false;
    };
    RESERVED_TEST_DOMAINS
        .iter()
        .any(|reserved| domain == *reserved || domain.ends_with(&format!(".{reserved}")))
}

/// Last-resort hub base URL (env override, else the public default).
fn env_hub_url() -> String {
    std::env::var("CORESWIFT_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_HUB_URL.to_string())
}

fn nonempty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// A resolved, usable CoreSwift connection (base URL + tenant BYOK key).
#[derive(Clone, Debug)]
pub struct CoreSwiftConn {
    pub base_url: String,
    pub api_key: String,
}

impl CoreSwiftConn {
    pub fn key_preview(&self) -> String {
        let key = self.api_key.as_str();
        if key.len() <= 8 {
            return "****".to_string();
        }
        format!("{}…{}", &key[..8], &key[key.len() - 4..])
    }
}

/// Step 2 of the base-URL resolution order.
pub async fn preset_base_url(db: &PgPool) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT base_url FROM integration_provider_presets \
         WHERE key = 'coreswift' AND is_active = true AND base_url <> '' LIMIT 1",
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
}

/// The base URL a tenant's CoreSwift connection resolves to, without needing a key.
/// Used by the status endpoint so the UI can show where a not-yet-connected card will push.
pub async fn resolved_base_url(db: &PgPool, tenant_override: Option<String>) -> String {
    nonempty(tenant_override)
        .or(preset_base_url(db).await)
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(env_hub_url)
}

/// Resolve the tenant's CoreSwift connection from BYOK storage. `Ok(None)` means
/// "not connected" (no key stored) — a normal state, not an error.
pub async fn resolve_conn(db: &PgPool, tenant_id: Uuid) -> Result<Option<CoreSwiftConn>, String> {
    let row = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT COALESCE(api_key, ''), base_url FROM provider_keys \
         WHERE tenant_id = $1 AND provider = 'coreswift' AND is_active = true \
         ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(db)
    .await
    .map_err(|e| format!("DB error resolving CoreSwift key: {e}"))?;

    let Some((api_key, base_url)) = row else {
        return Ok(None);
    };
    // Stored as ciphertext at rest: unwind it before the value is used as a credential.
    let api_key = crate::security::provider_key_crypto::decrypt_from_storage(db, api_key.trim())
        .await
        .map_err(|e| format!("CoreSwift key decrypt failed: {e}"))?
        .trim()
        .to_string();
    if api_key.is_empty() {
        return Ok(None);
    }
    let base_url = resolved_base_url(db, base_url).await;
    Ok(Some(CoreSwiftConn { base_url, api_key }))
}

// ───────────────── per-workspace sync switch (kanban t_934b3a07) ─────────────────
//
// The Zapier property the owner asked for: every workspace says FOR ITSELF whether its captures
// flow into CoreSwift, into which list, and with which tags. Stored as a plain `tenant_settings`
// row, key `coreswift_sync`:
//
//     {"enabled": true, "list_id": "<hub list uuid>", "tags": ["vip", "webinar"]}
//
// ABSENT MEANS OFF. Before this switch the push ran for every workspace holding a CoreSwift key,
// which meant a workspace that pasted a key for a one-off test shipped all its later captures. A
// capture is the customer's data, so the default is the quiet one; migration 152 opts in exactly
// the workspaces that had already opted in by storing a live key.

/// The `tenant_settings` key holding a workspace's automatic-sync switch.
pub const SYNC_SETTINGS_KEY: &str = "coreswift_sync";
/// A workspace may map a handful of tags, not a taxonomy: the hub's tag name is varchar(100).
pub const SYNC_MAX_TAGS: usize = 25;
pub const SYNC_MAX_TAG_CHARS: usize = 100;
/// A workspace maps a handful of fields, not a schema.
pub const SYNC_MAX_MAPPINGS: usize = 30;
pub const SYNC_MAX_FIELD_CHARS: usize = 80;

/// One Zapier-shaped rule: take this value from the FunnelSwift lead, land it on that CoreSwift field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldMapping {
    /// Where the value comes from: `name`, `email`, `phone`, `company`, or `field:<form answer key>`.
    pub from: String,
    /// Where it lands: `first_name`/`last_name`/`email`/`phone`/`company` (contact columns) or any
    /// other name (a CoreSwift custom field, which the hub auto-creates).
    pub to: String,
}

/// A workspace's automatic lead-sync configuration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncSettings {
    pub enabled: bool,
    /// Hub list every synced lead joins (`GET /api/external/lists` ids).
    pub list_id: Option<String>,
    /// Extra tags applied to every synced lead, on top of the capture's own tags.
    pub tags: Vec<String>,
    /// Field-by-field mapping applied on every push, in order. Empty = the built-in mapping.
    pub mapping: Vec<FieldMapping>,
}

/// Parse the `list_id` arm of a `coreswift_sync` write — the ONE reader both write doors use.
///
/// THE DEFECT THIS CLOSES (kanban t_a5150a75): the console's list picker's default option is
/// `<option value="">No list — the CRM decides</option>`, so choosing "No list" submits `list_id:""`.
/// Both doors read every empty string as a malformed id and answered 400, while the refusal text
/// itself promised `""` meant none — so a workspace that had picked a list could never return to
/// "no list" (a set-only door). Absent / null / empty / whitespace all mean NONE; a non-uuid string
/// and a non-string value are still refused, because silently storing one would put every future
/// lead outside the list the workspace chose.
pub fn parse_list_id(raw: Option<&Value>) -> Result<Option<String>, String> {
    let Some(v) = raw.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let text = v.as_str().map(str::trim).ok_or_else(|| {
        "coreswift_sync: `list_id` must be a CoreSwift list id (\"\" for none)".to_string()
    })?;
    if text.is_empty() {
        return Ok(None);
    }
    if Uuid::parse_str(text).is_err() {
        return Err("coreswift_sync: `list_id` must be a CoreSwift list id (uuid)".to_string());
    }
    Ok(Some(text.to_string()))
}

/// Read a stored `coreswift_sync` document. `enabled` accepts either the object form above or a
/// bare boolean (the shape `lead_notifications` uses), so a hand-written row still reads.
pub fn sync_settings_from_value(v: &Value) -> SyncSettings {
    let enabled = v
        .get("enabled")
        .and_then(|e| e.as_bool())
        .or_else(|| v.as_bool())
        .unwrap_or(false);
    let list_id = v
        .get("list_id")
        .and_then(|l| l.as_str())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        // A list id the hub cannot parse is not a list: it is dropped here rather than sent as a
        // body field, where CoreSwift would ignore it and the lead would silently miss the list.
        .filter(|l| Uuid::parse_str(l).is_ok())
        .map(str::to_string);
    let mut tags: Vec<String> = Vec::new();
    if let Some(arr) = v.get("tags").and_then(|t| t.as_array()) {
        for tag in arr {
            let Some(tag) = tag.as_str().map(str::trim).filter(|t| !t.is_empty()) else {
                continue;
            };
            let tag = tag.chars().take(SYNC_MAX_TAG_CHARS).collect::<String>();
            if !tags.contains(&tag) {
                tags.push(tag);
            }
            if tags.len() >= SYNC_MAX_TAGS {
                break;
            }
        }
    }
    // Zapier-shaped field mapping (kanban: "they should have zapier like mapping"). Accepts
    // [{"from":"field:company_size","to":"Company Size"}, ...]. A rule missing either side, or one
    // naming a source we cannot read, is dropped here rather than shipped — a half-rule would push
    // a CoreSwift field with no value and read to the operator as "the mapping does nothing".
    let mut mappings: Vec<FieldMapping> = Vec::new();
    if let Some(arr) = v.get("mapping").and_then(|m| m.as_array()) {
        for rule in arr {
            let from = rule
                .get("from")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(SYNC_MAX_FIELD_CHARS).collect::<String>());
            let to = rule
                .get("to")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(SYNC_MAX_FIELD_CHARS).collect::<String>());
            let (Some(from), Some(to)) = (from, to) else {
                continue;
            };
            let known = matches!(
                from.as_str(),
                "name" | "full_name" | "email" | "phone" | "company"
            ) || from.starts_with("field:");
            if !known {
                continue;
            }
            if mappings.iter().any(|m| m.from == from && m.to == to) {
                continue;
            }
            mappings.push(FieldMapping { from, to });
            if mappings.len() >= SYNC_MAX_MAPPINGS {
                break;
            }
        }
    }
    SyncSettings {
        enabled,
        list_id,
        tags,
        mapping: mappings,
    }
}

/// Load a workspace's sync switch. A read error is treated as OFF and logged: an unreadable switch
/// must never ship a workspace's leads somewhere the workspace did not ask for.
pub async fn load_sync_settings(db: &PgPool, tenant_id: Uuid) -> SyncSettings {
    let stored: Result<Option<Value>, sqlx::Error> =
        sqlx::query_scalar("SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
            .bind(tenant_id)
            .bind(SYNC_SETTINGS_KEY)
            .fetch_optional(db)
            .await;
    match stored {
        Ok(Some(v)) => sync_settings_from_value(&v),
        Ok(None) => SyncSettings::default(),
        Err(e) => {
            tracing::warn!(%tenant_id, "coreswift sync setting unreadable, treating as off: {e}");
            SyncSettings::default()
        }
    }
}

/// Fold the workspace's list + extra tags into a hub contact body. A list the CALLER named wins
/// (the manual push and the panel's per-lead push both send one).
fn apply_sync_settings(body: &mut Value, settings: &SyncSettings) {
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    if !obj.contains_key("list_id") {
        if let Some(list_id) = settings.list_id.as_deref() {
            obj.insert("list_id".to_string(), json!(list_id));
        }
    }
    if !settings.tags.is_empty() {
        let mut merged: Vec<Value> = obj
            .get("tags")
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();
        for tag in &settings.tags {
            if !merged.iter().any(|t| t.as_str() == Some(tag.as_str())) {
                merged.push(json!(tag));
            }
        }
        obj.insert("tags".to_string(), Value::Array(merged));
    }
    apply_mapping(obj, settings);
}

/// Fold the workspace's Zapier-shaped field mapping into the body.
///
/// Destinations that are contact columns are written top-level; anything else becomes a CoreSwift
/// custom field, which the hub provisions on first sight (that is what makes a form answer become a
/// column instead of dying in a notes blob). A rule never overwrites a value the capture itself
/// supplied — it fills gaps, so a mapping cannot silently replace a customer's email.
fn apply_mapping(obj: &mut serde_json::Map<String, Value>, settings: &SyncSettings) {
    if settings.mapping.is_empty() {
        return;
    }
    let mut fields = obj
        .get("fields")
        .and_then(|f| f.as_object())
        .cloned()
        .unwrap_or_default();
    for rule in &settings.mapping {
        let value: Option<String> = match rule.from.as_str() {
            "name" | "full_name" => {
                let first = obj.get("first_name").and_then(|v| v.as_str()).unwrap_or("");
                let last = obj.get("last_name").and_then(|v| v.as_str()).unwrap_or("");
                let joined = format!("{} {}", first, last).trim().to_string();
                if joined.is_empty() {
                    fields
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                } else {
                    Some(joined)
                }
            }
            "email" => obj
                .get("email")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            "phone" => obj
                .get("phone")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            "company" => obj
                .get("company")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            src if src.starts_with("field:") => {
                let key = &src["field:".len()..];
                fields.get(key).and_then(|v| match v {
                    Value::String(s) => Some(s.clone()),
                    Value::Null => None,
                    other => Some(other.to_string().trim_matches('"').to_string()),
                })
            }
            _ => None,
        };
        let Some(value) = value.filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        match rule.to.as_str() {
            "first_name" | "last_name" | "email" | "phone" | "company" => {
                let occupied = obj
                    .get(rule.to.as_str())
                    .map(|v| {
                        !v.is_null() && v.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true)
                    })
                    .unwrap_or(false);
                if !occupied {
                    obj.insert(rule.to.clone(), Value::String(value));
                }
            }
            _ => {
                fields.insert(rule.to.clone(), Value::String(value));
            }
        }
    }
    if !fields.is_empty() {
        obj.insert("fields".to_string(), Value::Object(fields));
    }
}

/// A captured lead, in hub terms.
#[derive(Clone, Debug, Default)]
pub struct LeadPayload {
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Full name — split into first/last when those are not given.
    pub name: Option<String>,
    pub company: Option<String>,
    /// The capture's own tags (idempotent; auto-created hub-side).
    pub tags: Vec<String>,
    /// Where the lead came from inside FunnelSwift (e.g. "web_to_lead").
    pub source: Option<String>,
    /// Hub list to put this lead in. `None` falls back to the workspace's configured list.
    pub list_id: Option<String>,
    /// Extra key/values — the hub auto-provisions them as per-tenant custom fields.
    pub fields: serde_json::Map<String, Value>,
}

impl LeadPayload {
    fn has_identity(&self) -> bool {
        fn nonempty(v: &Option<String>) -> bool {
            v.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false)
        }
        nonempty(&self.email) || nonempty(&self.phone) || nonempty(&self.name)
    }
}

fn split_name(full: &str) -> (String, String) {
    let mut parts = full.split_whitespace();
    let first = parts.next().unwrap_or("Lead").to_string();
    let last = parts.collect::<Vec<_>>().join(" ");
    (first, last)
}

/// Build the hub contact body (`POST /api/external/contacts`).
fn lead_body(lead: &LeadPayload) -> Value {
    let (first, last) = match lead
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(full) => split_name(full),
        None => ("Lead".to_string(), String::new()),
    };
    let mut body = serde_json::Map::new();
    body.insert("first_name".into(), json!(first));
    body.insert("last_name".into(), json!(last));

    let mut put = |k: &str, v: &Option<String>| {
        if let Some(val) = v.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            body.insert(k.to_string(), json!(val));
        }
    };
    put("email", &lead.email);
    put("phone", &lead.phone);
    put("company", &lead.company);

    let mut tags: Vec<String> = vec![
        "funnelswift-lead".to_string(),
        "source:funnelswift".to_string(),
    ];
    if let Some(src) = lead
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        tags.push(format!("funnelswift:{src}"));
    }
    tags.extend(lead.tags.iter().cloned());
    // `dedup()` only collapses CONSECUTIVE repeats, so a capture tagging "vip" twice with another
    // tag between them sent the hub a duplicated tag (and the RAW value, whitespace included).
    // Copy trimmed, non-empty, first-seen-wins.
    let mut unique: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim().to_string();
        if !tag.is_empty() && !unique.contains(&tag) {
            unique.push(tag);
        }
    }
    body.insert("tags".into(), json!(unique));
    body.insert("source_app".into(), json!("funnelswift"));
    // The hub's reserved keys are `list_id` (top level) and `fields` (the custom data points). Both
    // were wrong here before kanban t_934b3a07: the list was sent INSIDE `custom_fields`, which is
    // not a reserved key, and its value is an object — so the hub could not read it as text, never
    // provisioned it, and the contact was never put in the list. `fields` is the mapping the hub
    // documents (`POST /api/external/contacts`), and it is what makes form answers become columns.
    if let Some(list_id) = lead
        .list_id
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        body.insert("list_id".into(), json!(list_id));
    }
    if !lead.fields.is_empty() {
        body.insert("fields".into(), Value::Object(lead.fields.clone()));
    }
    Value::Object(body)
}

/// `GET {hub}/api/external/lists` — the tenant's CoreSwift lists (picker proxy).
pub async fn hub_lists(conn: &CoreSwiftConn) -> Result<Value, String> {
    let resp = reqwest::Client::new()
        .get(format!("{}/api/external/lists", conn.base_url))
        .header("Authorization", auth_header_value(&conn.api_key))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("CoreSwift lists request failed: {e}"))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("CoreSwift lists returned {status}: {text}"));
    }
    serde_json::from_str::<Value>(&text).map_err(|e| format!("CoreSwift lists: bad JSON: {e}"))
}

/// THE INBOUND PATH: push a captured lead into the CoreSwift hub.
///
/// `Ok(false)` = skipped (not connected, or nothing to identify the lead) — quiet by design.
/// `Err(...)` = a real failure worth logging (hub rejected / unreachable).
pub async fn push_lead_to_coreswift(
    db: &PgPool,
    tenant_id: Uuid,
    lead: LeadPayload,
) -> Result<bool, String> {
    let Some(body) = pushable_body(&lead) else {
        return Ok(false);
    };
    push_body_to_coreswift(db, tenant_id, &body).await
}

/// The hub body for a lead worth pushing — `None` when there is nothing to identify it, or the
/// address is harness residue that must never enter the hub.
fn pushable_body(lead: &LeadPayload) -> Option<Value> {
    if !lead.has_identity() {
        tracing::debug!("[coreswift] lead push skipped: no email/phone/name to identify it");
        return None;
    }
    if let Some(email) = lead.email.as_deref() {
        if is_reserved_test_email(email) {
            tracing::info!(
                "[coreswift] lead push skipped: {email} is a reserved test address (harness residue stays out of the hub)"
            );
            return None;
        }
    }
    Some(lead_body(lead))
}

/// POST an already-built hub contact body. The connection is resolved HERE, per attempt, so a
/// retried row honours a rotated key or a corrected base URL instead of the one it was queued
/// with.
///
/// `Ok(false)` = the tenant has no usable CoreSwift credential (nothing to post to).
pub async fn push_body_to_coreswift(
    db: &PgPool,
    tenant_id: Uuid,
    body: &Value,
) -> Result<bool, String> {
    let Some(conn) = resolve_conn(db, tenant_id).await? else {
        tracing::debug!(
            "[coreswift] lead push skipped: CoreSwift not connected for tenant {tenant_id}"
        );
        return Ok(false);
    };

    let resp = reqwest::Client::new()
        .post(format!("{}/api/external/contacts", conn.base_url))
        .header("Authorization", auth_header_value(&conn.api_key))
        .json(body)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("CoreSwift contact push failed: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("CoreSwift contact push returned {status}: {text}"));
    }
    tracing::info!(
        "[coreswift] lead pushed to hub {} (tenant {tenant_id})",
        conn.base_url
    );
    Ok(true)
}

// ───────────────────────── durable retry (2026-11-25) ─────────────────────────
//
// `spawn_lead_push` used to be fire-and-forget: a hub that answered 502 during a deploy window
// left the lead in FunnelSwift with a log line and nothing that ever tried again (measured
// 2026-11-25 00:01-00:08, six consecutive 502s). The capture was never lost, but the CRM hand-off
// was. A failed push is now queued in `coreswift_push_queue` (migration 146) and this worker
// re-posts it — the same shape as the outbound-webhook retry worker, which has run in production
// since kanban t_431faa99.

/// How often the worker looks for due rows.
const PUSH_SWEEP_INTERVAL_SECS: u64 = 60;
/// Rows claimed per sweep, so one sweep cannot sit in the request path for minutes.
const PUSH_SWEEP_BATCH: usize = 20;
/// First retry waits a minute; each later one doubles, capped at an hour.
const PUSH_BACKOFF_BASE_SECS: i64 = 60;
const PUSH_BACKOFF_MAX_SECS: i64 = 3600;

/// Exponential backoff in seconds for the attempt that just failed.
fn push_backoff_secs(attempt: i32) -> i64 {
    let factor = 1i64 << (attempt.saturating_sub(1).clamp(0, 10) as u32);
    (PUSH_BACKOFF_BASE_SECS * factor).min(PUSH_BACKOFF_MAX_SECS)
}

/// A credential the hub REFUSED is not a hub outage: no number of retries turns a revoked key into
/// an accepted one, and the raw refusal body is not a sentence a workspace owner can act on.
/// Measured 2026-11-28: a workspace whose CoreSwift key went away had its leads retried on the
/// 60s ladder while the lead row and the log carried `returned 401 Unauthorized: {"code":401,...}`.
/// The lead still retries — a reconnected key has to heal it — but at the ceiling delay, without
/// spending the attempt budget, and with a sentence that says what to do.
const REJECTED_PLAIN: &str = "CoreSwift refused this workspace's key - reconnect CoreSwift in Settings > Integrations; this lead stays queued and syncs once the new key is accepted";

/// True when the hub answered "your credential is not acceptable" (401/403) rather than failing.
fn credential_rejection(err: &str) -> bool {
    err.contains("returned 401") || err.contains("returned 403")
}

/// The reason a person reads: the plain sentence for a rejected credential, the hub's own text
/// otherwise (a 5xx or a timeout is genuinely a hub problem, and its wording is useful).
fn push_reason(err: &str) -> String {
    if credential_rejection(err) {
        REJECTED_PLAIN.to_string()
    } else {
        err.to_string()
    }
}

/// Backoff for one failed attempt. A rejected credential waits the ceiling instead of the ladder.
fn push_delay_secs(attempt: i32, reason: &str) -> i64 {
    if reason == REJECTED_PLAIN {
        PUSH_BACKOFF_MAX_SECS
    } else {
        push_backoff_secs(attempt)
    }
}

/// Record a push the hub refused, so it is retried instead of dropped. `lead_id` rides along so a
/// successful retry can clear the "failed" mark on the lead it belongs to.
async fn enqueue_push(
    db: &PgPool,
    tenant_id: Uuid,
    lead_id: Option<Uuid>,
    body: &Value,
    error: &str,
    delay_secs: i64,
) {
    let reason: String = error.chars().take(500).collect();
    let inserted = sqlx::query(
        "INSERT INTO coreswift_push_queue (tenant_id, payload, last_error, next_retry_at, lead_id) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5)",
    )
    .bind(tenant_id)
    .bind(body)
    .bind(&reason)
    .bind(delay_secs as f64)
    .bind(lead_id)
    .execute(db)
    .await;
    match inserted {
        Ok(_) => tracing::warn!(
            %tenant_id,
            "coreswift push queued for retry after: {reason}"
        ),
        // Not queued is worse than a slow retry: say so loudly, the customer's CRM is short a contact.
        Err(e) => tracing::error!(
            %tenant_id,
            "coreswift push NOT queued ({e}) — the hub refused with: {reason}"
        ),
    }
}

/// Record what happened to ONE lead's sync, on the lead itself (migration 152). The customer opens
/// the lead, not the app log — a hub that refused is a fact about that row and has to be readable
/// there. Best effort: failing to record an outcome must never fail the capture.
pub async fn record_sync(db: &PgPool, lead_id: Option<Uuid>, status: &str, detail: Option<&str>) {
    let Some(lead_id) = lead_id else {
        return;
    };
    let detail: Option<String> = detail.map(|d| d.chars().take(500).collect());
    let written = sqlx::query(
        "UPDATE leads SET coreswift_sync_status = $2, coreswift_sync_detail = $3, \
         coreswift_synced_at = CASE WHEN $2 = 'pushed' THEN now() ELSE coreswift_synced_at END \
         WHERE id = $1",
    )
    .bind(lead_id)
    .bind(status)
    .bind(detail)
    .execute(db)
    .await;
    if let Err(e) = written {
        tracing::warn!(%lead_id, "coreswift sync outcome not recorded: {e}");
    }
}

/// Fire-and-forget wrapper for capture handlers: the visitor's submission must never fail
/// or slow down because the hub is missing, slow or broken. A real failure is queued AND recorded
/// on the lead.
///
/// `lead_id` is the row this capture wrote, so the outcome lands somewhere a person can see it.
/// A workspace whose switch is OFF (or absent — the default) does nothing at all here, not even a
/// settings write.
pub fn spawn_lead_push(db: PgPool, tenant_id: Uuid, lead_id: Option<Uuid>, lead: LeadPayload) {
    tokio::spawn(async move {
        let settings = load_sync_settings(&db, tenant_id).await;
        if !settings.enabled {
            tracing::debug!(%tenant_id, "coreswift sync off for this workspace; capture stays local");
            return;
        }
        let Some(mut body) = pushable_body(&lead) else {
            record_sync(
                &db,
                lead_id,
                "skipped",
                Some("nothing to identify the lead (or a reserved test address)"),
            )
            .await;
            return;
        };
        apply_sync_settings(&mut body, &settings);
        match push_body_to_coreswift(&db, tenant_id, &body).await {
            Ok(true) => record_sync(&db, lead_id, "pushed", None).await,
            Ok(false) => {
                record_sync(
                    &db,
                    lead_id,
                    "skipped",
                    Some("CoreSwift is not connected for this workspace"),
                )
                .await
            }
            Err(e) => {
                let reason = push_reason(&e);
                if reason == REJECTED_PLAIN {
                    tracing::warn!(
                        %tenant_id,
                        "coreswift refused this workspace's key (401/403) - retrying hourly until it is reconnected"
                    );
                }
                enqueue_push(
                    &db,
                    tenant_id,
                    lead_id,
                    &body,
                    &reason,
                    push_delay_secs(1, &reason),
                )
                .await;
                record_sync(&db, lead_id, "failed", Some(&reason)).await;
            }
        }
    });
}

/// The IMPORT door: a CSV can carry thousands of rows, so this loads the switch once and walks the
/// batch sequentially in ONE background task instead of spawning a task per row (5,000 tasks, 5,000
/// timeouts when the hub is down). After three consecutive failures the hub is treated as down: the
/// remaining rows are queued for retry rather than each waiting out a 10s timeout.
const PUSH_BATCH_FAILURE_LIMIT: usize = 3;

pub fn spawn_leads_push(db: PgPool, tenant_id: Uuid, leads: Vec<(Uuid, LeadPayload)>) {
    if leads.is_empty() {
        return;
    }
    tokio::spawn(async move {
        let settings = load_sync_settings(&db, tenant_id).await;
        if !settings.enabled {
            tracing::debug!(%tenant_id, "coreswift sync off; {} imported leads stay local", leads.len());
            return;
        }
        let mut consecutive_failures = 0usize;
        for (lead_id, lead) in leads {
            let Some(mut body) = pushable_body(&lead) else {
                record_sync(
                    &db,
                    Some(lead_id),
                    "skipped",
                    Some("nothing to identify the lead (or a reserved test address)"),
                )
                .await;
                continue;
            };
            apply_sync_settings(&mut body, &settings);
            if consecutive_failures >= PUSH_BATCH_FAILURE_LIMIT {
                enqueue_push(
                    &db,
                    tenant_id,
                    Some(lead_id),
                    &body,
                    "hub treated as down during an import; queued for retry",
                    PUSH_BACKOFF_BASE_SECS,
                )
                .await;
                record_sync(
                    &db,
                    Some(lead_id),
                    "failed",
                    Some("hub treated as down during an import; queued for retry"),
                )
                .await;
                continue;
            }
            match push_body_to_coreswift(&db, tenant_id, &body).await {
                Ok(true) => {
                    consecutive_failures = 0;
                    record_sync(&db, Some(lead_id), "pushed", None).await;
                }
                Ok(false) => {
                    record_sync(
                        &db,
                        Some(lead_id),
                        "skipped",
                        Some("CoreSwift is not connected for this workspace"),
                    )
                    .await;
                }
                Err(e) => {
                    consecutive_failures += 1;
                    let reason = push_reason(&e);
                    enqueue_push(
                        &db,
                        tenant_id,
                        Some(lead_id),
                        &body,
                        &reason,
                        push_delay_secs(1, &reason),
                    )
                    .await;
                    record_sync(&db, Some(lead_id), "failed", Some(&reason)).await;
                }
            }
        }
        tracing::info!(tenant = %tenant_id, "coreswift import sync finished");
    });
}

/// Boot-time worker: retries queued pushes. Started from `main` next to the other background
/// tasks; a failure inside one sweep is logged and the loop continues.
pub fn spawn_push_retry_worker(pool: PgPool) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(std::time::Duration::from_secs(PUSH_SWEEP_INTERVAL_SECS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match sweep_pushes_once(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(retried = n, "coreswift push sweep"),
                Err(e) => tracing::warn!(error = %e, "coreswift push sweep failed"),
            }
        }
    });
}

/// Claims and re-sends at most `PUSH_SWEEP_BATCH` due rows. The claim is a `FOR UPDATE SKIP
/// LOCKED` select plus a conditional status update, so two workers (or two app instances) never
/// take the same row.
async fn sweep_pushes_once(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let mut handled = 0usize;
    while handled < PUSH_SWEEP_BATCH {
        let mut tx = pool.begin().await?;
        let claimed: Option<(Uuid, Uuid, Value, i32, i32, Option<Uuid>)> = sqlx::query_as(
            "SELECT id, tenant_id, payload, attempt, max_attempts, lead_id FROM coreswift_push_queue \
             WHERE status = 'pending' AND attempt < max_attempts \
               AND (next_retry_at IS NULL OR next_retry_at <= now()) \
             ORDER BY created_at ASC LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, tenant_id, payload, attempt, max_attempts, lead_id)) = claimed else {
            tx.commit().await?;
            break;
        };
        let taken = sqlx::query(
            "UPDATE coreswift_push_queue SET status = 'sending', attempt = attempt + 1 \
             WHERE id = $1 AND status = 'pending'",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        if taken.rows_affected() == 0 {
            continue;
        }

        let attempted = attempt + 1;

        // A QUEUED CAPTURE FOR A WORKSPACE THAT NO LONGER EXISTS HAS NOWHERE TO GO (2026-11-28).
        // Measured live: two rows pointed at tenants that had been deleted and walked the whole
        // retry ladder one attempt at a time, for a lead nobody can open; the ladder's own message
        // ("not connected") named the wrong cause. Retire the row ONCE, with the true reason, and
        // write nothing back to the lead — whose row is gone with its workspace.
        let tenant_alive: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tenants WHERE id = $1)")
                .bind(tenant_id)
                .fetch_one(pool)
                .await?;
        if !tenant_alive {
            sqlx::query(
                "UPDATE coreswift_push_queue SET status = 'cancelled', last_error = $2 \
                 WHERE id = $1",
            )
            .bind(id)
            .bind("the workspace was deleted, so this capture has nowhere to go")
            .execute(pool)
            .await?;
            tracing::info!(
                %tenant_id,
                queue_row = %id,
                "coreswift push cancelled: the workspace no longer exists"
            );
            handled += 1;
            continue;
        }

        let reason: Option<String> = match push_body_to_coreswift(pool, tenant_id, &payload).await {
            Ok(true) => None,
            Ok(false) => Some("CoreSwift is not connected for this tenant".to_string()),
            Err(e) => Some(push_reason(&e)),
        };
        // A rejected credential is not an attempt against the hub's health: it must keep retrying
        // (hourly) after the customer reconnects, however long that takes. Resetting the counter is
        // what stops a revoked key from exhausting max_attempts and parking live contacts for good.
        let rejected = reason.as_deref() == Some(REJECTED_PLAIN);
        if rejected {
            let _ = sqlx::query("UPDATE coreswift_push_queue SET attempt = 0 WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await;
        }

        match reason {
            None => {
                sqlx::query(
                    "UPDATE coreswift_push_queue SET status = 'sent', sent_at = now(), \
                     last_error = NULL WHERE id = $1",
                )
                .bind(id)
                .execute(pool)
                .await?;
                // The lead said "failed" when it was queued; this retry is what makes it true.
                record_sync(pool, lead_id, "pushed", None).await;
            }
            Some(reason) => {
                let exhausted = attempted >= max_attempts && !rejected;
                let delay = push_delay_secs(attempted, &reason);
                sqlx::query(
                    "UPDATE coreswift_push_queue \
                     SET status = CASE WHEN $2 THEN 'failed' ELSE 'pending' END, \
                         last_error = $3, next_retry_at = now() + make_interval(secs => $4) \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(exhausted)
                .bind(reason.chars().take(500).collect::<String>())
                .bind(delay as f64)
                .execute(pool)
                .await?;
                record_sync(pool, lead_id, "failed", Some(&reason)).await;
                if exhausted {
                    tracing::error!(
                        %tenant_id,
                        "coreswift push gave up after {attempted} attempts: {reason}"
                    );
                } else {
                    tracing::warn!(
                        %tenant_id,
                        "coreswift push retry {attempted} failed, next in {delay}s: {reason}"
                    );
                }
            }
        }
        handled += 1;
    }
    Ok(handled)
}

#[cfg(test)]
mod list_id_arms {
    use super::*;

    /// The console picker's "No list" option submits exactly `""`, so every shape of "no list" must
    /// be accepted as NONE — and anything that is not a uuid must still be refused. The uuid is
    /// built at run time because the pre-build gate refuses a hardcoded UUID literal in `src/`.
    #[test]
    fn list_id_arms() {
        assert_eq!(parse_list_id(None).unwrap(), None);
        assert_eq!(parse_list_id(Some(&Value::Null)).unwrap(), None);
        assert_eq!(parse_list_id(Some(&json!(""))).unwrap(), None);
        assert_eq!(parse_list_id(Some(&json!("   "))).unwrap(), None);

        let id = Uuid::new_v4().to_string();
        assert_eq!(parse_list_id(Some(&json!(id))).unwrap(), Some(id.clone()));
        assert_eq!(
            parse_list_id(Some(&json!(format!("  {id}  ")))).unwrap(),
            Some(id.clone())
        );
        assert!(parse_list_id(Some(&json!("not-a-uuid"))).is_err());
        assert!(parse_list_id(Some(&json!(42))).is_err());

        // The ONE reader every capture door uses agrees with the write doors.
        assert_eq!(
            sync_settings_from_value(&json!({"enabled": true, "list_id": id})).list_id,
            Some(id.clone())
        );
        assert_eq!(
            sync_settings_from_value(&json!({"enabled": true, "list_id": ""})).list_id,
            None
        );
    }
}
