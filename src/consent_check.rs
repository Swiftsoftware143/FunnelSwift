//! ConsentLayer SHADOW two-check wiring (kanban t_d6c7cf6b).
//!
//! Every FunnelSwift sender asks the shared consent service
//! (`POST {CONSENT_LAYER_URL}/v1/contact-checks`) TWICE per message: once before the message is
//! queued (playbook enrolment or the email funnel's entry) and again immediately before it is
//! handed to the provider. The answer is recorded in `consent_check_log` and in the log line.
//!
//! The rules, taken straight from the card:
//!
//! * `allowed: true` → send.
//! * `allowed: false` with `must_block: true` → STOP, even in shadow (a suppression — an opt-out,
//!   a hard bounce, a complaint — always stops the message).
//! * `allowed: false` with `must_block: false` (shadow stage) → LOG AND CONTINUE. Shadow means the
//!   answer is recorded, not enforced.
//! * any error, timeout or unreadable reply → FAIL CLOSED: do not send. The check is one POST
//!   with no retry loop — a retry is a new decision, and a denied decision is never retried.
//! * the decision's TTL is 60 seconds (`valid_until`). No sender reuses a decision after it: the
//!   only decisions used are the two fresh answers this message asked for, so a stale (>60 s)
//!   answer is re-checked at the second point (playbook steps that wait are decided again at
//!   send time).
//!
//! **One credential per workspace (kanban t_69fa658b).** The credentials are `system_integration`
//! ConsentLayer credentials for source system `funnelswift`, one per FunnelSwift tenant (its
//! consent tenant is `funnelswift:<workspace uuid>`). They live in the FunnelSwift environment as
//! `CONSENT_LAYER_TENANTS` — a JSON object keyed by workspace (tenant) uuid, each value
//! `{"token", "consent_tenant_id", "credential_id"}` — never in code. [`credential_for`] picks
//! the credential of the workspace that owns the message, so a check is decided and recorded under
//! THAT workspace's tenant and nowhere else.
//!
//! **The DB map (kanban t_4859e894).** The env map is read once per process and cannot change
//! while the container runs, so a workspace created AFTER the map was written has no entry. For
//! those, [`credential_for`] reads the `consent_layer_tenants` table (migration 208): ONE row per
//! workspace (tenant_id == the workspace's tenant id, consent_tenant_id, credential_id, token
//! SEALED with `secret_box` under the workspace's own scope). The out-of-band job
//! `/opt/swift/bin/fs-consent-tenant-provision.py` (cron every 5 minutes) creates the consent
//! tenant `funnelswift:<workspace uuid>`, stages the 8 channels in shadow, mints the
//! `system_integration` credential and INSERTs the row, so a new workspace needs no env edit, no
//! redeploy and no manual step. Resolution order: env map (own entry) → `consent_layer_tenants`
//! (own row, token opened under the workspace's own scope) → SYSTEM tenant credential with the
//! WARN below → fail closed.
//!
//! A workspace in neither map uses the SYSTEM tenant's credential
//! (`00000000-0000-0000-0000-000000000001`, FunnelSwift's own non-customer scope) and logs a
//! WARN: never another customer's credential. Fail-closed on a missing entry would stop every
//! message a newly created workspace sends (including first-time lead alerts) until the
//! provisioning job's next run (at most one 5-minute interval), so the fallback keeps mail
//! flowing while the WARN makes the gap visible. The local one-token `CONSENT_LAYER_TOKEN` is
//! RETIRED — it was the SwiftSoftware workspace's credential doing every workspace's checks;
//! nothing reads it any more.

use sqlx::PgPool;
use uuid::Uuid;

pub const ENV_URL: &str = "CONSENT_LAYER_URL";
/// The per-workspace credential map (JSON object keyed by workspace/tenant uuid). Same shape
/// Agent Hub and WorkflowSwift use.
pub const ENV_TENANTS: &str = "CONSENT_LAYER_TENANTS";
pub const ENV_TIMEOUT_MS: &str = "CONSENT_LAYER_TIMEOUT_MS";

/// The service answers within a second or two; a sender waiting longer than this has already
/// failed closed, so the whole call is bounded.
const DEFAULT_TIMEOUT_MS: u64 = 2_000;

/// The service's decision is valid for 60 seconds (`valid_until`). A decision older than this is
/// never reused — the sender asks again.
pub const DECISION_TTL_SECONDS: i64 = 60;

/// Which of the two checks this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    /// Before the message is queued (playbook enrolment; the email funnel's entry).
    Queue,
    /// Immediately before the message is handed to the provider.
    Send,
}

impl Point {
    pub fn as_str(&self) -> &'static str {
        match self {
            Point::Queue => "queue",
            Point::Send => "send",
        }
    }
}

/// What the service answered, in the sender's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    Denied,
    /// The check could not be made (unconfigured, unreachable, timed out, non-2xx, unreadable).
    /// Always a NO for the sender — fail closed.
    Error,
}

impl Outcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Outcome::Allowed => "allowed",
            Outcome::Denied => "denied",
            Outcome::Error => "error",
        }
    }
}

pub struct CheckRequest<'a> {
    /// The workspace this row is logged under (the system tenant for an operator alert).
    pub tenant_id: Uuid,
    pub channel: &'a str,         // "email" | "sms"
    pub purpose: &'a str,         // ConsentLayer purpose vocabulary (see purpose_for_template)
    pub identifier_kind: &'a str, // "email" | "phone"
    pub identifier: &'a str,
    pub template_type: Option<&'a str>,
    pub campaign_ref: Option<&'a str>,
    pub correlation_key: &'a str,
    pub point: Point,
}

#[derive(Debug, Clone)]
pub struct CheckDecision {
    pub outcome: Outcome,
    pub allowed: bool,
    pub code: Option<String>,
    pub decision_id: Option<Uuid>,
    pub reason: Option<String>,
    pub enforcement_mode: Option<String>,
    pub must_block: bool,
    pub error: Option<String>,
}

/// Map a FunnelSwift `template_type` to the consent service's purpose vocabulary.
///
/// Mirrors `compliance::class_of`: anything not a notification template is transactional account
/// mail (credentials, resets, receipts, support replies). Notice mail is service when it tells
/// the workspace owner about a lead or a plan, and marketing when it is a playbook nudge the
/// workspace chose to send.
pub fn purpose_for_template(template_type: &str) -> &'static str {
    match template_type.trim() {
        "new_lead" | "plan_request_update" | "plan_ceiling" => "service",
        "playbook_recovery"
        | "playbook_recovery_sms"
        | "playbook_missed_call"
        | "playbook_missed_call_followup"
        | "playbook_no_show"
        | "playbook_no_show_second" => "marketing",
        _ => "transactional",
    }
}

/// A correlation key that ties the two checks of one message together in the log without ever
/// putting an address in it: a short SHA-256 of the normalised recipient, the template and the
/// workspace, plus the purpose-free channel name is not needed (the template carries it).
pub fn correlation_key(tenant_id: Uuid, template_type: &str, identifier: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(tenant_id.as_bytes());
    h.update(b"|");
    h.update(template_type.trim().as_bytes());
    h.update(b"|");
    h.update(identifier.trim().to_ascii_lowercase().as_bytes());
    let digest = h.finalize();
    format!("funnelswift/{}", hex::encode(&digest[..12]))
}

pub fn service_url() -> Option<String> {
    let raw = std::env::var(ENV_URL).ok()?;
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// One workspace's ConsentLayer credential, from `CONSENT_LAYER_TENANTS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TenantCredential {
    pub token: String,
    pub consent_tenant_id: String,
    pub credential_id: String,
}

/// Parse `CONSENT_LAYER_TENANTS`: a JSON object keyed by FunnelSwift workspace (tenant) uuid, each
/// value `{"token", "consent_tenant_id", "credential_id"}`. An entry without a non-empty token is
/// dropped (it names no credential); unreadable JSON is an empty map plus a WARN — no workspace
/// then silently borrows another workspace's credential.
fn parse_tenants(raw: &str) -> std::collections::HashMap<Uuid, TenantCredential> {
    let mut out = std::collections::HashMap::new();
    if raw.trim().is_empty() {
        return out;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        tracing::warn!("{ENV_TENANTS} is not valid JSON — no workspace credential can be selected");
        return out;
    };
    let Some(obj) = value.as_object() else {
        tracing::warn!(
            "{ENV_TENANTS} is not a JSON object — no workspace credential can be selected"
        );
        return out;
    };
    for (key, entry) in obj {
        let Ok(workspace) = Uuid::parse_str(key.trim()) else {
            tracing::warn!(key = %key, "{ENV_TENANTS} key is not a workspace uuid — entry ignored");
            continue;
        };
        let token = entry
            .get("token")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if token.is_empty() {
            tracing::warn!(workspace = %workspace, "{ENV_TENANTS} entry has no token — entry ignored");
            continue;
        }
        let text = |field: &str| {
            entry
                .get(field)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        };
        out.insert(
            workspace,
            TenantCredential {
                token: token.to_string(),
                consent_tenant_id: text("consent_tenant_id"),
                credential_id: text("credential_id"),
            },
        );
    }
    out
}

/// Pick the credential for `tenant_id`: the workspace's OWN entry; a workspace with no entry uses
/// the SYSTEM tenant's credential (`funnelswift:0000…0001`, FunnelSwift's own non-customer scope)
/// with a WARN. Never another customer's credential. `None` only when neither can be resolved
/// (unset/unreadable map) — the sender then fails closed.
fn resolve_credential(
    map: &std::collections::HashMap<Uuid, TenantCredential>,
    tenant_id: Uuid,
    system_tenant: Uuid,
) -> Option<TenantCredential> {
    if let Some(cred) = map.get(&tenant_id) {
        return Some(cred.clone());
    }
    match map.get(&system_tenant) {
        Some(fallback) => {
            tracing::warn!(
                tenant = %tenant_id,
                consent_tenant = %fallback.consent_tenant_id,
                "{ENV_TENANTS} has no entry for this workspace — using the system tenant credential"
            );
            Some(fallback.clone())
        }
        None => {
            tracing::warn!(
                tenant = %tenant_id,
                "{ENV_TENANTS} has no entry for this workspace and no system tenant credential"
            );
            None
        }
    }
}

/// One workspace's own credential stored in `consent_layer_tenants` (written by the provisioning
/// job for workspaces the env map cannot name — kanban t_4859e894). `None` when the workspace has
/// no active row, or the stored token cannot be opened.
async fn credential_from_db(pool: &PgPool, tenant_id: Uuid) -> Option<TenantCredential> {
    let row: Option<(String, String, String)> = match crate::db::tenant_scope(
        tenant_id,
        sqlx::query_as(
            "SELECT consent_tenant_id, credential_id, token_enc \
               FROM consent_layer_tenants \
              WHERE tenant_id = $1 AND status = 'active'",
        )
        .bind(tenant_id)
        .fetch_optional(pool),
    )
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::warn!(
                tenant_id = %tenant_id,
                error = %e,
                "consent_layer_tenants read failed — treating this workspace as unprovisioned"
            );
            return None;
        }
    };
    let (consent_tenant_id, credential_id, token_enc) = row?;
    credential_from_stored(tenant_id, &consent_tenant_id, &credential_id, &token_enc)
}

/// Open ONE `consent_layer_tenants` row into a usable credential. The token column is sealed under
/// the workspace's own tenant scope (`secret_box::open`); an empty or unopenable value is no
/// credential (the caller falls back to the system tenant with a WARN, never another workspace).
fn credential_from_stored(
    tenant_id: Uuid,
    consent_tenant_id: &str,
    credential_id: &str,
    token_enc: &str,
) -> Option<TenantCredential> {
    let token = crate::secret_box::open(tenant_id, token_enc)
        .trim()
        .to_string();
    if token.is_empty() {
        tracing::warn!(
            tenant = %tenant_id,
            credential_id = %credential_id,
            "consent_layer_tenants row has no openable token — using the system tenant fallback"
        );
        return None;
    }
    Some(TenantCredential {
        token,
        consent_tenant_id: consent_tenant_id.trim().to_string(),
        credential_id: credential_id.trim().to_string(),
    })
}

/// The caller's workspace credential.
///
/// Resolution order:
/// 1. the workspace's OWN entry in the env map `CONSENT_LAYER_TENANTS`;
/// 2. its OWN row in `consent_layer_tenants` — the DB map the out-of-band provisioning job writes
///    for a new workspace, so a signup needs no env edit and no restart (t_4859e894);
/// 3. the SYSTEM tenant's credential (`funnelswift:0000…0001`, FunnelSwift's own non-customer
///    scope), logged at WARN naming the workspace — the window before provisioning;
/// 4. fail closed (`None`).
///
/// It never uses another workspace's credential.
pub async fn credential_for(pool: &PgPool, tenant_id: Uuid) -> Option<TenantCredential> {
    let raw = std::env::var(ENV_TENANTS).unwrap_or_default();
    let map = parse_tenants(&raw);
    if let Some(own) = map.get(&tenant_id) {
        return Some(own.clone());
    }
    if let Some(cred) = credential_from_db(pool, tenant_id).await {
        return Some(cred);
    }
    resolve_credential(&map, tenant_id, crate::system_tenant::system_tenant_id())
}

fn timeout_ms() -> u64 {
    std::env::var(ENV_TIMEOUT_MS)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_TIMEOUT_MS)
}

/// The answer's own `valid_until` is 60 s out; a decision older than that is never reused.
pub fn decision_is_fresh(decided_at: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::Utc::now()
        .signed_duration_since(decided_at)
        .num_seconds()
        < DECISION_TTL_SECONDS
}

/// Does this decision stop the send?
///
/// Shadow stage: only `must_block: true` stops a denial (a suppression always stops). Any error
/// fails closed — the sender does not send a message it could not check.
pub fn blocks(decision: &CheckDecision) -> bool {
    match decision.outcome {
        Outcome::Allowed => false,
        Outcome::Denied => decision.must_block,
        Outcome::Error => true,
    }
}

fn error_decision(error: String) -> CheckDecision {
    CheckDecision {
        outcome: Outcome::Error,
        allowed: false,
        code: None,
        decision_id: None,
        reason: None,
        enforcement_mode: None,
        must_block: false,
        error: Some(error),
    }
}

/// ONE POST, NO RETRY LOOP — a denial is a decision, a retry is a new decision. Errors are never
/// recorded as allowed.
pub async fn run_check(pool: &PgPool, req: &CheckRequest<'_>) -> CheckDecision {
    let Some(base) = service_url() else {
        return error_decision(format!("consent layer not configured ({ENV_URL} unset)"));
    };
    let Some(token) = credential_for(pool, req.tenant_id).await else {
        return error_decision(format!(
            "consent layer not configured ({ENV_TENANTS} has no credential for workspace {})",
            req.tenant_id
        ));
    };

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(timeout_ms()))
        .build()
    {
        Ok(c) => c,
        Err(e) => return error_decision(format!("failed to build http client: {e}")),
    };

    let mut body = serde_json::json!({
        "subject": {"identifier": {"kind": req.identifier_kind, "value": req.identifier.trim()}},
        "channel": req.channel,
        "purpose": req.purpose,
        "correlation_key": req.correlation_key,
    });
    if let Some(campaign) = req.campaign_ref {
        if !campaign.trim().is_empty() {
            body["campaign_ref"] = serde_json::json!(campaign.trim());
        }
    }

    let resp = match client
        .post(format!("{base}/v1/contact-checks"))
        .bearer_auth(&token.token)
        .json(&body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return error_decision(format!("contact check failed: {e}")),
    };

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();

    if !status.is_success() {
        let error = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| {
                let code = v.get("error")?.get("code")?.as_str()?.to_string();
                let message = v.get("error")?.get("message")?.as_str()?.to_string();
                Some(format!("HTTP {status}: {code} {message}"))
            })
            .unwrap_or_else(|| {
                let snippet: String = text.chars().take(200).collect();
                format!("HTTP {status}: {snippet}")
            });
        return error_decision(error);
    }

    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return error_decision("unreadable reply".to_string());
    };
    let Some(allowed) = v.get("allowed").and_then(|a| a.as_bool()) else {
        return error_decision("unreadable reply".to_string());
    };

    let decision_id = v
        .get("decision_id")
        .and_then(|d| d.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let code = v.get("code").and_then(|c| c.as_str()).map(str::to_string);
    let reason = v.get("reason").and_then(|r| r.as_str()).map(str::to_string);
    let enforcement_mode = v
        .get("enforcement_mode")
        .and_then(|m| m.as_str())
        .map(str::to_string);
    let must_block = v
        .get("must_block")
        .and_then(|m| m.as_bool())
        .unwrap_or(false);

    CheckDecision {
        outcome: if allowed {
            Outcome::Allowed
        } else {
            Outcome::Denied
        },
        allowed,
        code,
        decision_id,
        reason,
        enforcement_mode,
        must_block,
        error: None,
    }
}

/// What a gate call answered: a refusal sentence when the decision stops the send, plus the
/// decision id the shared service returned. The SEND-point id is what a completed-send report is
/// made on (`POST /v1/send-reports`, kanban t_620febe1) — the caller keeps it from the Send gate
/// so the provider-success site can report the send without a second check.
#[derive(Debug, Clone, Default)]
pub struct GateOutcome {
    /// `Some(sentence)` when the decision stops the send; `None` means the message may proceed.
    pub block_reason: Option<String>,
    /// The decision id the service answered (`None` when the check could not be made).
    pub decision_id: Option<Uuid>,
}

impl GateOutcome {
    /// Did this gate stop the send?
    pub fn blocked(&self) -> bool {
        self.block_reason.is_some()
    }
}

/// The email helper every FunnelSwift email sender calls: builds the check for one address at
/// `point` (Queue before the message is queued, Send just before the provider call). `tenant_id`
/// is `None` only for system mail (operator alerts), which is logged under the system tenant.
pub async fn gate_email(
    pool: &PgPool,
    tenant_id: Option<Uuid>,
    to: &str,
    template_type: &str,
    point: Point,
) -> GateOutcome {
    let log_tenant = tenant_id.unwrap_or_else(crate::system_tenant::system_tenant_id);
    let key = correlation_key(log_tenant, template_type, to);
    let req = CheckRequest {
        tenant_id: log_tenant,
        channel: "email",
        purpose: purpose_for_template(template_type),
        identifier_kind: "email",
        identifier: to,
        template_type: Some(template_type),
        campaign_ref: None,
        correlation_key: &key,
        point,
    };
    gate(pool, &req).await
}

/// Run the check, record the answer in `consent_check_log`, and answer the refusal sentence ONLY
/// when the decision stops the send (see [`blocks`]). A failed log insert is a `tracing::warn!`
/// and never changes the send.
pub async fn gate(pool: &PgPool, req: &CheckRequest<'_>) -> GateOutcome {
    let decision = run_check(pool, req).await;
    let blocked = blocks(&decision);

    crate::db::service_scope(log_decision(pool, req, &decision, blocked)).await;

    tracing::info!(
        point = req.point.as_str(),
        channel = req.channel,
        purpose = req.purpose,
        outcome = decision.outcome.as_str(),
        decision_id = ?decision.decision_id,
        enforcement_mode = ?decision.enforcement_mode,
        must_block = decision.must_block,
        blocked,
        tenant_id = %req.tenant_id,
        template = ?req.template_type,
        "consent check"
    );

    GateOutcome {
        block_reason: if blocked {
            Some(
                decision
                    .reason
                    .clone()
                    .or_else(|| decision.error.clone())
                    .unwrap_or_else(|| {
                        format!("consent check withheld this {} message", req.channel)
                    }),
            )
        } else {
            None
        },
        decision_id: decision.decision_id,
    }
}

// ── sender-side opt-out pushes (kanban t_253f9168) ───────────────────────────────────────────
//
// FunnelSwift's OWN opt-outs (the unsubscribe link, the console / MCP do-not-mail list, the
// marketing-consent withdraw link) are pushed to ConsentLayer as suppression events as they
// happen, so any sender's contact-check sees them. Contract: ConsentLayer
// docs/08-host-integration.md → "Sender-side opt-out pushes".

/// The local sources whose rows already arrive at ConsentLayer through its own mail-provider
/// feed (`/webhooks/email/<token>`): Mailgun bounce / complaint / unsubscribed. Pushing them
/// again would record a second event for the same fact, so `compliance::suppress` skips them.
const PROVIDER_FEED_SOURCES: &[&str] = &["provider_event", "mailgun", "mailgun_event"];

/// How long one push POST may take. The opt-out already succeeded locally; the push is a
/// background task, so this is a bound on the spawned task, never on the person's request.
const PUSH_TIMEOUT_MS: u64 = 2_500;

/// How many times a push is retried after the first attempt (5xx / `retryable: true` only).
const PUSH_MAX_RETRIES: u32 = 2;

/// The purposes a local do-not-mail class covers — mirrored from `compliance::class_of` +
/// `purpose_for_template`:
///
/// * `notification` (and the blanket `all` row, which blocks the same gated mail) covers BOTH
///   notice purposes: `service` (new_lead / plan_request_update / plan_ceiling) and `marketing`
///   (playbook_* templates) — pushed as ONE event PER PURPOSE (two events).
/// * `transactional` is never gated locally (account mail is exempt by law) — pushed as NOTHING.
///   A purpose-less suppression would block password resets in ConsentLayer, so one is never sent.
pub fn purposes_for_mail_class(mail_class: &str) -> &'static [&'static str] {
    match mail_class {
        "notification" | "all" => &["service", "marketing"],
        _ => &[],
    }
}

/// Is this local write the provider feed (already recorded by ConsentLayer's own receiver)?
pub fn is_provider_feed_source(source: &str) -> bool {
    let s = source.trim().to_ascii_lowercase();
    PROVIDER_FEED_SOURCES.contains(&s.as_str())
}

/// The `actor.reference` a pushed event carries: the door the person opted out through.
fn actor_reference(source: &str) -> &'static str {
    match source.trim() {
        "unsubscribe-link" => "unsubscribe_link",
        "one-click" => "one_click",
        "consent-withdraw-link" => "consent_withdraw_link",
        "operator" => "console_or_mcp",
        _ => "opt_out",
    }
}

/// Stable per local row, class and purpose — never derived from the clock.
///
/// The key names the `email_suppressions` row id, so a repeat click on the SAME row replays the
/// same key (the service answers `replayed: true` and adds no event), while a person removed
/// from the list and opting out again later is a NEW row and therefore a new event. Bounded to
/// the service's 200-byte idempotency-key limit: a long address is hashed instead.
pub fn suppression_idempotency_key(
    tenant_id: Uuid,
    address: &str,
    mail_class: &str,
    purpose: &str,
    row_id: Uuid,
) -> String {
    let addr = address.trim().to_ascii_lowercase();
    let full =
        format!("funnelswift:suppression:{tenant_id}:{addr}:{mail_class}:{purpose}:{row_id}");
    if full.len() <= 200 {
        return full;
    }
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(addr.as_bytes());
    let digest = h.finalize();
    format!(
        "funnelswift:suppression:{tenant_id}:{}:{mail_class}:{purpose}:{row_id}",
        hex::encode(&digest[..12])
    )
}

/// After a local opt-out row is COMMITTED: push it to ConsentLayer in the background, one event
/// per purpose the class covers. Never in the request path — the person's opt-out has already
/// succeeded, and a failed push is logged (`tracing::warn!`) without failing it.
pub async fn spawn_suppression_push(
    pool: PgPool,
    tenant_id: Uuid,
    address: &str,
    mail_class: &str,
    source: &str,
    row_id: Uuid,
    captured_at: chrono::DateTime<chrono::Utc>,
) {
    // The provider feed is already recorded by ConsentLayer's own receiver.
    if is_provider_feed_source(source) {
        return;
    }
    let purposes = purposes_for_mail_class(mail_class);
    if purposes.is_empty() {
        return;
    }
    if service_url().is_none() {
        tracing::warn!(
            tenant = %tenant_id,
            "consent layer suppression push skipped — {ENV_URL} not configured"
        );
        return;
    }
    // The workspace's OWN credential: the do-not-mail list is per workspace, so the pushed
    // suppression belongs to that workspace's consent tenant. A workspace with no map entry uses
    // the system tenant credential with a WARN (never another customer's credential).
    let Some(cred) = credential_for(&pool, tenant_id).await else {
        tracing::warn!(
            tenant = %tenant_id,
            "consent layer suppression push skipped — no credential for this workspace ({ENV_TENANTS} / consent_layer_tenants)"
        );
        return;
    };
    let token = cred.token;
    let address = address.trim().to_ascii_lowercase();
    for purpose in purposes {
        let body = serde_json::json!({
            "subject": {"identifier": {"kind": "email", "value": address}},
            "event": {
                "channel": "email",
                "purpose": purpose,
                "action": "revoked",
                "reason": "opt_out",
                "source": {"system": "funnelswift", "record_id": row_id.to_string()},
                "captured_at": captured_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                "actor": {"kind": "person", "reference": actor_reference(source)},
                "note": "FunnelSwift opt-out",
                "idempotency_key": suppression_idempotency_key(
                    tenant_id, &address, mail_class, purpose, row_id
                ),
            }
        });
        let key = suppression_idempotency_key(tenant_id, &address, mail_class, purpose, row_id);
        let token = token.clone();
        tokio::spawn(async move {
            post_consent_event(
                "/v1/suppression-events",
                body,
                "suppression push",
                &key,
                &token,
            )
            .await;
        });
    }
}

/// After the provider ACCEPTED a message (2xx): report the completed send against the decision
/// the Send-point check answered (`POST /v1/send-reports`, kanban t_620febe1). Best-effort and
/// off the send path — a failed report never fails, delays or retries the send.
pub async fn spawn_send_report(
    pool: PgPool,
    tenant_id: Uuid,
    decision_id: Option<Uuid>,
    provider_ref: Option<String>,
    idempotency_key: String,
) {
    let Some(decision_id) = decision_id else {
        return;
    };
    if service_url().is_none() {
        tracing::warn!(
            decision_id = %decision_id,
            "consent layer send report skipped — {ENV_URL} not configured"
        );
        return;
    }
    // The send was decided under the workspace's own credential; the completed-send report goes
    // back with that same credential.
    let Some(cred) = credential_for(&pool, tenant_id).await else {
        tracing::warn!(
            decision_id = %decision_id,
            tenant = %tenant_id,
            "consent layer send report skipped — no credential for this workspace ({ENV_TENANTS} / consent_layer_tenants)"
        );
        return;
    };
    let token = cred.token;
    let mut body = serde_json::json!({
        "decision_id": decision_id,
        "idempotency_key": idempotency_key,
    });
    if let Some(reference) = provider_ref.filter(|r| !r.trim().is_empty()) {
        body["provider_ref"] = serde_json::json!(reference.chars().take(200).collect::<String>());
    }
    tokio::spawn(async move {
        post_consent_event(
            "/v1/send-reports",
            body,
            "send report",
            &idempotency_key,
            &token,
        )
        .await;
    });
}

/// One bounded POST with at most [`PUSH_MAX_RETRIES`] retries (short backoff), and only on a 5xx
/// / `retryable: true` / transport error. A 4xx is a bug (wrong body, wrong key, wrong source
/// system) — logged, never retried. Every failure is a `tracing::warn!`, never an error out of
/// the calling request: the local opt-out / send has already happened.
async fn post_consent_event(
    path: &str,
    body: serde_json::Value,
    label: &str,
    idempotency_key: &str,
    token: &str,
) {
    let Some(base) = service_url() else {
        tracing::warn!(
            kind = label,
            "consent layer push skipped — {ENV_URL} not configured"
        );
        return;
    };
    let token = token.trim().to_string();
    if token.is_empty() {
        tracing::warn!(
            kind = label,
            "consent layer push skipped — no workspace credential ({ENV_TENANTS})"
        );
        return;
    }
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(PUSH_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(
                kind = label,
                "consent layer push skipped — http client: {e}"
            );
            return;
        }
    };
    let url = format!("{base}{path}");
    let mut attempt: u32 = 0;
    loop {
        let (retryable, detail) = match client
            .post(&url)
            .bearer_auth(&token)
            .json(&body)
            .send()
            .await
        {
            Ok(resp) => {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    tracing::info!(kind = label, %status, "consent layer push accepted");
                    return;
                }
                let flag = serde_json::from_str::<serde_json::Value>(&text)
                    .ok()
                    .and_then(|v| {
                        v.pointer("/error/retryable")
                            .and_then(serde_json::Value::as_bool)
                    })
                    .unwrap_or(false);
                (
                    status.is_server_error() || flag,
                    format!(
                        "HTTP {status}: {}",
                        text.chars().take(200).collect::<String>()
                    ),
                )
            }
            Err(e) => (true, format!("request failed: {e}")),
        };
        if !retryable || attempt >= PUSH_MAX_RETRIES {
            tracing::warn!(
                kind = label,
                attempts = attempt + 1,
                idempotency_key = %idempotency_key,
                detail = %detail,
                "consent layer push failed — the local opt-out/send is unaffected"
            );
            return;
        }
        attempt += 1;
        tokio::time::sleep(std::time::Duration::from_millis(200 * u64::from(attempt))).await;
    }
}

async fn log_decision(
    pool: &PgPool,
    req: &CheckRequest<'_>,
    decision: &CheckDecision,
    blocked: bool,
) {
    let result = sqlx::query(
        "INSERT INTO consent_check_log \
         (tenant_id, point, channel, purpose, identifier_kind, identifier, template_type, \
          campaign_ref, correlation_key, outcome, allowed, decision_id, code, reason, \
          enforcement_mode, must_block, blocked, error) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)",
    )
    .bind(req.tenant_id)
    .bind(req.point.as_str())
    .bind(req.channel)
    .bind(req.purpose)
    .bind(req.identifier_kind)
    .bind(req.identifier.trim())
    .bind(req.template_type)
    .bind(req.campaign_ref)
    .bind(req.correlation_key)
    .bind(decision.outcome.as_str())
    .bind(decision.allowed)
    .bind(decision.decision_id)
    .bind(decision.code.as_deref())
    .bind(decision.reason.as_deref())
    .bind(decision.enforcement_mode.as_deref())
    .bind(decision.must_block)
    .bind(blocked)
    .bind(decision.error.as_deref())
    .execute(pool)
    .await;

    if let Err(e) = result {
        tracing::warn!(
            tenant_id = %req.tenant_id,
            "consent_check: failed to log decision: {e}"
        );
    }
}

// ── the console read: GET /api/v1/settings/consent-checks ─────────────────────────────────────

#[derive(Debug, serde::Serialize, sqlx::FromRow)]
pub struct ConsentCheckRow {
    pub id: uuid::Uuid,
    pub point: String,
    pub channel: String,
    pub purpose: String,
    pub identifier: String,
    pub template_type: Option<String>,
    pub campaign_ref: Option<String>,
    pub outcome: String,
    pub allowed: bool,
    pub decision_id: Option<uuid::Uuid>,
    pub code: Option<String>,
    pub reason: Option<String>,
    pub enforcement_mode: Option<String>,
    pub must_block: bool,
    pub blocked: bool,
    pub error: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// `GET /api/v1/settings/consent-checks` — the newest ConsentLayer answers for this workspace,
/// newest first (500 at most). Session-scoped to the caller's own tenant, like the do-not-mail
/// list it sits beside on the Do not mail screen.
pub async fn list_checks(
    auth: crate::auth::middleware::AuthUser,
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    let Ok(tenant_id) = auth.tenant_id.parse::<Uuid>() else {
        return (axum::http::StatusCode::BAD_REQUEST, "invalid tenant").into_response();
    };
    match sqlx::query_as::<_, ConsentCheckRow>(
        "SELECT id, point, channel, purpose, identifier, template_type, campaign_ref, outcome, \
                allowed, decision_id, code, reason, enforcement_mode, must_block, blocked, error, \
                created_at \
           FROM consent_check_log WHERE tenant_id = $1 \
          ORDER BY created_at DESC LIMIT 500",
    )
    .bind(tenant_id)
    .fetch_all(&state.pool)
    .await
    {
        Ok(rows) => axum::Json(serde_json::json!({ "checks": rows })).into_response(),
        Err(e) => {
            tracing::warn!("could not list consent checks: {e}");
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "could not read the consent checks",
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision_of(outcome: Outcome, must_block: bool) -> CheckDecision {
        CheckDecision {
            outcome,
            allowed: outcome == Outcome::Allowed,
            code: None,
            decision_id: None,
            reason: None,
            enforcement_mode: None,
            must_block,
            error: None,
        }
    }

    #[test]
    fn purpose_mapping_follows_the_apps_own_classes() {
        assert_eq!(purpose_for_template("credentials"), "transactional");
        assert_eq!(purpose_for_template("password_reset"), "transactional");
        assert_eq!(purpose_for_template("new_lead"), "service");
        assert_eq!(purpose_for_template("plan_ceiling"), "service");
        assert_eq!(purpose_for_template("playbook_recovery"), "marketing");
        assert_eq!(purpose_for_template("playbook_no_show_second"), "marketing");
        assert_eq!(purpose_for_template(""), "transactional");
    }

    #[test]
    fn allowed_never_blocks() {
        assert!(!blocks(&decision_of(Outcome::Allowed, false)));
        assert!(!blocks(&decision_of(Outcome::Allowed, true)));
    }

    #[test]
    fn shadow_denial_logs_and_continues_unless_must_block() {
        assert!(!blocks(&decision_of(Outcome::Denied, false)));
        assert!(blocks(&decision_of(Outcome::Denied, true)));
    }

    #[test]
    fn error_fails_closed() {
        assert!(blocks(&decision_of(Outcome::Error, false)));
        assert!(blocks(&decision_of(Outcome::Error, true)));
    }

    #[test]
    fn correlation_key_is_stable_across_the_two_points_and_has_no_address() {
        let t = Uuid::from_u128(42);
        let a = correlation_key(t, "credentials", "Probe@Example.invalid");
        let b = correlation_key(t, "credentials", "probe@example.invalid");
        assert_eq!(a, b, "the same message's two checks share one key");
        assert!(a.starts_with("funnelswift/"));
        assert!(!a.contains('@'), "no address in the key");
        assert_ne!(a, correlation_key(t, "welcome", "probe@example.invalid"));
    }

    #[test]
    fn a_decision_is_fresh_only_within_its_ttl() {
        let now = chrono::Utc::now();
        assert!(decision_is_fresh(now - chrono::Duration::seconds(30)));
        assert!(!decision_is_fresh(now - chrono::Duration::seconds(61)));
    }

    #[test]
    fn a_local_opt_out_is_pushed_per_purpose_and_never_purpose_less() {
        // notification (and the blanket `all` row) → ONE event per purpose: service + marketing.
        assert_eq!(
            purposes_for_mail_class("notification"),
            &["service", "marketing"]
        );
        assert_eq!(purposes_for_mail_class("all"), &["service", "marketing"]);
        // transactional is never gated locally → nothing is pushed (would block password resets).
        assert!(purposes_for_mail_class("transactional").is_empty());
        assert!(purposes_for_mail_class("").is_empty());
    }

    #[test]
    fn the_provider_feed_is_never_pushed_back() {
        assert!(is_provider_feed_source("provider_event"));
        assert!(is_provider_feed_source("mailgun"));
        assert!(!is_provider_feed_source("unsubscribe-link"));
        assert!(!is_provider_feed_source("one-click"));
        assert!(!is_provider_feed_source("operator"));
        assert!(!is_provider_feed_source("consent-withdraw-link"));
    }

    fn tenant_cred(token: &str, consent_tenant: &str, credential: &str) -> TenantCredential {
        TenantCredential {
            token: token.to_string(),
            consent_tenant_id: consent_tenant.to_string(),
            credential_id: credential.to_string(),
        }
    }

    #[test]
    fn the_credential_map_is_keyed_by_workspace_and_parsed_per_entry() {
        let a = Uuid::from_u128(101);
        let b = Uuid::from_u128(102);
        let raw = format!(
            r#"{{"{a}":{{"token":"tok-a","consent_tenant_id":"ct-a","credential_id":"cr-a"}},
                 "{b}":{{"token":"tok-b","consent_tenant_id":"ct-b","credential_id":"cr-b"}},
                 "not-a-uuid":{{"token":"tok-x"}},
                 "{}":{{"token":""}}}}"#,
            Uuid::from_u128(103)
        );
        let map = parse_tenants(&raw);
        assert_eq!(
            map.len(),
            2,
            "invalid keys and token-less entries are dropped"
        );
        assert_eq!(map.get(&a), Some(&tenant_cred("tok-a", "ct-a", "cr-a")));
        assert_eq!(map.get(&b), Some(&tenant_cred("tok-b", "ct-b", "cr-b")));
    }

    #[test]
    fn a_workspace_uses_its_own_credential_and_never_another_customers() {
        let a = Uuid::from_u128(201);
        let b = Uuid::from_u128(202);
        let sys = Uuid::from_u128(1);
        let mut map = std::collections::HashMap::new();
        map.insert(a, tenant_cred("tok-a", "ct-a", "cr-a"));
        map.insert(b, tenant_cred("tok-b", "ct-b", "cr-b"));
        map.insert(sys, tenant_cred("tok-sys", "ct-sys", "cr-sys"));
        assert_eq!(
            resolve_credential(&map, a, sys).map(|c| c.token),
            Some("tok-a".to_string())
        );
        assert_eq!(
            resolve_credential(&map, b, sys).map(|c| c.token),
            Some("tok-b".to_string())
        );
        assert_eq!(
            resolve_credential(&map, sys, sys).map(|c| c.token),
            Some("tok-sys".to_string())
        );
    }

    #[test]
    fn a_workspace_with_no_entry_falls_back_to_the_system_tenant_only() {
        let a = Uuid::from_u128(301);
        let unmapped = Uuid::from_u128(399);
        let sys = Uuid::from_u128(1);
        let mut map = std::collections::HashMap::new();
        map.insert(a, tenant_cred("tok-a", "ct-a", "cr-a"));
        map.insert(sys, tenant_cred("tok-sys", "ct-sys", "cr-sys"));
        let got = resolve_credential(&map, unmapped, sys).expect("system fallback resolves");
        assert_eq!(got.token, "tok-sys", "never another customer's credential");
        assert_ne!(got.token, "tok-a");
    }

    #[test]
    fn a_consent_layer_tenants_row_opens_only_for_its_own_workspace() {
        // A DB row (the provisioning job's map entry, t_4859e894) carries the token sealed under
        // the workspace's own tenant scope: it opens here, and a token sealed for ANOTHER
        // workspace never does (no credential beats a wrong one).
        let secret = "test-secret-for-consent-check-0123456789abcdef";
        std::env::set_var("JWT_SECRET", secret);
        std::env::remove_var("ADASWIFT_SECRET");
        let tenant = Uuid::from_u128(4242);
        let other = Uuid::from_u128(4243);
        let sealed = crate::secret_box::seal(tenant, "tok-own").expect("seal");
        let cred = credential_from_stored(tenant, "ct-1", "cred-1", &sealed).expect("open");
        assert_eq!(cred.token, "tok-own");
        assert_eq!(cred.consent_tenant_id, "ct-1");
        assert_eq!(cred.credential_id, "cred-1");

        let foreign = crate::secret_box::seal(other, "tok-other").expect("seal");
        assert!(credential_from_stored(tenant, "ct-1", "cred-1", &foreign).is_none());
        assert!(credential_from_stored(tenant, "ct-1", "cred-1", "").is_none());
        std::env::remove_var("JWT_SECRET");
    }

    #[test]
    fn an_empty_or_unreadable_map_resolves_no_credential() {
        let a = Uuid::from_u128(401);
        let sys = Uuid::from_u128(1);
        assert!(parse_tenants("").is_empty());
        assert!(parse_tenants("not json").is_empty());
        assert!(parse_tenants("[1,2,3]").is_empty());
        assert!(resolve_credential(&parse_tenants(""), a, sys).is_none());
        assert!(resolve_credential(&parse_tenants("{\"oops\""), a, sys).is_none());
    }

    #[test]
    fn the_push_idempotency_key_is_stable_per_row_and_bounded() {
        let t = Uuid::from_u128(11);
        let row = Uuid::from_u128(99);
        let a =
            suppression_idempotency_key(t, "Probe@Example.invalid", "notification", "service", row);
        let b =
            suppression_idempotency_key(t, "probe@example.invalid", "notification", "service", row);
        assert_eq!(a, b, "address case never changes the key");
        assert!(a.starts_with("funnelswift:suppression:"));
        assert_ne!(
            a,
            suppression_idempotency_key(
                t,
                "probe@example.invalid",
                "notification",
                "marketing",
                row
            ),
            "the two purposes carry different keys"
        );
        assert_ne!(
            a,
            suppression_idempotency_key(
                t,
                "probe@example.invalid",
                "notification",
                "service",
                Uuid::from_u128(100)
            ),
            "a new local row (re-opt-out after a lift) is a new event"
        );
        // The service caps an idempotency key at 200 bytes; a long address is hashed, not truncated.
        let long = format!("{}@example.invalid", "a".repeat(200));
        let k = suppression_idempotency_key(t, &long, "notification", "service", row);
        assert!(k.len() <= 200, "key is {} bytes", k.len());
        assert_eq!(
            k,
            suppression_idempotency_key(t, &long.to_uppercase(), "notification", "service", row)
        );
    }
}
