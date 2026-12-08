//! THE RUNNER — the only thing that sends, and it never runs on a request path.
//!
//! One background tick every 30 seconds does four things in order:
//!
//! 1. drain the inbox (apply `received` events: stop, enrol, queue),
//! 2. claim due steps (`FOR UPDATE SKIP LOCKED`, so two workers can never send the same message),
//!    re-check the run's stop state and the step's branch AT SEND TIME, then deliver,
//! 3. rescue a step whose claim died mid-send (back to `pending`, or `failed` at the cap),
//! 4. close a run whose steps are all terminal.
//!
//! The retry ladder is the fleet contract's: 1m, 5m, 30m, 2h, 6h, five attempts, with `last_error`
//! kept per row so the console can say WHY a message did not go. Re-checking the stop state at send
//! time is what makes "stop on purchase" real: a purchase that arrives between the enrolment and the
//! second nudge cancels that nudge instead of apologising for it.

use std::time::Duration;

use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::AppResult;
use crate::playbooks::{channels, doc, inbox, rule};

/// The contract's ladder, in minutes after the attempt that failed.
pub const LADDER_MINUTES: [i64; 5] = [1, 5, 30, 120, 360];

/// A claimed step older than this belongs to a process that is gone.
const STALE_CLAIM_MINUTES: i64 = 10;

/// Start the worker. Called once from `main` beside the other outbox workers.
pub fn spawn_worker(pool: PgPool) {
    tokio::spawn(async move {
        // A first tick shortly after boot drains anything a restart left behind, without waiting
        // a full interval during a deploy window.
        tokio::time::sleep(Duration::from_secs(10)).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match tick_once(&pool).await {
                Ok((events, steps)) if events > 0 || steps > 0 => {
                    tracing::info!(events, steps, "playbook runner: work done");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "playbook runner tick failed"),
            }
        }
    });
}

/// One full pass. Answers (events applied, steps attempted).
pub async fn tick_once(pool: &PgPool) -> AppResult<(usize, usize)> {
    let events = match inbox::process_pending(pool, 50).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "playbook inbox drain failed");
            0
        }
    };
    let steps = run_due_steps(pool).await?;
    reap_stale_claims(pool).await?;
    close_finished_runs(pool).await?;
    Ok((events, steps))
}

/// Claim and attempt every due step.
async fn run_due_steps(pool: &PgPool) -> AppResult<usize> {
    let claimed = sqlx::query(
        "UPDATE playbook_steps s
            SET status = 'sending', sending_at = now(), attempts = s.attempts + 1,
                updated_at = now()
           FROM (SELECT id FROM playbook_steps
                  WHERE status = 'pending'
                    AND due_at <= now()
                    AND (next_attempt_at IS NULL OR next_attempt_at <= now())
                  ORDER BY due_at
                  LIMIT 20
                  FOR UPDATE SKIP LOCKED) c
          WHERE s.id = c.id
          RETURNING s.id, s.run_id, s.tenant_id, s.playbook_id, s.step_index, s.step_key,
                    s.channel, s.template, s.variant, s.attempts, s.max_attempts",
    )
    .fetch_all(pool)
    .await?;

    let mut attempted = 0usize;
    for step in &claimed {
        attempted += 1;
        if let Err(e) = attempt_step(pool, step).await {
            tracing::warn!(error = %e, "playbook step attempt failed");
            let id: Uuid = step.get("id");
            sqlx::query(
                "UPDATE playbook_steps
                    SET status = CASE WHEN attempts >= max_attempts THEN 'failed' ELSE 'pending' END,
                        next_attempt_at = now() + interval '5 minutes',
                        last_error = $2, sending_at = NULL, updated_at = now()
                  WHERE id = $1",
            )
            .bind(id)
            .bind(format!("{e}"))
            .execute(pool)
            .await?;
        }
    }
    Ok(attempted)
}

/// One claimed step, start to finish.
async fn attempt_step(pool: &PgPool, step: &sqlx::postgres::PgRow) -> AppResult<()> {
    let step_id: Uuid = step.get("id");
    let run_id: Uuid = step.get("run_id");
    let tenant: Uuid = step.get("tenant_id");
    let step_index: i32 = step.get("step_index");
    let channel: String = step.get("channel");
    let template: String = step.get("template");
    let attempts: i32 = step.get("attempts");
    let max_attempts: i32 = step.get("max_attempts");

    // Everything needed to decide whether this message may still go out: the run, the playbook and
    // the event that started it.
    let ctx = sqlx::query(
        "SELECT r.status, r.stop_reason, r.subject, r.subject_key, r.playbook_id,
                p.name AS playbook_name, p.doc, p.enabled,
                e.source AS trigger_source, e.event_type AS trigger_event,
                e.payload AS trigger_payload
           FROM playbook_runs r
           JOIN playbooks p ON p.id = r.playbook_id
           LEFT JOIN playbook_events e ON e.id = r.trigger_event_id
          WHERE r.id = $1",
    )
    .bind(run_id)
    .fetch_optional(pool)
    .await?;
    let Some(ctx) = ctx else {
        sqlx::query(
            "UPDATE playbook_steps SET status = 'cancelled', last_error = 'the run no longer exists',
                    sending_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(step_id)
        .execute(pool)
        .await?;
        return Ok(());
    };

    let run_status: String = ctx.get("status");
    if run_status != "active" {
        let why: Option<String> = ctx.get("stop_reason");
        sqlx::query(
            "UPDATE playbook_steps
                SET status = 'cancelled', sending_at = NULL, updated_at = now(),
                    last_error = $2
              WHERE id = $1",
        )
        .bind(step_id)
        .bind(format!(
            "the run stopped ({}) before this step was due — nothing was sent",
            why.unwrap_or_else(|| "stopped".into())
        ))
        .execute(pool)
        .await?;
        return Ok(());
    }

    let document: Value = ctx.get("doc");
    let parsed = doc::parse(&document).map_err(|e| {
        crate::error::AppError::Internal(format!("a stored playbook record is not readable: {e}"))
    })?;

    // The branch is evaluated NOW, not at enrolment: `when` may ask a question that only becomes
    // answerable later (did they reply? do they carry the tag now?).
    if let Some(send) = parsed.sends.iter().find(|s| s.index == step_index as usize) {
        if !send.when.is_empty() {
            let subject: Value = ctx.get("subject");
            let tags = inbox::load_tags(pool, tenant, &subject).await?;
            let facts = rule::Facts {
                source: ctx
                    .get::<Option<String>, _>("trigger_source")
                    .unwrap_or_default(),
                event: ctx
                    .get::<Option<String>, _>("trigger_event")
                    .unwrap_or_default(),
                subject: subject.clone(),
                payload: ctx
                    .get::<Option<Value>, _>("trigger_payload")
                    .unwrap_or(Value::Null),
                tags,
            };
            if !rule::all_hold(&send.when, &facts) {
                sqlx::query(
                    "UPDATE playbook_steps
                        SET status = 'skipped', sending_at = NULL, updated_at = now(),
                            last_error = 'the step''s condition did not apply at send time'
                      WHERE id = $1",
                )
                .bind(step_id)
                .execute(pool)
                .await?;
                complete_if_done(pool, run_id).await?;
                return Ok(());
            }
        }
    }

    let subject: Value = ctx.get("subject");
    let playbook_name: String = ctx.get("playbook_name");
    let payload: Value = ctx
        .get::<Option<Value>, _>("trigger_payload")
        .unwrap_or(Value::Null);

    let result = channels::deliver(
        pool,
        tenant,
        &channel,
        &template,
        &subject,
        &payload,
        &playbook_name,
    )
    .await;

    match result {
        channels::SendResult::Sent { provider_ref } => {
            sqlx::query(
                "UPDATE playbook_steps
                    SET status = 'sent', sent_at = now(), sending_at = NULL, provider_ref = $2,
                        last_error = NULL, updated_at = now()
                  WHERE id = $1",
            )
            .bind(step_id)
            .bind(provider_ref)
            .execute(pool)
            .await?;
        }
        channels::SendResult::Skipped { reason } => {
            sqlx::query(
                "UPDATE playbook_steps
                    SET status = 'skipped', sending_at = NULL, last_error = $2, updated_at = now()
                  WHERE id = $1",
            )
            .bind(step_id)
            .bind(reason)
            .execute(pool)
            .await?;
        }
        channels::SendResult::Failed { error, transient } => {
            let retry = transient && attempts < max_attempts;
            if retry {
                let idx = ((attempts - 1).max(0) as usize).min(LADDER_MINUTES.len() - 1);
                let delay = LADDER_MINUTES[idx];
                sqlx::query(
                    "UPDATE playbook_steps
                        SET status = 'pending', sending_at = NULL, last_error = $2,
                            next_attempt_at = now() + ($3::int * interval '1 minute'),
                            updated_at = now()
                      WHERE id = $1",
                )
                .bind(step_id)
                .bind(&error)
                .bind(delay as i32)
                .execute(pool)
                .await?;
            } else {
                sqlx::query(
                    "UPDATE playbook_steps
                        SET status = 'failed', sending_at = NULL, last_error = $2, updated_at = now()
                      WHERE id = $1",
                )
                .bind(step_id)
                .bind(&error)
                .execute(pool)
                .await?;
            }
        }
    }

    complete_if_done(pool, run_id).await?;
    Ok(())
}

/// Stop one run: cancel everything still queued and record why. Public because the inbox calls it
/// when the opposite event arrives.
pub async fn stop_run(pool: &PgPool, run_id: Uuid, reason: &str) -> AppResult<()> {
    sqlx::query(
        "UPDATE playbook_runs
            SET status = 'stopped', stop_reason = $2, stopped_at = now()
          WHERE id = $1 AND status = 'active'",
    )
    .bind(run_id)
    .bind(reason)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE playbook_steps
            SET status = 'cancelled', sending_at = NULL, updated_at = now(),
                last_error = $2
          WHERE run_id = $1 AND status IN ('pending', 'sending')",
    )
    .bind(run_id)
    .bind(format!(
        "cancelled — the playbook stopped on \"{reason}\" (nothing was sent)"
    ))
    .execute(pool)
    .await?;
    Ok(())
}

/// Close a run whose steps are all terminal.
async fn complete_if_done(pool: &PgPool, run_id: Uuid) -> AppResult<()> {
    sqlx::query(
        "UPDATE playbook_runs r
            SET status = 'completed', stop_reason = 'steps_exhausted', stopped_at = now()
          WHERE r.id = $1 AND r.status = 'active'
            AND NOT EXISTS (
                SELECT 1 FROM playbook_steps s
                 WHERE s.run_id = r.id AND s.status IN ('pending', 'sending')
            )",
    )
    .bind(run_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Sweep every active run once (the tick's housekeeping for runs whose last step settled earlier).
async fn close_finished_runs(pool: &PgPool) -> AppResult<()> {
    sqlx::query(
        "UPDATE playbook_runs r
            SET status = 'completed', stop_reason = 'steps_exhausted', stopped_at = now()
          WHERE r.status = 'active'
            AND NOT EXISTS (
                SELECT 1 FROM playbook_steps s
                 WHERE s.run_id = r.id AND s.status IN ('pending', 'sending')
            )",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// A claim whose process died goes back to `pending` (or `failed` at the cap).
async fn reap_stale_claims(pool: &PgPool) -> AppResult<()> {
    sqlx::query(
        "UPDATE playbook_steps
            SET status = CASE WHEN attempts >= max_attempts THEN 'failed' ELSE 'pending' END,
                next_attempt_at = now() + interval '1 minute',
                sending_at = NULL,
                last_error = COALESCE(last_error, 'the sender stopped mid-attempt (recovered)'),
                updated_at = now()
          WHERE status = 'sending'
            AND sending_at < now() - ($1::int * interval '1 minute')",
    )
    .bind(STALE_CLAIM_MINUTES as i32)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_is_the_contract_ladder() {
        assert_eq!(LADDER_MINUTES, [1, 5, 30, 120, 360]);
    }
}
