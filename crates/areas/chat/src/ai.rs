//! The AI helper chat of the old `app/services/llm_service.py`: the context of this person, the
//! messages and the proposed actions. The provider call is the shared AI helper of the `ai` area,
//! reached through the registry (`twb_core::registry::AiHook`).

use serde_json::{Value, json};
use twb_core::registry::AiPrompt;
use twb_core::rusqlite::params;
use twb_core::{Ctx, Dec4, Error, Reader, Result, User};

type EntryRow = (
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    twb_core::Instant,
    Option<twb_core::Instant>,
    Option<i64>,
    Option<String>,
    Option<String>,
    bool,
);
type TaskRow = (
    i64,
    String,
    i64,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<Dec4>,
);
type RecentRow = (
    Option<i64>,
    Option<i64>,
    Option<i64>,
    String,
    Option<String>,
);
type SuggestionGroup = ((Option<i64>, Option<i64>), i64, i64, String, Option<String>);
type ActiveTaskRow = (i64, i64, String, Option<String>, i64, String, String);

fn dec_hours(seconds: i64) -> Dec4 {
    Dec4::hours_from_seconds(seconds)
        .and_then(|d| d.round_to(2))
        .unwrap_or(Dec4::ZERO)
}

fn text_or_empty(value: Option<String>) -> String {
    value.unwrap_or_default()
}

/// Builds the context of the old `LLMService.build_context`.
fn build_context(r: &Reader, user: &User, context_limit: i64) -> Result<Value> {
    let limit = context_limit.clamp(5, 100);
    let now = r.now();
    let entry_rows: Vec<EntryRow> = {
        let mut q = r.prepare(
            "SELECT e.id, e.project_id, e.task_id, p.name, k.name, e.start_time, e.end_time,
                    e.duration_seconds, e.notes, e.tags, e.billable
             FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
                 LEFT JOIN tasks k ON k.id = e.task_id
             WHERE e.user_id = ?1 ORDER BY e.start_time DESC LIMIT ?2",
        )?;
        let rows = q.query_map(params![user.id, limit], |x| {
            Ok((
                x.get(0)?,
                x.get(1)?,
                x.get(2)?,
                x.get(3)?,
                x.get(4)?,
                x.get(5)?,
                x.get(6)?,
                x.get(7)?,
                x.get(8)?,
                x.get(9)?,
                x.get(10)?,
            ))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let entry_dict = |row: &EntryRow| {
        let tags: Vec<String> = text_or_empty(row.9.clone())
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect();
        json!({
            "id": row.0,
            "project_id": row.1,
            "project_name": row.3,
            "task_id": row.2,
            "task_name": row.4,
            "start_time": row.5,
            "end_time": row.6,
            "duration_hours": dec_hours(row.7.unwrap_or(0)),
            "notes": text_or_empty(row.8.clone()),
            "tags": tags,
            "billable": row.10,
            "active": row.6.is_none(),
        })
    };
    let mut active_timer = entry_rows
        .iter()
        .find(|row| row.6.is_none())
        .map(entry_dict);
    if active_timer.is_none() {
        let active: Option<EntryRow> = r
            .query_row(
                "SELECT e.id, e.project_id, e.task_id, p.name, k.name, e.start_time, e.end_time,
                        e.duration_seconds, e.notes, e.tags, e.billable
                 FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
                     LEFT JOIN tasks k ON k.id = e.task_id
                 WHERE e.user_id = ?1 AND e.end_time IS NULL ORDER BY e.id LIMIT 1",
                [user.id],
                |x| {
                    Ok((
                        x.get(0)?,
                        x.get(1)?,
                        x.get(2)?,
                        x.get(3)?,
                        x.get(4)?,
                        x.get(5)?,
                        x.get(6)?,
                        x.get(7)?,
                        x.get(8)?,
                        x.get(9)?,
                        x.get(10)?,
                    ))
                },
            )
            .ok();
        active_timer = active.as_ref().map(entry_dict);
    }
    let task_rows: Vec<TaskRow> = {
        let mut q = r.prepare(
            "SELECT t.id, t.name, t.project_id, p.name, t.status, t.priority, t.due_date, t.estimated_hours
             FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id
             LEFT JOIN projects p ON p.id = t.project_id
             WHERE ta.user_id = ?1 AND t.status IN ('todo', 'in_progress', 'review')
             ORDER BY t.due_date IS NULL, t.due_date ASC, t.updated_at DESC LIMIT 20",
        )?;
        let rows = q.query_map([user.id], |x| {
            let due: Option<twb_core::Date> = x.get(6)?;
            Ok((
                x.get(0)?,
                x.get(1)?,
                x.get(2)?,
                x.get(3)?,
                x.get(4)?,
                x.get(5)?,
                due.map(|d| d.to_string()),
                x.get(7)?,
            ))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let assigned_tasks: Vec<Value> = task_rows
        .iter()
        .map(|t| {
            json!({
                "id": t.0,
                "name": t.1,
                "project_id": t.2,
                "project_name": t.3,
                "status": t.4,
                "priority": t.5,
                "due_date": t.6,
                "estimated_hours": t.7,
            })
        })
        .collect();
    let mut project_ids: Vec<i64> = entry_rows.iter().filter_map(|r| r.1).collect();
    project_ids.extend(task_rows.iter().map(|t| t.2));
    project_ids.sort_unstable();
    project_ids.dedup();
    let mut projects: Vec<Value> = Vec::new();
    if !project_ids.is_empty() {
        let marks = vec!["?"; project_ids.len().min(30)].join(",");
        let values: Vec<twb_core::rusqlite::types::Value> =
            project_ids.iter().take(30).map(|id| (*id).into()).collect();
        let mut q = r.prepare(&format!(
            "SELECT p.id, p.name, c.name, p.status, p.estimated_hours, p.budget_amount,
                    (SELECT coalesce(sum(e.duration_seconds), 0) FROM time_entries e
                     WHERE e.project_id = p.id AND e.end_time IS NOT NULL)
             FROM projects p LEFT JOIN clients c ON c.id = p.client_id
             WHERE p.id IN ({marks}) LIMIT 30"
        ))?;
        let rows = q.query_map(twb_core::rusqlite::params_from_iter(values), |x| {
            let budget: Option<Dec4> = x.get(5)?;
            let seconds: i64 = x.get(6)?;
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "name": x.get::<_, String>(1)?,
                "client": x.get::<_, Option<String>>(2)?,
                "status": x.get::<_, String>(3)?,
                "estimated_hours": x.get::<_, Option<Dec4>>(4)?,
                "actual_hours": dec_hours(seconds),
                "budget_amount": if user.see_prices() { json!(budget) } else { Value::Null },
            }))
        })?;
        projects = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    }
    let recent_entries: Vec<Value> = entry_rows.iter().map(entry_dict).collect();
    let total_seconds: i64 = entry_rows
        .iter()
        .filter(|row| row.6.is_some())
        .filter_map(|row| row.7)
        .sum();
    let suggestions = suggestions(r, user, now)?;
    Ok(json!({
        "user": {"id": user.id, "username": user.username, "is_admin": user.is_admin},
        "generated_at": now,
        "summary": {
            "recent_entry_count": entry_rows.len(),
            "recent_total_hours": dec_hours(total_seconds),
            "open_task_count": assigned_tasks.len(),
        },
        "active_timer": active_timer,
        "recent_entries": recent_entries,
        "assigned_tasks": assigned_tasks,
        "projects": projects,
        "deterministic_suggestions": suggestions,
    }))
}

/// A compact version of the old `AISuggestionService.get_time_entry_suggestions`.
fn suggestions(r: &Reader, user: &User, now: twb_core::Instant) -> Result<Vec<Value>> {
    let mut out: Vec<(Dec4, i64, Value)> = Vec::new();
    let cutoff = now.add_seconds(-30 * 86_400);
    let recent: Vec<RecentRow> = {
        let mut q = r.prepare(
            "SELECT e.project_id, e.task_id, e.duration_seconds, p.name, k.name
             FROM time_entries e JOIN projects p ON p.id = e.project_id
             LEFT JOIN tasks k ON k.id = e.task_id
             WHERE e.user_id = ?1 AND e.start_time >= ?2 AND e.end_time IS NOT NULL
             ORDER BY e.start_time DESC LIMIT 100",
        )?;
        let rows = q.query_map(params![user.id, cutoff], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut groups: Vec<SuggestionGroup> = Vec::new();
    for (project, task, seconds, project_name, task_name) in recent {
        let key = (project, task);
        if let Some(group) = groups.iter_mut().find(|g| g.0 == key) {
            group.1 += 1;
            group.2 += seconds.unwrap_or(0);
        } else {
            groups.push((key, 1, seconds.unwrap_or(0), project_name, task_name));
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    for (key, count, seconds, project_name, task_name) in groups.into_iter().take(3) {
        let confidence = Dec4::from_int(count.min(10))?.div_to(Dec4::from_int(10)?, 1)?;
        let duration = dec_hours(seconds / count.max(1));
        out.push((
            confidence,
            2,
            json!({
                "type": "pattern",
                "confidence": confidence,
                "project_id": key.0,
                "project_name": project_name,
                "task_id": key.1,
                "task_name": task_name,
                "reason": format!("You've logged time here {count} times recently"),
                "suggested_duration": duration,
            }),
        ));
    }
    // Active tasks assigned to the person, not logged today.
    let today = r.today_for(user)?;
    let active_tasks: Vec<ActiveTaskRow> = {
        let mut q = r.prepare(
            "SELECT t.id, t.project_id, t.name, p.name, t.priority, t.status, t.estimated_hours
             FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id
             LEFT JOIN projects p ON p.id = t.project_id
             WHERE ta.user_id = ?1 AND t.status IN ('todo', 'in_progress')
             ORDER BY t.priority DESC, t.created_at DESC LIMIT 5",
        )?;
        let rows = q.query_map([user.id], |x| {
            let estimated: Option<String> = x.get(6)?;
            Ok((
                x.get(0)?,
                x.get(1)?,
                x.get(2)?,
                x.get(3)?,
                x.get(4)?,
                x.get(5)?,
                estimated.unwrap_or_else(|| "2".to_owned()),
            ))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (id, project_id, name, project_name, priority, status, estimated) in active_tasks {
        let logged: i64 = r.query_row(
            "SELECT count(*) FROM time_entries WHERE user_id = ?1 AND task_id = ?2 AND work_date = ?3",
            params![user.id, id, today],
            |x| x.get(0),
        )?;
        if logged > 0 {
            continue;
        }
        let _ = priority;
        let _ = status;
        let duration =
            Dec4::parse(&estimated).unwrap_or_else(|_| Dec4::from_int(2).unwrap_or(Dec4::ZERO));
        out.push((
            Dec4::parse("0.8").unwrap_or(Dec4::ZERO),
            3,
            json!({
                "type": "active_task",
                "confidence": 0.8,
                "project_id": project_id,
                "project_name": project_name,
                "task_id": id,
                "task_name": name,
                "reason": format!("Active task: {name}"),
                "priority": priority,
                "suggested_duration": duration,
            }),
        ));
    }
    // Tasks due within seven days.
    let upcoming = today.add_days(7);
    let deadline_tasks: Vec<(i64, i64, String, Option<String>, twb_core::Date)> = {
        let mut q = r.prepare(
            "SELECT t.id, t.project_id, t.name, p.name, t.due_date
             FROM tasks t JOIN task_assignees ta ON ta.task_id = t.id
             LEFT JOIN projects p ON p.id = t.project_id
             WHERE ta.user_id = ?1 AND t.status IN ('todo', 'in_progress')
               AND t.due_date IS NOT NULL AND t.due_date <= ?2
             ORDER BY t.due_date ASC LIMIT 3",
        )?;
        let rows = q.query_map(params![user.id, upcoming], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    for (id, project_id, name, project_name, due) in deadline_tasks {
        let days = due.days_since(today);
        let confidence = if days <= 2 {
            Dec4::parse("0.9").unwrap_or(Dec4::ZERO)
        } else {
            Dec4::parse("0.7").unwrap_or(Dec4::ZERO)
        };
        out.push((
            confidence,
            4,
            json!({
                "type": "deadline",
                "confidence": if days <= 2 { 0.9 } else { 0.7 },
                "project_id": project_id,
                "project_name": project_name,
                "task_id": id,
                "task_name": name,
                "reason": format!("Deadline in {days} days"),
                "urgency": if days <= 2 { "high" } else { "medium" },
                "suggested_duration": 4.0,
            }),
        ));
    }
    out.sort_by_key(|item| std::cmp::Reverse((item.0, item.1)));
    Ok(out.into_iter().take(5).map(|(_, _, value)| value).collect())
}

fn context_preview(context: &Value) -> Value {
    let take = |key: &str| -> Vec<Value> {
        context
            .get(key)
            .and_then(Value::as_array)
            .map(|list| list.iter().take(8).cloned().collect())
            .unwrap_or_default()
    };
    json!({
        "summary": context.get("summary").cloned().unwrap_or_else(|| json!({})),
        "active_timer": context.get("active_timer").cloned().unwrap_or(Value::Null),
        "recent_entries": take("recent_entries"),
        "assigned_tasks": take("assigned_tasks"),
        "projects": take("projects"),
    })
}

fn build_messages(
    system_prompt: &str,
    prompt: &str,
    context: &Value,
    history: &Value,
) -> Result<Vec<Value>> {
    let instructions = format!(
        "{}\n\nUse only the Time Will Bill context provided. If suggesting a write action, include a short explanation and a JSON block like {{\"actions\":[{{\"type\":\"create_time_entry\",\"label\":\"...\",\"payload\":{{...}}}}]}}. Supported action types are create_time_entry, start_timer, and summary. Never claim an action was executed.",
        system_prompt
    );
    let mut messages = vec![
        json!({"role": "system", "content": instructions}),
        json!({
            "role": "system",
            "content": format!("Time Will Bill context:\n{}", serde_json::to_string(context)?),
        }),
    ];
    if let Some(list) = history.as_array() {
        let start = list.len().saturating_sub(8);
        for item in &list[start..] {
            let role = item.get("role").and_then(Value::as_str).unwrap_or("");
            let content = item.get("content").and_then(Value::as_str).unwrap_or("");
            if matches!(role, "user" | "assistant") && !content.trim().is_empty() {
                let short: String = content.chars().take(4000).collect();
                messages.push(json!({"role": role, "content": short}));
            }
        }
    }
    messages.push(json!({"role": "user", "content": prompt}));
    Ok(messages)
}

fn extract_actions(content: &str) -> Vec<Value> {
    let chars: Vec<char> = content.chars().collect();
    // Fenced blocks: ```json { ... } ```
    let text: String = chars.iter().collect();
    let mut candidates = Vec::new();
    let mut rest = text.as_str();
    while let Some(pos) = rest.find("```") {
        let after = &rest[pos + 3..];
        let body_start = if let Some(stripped) = after.strip_prefix("json") {
            stripped
        } else {
            after
        };
        let Some(end) = body_start.find("```") else {
            break;
        };
        let body = body_start[..end].trim();
        if body.starts_with('{') && body.ends_with('}') {
            candidates.push(body.to_owned());
        }
        rest = &body_start[end + 3..];
    }
    if candidates.is_empty()
        && let Some(start) = text.find('{')
        && let Some(end) = text.rfind('}')
    {
        candidates.push(text[start..=end].to_owned());
    }
    for candidate in candidates {
        let Ok(parsed) = serde_json::from_str::<Value>(&candidate) else {
            continue;
        };
        if let Some(actions) = parsed.get("actions").and_then(Value::as_array) {
            return actions
                .iter()
                .filter(|a| a.is_object() && a.get("type").and_then(Value::as_str).is_some())
                .cloned()
                .collect();
        }
    }
    Vec::new()
}

/// `LLMService.chat`: ask the configured model with the context of this person.
pub async fn chat(c: &Ctx, user: &User, prompt: &str, history: &Value) -> Result<Value> {
    let Some(hook) = c.app.registry().ai().cloned() else {
        return Err(ai_unavailable("ai_not_configured"));
    };
    let prompt = prompt.trim();
    let (system_prompt, context_limit, provider) = c
        .read(move |r| {
            (hook.check_ready)(r)?;
            let system_prompt = (hook.system_prompt)(r)?;
            let context_limit = (hook.context_limit)(r)?;
            let provider = (hook.public_dict)(r)?;
            Ok((system_prompt, context_limit, provider))
        })
        .await?;
    if prompt.is_empty() {
        return Err(Error::field("prompt", "Prompt is required."));
    }
    let user_clone = user.clone();
    let (context, preview) = c
        .read(move |r| {
            let context = build_context(r, &user_clone, context_limit)?;
            let preview = context_preview(&context);
            Ok((context, preview))
        })
        .await?;
    let messages = build_messages(&system_prompt, prompt, &context, history)?;
    let content = match (hook.complete)(
        c.app.clone(),
        AiPrompt {
            messages: Value::Array(messages),
            max_tokens: 700,
        },
    )
    .await
    {
        Ok(content) => content.trim().to_owned(),
        // The old chat door named a private address refusal "provider not reachable".
        Err(e) if e.code == "private_address" => return Err(ai_unavailable("ai_unreachable")),
        Err(e) => return Err(e),
    };
    let actions = extract_actions(&content);
    Ok(json!({
        "reply": content,
        "actions": actions,
        "context_preview": preview,
        "provider": provider,
    }))
}

fn chat_error(
    status: twb_core::axum::http::StatusCode,
    code: &'static str,
    message: &str,
) -> Error {
    Error::new(status, code, message)
        .with("success", false)
        .with("message", message)
        .with("error_code", code)
}

fn ai_unavailable(code: &'static str) -> Error {
    let message = match code {
        "ai_disabled" => "AI helper is disabled.",
        "ai_missing_api_key" => "Hosted AI provider requires an API key.",
        "ai_unreachable" => "AI provider is not reachable.",
        _ => "AI helper is not fully configured.",
    };
    let status = if code == "ai_disabled" {
        twb_core::axum::http::StatusCode::SERVICE_UNAVAILABLE
    } else if code == "ai_unreachable" {
        twb_core::axum::http::StatusCode::BAD_GATEWAY
    } else {
        twb_core::axum::http::StatusCode::BAD_REQUEST
    };
    chat_error(status, code, message)
}

/// The old `context_preview` helper is in the `ai` area; this exposes it for a test.
pub fn preview_of(context: &Value) -> Value {
    context_preview(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_read_from_code_blocks() {
        let content = "Sure\n```json\n{\"actions\":[{\"type\":\"start_timer\",\"payload\":{\"project_id\":1}},{\"label\":\"no type\"},{\"type\":\"summary\",\"payload\":{\"text\":\"x\"}}]}\n```";
        let actions = extract_actions(content);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0]["type"], "start_timer");
        assert_eq!(actions[1]["type"], "summary");
        assert!(extract_actions("no actions here").is_empty());
    }
}
