//! The playbook DOCUMENT: one JSON record that a workspace edits without a deploy.
//!
//! Shape (schema_version 1):
//!
//! ```json
//! {
//!   "schema_version": 1,
//!   "name": "Checkout recovery",
//!   "goal": { "metric": "recovered_revenue_cents", "target": 100000 },
//!   "audience": { "all": [ { "field": "source", "op": "eq", "value": "poplinks" } ] },
//!   "trigger": { "event": "checkout.abandoned" },
//!   "steps": [
//!     { "key": "w15",   "kind": "wait", "minutes": 15 },
//!     { "key": "nudge", "kind": "send", "channel": "email", "template": "playbook_recovery" },
//!     { "key": "w23h",  "kind": "wait", "minutes": 1380 },
//!     { "key": "sms1",  "kind": "send", "channel": "sms", "template": "playbook_recovery_sms" }
//!   ],
//!   "stop_conditions": ["purchase", "opt_out", "reply", "manual"],
//!   "variants": [ { "key": "A", "weight": 50 }, { "key": "B", "weight": 50 } ],
//!   "learnings": {}
//! }
//! ```
//!
//! The rules this module enforces, and why each one exists:
//!
//! * **ONE goal.** A playbook with two goals cannot be scored, and "it also improves retention" is
//!   how a recovery flow quietly becomes a newsletter.
//! * **STOP CONDITIONS ARE MANDATORY** — purchase, opt-out, reply, manual. A recovery flow without
//!   them nags a customer who already bought, which is worse than sending nothing. A save that
//!   drops any of the four is refused with a sentence the console can show.
//! * **Every send names a channel and a template. Every wait has a duration.** A step that names
//!   neither is a step nothing can execute.
//! * **Audience is a RULE, never a pasted list**, so membership maintains itself.
//!
//! Nothing here talks to a database or a network: it is pure validation, so the same function
//! guards the console, the API key, the MCP door and the seed loader.

use serde_json::{Map, Value};

/// The ONE metric vocabulary. A metric outside this list cannot be scored by the ledger read, so
/// accepting it would create a playbook whose result is permanently blank.
pub const GOAL_METRICS: &[&str] = &[
    "recovered_revenue_cents",
    "recovered_orders",
    "purchases",
    "bookings",
    "replies",
];

/// The four mandatory stop conditions (skill marketing-strategy-playbooks: "stop conditions are
/// mandatory — purchase, opt-out, reply, manual exit").
pub const MANDATORY_STOPS: &[&str] = &["purchase", "opt_out", "reply", "manual"];

/// The channels a send may name. Email is this app's own sender. SMS is MissedCall's — it is
/// configured per workspace and, until it is, the step fails in words rather than silently
/// pretending to text somebody.
pub const CHANNELS: &[&str] = &["email", "sms"];

/// Field a condition may read. `payload:<key>` addresses anything the event carried (order value,
/// product, page), which is how a playbook branches on real event content without new code.
const CONDITION_FIELDS: &[&str] = &[
    "source",
    "event",
    "tag",
    "email_domain",
    "has_email",
    "has_phone",
    "name",
];

const CONDITION_OPS: &[&str] = &["eq", "ne", "contains", "has", "missing", "gte", "lte"];

/// A validated playbook. Only the pieces the runner and the list screen need are lifted out of the
/// document; the full record is kept so a save never loses a field a later release adds.
#[derive(Debug, Clone)]
pub struct Doc {
    pub raw: Value,
    pub name: String,
    pub goal_metric: String,
    pub goal_target: f64,
    /// The event type that enrols somebody.
    pub trigger_event: String,
    /// Flattened SEND steps: (position in the document, step, minutes of waiting that precede it).
    pub sends: Vec<SendStep>,
    pub stop_conditions: Vec<String>,
    pub variants: Vec<Value>,
    pub learnings: Value,
}

/// One send step, with the wait that precedes it already resolved to a delay in minutes.
#[derive(Debug, Clone)]
pub struct SendStep {
    pub index: usize,
    pub key: String,
    pub delay_minutes: i64,
    pub channel: String,
    pub template: String,
    pub variant: Option<String>,
    /// Conditions that must ALL hold at send time (the branch). Empty = always send.
    pub when: Vec<Value>,
}

/// A refusal a console can show verbatim: it names the field and what is wrong with it.
pub type Refusal = String;

fn refuse(msg: impl Into<String>) -> Refusal {
    msg.into()
}

fn text_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim)
}

/// Parse and validate one playbook document. The FIRST problem is returned as a sentence: a save
/// is all-or-nothing, and an operator reads one line, not a wall.
pub fn parse(doc: &Value) -> Result<Doc, Refusal> {
    let obj = doc
        .as_object()
        .ok_or_else(|| refuse("The playbook must be a JSON object."))?;

    let name = text_at(doc, "name")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| refuse("Give the playbook a name."))?
        .to_string();
    if name.chars().count() > 120 {
        return Err(refuse("A playbook name can be at most 120 characters."));
    }

    // ---- goal: exactly one metric and one positive target -------------------------------
    let goal = obj
        .get("goal")
        .and_then(Value::as_object)
        .ok_or_else(|| refuse("A playbook needs a goal: one metric and one target."))?;
    // Two spellings are accepted, and only these two: the readable
    // `{ "metric": "<name>", "target": <number> }` and the short `{ "<name>": <number> }`.
    // Both describe ONE metric; anything that names two is refused.
    let goal_metric = if let Some(m) = goal
        .get("metric")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let extra: Vec<&str> = goal
            .keys()
            .filter(|k| {
                !matches!(k.as_str(), "metric" | "target" | "label")
                    && goal.get(*k).map(|v| !v.is_null()).unwrap_or(false)
            })
            .map(String::as_str)
            .collect();
        if !extra.is_empty() {
            return Err(refuse(format!(
                "A playbook scores ONE metric, and this goal also names {}. Remove it.",
                extra.join(", ")
            )));
        }
        m.to_string()
    } else {
        let metrics: Vec<&str> = goal
            .keys()
            .filter(|k| {
                k.as_str() != "label" && goal.get(*k).map(|v| !v.is_null()).unwrap_or(false)
            })
            .map(String::as_str)
            .collect();
        if metrics.len() != 1 {
            return Err(refuse(
                "A playbook scores ONE metric. Name a single metric and its target in \"goal\".",
            ));
        }
        metrics[0].to_string()
    };
    if !GOAL_METRICS.contains(&goal_metric.as_str()) {
        return Err(refuse(format!(
            "\"{goal_metric}\" is not a metric this app can score. Use one of: {}.",
            GOAL_METRICS.join(", ")
        )));
    }
    let goal_target = goal
        .get("target")
        .or_else(|| goal.get(&goal_metric))
        .and_then(Value::as_f64)
        .ok_or_else(|| {
            refuse(format!(
                "The goal \"{goal_metric}\" needs a number as its target."
            ))
        })?;
    if goal_target <= 0.0 || goal_target.is_nan() {
        return Err(refuse(
            "The goal target must be greater than zero — a target of nothing cannot be beaten.",
        ));
    }

    // ---- audience: a saved rule ---------------------------------------------------------
    let audience = obj
        .get("audience")
        .ok_or_else(|| refuse("A playbook needs an audience rule (\"audience\")."))?;
    validate_rule(audience, "audience")?;

    // ---- trigger ------------------------------------------------------------------------
    let trigger = obj
        .get("trigger")
        .and_then(Value::as_object)
        .ok_or_else(|| refuse("A playbook needs a trigger: { \"event\": \"<event type>\" }."))?;
    let trigger_event = trigger
        .get("event")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| refuse("The trigger must name the event type that starts the playbook."))?
        .to_string();
    if trigger_event.chars().count() > 80 {
        return Err(refuse("An event type can be at most 80 characters."));
    }

    // ---- steps: trigger -> wait -> branch -> channel+template -> exit ---------------------
    let steps = obj
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| refuse("A playbook needs a list of steps."))?;
    if steps.is_empty() {
        return Err(refuse("A playbook needs at least one step."));
    }
    let mut sends: Vec<SendStep> = Vec::new();
    let mut pending_wait: i64 = 0;
    for (i, step) in steps.iter().enumerate() {
        let kind = text_at(step, "kind").unwrap_or("");
        match kind {
            "wait" => {
                let minutes = step.get("minutes").and_then(Value::as_i64).ok_or_else(|| {
                    refuse(format!(
                        "Step {} is a wait but gives no \"minutes\".",
                        i + 1
                    ))
                })?;
                if !(0..=43_200).contains(&minutes) {
                    return Err(refuse(format!(
                        "Step {} waits {minutes} minutes — a wait must be between 0 and 43200 (30 days).",
                        i + 1
                    )));
                }
                pending_wait += minutes;
            }
            "send" => {
                let channel = text_at(step, "channel").unwrap_or("").to_lowercase();
                if !CHANNELS.contains(&channel.as_str()) {
                    return Err(refuse(format!(
                        "Step {} sends over \"{channel}\" — the channels this app can send are: {}.",
                        i + 1,
                        CHANNELS.join(", ")
                    )));
                }
                let template = text_at(step, "template")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        refuse(format!(
                            "Step {} sends a message but names no \"template\".",
                            i + 1
                        ))
                    })?;
                if template.chars().count() > 64 {
                    return Err(refuse(format!(
                        "Step {} names a template longer than 64 characters.",
                        i + 1
                    )));
                }
                let when = match step.get("when") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(rule) => {
                        validate_rule(rule, &format!("step {} \"when\"", i + 1))?;
                        rule.get("all")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default()
                    }
                };
                sends.push(SendStep {
                    index: i,
                    key: text_at(step, "key")
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("step{}", i + 1)),
                    delay_minutes: pending_wait,
                    channel,
                    template: template.to_string(),
                    variant: text_at(step, "variant").map(str::to_string),
                    when,
                });
                pending_wait = 0;
            }
            other => {
                return Err(refuse(format!(
                    "Step {} is \"{other}\" — a step is either \"wait\" or \"send\".",
                    i + 1
                )))
            }
        }
    }
    if sends.is_empty() {
        return Err(refuse(
            "A playbook needs at least one \"send\" step — waits alone never reach anybody.",
        ));
    }

    // ---- stop conditions: MANDATORY, all four -------------------------------------------
    let stop_conditions = obj
        .get("stop_conditions")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            refuse(
                "Stop conditions are required. A playbook must stop on purchase, opt-out, reply \
                 and manual exit.",
            )
        })?
        .iter()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .collect::<Vec<String>>();
    let missing: Vec<&str> = MANDATORY_STOPS
        .iter()
        .copied()
        .filter(|s| !stop_conditions.iter().any(|c| c == s))
        .collect();
    if !missing.is_empty() {
        return Err(refuse(format!(
            "Stop conditions are mandatory: this playbook is missing {}. A recovery message that \
             does not stop on {} will nag somebody who already acted.",
            missing.join(", "),
            missing.join(", ")
        )));
    }

    // ---- variants + learnings ------------------------------------------------------------
    let variants = match obj.get("variants") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(_) => return Err(refuse("\"variants\" must be a list.")),
    };
    let learnings = obj
        .get("learnings")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));

    Ok(Doc {
        raw: doc.clone(),
        name,
        goal_metric,
        goal_target,
        trigger_event,
        sends,
        stop_conditions,
        variants,
        learnings,
    })
}

/// A rule is `{ "all": [conditions], "any": [conditions] }`; either side may be empty, but a rule
/// with neither is not a rule — it would silently mean "everybody".
pub fn validate_rule(rule: &Value, label: &str) -> Result<(), Refusal> {
    let obj = rule
        .as_object()
        .ok_or_else(|| refuse(format!("The {label} must be a rule object.")))?;
    let mut total = 0usize;
    for side in ["all", "any"] {
        let Some(list) = obj.get(side) else { continue };
        let list = list
            .as_array()
            .ok_or_else(|| refuse(format!("The {label} \"{side}\" must be a list.")))?;
        for cond in list {
            validate_condition(cond, label)?;
            total += 1;
        }
    }
    if total == 0 {
        return Err(refuse(format!(
            "The {label} rule is empty — it would match everybody. Name at least one condition."
        )));
    }
    Ok(())
}

fn validate_condition(cond: &Value, label: &str) -> Result<(), Refusal> {
    let obj = cond
        .as_object()
        .ok_or_else(|| refuse(format!("Every condition in the {label} must be an object.")))?;
    let field = obj
        .get("field")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| refuse(format!("A condition in the {label} names no \"field\".")))?;
    let known = CONDITION_FIELDS.contains(&field)
        || field
            .strip_prefix("payload:")
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false);
    if !known {
        return Err(refuse(format!(
            "The {label} reads \"{field}\", which this app does not know. Use one of {} or \
             payload:<key>.",
            CONDITION_FIELDS.join(", ")
        )));
    }
    let op = obj
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("eq")
        .to_lowercase();
    if !CONDITION_OPS.contains(&op.as_str()) {
        return Err(refuse(format!(
            "The {label} uses the operator \"{op}\". Use one of: {}.",
            CONDITION_OPS.join(", ")
        )));
    }
    // `has`/`missing`/`has_email`/`has_phone` need no value; everything else does.
    let needs_value = !matches!(op.as_str(), "has" | "missing");
    if needs_value && obj.get("value").is_none() {
        return Err(refuse(format!(
            "The {label} condition on \"{field}\" uses \"{op}\" but gives no \"value\"."
        )));
    }
    Ok(())
}

/// The slug a playbook is addressed by. Derived from the name so a save is one field shorter, and
/// stable across edits of anything but the name.
pub fn slug_of(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = false;
    for ch in name.chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "playbook".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({
            "schema_version": 1,
            "name": "Checkout recovery",
            "goal": {"metric": "recovered_revenue_cents", "target": 100000},
            "audience": {"all": [{"field": "source", "op": "eq", "value": "poplinks"}]},
            "trigger": {"event": "checkout.abandoned"},
            "steps": [
                {"key": "w", "kind": "wait", "minutes": 15},
                {"key": "n", "kind": "send", "channel": "email", "template": "playbook_recovery"}
            ],
            "stop_conditions": ["purchase", "opt_out", "reply", "manual"],
            "variants": [],
            "learnings": {}
        })
    }

    #[test]
    fn a_complete_playbook_parses() {
        let doc = parse(&base()).expect("valid");
        assert_eq!(doc.goal_metric, "recovered_revenue_cents");
        assert_eq!(doc.sends.len(), 1);
        assert_eq!(doc.sends[0].delay_minutes, 15);
        assert_eq!(doc.trigger_event, "checkout.abandoned");
    }

    #[test]
    fn a_missing_stop_condition_is_refused() {
        let mut v = base();
        v["stop_conditions"] = json!(["purchase", "opt_out", "manual"]);
        let err = parse(&v).unwrap_err();
        assert!(err.contains("reply"), "{err}");
    }

    #[test]
    fn two_goals_are_refused() {
        let mut v = base();
        v["goal"] = json!({"recovered_revenue_cents": 1, "bookings": 2});
        assert!(parse(&v).unwrap_err().contains("ONE metric"));
    }

    #[test]
    fn waits_alone_are_refused() {
        let mut v = base();
        v["steps"] = json!([{"kind": "wait", "minutes": 5}]);
        assert!(parse(&v).unwrap_err().contains("send"));
    }

    #[test]
    fn an_unknown_channel_is_refused() {
        let mut v = base();
        v["steps"] = json!([{"kind": "send", "channel": "carrier-pigeon", "template": "x"}]);
        assert!(parse(&v).unwrap_err().contains("channels"));
    }

    #[test]
    fn an_empty_audience_is_refused() {
        let mut v = base();
        v["audience"] = json!({"all": []});
        assert!(parse(&v).unwrap_err().contains("everybody"));
    }

    #[test]
    fn the_wait_before_a_send_accumulates() {
        let mut v = base();
        v["steps"] = json!([
            {"kind": "wait", "minutes": 10},
            {"kind": "wait", "minutes": 5},
            {"kind": "send", "channel": "email", "template": "t1"},
            {"kind": "wait", "minutes": 60},
            {"kind": "send", "channel": "sms", "template": "t2"}
        ]);
        let doc = parse(&v).unwrap();
        assert_eq!(doc.sends[0].delay_minutes, 15);
        assert_eq!(doc.sends[1].delay_minutes, 60);
    }

    #[test]
    fn slugs_are_stable_and_url_safe() {
        assert_eq!(slug_of("Checkout recovery"), "checkout-recovery");
        assert_eq!(
            slug_of("  Missed call  / text-back "),
            "missed-call-text-back"
        );
    }
}
