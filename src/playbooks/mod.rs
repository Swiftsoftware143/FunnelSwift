//! Strategy-as-data: a playbook is a versioned RECORD the app runs, never a code path.
//!
//! The four pieces, in the order the skill (marketing-strategy-playbooks) says to build them:
//!
//! * [`doc`] — the record: one goal, an audience RULE, steps (trigger -> wait -> branch ->
//!   channel+template -> exit), MANDATORY stop conditions, variants, learnings. Validation only.
//! * [`store`] — saving it, versioning it, and scoring it over the last 30 days.
//! * [`inbox`] — THE EVENT INBOX: one envelope for our own events and for third-party webhooks
//!   (Mintbird / PopLinks / PageSprout checkout events), idempotent on `event_id`.
//! * [`runner`] — the only sender: claims due steps, re-checks the stop state and the branch at
//!   send time, sends through [`channels`], and keeps the retry ladder.
//!
//! What this module deliberately does NOT do: build a page, a cart, a checkout, a scheduler or a
//! content studio. Those are Mintbird, PopLinks/PageSprout, MultiCast and Content Studio. A
//! playbook REFERENCES them by consuming their events and naming a channel; it never duplicates
//! them.

pub mod channels;
pub mod doc;
pub mod inbox;
pub mod runner;
pub mod seeds;
pub mod store;

pub mod rule;

pub use runner::spawn_worker;

/// How a saved playbook is attributed in `playbook_versions.changed_by`.
pub fn actor_label(auth: &crate::auth::middleware::AuthUser) -> String {
    if auth.via_api_key {
        format!("api-key:{}", auth.user_id)
    } else {
        format!("user:{}", auth.user_id)
    }
}
