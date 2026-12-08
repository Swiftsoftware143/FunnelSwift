//! The audience RULE evaluator — "a saved segment RULE, not a pasted list".
//!
//! A rule is `{ "all": [conditions], "any": [conditions] }`, where a condition is
//! `{ "field": ..., "op": ..., "value": ... }`. `all` must hold entirely; `any` needs one. Both
//! sides empty is refused at save time (`doc::validate_rule`), because a rule that names nothing
//! would silently mean "everybody" — the failure mode that turns a recovery flow into a blast.
//!
//! The facts a condition reads come from the EVENT (its source, its payload, the person it is
//! about) plus the workspace's own lead row for that email when one exists (its tags, its source).
//! That is deliberate: the playbook must not need a join written by hand to branch on "this person
//! already carries the `purchased` tag".
//!
//! Pure functions only, so the same code grades an audience at enrolment and a branch at send time.

use serde_json::Value;

/// What a rule is graded against.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// Who reported the event: funnelswift, poplinks, mintbird, ...
    pub source: String,
    /// The event type: checkout.abandoned, purchase.completed, ...
    pub event: String,
    /// The person: { email, phone, name, tags: [...] }.
    pub subject: Value,
    /// Everything the event carried (order value, product, page, ...).
    pub payload: Value,
    /// Tag names, from the event and from the workspace's own lead row.
    pub tags: Vec<String>,
}

impl Facts {
    /// The value a condition's `field` addresses, as text. `None` means "the event does not carry
    /// it", which `has`/`missing` answer and `eq` treats as a miss.
    fn value_of(&self, field: &str) -> Option<String> {
        match field {
            "source" => Some(self.source.clone()),
            "event" => Some(self.event.clone()),
            "has_email" => Some(
                self.subject
                    .get("email")
                    .and_then(Value::as_str)
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
                    .to_string(),
            ),
            "has_phone" => Some(
                self.subject
                    .get("phone")
                    .and_then(Value::as_str)
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
                    .to_string(),
            ),
            "name" => self
                .subject
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string),
            "email_domain" => self
                .subject
                .get("email")
                .and_then(Value::as_str)
                .and_then(|e| e.split_once('@').map(|(_, d)| d.trim().to_lowercase())),
            "tag" => None, // tags are a SET, handled below
            other => {
                let key = other.strip_prefix("payload:")?;
                let from_payload = self.payload.get(key).cloned().or_else(|| {
                    // A second place worth looking is the subject itself (name, tier, ...).
                    self.subject.get(key).cloned()
                })?;
                match from_payload {
                    Value::String(s) => Some(s),
                    Value::Number(n) => Some(n.to_string()),
                    Value::Bool(b) => Some(b.to_string()),
                    Value::Null => None,
                    other => Some(other.to_string()),
                }
            }
        }
    }
}

/// Grade ONE condition.
pub fn condition_holds(cond: &Value, facts: &Facts) -> bool {
    let Some(obj) = cond.as_object() else {
        return false;
    };
    let field = obj.get("field").and_then(Value::as_str).unwrap_or("");
    let op = obj
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("eq")
        .to_lowercase();
    let want = obj.get("value");

    // A tag is a membership test over a set, not a scalar.
    if field == "tag" {
        let Some(want) = want.and_then(Value::as_str) else {
            return false;
        };
        let want = want.trim().to_lowercase();
        let hit = facts.tags.iter().any(|t| t.trim().to_lowercase() == want);
        return match op.as_str() {
            "ne" | "missing" => !hit,
            _ => hit,
        };
    }

    let actual = facts.value_of(field);
    match op.as_str() {
        "has" => actual.is_some(),
        "missing" => actual.is_none(),
        "eq" | "ne" => {
            let Some(want) = want else { return false };
            let want = scalar_text(want);
            let hit = actual
                .as_deref()
                .map(|a| a.trim().eq_ignore_ascii_case(want.trim()))
                .unwrap_or(false);
            if op == "eq" {
                hit
            } else {
                !hit
            }
        }
        "contains" => {
            let Some(want) = want else { return false };
            let want = scalar_text(want).trim().to_lowercase();
            actual
                .as_deref()
                .map(|a| a.to_lowercase().contains(&want))
                .unwrap_or(false)
        }
        "gte" | "lte" => {
            let Some(want) = want.and_then(Value::as_f64) else {
                return false;
            };
            let Some(actual) = actual.as_deref().and_then(|a| a.trim().parse::<f64>().ok()) else {
                return false;
            };
            if op == "gte" {
                actual >= want
            } else {
                actual <= want
            }
        }
        _ => false,
    }
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// Grade a whole rule. An empty rule answers FALSE on purpose: the save path refuses one, and a
/// rule that somehow reached the runner must never enrol everybody.
pub fn rule_matches(rule: &Value, facts: &Facts) -> bool {
    let Some(obj) = rule.as_object() else {
        return false;
    };
    let all = obj.get("all").and_then(Value::as_array);
    let any = obj.get("any").and_then(Value::as_array);
    let all_ok = all
        .map(|list| list.iter().all(|c| condition_holds(c, facts)))
        .unwrap_or(true);
    let any_ok = match any {
        None => true,
        Some(list) if list.is_empty() => true,
        Some(list) => list.iter().any(|c| condition_holds(c, facts)),
    };
    let total = all.map(Vec::len).unwrap_or(0) + any.map(Vec::len).unwrap_or(0);
    total > 0 && all_ok && any_ok
}

/// Grade a list of conditions that must ALL hold (a step's branch).
pub fn all_hold(conds: &[Value], facts: &Facts) -> bool {
    conds.iter().all(|c| condition_holds(c, facts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts() -> Facts {
        Facts {
            source: "poplinks".into(),
            event: "checkout.abandoned".into(),
            subject: json!({"email": "Sam@Example.com", "name": "Sam", "phone": "+13055550100"}),
            payload: json!({"order_value_cents": 12500, "product": "Blue widget"}),
            tags: vec!["vip".into(), "Cart Abandon".into()],
        }
    }

    #[test]
    fn all_conditions_must_hold() {
        let rule = json!({"all": [
            {"field": "source", "op": "eq", "value": "poplinks"},
            {"field": "tag", "op": "ne", "value": "purchased"}
        ]});
        assert!(rule_matches(&rule, &facts()));
        let rule = json!({"all": [
            {"field": "source", "op": "eq", "value": "poplinks"},
            {"field": "tag", "op": "has", "value": "purchased"}
        ]});
        assert!(!rule_matches(&rule, &facts()));
    }

    #[test]
    fn any_needs_one() {
        let rule = json!({"any": [
            {"field": "tag", "op": "has", "value": "purchased"},
            {"field": "email_domain", "op": "eq", "value": "example.com"}
        ]});
        assert!(rule_matches(&rule, &facts()));
    }

    #[test]
    fn payload_numbers_compare() {
        let rule =
            json!({"all": [{"field": "payload:order_value_cents", "op": "gte", "value": 100}]});
        assert!(rule_matches(&rule, &facts()));
        let rule =
            json!({"all": [{"field": "payload:order_value_cents", "op": "gte", "value": 999999}]});
        assert!(!rule_matches(&rule, &facts()));
    }

    #[test]
    fn an_empty_rule_never_matches() {
        assert!(!rule_matches(&json!({"all": []}), &facts()));
        assert!(!rule_matches(&json!({}), &facts()));
    }

    #[test]
    fn presence_conditions() {
        let rule = json!({"all": [{"field": "has_phone", "op": "eq", "value": "true"}]});
        assert!(rule_matches(&rule, &facts()));
        let rule = json!({"all": [{"field": "missing_thing", "op": "has"}]});
        assert!(!rule_matches(&rule, &facts()));
    }
}
