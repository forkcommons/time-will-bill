//! Listeners of the domain events of the other areas (old `app/utils/workflow_bridge.py` and the
//! event bus subscription of `app/utils/event_bus.py`).
//!
//! An event written by a workflow action has no actor (`app.write` is the program itself). The
//! listeners of tasks and time entries skip such events, so an action that changes a task or logs
//! time never starts a workflow again (the old program fired the bridge only from the routes, not
//! from the actions). The deadline and budget jobs have no actor either and are not skipped.

use serde_json::Value;
use twb_core::{App, Error, Event, Result};

use crate::bridge;

fn entry_id(payload: &Value) -> Option<i64> {
    payload
        .get("entry_id")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_i64)
}

fn invoice_id(payload: &Value) -> Option<i64> {
    payload
        .get("invoice_id")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_i64)
}

async fn load_entry(app: &App, id: i64) -> Result<Option<twb_time::store::Entry>> {
    app.read(move |r| twb_time::store::find(r, id)).await
}

/// The old `handle_domain_event_for_workflows("task.created", ...)`.
pub async fn on_task_created(app: App, event: Event) -> Result<()> {
    if event.actor_id.is_none() {
        return Ok(());
    }
    let user_id = event
        .payload
        .get("user_id")
        .and_then(Value::as_i64)
        .or_else(|| event.payload.get("created_by").and_then(Value::as_i64))
        .or(event.actor_id);
    let data = bridge::task_payload_from_event(&event.payload, user_id, None);
    bridge::trigger_workflow_event(&app, "task_created", data, Some("task_created")).await
}

/// The old `fire_task_status_workflows`.
pub async fn on_task_status_changed(app: App, event: Event) -> Result<()> {
    if event.actor_id.is_none() {
        return Ok(());
    }
    let mut payload = event.payload;
    if payload.get("user_id").and_then(Value::as_i64).is_none()
        && let Some(actor) = event.actor_id
        && let Some(map) = payload.as_object_mut()
    {
        map.insert("user_id".to_owned(), Value::from(actor));
    }
    bridge::fire_task_status_workflows(&app, payload).await
}

pub async fn on_time_entry_created(app: App, event: Event) -> Result<()> {
    if event.actor_id.is_none() {
        return Ok(());
    }
    let Some(id) = entry_id(&event.payload) else {
        return Ok(());
    };
    let Some(entry) = load_entry(&app, id).await? else {
        return Ok(());
    };
    // Starting a timer is not "time logged"; the stop is (as the old time tracking service).
    if entry.end_time.is_none() {
        return Ok(());
    }
    bridge::fire_time_logged_workflow(&app, &entry, entry.user_id).await
}

pub async fn on_time_entry_stopped(app: App, event: Event) -> Result<()> {
    if event.actor_id.is_none() {
        return Ok(());
    }
    let Some(id) = entry_id(&event.payload) else {
        return Ok(());
    };
    // An idle or review stop writes `time_entry.stopped` and then `time_entry.idle_prompt_resolved`
    // in the same transaction; that second event fires `time_logged`, so this one stays quiet.
    let event_id = event.id;
    let at = event.at;
    let follows_idle = app
        .read(move |r| {
            let found: i64 = r.query_row(
                "SELECT EXISTS(SELECT 1 FROM core_events
                     WHERE name = 'time_entry.idle_prompt_resolved' AND id > ?1 AND created_at = ?2
                       AND json_extract(payload, '$.entry_id') = ?3
                       AND json_extract(payload, '$.stopped') = 1)",
                twb_core::rusqlite::params![event_id, at, id],
                |x| x.get(0),
            )?;
            Ok(found)
        })
        .await?;
    if follows_idle != 0 {
        return Ok(());
    }
    let Some(entry) = load_entry(&app, id).await? else {
        return Ok(());
    };
    bridge::fire_time_logged_workflow(&app, &entry, entry.user_id).await
}

/// An idle stop writes the time entry and fires `time_logged` (old `_emit_idle_stop_side_effects`).
pub async fn on_time_entry_idle_resolved(app: App, event: Event) -> Result<()> {
    let stopped = event
        .payload
        .get("stopped")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !stopped {
        return Ok(());
    }
    let Some(id) = entry_id(&event.payload) else {
        return Ok(());
    };
    let Some(entry) = load_entry(&app, id).await? else {
        return Ok(());
    };
    bridge::fire_time_logged_workflow(&app, &entry, entry.user_id).await
}

pub async fn on_invoice_created(app: App, event: Event) -> Result<()> {
    let Some(id) = invoice_id(&event.payload) else {
        return Ok(());
    };
    bridge::fire_invoice_created_workflow(&app, id, event.actor_id).await
}

pub async fn on_invoice_paid(app: App, event: Event) -> Result<()> {
    let Some(id) = invoice_id(&event.payload) else {
        return Ok(());
    };
    bridge::fire_invoice_paid_workflow(&app, id, event.actor_id).await
}

pub async fn on_budget_alert(app: App, event: Event) -> Result<()> {
    let Some(id) = event.payload.get("id").and_then(Value::as_i64) else {
        return Ok(());
    };
    let alert = app
        .read(move |r| twb_budgets::store::find_alert(r, id))
        .await?
        .ok_or_else(|| Error::not_found("Budget alert not found"))?;
    let data = bridge::budget_alert_data(&alert);
    bridge::fire_budget_threshold_workflow(&app, alert.project_id, data, None).await
}

/// The old `check_task_deadline_approaching` job fired `deadline_approaching` for each assignee.
pub async fn on_deadline_approaching(app: App, event: Event) -> Result<()> {
    let Some(user_id) = event.payload.get("user_id").and_then(Value::as_i64) else {
        return Ok(());
    };
    bridge::fire_deadline_approaching_workflow(&app, event.payload, user_id).await
}
