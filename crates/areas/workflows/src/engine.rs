//! The workflow engine, as the old `app/services/workflow_engine.py`: trigger evaluation, the
//! eight actions, the run log, and `trigger_event`.
//!
//! Every action runs with the rights of the owner of the rule: the owner is loaded from the
//! database and passed to the area that owns the row. A workflow run is logged in
//! `workflow_executions`; a run that triggers itself through its own event is stopped because the
//! events of actions have no person (the listener of `workflows` skips them).

use serde_json::{Map, Value, json};
use twb_core::http::{Method, Request};
use twb_core::{App, Dec4, Error, Mail, Result, User};

use crate::rules;
use crate::store::{self, Rule};

const DEFAULT_EMAIL_SUBJECT: &str = "Workflow notification";

/// Runs one rule for an event and returns the old result object.
pub async fn execute_rule(app: &App, rule: &Rule, event: &Value) -> Value {
    let started = std::time::Instant::now();
    match execute_inner(app, rule, event, started).await {
        Ok(result) => result,
        Err(error) => {
            tracing::warn!("workflow {} failed: {error}", rule.id);
            let ms = millis(started);
            let event_for_log = event.clone();
            let rule_id = rule.id;
            let saved = app
                .write(move |tx| {
                    store::record_execution(
                        tx,
                        rule_id,
                        store::RunRecord {
                            success: false,
                            error_message: Some("Workflow execution failed"),
                            result: None,
                            trigger_event: &event_for_log,
                            execution_time_ms: Some(ms),
                            counts: false,
                        },
                    )
                })
                .await;
            if let Err(e) = saved {
                tracing::error!("workflow {} failure was not logged: {e}", rule.id);
            }
            json!({
                "success": false,
                "message": "Workflow execution failed",
                "error": "Workflow execution failed",
            })
        }
    }
}

fn millis(started: std::time::Instant) -> i64 {
    i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX)
}

async fn execute_inner(
    app: &App,
    rule: &Rule,
    event: &Value,
    started: std::time::Instant,
) -> Result<Value> {
    if !evaluate_trigger(rule, event)? {
        return Ok(json!({
            "success": false,
            "message": "Trigger conditions not met",
            "executed": false,
        }));
    }

    let context = event.get("data").cloned().unwrap_or_else(|| json!({}));
    let actions = rule.actions.as_array().cloned().unwrap_or_default();
    let mut results: Vec<Value> = Vec::with_capacity(actions.len());
    for action in &actions {
        match perform_action(app, rule, action, &context).await {
            Ok(result) => results.push(json!({
                "action": action,
                "success": true,
                "result": result,
            })),
            Err(error) => {
                tracing::warn!("workflow {} action failed: {error}", rule.id);
                results.push(json!({
                    "action": action,
                    "success": false,
                    "error": "Action execution failed",
                }));
            }
        }
    }

    let ms = millis(started);
    let success = results
        .iter()
        .all(|r| r.get("success").and_then(Value::as_bool) == Some(true));
    let error_message = if success {
        None
    } else {
        Some("Some actions failed")
    };
    let rule_id = rule.id;
    let event_for_log = event.clone();
    let results_for_log = Value::Array(results.clone());
    let saved = app
        .write(move |tx| {
            store::record_execution(
                tx,
                rule_id,
                store::RunRecord {
                    success,
                    error_message,
                    result: Some(&results_for_log),
                    trigger_event: &event_for_log,
                    execution_time_ms: Some(ms),
                    counts: true,
                },
            )
        })
        .await;
    if let Err(error) = saved {
        tracing::error!("workflow {} run was not logged: {error}", rule.id);
        return Ok(json!({
            "success": false,
            "message": "Database error during workflow execution",
            "results": results,
            "execution_time_ms": ms,
        }));
    }
    Ok(json!({
        "success": success,
        "message": if success { "Workflow executed successfully" } else { "Some actions failed" },
        "results": results,
        "execution_time_ms": ms,
    }))
}

/// The old `evaluate_trigger`: enabled, the same type, and every condition holds.
pub fn evaluate_trigger(rule: &Rule, event: &Value) -> Result<bool> {
    if !rule.enabled {
        return Ok(false);
    }
    let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
    if rule.trigger_type != event_type {
        return Ok(false);
    }
    if rule.trigger_conditions.is_null() {
        return Ok(true);
    }
    let data = event.get("data").cloned().unwrap_or_else(|| json!({}));
    rules::evaluate_conditions(&rule.trigger_conditions, &data)
}

fn text_of(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

fn id_of(value: &Value, field: &str) -> Result<i64> {
    match value {
        Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| Error::field(field, "Enter a whole number.")),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| Error::field(field, "Enter a whole number.")),
        _ => Err(Error::field(field, "Enter a whole number.")),
    }
}

/// The old `_perform_action`.
async fn perform_action(app: &App, rule: &Rule, action: &Value, context: &Value) -> Result<Value> {
    let action_type = action.get("type").and_then(Value::as_str).unwrap_or("");
    match action_type {
        "log_time" => action_log_time(app, rule, action, context).await,
        "send_notification" => action_send_notification(app, action, context).await,
        "update_status" => action_update_status(app, rule, action, context).await,
        "assign_task" => action_assign_task(app, rule, action, context).await,
        "create_task" => action_create_task(app, rule, action, context).await,
        "update_project" => action_update_project(app, rule, action, context).await,
        "send_email" => action_send_email(app, action, context).await,
        "webhook" => action_webhook(app, action, context).await,
        other => Err(Error::invalid(format!("Unknown action type: {other}"))),
    }
}

fn resolved(action: &Value, key: &str, context: &Value) -> Value {
    match action.get(key) {
        Some(value) => rules::resolve_template(value, context),
        None => Value::Null,
    }
}

fn owner_of(tx: &twb_core::Tx, user_id: i64) -> Result<User> {
    User::load(tx, user_id)?.ok_or_else(|| Error::not_found("The owner of this workflow is gone."))
}

async fn action_log_time(app: &App, rule: &Rule, action: &Value, context: &Value) -> Result<Value> {
    let project = resolved(action, "project_id", context);
    let project_id = match project {
        Value::Null => None,
        ref other => Some(id_of(other, "project_id")?),
    };
    let Some(project_id) = project_id else {
        return Err(Error::invalid("project_id is required for log_time action"));
    };
    let task_id = match resolved(action, "task_id", context) {
        Value::Null => None,
        other => Some(id_of(&other, "task_id")?),
    };
    let duration = resolved(action, "duration", context);
    let seconds = match &duration {
        Value::Null => 0,
        Value::String(text) if text.trim().is_empty() => 0,
        Value::String(text) => {
            let hours = Dec4::parse(text.trim())?;
            i64::try_from(i128::from(hours.raw()) * 3600 / 10_000).unwrap_or(0)
        }
        Value::Number(n) => {
            let hours = Dec4::parse(&n.to_string())?;
            i64::try_from(i128::from(hours.raw()) * 3600 / 10_000).unwrap_or(0)
        }
        _ => return Err(Error::field("duration", "Enter hours as a number.")),
    };
    let notes = text_of(Some(&resolved(action, "notes", context))).filter(|s| !s.trim().is_empty());
    let billable = match action.get("billable") {
        None | Some(Value::Null) => true,
        Some(value) => rules::enabled_of(value),
    };
    let target_user = context.get("user_id").and_then(Value::as_i64);
    let rule_owner = rule.user_id;
    app.write(move |tx| {
        let owner = owner_of(tx, rule_owner)?;
        let end = tx.now();
        let start = end.add_seconds(-seconds);
        let mut entry = twb_time::store::NewEntry::new(start);
        entry.end_time = Some(end);
        entry.project_id = Some(project_id);
        entry.task_id = task_id;
        entry.notes = notes;
        entry.billable = Some(billable);
        entry.source = "manual".to_owned();
        if let Some(uid) = target_user
            && uid != rule_owner
        {
            entry.user_id = Some(uid);
        }
        let saved = twb_time::store::save_entry(tx, &owner, entry)?;
        Ok(json!({
            "success": true,
            "message": "Time entry created successfully",
            "entry_id": saved.id,
            "project_id": saved.project_id,
            "duration_seconds": saved.duration_seconds,
        }))
    })
    .await
}

async fn action_send_notification(app: &App, action: &Value, context: &Value) -> Result<Value> {
    let title = text_of(Some(&resolved(action, "title", context))).unwrap_or_default();
    let message = text_of(Some(&resolved(action, "message", context))).unwrap_or_default();
    let target = resolved(action, "user_id", context);
    let target = if target.is_null() {
        context.get("user_id").cloned().unwrap_or(Value::Null)
    } else {
        target
    };
    if target.is_null() {
        return Err(Error::invalid(
            "user_id is required for send_notification action",
        ));
    }
    let user_id = id_of(&target, "user_id")?;
    let exists: bool = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)",
                [user_id],
                |x| x.get(0),
            )?)
        })
        .await?;
    if !exists {
        return Err(Error::not_found("User not found"));
    }
    let notification_type =
        text_of(action.get("notification_type")).unwrap_or_else(|| "info".to_owned());
    let priority = text_of(action.get("priority")).unwrap_or_else(|| "normal".to_owned());
    let payload = json!({
        "title": title,
        "message": message,
        "body": message,
        "type": notification_type,
        "priority": priority,
    });
    // In-app notices of the new program are built by the frame; a workflow notice goes to the
    // browser push subscriptions of the person (best effort, as mentions in notes).
    let pushed = match twb_core::push::send_to_user(app, user_id, &payload).await {
        Ok(count) => count,
        Err(error) => {
            tracing::warn!("workflow notification push for user {user_id} failed: {error}");
            0
        }
    };
    Ok(json!({"sent": pushed > 0, "user_id": user_id, "pushed": pushed}))
}

async fn action_update_status(
    app: &App,
    rule: &Rule,
    action: &Value,
    context: &Value,
) -> Result<Value> {
    let entity_type = action
        .get("entity_type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let entity_id = id_of(&resolved(action, "entity_id", context), "entity_id")?;
    let status = action
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let rule_user = rule.user_id;
    app.write(move |tx| {
        let owner = owner_of(tx, rule_user)?;
        match entity_type.as_str() {
            "task" => {
                twb_tasks::store::change_status(tx, &owner, entity_id, &status)?;
                Ok(json!({"updated": true, "entity": "task", "id": entity_id}))
            }
            "project" => {
                let parsed = twb_projects::rules::Status::parse(&status)?;
                twb_projects::store::set_status(tx, &owner, entity_id, parsed)?;
                Ok(json!({"updated": true, "entity": "project", "id": entity_id}))
            }
            other => Err(Error::invalid(format!("Unknown entity type: {other}"))),
        }
    })
    .await
}

async fn action_assign_task(
    app: &App,
    rule: &Rule,
    action: &Value,
    context: &Value,
) -> Result<Value> {
    let task_id = id_of(&resolved(action, "task_id", context), "task_id")?;
    let user_id = id_of(&resolved(action, "user_id", context), "user_id")?;
    let rule_user = rule.user_id;
    app.write(move |tx| {
        let owner = owner_of(tx, rule_user)?;
        twb_tasks::store::assign(tx, &owner, task_id, &[user_id])?;
        Ok(json!({"assigned": true, "task_id": task_id, "user_id": user_id}))
    })
    .await
}

async fn action_create_task(
    app: &App,
    rule: &Rule,
    action: &Value,
    context: &Value,
) -> Result<Value> {
    let project_id = match resolved(action, "project_id", context) {
        Value::Null => {
            return Err(Error::invalid(
                "project_id and name are required for create_task action",
            ));
        }
        other => id_of(&other, "project_id")?,
    };
    let name = text_of(Some(&resolved(action, "name", context)))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::invalid("project_id and name are required for create_task action"))?;
    let description =
        text_of(Some(&resolved(action, "description", context))).filter(|s| !s.is_empty());
    let status = action
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("todo")
        .to_owned();
    let priority_text = action
        .get("priority")
        .and_then(Value::as_str)
        .unwrap_or("medium")
        .to_owned();
    let rule_user = rule.user_id;
    app.write(move |tx| {
        let owner = owner_of(tx, rule_user)?;
        let priority = twb_tasks::rules::Priority::parse(&priority_text)?;
        let task = twb_tasks::store::create_task(
            tx,
            &owner,
            twb_tasks::store::NewTask {
                name,
                project_id,
                description,
                priority,
                status: Some(status),
                estimated_hours: None,
                hourly_rate: None,
                due_date: None,
                assignee_ids: Vec::new(),
                tags: None,
                color: None,
                milestone_id: None,
                default_billable: twb_tasks::rules::DefaultBillable::Project,
                custom_fields: None,
                created_by: Some(owner.id),
            },
        )?;
        Ok(json!({"created": true, "task_id": task.id}))
    })
    .await
}

fn as_dec4(value: &Value) -> Result<Option<Dec4>> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) if text.trim().is_empty() => Ok(None),
        Value::String(text) => Dec4::parse(text.trim()).map(Some),
        Value::Number(n) => Dec4::parse(&n.to_string()).map(Some),
        _ => Err(Error::invalid("Enter a number.")),
    }
}

async fn action_update_project(
    app: &App,
    rule: &Rule,
    action: &Value,
    context: &Value,
) -> Result<Value> {
    let project_id = id_of(&resolved(action, "project_id", context), "project_id")?;
    let updates = action.get("updates").cloned().unwrap_or_else(|| json!({}));
    let updates = updates
        .as_object()
        .cloned()
        .ok_or_else(|| Error::invalid("updates must be an object"))?;
    let values: Vec<(String, Value)> = updates
        .iter()
        .map(|(key, raw)| (key.clone(), rules::resolve_template(raw, context)))
        .collect();
    let price_keys = app.registry().price_keys();
    let cost_keys = app.registry().cost_keys();
    let rule_user = rule.user_id;
    app.write(move |tx| {
        let owner = owner_of(tx, rule_user)?;
        let mut edit = twb_projects::store::Edit {
            ..Default::default()
        };
        for (key, value) in &values {
            let hidden = (!owner.see_prices() && price_keys.contains(&key.as_str()))
                || (!owner.see_costs() && cost_keys.contains(&key.as_str()));
            if hidden {
                continue;
            }
            match key.as_str() {
                "name" => edit.name = text_of(Some(value)),
                "description" => {
                    edit.description = Some(text_of(Some(value)).filter(|s| !s.is_empty()));
                }
                "status" => {
                    edit.status = Some(twb_projects::rules::Status::parse(
                        &text_of(Some(value)).unwrap_or_default(),
                    )?);
                }
                "billing_type" => {
                    edit.billing_type = Some(twb_projects::rules::BillingType::parse(
                        &text_of(Some(value)).unwrap_or_default(),
                    )?);
                }
                "billable" => edit.billable = Some(rules::enabled_of(value)),
                "is_fixed_fee" => edit.is_fixed_fee = Some(rules::enabled_of(value)),
                "hourly_rate" => edit.hourly_rate = Some(as_dec4(value)?),
                "billing_ref" => {
                    edit.billing_ref = Some(text_of(Some(value)).filter(|s| !s.is_empty()))
                }
                "code" => edit.code = Some(text_of(Some(value)).filter(|s| !s.is_empty())),
                "estimated_hours" => edit.estimated_hours = Some(as_dec4(value)?),
                "budget_amount" => edit.budget_amount = Some(as_dec4(value)?),
                "budget_threshold_percent" => {
                    edit.budget_threshold_percent =
                        text_of(Some(value)).and_then(|t| t.trim().parse().ok());
                }
                "color" => edit.color = Some(text_of(Some(value)).filter(|s| !s.is_empty())),
                "client_id" => {
                    edit.client_id = text_of(Some(value)).and_then(|t| t.trim().parse().ok())
                }
                "quote_id" => {
                    edit.quote_id = Some(text_of(Some(value)).and_then(|t| t.trim().parse().ok()))
                }
                _ => {}
            }
        }
        twb_projects::store::update(tx, &owner, project_id, edit)?;
        Ok(json!({"updated": true, "project_id": project_id}))
    })
    .await
}

async fn action_send_email(app: &App, action: &Value, context: &Value) -> Result<Value> {
    let to = text_of(Some(&resolved(action, "to", context)))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("to", "Enter an e-mail address."))?;
    let subject = text_of(Some(&resolved(action, "subject", context)))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_EMAIL_SUBJECT.to_owned());
    let template = text_of(action.get("template")).unwrap_or_default();
    let mut rows: Vec<(String, String)> = Vec::new();
    if let Some(data) = action.get("data").and_then(Value::as_object) {
        for (key, value) in data {
            let resolved = rules::resolve_template(value, context);
            let text = match &resolved {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            rows.push((key.clone(), text));
        }
    }
    let esc = html_escape;
    let template_name = template.trim();
    let (text, html) = if !template_name.is_empty() {
        let wanted = template_name.to_owned();
        let found: Option<(Option<String>, Option<String>)> = app
            .read(move |r| {
                use twb_core::rusqlite::OptionalExtension;
                Ok(r.query_row(
                    "SELECT html, css FROM invoice_templates WHERE name = ?1 LIMIT 1",
                    [wanted],
                    |x| {
                        Ok((
                            x.get::<_, Option<String>>(0)?,
                            x.get::<_, Option<String>>(1)?,
                        ))
                    },
                )
                .optional()?)
            })
            .await?;
        let Some((Some(body), css)) = found else {
            return Err(Error::field("template", "Email template not found."));
        };
        let vars: Vec<(&str, &str)> = rows
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let rendered = twb_settings::rules::render_template(body.trim(), &vars);
        let html = twb_settings::rules::with_css(rendered, css.as_deref());
        (html.clone(), html)
    } else {
        let mut text = String::new();
        let mut html_rows = String::new();
        for (key, value) in &rows {
            text.push_str(&format!("{key}: {value}\n"));
            html_rows.push_str(&format!(
                "<tr><th style=\"text-align:left\">{}</th><td>{}</td></tr>",
                esc(key),
                esc(value)
            ));
        }
        let html = format!(
            "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"></head><body>\
<h1>{}</h1><table style=\"border-collapse:collapse\">{}</table></body></html>",
            esc(&subject),
            html_rows
        );
        (text, html)
    };
    let mail = Mail {
        to: vec![to.clone()],
        subject,
        text,
        html: Some(html),
        ..Mail::default()
    };
    mail.check()?;
    app.write(move |tx| tx.mail(&mail)).await?;
    Ok(json!({"sent": true, "to": to}))
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

async fn action_webhook(app: &App, action: &Value, context: &Value) -> Result<Value> {
    let url = text_of(Some(&resolved(action, "url", context))).unwrap_or_default();
    if url.trim().is_empty() {
        return Err(Error::invalid("missing url"));
    }
    let method_text = text_of(action.get("method"))
        .unwrap_or_else(|| "POST".to_owned())
        .trim()
        .to_ascii_uppercase();
    let payload = match action.get("payload") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => {
            let mut resolved_map = Map::new();
            for (key, value) in map {
                resolved_map.insert(key.clone(), rules::resolve_template(value, context));
            }
            resolved_map
        }
        Some(_) => return Err(Error::invalid("payload must be an object")),
    };
    let allow_private = app
        .read(|r| {
            Ok(r.setting::<bool>("allow_private_addresses")
                .unwrap_or(false))
        })
        .await?;
    if twb_core::http::check_url(&url, allow_private).is_err() {
        tracing::warn!("blocked unsafe outbound webhook URL for workflow action");
        return Err(Error::invalid("unsafe url"));
    }
    let method = Method::from_bytes(method_text.as_bytes())
        .map_err(|_| Error::invalid(format!("Unknown method: {method_text}")))?;
    let request = Request::new(method, url.trim())
        .json(&Value::Object(payload))?
        .with_timeout(Some(std::time::Duration::from_secs(10)));
    let reply = app.send(request).await?;
    Ok(json!({"sent": true, "status_code": reply.status}))
}

trait WithTimeout {
    fn with_timeout(self, timeout: Option<std::time::Duration>) -> Self;
}

impl WithTimeout for Request {
    fn with_timeout(mut self, timeout: Option<std::time::Duration>) -> Self {
        self.timeout = timeout;
        self
    }
}

/// The old `WorkflowEngine.trigger_event`: every enabled rule of the type runs, newest priority
/// first. With a `user_id` in the event data, only the rules of that person run.
pub async fn trigger_event(app: &App, event_type: &str, event_data: Value) -> Result<Vec<Value>> {
    let user_id = event_data.get("user_id").and_then(Value::as_i64);
    let event_type_owned = event_type.to_owned();
    let rules: Vec<Rule> = app
        .read(move |r| {
            let mut q = if user_id.is_some() {
                r.prepare(&format!(
                    "SELECT {} FROM workflow_rules WHERE trigger_type = ?1 AND enabled = 1 AND user_id = ?2
                     ORDER BY priority DESC, id ASC",
                    store::RULE_COLUMNS
                ))?
            } else {
                r.prepare(&format!(
                    "SELECT {} FROM workflow_rules WHERE trigger_type = ?1 AND enabled = 1
                     ORDER BY priority DESC, id ASC",
                    store::RULE_COLUMNS
                ))?
            };
            let rows: Vec<Rule> = if let Some(uid) = user_id {
                q.query_map(twb_core::rusqlite::params![event_type_owned, uid], store::rule_from_row)?
                    .collect::<twb_core::rusqlite::Result<_>>()?
            } else {
                q.query_map(twb_core::rusqlite::params![event_type_owned], store::rule_from_row)?
                    .collect::<twb_core::rusqlite::Result<_>>()?
            };
            Ok(rows)
        })
        .await?;
    let event = json!({"type": event_type, "data": event_data});
    let mut results = Vec::with_capacity(rules.len());
    for rule in &rules {
        let result = execute_rule(app, rule, &event).await;
        let mut entry = Map::new();
        entry.insert("rule_id".to_owned(), json!(rule.id));
        entry.insert("rule_name".to_owned(), json!(rule.name));
        if let Some(map) = result.as_object() {
            for (key, value) in map {
                entry.insert(key.clone(), value.clone());
            }
        }
        results.push(Value::Object(entry));
    }
    Ok(results)
}
