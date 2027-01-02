//! CHANNEL ADAPTERS — the only place a playbook step touches the outside world.
//!
//! Two channels exist today, and each is a REFERENCE to a capability the fleet already has, never a
//! re-implementation:
//!
//! * **email** — this app's own sender (`crate::email`), which already resolves the workspace's
//!   provider, renders the workspace's own template (`email_templates`, keyed by template_type, so
//!   a customer can rewrite the words without a deploy), appends the opt-out footer to notification
//!   class mail, applies the do-not-mail gate, and records every attempt in `email_send_log`.
//! * **sms** — MissedCall's job, reached over HTTP with a per-workspace setting
//!   (`tenant_settings.playbook_sms` = `{ "url": ..., "token": ... }`). MissedCall exposes no
//!   outbound send route today, so an unconfigured workspace has its SMS step SKIP with a sentence
//!   that says exactly that. It is never silently dropped and never counted as sent.
//!
//! A `Skipped` answer is not a failure: nothing was attempted and nothing should be retried. A
//! `Failed { transient: true }` earns another attempt on the contract's ladder.

use std::collections::HashMap;

use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::email::SendOutcome;

/// What a send attempt produced.
#[derive(Debug, Clone)]
pub enum SendResult {
    /// Handed to the provider (or, for a harness/reserved recipient, deliberately not attempted —
    /// reported by the caller as skipped, never as delivered).
    Sent { provider_ref: Option<String> },
    /// Nothing was attempted and nothing should be retried: the channel is not configured, or the
    /// recipient is on the workspace's do-not-mail list.
    Skipped { reason: String },
    /// The attempt failed. `transient` decides whether the ladder retries it.
    Failed { error: String, transient: bool },
}

/// Send one step. Never panics; every failure comes back as words.
pub async fn deliver(
    pool: &PgPool,
    tenant: Uuid,
    channel: &str,
    template: &str,
    subject: &Value,
    payload: &Value,
    playbook_name: &str,
) -> SendResult {
    match channel {
        "email" => email(pool, tenant, template, subject, payload, playbook_name).await,
        "sms" => sms(pool, tenant, template, subject, payload, playbook_name).await,
        other => SendResult::Skipped {
            reason: format!("the channel \"{other}\" has no sender in this app"),
        },
    }
}

async fn email(
    pool: &PgPool,
    tenant: Uuid,
    template: &str,
    subject: &Value,
    payload: &Value,
    playbook_name: &str,
) -> SendResult {
    let Some(to) = subject.get("email").and_then(Value::as_str).map(str::trim) else {
        return SendResult::Skipped {
            reason: "the event carried no email address for this person".into(),
        };
    };
    if !to.contains('@') {
        return SendResult::Skipped {
            reason: format!("\"{to}\" is not an email address"),
        };
    }

    // Template variables: the person, the playbook, and each scalar the event carried (so a
    // customer's template can say "your Blue widget is still in the cart" without new code).
    let name = subject
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("there")
        .to_string();
    let mut owned: Vec<(String, String)> = vec![
        ("name".into(), name),
        ("email".into(), to.to_string()),
        ("playbook".into(), playbook_name.to_string()),
    ];
    if let Some(obj) = payload.as_object() {
        for (k, v) in obj.iter().take(16) {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Null => continue,
                _ => continue,
            };
            owned.push((k.clone(), text));
        }
    }
    let mut vars: HashMap<&str, &str> = HashMap::with_capacity(owned.len());
    for (k, v) in &owned {
        vars.insert(k.as_str(), v.as_str());
    }

    // The queue-point check ran at enrolment (inbox::enrol); this path runs the send-point check
    // inside the email dispatcher, so the message is checked exactly twice (kanban t_d6c7cf6b).
    match crate::email::send_template_email_for_tenant_at_send_time(
        pool, tenant, tenant, to, template, &vars, None,
    )
    .await
    {
        Ok(SendOutcome::Queued) => SendResult::Sent {
            provider_ref: Some(format!("email:{}", chrono::Utc::now().to_rfc3339())),
        },
        Ok(SendOutcome::Withheld { code, reason }) => SendResult::Skipped {
            reason: format!("not sent ({code}): {reason}"),
        },
        Err(e) => SendResult::Failed {
            error: e,
            // A provider refusal is usually credentials or a bad address — retrying five times
            // costs the customer nothing but a delay, and a transient provider 5xx clears.
            transient: true,
        },
    }
}

async fn sms(
    pool: &PgPool,
    tenant: Uuid,
    template: &str,
    subject: &Value,
    payload: &Value,
    playbook_name: &str,
) -> SendResult {
    let Some(cfg) = sms_config(pool, tenant).await else {
        return SendResult::Skipped {
            reason: "SMS is not configured for this workspace (MissedCall has no outbound send \
                     route yet, so no text was attempted)"
                .into(),
        };
    };
    let Some(to) = subject.get("phone").and_then(Value::as_str).map(str::trim) else {
        return SendResult::Skipped {
            reason: "the event carried no phone number for this person".into(),
        };
    };

    // ConsentLayer send-point check (kanban t_d6c7cf6b): immediately before the SMS is posted.
    // The queue-point check ran when the step was enrolled; shadow stage stops only on a
    // suppression (must_block) or a check that could not be made (fail closed).
    let key = crate::consent_check::correlation_key(tenant, template, to);
    let check = crate::consent_check::CheckRequest {
        tenant_id: tenant,
        channel: "sms",
        purpose: crate::consent_check::purpose_for_template(template),
        identifier_kind: "phone",
        identifier: to,
        template_type: Some(template),
        campaign_ref: Some(playbook_name),
        correlation_key: &key,
        point: crate::consent_check::Point::Send,
    };
    let send_gate = crate::consent_check::gate(pool, &check).await;
    if let Some(reason) = send_gate.block_reason.clone() {
        tracing::info!(
            to = %to,
            template = %template,
            reason = %reason,
            "send withheld — ConsentLayer send-point check (sms)"
        );
        return SendResult::Skipped {
            reason: format!("not sent (consent_layer): {reason}"),
        };
    }

    let body = format!(
        "{}: {}",
        playbook_name,
        payload
            .get("sms_body")
            .and_then(Value::as_str)
            .unwrap_or("we saved your place — reply STOP to opt out")
    );
    let payload_json = serde_json::json!({ "to": to, "body": body });

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return SendResult::Failed {
                error: format!("could not build the HTTP client: {e}"),
                transient: true,
            }
        }
    };
    let mut req = client.post(&cfg.url).json(&payload_json);
    if let Some(token) = cfg.token.as_deref() {
        req = req.bearer_auth(token);
    }
    match req.send().await {
        Ok(r) if r.status().is_success() => {
            // The provider accepted the SMS: report the completed send against the Send-point
            // decision (kanban t_620febe1). A withheld or failed send is never reported.
            crate::consent_check::spawn_send_report(
                pool.clone(),
                tenant,
                send_gate.decision_id,
                None,
                format!("funnelswift:sms:{}", Uuid::new_v4()),
            )
            .await;
            SendResult::Sent {
                provider_ref: Some(format!("sms:{}", r.status().as_u16())),
            }
        }
        Ok(r) => {
            let status = r.status();
            let text = r.text().await.unwrap_or_default();
            SendResult::Failed {
                error: format!(
                    "SMS sender answered {status}: {txt}",
                    txt = text.chars().take(160).collect::<String>()
                ),
                transient: status.is_server_error() || status.as_u16() == 429,
            }
        }
        Err(e) => SendResult::Failed {
            error: format!("SMS sender unreachable: {e}"),
            transient: true,
        },
    }
}

struct SmsConfig {
    url: String,
    token: Option<String>,
}

/// `tenant_settings.playbook_sms` = `{ "url": "...", "token": "..." }`. Absent = not configured.
async fn sms_config(pool: &PgPool, tenant: Uuid) -> Option<SmsConfig> {
    let row: Result<Option<Value>, _> = sqlx::query_scalar(
        "SELECT value FROM tenant_settings WHERE tenant_id = $1 AND key = 'playbook_sms'",
    )
    .bind(tenant)
    .fetch_optional(pool)
    .await;
    let value: Value = row.ok()??;
    let url = value.get("url").and_then(Value::as_str)?.trim().to_string();
    if !url.starts_with("http") {
        return None;
    }
    Some(SmsConfig {
        url,
        token: value
            .get("token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|t| !t.is_empty()),
    })
}
