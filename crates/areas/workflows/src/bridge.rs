//! The bridge of domain events to workflow triggers, as the old `app/utils/workflow_bridge.py`:
//! task status changes, time logged, invoices, budget thresholds and deadlines.

use serde_json::{Map, Value, json};
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Dec4, Result};

use crate::engine;

/// The old `WEBHOOK_TO_WORKFLOW`.
pub fn mapped_trigger(event_type: &str) -> Option<&'static str> {
    match event_type {
        "task.created" | "task_created" => Some("task_created"),
        "invoice.created" | "invoice_created" => Some("invoice_created"),
        "invoice.paid" | "invoice_paid" => Some("invoice_paid"),
        _ => None,
    }
}

/// The old `trigger_workflow_event`: a domain event name is mapped to a trigger, or the trigger
/// is given. A payload with `created_by` but no `user_id` takes the creator as the owner.
pub async fn trigger_workflow_event(
    app: &App,
    event_type: &str,
    data: Value,
    workflow_type: Option<&str>,
) -> Result<()> {
    let Some(resolved) = workflow_type.or_else(|| mapped_trigger(event_type)) else {
        return Ok(());
    };
    let mut payload = data;
    if let Some(map) = payload.as_object_mut()
        && !map.contains_key("user_id")
        && let Some(created_by) = map.get("created_by").cloned()
        && !created_by.is_null()
    {
        map.insert("user_id".to_owned(), created_by);
    }
    if let Err(error) = engine::trigger_event(app, resolved, payload).await {
        tracing::error!("Workflow trigger failed for {resolved}: {error}");
    }
    Ok(())
}

/// The old `handle_domain_event_for_workflows`.
pub async fn handle_domain_event_for_workflows(
    app: &App,
    event_type: &str,
    data: Value,
) -> Result<()> {
    trigger_workflow_event(app, event_type, data, None).await
}

/// The old `_task_payload` from the payload of a new `task.*` event.
pub fn task_payload_from_event(
    payload: &Value,
    user_id: Option<i64>,
    old_status: Option<&str>,
) -> Value {
    let task = payload.get("task").cloned().unwrap_or(Value::Null);
    let new_status = payload
        .get("new_status")
        .cloned()
        .or_else(|| task.get("status").cloned())
        .unwrap_or(Value::Null);
    let task_id = payload
        .get("task_id")
        .or_else(|| payload.get("id"))
        .cloned()
        .unwrap_or(Value::Null);
    let project_id = payload.get("project_id").cloned().unwrap_or(Value::Null);
    json!({
        "user_id": user_id,
        "task_id": task_id,
        "project_id": project_id,
        "old_status": old_status.map(Value::from).unwrap_or(Value::Null),
        "new_status": new_status,
        "task": task,
    })
}

/// The old `fire_task_status_workflows`: `task_status_change`, and `task_completed` when done.
pub async fn fire_task_status_workflows(app: &App, payload: Value) -> Result<()> {
    trigger_workflow_event(
        app,
        "task_status_change",
        payload.clone(),
        Some("task_status_change"),
    )
    .await?;
    if payload.get("new_status").and_then(Value::as_str) == Some("done") {
        trigger_workflow_event(app, "task_completed", payload, Some("task_completed")).await?;
    }
    Ok(())
}

/// The old `_time_entry_payload`.
pub fn time_entry_payload(entry: &twb_time::store::Entry, user_id: i64) -> Value {
    json!({
        "user_id": user_id,
        "entry_id": entry.id,
        "project_id": entry.project_id,
        "client_id": entry.client_id,
        "task_id": entry.task_id,
        "duration_seconds": entry.duration_seconds.unwrap_or(entry.seconds),
    })
}

/// The old `fire_time_logged_workflow`.
pub async fn fire_time_logged_workflow(
    app: &App,
    entry: &twb_time::store::Entry,
    user_id: i64,
) -> Result<()> {
    trigger_workflow_event(
        app,
        "time_logged",
        time_entry_payload(entry, user_id),
        Some("time_logged"),
    )
    .await
}

async fn invoice_payload(app: &App, invoice_id: i64, user_id: Option<i64>) -> Result<Value> {
    app.read(move |r| {
        let row = r
            .query_row(
                "SELECT id, invoice_number, total_amount, status, payment_status, project_id, client_id, created_by
                 FROM invoices WHERE id = ?1",
                [invoice_id],
                |x| {
                    Ok((
                        x.get::<_, i64>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, Dec4>(2)?,
                        x.get::<_, String>(3)?,
                        x.get::<_, String>(4)?,
                        x.get::<_, Option<i64>>(5)?,
                        x.get::<_, i64>(6)?,
                        x.get::<_, Option<i64>>(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, number, total, status, payment_status, project_id, client_id, created_by)) = row
        else {
            return Ok(Value::Null);
        };
        let owner = user_id.or(created_by);
        Ok(json!({
            "user_id": owner,
            "invoice_id": id,
            "project_id": project_id,
            "client_id": client_id,
            "invoice": {
                "id": id,
                "invoice_number": number,
                "total_amount": total,
                "status": status,
                "payment_status": payment_status,
            },
        }))
    })
    .await
}

/// The old `fire_invoice_created_workflow`.
pub async fn fire_invoice_created_workflow(
    app: &App,
    invoice_id: i64,
    user_id: Option<i64>,
) -> Result<()> {
    let payload = invoice_payload(app, invoice_id, user_id).await?;
    if payload.is_null() {
        return Ok(());
    }
    trigger_workflow_event(app, "invoice.created", payload, None).await
}

/// The old `fire_invoice_paid_workflow`.
pub async fn fire_invoice_paid_workflow(
    app: &App,
    invoice_id: i64,
    user_id: Option<i64>,
) -> Result<()> {
    let payload = invoice_payload(app, invoice_id, user_id).await?;
    if payload.is_null() {
        return Ok(());
    }
    trigger_workflow_event(app, "invoice.paid", payload, None).await
}

/// The old `fire_budget_threshold_workflow`: the owner is the person asked for, else the creator
/// of the project, else `user_id` in the alert data.
pub async fn fire_budget_threshold_workflow(
    app: &App,
    project_id: i64,
    alert_data: Value,
    user_id: Option<i64>,
) -> Result<()> {
    let project: Option<(i64, String, Option<i64>)> = app
        .read(move |r| {
            Ok(r.query_row(
                "SELECT id, name, created_by FROM projects WHERE id = ?1",
                [project_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?)
        })
        .await?;
    let Some((id, name, created_by)) = project else {
        return Ok(());
    };
    let owner = user_id
        .or(created_by)
        .or_else(|| alert_data.get("user_id").and_then(Value::as_i64));
    let Some(owner) = owner else {
        return Ok(());
    };
    let mut payload = Map::new();
    payload.insert("user_id".to_owned(), json!(owner));
    payload.insert("project_id".to_owned(), json!(id));
    payload.insert("project".to_owned(), json!({"id": id, "name": name}));
    if let Some(map) = alert_data.as_object() {
        for (key, value) in map {
            if !payload.contains_key(key) {
                payload.insert(key.clone(), value.clone());
            }
        }
    }
    trigger_workflow_event(
        app,
        "budget_threshold",
        Value::Object(payload),
        Some("budget_threshold"),
    )
    .await
}

/// The old `fire_deadline_approaching_workflow`.
pub async fn fire_deadline_approaching_workflow(
    app: &App,
    payload: Value,
    user_id: i64,
) -> Result<()> {
    let mut data = payload;
    if let Some(map) = data.as_object_mut() {
        map.insert("user_id".to_owned(), json!(user_id));
    }
    trigger_workflow_event(
        app,
        "deadline_approaching",
        data,
        Some("deadline_approaching"),
    )
    .await
}

/// The alert fields that the old `check_budget_alerts` gave to the workflow.
pub fn budget_alert_data(alert: &twb_budgets::store::BudgetAlert) -> Value {
    json!({
        "project_id": alert.project_id,
        "type": alert.alert_type,
        "budget_consumed_percent": alert.budget_consumed_percent,
        "budget_amount": alert.budget_amount,
        "consumed_amount": alert.consumed_amount,
    })
}
