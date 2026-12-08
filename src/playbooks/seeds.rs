//! The three STARTER playbooks, written from what the fleet already runs.
//!
//! They exist so a workspace does not face an empty library and a blank document: each one is a
//! complete, valid record built on an event source that is already live somewhere in the stack.
//! They arrive SWITCHED OFF — a new workspace reads them, edits them, and presses on. Nobody's
//! customers receive a message because a workspace was created.
//!
//! Ownership of every piece stays where it is: the page and the checkout are Mintbird and
//! PopLinks/PageSprout (we consume their `checkout.abandoned`), SMS is MissedCall, the calendar that
//! knows a booking was missed is CoreSwift's. Each playbook below names the event it waits for and
//! the channel it sends over — nothing more.

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppResult;
use crate::playbooks::store;

/// The three starter documents, in the order the library shows them.
pub fn starter_docs() -> Vec<Value> {
    vec![
        // ------------------------------------------------------------------------------------
        // (a) Checkout recovery. The checkout belongs to the page/checkout owner; this playbook
        // starts when their event arrives and stops the moment a purchase does.
        json!({
            "schema_version": 1,
            "name": "Checkout recovery",
            "goal": {"metric": "recovered_revenue_cents", "target": 100000, "label": "Recovered revenue (30 days)"},
            "audience": {"all": [{"field": "has_email", "op": "eq", "value": "true"}]},
            "trigger": {"event": "checkout.abandoned"},
            "steps": [
                {"key": "wait15", "kind": "wait", "minutes": 15},
                {"key": "nudge-email", "kind": "send", "channel": "email",
                 "template": "playbook_recovery"},
                {"key": "wait23h", "kind": "wait", "minutes": 1380},
                {"key": "nudge-sms", "kind": "send", "channel": "sms",
                 "template": "playbook_recovery_sms"}
            ],
            "stop_conditions": ["purchase", "opt_out", "reply", "manual"],
            "variants": [
                {"key": "A", "weight": 50, "note": "reminder of the item"},
                {"key": "B", "weight": 50, "note": "offer to help / answer a question"}
            ],
            "learnings": {}
        }),
        // ------------------------------------------------------------------------------------
        // (b) Missed-call text-back + follow-up. The call itself arrives from the phone system
        // (MissedCall); the text is MissedCall's channel and stays inert until a workspace
        // connects one, and the follow-up email goes through this app's own sender.
        json!({
            "schema_version": 1,
            "name": "Missed call text-back",
            "goal": {"metric": "bookings", "target": 10, "label": "Bookings booked after a missed call"},
            "audience": {"all": [{"field": "has_phone", "op": "eq", "value": "true"}]},
            "trigger": {"event": "call.missed"},
            "steps": [
                {"key": "text-back", "kind": "send", "channel": "sms",
                 "template": "playbook_missed_call"},
                {"key": "wait2h", "kind": "wait", "minutes": 120},
                {"key": "follow-up", "kind": "send", "channel": "email",
                 "template": "playbook_missed_call_followup"}
            ],
            "stop_conditions": ["purchase", "opt_out", "reply", "manual", "booking"],
            "variants": [],
            "learnings": {}
        }),
        // ------------------------------------------------------------------------------------
        // (c) Demo / quote no-show re-book. The booking lives in CoreSwift's calendar; a no-show
        // event names the person, and the playbook tries once same-day and once tomorrow.
        json!({
            "schema_version": 1,
            "name": "No-show re-book",
            "goal": {"metric": "bookings", "target": 5, "label": "Appointments re-booked"},
            "audience": {"all": [{"field": "has_email", "op": "eq", "value": "true"}]},
            "trigger": {"event": "booking.no_show"},
            "steps": [
                {"key": "same-day", "kind": "send", "channel": "email",
                 "template": "playbook_no_show"},
                {"key": "wait1d", "kind": "wait", "minutes": 1440},
                {"key": "next-day", "kind": "send", "channel": "email",
                 "template": "playbook_no_show_second"}
            ],
            "stop_conditions": ["purchase", "opt_out", "reply", "manual", "booking"],
            "variants": [
                {"key": "A", "weight": 50, "note": "offer the next open slot"},
                {"key": "B", "weight": 50, "note": "ask whether a call is better than a demo"}
            ],
            "learnings": {}
        }),
    ]
}

/// Create the starter library in a workspace that has no playbooks yet. Idempotent: a workspace
/// that already has a playbook is left exactly as it is, and the same name is never created twice.
pub async fn ensure(pool: &PgPool, tenant: Uuid) -> AppResult<usize> {
    let existing: i64 = sqlx::query_scalar("SELECT count(*) FROM playbooks WHERE tenant_id = $1")
        .bind(tenant)
        .fetch_one(pool)
        .await?;
    if existing > 0 {
        return Ok(0);
    }
    let mut created = 0usize;
    for d in starter_docs() {
        match store::create(pool, tenant, &d, "starter-library").await {
            Ok(_) => created += 1,
            Err(e) => {
                // A seed that cannot be written must never stop the customer's own work.
                tracing::warn!(error = %e, "starter playbook could not be created");
            }
        }
    }
    Ok(created)
}
