//! Project channels and task notices, as the old `app/services/chat_integration_service.py`.
//! The chat area listens to the events of projects and tasks, so no other area has to know chat.

use serde_json::{Value, json};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Event, Result, Tx, User};

use crate::rules;
use crate::store::{self, NewChannel, NewMessage};

fn payload_id(payload: &Value, key: &str) -> Option<i64> {
    payload
        .get(key)
        .and_then(Value::as_i64)
        .or_else(|| payload.get("id").and_then(Value::as_i64))
}

fn first_admin(tx: &Tx) -> Result<Option<i64>> {
    Ok(tx
        .query_row(
            "SELECT id FROM users WHERE role = 'admin' AND is_active = 1 ORDER BY id LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()?)
}

fn actor_user(tx: &Tx, id: i64) -> Result<Option<User>> {
    User::load(tx, id)
}

fn project_channel_actor(tx: &Tx, channel: &store::Channel) -> Result<Option<User>> {
    if let Some(user) = actor_user(tx, channel.created_by)? {
        return Ok(Some(user));
    }
    match first_admin(tx)? {
        Some(id) => actor_user(tx, id),
        None => Ok(None),
    }
}

/// Active people who may see the project, as the old `_users_with_project_access`.
fn users_with_project_access(tx: &Tx, project_id: i64) -> Result<Vec<i64>> {
    let ids: Vec<i64> = {
        let mut q = tx.prepare("SELECT id FROM users WHERE is_active = 1 ORDER BY id")?;
        let rows = q.query_map([], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        let Some(user) = actor_user(tx, id)? else {
            continue;
        };
        let scope = match user.scope(tx) {
            Ok(scope) => scope,
            Err(_) => continue,
        };
        if scope.allows_project(project_id) {
            out.push(id);
        }
    }
    Ok(out)
}

pub fn sync_project_channel_members(tx: &Tx, project_id: i64) -> Result<()> {
    let Some(channel) = store::find_project_channel(tx, project_id)? else {
        return Ok(());
    };
    let desired: std::collections::BTreeSet<i64> = users_with_project_access(tx, project_id)?
        .into_iter()
        .collect();
    if desired.is_empty() {
        return Ok(());
    }
    let Some(actor) = project_channel_actor(tx, &channel)? else {
        return Ok(());
    };
    if !store::can_manage(tx, &actor, &channel)? {
        return Ok(());
    }
    let existing: Vec<i64> = {
        let mut q = tx.prepare("SELECT user_id FROM chat_channel_members WHERE channel_id = ?1")?;
        let rows = q.query_map([channel.id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let existing_set: std::collections::BTreeSet<i64> = existing.iter().copied().collect();
    let to_add: Vec<i64> = desired
        .iter()
        .filter(|id| !existing_set.contains(id))
        .copied()
        .collect();
    if !to_add.is_empty() {
        store::add_members(tx, &actor, channel.id, &to_add)?;
    }
    for uid in existing {
        if desired.contains(&uid) || uid == channel.created_by {
            continue;
        }
        if let Err(e) = store::remove_member(tx, &actor, channel.id, uid) {
            // The only admin stays, as the old handler ignored a failed removal.
            if e.code != "conflict" && e.code != "forbidden" {
                return Err(e);
            }
        }
    }
    Ok(())
}

pub fn ensure_project_channel(
    tx: &Tx,
    project_id: i64,
    created_by: Option<i64>,
) -> Result<Option<store::Channel>> {
    let project: Option<(String, Option<i64>)> = tx
        .query_row(
            "SELECT name, created_by FROM projects WHERE id = ?1",
            [project_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((name, project_creator)) = project else {
        return Ok(None);
    };
    if let Some(channel) = store::find_project_channel(tx, project_id)? {
        sync_project_channel_members(tx, project_id)?;
        return Ok(Some(channel));
    }
    let creator_id = match created_by.or(project_creator) {
        Some(id) => id,
        None => match first_admin(tx)? {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    if actor_user(tx, creator_id)?.is_none() {
        return Ok(None);
    }
    let channel = store::create_channel(
        tx,
        NewChannel {
            name: rules::slug_channel_name(&name, project_id),
            created_by: creator_id,
            description: Some(format!("Discussion for {name}")),
            channel_type: "public".to_owned(),
            project_id: Some(project_id),
            member_ids: Vec::new(),
            topic: None,
            is_default: false,
            auto_created_for: Some("project".to_owned()),
        },
    )?;
    sync_project_channel_members(tx, project_id)?;
    Ok(Some(channel))
}

fn archive_project_channel(tx: &Tx, project_id: i64) -> Result<()> {
    let Some(channel) = store::find_project_channel(tx, project_id)? else {
        return Ok(());
    };
    let Some(actor) = project_channel_actor(tx, &channel)? else {
        return Ok(());
    };
    if channel.is_archived {
        return Ok(());
    }
    store::archive(tx, &actor, channel.id, true)?;
    Ok(())
}

fn post_system_to_project(tx: &Tx, project_id: i64, text: String, meta: Value) -> Result<()> {
    let Some(channel) = ensure_project_channel(tx, project_id, None)? else {
        return Ok(());
    };
    if channel.is_archived {
        return Ok(());
    }
    let Some(user) = actor_user(tx, channel.created_by)? else {
        return Ok(());
    };
    match store::post_message(
        tx,
        &user,
        channel.id,
        NewMessage {
            message: text,
            message_type: "system".to_owned(),
            reply_to_id: None,
            thread_root_id: None,
            attachment_url: None,
            attachment_filename: None,
            attachment_size: None,
            attachments: Vec::new(),
            meta: Some(meta),
        },
    ) {
        Ok(_) => Ok(()),
        Err(e) if e.code == "forbidden" => Ok(()),
        Err(e) => Err(e),
    }
}

/// A step inside the project delete transaction (`projects` calls it through the registry):
/// clears the project of its channels before the project row goes, so the foreign key allows the
/// delete. The old channel itself stays as an office channel.
pub fn clear_project_channel(tx: &Tx, project_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE chat_channels SET project_id = NULL, updated_at = ?1 WHERE project_id = ?2",
        params![tx.now(), project_id],
    )?;
    Ok(())
}

pub async fn on_project_created(app: App, event: Event) -> Result<()> {
    let project_id = payload_id(&event.payload, "project_id");
    app.write(move |tx| {
        if let Some(project_id) = project_id {
            let created_by = event.payload.get("created_by").and_then(Value::as_i64);
            ensure_project_channel(tx, project_id, created_by)?;
        }
        Ok(())
    })
    .await
}

pub async fn on_project_updated(app: App, event: Event) -> Result<()> {
    let project_id = payload_id(&event.payload, "project_id");
    app.write(move |tx| {
        if let Some(project_id) = project_id {
            sync_project_channel_members(tx, project_id)?;
        }
        Ok(())
    })
    .await
}

pub async fn on_project_archived(app: App, event: Event) -> Result<()> {
    let project_id = payload_id(&event.payload, "project_id");
    app.write(move |tx| {
        if let Some(project_id) = project_id {
            archive_project_channel(tx, project_id)?;
        }
        Ok(())
    })
    .await
}

pub async fn on_task_event(app: App, event: Event) -> Result<()> {
    let Some(project_id) = payload_id(&event.payload, "project_id") else {
        return Ok(());
    };
    let Some(task_id) = payload_id(&event.payload, "task_id") else {
        return Ok(());
    };
    let task = event.payload.get("task");
    let task_field = |key: &str| -> Option<Value> { task.and_then(|t| t.get(key)).cloned() };
    let notice: Option<(String, Value)> = match event.name.as_str() {
        "task.created" => {
            let label = task_field("name")
                .and_then(|v| v.as_str().map(str::to_owned))
                .or_else(|| {
                    event
                        .payload
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .or_else(|| {
                    event
                        .payload
                        .get("task_name")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| format!("task #{task_id}"));
            Some((
                format!("Task created: {label}"),
                json!({"kind": "task", "id": task_id, "event": event.name}),
            ))
        }
        "task.updated" => {
            let status = task_field("status")
                .and_then(|v| v.as_str().map(str::to_owned))
                .or_else(|| {
                    event
                        .payload
                        .get("status")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default()
                .to_lowercase();
            let assignee = task_field("assigned_to")
                .filter(|v| !v.is_null())
                .or_else(|| {
                    event
                        .payload
                        .get("assignee_id")
                        .filter(|v| !v.is_null())
                        .cloned()
                })
                .or_else(|| {
                    event
                        .payload
                        .get("assigned_to")
                        .filter(|v| !v.is_null())
                        .cloned()
                });
            if matches!(status.as_str(), "done" | "completed" | "complete") {
                Some((
                    format!("Task completed: #{task_id}"),
                    json!({"kind": "task", "id": task_id, "event": event.name, "status": status}),
                ))
            } else if let Some(assignee) = assignee {
                Some((
                    format!("Task #{task_id} assigned"),
                    json!({"kind": "task", "id": task_id, "event": event.name, "assignee_id": assignee}),
                ))
            } else {
                None
            }
        }
        "task.deleted" => Some((
            format!("Task deleted: #{task_id}"),
            json!({"kind": "task", "id": task_id, "event": event.name}),
        )),
        _ => None,
    };
    let Some((text, meta)) = notice else {
        return Ok(());
    };
    app.write(move |tx| post_system_to_project(tx, project_id, text, meta))
        .await
}

/// Only used to keep the query helper close to its caller in tests.
#[allow(dead_code)]
fn _check_params(tx: &Tx) -> Result<()> {
    let _ = tx.query_row("SELECT 1 WHERE ?1 IS NOT NULL", params![1], |_| Ok(()));
    Ok(())
}
