//! THE EVENT INBOX — one envelope for our own events and for third-party webhooks.
//!
//! The fleet's outbound contract (docs/fleet-outbound-integration-contract-20261207.md) already
//! defines the envelope every app speaks: `event_id` (the idempotency key), `event`, `occurred_at`,
//! a subject and a payload. This module is the INBOUND half of that contract:
//!
//! * `POST /api/v1/playbook-events` writes ONE row and answers. It never calls a CRM, a mail
//!   provider or any customer system inside the request path — the dispatch and every send happen
//!   in the background worker, so a slow or dead downstream cannot slow a customer's checkout page.
//! * `(tenant_id, source, event_id)` is unique. A provider that retries its webhook (Mailgun,
//!   Stripe and PopLinks all do) re-delivers the same event id, and the second insert answers
//!   `duplicate` instead of nudgeing the customer twice.
//! * The worker drains `status = 'received'` rows. A crash mid-dispatch leaves the row `received`,
//!   so the same event is re-applied on the next tick — the runner's own writes are idempotent
//!   (one live enrolment per subject, one step row per position, one outcome per event).
//!
//! Stop events and trigger events are the SAME envelope. `purchase.completed` is how a recovery
//! playbook both scores its goal and stops a running sequence, which is why the stop arm runs
//! before the trigger arm.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::playbooks::{doc, rule};

/// The envelope a caller posts.
#[derive(Debug, Clone)]
pub struct Incoming {
    pub event_id: String,
    pub event_type: String,
    pub source: String,
    pub occurred_at: Option<DateTime<Utc>>,
    pub subject: Value,
    pub payload: Value,
}

/// What happened to a posted event.
pub enum Ingested {
    Recorded { id: Uuid },
    Duplicate,
}

/// The person an event is about: the normalised email, else the digits of the phone, else the name.
/// This is the key two events must agree on for a purchase to stop a nudge.
pub fn subject_key_of(subject: &Value) -> Option<String> {
    if let Some(email) = subject.get("email").and_then(Value::as_str) {
        let e = email.trim().to_lowercase();
        if !e.is_empty() && e.contains('@') {
            return Some(e);
        }
    }
    if let Some(phone) = subject.get("phone").and_then(Value::as_str) {
        let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 7 {
            return Some(format!("tel:{digits}"));
        }
    }
    subject
        .get("name")
        .and_then(Value::as_str)
        .map(|n| format!("name:{}", n.trim().to_lowercase()))
        .filter(|n| n.len() > 5)
}

/// Which stop condition an event satisfies, if any. The vocabulary is the contract's, not this
/// app's invention: the same event types that arrive from a provider are the ones the playbook
/// names as its stop conditions.
pub fn stop_reason_for(event_type: &str) -> Option<&'static str> {
    match event_type {
        "purchase.completed" | "purchase.created" | "order.completed" => Some("purchase"),
        "contact.opted_out" | "contact.unsubscribed" | "contact.replied.stop" => Some("opt_out"),
        "message.replied" | "contact.replied" => Some("reply"),
        "booking.completed" | "booking.created" => Some("booking"),
        _ => None,
    }
}

/// Record one event in the inbox. Idempotent on (tenant, source, event_id).
pub async fn ingest(pool: &PgPool, tenant: Uuid, inc: &Incoming) -> AppResult<Ingested> {
    let event_id = inc.event_id.trim();
    if event_id.is_empty() || event_id.len() > 200 {
        return Err(AppError::UnprocessableEntity(
            "An event needs an \"event_id\" between 1 and 200 characters.".into(),
        ));
    }
    let event_type = inc.event_type.trim();
    if event_type.is_empty() || event_type.len() > 80 {
        return Err(AppError::UnprocessableEntity(
            "An event needs an \"event\" (the event type, at most 80 characters).".into(),
        ));
    }
    let source = {
        let s = inc.source.trim().to_lowercase();
        if s.is_empty() {
            "unknown".to_string()
        } else {
            s
        }
    };
    if source.len() > 60 {
        return Err(AppError::UnprocessableEntity(
            "\"source\" can be at most 60 characters.".into(),
        ));
    }
    let Some(subject_key) = subject_key_of(&inc.subject) else {
        return Err(AppError::UnprocessableEntity(
            "An event must say WHO it is about: give subject.email (preferred) or subject.phone."
                .into(),
        ));
    };

    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO playbook_events
             (tenant_id, event_id, event_type, source, subject_key, subject, payload, occurred_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, COALESCE($8, now()))
         ON CONFLICT (tenant_id, source, event_id) DO NOTHING
         RETURNING id",
    )
    .bind(tenant)
    .bind(event_id)
    .bind(event_type)
    .bind(&source)
    .bind(&subject_key)
    .bind(&inc.subject)
    .bind(&inc.payload)
    .bind(inc.occurred_at)
    .fetch_optional(pool)
    .await?;

    Ok(match id {
        Some(id) => Ingested::Recorded { id },
        None => Ingested::Duplicate,
    })
}

/// Drain the inbox: apply every `received` event, oldest first. Called by the runner's tick and by
/// nothing on a request path.
pub async fn process_pending(pool: &PgPool, limit: i64) -> AppResult<usize> {
    let rows = sqlx::query(
        "SELECT id, tenant_id, event_id, event_type, source, subject_key, subject, payload,
                occurred_at
           FROM playbook_events
          WHERE status = 'received'
          ORDER BY received_at
          LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let mut applied = 0usize;
    for r in &rows {
        let id: Uuid = r.get("id");
        let tenant: Uuid = r.get("tenant_id");
        match apply_event(pool, tenant, r).await {
            Ok(note) => {
                sqlx::query(
                    "UPDATE playbook_events SET status = 'processed', processed_at = now(), note = $2
                      WHERE id = $1",
                )
                .bind(id)
                .bind(note)
                .execute(pool)
                .await?;
                applied += 1;
            }
            Err(e) => {
                // Left `received`? No: a row that fails every time would spin. It is marked
                // `failed` with the sentence, so an operator sees it on the inbox read instead of
                // the log — and a RE-POST of the same event still answers `duplicate`, which is
                // the honest answer because the event was received.
                sqlx::query(
                    "UPDATE playbook_events SET status = 'failed', processed_at = now(), note = $2
                      WHERE id = $1",
                )
                .bind(id)
                .bind(format!("{e}"))
                .execute(pool)
                .await?;
            }
        }
    }
    Ok(applied)
}

/// Apply one inbox row: stop what it stops, then enrol whoever it triggers. Answers the note the
/// inbox screen shows.
async fn apply_event(pool: &PgPool, tenant: Uuid, r: &sqlx::postgres::PgRow) -> AppResult<String> {
    let event_row_id: Uuid = r.get("id");
    let event_type: String = r.get("event_type");
    let source: String = r.get("source");
    let subject_key: String = r.get("subject_key");
    let subject: Value = r.get("subject");
    let payload: Value = r.get("payload");

    let mut notes: Vec<String> = Vec::new();

    // ---- 1. STOP ARM --------------------------------------------------------------------
    if let Some(reason) = stop_reason_for(&event_type) {
        let value_cents = payload
            .get("amount_cents")
            .or_else(|| payload.get("order_value_cents"))
            .or_else(|| payload.get("value_cents"))
            .and_then(Value::as_i64);

        // Every live enrolment for this person, in this workspace, whose own stop-condition list
        // names this reason.
        let active = sqlx::query(
            "SELECT r.id, r.playbook_id, r.tenant_id, p.doc
               FROM playbook_runs r
               JOIN playbooks p ON p.id = r.playbook_id
              WHERE r.tenant_id = $1 AND r.subject_key = $2 AND r.status = 'active'",
        )
        .bind(tenant)
        .bind(&subject_key)
        .fetch_all(pool)
        .await?;

        for a in &active {
            let run_id: Uuid = a.get("id");
            let playbook_id: Uuid = a.get("playbook_id");
            let d: Value = a.get("doc");
            let stops: Vec<String> = d
                .get("stop_conditions")
                .and_then(Value::as_array)
                .map(|v| {
                    v.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.to_lowercase())
                        .collect()
                })
                .unwrap_or_default();
            if !stops.iter().any(|s| s == reason) {
                continue;
            }
            crate::playbooks::runner::stop_run(pool, run_id, reason).await?;
            record_outcome(
                pool,
                tenant,
                playbook_id,
                run_id,
                event_row_id,
                reason,
                &subject_key,
                value_cents,
            )
            .await?;
            notes.push(format!("stopped a run on {reason}"));
        }

        // A purchase also SCORES a run that already finished: someone who bought three days after
        // the last nudge was recovered by this playbook, and the goal must count it. The most
        // recent enrolment inside the 30-day window is credited, once per event.
        if active.is_empty() || reason != "purchase" {
            credit_finished_runs(
                pool,
                tenant,
                &subject_key,
                event_row_id,
                reason,
                value_cents,
                &mut notes,
            )
            .await?;
        }
    }

    // ---- 2. TRIGGER ARM -----------------------------------------------------------------
    let tags = load_tags(pool, tenant, &subject).await?;
    let facts = rule::Facts {
        source: source.clone(),
        event: event_type.clone(),
        subject: subject.clone(),
        payload: payload.clone(),
        tags,
    };

    let candidates = sqlx::query(
        "SELECT id, version, doc
           FROM playbooks
          WHERE tenant_id = $1 AND enabled
            AND doc->'trigger'->>'event' = $2",
    )
    .bind(tenant)
    .bind(&event_type)
    .fetch_all(pool)
    .await?;

    for c in &candidates {
        let playbook_id: Uuid = c.get("id");
        let version: i32 = c.get("version");
        let d: Value = c.get("doc");
        let parsed = match doc::parse(&d) {
            Ok(p) => p,
            Err(e) => {
                notes.push(format!("a playbook's record could not be read: {e}"));
                continue;
            }
        };
        let audience = d.get("audience").cloned().unwrap_or(Value::Null);
        if !rule::rule_matches(&audience, &facts) {
            continue;
        }
        let variant = pick_variant(&parsed.variants, &subject_key);
        match enrol(
            pool,
            tenant,
            playbook_id,
            version,
            &parsed,
            &subject_key,
            &subject,
            event_row_id,
            variant.as_deref(),
        )
        .await?
        {
            true => notes.push(format!("enrolled in {}", parsed.name)),
            false => notes.push(format!("already enrolled in {}", parsed.name)),
        }
    }

    if notes.is_empty() {
        notes.push("no playbook takes this event".to_string());
    }
    Ok(notes.join("; "))
}

/// Credit a finished run for an outcome that arrived after its sequence ended.
async fn credit_finished_runs(
    pool: &PgPool,
    tenant: Uuid,
    subject_key: &str,
    event_row_id: Uuid,
    reason: &str,
    value_cents: Option<i64>,
    notes: &mut Vec<String>,
) -> AppResult<()> {
    let rows = sqlx::query(
        "SELECT r.id, r.playbook_id
           FROM playbook_runs r
          WHERE r.tenant_id = $1 AND r.subject_key = $2
            AND r.started_at >= now() - interval '30 days'
          ORDER BY r.started_at DESC
          LIMIT 3",
    )
    .bind(tenant)
    .bind(subject_key)
    .fetch_all(pool)
    .await?;
    for r in &rows {
        let run_id: Uuid = r.get("id");
        let playbook_id: Uuid = r.get("playbook_id");
        let inserted = record_outcome(
            pool,
            tenant,
            playbook_id,
            run_id,
            event_row_id,
            reason,
            subject_key,
            value_cents,
        )
        .await?;
        if inserted {
            notes.push(format!("recorded a {reason} outcome"));
        }
    }
    Ok(())
}

/// Write one ledger line. Answers whether this event created it (false = already scored).
#[allow(clippy::too_many_arguments)]
async fn record_outcome(
    pool: &PgPool,
    tenant: Uuid,
    playbook_id: Uuid,
    run_id: Uuid,
    event_row_id: Uuid,
    kind: &str,
    subject_key: &str,
    value_cents: Option<i64>,
) -> AppResult<bool> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO playbook_outcomes
             (tenant_id, playbook_id, run_id, event_id, kind, value_cents, subject_key, occurred_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         ON CONFLICT (playbook_id, run_id, kind, event_id) DO NOTHING
         RETURNING id",
    )
    .bind(tenant)
    .bind(playbook_id)
    .bind(run_id)
    .bind(event_row_id)
    .bind(kind)
    .bind(value_cents)
    .bind(subject_key)
    .fetch_optional(pool)
    .await?;
    Ok(id.is_some())
}

/// Tag names for the person, from the event and from the workspace's own lead row.
pub async fn load_tags(pool: &PgPool, tenant: Uuid, subject: &Value) -> AppResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut push_all = |v: &Value| {
        if let Some(list) = v.as_array() {
            for t in list {
                let name = t
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| t.get("name").and_then(Value::as_str).map(str::to_string));
                if let Some(n) = name {
                    if !n.trim().is_empty() {
                        out.push(n);
                    }
                }
            }
        }
    };
    if let Some(t) = subject.get("tags") {
        push_all(t);
    }

    if let Some(email) = subject.get("email").and_then(Value::as_str) {
        let lead_tags: Option<Value> = sqlx::query_scalar(
            "SELECT tags FROM leads WHERE tenant_id = $1 AND lower(btrim(email)) = lower(btrim($2))
              ORDER BY updated_at DESC LIMIT 1",
        )
        .bind(tenant)
        .bind(email)
        .fetch_optional(pool)
        .await?;
        if let Some(t) = lead_tags {
            push_all(&t);
        }
    }
    Ok(out)
}

/// A variant is picked by a hash of the person's key, so the same person always gets the same arm
/// (a random pick per send would mix the arms inside one sequence and measure nothing).
fn pick_variant(variants: &[Value], subject_key: &str) -> Option<String> {
    let arms: Vec<(String, i64)> = variants
        .iter()
        .filter_map(|v| {
            let key = v.get("key").and_then(Value::as_str)?.to_string();
            let weight = v.get("weight").and_then(Value::as_i64).unwrap_or(50);
            Some((key, weight))
        })
        .filter(|(_, w)| *w > 0)
        .collect();
    if arms.is_empty() {
        return None;
    }
    let total: i64 = arms.iter().map(|(_, w)| *w).sum();
    let mut h: u64 = 1469598103934665603;
    for b in subject_key.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    let mut point = (h % total as u64) as i64;
    for (key, weight) in arms {
        if point < weight {
            return Some(key);
        }
        point -= weight;
    }
    None
}

/// Enrol one subject and queue its sends. Answers false when a live enrolment already exists.
#[allow(clippy::too_many_arguments)]
async fn enrol(
    pool: &PgPool,
    tenant: Uuid,
    playbook_id: Uuid,
    version: i32,
    parsed: &doc::Doc,
    subject_key: &str,
    subject: &Value,
    event_row_id: Uuid,
    variant: Option<&str>,
) -> AppResult<bool> {
    // ConsentLayer queue-point check (kanban t_d6c7cf6b): ask BEFORE any send step is queued, so
    // a hard suppression (must_block) or a check that could not be made (fail closed) never
    // creates the step at all. A shadow denial is logged and the step is queued as usual. The
    // HTTP call happens before the transaction opens — no lock is held across the round trip.
    let mut blocked_steps: Vec<usize> = Vec::new();
    for s in &parsed.sends {
        let (kind, ident) = match s.channel.as_str() {
            "email" => (
                "email",
                subject.get("email").and_then(Value::as_str).map(str::trim),
            ),
            "sms" => (
                "phone",
                subject.get("phone").and_then(Value::as_str).map(str::trim),
            ),
            _ => continue,
        };
        let Some(ident) = ident.filter(|v| !v.is_empty()) else {
            continue;
        };
        let key = crate::consent_check::correlation_key(tenant, &s.template, ident);
        let req = crate::consent_check::CheckRequest {
            tenant_id: tenant,
            channel: &s.channel,
            purpose: crate::consent_check::purpose_for_template(&s.template),
            identifier_kind: kind,
            identifier: ident,
            template_type: Some(&s.template),
            campaign_ref: Some(&parsed.name),
            correlation_key: &key,
            point: crate::consent_check::Point::Queue,
        };
        if crate::consent_check::gate(pool, &req).await.is_some() {
            blocked_steps.push(s.index);
        }
    }

    let mut tx = pool.begin().await?;
    let run_id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO playbook_runs
             (tenant_id, playbook_id, playbook_version, subject_key, subject, trigger_event_id, variant)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (playbook_id, subject_key) WHERE status = 'active' DO NOTHING
         RETURNING id",
    )
    .bind(tenant)
    .bind(playbook_id)
    .bind(version)
    .bind(subject_key)
    .bind(subject)
    .bind(event_row_id)
    .bind(variant)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(run_id) = run_id else {
        tx.rollback().await?;
        return Ok(false);
    };

    for s in &parsed.sends {
        // The queue-point consent check stopped this step (must_block or fail closed): it is
        // never queued, and the decision is already in consent_check_log.
        if blocked_steps.contains(&s.index) {
            continue;
        }
        let step_variant = s.variant.clone().or_else(|| variant.map(str::to_string));
        sqlx::query(
            "INSERT INTO playbook_steps
                 (tenant_id, playbook_id, run_id, step_index, step_key, channel, template,
                  variant, due_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8,
                     now() + ($9::int * interval '1 minute'))
             ON CONFLICT (run_id, step_index) DO NOTHING",
        )
        .bind(tenant)
        .bind(playbook_id)
        .bind(run_id)
        .bind(s.index as i32)
        .bind(&s.key)
        .bind(&s.channel)
        .bind(&s.template)
        .bind(&step_variant)
        .bind(s.delay_minutes as i32)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The inbox, newest first — what the console's Activity/Inbox list reads.
pub async fn recent(pool: &PgPool, tenant: Uuid, limit: i64) -> AppResult<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT id, event_id, event_type, source, subject_key, status, note, received_at,
                processed_at, subject, payload
           FROM playbook_events
          WHERE tenant_id = $1
          ORDER BY received_at DESC
          LIMIT $2",
    )
    .bind(tenant)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<Uuid, _>("id"),
                "event_id": r.get::<String, _>("event_id"),
                "event": r.get::<String, _>("event_type"),
                "source": r.get::<String, _>("source"),
                "subject_key": r.get::<String, _>("subject_key"),
                "status": r.get::<String, _>("status"),
                "note": r.get::<Option<String>, _>("note"),
                "subject": r.get::<Value, _>("subject"),
                "payload": r.get::<Value, _>("payload"),
                "received_at": r.get::<DateTime<Utc>, _>("received_at"),
                "processed_at": r.get::<Option<DateTime<Utc>>, _>("processed_at"),
            })
        })
        .collect())
}
