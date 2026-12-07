// Cross-app lead push to WorkflowSwift — the ONE leg of the legacy "cross-app push" family
// (commit 650e91c, 28 handlers) that has a real counterpart.
//
// The HTTP leg is GONE. POST /api/v1/push/workflowswift was removed 2026-11-25 (kanban
// t_739722ac): it had no caller anywhere — the lead-create flow delivers through `deliver_lead`
// directly (src/handlers/lead_handler.rs), and no shipped SPA, template, script, fleet tool or
// n8n workflow ever posted to it. The delivery function below is the app's ONE WorkflowSwift
// writer and stays: it is what the lead flow uses. Handler imports were dropped with the route.
//
// That family fabricated success: every leg below answered a 200 with a `json!({...})` built from
// the request payload, importing only AuthUser/Json/Value, calling nothing. The rest of the family
// was removed on 2026-09-25 (kanban t_0a6a93f1) with the measured reason recorded here:
//   * POST /api/v1/push/workflowswift/user — WorkflowSwift has NO internal user-provision route to
//     call: t_79d7d1d2 deleted its dead `tag_provision_handler.rs` and left a standing note at
//     src/routes.rs forbidding a re-add without a caller; cross-app account minting belongs to the
//     CRM hub (CoreSwift-CRM owns a real /api/v1/internal/tag-provision). Same class and treatment
//     as /api/v1/push/coreswift/user (t_5a9e4eb7).
//   * POST /api/v1/push/workflowswift/tag — a tag-only push has no correct payload: WorkflowSwift
//     attaches a tag to an entity through /internal/tags/assign, which needs a WorkflowSwift
//     tenant_id + tag id + entity, and a FunnelSwift tag name is not a WorkflowSwift tag id. Same
//     class as /api/v1/push/coreswift/tag (t_ae84b186).
//   * GET  /api/v1/push/workflowswift/health — a hardcoded {"connected":true,...} constant with no
//     caller, and nothing truthful to probe: measured live 2026-09-25, WorkflowSwift answers 404 on
//     both /health and /api/health (:8085), unlike CoreSwift's /api/health (200) which is what keeps
//     the sibling /api/v1/push/coreswift/health a genuinely working probe.
//
// What survives is the leg whose payload WorkflowSwift really accepts, and it is now REAL:
//   POST {workflowswift_url}/api/v1/incoming   (header: X-Internal-Key = INTERNAL_SYNC_KEY)
// — "the single endpoint all Swift tools push to" (WorkflowSwift src/handlers/incoming_handler.rs,
// whose own docs name FunnelSwift as a caller). MissedCallRespondr ships the identical call from its
// own workflowswift_push.rs on every contact creation; this is the FunnelSwift half that was a stub.
//
// Honest outcome reporting. WorkflowSwift answers {"status":"accepted","matched":false,...} and
// writes NOTHING when no *active* WorkflowSwift workflow matches source 'funnelswift' — that is
// returned as `no_workflow`, never as a success. A refusal (its key guard) or an unreachable target
// is an error carrying the target's own HTTP status, not a 200 with a made-up body.

use axum::{extract::State, Json};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// The payload WorkflowSwift's /api/v1/incoming accepts from a sibling app.
/// Owned strings so it can be moved into a spawned best-effort push.
#[derive(Debug, Clone, Default)]
pub struct LeadPush {
    pub email: Option<String>,
    pub name: Option<String>,
    pub phone: Option<String>,
    pub company: Option<String>,
    pub source_entry_id: Option<String>,
    /// WorkflowSwift matches an active workflow by source or by this slug; defaults to "funnelswift".
    pub campaign_slug: Option<String>,
    pub data: Value,
}

/// What one delivery attempt produced — a description of what WorkflowSwift actually did.
#[derive(Debug, Clone, PartialEq)]
pub enum PushOutcome {
    /// A workflow matched: WorkflowSwift wrote a workflow instance and started it.
    Pushed,
    /// The target accepted the lead but matched no workflow, so it wrote nothing there.
    NoWorkflow,
    /// Not configured, unreachable, or refused. Carries the target's own status when it answered.
    Failed {
        status: Option<u16>,
        message: String,
    },
}

fn split_name(full: &str) -> (String, String) {
    let mut it = full.splitn(2, ' ');
    (
        it.next().unwrap_or("").trim().to_string(),
        it.next().unwrap_or("").trim().to_string(),
    )
}

/// The single WorkflowSwift delivery, shared by the outbox worker and its tests.
///
/// F-C: the body carries the contract envelope's identity alongside the WorkflowSwift wire shape —
/// `event`, `event_id` (the stable idempotency key every retry reuses) and `occurred_at` — so the
/// receiving side can tell a retry from a new event. The wire keys WorkflowSwift itself reads
/// (`source`, `campaign_slug`, `contact`, `data`, `source_entry_id`) are unchanged.
pub async fn deliver_lead(
    base_url: &str,
    lead: &LeadPush,
    event_id: Option<Uuid>,
    event: &str,
    occurred_at: Option<String>,
) -> PushOutcome {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return PushOutcome::Failed {
            status: None,
            message: "WorkflowSwift is not connected — set WORKFLOWSWIFT_URL".to_string(),
        };
    }

    let (first_name, last_name) = split_name(lead.name.as_deref().unwrap_or(""));
    let slug = lead
        .campaign_slug
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "funnelswift".to_string());

    let payload = json!({
        "source": "funnelswift",
        "campaign_slug": slug,
        // The contract envelope's identity, on the wire, for every attempt of the same event.
        "event": event,
        "event_id": event_id,
        "occurred_at": occurred_at,
        "contact": {
            "first_name": first_name,
            "last_name": last_name,
            "email": lead.email,
            "phone": lead.phone,
            "business_name": lead.company,
        },
        "data": lead.data,
        "source_entry_id": lead.source_entry_id,
    });

    let url = format!("{base}/api/v1/incoming");
    let mut req = reqwest::Client::new()
        .post(&url)
        .json(&payload)
        .timeout(Duration::from_secs(5));

    let internal_key = std::env::var("INTERNAL_SYNC_KEY").unwrap_or_default();
    if !internal_key.is_empty() {
        req = req.header("X-Internal-Key", internal_key);
    }

    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let body: String = resp
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(500)
                .collect();
            if !status.is_success() {
                tracing::warn!("workflowswift push refused: {status} {body}");
                return PushOutcome::Failed {
                    status: Some(status.as_u16()),
                    message: format!("WorkflowSwift returned {status}: {body}"),
                };
            }
            let matched = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.get("matched").and_then(Value::as_bool))
                .unwrap_or(false);
            if matched {
                PushOutcome::Pushed
            } else {
                PushOutcome::NoWorkflow
            }
        }
        Err(e) => {
            tracing::warn!("workflowswift push failed: {e}");
            PushOutcome::Failed {
                status: None,
                message: format!("WorkflowSwift unreachable: {e}"),
            }
        }
    }
}

// ───────────────── the durable outbox (F-C, kanban t_93d4e854) ─────────────────
//
// Until this module grew a queue the WorkflowSwift hand-off was the last fire-and-forget call in
// the app: the lead-create route spawned `deliver_lead`, and an outage at the destination logged
// one warning and dropped the event. A captured lead is a business event; WorkflowSwift being down
// must cost a delay, never the event (fleet outbound contract §3/§5).
//
// The row is written in the SAME transaction as the lead (savepoint-protected, so CRM/automation
// plumbing can never roll back a capture), carries a stable `event_id`, and
// `spawn_retry_worker` is the only sender — on the same 1m/5m/30m/2h/6h ladder the CoreSwift outbox
// uses, with the destination's own reason kept in `last_error`.

/// How often the worker looks for due rows and for rows a dead process left in `sending`.
/// `WORKFLOWSWIFT_OUTBOX_SWEEP_SECS` overrides it for a proof run; production keeps 60.
fn sweep_interval_secs() -> u64 {
    std::env::var("WORKFLOWSWIFT_OUTBOX_SWEEP_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v >= 1)
        .unwrap_or(60)
}

const SWEEP_BATCH: usize = 20;
/// A `sending` row older than this belongs to a process that is gone. Same bound as the CoreSwift
/// outbox: longer than the 5 s HTTP timeout plus a queue wait, short enough that a crash costs
/// minutes rather than the event.
const STALE_SENDING_SECS: i64 = 600;
/// How many times the reaper will rescue the SAME row before retiring it honestly.
const MAX_REAPS: i32 = 5;

/// The same five-attempt ladder the fleet contract and the CoreSwift outbox use.
pub const PUSH_MAX_ATTEMPTS: i32 = 5;

/// WorkflowSwift refused the shared internal key (or none is configured). No number of retries
/// turns that into an accepted call, so the row waits at the 6h ceiling without spending its
/// attempt budget — a corrected key heals it, exactly like a reconnected CoreSwift credential.
const REJECTED_PLAIN: &str = "WorkflowSwift refused the shared internal key - check its X-Internal-Key configuration; this hand-off stays queued";

/// The data half of the contract envelope, from a [`LeadPush`].
fn lead_to_value(lead: &LeadPush) -> Value {
    json!({
        "email": lead.email,
        "name": lead.name,
        "phone": lead.phone,
        "company": lead.company,
        "source_entry_id": lead.source_entry_id,
        "campaign_slug": lead.campaign_slug,
        "data": lead.data,
    })
}

/// Rebuild a [`LeadPush`] from a queued row's envelope `data`.
fn lead_from_value(v: &Value) -> LeadPush {
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    LeadPush {
        email: text("email"),
        name: text("name"),
        phone: text("phone"),
        company: text("company"),
        source_entry_id: text("source_entry_id"),
        campaign_slug: text("campaign_slug"),
        data: v.get("data").cloned().unwrap_or(Value::Null),
    }
}

/// Queue one WorkflowSwift hand-off INSIDE the caller's transaction (the capture's own).
///
/// Savepoint-protected for the same reason the CoreSwift outbox is: if this insert fails, the lead
/// still commits and the failure is logged loudly. Returns the row's stable `event_id`.
pub async fn enqueue_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    tenant_id: Uuid,
    lead_id: Option<Uuid>,
    event: &str,
    lead: &LeadPush,
) -> Option<Uuid> {
    // Harness residue never fires a customer's workflow (the same reserved-domain rule the CRM
    // hand-off applies). A probe address is a probe by construction.
    if let Some(email) = lead.email.as_deref() {
        if crate::coreswift::is_reserved_test_email(email) {
            tracing::debug!(
                "workflowswift outbox: skipped — {email} is a reserved test address (harness residue stays out)"
            );
            return None;
        }
    }
    if let Err(e) = sqlx::query("SAVEPOINT workflowswift_outbox")
        .execute(&mut **tx)
        .await
    {
        tracing::error!(%tenant_id, "workflowswift outbox: savepoint failed ({e}); nothing queued");
        return None;
    }
    let event_id = Uuid::new_v4();
    let envelope = json!({
        "event_id": event_id,
        "event": event,
        "occurred_at": chrono::Utc::now().to_rfc3339(),
        "data": lead_to_value(lead),
    });
    let inserted = sqlx::query(
        "INSERT INTO workflowswift_push_queue \
            (tenant_id, lead_id, event_id, event, occurred_at, payload, status, attempt, max_attempts, next_retry_at) \
         VALUES ($1, $2, $3, $4, now(), $5, 'pending', 0, $6, now() + make_interval(secs => $7)) \
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(tenant_id)
    .bind(lead_id)
    .bind(event_id)
    .bind(event)
    .bind(&envelope)
    .bind(PUSH_MAX_ATTEMPTS)
    // Element 0 of the ladder is the wait BEFORE the first attempt: 60 s.
    .bind(crate::coreswift::PUSH_LADDER_SECS[0] as f64)
    .execute(&mut **tx)
    .await;

    match inserted {
        Ok(_) => {
            let _ = sqlx::query("RELEASE SAVEPOINT workflowswift_outbox")
                .execute(&mut **tx)
                .await;
            Some(event_id)
        }
        Err(e) => {
            let _ = sqlx::query("ROLLBACK TO SAVEPOINT workflowswift_outbox")
                .execute(&mut **tx)
                .await;
            tracing::error!(
                %tenant_id,
                "workflowswift outbox row NOT written ({e}) — the capture still commits, but its automation hand-off was not queued"
            );
            None
        }
    }
}

/// Queue one lead event in its own transaction, for writers that are not a capture.
pub async fn queue_lead_event(
    db: &PgPool,
    tenant_id: Uuid,
    lead_id: Option<Uuid>,
    event: &str,
    lead: &LeadPush,
) -> Option<Uuid> {
    let mut tx = match db.begin().await {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(%tenant_id, "workflowswift outbox: begin failed ({e})");
            return None;
        }
    };
    let queued = enqueue_in_tx(&mut tx, tenant_id, lead_id, event, lead).await;
    if let Err(e) = tx.commit().await {
        tracing::error!(%tenant_id, "workflowswift outbox: commit failed ({e})");
        return None;
    }
    queued
}

/// Boot-time worker: rescues rows a dead process left in `sending`, then delivers due rows.
pub fn spawn_retry_worker(pool: PgPool, base_url: String) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(sweep_interval_secs()));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match reap_stale_sends(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::warn!(
                    rescued = n,
                    "workflowswift outbox: returned rows stuck in sending to pending (their process is gone)"
                ),
                Err(e) => tracing::warn!(error = %e, "workflowswift outbox reaper failed"),
            }
            match sweep_once(&pool, &base_url).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(delivered = n, "workflowswift outbox sweep"),
                Err(e) => tracing::warn!(error = %e, "workflowswift outbox sweep failed"),
            }
        }
    });
}

/// Return rows stuck in `sending` past the bound to `pending`, giving the interrupted attempt back
/// (a crash is not evidence the destination refused). A row rescued more than [`MAX_REAPS`] times
/// is retired as `failed` rather than looping forever.
async fn reap_stale_sends(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let rescued: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE workflowswift_push_queue \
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
        "UPDATE workflowswift_push_queue \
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
            "workflowswift outbox: rows interrupted too many times retired as failed — they are visible in the console"
        );
    }
    Ok(rescued.len())
}

/// Claims and re-sends at most [`SWEEP_BATCH`] due rows. `FOR UPDATE SKIP LOCKED` plus the
/// conditional status update means two workers (or two app instances) never take the same row.
async fn sweep_once(pool: &PgPool, base_url: &str) -> Result<usize, sqlx::Error> {
    let mut handled = 0usize;
    while handled < SWEEP_BATCH {
        let mut tx = pool.begin().await?;
        let claimed: Option<(Uuid, Uuid, Value, i32, i32, Option<Uuid>, Uuid, String)> =
            sqlx::query_as(
                "SELECT id, tenant_id, payload, attempt, max_attempts, lead_id, event_id, event \
               FROM workflowswift_push_queue \
              WHERE status = 'pending' AND attempt < max_attempts \
                AND (next_retry_at IS NULL OR next_retry_at <= now()) \
              ORDER BY created_at ASC LIMIT 1 FOR UPDATE SKIP LOCKED",
            )
            .fetch_optional(&mut *tx)
            .await?;
        let Some((id, tenant_id, payload, attempt, max_attempts, lead_id, event_id, event)) =
            claimed
        else {
            tx.commit().await?;
            break;
        };
        let taken = sqlx::query(
            "UPDATE workflowswift_push_queue \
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
        handled += 1;

        // A queued event for a workspace that no longer exists has nowhere to go: retire it ONCE
        // with the true reason instead of walking the ladder.
        let tenant_alive: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tenants WHERE id = $1)")
                .bind(tenant_id)
                .fetch_one(pool)
                .await?;
        if !tenant_alive {
            sqlx::query(
                "UPDATE workflowswift_push_queue SET status = 'cancelled', last_error = $2 \
                 WHERE id = $1",
            )
            .bind(id)
            .bind("the workspace was deleted, so this hand-off has nowhere to go")
            .execute(pool)
            .await?;
            continue;
        }

        let occurred_at = payload
            .get("occurred_at")
            .and_then(Value::as_str)
            .map(str::to_string);
        let lead = payload.get("data").map(lead_from_value).unwrap_or_default();
        let outcome = deliver_lead(base_url, &lead, Some(event_id), &event, occurred_at).await;
        match outcome {
            PushOutcome::Pushed => {
                sqlx::query(
                    "UPDATE workflowswift_push_queue \
                        SET status = 'sent', outcome = 'pushed', sent_at = now(), \
                            sending_at = NULL, last_error = NULL \
                      WHERE id = $1",
                )
                .bind(id)
                .execute(pool)
                .await?;
                if let Some(lead_id) = lead_id {
                    tracing::info!(%lead_id, "workflowswift: queued lead delivered (workflow matched)");
                }
            }
            PushOutcome::NoWorkflow => {
                // The destination ACCEPTED the event; no active workflow matched, so it wrote
                // nothing. That is a configuration answer, not a delivery failure — recorded as
                // such, never as a success that hides it.
                sqlx::query(
                    "UPDATE workflowswift_push_queue \
                        SET status = 'sent', outcome = 'no_workflow', sent_at = now(), \
                            sending_at = NULL, \
                            last_error = 'accepted by WorkflowSwift, but no active workflow matches source funnelswift — nothing was written there' \
                      WHERE id = $1",
                )
                .bind(id)
                .execute(pool)
                .await?;
                tracing::info!(
                    "workflowswift: queued event accepted; no active workflow matches source 'funnelswift'"
                );
            }
            PushOutcome::Failed { status, message } => {
                let rejected = matches!(status, Some(401) | Some(403));
                let reason = if rejected {
                    REJECTED_PLAIN.to_string()
                } else {
                    message.chars().take(500).collect::<String>()
                };
                let attempted = attempt + 1;
                if rejected {
                    // Credential refusal: keep retrying at the 6h ceiling, spend no attempts.
                    sqlx::query(
                        "UPDATE workflowswift_push_queue \
                            SET status = 'pending', attempt = GREATEST(attempt - 1, 0), \
                                sending_at = NULL, last_error = $2, \
                                next_retry_at = now() + make_interval(secs => $3) \
                          WHERE id = $1",
                    )
                    .bind(id)
                    .bind(&reason)
                    .bind(crate::coreswift::PUSH_LADDER_SECS[4] as f64)
                    .execute(pool)
                    .await?;
                    tracing::warn!(%tenant_id, queue_row = %id, "workflowswift outbox: {reason}");
                } else if attempted >= max_attempts {
                    sqlx::query(
                        "UPDATE workflowswift_push_queue \
                            SET status = 'failed', sending_at = NULL, last_error = $2 \
                          WHERE id = $1",
                    )
                    .bind(id)
                    .bind(&reason)
                    .execute(pool)
                    .await?;
                    tracing::error!(
                        %tenant_id,
                        queue_row = %id,
                        "workflowswift outbox: giving up after {attempted} attempts — {reason}"
                    );
                } else {
                    let delay = crate::coreswift::ladder_delay_after_failure(attempted);
                    sqlx::query(
                        "UPDATE workflowswift_push_queue \
                            SET status = 'pending', sending_at = NULL, last_error = $2, \
                                next_retry_at = now() + make_interval(secs => $3) \
                          WHERE id = $1",
                    )
                    .bind(id)
                    .bind(&reason)
                    .bind(delay as f64)
                    .execute(pool)
                    .await?;
                    tracing::warn!(
                        %tenant_id,
                        queue_row = %id,
                        "workflowswift outbox: attempt {attempted}/{max_attempts} failed — {reason} (next in {delay}s)"
                    );
                }
            }
        }
    }
    Ok(handled)
}

/// GET /api/v1/integrations/workflowswift/events — the per-event delivery state.
///
/// WHY (F-C): "did this lead reach my automation, and if not, why" has to be answerable from the
/// console, not by reading the app log. Tenant-scoped by the caller's session, newest first, with
/// the ladder attempt and the destination's own last_error.
pub async fn workflowswift_events(
    auth: AuthUser,
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tenant_id = Uuid::parse_str(&auth.tenant_id)
        .map_err(|_| AppError::BadRequest("Invalid tenant".into()))?;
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
                    'event', event,
                    'status', status,
                    'outcome', outcome,
                    'attempt', attempt,
                    'max_attempts', max_attempts,
                    'next_retry_at', next_retry_at,
                    'last_error', last_error,
                    'created_at', created_at,
                    'sent_at', sent_at)
           FROM workflowswift_push_queue
          WHERE tenant_id = $1
          ORDER BY created_at DESC, id DESC
          LIMIT $2",
    )
    .bind(tenant_id)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::Database)?;

    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflowswift_push_queue \
          WHERE tenant_id = $1 AND status IN ('pending', 'sending')",
    )
    .bind(tenant_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    let failed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflowswift_push_queue \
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
        "ladder": crate::coreswift::PUSH_LADDER_SECS,
        "max_attempts": PUSH_MAX_ATTEMPTS,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unconfigured_target_is_reported_not_faked() {
        let out = deliver_lead("", &LeadPush::default(), None, "lead.captured", None).await;
        match out {
            PushOutcome::Failed { status, message } => {
                assert_eq!(status, None);
                assert!(message.contains("not connected"), "{message}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn unreachable_target_is_reported_not_faked() {
        // Port 1 is never listening: the transport error arm, deterministic.
        let out = deliver_lead(
            "http://127.0.0.1:1",
            &LeadPush::default(),
            None,
            "lead.captured",
            None,
        )
        .await;
        match out {
            PushOutcome::Failed { status, message } => {
                assert_eq!(status, None, "a transport failure has no upstream status");
                assert!(message.contains("unreachable"), "{message}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn name_splits_on_the_first_space() {
        assert_eq!(
            split_name("Ada Lovelace King"),
            ("Ada".to_string(), "Lovelace King".to_string())
        );
        assert_eq!(split_name(""), ("".to_string(), "".to_string()));
    }
}
