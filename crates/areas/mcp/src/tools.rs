//! What each of the 61 tools does. Most tools hand the work to the API door of the area;
//! a few add the small calculation the old MCP server made (my week, project names with tasks,
//! the time entries of a bill) and the reports that have no door in this worktree yet.

use std::collections::BTreeMap;

use base64::Engine;
use serde_json::{Map, Value, json};
use twb_core::{Date, Dec4};

use crate::backend::{ApiFailure, Backend};
use crate::reports;

fn s(args: &Value, name: &str) -> Option<String> {
    args.get(name).and_then(Value::as_str).map(str::to_owned)
}

fn i(args: &Value, name: &str) -> Option<i64> {
    args.get(name).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|t| t.trim().parse::<i64>().ok()))
            .or_else(|| v.as_f64().map(|f| f as i64))
    })
}

fn flag(args: &Value, name: &str) -> Option<bool> {
    args.get(name).and_then(|v| match v {
        Value::Bool(x) => Some(*x),
        Value::Number(n) => n.as_i64().map(|x| x != 0),
        Value::String(t) => match t.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        _ => None,
    })
}

fn flag_or(args: &Value, name: &str, default: bool) -> bool {
    flag(args, name).unwrap_or(default)
}

fn i_or(args: &Value, name: &str, default: i64) -> i64 {
    i(args, name).unwrap_or(default)
}

fn required_i(args: &Value, name: &str) -> Result<i64, String> {
    i(args, name).ok_or_else(|| format!("Invalid arguments: {name} is required."))
}

fn required_str(args: &Value, name: &str) -> Result<String, String> {
    s(args, name).ok_or_else(|| format!("Invalid arguments: {name} is required."))
}

fn required_ints(args: &Value, name: &str) -> Result<Vec<i64>, String> {
    let list = args
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("Invalid arguments: {name} must be a list of numbers."))?;
    Ok(list
        .iter()
        .filter_map(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|t| t.trim().parse::<i64>().ok()))
        })
        .collect())
}

fn required_array(args: &Value, name: &str) -> Result<Vec<Value>, String> {
    args.get(name)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| format!("Invalid arguments: {name} must be a list."))
}

fn fields_of(args: &Value) -> Value {
    args.get("fields").cloned().unwrap_or_else(|| json!({}))
}

fn pair(name: &'static str, value: Option<String>) -> Option<(&'static str, String)> {
    value.map(|v| (name, v))
}

fn num(value: Option<i64>) -> Option<String> {
    value.map(|n| n.to_string())
}

fn pairs(list: Vec<Option<(&'static str, String)>>) -> Vec<(&'static str, String)> {
    list.into_iter().flatten().collect()
}

fn pretty(value: &Value) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|e| e.to_string())
}

fn shown<T>(result: Result<T, ApiFailure>, method: &str, path: &str) -> Result<T, String> {
    result.map_err(|f| f.show(method, path))
}

fn as_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn not_your_entry(entry_id: i64) -> Value {
    json!({
        "error": "not_your_entry",
        "message": format!("Time entry {entry_id} is not yours. This tool only changes your own entries."),
    })
}

fn log_time_body(args: &Value, include_user: bool) -> Value {
    let mut map = Map::new();
    if include_user
        && let Some(user_id) = i(args, "user_id")
    {
        map.insert("user_id".to_owned(), json!(user_id));
    }
    if let Some(id) = i(args, "project_id") {
        map.insert("project_id".to_owned(), json!(id));
    }
    if let Some(id) = i(args, "client_id") {
        map.insert("client_id".to_owned(), json!(id));
    }
    if let Some(id) = i(args, "task_id") {
        map.insert("task_id".to_owned(), json!(id));
    }
    if let Some(notes) = s(args, "notes") {
        map.insert("notes".to_owned(), json!(notes));
    }
    if !include_user
        && let Some(tags) = s(args, "tags")
    {
        map.insert("tags".to_owned(), json!(tags));
    }
    map.insert("billable".to_owned(), json!(flag_or(args, "billable", true)));
    map.insert("source".to_owned(), json!("agent"));
    if let (Some(date), Some(duration)) = (s(args, "date"), i(args, "duration_seconds")) {
        map.insert("date".to_owned(), json!(date));
        map.insert("duration_seconds".to_owned(), json!(duration));
    }
    if let Some(start) = s(args, "start_time") {
        map.insert("start_time".to_owned(), json!(start));
    }
    if let Some(end) = s(args, "end_time") {
        map.insert("end_time".to_owned(), json!(end));
    }
    Value::Object(map)
}

async fn log_time_action(
    b: &Backend,
    tool: &str,
    body: &Value,
    confirm: bool,
    unconfirmed: bool,
    idempotency_key: Option<String>,
    key_prefix: &str,
) -> Result<Value, String> {
    if !confirm {
        let path = "/api/v1/time-entries/preview";
        let mut preview = shown(b.post(path, body, None, tool).await, "POST", path)?;
        if tool == "log_time"
            && let Some(map) = preview.as_object_mut()
        {
            map.insert(
                "hint".to_owned(),
                json!("Call again with confirm=true to write this entry."),
            );
        }
        return Ok(preview);
    }
    let key = idempotency_key
        .unwrap_or_else(|| format!("{key_prefix}-{}", twb_core::auth::random_token()));
    let path = "/api/v1/time-entries";
    let created = shown(b.post(path, body, Some(&key), tool).await, "POST", path)?;
    let mut result = json!({"created": created, "idempotency_key": key});
    if unconfirmed {
        let entry_id = created
            .get("time_entry")
            .and_then(|e| e.get("id"))
            .and_then(Value::as_i64);
        if let Some(id) = entry_id {
            let approval_path = format!("/api/v1/time-entries/{id}/request-approval");
            match b
                .post(
                    &approval_path,
                    &json!({"comment": "Logged by MCP agent (unconfirmed)"}),
                    None,
                    tool,
                )
                .await
            {
                Ok(approval) => result["approval"] = approval,
                Err(f) => result["approval_warning"] = json!(f.show("POST", &approval_path)),
            }
        }
    }
    Ok(result)
}

fn parse_time_entry_ids(raw: Option<&Value>) -> Vec<i64> {
    fn push_text(ids: &mut Vec<i64>, text: &str) {
        for piece in text.split(',') {
            if let Ok(id) = piece.trim().parse::<i64>() {
                ids.push(id);
            }
        }
    }
    let mut ids = Vec::new();
    let Some(raw) = raw else { return ids };
    match raw {
        Value::Array(list) => {
            for part in list {
                match part {
                    Value::Number(n) => {
                        if let Some(id) = n.as_i64() {
                            ids.push(id);
                        }
                    }
                    Value::String(text) => push_text(&mut ids, text),
                    _ => {}
                }
            }
        }
        Value::String(text) => push_text(&mut ids, text),
        Value::Number(n) => {
            if let Some(id) = n.as_i64() {
                ids.push(id);
            }
        }
        _ => {}
    }
    ids
}

pub async fn call(b: &Backend, tool: &str, args: &Value) -> Result<String, String> {
    let args = if args.is_object() {
        args.clone()
    } else if args.is_null() {
        json!({})
    } else {
        return Err("Invalid arguments: an object is needed.".to_owned());
    };
    let value = dispatch(b, tool, &args).await?;
    pretty(&value)
}

async fn dispatch(b: &Backend, tool: &str, args: &Value) -> Result<Value, String> {
    match tool {
        // ------------------------------------------------------------ user tools
        "whoami" => {
            let path = "/api/v1/users/me";
            shown(b.get(path, &[], tool).await, "GET", path)
        }
        "list_my_projects" => {
            let projects_path = "/api/v1/projects/trackable";
            let reply = shown(b.get(projects_path, &[], tool).await, "GET", projects_path)?;
            let mut items = reply
                .get("projects")
                .or_else(|| reply.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let fav_path = "/api/v1/users/me/favorites/projects";
            let favorites = match b.get(fav_path, &[], tool).await {
                Ok(v) => v
                    .get("favorites")
                    .or_else(|| v.get("projects"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            let mut fav_ids: Vec<i64> = Vec::new();
            for fav in &favorites {
                if let Some(id) = fav
                    .get("project_id")
                    .and_then(Value::as_i64)
                    .or_else(|| fav.get("id").and_then(Value::as_i64))
                    && !fav_ids.contains(&id)
                {
                    fav_ids.push(id);
                }
            }
            let name_of = |p: &Value| -> String {
                p.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase()
            };
            items.sort_by_key(|p| {
                let fav = p
                    .get("id")
                    .and_then(Value::as_i64)
                    .is_some_and(|id| fav_ids.contains(&id));
                (if fav { 0 } else { 1 }, name_of(p))
            });
            let mut enriched = Vec::new();
            for p in items.into_iter().take(50) {
                let mut row = as_object(p);
                let tasks = match row.get("id").and_then(Value::as_i64) {
                    Some(id) => {
                        let tasks_path = "/api/v1/tasks";
                        match b
                            .get(
                                tasks_path,
                                &pairs(vec![
                                    pair("project_id", num(Some(id))),
                                    pair("per_page", Some("100".to_owned())),
                                ]),
                                tool,
                            )
                            .await
                        {
                            Ok(v) => v
                                .get("tasks")
                                .or_else(|| v.get("items"))
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default(),
                            Err(_) => Vec::new(),
                        }
                    }
                    None => Vec::new(),
                };
                row.insert("tasks".to_owned(), Value::Array(tasks));
                enriched.push(Value::Object(row));
            }
            fav_ids.sort_unstable();
            Ok(json!({"projects": enriched, "favorite_ids": fav_ids}))
        }
        "find_project" => {
            let query = required_str(args, "query")?;
            let task_query = s(args, "task_query");
            // The projects this person may log time to (active, may track), as `list_my_projects`.
            let projects_path = "/api/v1/projects/trackable";
            let reply = shown(b.get(projects_path, &[], tool).await, "GET", projects_path)?;
            let items = reply
                .get("projects")
                .or_else(|| reply.get("items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let q = query.to_lowercase();
            let mut matches: Vec<Value> = items
                .iter()
                .filter(|p| {
                    p.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q)
                })
                .cloned()
                .collect();
            if matches.is_empty() {
                matches = items;
            }
            let mut result = Vec::new();
            for p in matches.into_iter().take(20) {
                let tasks = match p.get("id").and_then(Value::as_i64) {
                    Some(id) => {
                        let tasks_path = "/api/v1/tasks";
                        match b
                            .get(
                                tasks_path,
                                &pairs(vec![
                                    pair("project_id", num(Some(id))),
                                    pair("per_page", Some("100".to_owned())),
                                ]),
                                tool,
                            )
                            .await
                        {
                            Ok(v) => v
                                .get("tasks")
                                .or_else(|| v.get("items"))
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default(),
                            Err(_) => Vec::new(),
                        }
                    }
                    None => Vec::new(),
                };
                let tasks: Vec<Value> = match &task_query {
                    Some(tq) => {
                        let tq = tq.to_lowercase();
                        tasks
                            .into_iter()
                            .filter(|t| {
                                t.get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_lowercase()
                                    .contains(&tq)
                            })
                            .collect()
                    }
                    None => tasks,
                };
                result.push(json!({"project": p, "tasks": tasks}));
            }
            Ok(json!({"matches": result}))
        }
        "list_my_time_entries" => {
            let path = "/api/v1/time-entries";
            let params = pairs(vec![
                pair("user_id", num(b.caller.user_id)),
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
                pair("project_id", num(i(args, "project_id"))),
                pair("source", s(args, "source")),
                pair("per_page", Some("100".to_owned())),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "my_week" => my_week(b, tool, args).await,
        "timer_status" => {
            let path = "/api/v1/timer/status";
            shown(b.get(path, &[], tool).await, "GET", path)
        }
        "log_time" => {
            let body = log_time_body(args, false);
            let result = log_time_action(
                b,
                tool,
                &body,
                flag_or(args, "confirm", false),
                flag_or(args, "unconfirmed", false),
                s(args, "idempotency_key"),
                "log_time",
            )
            .await?;
            Ok(result)
        }
        "log_time_batch" => {
            let entries = required_array(args, "entries")?;
            let confirm = flag_or(args, "confirm", false);
            if !confirm {
                let path = "/api/v1/time-entries/preview";
                let mut previews = Vec::new();
                for item in &entries {
                    let mut map = as_object(item.clone());
                    map.insert("source".to_owned(), json!("agent"));
                    map.remove("confirm");
                    map.remove("unconfirmed");
                    map.remove("idempotency_key");
                    previews.push(shown(
                        b.post(path, &Value::Object(map), None, tool).await,
                        "POST",
                        path,
                    )?);
                }
                return Ok(json!({
                    "preview": true,
                    "entries": previews,
                    "hint": "Call with confirm=true to write.",
                }));
            }
            let mut results = Vec::new();
            for item in &entries {
                let body = log_time_body(item, false);
                let result = log_time_action(
                    b,
                    tool,
                    &body,
                    true,
                    flag_or(item, "unconfirmed", false),
                    s(item, "idempotency_key"),
                    "log_time",
                )
                .await?;
                results.push(result);
            }
            Ok(json!({"results": results}))
        }
        "start_timer" => {
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "would_start": {
                        "project_id": i(args, "project_id"),
                        "client_id": i(args, "client_id"),
                        "task_id": i(args, "task_id"),
                    },
                    "hint": "Pass confirm=true to start.",
                }));
            }
            let mut map = Map::new();
            if let Some(id) = i(args, "project_id") {
                map.insert("project_id".to_owned(), json!(id));
            }
            if let Some(id) = i(args, "client_id") {
                map.insert("client_id".to_owned(), json!(id));
            }
            if let Some(id) = i(args, "task_id") {
                map.insert("task_id".to_owned(), json!(id));
            }
            if let Some(notes) = s(args, "notes") {
                map.insert("notes".to_owned(), json!(notes));
            }
            let path = "/api/v1/timer/start";
            shown(
                b.post(path, &Value::Object(map), None, tool).await,
                "POST",
                path,
            )
        }
        "stop_timer" => {
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "hint": "Pass confirm=true to stop the timer."}));
            }
            let path = "/api/v1/timer/stop";
            shown(b.post_empty(path, tool).await, "POST", path)
        }
        "restart_timer" => {
            let entry_id = i(args, "entry_id");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_id": entry_id,
                    "hint": "Pass confirm=true to restart.",
                }));
            }
            match entry_id {
                Some(id) => {
                    let path = format!("/api/v1/timer/resume/{id}");
                    shown(b.post_empty(&path, tool).await, "POST", &path)
                }
                None => {
                    let path = "/api/v1/timer/resume";
                    shown(b.post_empty(path, tool).await, "POST", path)
                }
            }
        }
        "update_my_time_entry" => {
            let entry_id = required_i(args, "entry_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/time-entries/{entry_id}");
            let reply = shown(b.get(&path, &[], tool).await, "GET", &path)?;
            let entry = reply.get("time_entry").cloned().unwrap_or(reply);
            let owner = entry.get("user_id").and_then(Value::as_i64);
            if b.caller.user_id.is_none() || owner != b.caller.user_id {
                return Ok(not_your_entry(entry_id));
            }
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_id": entry_id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "delete_my_time_entry" => {
            let entry_id = required_i(args, "entry_id")?;
            let path = format!("/api/v1/time-entries/{entry_id}");
            let reply = shown(b.get(&path, &[], tool).await, "GET", &path)?;
            let entry = reply.get("time_entry").cloned().unwrap_or(reply);
            let owner = entry.get("user_id").and_then(Value::as_i64);
            if b.caller.user_id.is_none() || owner != b.caller.user_id {
                return Ok(not_your_entry(entry_id));
            }
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_id": entry_id,
                    "hint": "Pass confirm=true to delete.",
                }));
            }
            shown(b.delete(&path, None, tool).await, "DELETE", &path)
        }

        // ------------------------------------------------------------ admin read tools
        "list_users" => {
            let path = "/api/v1/users";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "list_clients" => {
            let path = "/api/v1/clients";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
                pair("search", s(args, "search")),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_client" => {
            let id = required_i(args, "client_id")?;
            let path = format!("/api/v1/clients/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "list_projects_admin" => {
            let path = "/api/v1/projects";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
                pair("client_id", num(i(args, "client_id"))),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_project" => {
            let id = required_i(args, "project_id")?;
            let path = format!("/api/v1/projects/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "list_tasks" => {
            let path = "/api/v1/tasks";
            let params = pairs(vec![
                pair("project_id", num(i(args, "project_id"))),
                pair("status", s(args, "status")),
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "list_time_entries_admin" => {
            let path = "/api/v1/time-entries";
            let params = pairs(vec![
                pair("user_id", num(i(args, "user_id"))),
                pair("project_id", num(i(args, "project_id"))),
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
                pair("source", s(args, "source")),
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_time_entry_admin" => {
            let id = required_i(args, "entry_id")?;
            let path = format!("/api/v1/time-entries/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "report_summary" => {
            let path = "/api/v1/reports/summary";
            let params = pairs(vec![
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
                pair("project_id", num(i(args, "project_id"))),
                pair("user_id", num(i(args, "user_id"))),
            ]);
            match b.get(path, &params, tool).await {
                Ok(v) => Ok(v),
                Err(f) if f.route_missing() => {
                    reports::summary(
                        b,
                        s(args, "start_date"),
                        s(args, "end_date"),
                        i(args, "project_id"),
                        i(args, "user_id"),
                    )
                    .await
                    .map_err(|f| f.show("GET", path))
                }
                Err(f) => Err(f.show("GET", path)),
            }
        }
        "report_unbilled" => {
            let path = "/api/v1/reports/unbilled";
            let params = pairs(vec![
                pair("client_id", num(i(args, "client_id"))),
                pair("project_id", num(i(args, "project_id"))),
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
            ]);
            match b.get(path, &params, tool).await {
                Ok(v) => Ok(v),
                Err(f) if f.route_missing() => {
                    reports::unbilled(
                        b,
                        i(args, "client_id"),
                        i(args, "project_id"),
                        s(args, "start_date"),
                        s(args, "end_date"),
                    )
                    .await
                    .map_err(|f| f.show("GET", path))
                }
                Err(f) => Err(f.show("GET", path)),
            }
        }
        "report_expenses" => {
            let path = "/api/v1/reports/expenses";
            let params = pairs(vec![
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
                pair("project_id", num(i(args, "project_id"))),
                pair("user_id", num(i(args, "user_id"))),
                pair("category", s(args, "category")),
                pair("status", s(args, "status")),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "report_budget" => {
            let project_id = i(args, "project_id");
            let est_path = "/api/v1/reports/estimates-vs-actuals";
            let estimates = match b
                .get(
                    est_path,
                    &pairs(vec![pair("project_id", num(project_id))]),
                    tool,
                )
                .await
            {
                Ok(v) => v,
                Err(f) if f.route_missing() => {
                    let budgets_path = "/api/v1/budgets/estimates-vs-actuals";
                    shown(
                        b.get(budgets_path, &[], tool).await,
                        "GET",
                        budgets_path,
                    )?
                }
                Err(f) => return Err(f.show("GET", est_path)),
            };
            let alerts_path = "/api/v1/budget-alerts";
            let alerts = shown(
                b.get(
                    alerts_path,
                    &pairs(vec![
                        pair("project_id", num(project_id)),
                        pair("page", Some("1".to_owned())),
                        pair("per_page", Some("50".to_owned())),
                    ]),
                    tool,
                )
                .await,
                "GET",
                alerts_path,
            )?;
            let mut result = json!({
                "estimates_vs_actuals": estimates,
                "budget_alerts": alerts,
            });
            if let Some(id) = project_id {
                let health_path = format!("/api/v1/projects/{id}/health");
                match b.get(&health_path, &[], tool).await {
                    Ok(health) => result["health"] = health,
                    Err(f) => result["health_error"] = json!(f.show("GET", &health_path)),
                }
            }
            Ok(result)
        }
        "report_missing_hours" => {
            let path = "/api/v1/reports/missing-hours";
            let start = s(args, "start_date");
            let end = s(args, "end_date");
            let only = flag_or(args, "only_missing", true);
            let params = pairs(vec![
                pair("start_date", start.clone()),
                pair("end_date", end.clone()),
                pair("only_missing", Some(only.to_string())),
            ]);
            match b.get(path, &params, tool).await {
                Ok(v) => Ok(v),
                Err(f) if f.route_missing() => reports::missing_hours(b, start, end, only)
                    .await
                    .map_err(|f| f.show("GET", path)),
                Err(f) => Err(f.show("GET", path)),
            }
        }
        "list_invoices" => {
            let path = "/api/v1/invoices";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
                pair("client_id", num(i(args, "client_id"))),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_invoice" => {
            let id = required_i(args, "invoice_id")?;
            let path = format!("/api/v1/invoices/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "list_invoice_time_entries" => {
            let invoice_id = required_i(args, "invoice_id")?;
            let path = format!("/api/v1/invoices/{invoice_id}");
            let detail = shown(b.get(&path, &[], tool).await, "GET", &path)?;
            let invoice = detail.get("invoice").cloned().unwrap_or(detail);
            let items = invoice
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut unique: Vec<i64> = Vec::new();
            for item in &items {
                let ids = parse_time_entry_ids(item.get("time_entry_ids"));
                for id in ids {
                    if !unique.contains(&id) {
                        unique.push(id);
                    }
                }
            }
            let mut entries = Vec::new();
            let mut errors = Vec::new();
            for id in &unique {
                let entry_path = format!("/api/v1/time-entries/{id}");
                match b.get(&entry_path, &[], tool).await {
                    Ok(entry) => entries.push(entry),
                    Err(f) => errors.push(json!({
                        "entry_id": id,
                        "error": f.show("GET", &entry_path),
                    })),
                }
            }
            Ok(json!({
                "invoice_id": invoice_id,
                "time_entry_ids": unique,
                "time_entries": entries,
                "errors": errors,
            }))
        }
        "get_invoice_pdf_url" => {
            let invoice_id = required_i(args, "invoice_id")?;
            Ok(json!({
                "invoice_id": invoice_id,
                "path": format!("/api/v1/invoices/{invoice_id}/pdf"),
                "note": "Fetch with the same Bearer token. Prefer get_invoice_pdf for embedded content.",
            }))
        }
        "get_invoice_pdf" => {
            let invoice_id = required_i(args, "invoice_id")?;
            let size = s(args, "size").unwrap_or_else(|| "A4".to_owned());
            let path = format!("/api/v1/invoices/{invoice_id}/pdf");
            let reply = shown(
                b.get_bytes(&path, &[("size", size)], tool).await,
                "GET",
                &path,
            )?;
            let content = base64::engine::general_purpose::STANDARD.encode(&reply.bytes);
            let mime = if reply.content_type.is_empty() {
                "application/pdf".to_owned()
            } else {
                reply.content_type.clone()
            };
            Ok(json!({
                "invoice_id": invoice_id,
                "filename": reply.filename.unwrap_or_else(|| format!("invoice-{invoice_id}.pdf")),
                "mime_type": mime,
                "encoding": "base64",
                "content_base64": content,
                "size_bytes": reply.bytes.len(),
                "path": path,
                "note": "No outbound send via MCP.",
            }))
        }
        "list_quotes" => {
            let path = "/api/v1/quotes";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_quote" => {
            let id = required_i(args, "quote_id")?;
            let path = format!("/api/v1/quotes/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "list_expenses" => {
            let path = "/api/v1/expenses";
            let params = pairs(vec![
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
                pair("project_id", num(i(args, "project_id"))),
            ]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "get_expense" => {
            let id = required_i(args, "expense_id")?;
            let path = format!("/api/v1/expenses/{id}");
            shown(b.get(&path, &[], tool).await, "GET", &path)
        }
        "list_expense_categories" => {
            let path = "/api/v1/expense-categories";
            let params = pairs(vec![pair(
                "include_inactive",
                Some(flag_or(args, "include_inactive", false).to_string()),
            )]);
            shown(b.get(path, &params, tool).await, "GET", path)
        }
        "list_project_costs" => {
            let project_id = required_i(args, "project_id")?;
            let path = format!("/api/v1/projects/{project_id}/costs");
            let params = pairs(vec![
                pair("start_date", s(args, "start_date")),
                pair("end_date", s(args, "end_date")),
                pair("page", Some(i_or(args, "page", 1).to_string())),
                pair("per_page", Some(i_or(args, "per_page", 50).to_string())),
            ]);
            shown(b.get(&path, &params, tool).await, "GET", &path)
        }

        // ------------------------------------------------------------ admin write tools
        "create_client" => {
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "fields": fields,
                    "hint": "Pass confirm=true to create.",
                }));
            }
            let path = "/api/v1/clients";
            shown(b.post(path, &fields, None, tool).await, "POST", path)
        }
        "update_client" => {
            let id = required_i(args, "client_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/clients/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "client_id": id, "fields": fields}));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "create_project" => {
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "fields": fields}));
            }
            let path = "/api/v1/projects";
            shown(b.post(path, &fields, None, tool).await, "POST", path)
        }
        "update_project" => {
            let id = required_i(args, "project_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/projects/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "project_id": id, "fields": fields}));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "create_task" => {
            let project_id = required_i(args, "project_id")?;
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "project_id": project_id, "fields": fields}));
            }
            let mut body = as_object(fields);
            body.insert("project_id".to_owned(), json!(project_id));
            let path = "/api/v1/tasks";
            shown(
                b.post(path, &Value::Object(body), None, tool).await,
                "POST",
                path,
            )
        }
        "update_task" => {
            let id = required_i(args, "task_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/tasks/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "task_id": id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "delete_task" => {
            let id = required_i(args, "task_id")?;
            let path = format!("/api/v1/tasks/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "task_id": id,
                    "hint": "Pass confirm=true to delete.",
                }));
            }
            shown(b.delete(&path, None, tool).await, "DELETE", &path)
        }
        "update_time_entry_admin" => {
            let id = required_i(args, "entry_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/time-entries/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_id": id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "delete_time_entry_admin" => {
            let entry_id = required_i(args, "entry_id")?;
            let path = format!("/api/v1/time-entries/{entry_id}");
            let current = shown(b.get(&path, &[], tool).await, "GET", &path)?;
            let entry = current.get("time_entry").cloned().unwrap_or(current);
            if entry.get("paid").and_then(Value::as_bool) == Some(true) {
                return Ok(json!({
                    "error": "refused",
                    "message": "Cannot delete an invoiced (paid) time entry.",
                    "entry_id": entry_id,
                }));
            }
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_id": entry_id,
                    "entry": entry,
                    "hint": "Pass confirm=true to delete.",
                }));
            }
            let body = s(args, "reason").map(|reason| json!({"reason": reason}));
            shown(b.delete(&path, body.as_ref(), tool).await, "DELETE", &path)
        }
        "bulk_update_time_entries" => {
            let entry_ids = required_ints(args, "entry_ids")?;
            let billable = flag(args, "billable");
            let project_id = i(args, "project_id");
            let task_id = i(args, "task_id");
            let mut fields = Map::new();
            if let Some(v) = billable {
                fields.insert("billable".to_owned(), json!(v));
            }
            if let Some(v) = project_id {
                fields.insert("project_id".to_owned(), json!(v));
            }
            if let Some(v) = task_id {
                fields.insert("task_id".to_owned(), json!(v));
            }
            if fields.is_empty() {
                return Ok(json!({"error": "Provide at least one of billable, project_id, task_id."}));
            }
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "entry_ids": entry_ids,
                    "fields": Value::Object(fields),
                    "hint": "Pass confirm=true to apply bulk actions sequentially.",
                }));
            }
            let path = "/api/v1/time-entries/bulk";
            let mut results = Vec::new();
            if let Some(value) = billable {
                let reply = shown(
                    b.post(
                        path,
                        &json!({"entry_ids": entry_ids, "action": "set_billable", "value": value}),
                        None,
                        tool,
                    )
                    .await,
                    "POST",
                    path,
                )?;
                results.push(json!({"action": "set_billable", "result": reply}));
            }
            if let Some(value) = project_id {
                let reply = shown(
                    b.post(
                        path,
                        &json!({"entry_ids": entry_ids, "action": "set_project", "value": value}),
                        None,
                        tool,
                    )
                    .await,
                    "POST",
                    path,
                )?;
                results.push(json!({"action": "set_project", "result": reply}));
            }
            if let Some(value) = task_id {
                let reply = shown(
                    b.post(
                        path,
                        &json!({"entry_ids": entry_ids, "action": "set_task", "value": value}),
                        None,
                        tool,
                    )
                    .await,
                    "POST",
                    path,
                )?;
                results.push(json!({"action": "set_task", "result": reply}));
            }
            Ok(json!({"entry_ids": entry_ids, "results": results}))
        }
        "log_time_for_user" => {
            let body = log_time_body(args, true);
            log_time_action(
                b,
                tool,
                &body,
                flag_or(args, "confirm", false),
                flag_or(args, "unconfirmed", false),
                s(args, "idempotency_key"),
                "admin_log_time",
            )
            .await
        }
        "create_expense" => {
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "fields": fields}));
            }
            let path = "/api/v1/expenses";
            shown(b.post(path, &fields, None, tool).await, "POST", path)
        }
        "update_expense" => {
            let id = required_i(args, "expense_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/expenses/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "expense_id": id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "approve_expense" => {
            let id = required_i(args, "expense_id")?;
            let body = match s(args, "notes") {
                Some(notes) => json!({"notes": notes}),
                None => json!({}),
            };
            let path = format!("/api/v1/expenses/{id}/approve");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "expense_id": id,
                    "body": body,
                    "hint": "Pass confirm=true to approve.",
                }));
            }
            shown(b.post(&path, &body, None, tool).await, "POST", &path)
        }
        "reject_expense" => {
            let id = required_i(args, "expense_id")?;
            let reason = required_str(args, "reason")?;
            let body = json!({"reason": reason});
            let path = format!("/api/v1/expenses/{id}/reject");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "expense_id": id,
                    "body": body,
                    "hint": "Pass confirm=true to reject.",
                }));
            }
            shown(b.post(&path, &body, None, tool).await, "POST", &path)
        }
        "create_quote" => {
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "fields": fields}));
            }
            let path = "/api/v1/quotes";
            shown(b.post(path, &fields, None, tool).await, "POST", path)
        }
        "update_quote" => {
            let id = required_i(args, "quote_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/quotes/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "quote_id": id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "create_project_cost" => {
            let project_id = required_i(args, "project_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/projects/{project_id}/costs");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "project_id": project_id,
                    "fields": fields,
                    "hint": "Pass confirm=true to create.",
                }));
            }
            shown(b.post(&path, &fields, None, tool).await, "POST", &path)
        }
        "create_invoice" => {
            let fields = fields_of(args);
            if !flag_or(args, "confirm", false) {
                return Ok(json!({"preview": true, "fields": fields}));
            }
            let path = "/api/v1/invoices";
            shown(b.post(path, &fields, None, tool).await, "POST", path)
        }
        "update_invoice" => {
            let id = required_i(args, "invoice_id")?;
            let fields = fields_of(args);
            let path = format!("/api/v1/invoices/{id}");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "invoice_id": id,
                    "fields": fields,
                    "hint": "Pass confirm=true to apply.",
                }));
            }
            shown(b.patch(&path, &fields, tool).await, "PATCH", &path)
        }
        "delete_invoice" => {
            let invoice_id = required_i(args, "invoice_id")?;
            let path = format!("/api/v1/invoices/{invoice_id}");
            let detail = shown(b.get(&path, &[], tool).await, "GET", &path)?;
            let invoice = detail.get("invoice").cloned().unwrap_or(detail);
            let status = invoice
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if status != "draft" {
                let shown_status = if status.is_empty() {
                    "unknown".to_owned()
                } else {
                    status.clone()
                };
                return Ok(json!({
                    "error": "refused",
                    "message": format!("Only draft invoices can be deleted via MCP (status={shown_status})."),
                    "invoice_id": invoice_id,
                    "status": status,
                }));
            }
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "invoice_id": invoice_id,
                    "status": status,
                    "hint": "Pass confirm=true to cancel this draft invoice.",
                }));
            }
            shown(b.delete(&path, None, tool).await, "DELETE", &path)
        }
        "invoice_from_unbilled" => {
            let client_id = required_i(args, "client_id")?;
            if !flag_or(args, "confirm", false) {
                let path = "/api/v1/reports/unbilled";
                let unbilled = match b
                    .get(
                        path,
                        &[("client_id", client_id.to_string())],
                        tool,
                    )
                    .await
                {
                    Ok(v) => v,
                    Err(f) if f.route_missing() => reports::unbilled(
                        b,
                        Some(client_id),
                        None,
                        None,
                        None,
                    )
                    .await
                    .map_err(|f| f.show("GET", path))?,
                    Err(f) => return Err(f.show("GET", path)),
                };
                return Ok(json!({
                    "preview": true,
                    "unbilled": unbilled,
                    "hint": "Pass confirm=true to create draft invoice.",
                }));
            }
            let path = format!("/api/v1/clients/{client_id}/invoice-unbilled");
            shown(b.post_empty(&path, tool).await, "POST", &path)
        }
        "invoice_generate_from_time" => {
            let invoice_id = required_i(args, "invoice_id")?;
            let time_entry_ids = required_ints(args, "time_entry_ids")?;
            let replace_existing = flag_or(args, "replace_existing", true);
            let body = json!({
                "time_entry_ids": time_entry_ids,
                "replace_existing": replace_existing,
            });
            let path = format!("/api/v1/invoices/{invoice_id}/generate-from-time");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "invoice_id": invoice_id,
                    "body": body,
                }));
            }
            shown(b.post(&path, &body, None, tool).await, "POST", &path)
        }
        "update_invoice_items" => {
            let invoice_id = required_i(args, "invoice_id")?;
            let items = required_array(args, "items")?;
            let path = format!("/api/v1/invoices/{invoice_id}/items");
            if !flag_or(args, "confirm", false) {
                return Ok(json!({
                    "preview": true,
                    "invoice_id": invoice_id,
                    "items": items,
                }));
            }
            shown(
                b.put(&path, &json!({"items": items}), tool).await,
                "PUT",
                &path,
            )
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

/// Hours per day of a week against the standard hours of the person, as the old `my_week`.
async fn my_week(b: &Backend, tool: &str, args: &Value) -> Result<Value, String> {
    let me_path = "/api/v1/users/me";
    let me = shown(b.get(me_path, &[], tool).await, "GET", me_path)?;
    let standard = me
        .get("standard_hours_per_day")
        .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok())
        .unwrap_or_else(|| Dec4::from_int(8).unwrap_or(Dec4::ZERO));
    let my_id = me
        .get("user")
        .and_then(|u| u.get("id"))
        .and_then(Value::as_i64)
        .or_else(|| me.get("id").and_then(Value::as_i64))
        .or(b.caller.user_id);
    let start = match s(args, "week_start") {
        Some(text) => {
            let day = text.get(..10).unwrap_or(&text);
            Date::parse(day).map_err(|_| "Invalid arguments: week_start must be a date like 2026-03-04.".to_owned())?
        }
        None => {
            let user_id = b.caller.user_id;
            let today = b
                .app
                .read(move |r| {
                    let day = match user_id {
                        Some(id) => match twb_core::User::load(r, id)? {
                            Some(user) => r.today_for(&user)?,
                            None => r.today()?,
                        },
                        None => r.today()?,
                    };
                    Ok(day)
                })
                .await
                .map_err(|e| e.message)?;
            today.add_days(-i64::from(today.weekday_from_monday()))
        }
    };
    let end = start.add_days(6);
    let path = "/api/v1/time-entries";
    let entries = shown(
        b.get(
            path,
            &pairs(vec![
                pair("user_id", num(my_id)),
                pair("start_date", Some(start.to_string())),
                pair("end_date", Some(end.to_string())),
                pair("per_page", Some("200".to_owned())),
            ]),
            tool,
        )
        .await,
        "GET",
        path,
    )?;
    let mut by_day: BTreeMap<Date, Dec4> = BTreeMap::new();
    for offset in 0..=6 {
        by_day.insert(start.add_days(offset), Dec4::ZERO);
    }
    for entry in entries
        .get("time_entries")
        .or_else(|| entries.get("items"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let day_text = entry
            .get("start_time")
            .and_then(Value::as_str)
            .map(|t| t.get(..10).unwrap_or(t).to_owned());
        let Some(day_text) = day_text else { continue };
        let Ok(day) = Date::parse(&day_text) else {
            continue;
        };
        let hours = entry
            .get("duration_hours")
            .and_then(|v| serde_json::from_value::<Dec4>(v.clone()).ok())
            .unwrap_or(Dec4::ZERO);
        if let Some(slot) = by_day.get_mut(&day) {
            *slot = slot.add(hours).map_err(|e| e.message)?;
        }
    }
    let mut days = Vec::new();
    let mut total = Dec4::ZERO;
    for (date, raw) in &by_day {
        total = total.add(*raw).map_err(|e| e.message)?;
        let hours = raw.round_to(2).map_err(|e| e.message)?;
        let shortfall = if hours < standard {
            standard.sub(hours).map_err(|e| e.message)?
        } else {
            Dec4::ZERO
        };
        let shortfall = shortfall.round_to(2).map_err(|e| e.message)?;
        days.push(json!({
            "date": date,
            "hours": hours,
            "standard_hours": standard,
            "empty": hours <= Dec4::ZERO,
            "shortfall": shortfall,
        }));
    }
    let total = total.round_to(2).map_err(|e| e.message)?;
    Ok(json!({
        "week_start": start,
        "week_end": end,
        "standard_hours_per_day": standard,
        "days": days,
        "total_hours": total,
    }))
}
