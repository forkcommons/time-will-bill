//! The rules of workflows, as the old `app/routes/workflow_helpers.py` and
//! `app/services/workflow_engine.py`: the trigger and action types, the parsing of form or JSON
//! fields, the condition operators and the `{{path}}` templates.

use serde_json::{Map, Value, json};
use twb_core::{Error, Result};

/// The old `get_trigger_types()`.
pub const TRIGGER_TYPES: [(&str, &str); 8] = [
    ("task_status_change", "Task Status Changes"),
    ("task_created", "Task Created"),
    ("task_completed", "Task Completed"),
    ("time_logged", "Time Logged"),
    ("deadline_approaching", "Deadline Approaching"),
    ("budget_threshold", "Budget Threshold Reached"),
    ("invoice_created", "Invoice Created"),
    ("invoice_paid", "Invoice Paid"),
];

/// The old `get_action_types()`.
pub const ACTION_TYPES: [(&str, &str); 8] = [
    ("log_time", "Log Time Entry"),
    ("send_notification", "Send Notification"),
    ("update_status", "Update Status"),
    ("assign_task", "Assign Task"),
    ("create_task", "Create Task"),
    ("update_project", "Update Project"),
    ("send_email", "Send Email"),
    ("webhook", "Trigger Webhook"),
];

pub fn trigger_label(value: &str) -> Option<&'static str> {
    TRIGGER_TYPES
        .iter()
        .find(|(id, _)| *id == value)
        .map(|(_, label)| *label)
}

pub fn action_label(value: &str) -> Option<&'static str> {
    ACTION_TYPES
        .iter()
        .find(|(id, _)| *id == value)
        .map(|(_, label)| *label)
}

/// The fields that the old `parse_workflow_form_data` returns.
#[derive(Debug, Clone)]
pub struct Parsed {
    pub name: Option<String>,
    pub description: Option<String>,
    pub trigger_type: Option<String>,
    pub trigger_conditions: Value,
    pub actions: Value,
    pub enabled: bool,
    /// `false` when the key was not sent at all (the builder keeps the stored value).
    pub enabled_present: bool,
    pub priority: i64,
    /// `false` when the key was absent, null or empty (the builder keeps the stored value).
    pub priority_present: bool,
}

fn as_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// `enabled`: true for a bool, or a text in true/1/on/yes (as the old form parser).
pub fn enabled_of(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::String(s) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "on" | "yes"
        ),
        Value::Number(n) => n.as_i64().is_some_and(|v| v != 0),
        Value::Null => false,
        other => !other.is_null(),
    }
}

/// A JSON field from the form or body: text is read as JSON, null is empty, a single value is
/// wrapped in a list. An array stays as it is.
pub fn list_field(value: Option<&Value>, field: &str) -> Result<Value> {
    let parsed = match value {
        None | Some(Value::Null) => json!([]),
        Some(Value::String(text)) => {
            if text.trim().is_empty() {
                json!([])
            } else {
                serde_json::from_str::<Value>(text)
                    .map_err(|_| Error::field(field, format!("Enter valid JSON in {field}.")))?
            }
        }
        Some(other) => other.clone(),
    };
    Ok(match parsed {
        Value::Array(_) => parsed,
        Value::Null => json!([]),
        other if is_truthy(&other) => Value::Array(vec![other]),
        _ => json!([]),
    })
}

pub fn parse(data: &Map<String, Value>) -> Result<Parsed> {
    let enabled_present = data.contains_key("enabled");
    let enabled = match data.get("enabled") {
        None => true,
        Some(value) => enabled_of(value),
    };
    let priority_present = match data.get("priority") {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(_) => true,
    };
    let priority = match data.get("priority") {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    let trigger_conditions = list_field(data.get("trigger_conditions"), "trigger_conditions")?;
    let actions = list_field(data.get("actions"), "actions")?;
    let description = match data.get("description") {
        None | Some(Value::Null) => None,
        Some(value) => as_text(value)
            .map(|text| text.trim().to_owned())
            .filter(|t| !t.is_empty()),
    };
    Ok(Parsed {
        name: data
            .get("name")
            .and_then(as_text)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        description,
        trigger_type: data
            .get("trigger_type")
            .and_then(as_text)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        trigger_conditions,
        actions,
        enabled,
        enabled_present,
        priority,
        priority_present,
    })
}

/// Removes every price or cost key that the person may not see, at every depth, from a value
/// that was parsed from text (`actions` or `trigger_conditions` sent as a JSON string).
pub fn strip_hidden_money(
    value: &mut Value,
    see_prices: bool,
    see_costs: bool,
    price_keys: &[&str],
    cost_keys: &[&str],
) {
    match value {
        Value::Object(map) => {
            map.retain(|key, _| {
                (see_prices || !price_keys.contains(&key.as_str()))
                    && (see_costs || !cost_keys.contains(&key.as_str()))
            });
            for child in map.values_mut() {
                strip_hidden_money(child, see_prices, see_costs, price_keys, cost_keys);
            }
        }
        Value::Array(list) => {
            for child in list {
                strip_hidden_money(child, see_prices, see_costs, price_keys, cost_keys);
            }
        }
        _ => {}
    }
}

/// The old `_evaluate_conditions`: every condition must hold, and its field must be present.
pub fn evaluate_conditions(conditions: &Value, event_data: &Value) -> Result<bool> {
    let Some(list) = conditions.as_array() else {
        return Ok(conditions.is_null());
    };
    for condition in list {
        let Some(obj) = condition.as_object() else {
            return Ok(false);
        };
        let field = obj.get("field").and_then(Value::as_str).unwrap_or("");
        let operator = obj.get("operator").and_then(Value::as_str).unwrap_or("");
        let expected = obj.get("value").cloned().unwrap_or(Value::Null);
        let Some(data) = event_data.as_object() else {
            return Ok(false);
        };
        let Some(actual) = data.get(field) else {
            return Ok(false);
        };
        if !compare_values(actual, operator, &expected)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A number as a float for comparison with another number (1 and 1.0 are equal, as in Python).
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_i64().map(|v| v as f64))
}

pub fn values_equal(a: &Value, b: &Value) -> bool {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// Python's truth test, for `contains` and for the single-value list fields.
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The old `str(value)` for the text of a template or of `contains`.
fn py_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// The old `_compare_values`. An unknown operator is false; comparing values that have no order
/// together is an error (as Python's TypeError), which fails the run as before.
pub fn compare_values(actual: &Value, operator: &str, expected: &Value) -> Result<bool> {
    match operator {
        "==" => Ok(values_equal(actual, expected)),
        "!=" => Ok(!values_equal(actual, expected)),
        ">" | ">=" | "<" | "<=" => {
            let ordering = match (actual, expected) {
                (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                _ => match (number(actual), number(expected)) {
                    (Some(a), Some(b)) => a.partial_cmp(&b),
                    _ => {
                        return Err(Error::invalid(format!(
                            "Cannot compare {} with {}",
                            kind(actual),
                            kind(expected)
                        )));
                    }
                },
            };
            let Some(ordering) = ordering else {
                return Ok(false);
            };
            Ok(match operator {
                ">" => ordering.is_gt(),
                ">=" => ordering.is_ge(),
                "<" => ordering.is_lt(),
                _ => ordering.is_le(),
            })
        }
        "in" => Ok(match expected.as_array() {
            Some(list) => list.iter().any(|item| values_equal(actual, item)),
            None => false,
        }),
        "not_in" => Ok(match expected.as_array() {
            Some(list) => !list.iter().any(|item| values_equal(actual, item)),
            None => true,
        }),
        "contains" => Ok(if is_truthy(actual) {
            py_str(actual).contains(&py_str(expected))
        } else {
            false
        }),
        other => {
            tracing::warn!("Unknown workflow operator: {other}");
            Ok(false)
        }
    }
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a yes/no value",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// The old `_resolve_template`: replaces `{{path.to.value}}` from the event data. A path that is
/// not there stays as it is; a null becomes empty text; a value that is not text stays as it is.
pub fn resolve_template(value: &Value, context: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(resolve_text(text, context)),
        other => other.clone(),
    }
}

pub fn resolve_text(text: &str, context: &Value) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let path = after[..end].trim();
        out.push_str(&lookup(path, context));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn lookup(path: &str, context: &Value) -> String {
    let mut current = context;
    for part in path.split('.') {
        let part = part.trim();
        match current {
            Value::Object(map) => match map.get(part) {
                Some(next) => current = next,
                None => return format!("{{{{{path}}}}}"),
            },
            Value::Array(list) => match part.parse::<usize>().ok().and_then(|i| list.get(i)) {
                Some(next) => current = next,
                None => return format!("{{{{{path}}}}}"),
            },
            _ => return format!("{{{{{path}}}}}"),
        }
    }
    match current {
        Value::Null => String::new(),
        other => py_str(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> Map<String, Value> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn form_fields_are_read_as_before() {
        let parsed = parse(&body(
            r#"{"name":" T ","description":" d ","trigger_type":"task_completed","trigger_conditions":"[{\"field\":\"status\",\"operator\":\"==\",\"value\":\"done\"}]","actions":"","enabled":"yes","priority":"7"}"#,
        ))
        .unwrap();
        assert_eq!(parsed.name.as_deref(), Some("T"));
        assert_eq!(parsed.description.as_deref(), Some("d"));
        assert_eq!(parsed.trigger_type.as_deref(), Some("task_completed"));
        assert_eq!(parsed.trigger_conditions.as_array().unwrap().len(), 1);
        assert_eq!(parsed.actions, json!([]));
        assert!(parsed.enabled);
        assert_eq!(parsed.priority, 7);
        assert!(
            !parse(&body(r#"{"enabled":"off","priority":"x"}"#))
                .unwrap()
                .enabled
        );
        assert_eq!(parse(&body(r#"{"priority":"x"}"#)).unwrap().priority, 0);
        assert!(
            parse(&body("{}")).unwrap().enabled,
            "absent enabled is true"
        );
        assert!(parse(&body("{}")).unwrap().name.is_none());
        assert!(parse(&body(r#"{"actions":"{bad"}"#)).is_err());
        let one = parse(&body(r#"{"actions":{"type":"send_notification"}}"#)).unwrap();
        assert_eq!(one.actions.as_array().unwrap().len(), 1);
    }

    #[test]
    fn every_operator_of_the_old_engine() {
        let eq = |a: Value, op: &str, e: Value| compare_values(&a, op, &e).unwrap();
        assert!(eq(json!(5), "==", json!(5.0)));
        assert!(eq(json!("done"), "==", json!("done")));
        assert!(eq(json!(3), "!=", json!(4)));
        assert!(eq(json!(5), ">", json!(4)));
        assert!(eq(json!(5), ">=", json!(5)));
        assert!(eq(json!("b"), ">", json!("a")));
        assert!(eq(json!(1), "<", json!(2)));
        assert!(eq(json!(1), "<=", json!(1)));
        assert!(eq(json!("x"), "in", json!(["x", "y"])));
        assert!(!eq(json!("x"), "in", json!("x")));
        assert!(eq(json!("x"), "not_in", json!(["y"])));
        assert!(eq(json!("x"), "not_in", json!("x")));
        assert!(eq(json!("hello"), "contains", json!("ell")));
        assert!(!eq(json!(""), "contains", json!("ell")));
        assert!(!eq(json!(1), "like", json!(1)));
        assert!(compare_values(&json!("a"), ">", &json!(1)).is_err());
    }

    #[test]
    fn conditions_need_the_field_and_all_hold() {
        let data = json!({"status": "done", "duration_seconds": 120});
        let conditions = json!([
            {"field": "status", "operator": "==", "value": "done"},
            {"field": "duration_seconds", "operator": ">=", "value": 60}
        ]);
        assert!(evaluate_conditions(&conditions, &data).unwrap());
        assert!(
            !evaluate_conditions(
                &json!([{"field": "missing", "operator": "==", "value": 1}]),
                &data
            )
            .unwrap()
        );
        assert!(evaluate_conditions(&json!([]), &data).unwrap());
    }

    #[test]
    fn templates_follow_the_path_in_the_event() {
        let context = json!({"task": {"name": "Fix it", "points": 3}, "n": null});
        assert_eq!(
            resolve_text(
                "{{ task.name }} has {{task.points}} and {{n}} by {{x.y}}",
                &context
            ),
            "Fix it has 3 and  by {{x.y}}"
        );
        assert_eq!(resolve_template(&json!(12), &context), json!(12));
    }
}
