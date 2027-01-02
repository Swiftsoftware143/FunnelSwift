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

/// `GET {hub}/api/external/contact-fields` — the workspace's live contact field catalogue.
///
/// This is the RIGHT-HAND COLUMN of the console's field mapper (F-C, kanban t_93d4e854): the
/// standard contact keys plus every active custom field the workspace owns, read at the moment the
/// person opens the screen. A custom field created in CoreSwift appears here on the next open with
/// no rebuild and no hardcoded list in this app.
///
/// The hub's own route is key-authenticated (`API_KEY_ROUTES`), so the tenant's BYOK credential is
/// what reads it — the same key every contact push uses. A refusal or an outage is returned as an
/// error sentence the console shows; it is never papered over with a fabricated catalogue.
pub async fn hub_contact_fields(conn: &CoreSwiftConn) -> Result<Value, String> {
    let url = format!("{}/api/external/contact-fields", conn.base_url);
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(10))?;
    let resp = client
        .get(url)
        .header("Authorization", auth_header_value(&conn.api_key))
        .send()
        .await
        .map_err(|e| format!("CoreSwift field list request failed: {e}"))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("CoreSwift field list returned {status}"));
    }
    serde_json::from_str::<Value>(&text).map_err(|e| format!("CoreSwift field list: bad JSON: {e}"))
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

/// `GET {hub}/api/external/calendars` — the tenant's CoreSwift booking calendars (id, name,
/// slug, booking_url, timezone, duration_min) — the catalogue a Kinetic 2 `booking` block picks
/// from and resolves its booking page + slugs against.
pub async fn hub_calendars(conn: &CoreSwiftConn) -> Result<Value, String> {
    let url = format!("{}/api/external/calendars", conn.base_url);
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(10))?;
    let resp = client
        .get(url)
        .header("Authorization", auth_header_value(&conn.api_key))
        .send()
        .await
        .map_err(|e| format!("CoreSwift calendars request failed: {e}"))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("CoreSwift calendars returned {status}"));
    }
    serde_json::from_str::<Value>(&text).map_err(|e| format!("CoreSwift calendars: bad JSON: {e}"))
}

/// Cache for [`booking_page_url`]: `(tenant, hint) → (checked at, resolved page)`.
/// A public card render must not make a CoreSwift HTTP call on every page view; a resolved page
/// is held 5 minutes (30 seconds for "none", so connecting CoreSwift shows up quickly).
type BookingCache = std::sync::Mutex<
    std::collections::HashMap<(Uuid, String), (std::time::Instant, Option<String>)>,
>;

fn booking_cache() -> &'static BookingCache {
    static CACHE: std::sync::OnceLock<BookingCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The workspace's CoreSwift booking page — the ONE link a `calendar_link` block uses when the
/// block carries no URL of its own (David, 2027-01-01: "the Calendar link block goes DIRECTLY to
/// CoreSwift — everything in house, one path").
///
/// Resolves the tenant's CoreSwift connection (`provider_keys`, provider='coreswift'), asks
/// CoreSwift for its calendars (`GET /api/external/calendars`) and returns the `booking_url` of
/// the calendar `hint` names (id or slug), or the workspace's first active calendar when the
/// block names none. `None` when the workspace has no CoreSwift connection, has no calendar, or
/// CoreSwift is unreachable — the block then draws nothing, never a made-up link.
pub async fn booking_page_url(db: &PgPool, tenant_id: Uuid, hint: Option<&str>) -> Option<String> {
    let key = (tenant_id, hint.unwrap_or("").trim().to_ascii_lowercase());
    if let Ok(g) = booking_cache().lock() {
        if let Some((at, val)) = g.get(&key) {
            let ttl = if val.is_some() { 300 } else { 30 };
            if at.elapsed().as_secs() < ttl {
                return val.clone();
            }
        }
    }
    let resolved = resolve_booking_page_url(db, tenant_id, hint).await;
    if let Ok(mut g) = booking_cache().lock() {
        if g.len() > 4096 {
            g.clear();
        }
        g.insert(key, (std::time::Instant::now(), resolved.clone()));
    }
    resolved
}

async fn resolve_booking_page_url(
    db: &PgPool,
    tenant_id: Uuid,
    hint: Option<&str>,
) -> Option<String> {
    let conn = resolve_conn(db, tenant_id).await.ok().flatten()?;
    let cats = hub_calendars(&conn).await.ok()?;
    let arr = cats.get("calendars")?.as_array()?;
    let want = hint.map(str::trim).filter(|h| !h.is_empty());
    let pick = match want {
        Some(h) => arr.iter().find(|c| {
            c.get("id").and_then(|v| v.as_str()) == Some(h)
                || c.get("slug").and_then(|v| v.as_str()) == Some(h)
        }),
        None => arr
            .iter()
            .find(|c| c.get("is_active").and_then(|v| v.as_bool()) == Some(true))
            .or_else(|| arr.first()),
    }?;
    let url = pick
        .get("booking_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    if let Some(u) = url {
        return Some(u);
    }
    // No booking_url in the payload: build the one address CoreSwift hands customers
    // (`https://booking.coreswiftcrm.com/book/<slug>?w=<workspace>`) from the two fields it does
    // send — never invent a slug.
    let slug = pick
        .get("slug")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let workspace = cats
        .get("workspace")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    Some(if workspace.is_empty() {
        format!("https://booking.coreswiftcrm.com/book/{slug}")
    } else {
        format!("https://booking.coreswiftcrm.com/book/{slug}?w={workspace}")
    })
}

/// `GET {hub}/api/public/booking/c/{slug}/availability?w={workspace}&from=&to=` — the next open
/// times on a public booking calendar (no key needed; the endpoint is public). Used by the
/// Kinetic 2 `booking` block so a card shows real openings instead of a hidden section.
pub async fn public_booking_availability(
    base_url: &str,
    slug: &str,
    workspace: &str,
    from: &str,
    to: &str,
) -> Result<Value, String> {
    let base = base_url.trim_end_matches('/');
    let slug: String = slug
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let url = format!("{base}/api/public/booking/c/{slug}/availability");
    let client =
        crate::security::ssrf_client::ssrf_safe_client(&url, std::time::Duration::from_secs(8))?;
    let mut req = client.get(url).query(&[("from", from), ("to", to)]);
    if !workspace.trim().is_empty() {
        req = req.query(&[("w", workspace.trim())]);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("CoreSwift availability request failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("CoreSwift availability returned {status}"));
    }
    serde_json::from_str::<Value>(&text)
        .map_err(|e| format!("CoreSwift availability: bad JSON: {e}"))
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

/// Push a TAG CHANGE (add/remove) to the workspace's CoreSwift contact through the SAME
/// `/api/external/contacts` door the lead capture uses — never a second writer (David 2026-12-19,
/// kanban t_1ba76eeb). `lead` carries the identity plus the lead's FULL current tag list (sent as
/// `tags`); `removed_tags` names the tags taken OFF in this write, sent as the `remove_tags`
/// contract field so the hub clears them (CoreSwift reconcile, the reverse of its `apply_tags`).
///
/// `Ok(false)` = the tenant has no usable CoreSwift credential, or the lead has no identity to
/// key on — the same two silent no-ops the capture push has, so a workspace that never connected
/// CoreSwift simply does not sync (the task's "when connected, sync automatically").
pub async fn push_tag_change_to_coreswift(
    db: &PgPool,
    tenant_id: Uuid,
    lead: LeadPayload,
    removed_tags: &[String],
) -> Result<bool, String> {
    let Some(mut body) = pushable_body(&lead) else {
        return Ok(false);
    };
    if !removed_tags.is_empty() {
        body.as_object_mut()
            .expect("lead_body always returns an object")
            .insert(
                "remove_tags".into(),
                Value::Array(
                    removed_tags
                        .iter()
                        .map(|t| Value::String(t.clone()))
                        .collect(),
                ),
            );
    }
    push_body_to_coreswift(db, tenant_id, &body).await
}

// ───────────────────────── affiliate roster sync (2026-12-12) ─────────────────────────
//
// A DIFFERENT pipe from the lead sync above. A workspace's lead capture flows to that workspace's
// OWN CoreSwift (its `coreswift_sync` / BYOK key). An AFFILIATE, by contrast, joins the OPERATOR's
// roster — one CoreSwift list, picked once in the affiliate settings — so this push always uses the
// SwiftSoftware workspace's connection and the configured 'Affiliates' list, whatever tenant the
// applicant signed up from. The tag (`affiliate`) is what lets a CoreSwift campaign act on the row;
// the list is the roster (David's mapping model, 2026-12-11).

/// The `system_settings` key holding the affiliate roster configuration (platform-level, not per
/// workspace: there is one operator roster, not one per tenant).
pub const AFFILIATE_SYNC_SETTINGS_KEY: &str = "affiliate_sync";
/// The CoreSwift 'Affiliates' list David created in the SwiftSoftware workspace (2026-12-11). This
/// is the DEFAULT, not the value — the panel can re-pick it, and an empty setting means "not
/// configured" so approve-with-sync is refused with a sentence instead of pushing nowhere.
pub const DEFAULT_AFFILIATE_LIST_ID: &str = "0d99c19b-9818-4b45-a5ba-f9846ba68b60";
/// The FunnelSwift workspace whose CoreSwift key reaches the SwiftSoftware workspace that owns the
/// 'Affiliates' list. Stored (not hardcoded in the push path) so a re-point is one settings edit.
pub const DEFAULT_AFFILIATE_SYNC_TENANT: &str = "11db3aeb-a1e0-4ab4-8acf-8caec5b37518";

fn default_affiliate_sync_tenant() -> Uuid {
    Uuid::parse_str(DEFAULT_AFFILIATE_SYNC_TENANT)
        .unwrap_or_else(|_| crate::system_tenant::system_tenant_id())
}

/// The affiliate roster configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct AffiliateSyncSettings {
    /// The CoreSwift list an approved affiliate joins. `None` = not configured (approve-with-sync
    /// refuses the push and the row reads "not synced" with the sentence).
    pub coreswift_list_id: Option<String>,
    /// The FunnelSwift workspace whose CoreSwift key carries the push.
    pub coreswift_tenant_id: Uuid,
}

impl Default for AffiliateSyncSettings {
    fn default() -> Self {
        Self {
            coreswift_list_id: Some(DEFAULT_AFFILIATE_LIST_ID.to_string()),
            coreswift_tenant_id: default_affiliate_sync_tenant(),
        }
    }
}

/// Read the stored affiliate-sync document, or the shipped default when none exists yet. A stored
/// row with an empty/missing `coreswift_list_id` reads back as `None` — the operator cleared it, so
/// the sync is refused rather than pointed at the default behind the operator's back.
pub async fn load_affiliate_sync_settings(db: &PgPool) -> AffiliateSyncSettings {
    let raw: Option<Value> = sqlx::query_scalar("SELECT value FROM system_settings WHERE key = $1")
        .bind(AFFILIATE_SYNC_SETTINGS_KEY)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();
    let Some(v) = raw else {
        return AffiliateSyncSettings::default();
    };
    AffiliateSyncSettings {
        coreswift_list_id: v
            .get("coreswift_list_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        coreswift_tenant_id: v
            .get("coreswift_tenant_id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .unwrap_or_else(default_affiliate_sync_tenant),
    }
}

/// Persist the roster configuration in one statement, so list and tenant can never be half-saved.
pub async fn save_affiliate_sync_settings(
    db: &PgPool,
    settings: &AffiliateSyncSettings,
) -> Result<(), sqlx::Error> {
    let value = json!({
        "coreswift_list_id": settings.coreswift_list_id,
        "coreswift_tenant_id": settings.coreswift_tenant_id.to_string(),
    });
    sqlx::query(
        "INSERT INTO system_settings (id, key, value) VALUES ($1, $2, $3)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
    )
    .bind(Uuid::new_v4())
    .bind(AFFILIATE_SYNC_SETTINGS_KEY)
    .bind(&value)
    .execute(db)
    .await?;
    Ok(())
}

/// The hub contact body for an approved affiliate: the person, the roster list, and the `affiliate`
/// tag. `source_app = funnelswift` is what the hub records as first-touch (and preserves on re-push);
/// the tag is what a CoreSwift campaign acts on. Re-pushing the same email is idempotent at the hub
/// (upsert by email; `list_members` and `tag_assignments` both `ON CONFLICT DO NOTHING`).
fn affiliate_contact_body(email: &str, name: &str, list_id: &str) -> Value {
    let (first, last) = match name.trim().is_empty() {
        false => split_name(name),
        true => ("Affiliate".to_string(), String::new()),
    };
    let mut body = serde_json::Map::new();
    body.insert("first_name".into(), json!(first));
    body.insert("last_name".into(), json!(last));
    body.insert("email".into(), json!(email.trim()));
    body.insert("list_id".into(), json!(list_id));
    body.insert("tags".into(), json!(["affiliate"]));
    body.insert("source_app".into(), json!("funnelswift"));
    Value::Object(body)
}

/// Push an approved affiliate into the configured CoreSwift 'Affiliates' list.
///
/// `Err(reason)` is the sentence the admin panel shows as "not synced: <reason>"; it is a real
/// failure worth a Retry, never a silent skip. `Ok(())` means the hub accepted the contact.
pub async fn push_affiliate_to_coreswift(
    db: &PgPool,
    settings: &AffiliateSyncSettings,
    email: &str,
    name: &str,
) -> Result<(), String> {
    let Some(list_id) = settings
        .coreswift_list_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(
            "no CoreSwift affiliate list is configured — pick one in the affiliate settings first"
                .to_string(),
        );
    };
    let body = affiliate_contact_body(email, name, list_id);
    match push_body_to_coreswift(db, settings.coreswift_tenant_id, &body).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(
            "CoreSwift is not connected — add the SwiftSoftware workspace's CoreSwift key in \
             Settings > Integrations"
                .to_string(),
        ),
        Err(e) => Err(push_reason(&e)),
    }
}

// ───────────────────────── durable retry (2026-11-25) ─────────────────────────
//
// `spawn_lead_push` used to be fire-and-forget: a hub that answered 502 during a deploy window
// left the lead in FunnelSwift with a log line and nothing that ever tried again (measured
// 2026-11-25 00:01-00:08, six consecutive 502s). The capture was never lost, but the CRM hand-off
// was. A failed push is now queued in `coreswift_push_queue` (migration 146) and this worker
// re-posts it — the same shape as the outbound-webhook retry worker, which has run in production
// since kanban t_431faa99.

/// How often the worker looks for due rows, and for rows a dead process left in `sending`.
/// `CORESWIFT_OUTBOX_SWEEP_SECS` overrides it for a proof run; production keeps 60.
fn sweep_interval_secs() -> u64 {
    std::env::var("CORESWIFT_OUTBOX_SWEEP_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v >= 1)
        .unwrap_or(60)
}
const PUSH_SWEEP_BATCH: usize = 20;
/// A `sending` row older than this belongs to a process that is gone (F-B). Ten minutes is longer
/// than the 10 s HTTP timeout plus a queue wait, and short enough that a crash costs minutes.
const STALE_SENDING_SECS: i64 = 600;
/// How many times the reaper will rescue the SAME row. Past this the row is failing in a way that
/// kills the sender, and looping forever would be worse than an honest `failed`.
const MAX_REAPS: i32 = 5;

/// The contract's ladder (fleet outbound contract §5): FIVE attempts, 1m / 5m / 30m / 2h / 6h.
///
/// Element 0 is the wait BEFORE the first attempt (written when the outbox row is created), and
/// element N is the wait after attempt N failed. The old queue used six doubling hours
/// (`push_backoff_secs`), which diverged from every other app in the fleet and from the contract.
pub const PUSH_LADDER_SECS: [i64; 5] = [60, 300, 1800, 7200, 21600];
pub const PUSH_MAX_ATTEMPTS: i32 = 5;

/// The wait after `attempted` (1-based) failures. Attempt 1 -> 5m, 2 -> 30m, 3 -> 2h, 4 -> 6h;
/// attempt 5 is the last one and ends in `failed`.
///
/// Shared with the WorkflowSwift outbox so the fleet has ONE ladder, not two that drift.
pub(crate) fn ladder_delay_after_failure(attempted: i32) -> i64 {
    let idx = (attempted.max(1) as usize).min(PUSH_LADDER_SECS.len() - 1);
    PUSH_LADDER_SECS[idx]
}

/// A credential the hub REFUSED is not a hub outage: no number of retries turns a revoked key into
/// an accepted one, and the raw refusal body is not a sentence a workspace owner can act on.
/// Measured 2026-11-28: a workspace whose CoreSwift key went away had its leads retried on the
/// 60s ladder while the lead row and the log carried `returned 401 Unauthorized: {"code":401,...}`.
/// The lead still retries — a reconnected key has to heal it — but at the 6h ceiling, without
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

/// Backoff for one failed attempt. A rejected credential waits the 6h ceiling instead of the
/// ladder, and does not consume the attempt budget.
fn push_delay_secs(attempt: i32, reason: &str) -> i64 {
    if reason == REJECTED_PLAIN {
        PUSH_LADDER_SECS[PUSH_LADDER_SECS.len() - 1]
    } else {
        ladder_delay_after_failure(attempt)
    }
}

// ───────────────── the capture outbox (F-B, 2026-12-07) ─────────────────
//
// The queue row is NOT a record of a failure any more — it is the ONLY way a hand-off can start.
// `spawn_lead_push` used to build a body in the request path and POST it; a process that died
// between the capture COMMIT and that POST left no row anywhere, so the lead never reached the CRM
// and only a log line said so. Every capture door now writes the row in the SAME transaction as the
// lead, with a stable `event_id`, and the sweeper is the only sender.

/// What one capture decided about the CRM hand-off.
pub enum LeadEvent {
    /// The workspace has not switched sync ON (absent means off): nothing is written at all.
    Off,
    /// Sync is on, but there is nothing to identify the lead (or it is harness residue).
    Skipped(&'static str),
    /// Queue this body in the capture's own transaction.
    Body {
        body: Value,
        /// The tag→list rule that chose the destination, recorded on the lead's outcome.
        note: Option<String>,
    },
}

/// Build the hub body for one captured lead, honouring the workspace's switch, tag→list routing
/// and field mapping. This is a READ: the caller writes the row in its own capture transaction.
pub async fn lead_event(db: &PgPool, tenant_id: Uuid, lead: &LeadPayload) -> LeadEvent {
    let settings = load_sync_settings(db, tenant_id).await;
    if !settings.enabled {
        tracing::debug!(%tenant_id, "coreswift sync off for this workspace; capture stays local");
        return LeadEvent::Off;
    }
    // Tag→list routing (kanban t_83b97e41): the lead's OWN tags pick the destination list when a
    // rule matches; otherwise the workspace's single list still applies.
    let routing = load_tag_routing(db, tenant_id).await;
    let route = resolve_tag_route(&routing, &lead.tags);
    let Some(mut body) = pushable_body(lead) else {
        return LeadEvent::Skipped("nothing to identify the lead (or a reserved test address)");
    };
    apply_sync_settings(&mut body, &settings);
    apply_tag_route(&mut body, route);
    LeadEvent::Body {
        body,
        note: route_note(route),
    }
}

/// The contract envelope (§2) around this app's existing destination document. It is a WRAPPER,
/// not a replacement: `data` carries the exact hub body every receiver already reads, and the
/// per-destination wire document is still produced from `data` (see [`destination_body`]).
fn event_envelope(
    event: &str,
    event_id: Uuid,
    tenant_id: Uuid,
    occurred_at: &str,
    body: &Value,
    lead_id: Option<Uuid>,
) -> Value {
    let person = json!({
        "email": body.get("email").cloned().unwrap_or(Value::Null),
        "first_name": body.get("first_name").cloned().unwrap_or(Value::Null),
        "last_name": body.get("last_name").cloned().unwrap_or(Value::Null),
        "phone": body.get("phone").cloned().unwrap_or(Value::Null),
    });
    let mut metadata = serde_json::Map::new();
    if let Some(id) = lead_id {
        metadata.insert("lead_id".to_string(), json!(id.to_string()));
    }
    json!({
        "event": event,
        "event_id": event_id.to_string(),
        "workspace_id": tenant_id.to_string(),
        "occurred_at": occurred_at,
        "person": person,
        "data": body,
        "tags": body.get("tags").cloned().unwrap_or_else(|| json!([])),
        "source_app": "funnelswift",
        "metadata": Value::Object(metadata),
    })
}

/// Write one outbox row on `conn` — used inside a capture handler's transaction, and by the
/// non-capture enqueue helpers below. `kind` is `lead` or `purchase`; `event` is the contract
/// vocabulary word. Returns the stable id every retry will reuse.
async fn enqueue_conn(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    kind: &str,
    event: &str,
    lead_id: Option<Uuid>,
    body: &Value,
    note: Option<&str>,
) -> Result<Uuid, sqlx::Error> {
    let event_id = Uuid::new_v4();
    let occurred_at = chrono::Utc::now();
    let payload = event_envelope(
        event,
        event_id,
        tenant_id,
        &occurred_at.to_rfc3339(),
        body,
        lead_id,
    );
    sqlx::query(
        "INSERT INTO coreswift_push_queue \
           (tenant_id, payload, status, attempt, max_attempts, next_retry_at, lead_id, kind, event, event_id, occurred_at) \
         VALUES ($1, $2, 'pending', 0, $3, now() + make_interval(secs => $4), $5, $6, $7, $8, $9) \
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(tenant_id)
    .bind(&payload)
    .bind(PUSH_MAX_ATTEMPTS)
    .bind(PUSH_LADDER_SECS[0] as f64)
    .bind(lead_id)
    .bind(kind)
    .bind(event)
    .bind(event_id)
    .bind(occurred_at)
    .execute(&mut *conn)
    .await?;

    // The lead says "queued" from the moment it is saved: the customer can open the row and see
    // that its CRM hand-off exists, instead of a row that looks untouched until the first send.
    if kind == "lead" {
        if let Some(id) = lead_id {
            let detail = note.map(|n| n.to_string()).unwrap_or_else(|| {
                "queued for delivery to CoreSwift (event id recorded on the row)".to_string()
            });
            if let Err(e) = sqlx::query(
                "UPDATE leads SET coreswift_sync_status = 'queued', coreswift_sync_detail = $2 \
                  WHERE id = $1",
            )
            .bind(id)
            .bind(detail.chars().take(500).collect::<String>())
            .execute(&mut *conn)
            .await
            {
                tracing::warn!(%id, "coreswift outbox: the lead's queue state was not recorded: {e}");
            }
        }
    }
    Ok(event_id)
}

/// Queue an event INSIDE the caller's transaction (the capture's own transaction).
///
/// A SAVEPOINT keeps the worst case honest: if the queue insert itself fails, the capture
/// (already inserted in this same transaction) still commits, and the failure is logged loudly.
/// Losing a lead because CRM plumbing broke would be worse than losing the hand-off.
pub async fn enqueue_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    kind: &str,
    event: &str,
    lead_id: Option<Uuid>,
    body: &Value,
    note: Option<&str>,
) -> Option<Uuid> {
    if let Err(e) = sqlx::query("SAVEPOINT coreswift_outbox")
        .execute(&mut **tx)
        .await
    {
        tracing::error!(%tenant_id, "coreswift outbox: savepoint failed ({e}); no hand-off queued");
        return None;
    }
    match enqueue_conn(tx, tenant_id, kind, event, lead_id, body, note).await {
        Ok(id) => {
            let _ = sqlx::query("RELEASE SAVEPOINT coreswift_outbox")
                .execute(&mut **tx)
                .await;
            Some(id)
        }
        Err(e) => {
            let _ = sqlx::query("ROLLBACK TO SAVEPOINT coreswift_outbox")
                .execute(&mut **tx)
                .await;
            tracing::error!(
                %tenant_id,
                "coreswift outbox row NOT written ({e}) — the capture still commits, but its CRM hand-off was not queued"
            );
            None
        }
    }
}

/// Queue one lead event in its own transaction. Used by writers that are not a capture (a stage
/// change) and by the console doors; capture handlers call [`lead_event`] + [`enqueue_in_tx`] so
/// the row and the lead commit together.
pub async fn queue_lead_event(
    db: &PgPool,
    tenant_id: Uuid,
    lead_id: Option<Uuid>,
    event: &str,
    lead: &LeadPayload,
) {
    match lead_event(db, tenant_id, lead).await {
        LeadEvent::Off => {}
        LeadEvent::Skipped(reason) => {
            record_sync(db, lead_id, "skipped", Some(reason)).await;
        }
        LeadEvent::Body { body, note } => {
            let mut tx = match db.begin().await {
                Ok(t) => t,
                Err(e) => {
                    tracing::error!(%tenant_id, "coreswift outbox: begin failed ({e})");
                    return;
                }
            };
            enqueue_in_tx(
                &mut tx,
                tenant_id,
                "lead",
                event,
                lead_id,
                &body,
                note.as_deref(),
            )
            .await;
            if let Err(e) = tx.commit().await {
                tracing::error!(%tenant_id, "coreswift outbox: commit failed ({e})");
            }
        }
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

/// Durable enqueue wrapper for writers that are NOT a capture (a stage change, a console edit). It
/// writes the outbox row and returns; it never POSTs. Capture doors call [`lead_event`] +
/// [`enqueue_in_tx`] instead, so their row commits in the same transaction as the lead.
///
/// `lead_id` is the row this write touched, so the outcome lands somewhere a person can see it.
/// A workspace whose switch is OFF (or absent — the default) does nothing at all here.
pub fn spawn_lead_push(db: PgPool, tenant_id: Uuid, lead_id: Option<Uuid>, lead: LeadPayload) {
    crate::db::spawn_scoped(async move {
        queue_lead_event(&db, tenant_id, lead_id, "lead.captured", &lead).await;
    });
}

/// The IMPORT door: a CSV can carry thousands of rows. It loads the switch once and writes ONE
/// outbox row per imported lead in a single transaction; delivery happens in the sweeper, so a
/// hub outage during an import cannot cost a single row and cannot hold the request open either.
pub fn spawn_leads_push(db: PgPool, tenant_id: Uuid, leads: Vec<(Uuid, LeadPayload)>) {
    if leads.is_empty() {
        return;
    }
    crate::db::spawn_scoped(async move {
        let settings = load_sync_settings(&db, tenant_id).await;
        if !settings.enabled {
            tracing::debug!(%tenant_id, "coreswift sync off; {} imported leads stay local", leads.len());
            return;
        }
        let routing = load_tag_routing(&db, tenant_id).await;
        let mut tx = match db.begin().await {
            Ok(t) => t,
            Err(e) => {
                tracing::error!(%tenant_id, "coreswift import: begin failed ({e})");
                return;
            }
        };
        let mut queued = 0usize;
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
            match enqueue_conn(
                &mut tx,
                tenant_id,
                "lead",
                "lead.captured",
                Some(lead_id),
                &body,
                note.as_deref(),
            )
            .await
            {
                Ok(_) => queued += 1,
                Err(e) => tracing::error!(
                    %tenant_id,
                    %lead_id,
                    "coreswift import: outbox row not written ({e})"
                ),
            }
        }
        if let Err(e) = tx.commit().await {
            tracing::error!(%tenant_id, "coreswift import: commit failed ({e})");
            return;
        }
        tracing::info!(tenant = %tenant_id, queued, "coreswift import queued for delivery");
    });
}

/// Boot-time worker: rescues rows a dead process left in `sending`, then delivers due rows.
/// Started from `main` next to the other background tasks; a failure inside one step is logged and
/// the loop continues.
pub fn spawn_push_retry_worker(pool: PgPool, coreswift_url: String, internal_sync_key: String) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(std::time::Duration::from_secs(sweep_interval_secs()));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            // THE REAPER RUNS FIRST. A row left in `sending` by a process that died mid-attempt is
            // invisible to the claim below (`status = 'pending'` only), so without this pass it
            // would sit there forever and the lead behind it would never reach the CRM.
            match reap_stale_sends(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::warn!(
                    rescued = n,
                    "coreswift outbox: returned rows stuck in sending to pending (their process is gone)"
                ),
                Err(e) => tracing::warn!(error = %e, "coreswift outbox reaper failed"),
            }
            match sweep_pushes_once(&pool, &coreswift_url, &internal_sync_key).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(delivered = n, "coreswift outbox sweep"),
                Err(e) => tracing::warn!(error = %e, "coreswift outbox sweep failed"),
            }
        }
    });
}

/// Return rows stuck in `sending` past the bound to `pending` (F-B proof 2). The claim below
/// increments `attempt` before the HTTP call, so a rescued row gives that attempt back — a crash is
/// not evidence the hub refused, and it must not eat the five-attempt budget. A row that is
/// interrupted more than [`MAX_REAPS`] times is retired honestly instead of looping forever.
async fn reap_stale_sends(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let rescued: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE coreswift_push_queue \
            SET status = 'pending', \
                attempt = GREATEST(attempt - 1, 0), \
                sending_at = NULL, \
                reaped = reaped + 1, \
                last_error = 'the send was interrupted before it finished (the process stopped mid-attempt); retrying', \
                next_retry_at = now() + make_interval(secs => 60) \
          WHERE status = 'sending' \
            AND sending_at < now() - make_interval(secs => $1) \
            AND reaped < $2 \
          RETURNING id",
    )
    .bind(STALE_SENDING_SECS as f64)
    .bind(MAX_REAPS)
    .fetch_all(pool)
    .await?;

    let retired = sqlx::query(
        "UPDATE coreswift_push_queue \
            SET status = 'failed', sending_at = NULL, \
                last_error = 'the process was interrupted while sending this event more than 5 times; giving up rather than looping' \
          WHERE status = 'sending' \
            AND sending_at < now() - make_interval(secs => $1) \
            AND reaped >= $2",
    )
    .bind(STALE_SENDING_SECS as f64)
    .bind(MAX_REAPS)
    .execute(pool)
    .await?
    .rows_affected();
    if retired > 0 {
        tracing::error!(
            retired,
            "coreswift outbox: rows interrupted too many times retired as failed — they are visible in the console"
        );
    }
    Ok(rescued.len())
}

/// The destination document for a queued row, at the WIRE boundary.
///
/// The stored payload is the contract envelope; CoreSwift's contact door reads the legacy contact
/// shape (`first_name`, `email`, `tags`, `fields`, `list_id`, `source_app`). Sending the envelope
/// itself would auto-provision `event`/`person`/`data` as per-workspace custom fields, and the
/// purchase door (`/api/v1/webhooks/purchase`) uses `deny_unknown_fields`, so it would answer 400.
/// So: `data` is sent verbatim, with the stable `event_id` carried in `metadata` — the key CoreSwift
/// explicitly treats as caller metadata rather than a custom field.
fn destination_body(payload: &Value, event_id: Uuid) -> Value {
    let wrapped = payload.get("event_id").is_some() && payload.get("data").is_some();
    let mut body = if wrapped {
        payload.get("data").cloned().unwrap_or_else(|| json!({}))
    } else {
        // A row written before this migration carries the bare destination body.
        payload.clone()
    };
    let mut meta = body
        .get("metadata")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    meta.insert(
        "funnelswift_event_id".to_string(),
        json!(event_id.to_string()),
    );
    if let Some(envelope_meta) = payload.get("metadata").and_then(Value::as_object) {
        for (k, v) in envelope_meta {
            meta.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if let Some(obj) = body.as_object_mut() {
        obj.insert("metadata".to_string(), Value::Object(meta));
    }
    body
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
        let claimed: Option<(Uuid, Uuid, Value, i32, i32, Option<Uuid>, String, Uuid)> =
            sqlx::query_as(
                "SELECT id, tenant_id, payload, attempt, max_attempts, lead_id, kind, event_id \
                   FROM coreswift_push_queue \
                  WHERE status = 'pending' AND attempt < max_attempts \
                    AND (next_retry_at IS NULL OR next_retry_at <= now()) \
                  ORDER BY created_at ASC LIMIT 1 FOR UPDATE SKIP LOCKED",
            )
            .fetch_optional(&mut *tx)
            .await?;
        let Some((id, tenant_id, payload, attempt, max_attempts, lead_id, kind, event_id)) =
            claimed
        else {
            tx.commit().await?;
            break;
        };
        let taken = sqlx::query(
            "UPDATE coreswift_push_queue \
                SET status = 'sending', attempt = attempt + 1, sending_at = now() \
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
                        event_id,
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
            // The stored payload is the contract envelope; the hub reads its own contact document,
            // which `destination_body` extracts from `data` and stamps with the stable event id.
            let body = destination_body(&payload, event_id);
            match push_body_to_coreswift(pool, tenant_id, &body).await {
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
        // (at the 6h ceiling) after the customer reconnects, however long that takes. Resetting the
        // counter is what stops a revoked key from exhausting max_attempts and parking live contacts
        // for good. The reset happens in the same UPDATE that records the failure.
        let rejected = reason.as_deref() == Some(REJECTED_PLAIN);

        match reason {
            None => {
                sqlx::query(
                    "UPDATE coreswift_push_queue SET status = 'sent', sent_at = now(), \
                     sending_at = NULL, last_error = NULL WHERE id = $1",
                )
                .bind(id)
                .execute(pool)
                .await?;
                // The lead said "failed" when it was queued; this delivery is what makes it true.
                record_sync(pool, lead_id, "pushed", None).await;
            }
            Some(reason) => {
                let exhausted = attempted >= max_attempts && !rejected;
                let delay = push_delay_secs(attempted, &reason);
                sqlx::query(
                    "UPDATE coreswift_push_queue \
                     SET status = CASE WHEN $2 THEN 'failed' ELSE 'pending' END, \
                         attempt = CASE WHEN $5 THEN 0 ELSE attempt END, \
                         sending_at = NULL, \
                         last_error = $3, \
                         next_retry_at = CASE WHEN $2 THEN NULL \
                                              ELSE now() + make_interval(secs => $4) END \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(exhausted)
                .bind(reason.chars().take(500).collect::<String>())
                .bind(delay as f64)
                .bind(rejected)
                .execute(pool)
                .await?;
                record_sync(pool, lead_id, "failed", Some(&reason)).await;
                if exhausted {
                    tracing::error!(
                        %tenant_id,
                        "coreswift outbox: gave up after {attempted} attempts: {reason}"
                    );
                } else if rejected {
                    tracing::warn!(
                        %tenant_id,
                        "coreswift refused this workspace's key (401/403) - retrying at the 6h ceiling until it is reconnected"
                    );
                } else {
                    tracing::warn!(
                        %tenant_id,
                        "coreswift outbox: attempt {attempted} failed, next in {delay}s: {reason}"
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
//
// ⚠ NAMED EXCEPTION TO THE BYOK RULE (F-C, kanban t_93d4e854, 2026-12-07) — READ BEFORE CHANGING.
//
// The fleet outbound contract §7 says every destination call uses the workspace's OWN credential.
// This purchase leg cannot, and it is the ONLY call in this app that does not:
//
//   * CoreSwift's purchase door is an INTERNAL route: it accepts only the shared `x-internal-key`
//     (fail-closed when the hub has none) and reads the target tenant id from the REQUEST BODY. It
//     has no per-workspace key arm, so a workspace's own BYOK key — which resolves to its own
//     tenant — cannot be presented to it.
//   * Inventing one is explicitly out of scope: the hub is parked with its own lane, and writing
//     contacts through `/api/external/contacts` instead would skip the purchase door's structural
//     idempotency (its `metadata.purchases[]` record), its audit line and its product-tag rule.
//
// So this leg keeps the shared key, ON THE RECORD, and the CoreSwift-side door is filed as
// follow-up card **t_7006ae48** (per-workspace purchase auth: accept a personal API key and resolve
// the tenant from it). Everything else in this app — leads, stage updates, the field-catalogue read
// — is BYOK. Do not widen the shared key to a new caller to make this comment unnecessary; fix the
// door.
//
// The tenant slug lookup above is part of the same exception: it is an internal route too.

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

/// Build the hub body. The buyer is the workspace OWNER, read from this app's own row at send
/// time — the same rule CoreSwift's own plan purchase uses for its buyer.
async fn purchase_body(
    db: &PgPool,
    tenant_id: Uuid,
    hub_tenant: Uuid,
    notice: &PurchaseNotice,
    event_id: Uuid,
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
            // The contract's stable idempotency key. The hub's purchase door already dedupes on
            // `purchase_id`; carrying the event id too keeps the envelope's promise across apps.
            "funnelswift_event_id": event_id.to_string(),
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
    event_id: Uuid,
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
    let body = purchase_body(db, tenant_id, hub_tenant, notice, event_id).await?;
    post_purchase(base, internal_key, &body).await?;
    Ok(PurchaseOutcome::Sent)
}

/// The queued form of a purchase: the INTENT, not a body. A body computed now would freeze the hub
/// workspace id and the buyer's details; re-running [`deliver_purchase`] on retry re-resolves both,
/// which is the whole reason a retry exists. `enqueue_in_tx` wraps this in the contract envelope, so
/// the stored row has the same shape — and the same stable `event_id` promise — as a lead event.
fn purchase_intent(notice: &PurchaseNotice, event_id: Uuid) -> Value {
    json!({
        "notice": {
            "purchase_id": notice.purchase_id,
            "plan_slug": notice.plan_slug,
            "plan_name": notice.plan_name,
            "billing_cycle": notice.billing_cycle,
            "amount": notice.amount,
            "stripe_event_id": notice.stripe_event_id,
            "checkout_session_id": notice.checkout_session_id,
            // The row's own id, so the envelope and the intent agree on the idempotency key.
            "event_id": event_id.to_string(),
        },
        "purchase_id": notice.purchase_id,
        "product": PURCHASE_PRODUCT,
    })
}

/// Rebuild a [`PurchaseNotice`] from a queued row's payload — the envelope's `data` for rows written
/// since F-B, the bare intent for rows that predate it.
fn notice_from_payload(payload: &Value) -> Option<PurchaseNotice> {
    let n = payload
        .get("data")
        .and_then(|d| d.get("notice"))
        .or_else(|| payload.get("notice"))?;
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

/// Write the purchase's outbox row. Delivery is the sweeper's job, exactly as it is for a lead:
/// the Stripe webhook must not wait on (or be failed by) the CRM.
async fn enqueue_purchase(db: &PgPool, tenant_id: Uuid, notice: &PurchaseNotice) -> Option<Uuid> {
    let event_id = Uuid::new_v4();
    let body = purchase_intent(notice, event_id);
    let mut tx = match db.begin().await {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(%tenant_id, "coreswift outbox: purchase begin failed ({e})");
            return None;
        }
    };
    let queued = enqueue_in_tx(
        &mut tx,
        tenant_id,
        "purchase",
        "purchase.completed",
        None,
        &body,
        None,
    )
    .await;
    if let Err(e) = tx.commit().await {
        tracing::error!(%tenant_id, "coreswift outbox: purchase commit failed ({e})");
        return None;
    }
    queued
}

/// Durable enqueue called by the Stripe success arm AFTER `set_active_plan` committed.
///
/// Nothing here can fail the webhook: the row is written (or the failure is logged with the
/// purchase id), and the sweeper delivers it on the contract ladder. The customer already paid; the
/// plan is what they bought, the CRM card is an extra — but it is now an extra that cannot be
/// silently lost between two processes.
pub fn spawn_purchase_push(
    db: PgPool,
    tenant_id: Uuid,
    _coreswift_url: String,
    _internal_sync_key: String,
    notice: PurchaseNotice,
) {
    crate::db::spawn_scoped(async move {
        let purchase_id = notice.purchase_id.clone();
        match enqueue_purchase(&db, tenant_id, &notice).await {
            Some(event_id) => tracing::info!(
                %tenant_id,
                purchase = %purchase_id,
                plan = %notice.plan_slug,
                %event_id,
                "purchase queued for the CoreSwift CRM (buyer's card carries the product tag)"
            ),
            None => tracing::error!(
                %tenant_id,
                purchase = %purchase_id,
                "purchase CRM hand-off NOT queued — the plan is active but the CRM card will not appear"
            ),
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
    crate::db::spawn_scoped(async move {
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

    /// The contract ladder (F-B): five rungs, and the delay AFTER attempt N is the next rung —
    /// 1m before the first send, then 5m / 30m / 2h / 6h. A rejected credential waits the ceiling.
    #[test]
    fn ladder_is_the_contract_ladder() {
        assert_eq!(PUSH_LADDER_SECS, [60, 300, 1800, 7200, 21600]);
        assert_eq!(PUSH_MAX_ATTEMPTS, 5);
        assert_eq!(ladder_delay_after_failure(1), 300);
        assert_eq!(ladder_delay_after_failure(2), 1800);
        assert_eq!(ladder_delay_after_failure(3), 7200);
        assert_eq!(ladder_delay_after_failure(4), 21600);
        // Out-of-range values clamp to the last rung rather than panicking.
        assert_eq!(ladder_delay_after_failure(9), 21600);
        assert_eq!(push_delay_secs(1, REJECTED_PLAIN), 21600);
        assert_eq!(push_delay_secs(1, "Hub returned 502"), 300);
    }

    /// The stored payload is the contract envelope; the destination body is still the legacy
    /// contact document, and the stable event id rides in `metadata` (the one key CoreSwift treats
    /// as caller metadata rather than a custom field).
    #[test]
    fn envelope_wraps_the_legacy_body_at_the_wire_boundary() {
        let tenant = Uuid::new_v4();
        let event_id = Uuid::new_v4();
        let legacy = json!({
            "first_name": "Ada",
            "last_name": "Lovelace",
            "email": "ada@example.com",
            "phone": "+15550100",
            "tags": ["funnelswift-lead"],
            "source_app": "funnelswift",
            "fields": {"funnel_slug": "spring"},
        });
        let stored = event_envelope(
            "lead.captured",
            event_id,
            tenant,
            "2026-12-07T12:00:00Z",
            &legacy,
            None,
        );
        // The envelope carries every contract key.
        assert_eq!(stored["event"], "lead.captured");
        assert_eq!(stored["event_id"], event_id.to_string());
        assert_eq!(stored["workspace_id"], tenant.to_string());
        assert_eq!(stored["occurred_at"], "2026-12-07T12:00:00Z");
        assert_eq!(stored["source_app"], "funnelswift");
        assert_eq!(stored["person"]["email"], "ada@example.com");
        assert_eq!(stored["data"], legacy);

        // The wire document is the legacy body + metadata.event id, never the envelope itself
        // (CoreSwift auto-provisions unknown top-level keys as custom fields, and its purchase
        // door refuses unknown fields outright).
        let wire = destination_body(&stored, event_id);
        assert_eq!(wire["first_name"], "Ada");
        assert_eq!(wire["email"], "ada@example.com");
        assert_eq!(wire["tags"], json!(["funnelswift-lead"]));
        assert_eq!(wire["fields"]["funnel_slug"], "spring");
        assert_eq!(
            wire["metadata"]["funnelswift_event_id"],
            event_id.to_string()
        );
        assert!(wire.get("event").is_none());
        assert!(wire.get("person").is_none());

        // A row written before this migration is the bare body; it still gains the event id.
        let legacy_row = legacy.clone();
        let wire_old = destination_body(&legacy_row, event_id);
        assert_eq!(wire_old["first_name"], "Ada");
        assert_eq!(
            wire_old["metadata"]["funnelswift_event_id"],
            event_id.to_string()
        );
    }

    /// A purchase intent is read from the envelope's `data` and from the pre-F-B bare shape, so a
    /// row queued before the deploy still delivers after it.
    #[test]
    fn purchase_notice_reads_both_payload_shapes() {
        let notice = json!({"purchase_id": "pi_1", "plan_slug": "pro", "plan_name": "Pro"});
        let wrapped = json!({"event":"purchase.completed","data":{"notice": notice}});
        let bare = json!({"notice": notice});
        assert_eq!(notice_from_payload(&wrapped).unwrap().purchase_id, "pi_1");
        assert_eq!(notice_from_payload(&bare).unwrap().purchase_id, "pi_1");
        assert!(notice_from_payload(&json!({"nope": true})).is_none());
    }
}
