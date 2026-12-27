//! The doors of workflows: the old `/api/workflows` JSON API, the old `/api/v1/workflows`
//! templates and run history, and the clean `/api/v1/` doors that the screens use.

use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Error, Json, Path, Query, Result, User};

use crate::engine;
use crate::rules;
use crate::store::{self, Rule, RuleEdit, TemplateEdit};

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn rule_error_field(data: &Map<String, Value>, key: &str) -> bool {
    data.contains_key(key)
}

/// A parsed rule keeps no price or cost key that its owner may not see, also when the field came
/// as JSON text.
fn strip_parsed_money(c: &Ctx, user: &User, parsed: &mut rules::Parsed) {
    let price_keys = c.app.registry().price_keys();
    let cost_keys = c.app.registry().cost_keys();
    rules::strip_hidden_money(
        &mut parsed.actions,
        user.see_prices(),
        user.see_costs(),
        &price_keys,
        &cost_keys,
    );
    rules::strip_hidden_money(
        &mut parsed.trigger_conditions,
        user.see_prices(),
        user.see_costs(),
        &price_keys,
        &cost_keys,
    );
}

fn created_rule(c: &Ctx, user: &User, data: Map<String, Value>) -> Result<store::NewRule> {
    let mut parsed = rules::parse(&data)?;
    strip_parsed_money(c, user, &mut parsed);
    let name = parsed
        .name
        .ok_or_else(|| Error::field("name", "Workflow name is required"))?;
    let trigger_type = parsed
        .trigger_type
        .ok_or_else(|| Error::field("trigger_type", "Choose a trigger"))?;
    Ok(store::NewRule {
        name,
        description: parsed.description,
        trigger_type,
        trigger_conditions: parsed.trigger_conditions,
        actions: parsed.actions,
        enabled: parsed.enabled,
        priority: parsed.priority,
    })
}

// ==================== Rules API (old /api/workflows) ====================

pub async fn api_list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let rules = c.read(move |r| store::list_for_user(r, id)).await?;
    Ok(Json(json!({"workflows": rules})))
}

pub async fn api_create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let data = object(body);
    let new = created_rule(&c, &user, data)?;
    let rule = c
        .write(move |tx| store::create_rule(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "workflow": rule})),
    ))
}

pub async fn api_get(c: Ctx, Path(workflow_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let rule = c
        .read(move |r| store::visible(r, &user, workflow_id))
        .await?;
    Ok(Json(json!({"workflow": rule})))
}

pub async fn api_update(
    c: Ctx,
    Path(workflow_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let data = object(body);
    let viewer = user.clone();
    let old = c
        .read(move |r| store::visible(r, &viewer, workflow_id))
        .await?;
    let mut parsed = rules::parse(&data)?;
    strip_parsed_money(&c, &user, &mut parsed);
    let mut edit = RuleEdit {
        name: if rule_error_field(&data, "name") {
            Some(parsed.name.clone().unwrap_or_default())
        } else {
            None
        },
        description: if rule_error_field(&data, "description") {
            Some(parsed.description.clone())
        } else {
            None
        },
        trigger_type: if rule_error_field(&data, "trigger_type") {
            Some(parsed.trigger_type.clone().unwrap_or_default())
        } else {
            None
        },
        trigger_conditions: if rule_error_field(&data, "trigger_conditions") {
            if data.get("trigger_conditions").is_some_and(Value::is_null) {
                Some(Value::Null)
            } else {
                Some(parsed.trigger_conditions.clone())
            }
        } else {
            None
        },
        actions: if rule_error_field(&data, "actions") {
            Some(parsed.actions.clone())
        } else {
            None
        },
        enabled: if parsed.enabled_present {
            Some(parsed.enabled)
        } else {
            None
        },
        priority: if parsed.priority_present {
            Some(parsed.priority)
        } else {
            None
        },
    };
    if edit.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        edit.name = Some(old.name.clone());
    }
    if edit
        .trigger_type
        .as_deref()
        .is_some_and(|t| t.trim().is_empty())
    {
        edit.trigger_type = None;
    }
    let rule = c
        .write(move |tx| store::update_rule(tx, &user, workflow_id, edit))
        .await?;
    Ok(Json(json!({"success": true, "workflow": rule})))
}

pub async fn api_delete(c: Ctx, Path(workflow_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_rule(tx, &user, workflow_id))
        .await?;
    Ok(Json(json!({"success": true})))
}

pub async fn toggle(c: Ctx, Path(workflow_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let rule = c
        .write(move |tx| store::toggle_rule(tx, &user, workflow_id))
        .await?;
    Ok(Json(json!({"success": true, "enabled": rule.enabled})))
}

/// The old visual builder save: keeps name, description, enabled and priority when only the
/// graph fields are sent.
pub async fn builder_save(
    c: Ctx,
    Path(workflow_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let data = object(body);
    let viewer = user.clone();
    let old = c
        .read(move |r| store::visible(r, &viewer, workflow_id))
        .await?;
    let mut parsed = rules::parse(&data)?;
    strip_parsed_money(&c, &user, &mut parsed);
    let edit = RuleEdit {
        name: parsed.name.clone().filter(|n| !n.is_empty()),
        description: if rule_error_field(&data, "description") {
            parsed.description.clone().map(Some)
        } else {
            None
        },
        trigger_type: parsed.trigger_type.clone(),
        trigger_conditions: if rule_error_field(&data, "trigger_conditions") {
            Some(parsed.trigger_conditions.clone())
        } else {
            None
        },
        actions: if rule_error_field(&data, "actions") {
            Some(parsed.actions.clone())
        } else {
            None
        },
        enabled: if parsed.enabled_present {
            Some(parsed.enabled)
        } else {
            None
        },
        priority: if parsed.priority_present {
            Some(parsed.priority)
        } else {
            None
        },
    };
    let _ = old;
    let rule = c
        .write(move |tx| store::update_rule(tx, &user, workflow_id, edit))
        .await?;
    Ok(Json(json!({"success": true, "workflow": rule})))
}

const SAFE_TEST_MESSAGES: [&str; 5] = [
    "Trigger conditions not met",
    "Database error during workflow execution",
    "Workflow executed successfully",
    "Some actions failed",
    "Workflow execution failed",
];

/// The old `_safe_workflow_test_payload`: never forwards the raw action payloads.
pub fn safe_test_payload(result: &Value) -> Value {
    let mut safe_results = Vec::new();
    if let Some(list) = result.get("results").and_then(Value::as_array) {
        for entry in list {
            let action_type = entry
                .get("action")
                .and_then(|action| action.get("type"))
                .and_then(Value::as_str);
            let action = match action_type {
                Some(kind) => json!({"type": kind}),
                None => json!({}),
            };
            let success = entry
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut safe = Map::new();
            safe.insert("action".to_owned(), action);
            safe.insert("success".to_owned(), json!(success));
            if !success {
                safe.insert("error".to_owned(), json!("Action execution failed"));
            }
            safe_results.push(Value::Object(safe));
        }
    }
    let raw_message = result.get("message").and_then(Value::as_str).unwrap_or("");
    let success = result
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let message = if SAFE_TEST_MESSAGES.contains(&raw_message) {
        raw_message.to_owned()
    } else if success {
        "Workflow executed successfully".to_owned()
    } else {
        "Workflow execution failed".to_owned()
    };
    let mut payload = Map::new();
    payload.insert("success".to_owned(), json!(success));
    payload.insert("message".to_owned(), json!(message));
    payload.insert(
        "execution_time_ms".to_owned(),
        result
            .get("execution_time_ms")
            .cloned()
            .unwrap_or(Value::Null),
    );
    payload.insert("results".to_owned(), Value::Array(safe_results));
    if let Some(executed) = result.get("executed") {
        payload.insert(
            "executed".to_owned(),
            json!(executed.as_bool().unwrap_or(false)),
        );
    }
    Value::Object(payload)
}

pub async fn api_test(
    c: Ctx,
    Path(workflow_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let viewer = user.clone();
    let rule: Rule = c
        .read(move |r| store::visible(r, &viewer, workflow_id))
        .await?;
    let data = object(body);
    let event = match data.get("event") {
        Some(Value::Object(_)) => data["event"].clone(),
        _ => json!({"type": rule.trigger_type, "data": {"user_id": user.id}}),
    };
    let result = engine::execute_rule(&c.app, &rule, &event).await;
    Ok(Json(safe_test_payload(&result)))
}

/// One action that would run in a dry try.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TryAction {
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    pub label: String,
}

/// The answer of a dry try: what would happen, without changing anything.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TryReply {
    pub ok: bool,
    pub matched: bool,
    pub error: Option<String>,
    pub actions: Vec<TryAction>,
}

/// `POST /api/v1/workflows/try`: checks the conditions of a draft rule against example values
/// and lists the actions that would run. It reads nothing and writes nothing.
pub async fn try_rule(c: Ctx, Json(body): Json<Value>) -> Result<Json<TryReply>> {
    c.user()?;
    let data = object(body);
    let trigger_type = data
        .get("trigger_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if trigger_type.is_empty() {
        return Err(Error::field("trigger_type", "Choose a trigger"));
    }
    let conditions = rules::list_field(data.get("trigger_conditions"), "trigger_conditions")?;
    let actions = rules::list_field(data.get("actions"), "actions")?;
    let event_data = match data.get("data") {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(_) => {
            return Err(Error::field(
                "data",
                "The example values must be a set of fields.",
            ));
        }
    };
    let (matched, error) = match rules::evaluate_conditions(&conditions, &event_data) {
        Ok(matched) => (matched, None),
        Err(problem) => (false, Some(problem.message)),
    };
    let mut list = Vec::new();
    if matched {
        for action in actions.as_array().cloned().unwrap_or_default() {
            let kind = action
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let label = rules::action_label(&kind)
                .map(str::to_owned)
                .unwrap_or_else(|| kind.clone());
            list.push(TryAction { kind, label });
        }
    }
    Ok(Json(TryReply {
        ok: error.is_none(),
        matched,
        error,
        actions: list,
    }))
}

// ==================== Templates and run history (old /api/v1/workflows) ====================

pub async fn list_templates(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let templates = c.read(move |r| store::list_templates(r, &user)).await?;
    Ok(Json(json!({"templates": templates})))
}

pub async fn get_template(c: Ctx, Path(template_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let template = c
        .read(move |r| {
            let template = store::get_template(r, template_id)?;
            if !template.is_public && template.created_by != user.id && !user.is_admin {
                return Err(Error::not_found("Workflow template not found"));
            }
            Ok(template)
        })
        .await?;
    Ok(Json(json!({"template": template})))
}

fn parse_tags(raw: Option<&Value>) -> Value {
    match raw {
        Some(Value::Array(list)) => Value::Array(
            list.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
                .filter(|s| !s.is_empty())
                .map(Value::String)
                .collect(),
        ),
        Some(Value::String(text)) => Value::Array(
            text.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .map(Value::String)
                .collect(),
        ),
        _ => json!([]),
    }
}

fn optional_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => {
            let t = s.trim().to_owned();
            (!t.is_empty()).then_some(t)
        }
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub async fn create_template(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let data = object(body);
    let mut parsed = rules::parse(&data)?;
    strip_parsed_money(&c, &user, &mut parsed);
    let name = parsed
        .name
        .ok_or_else(|| Error::field("name", "Template name is required"))?;
    let trigger_type = parsed
        .trigger_type
        .ok_or_else(|| Error::field("trigger_type", "Choose a trigger"))?;
    let is_public = data
        .get("is_public")
        .map(rules::enabled_of)
        .unwrap_or(false);
    let new = store::NewTemplate {
        name,
        description: parsed.description,
        category: optional_text(data.get("category")),
        tags: parse_tags(data.get("tags")),
        trigger_type,
        trigger_conditions: parsed.trigger_conditions,
        actions: parsed.actions,
        is_public,
    };
    let template = c
        .write(move |tx| store::create_template(tx, &user, new))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "template": template})),
    ))
}

pub async fn edit_template(
    c: Ctx,
    Path(template_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let data = object(body);
    let mut parsed = rules::parse(&data)?;
    strip_parsed_money(&c, &user, &mut parsed);
    let edit = TemplateEdit {
        name: if data.contains_key("name") {
            parsed.name.clone()
        } else {
            None
        },
        description: if data.contains_key("description") {
            Some(parsed.description.clone())
        } else {
            None
        },
        category: if data.contains_key("category") {
            Some(optional_text(data.get("category")))
        } else {
            None
        },
        tags: if data.contains_key("tags") {
            Some(parse_tags(data.get("tags")))
        } else {
            None
        },
        trigger_type: if data.contains_key("trigger_type") {
            parsed.trigger_type.clone()
        } else {
            None
        },
        trigger_conditions: if data.contains_key("trigger_conditions") {
            Some(parsed.trigger_conditions.clone())
        } else {
            None
        },
        actions: if data.contains_key("actions") {
            Some(parsed.actions.clone())
        } else {
            None
        },
        is_public: if data.contains_key("is_public") {
            Some(rules::enabled_of(
                data.get("is_public").unwrap_or(&Value::Null),
            ))
        } else {
            None
        },
    };
    let template = c
        .write(move |tx| store::update_template(tx, template_id, edit))
        .await?;
    Ok(Json(json!({"success": true, "template": template})))
}

pub async fn delete_template(c: Ctx, Path(template_id): Path<i64>) -> Result<Json<Value>> {
    let _ = c.user()?;
    c.write(move |tx| store::delete_template(tx, template_id))
        .await?;
    Ok(Json(json!({"success": true})))
}

pub async fn use_template(
    c: Ctx,
    Path(template_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let data = object(body);
    let name = optional_text(data.get("name"));
    let rule = c
        .write(move |tx| store::clone_to_rule(tx, &user, template_id, name))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "workflow": rule, "workflow_id": rule.id})),
    ))
}

#[derive(serde::Deserialize)]
pub struct ExecutionQuery {
    rule_id: Option<String>,
    limit: Option<String>,
}

pub async fn list_executions(c: Ctx, Query(q): Query<ExecutionQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let rule_id = q
        .rule_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .and_then(|v| v.parse::<i64>().ok());
    let limit = q
        .limit
        .as_deref()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let executions = c
        .read(move |r| store::list_executions(r, &user, rule_id, limit))
        .await?;
    Ok(Json(json!({"executions": executions})))
}
