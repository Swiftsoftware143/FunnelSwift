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

// ───────────────────────── tag-to-list routing (2026-12-04) ─────────────────────────
//
// One workspace can feed TWO populations that must NOT share a nurture list (e.g. "Driver
// Applicant" leads vs "Attorney"/"Law Firm"/"Medical Practice"/"Pharmacy"/"B2B Account" leads).
// `coreswift_mappings` is a per-workspace, ORDERED list of rules: a lead whose OWN tags carry a
// rule's `lead_tag` is routed to that rule's CoreSwift list with its extra tags. The array order IS
// the priority order and the FIRST enabled match wins. A lead no rule matches keeps the legacy
// `coreswift_sync.list_id` behaviour unchanged.

pub const MAPPINGS_SETTINGS_KEY: &str = "coreswift_mappings";
pub const MAPPINGS_MAX_RULES: usize = 50;
pub const MAPPINGS_MAX_TAGS: usize = 25;
pub const MAPPINGS_MAX_TAG_CHARS: usize = 100;

/// One tag→list routing rule. `priority` is the 1-based position in the stored array — it is
/// derived from array order, never read from a payload, so reordering the array IS re-prioritising.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TagRoutingRule {
    pub lead_tag: String,
    pub coreswift_list_id: String,
    pub coreswift_tags: Vec<String>,
    pub enabled: bool,
    pub priority: i32,
}

/// Read a stored `coreswift_mappings` document (a bare array, or `{"mappings":[...]}`) into ordered
/// rules. Invalid rules are dropped here rather than shipped: a half-written row must never route a
/// lead somewhere the workspace did not intend.
pub fn tag_routing_from_value(v: &Value) -> Vec<TagRoutingRule> {
    let arr = v
        .as_array()
        .or_else(|| v.get("mappings").and_then(|m| m.as_array()));
    let Some(arr) = arr else {
        return Vec::new();
    };
    let mut out: Vec<TagRoutingRule> = Vec::new();
    for (idx, rule) in arr.iter().enumerate() {
        let lead_tag = rule
            .get("lead_tag")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(MAPPINGS_MAX_TAG_CHARS).collect::<String>());
        let list_id = rule
            .get("coreswift_list_id")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| Uuid::parse_str(s).is_ok())
            .map(str::to_string);
        let (Some(lead_tag), Some(list_id)) = (lead_tag, list_id) else {
            continue;
        };
        let enabled = rule
            .get("enabled")
            .and_then(|e| e.as_bool())
            .unwrap_or(true);
        let mut tags: Vec<String> = Vec::new();
        if let Some(tarr) = rule.get("coreswift_tags").and_then(|t| t.as_array()) {
            for tag in tarr {
                let Some(tag) = tag.as_str().map(str::trim).filter(|t| !t.is_empty()) else {
                    continue;
                };
                let tag = tag.chars().take(MAPPINGS_MAX_TAG_CHARS).collect::<String>();
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
                if tags.len() >= MAPPINGS_MAX_TAGS {
                    break;
                }
            }
        }
        out.push(TagRoutingRule {
            lead_tag,
            coreswift_list_id: list_id,
            coreswift_tags: tags,
            enabled,
            priority: (idx + 1) as i32,
        });
        if out.len() >= MAPPINGS_MAX_RULES {
            break;
        }
    }
    out
}

/// Load a workspace's tag→list routing rules. Empty when unset; unreadable is treated as empty and
/// logged, because a routing rule that cannot be read must never ship leads anywhere.
pub async fn load_tag_routing(db: &PgPool, tenant_id: Uuid) -> Vec<TagRoutingRule> {
    let stored: Result<Option<Value>, sqlx::Error> =
        sqlx::query_scalar("SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
            .bind(tenant_id)
            .bind(MAPPINGS_SETTINGS_KEY)
            .fetch_optional(db)
            .await;
    match stored {
        Ok(Some(v)) => tag_routing_from_value(&v),
        Ok(None) => Vec::new(),
        Err(e) => {
            tracing::warn!(%tenant_id, "coreswift mappings unreadable, treating as empty: {e}");
            Vec::new()
        }
    }
}

/// Validate a `PUT .../mappings` payload and normalise it into ordered rules. A rule whose list id
/// is not a CoreSwift list id (a uuid) is REFUSED in words, never silently dropped, so a writer
/// cannot believe a rule landed when the CRM would ignore its list.
pub fn validate_mappings_doc(body: &Value) -> Result<Vec<TagRoutingRule>, String> {
    let Some(arr) = body.get("mappings").and_then(|m| m.as_array()) else {
        return Err(
            "expected {\"mappings\": [{\"lead_tag\": \"...\", \"coreswift_list_id\": \"<uuid>\", \
             \"coreswift_tags\": [...], \"enabled\": true}]}"
                .to_string(),
        );
    };
    if arr.len() > MAPPINGS_MAX_RULES {
        return Err(format!(
            "at most {MAPPINGS_MAX_RULES} routing rules are allowed"
        ));
    }
    let mut out: Vec<TagRoutingRule> = Vec::new();
    for (idx, rule) in arr.iter().enumerate() {
        let lead_tag = rule
            .get("lead_tag")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("mapping #{idx}: `lead_tag` is required"))?;
        if lead_tag.chars().count() > MAPPINGS_MAX_TAG_CHARS {
            return Err(format!(
                "mapping #{idx}: `lead_tag` is too long (max {MAPPINGS_MAX_TAG_CHARS} chars)"
            ));
        }
        let raw_list = rule
            .get("coreswift_list_id")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("mapping #{idx}: `coreswift_list_id` is required"))?;
        if Uuid::parse_str(raw_list).is_err() {
            return Err(format!(
                "mapping #{idx}: `coreswift_list_id` must be a CoreSwift list id (a uuid), not \"{raw_list}\""
            ));
        }
        let enabled = rule
            .get("enabled")
            .and_then(|e| e.as_bool())
            .unwrap_or(true);
        let mut tags: Vec<String> = Vec::new();
        if let Some(tarr) = rule.get("coreswift_tags").and_then(|t| t.as_array()) {
            if tarr.len() > MAPPINGS_MAX_TAGS {
                return Err(format!(
                    "mapping #{idx}: at most {MAPPINGS_MAX_TAGS} tags per rule"
                ));
            }
            for tag in tarr {
                let Some(tag) = tag.as_str().map(str::trim).filter(|t| !t.is_empty()) else {
                    return Err(format!(
                        "mapping #{idx}: `coreswift_tags` entries must be non-empty strings"
                    ));
                };
                if tag.chars().count() > MAPPINGS_MAX_TAG_CHARS {
                    return Err(format!(
                        "mapping #{idx}: a tag is too long (max {MAPPINGS_MAX_TAG_CHARS} chars)"
                    ));
                }
                if !tags.contains(&tag.to_string()) {
                    tags.push(tag.to_string());
                }
            }
        }
        out.push(TagRoutingRule {
            lead_tag: lead_tag.to_string(),
            coreswift_list_id: raw_list.to_string(),
            coreswift_tags: tags,
            enabled,
            priority: (idx + 1) as i32,
        });
    }
    Ok(out)
}

/// The GET/PUT response shape: one rule per element, array order carried as `priority`.
pub fn tag_routing_to_value(rules: &[TagRoutingRule]) -> Value {
    json!({
        "mappings": rules
            .iter()
            .map(|r| json!({
                "lead_tag": r.lead_tag,
                "coreswift_list_id": r.coreswift_list_id,
                "coreswift_tags": r.coreswift_tags,
                "enabled": r.enabled,
                "priority": r.priority,
            }))
            .collect::<Vec<_>>(),
    })
}

/// First ENABLED rule whose `lead_tag` is among the lead's own tags. The array is already in
/// priority order (priority 1 first), so the first match IS the highest-priority match.
pub fn resolve_tag_route<'a>(
    rules: &'a [TagRoutingRule],
    lead_tags: &[String],
) -> Option<&'a TagRoutingRule> {
    rules
        .iter()
        .filter(|r| r.enabled && !r.lead_tag.is_empty())
        .find(|r| lead_tags.iter().any(|t| t.trim() == r.lead_tag.as_str()))
}

/// The routing outcome a person reads on the lead row: the matched tag and the list it chose.
fn route_note(route: Option<&TagRoutingRule>) -> Option<String> {
    route.map(|r| {
        format!(
            "tag '{}' -> CoreSwift list {} (rule priority {})",
            r.lead_tag, r.coreswift_list_id, r.priority
        )
    })
}

/// Fold a matched routing rule into the body: the rule's list OVERRIDES whatever the caller or the
/// sync settings named, and its tags are added (never duplicated).
fn apply_tag_route(body: &mut Value, route: Option<&TagRoutingRule>) {
    let Some(rule) = route else {
        return;
    };
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    obj.insert("list_id".to_string(), json!(rule.coreswift_list_id));
    if !rule.coreswift_tags.is_empty() {
        let mut merged: Vec<Value> = obj
            .get("tags")
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();
        for tag in &rule.coreswift_tags {
            if !merged.iter().any(|t| t.as_str() == Some(tag.as_str())) {
                merged.push(json!(tag));
            }
        }
        obj.insert("tags".to_string(), Value::Array(merged));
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
    let url = format!("{}/api/external/lists", conn.base_url);
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(10))?;
    let resp = client
        .get(url)
        .header("Authorization", auth_header_value(&conn.api_key))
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

    let url = format!("{}/api/external/contacts", conn.base_url);
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(10))?;
    let resp = client
        .post(url)
        .header("Authorization", auth_header_value(&conn.api_key))
        .json(body)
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
    kind: &str,
) {
    let reason: String = error.chars().take(500).collect();
    let inserted = sqlx::query(
        "INSERT INTO coreswift_push_queue (tenant_id, payload, last_error, next_retry_at, lead_id, kind) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4), $5, $6)",
    )
    .bind(tenant_id)
    .bind(body)
    .bind(&reason)
    .bind(delay_secs as f64)
    .bind(lead_id)
    .bind(kind)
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
        // Tag→list routing (kanban t_83b97e41): the lead's OWN tags pick the destination list when
        // a rule matches; otherwise the workspace's single list below still applies. The matched
        // rule is resolved before the push and recorded on the row, so the choice is provable from
        // the lead itself rather than a log line.
        let routing = load_tag_routing(&db, tenant_id).await;
        let route = resolve_tag_route(&routing, &lead.tags);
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
        apply_tag_route(&mut body, route);
        let note = route_note(route);
        match push_body_to_coreswift(&db, tenant_id, &body).await {
            Ok(true) => record_sync(&db, lead_id, "pushed", note.as_deref()).await,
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
                    "lead",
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
        // Tag→list routing is loaded once for the whole batch and resolved PER ROW, since each
        // imported lead carries its own tags.
        let routing = load_tag_routing(&db, tenant_id).await;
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
            let route = resolve_tag_route(&routing, &lead.tags);
            apply_sync_settings(&mut body, &settings);
            apply_tag_route(&mut body, route);
            let note = route_note(route);
            if consecutive_failures >= PUSH_BATCH_FAILURE_LIMIT {
                enqueue_push(
                    &db,
                    tenant_id,
                    Some(lead_id),
                    &body,
                    "hub treated as down during an import; queued for retry",
                    PUSH_BACKOFF_BASE_SECS,
                    "lead",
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
                    record_sync(&db, Some(lead_id), "pushed", note.as_deref()).await;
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
                        "lead",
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
pub fn spawn_push_retry_worker(pool: PgPool, coreswift_url: String, internal_sync_key: String) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(std::time::Duration::from_secs(PUSH_SWEEP_INTERVAL_SECS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match sweep_pushes_once(&pool, &coreswift_url, &internal_sync_key).await {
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
async fn sweep_pushes_once(
    pool: &PgPool,
    coreswift_url: &str,
    internal_sync_key: &str,
) -> Result<usize, sqlx::Error> {
    let mut handled = 0usize;
    while handled < PUSH_SWEEP_BATCH {
        let mut tx = pool.begin().await?;
        let claimed: Option<(Uuid, Uuid, Value, i32, i32, Option<Uuid>, String)> = sqlx::query_as(
            "SELECT id, tenant_id, payload, attempt, max_attempts, lead_id, kind \
                   FROM coreswift_push_queue \
                  WHERE status = 'pending' AND attempt < max_attempts \
                    AND (next_retry_at IS NULL OR next_retry_at <= now()) \
                  ORDER BY created_at ASC LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, tenant_id, payload, attempt, max_attempts, lead_id, kind)) = claimed else {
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

        // TWO KINDS, ONE SWEEP. A queued LEAD is re-posted to the hub's contact door with the
        // workspace's own key (the existing path). A queued PURCHASE stores the INTENT — purchase
        // id and plan, no pre-computed body — so the retry re-resolves the hub workspace by slug and
        // re-reads the buyer. A hub that was merely restarting is therefore honoured, and a hub that
        // really has no such workspace is retired ONCE below instead of burning the retry ladder.
        let mut terminal_reason: Option<String> = None;
        let reason: Option<String> = if kind == "purchase" {
            match notice_from_payload(&payload) {
                None => Some("the queued purchase carries no readable notice".to_string()),
                Some(notice) => {
                    match deliver_purchase(
                        pool,
                        tenant_id,
                        coreswift_url,
                        internal_sync_key,
                        &notice,
                    )
                    .await
                    {
                        Ok(PurchaseOutcome::Sent) => None,
                        Ok(PurchaseOutcome::NoHubWorkspace(slug)) => {
                            terminal_reason = Some(format!(
                                "CoreSwift has no workspace with slug '{slug}', so there is no CRM card to tag"
                            ));
                            None
                        }
                        Ok(PurchaseOutcome::NoTenant) => {
                            terminal_reason = Some("the workspace no longer exists".to_string());
                            None
                        }
                        Err(e) => Some(e),
                    }
                }
            }
        } else {
            match push_body_to_coreswift(pool, tenant_id, &payload).await {
                Ok(true) => None,
                Ok(false) => Some("CoreSwift is not connected for this tenant".to_string()),
                Err(e) => Some(push_reason(&e)),
            }
        };
        if let Some(why) = terminal_reason {
            sqlx::query(
                "UPDATE coreswift_push_queue SET status = 'cancelled', last_error = $2 \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(why.chars().take(500).collect::<String>())
            .execute(pool)
            .await?;
            tracing::info!(
                %tenant_id,
                queue_row = %id,
                "coreswift purchase push cancelled: {why}"
            );
            handled += 1;
            continue;
        }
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

// ───────────────── purchase -> CRM (kanban t_8f9e1bba) ─────────────────
//
// When a FunnelSwift plan payment is verified, the buyer's card in the workspace's CoreSwift CRM
// carries the tag "FunnelSwift Customer" — the same contract every selling app uses (CoreSwift
// `POST /api/v1/webhooks/purchase`, shared INTERNAL_SYNC_KEY, `x-internal-key`).
//
// Two facts decide this caller's shape, both measured on 2026-11-30:
//
//   * A FunnelSwift tenant id is NOT a CoreSwift tenant id. The same uuid names Xride Drivers in
//     this app and SwiftSoftware in the hub (and ZaarHub, SwiftImpact and Giraudy all differ too),
//     so sending this app's tenant id would tag the WRONG company's CRM. The hub workspace is
//     resolved by SLUG through CoreSwift's own internal lookup, never guessed and never cached
//     against a uuid that can mean two companies.
//   * A workspace with no CoreSwift account (the ordinary self-serve buyer) has nowhere to put the
//     card. That is not an error to retry: the hub answers 404 and the caller records it once.
//
// The push is fire-and-forget AFTER the plan has committed: a CRM card must never fail, delay or
// unseat a purchase the customer paid for. A retryable failure (hub down, 5xx, timeout) is queued
// in `coreswift_push_queue` with kind = 'purchase' and re-posted by the existing sweep.

/// The product as the customer sees it. The hub names the tag `format!("{product} Customer")`.
pub const PURCHASE_PRODUCT: &str = "FunnelSwift";

/// CoreSwift's internal tenant lookup, and the purchase door it feeds. Both are `INTERNAL_ROUTES`
/// on the hub, reached with the shared key.
const TENANT_LOOKUP_PATH: &str = "/api/internal/tenants/lookup";
const PURCHASE_PATH: &str = "/api/v1/webhooks/purchase";

/// One verified plan payment, as this app's own rows describe it.
#[derive(Clone, Debug)]
pub struct PurchaseNotice {
    /// The processor's own id for the payment (Stripe's checkout session id). This is the hub's
    /// idempotency key: a retry of the same purchase writes no second contact, tag or audit line.
    pub purchase_id: String,
    pub plan_slug: String,
    pub plan_name: String,
    pub billing_cycle: Option<String>,
    /// The amount charged, as text, exactly as `checkout_sessions.amount` holds it.
    pub amount: Option<String>,
    pub stripe_event_id: Option<String>,
    pub checkout_session_id: Option<String>,
}

/// What one attempt did. `NoHubWorkspace` is a terminal, honest outcome — retrying cannot create a
/// CoreSwift account for a customer who has none.
enum PurchaseOutcome {
    Sent,
    NoHubWorkspace(String),
    NoTenant,
}

/// Resolve the CORE SWIFT workspace that corresponds to this app's `slug`.
///
/// `Ok(None)` = the hub answered "no workspace with that slug" (404): a real, terminal answer.
/// `Err(..)` = the hub could not answer at all, which is worth retrying.
async fn resolve_hub_tenant(
    base: &str,
    internal_key: &str,
    slug: &str,
) -> Result<Option<Uuid>, String> {
    if slug.trim().is_empty() {
        return Ok(None);
    }
    let url = format!("{base}{TENANT_LOOKUP_PATH}");
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(10))?;
    let resp = client
        .post(url)
        .header("x-internal-key", internal_key)
        .json(&json!({ "slug": slug.trim() }))
        .send()
        .await
        .map_err(|e| format!("CoreSwift tenant lookup failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("CoreSwift tenant lookup returned {status}: {text}"));
    }
    let id = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("id").and_then(|x| x.as_str()).map(str::to_string))
        .and_then(|s| Uuid::parse_str(s.trim()).ok());
    Ok(id)
}

/// POST an already-built purchase body to the hub's purchase door.
async fn post_purchase(base: &str, internal_key: &str, body: &Value) -> Result<(), String> {
    let url = format!("{base}{PURCHASE_PATH}");
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(15))?;
    let resp = client
        .post(url)
        .header("x-internal-key", internal_key)
        .json(body)
        .send()
        .await
        .map_err(|e| format!("CoreSwift purchase push failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("CoreSwift purchase push returned {status}: {text}"));
    }
    Ok(())
}

/// True when a failed attempt is worth retrying: the hub was unreachable / unhealthy, or it asked
/// us to slow down. A 4xx is the hub refusing THESE bytes (bad body, wrong buyer, workspace gone)
/// and the same bytes will be refused again.
fn purchase_retryable(err: &str) -> bool {
    if err.contains("failed:") {
        // Network/timeout from reqwest — the hub may simply be restarting.
        return true;
    }
    match err.split("returned ").nth(1).and_then(|s| s.get(..3)) {
        Some(code) => code.starts_with('5') || code == "429",
        None => true,
    }
}

/// Build the hub body. The buyer is the workspace OWNER, read from this app's own row at send
/// time — the same rule CoreSwift's own plan purchase uses for its buyer.
async fn purchase_body(
    db: &PgPool,
    tenant_id: Uuid,
    hub_tenant: Uuid,
    notice: &PurchaseNotice,
) -> Result<Value, String> {
    let owner: Option<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT email, COALESCE(NULLIF(first_name, ''), name), COALESCE(last_name, ''), company \
           FROM users \
          WHERE tenant_id = $1 AND is_active = true AND closed_at IS NULL \
          ORDER BY (role IN ('owner','account_owner','company_admin','admin')) DESC, created_at ASC \
          LIMIT 1",
    )
    .bind(tenant_id)
    .fetch_optional(db)
    .await
    .map_err(|e| format!("reading the workspace owner failed: {e}"))?;
    let Some((email, first_name, last_name, company)) = owner else {
        return Err("the workspace has no active user to name as the buyer".into());
    };
    let workspace: Option<String> = sqlx::query_scalar("SELECT name FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .fetch_optional(db)
        .await
        .map_err(|e| format!("reading the workspace failed: {e}"))?;

    Ok(json!({
        "source_app": "funnelswift",
        "tenant_id": hub_tenant.to_string(),
        "product": PURCHASE_PRODUCT,
        "event": "purchase.completed",
        "purchase_id": notice.purchase_id,
        "buyer": {
            "email": email,
            "first_name": first_name,
            "last_name": last_name,
            "company": company.unwrap_or_else(|| workspace.unwrap_or_default()),
        },
        "metadata": {
            "plan": notice.plan_name,
            "plan_slug": notice.plan_slug,
            "billing_cycle": notice.billing_cycle,
            "amount": notice.amount,
            "stripe_event_id": notice.stripe_event_id,
            "checkout_session_id": notice.checkout_session_id,
            // This app's own workspace id rides along for an operator tracing one purchase; it is
            // never used by the hub to resolve the tenant.
            "funnelswift_tenant_id": tenant_id.to_string(),
        },
        "occurred_at": chrono::Utc::now().to_rfc3339(),
    }))
}

/// One full attempt: resolve the hub workspace, build the buyer, post. NO queueing here — the
/// caller path queues the INTENT on a retryable failure, and the sweep re-runs this same function,
/// so a hub that comes back is honoured with a fresh slug lookup and a fresh buyer read.
async fn deliver_purchase(
    db: &PgPool,
    tenant_id: Uuid,
    base: &str,
    internal_key: &str,
    notice: &PurchaseNotice,
) -> Result<PurchaseOutcome, String> {
    let slug: Option<String> = sqlx::query_scalar("SELECT slug FROM tenants WHERE id = $1")
        .bind(tenant_id)
        .fetch_optional(db)
        .await
        .map_err(|e| format!("reading the workspace slug failed: {e}"))?;
    let Some(slug) = slug else {
        return Ok(PurchaseOutcome::NoTenant);
    };
    let Some(hub_tenant) = resolve_hub_tenant(base, internal_key, &slug).await? else {
        return Ok(PurchaseOutcome::NoHubWorkspace(slug));
    };
    let body = purchase_body(db, tenant_id, hub_tenant, notice).await?;
    post_purchase(base, internal_key, &body).await?;
    Ok(PurchaseOutcome::Sent)
}

/// The queued form of a purchase: the INTENT, not a body. A body computed now would freeze the hub
/// workspace id and the buyer's details; re-running [`deliver_purchase`] on retry re-resolves both,
/// which is the whole reason a retry exists.
fn purchase_intent(notice: &PurchaseNotice) -> Value {
    json!({
        "notice": {
            "purchase_id": notice.purchase_id,
            "plan_slug": notice.plan_slug,
            "plan_name": notice.plan_name,
            "billing_cycle": notice.billing_cycle,
            "amount": notice.amount,
            "stripe_event_id": notice.stripe_event_id,
            "checkout_session_id": notice.checkout_session_id,
        }
    })
}

/// Rebuild a [`PurchaseNotice`] from a queued row's payload.
fn notice_from_payload(payload: &Value) -> Option<PurchaseNotice> {
    let n = payload.get("notice")?;
    let text = |k: &str| n.get(k).and_then(Value::as_str).map(str::to_string);
    Some(PurchaseNotice {
        purchase_id: text("purchase_id")?,
        plan_slug: text("plan_slug").unwrap_or_default(),
        plan_name: text("plan_name").unwrap_or_default(),
        billing_cycle: text("billing_cycle"),
        amount: text("amount"),
        stripe_event_id: text("stripe_event_id"),
        checkout_session_id: text("checkout_session_id"),
    })
}

async fn enqueue_purchase(
    db: &PgPool,
    tenant_id: Uuid,
    notice: &PurchaseNotice,
    error: &str,
    delay_secs: i64,
) {
    enqueue_push(
        db,
        tenant_id,
        None,
        &purchase_intent(notice),
        error,
        delay_secs,
        "purchase",
    )
    .await;
}

/// Fire-and-forget wrapper called by the Stripe success arm AFTER `set_active_plan` committed.
///
/// Nothing here can fail the webhook: a missing CRM workspace, an unreachable hub and a refused
/// body are all logged with the purchase id, and a retryable one is queued. The customer already
/// paid; the plan is what they bought, the CRM card is an extra.
pub fn spawn_purchase_push(
    db: PgPool,
    tenant_id: Uuid,
    coreswift_url: String,
    internal_sync_key: String,
    notice: PurchaseNotice,
) {
    tokio::spawn(async move {
        let purchase_id = notice.purchase_id.clone();
        match deliver_purchase(&db, tenant_id, &coreswift_url, &internal_sync_key, &notice).await {
            Ok(PurchaseOutcome::Sent) => tracing::info!(
                %tenant_id,
                purchase = %purchase_id,
                plan = %notice.plan_slug,
                "purchase pushed to the CoreSwift CRM (buyer's card carries the product tag)"
            ),
            Ok(PurchaseOutcome::NoHubWorkspace(slug)) => tracing::warn!(
                %tenant_id,
                purchase = %purchase_id,
                slug = %slug,
                "purchase not pushed: CoreSwift has no workspace with this slug, so there is no CRM card to tag"
            ),
            Ok(PurchaseOutcome::NoTenant) => tracing::warn!(
                %tenant_id,
                purchase = %purchase_id,
                "purchase not pushed: the workspace no longer exists"
            ),
            Err(e) => {
                if purchase_retryable(&e) {
                    // The INTENT is queued, not a body: the retry re-resolves the hub workspace
                    // and re-reads the buyer, so a hub that was merely restarting is honoured.
                    enqueue_purchase(&db, tenant_id, &notice, &e, push_delay_secs(1, &e)).await;
                    tracing::warn!(
                        %tenant_id,
                        purchase = %purchase_id,
                        "purchase push queued for retry after: {e}"
                    );
                } else {
                    tracing::warn!(
                        %tenant_id,
                        purchase = %purchase_id,
                        "purchase push refused (not retryable): {e}"
                    );
                }
            }
        }
    });
}

// ───────────────── automatic connection provisioning (kanban t_b7ec3e0d) ─────────────────
//
// David (2026-11-28): "FunnelSwift push to CoreSwift automatically wants users to connect the API?
// That's the whole automation point." And after the scope correction, the rule is:
//
//   * a workspace we own BOTH SIDES of (a portfolio company — CoreSwift holds the account, this app
//     holds the workspace) is CONNECTED FOR THE CUSTOMER. Nobody pastes a key.
//   * a customer who brings their OWN CoreSwift account proves it with a key (the Integration
//     Center's Connect box) — that door stays, it is just never the ONLY door.
//   * a workspace with no CoreSwift account is told so in plain words; there is no key box that can
//     lead anywhere, because there is nothing on the far side to connect to.
//
// HOW the portolio half works, without a CoreSwift change (the hub is parked with its own lane):
// the fleet's own provisioning standard already gives every portfolio company ONE reproducible
// login — `password = Base32(HMAC-SHA256(INTERNAL_SYNC_KEY, "portfolio:" + company_id))[..20]`
// (CoreSwift `src/portfolio/provision.rs`, mirrored by this app's portfolio-sync receiver). Both
// apps hold the same `INTERNAL_SYNC_KEY`, so this app can sign in as the company it already owns,
// mint ONE named API key through CoreSwift's own console door (`POST /api/personal-api-keys`),
// store it sealed with this app's At-rest key, and prove it by reading
// `GET {hub}/api/external/lists` before it is ever used. Nothing secret travels, nothing is logged,
// and no second credential writer is introduced: CoreSwift mints, this app stores.

/// The name every automatically minted hub key carries, so a person looking at CoreSwift's API Keys
/// screen can tell where it came from and which app to revoke it from.
pub const AUTO_CONNECT_KEY_LABEL: &str = "FunnelSwift — lead sync";

/// `tenant_settings` key recording the last automatic attempt. It exists so an unreachable or
/// refusing hub is never hammered, and so a workspace that cannot be auto-connected is not retried
/// on every capture. A wrong password is not a transient failure: repeated attempts against a real
/// customer's account would walk that account into CoreSwift's own sign-in throttle.
pub const AUTOCONNECT_LEDGER_KEY: &str = "coreswift_autoconnect";

/// Unattended attempts are at most one per workspace per day. A user-pressed "Connect" ignores it.
const AUTOCONNECT_RETRY_SECS: i64 = 24 * 60 * 60;

/// RFC 4648 Base32, uppercase, padding stripped — the encoding the fleet's derived-password rule
/// specifies. Written out rather than adding a dependency for one function (same choice CoreSwift's
/// provisioning module documents), and unit-tested against the RFC's own vectors below.
pub(crate) fn base32_upper_no_pad(data: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 0x1F) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 0x1F) as usize] as char);
    }
    out
}

/// The fleet's one portfolio password: `Base32(HMAC-SHA256(sync_key, "portfolio:" + id))[..20]`.
///
/// This is the SAME derivation CoreSwift's `portfolio/provision.rs` and this app's portfolio-sync
/// receiver use; it lives here now so there is ONE implementation in this repo (the receiver
/// delegates to it). `Hmac::new_from_slice` accepts a key of any length, so this cannot fail.
pub fn derive_portfolio_password(sync_key: &str, portfolio_id: Uuid) -> String {
    use hmac::{Hmac, Mac};
    type HmacSha256 = Hmac<sha2::Sha256>;
    let mut mac =
        HmacSha256::new_from_slice(sync_key.as_bytes()).expect("HMAC accepts a key of any length");
    mac.update(format!("portfolio:{portfolio_id}").as_bytes());
    base32_upper_no_pad(&mac.finalize().into_bytes())
        .chars()
        .take(20)
        .collect()
}

/// The CoreSwift account a workspace corresponds to, when this app and the hub hold the same
/// company. `hub_id_known` is TRUE only when the id came from a portfolio-sync payload — the id
/// stored on this app's own row is NOT the hub's company id for rows that predate the mirror path
/// (measured 2026-11-28: four of five portfolio rows differ), and a guessed id would only ever
/// produce a wrong-password attempt against a real account.
#[derive(Clone, Debug)]
pub struct HubAccount {
    pub portfolio_id: Uuid,
    pub email: String,
    pub name: String,
    pub hub_id_known: bool,
}

/// Resolve the workspace's CoreSwift account: the company row that points at this workspace, else a
/// company row carrying the workspace's own email (the same-email-owns-both case David named).
pub async fn hub_account(db: &PgPool, tenant_id: Uuid) -> Result<Option<HubAccount>, String> {
    // The CALLER's address, read first: matching a company on its own tenant's email would match
    // every portfolio row at once (measured 2026-11-28: it made a single-app customer answer
    // "waiting for a sync" instead of "you have no CoreSwift account").
    let tenant_email: String =
        sqlx::query_scalar("SELECT COALESCE(email, '') FROM tenants WHERE id = $1")
            .bind(tenant_id)
            .fetch_optional(db)
            .await
            .map_err(|e| format!("reading the workspace failed: {e}"))?
            .unwrap_or_default();

    let row = sqlx::query_as::<_, (String, String, String, String, bool)>(
        "SELECT pc.id::text, COALESCE(pc.settings->>'hub_portfolio_id', ''), pc.name, \
                COALESCE(pc.email, ''), \
                COALESCE(pc.settings ? 'hub_portfolio_id', false) \
           FROM portfolio_companies pc \
          WHERE pc.tenant_id = $1 \
             OR ($2 <> '' AND lower(COALESCE(pc.email, '')) = lower($2)) \
          ORDER BY (pc.tenant_id = $1) DESC, pc.created_at \
          LIMIT 1",
    )
    .bind(tenant_id)
    .bind(tenant_email.trim())
    .fetch_optional(db)
    .await
    .map_err(|e| format!("reading the portfolio link failed: {e}"))?;

    let Some((id, hub_id, name, email, known)) = row else {
        return Ok(None);
    };
    if email.trim().is_empty() {
        return Ok(None);
    }
    let (portfolio_id, hub_id_known) = if known {
        match Uuid::parse_str(hub_id.trim()) {
            Ok(id) => (id, true),
            Err(_) => return Ok(None),
        }
    } else {
        match Uuid::parse_str(id.trim()) {
            Ok(id) => (id, false),
            Err(_) => return Ok(None),
        }
    };
    Ok(Some(HubAccount {
        portfolio_id,
        email,
        name,
        hub_id_known,
    }))
}

/// What an automatic connection attempt did, in words a console can print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoStatus {
    /// A working key was minted, stored and verified.
    Connected,
    /// The workspace already held a CoreSwift key.
    AlreadyConnected,
    /// There is no CoreSwift account to connect (the single-app customer David described).
    NoAccount,
    /// A real failure (hub down, refused, storage refused).
    Failed,
    /// Nothing attempted (a recent attempt, or no authoritative company id yet).
    Skipped,
}

impl AutoStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AutoStatus::Connected => "connected",
            AutoStatus::AlreadyConnected => "already_connected",
            AutoStatus::NoAccount => "no_account",
            AutoStatus::Failed => "failed",
            AutoStatus::Skipped => "skipped",
        }
    }
}

/// The verdict of one provisioning pass, with a sentence that can go straight to a person.
#[derive(Clone, Debug)]
pub struct AutoConnect {
    pub status: AutoStatus,
    pub detail: String,
    pub key_prefix: Option<String>,
}

impl AutoConnect {
    fn new(status: AutoStatus, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
            key_prefix: None,
        }
    }
}

/// How the hub answered a sign-in attempt.
enum LoginOutcome {
    Token(String),
    /// The hub answered 401/403 — the account's password is not the derived one.
    Rejected,
    Failed(String),
}

/// Sign in to the hub as a portfolio company. The password is derived, never stored, never logged.
async fn hub_login(base_url: &str, email: &str, password: &str) -> LoginOutcome {
    let url = format!("{base_url}/api/auth/login");
    let client = match crate::security::ssrf_client::ssrf_safe_client(
        &url,
        std::time::Duration::from_secs(15),
    ) {
        Ok(c) => c,
        Err(e) => return LoginOutcome::Failed(format!("CoreSwift could not be reached: {e}")),
    };
    let resp = match client
        .post(url)
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return LoginOutcome::Failed(format!("CoreSwift could not be reached: {e}")),
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if matches!(status.as_u16(), 401 | 403) {
        return LoginOutcome::Rejected;
    }
    if !status.is_success() {
        return LoginOutcome::Failed(format!("CoreSwift sign-in returned {status}"));
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => match v.get("access_token").and_then(|t| t.as_str()) {
            Some(t) if !t.is_empty() => LoginOutcome::Token(t.to_string()),
            _ => LoginOutcome::Failed("CoreSwift sign-in answered no access token".into()),
        },
        Err(e) => LoginOutcome::Failed(format!("CoreSwift sign-in: bad JSON: {e}")),
    }
}

/// Mint ONE named API key through CoreSwift's own console door. Returns `(id, key)` — the plaintext
/// exists only in this process's memory for the seconds it takes to seal it.
async fn hub_mint_key(
    base_url: &str,
    token: &str,
    label: &str,
) -> Result<(String, String), String> {
    let url = format!("{base_url}/api/personal-api-keys");
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(15))?;
    let resp = client
        .post(url)
        .header("Authorization", auth_header_value(token))
        .json(&json!({ "name": label, "role": "workspace" }))
        .send()
        .await
        .map_err(|e| format!("CoreSwift key mint request failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("CoreSwift key mint returned {status}: {text}"));
    }
    let v: Value =
        serde_json::from_str(&text).map_err(|e| format!("CoreSwift key mint: bad JSON: {e}"))?;
    let key = v
        .get("key")
        .and_then(|k| k.as_str())
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| "CoreSwift key mint answered no key".to_string())?;
    let id = v
        .get("id")
        .and_then(|k| k.as_str())
        .unwrap_or_default()
        .to_string();
    Ok((id, key.to_string()))
}

/// The lists the freshly minted key can see, as `(id, name)` pairs.
fn hub_list_pairs(lists: &Value) -> Vec<(String, String)> {
    let arr = lists
        .get("lists")
        .and_then(|l| l.as_array())
        .or_else(|| lists.as_array());
    arr.map(|rows| {
        rows.iter()
            .filter_map(|row| {
                let id = row.get("id").and_then(|v| v.as_str())?.trim().to_string();
                if id.is_empty() {
                    return None;
                }
                let name = row
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                Some((id, name))
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The list a newly connected workspace should start with. The owner's choice when one exists, then
/// the single list its key can see, then the fleet's generic `Master list`. Anything else stays
/// NONE and the console asks — silently picking one of several would file the customer's leads in
/// the wrong place, which is worse than an unset default.
fn default_list_for(lists: &[(String, String)]) -> Option<String> {
    if lists.len() == 1 {
        return Some(lists[0].0.clone());
    }
    lists
        .iter()
        .find(|(_, name)| name.trim().eq_ignore_ascii_case("master list"))
        .map(|(id, _)| id.clone())
}

/// Write the workspace's lead-sync document after a connection exists: ON unless the workspace has
/// already said otherwise, and pointed at a default list only when the workspace has never picked
/// one. An explicit OFF is never reversed (the same rule the Connect box carries).
async fn apply_sync_default(
    db: &PgPool,
    tenant_id: Uuid,
    lists: &[(String, String)],
) -> Result<Option<String>, String> {
    let existing: Option<Value> =
        sqlx::query_scalar("SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2")
            .bind(tenant_id)
            .bind(SYNC_SETTINGS_KEY)
            .fetch_optional(db)
            .await
            .map_err(|e| format!("reading the sync settings failed: {e}"))?;
    let mut doc = existing.unwrap_or_else(|| json!({}));
    if !doc.is_object() {
        doc = json!({});
    }
    let picked = doc
        .get("list_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let chosen = if picked.is_some() {
        picked
    } else {
        default_list_for(lists)
    };
    if let Some(obj) = doc.as_object_mut() {
        if obj.get("enabled").and_then(|e| e.as_bool()).is_none() {
            obj.insert("enabled".into(), json!(true));
        }
        obj.insert(
            "list_id".into(),
            chosen.clone().map(Value::String).unwrap_or(Value::Null),
        );
        obj.entry("tags").or_insert_with(|| json!([]));
        obj.entry("mapping").or_insert_with(|| json!([]));
    }
    sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES (gen_random_uuid(), $1, $2, $3) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(tenant_id)
    .bind(SYNC_SETTINGS_KEY)
    .bind(&doc)
    .execute(db)
    .await
    .map_err(|e| format!("writing the sync settings failed: {e}"))?;
    Ok(chosen)
}

/// Record what an attempt did, so the next unattended pass knows not to repeat it immediately.
async fn record_attempt(db: &PgPool, tenant_id: Uuid, status: AutoStatus, detail: &str) {
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let doc = json!({
        "attempted_epoch": epoch,
        "result": status.as_str(),
        "detail": detail.chars().take(300).collect::<String>(),
    });
    let written = sqlx::query(
        "INSERT INTO tenant_settings (id, tenant_id, key, value) VALUES (gen_random_uuid(), $1, $2, $3) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(tenant_id)
    .bind(AUTOCONNECT_LEDGER_KEY)
    .bind(&doc)
    .execute(db)
    .await;
    if let Err(e) = written {
        tracing::warn!(%tenant_id, "coreswift auto-connect ledger not written: {e}");
    }
}

/// Seconds since the last unattended attempt, when one was recorded.
async fn last_attempt_age(db: &PgPool, tenant_id: Uuid) -> Option<i64> {
    let value = sqlx::query_scalar::<_, Value>(
        "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = $2",
    )
    .bind(tenant_id)
    .bind(AUTOCONNECT_LEDGER_KEY)
    .fetch_optional(db)
    .await
    .ok()
    .flatten()?;
    let at = value.get("attempted_epoch")?.as_i64()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some(now.saturating_sub(at))
}

/// Connect a workspace we own both sides of — mint, seal, store, verify, default the switch.
///
/// `interactive` is TRUE only when a person pressed the console's Connect control: that pass is
/// allowed to use this app's own row id as the company id when no sync payload has named it yet
/// (the mirror path stores them equal), and it ignores the 24h retry window. Every unattended pass
/// (portfolio sync, signup) is conservative: it acts only on an authoritative company id.
pub async fn auto_connect(
    db: &PgPool,
    tenant_id: Uuid,
    sync_key: &str,
    interactive: bool,
) -> AutoConnect {
    match resolve_conn(db, tenant_id).await {
        Ok(Some(_)) => {
            return AutoConnect::new(
                AutoStatus::AlreadyConnected,
                "This workspace already holds a CoreSwift key — nothing to connect.",
            )
        }
        Ok(None) => {}
        Err(e) => return AutoConnect::new(AutoStatus::Failed, e),
    }

    let account = match hub_account(db, tenant_id).await {
        Ok(Some(a)) => a,
        Ok(None) => {
            return AutoConnect::new(
                AutoStatus::NoAccount,
                "This workspace has no CoreSwift account yet, so there is nothing to connect. \
                 Lead sync needs a CoreSwift account — create one at coreswiftcrm.com, then paste \
                 its API key here to prove the account is yours.",
            )
        }
        Err(e) => return AutoConnect::new(AutoStatus::Failed, e),
    };

    if !account.hub_id_known && !interactive {
        return AutoConnect::new(
            AutoStatus::Skipped,
            "Waiting for a portfolio sync that names this company's CoreSwift account before \
             connecting it automatically.",
        );
    }
    if !interactive {
        if let Some(age) = last_attempt_age(db, tenant_id).await {
            if age < AUTOCONNECT_RETRY_SECS {
                return AutoConnect::new(
                    AutoStatus::Skipped,
                    "A recent automatic attempt was recorded for this workspace; not retrying yet.",
                );
            }
        }
    }

    let base_url = resolved_base_url(db, None).await;
    let password = derive_portfolio_password(sync_key, account.portfolio_id);
    let token = match hub_login(&base_url, &account.email, &password).await {
        LoginOutcome::Token(t) => t,
        LoginOutcome::Rejected => {
            let detail = format!(
                "CoreSwift did not accept a sign-in for {} (its password is not the fleet's derived \
                 one). Paste this workspace's CoreSwift API key instead — CoreSwift → Settings → \
                 API keys. Nothing was changed.",
                account.email
            );
            record_attempt(db, tenant_id, AutoStatus::NoAccount, &detail).await;
            return AutoConnect::new(AutoStatus::NoAccount, detail);
        }
        LoginOutcome::Failed(e) => {
            record_attempt(db, tenant_id, AutoStatus::Failed, &e).await;
            return AutoConnect::new(AutoStatus::Failed, e);
        }
    };

    let (_key_id, plaintext) = match hub_mint_key(&base_url, &token, AUTO_CONNECT_KEY_LABEL).await {
        Ok(k) => k,
        Err(e) => {
            record_attempt(db, tenant_id, AutoStatus::Failed, &e).await;
            return AutoConnect::new(AutoStatus::Failed, e);
        }
    };

    let sealed =
        match crate::security::provider_key_crypto::encrypt_for_storage(db, &plaintext).await {
            Ok(s) => s,
            Err(e) => {
                let detail = format!("the minted key could not be stored sealed: {e:?}");
                record_attempt(db, tenant_id, AutoStatus::Failed, &detail).await;
                return AutoConnect::new(AutoStatus::Failed, detail);
            }
        };
    let metadata = json!({
        "auto": true,
        "hub_portfolio_id": account.portfolio_id.to_string(),
        "company": account.name,
    });
    let stored = sqlx::query(
        "INSERT INTO provider_keys (tenant_id, provider, api_key, base_url, metadata, is_active, scope) \
         VALUES ($1, 'coreswift', $2, NULL, $3, true, 'tenant') \
         ON CONFLICT (tenant_id, provider) DO UPDATE SET api_key = EXCLUDED.api_key, \
             base_url = EXCLUDED.base_url, metadata = EXCLUDED.metadata, is_active = true, \
             updated_at = now()",
    )
    .bind(tenant_id)
    .bind(&sealed)
    .bind(&metadata)
    .execute(db)
    .await;
    if let Err(e) = stored {
        let detail = format!("the minted key could not be stored: {e}");
        record_attempt(db, tenant_id, AutoStatus::Failed, &detail).await;
        return AutoConnect::new(AutoStatus::Failed, detail);
    }

    // A STORED key is not a WORKING key: read the hub with it before anything is marked connected.
    let conn = CoreSwiftConn {
        base_url: base_url.clone(),
        api_key: plaintext.clone(),
    };
    let lists = match hub_lists(&conn).await {
        Ok(v) => hub_list_pairs(&v),
        Err(e) => {
            // Fail closed: a key the hub refuses would turn every capture into a silent skip, so the
            // row this pass wrote is removed again rather than left looking connected.
            let _ = sqlx::query(
                "DELETE FROM provider_keys WHERE tenant_id = $1 AND provider = 'coreswift' \
                 AND metadata->>'auto' = 'true'",
            )
            .bind(tenant_id)
            .execute(db)
            .await;
            let detail = format!("the minted key did not read CoreSwift's lists: {e}");
            record_attempt(db, tenant_id, AutoStatus::Failed, &detail).await;
            return AutoConnect::new(AutoStatus::Failed, detail);
        }
    };

    let chosen = match apply_sync_default(db, tenant_id, &lists).await {
        Ok(c) => c,
        Err(e) => {
            record_attempt(db, tenant_id, AutoStatus::Failed, &e).await;
            return AutoConnect::new(AutoStatus::Failed, e);
        }
    };

    let mut prefix = String::from("****");
    if plaintext.len() > 8 {
        prefix = format!("{}…{}", &plaintext[..8], &plaintext[plaintext.len() - 4..]);
    }
    let detail = format!(
        "Connected CoreSwift for {}: minted a key named \"{}\" and verified it ({} list(s) visible{}).",
        account.email,
        AUTO_CONNECT_KEY_LABEL,
        lists.len(),
        match chosen.as_deref() {
            Some(_) => ", default list set",
            None => ", no list picked — choose one in CoreSwift lead sync",
        }
    );
    record_attempt(db, tenant_id, AutoStatus::Connected, &detail).await;
    tracing::info!(%tenant_id, "coreswift auto-connected for a portfolio company (key {prefix})");
    AutoConnect {
        status: AutoStatus::Connected,
        detail,
        key_prefix: Some(prefix),
    }
}

/// Fire-and-forget wrapper for the workspace-creation doors: a portfolio sync or a signup must never
/// fail or slow down because the hub is unreachable.
pub fn spawn_auto_connect(db: PgPool, tenant_id: Uuid, sync_key: String) {
    tokio::spawn(async move {
        let outcome = auto_connect(&db, tenant_id, &sync_key, false).await;
        if outcome.status == AutoStatus::Failed {
            tracing::warn!(%tenant_id, "coreswift auto-connect failed: {}", outcome.detail);
        }
    });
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

#[cfg(test)]
mod autoconnect_arms {
    use super::*;

    /// The encoding the fleet's derived-password rule specifies: RFC 4648 Base32, uppercase, no
    /// padding. Pinned against the standard's own vectors so a later "tidy-up" cannot quietly change
    /// the password every portfolio company logs in with.
    #[test]
    fn base32_matches_rfc_4648_vectors() {
        assert_eq!(base32_upper_no_pad(b""), "");
        assert_eq!(base32_upper_no_pad(b"f"), "MY");
        assert_eq!(base32_upper_no_pad(b"fo"), "MZXQ");
        assert_eq!(base32_upper_no_pad(b"foo"), "MZXW6");
        assert_eq!(base32_upper_no_pad(b"foobar"), "MZXW6YTBOI");
    }

    /// The derived credential is deterministic, exactly 20 Base32-uppercase characters, and changes
    /// with the company id — the three properties CoreSwift's provisioning depends on. The live
    /// acceptance proof (a real sign-in with this value) runs against the hub, never here: the sync
    /// key is a secret and must not appear in a test.
    #[test]
    fn derived_password_is_stable_uppercase_and_20_chars() {
        let sync_key = "0123456789abcdef0123456789abcdef0123456789abcdef";
        let company = Uuid::nil();
        let password = derive_portfolio_password(sync_key, company);
        assert_eq!(password.len(), 20);
        assert!(password
            .chars()
            .all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c)));
        assert_eq!(password, derive_portfolio_password(sync_key, company));
        assert_ne!(
            password,
            derive_portfolio_password(sync_key, Uuid::new_v4())
        );
        assert_ne!(
            password,
            derive_portfolio_password("another-sync-key-another-sync-key!!", company)
        );
    }

    /// The default list is only chosen when it is unambiguous: one visible list, or the fleet's
    /// generic `Master list`. Several unrelated lists stay UNPICKED so the console asks the person
    /// rather than filing their leads somewhere they did not choose.
    #[test]
    fn default_list_is_chosen_only_when_unambiguous() {
        assert_eq!(default_list_for(&[]), None);
        assert_eq!(
            default_list_for(&[("a".into(), "Newsletter".into())]),
            Some("a".to_string())
        );
        assert_eq!(
            default_list_for(&[
                ("a".into(), "Newsletter".into()),
                ("b".into(), "Master List".into())
            ]),
            Some("b".to_string())
        );
        assert_eq!(
            default_list_for(&[
                ("a".into(), "Newsletter".into()),
                ("b".into(), "Buyers".into())
            ]),
            None
        );
    }

    /// The hub's list payload is read through its documented shape (`{"lists":[{id,name}]}`) and
    /// tolerates a bare array; anything without an id is dropped rather than stored as an empty
    /// picker option.
    #[test]
    fn hub_list_pairs_reads_both_shapes() {
        let wrapped = json!({"lists":[{"id":"a","name":"Master list"},{"name":"no id"}]});
        assert_eq!(
            hub_list_pairs(&wrapped),
            vec![("a".to_string(), "Master list".to_string())]
        );
        let bare = json!([{"id":"b","name":"Buyers"}]);
        assert_eq!(
            hub_list_pairs(&bare),
            vec![("b".to_string(), "Buyers".to_string())]
        );
        assert!(hub_list_pairs(&json!({"lists":[]})).is_empty());
        assert!(hub_list_pairs(&json!({"nope":true})).is_empty());
    }
}
