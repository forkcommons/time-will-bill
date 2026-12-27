//! Data exports: all my data (GDPR), filtered data, the detailed time export (CSV and Excel),
//! and the one-page summary PDF.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Write};

use serde_json::{Map, Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::rusqlite::params;
use twb_core::table::{Cell, Column, ExportFormat, Table};
use twb_core::{Date, Dec4, Error, Reader, Result, Tz, User};

use crate::rules;

fn text(row: &twb_core::rusqlite::Row, i: usize) -> twb_core::rusqlite::Result<String> {
    Ok(row.get::<_, Option<String>>(i)?.unwrap_or_default())
}

fn opt(row: &twb_core::rusqlite::Row, i: usize) -> twb_core::rusqlite::Result<Option<String>> {
    row.get(i)
}

fn dec_json(value: Option<Dec4>) -> Value {
    match value {
        Some(v) => serde_json::to_value(v).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

fn stringify(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn csv_cell(text: &str, delimiter: char) -> String {
    if text.contains([delimiter, '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The old `_list_to_csv`: a list of objects as a CSV table, keys from the first row.
pub fn list_to_csv(rows: &[Value], delimiter: char) -> String {
    let Some(Value::Object(first)) = rows.first() else {
        return String::new();
    };
    let keys: Vec<String> = first.keys().cloned().collect();
    let mut out = keys
        .iter()
        .map(|k| csv_cell(k, delimiter))
        .collect::<Vec<_>>()
        .join(&delimiter.to_string());
    out.push_str("\r\n");
    for row in rows {
        let cells = keys
            .iter()
            .map(|k| csv_cell(&stringify(row.get(k).unwrap_or(&Value::Null)), delimiter))
            .collect::<Vec<_>>()
            .join(&delimiter.to_string());
        out.push_str(&cells);
        out.push_str("\r\n");
    }
    out
}

fn rows_from(
    r: &Reader,
    sql: &str,
    values: &[Value],
    dec_columns: &[&str],
    bool_columns: &[&str],
) -> Result<Vec<Value>> {
    let mut q = r.prepare(sql)?;
    let sql_values: Vec<twb_core::rusqlite::types::Value> = values
        .iter()
        .map(|v| match v {
            Value::String(s) => twb_core::rusqlite::types::Value::Text(s.clone()),
            Value::Number(n) => twb_core::rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
            Value::Bool(b) => twb_core::rusqlite::types::Value::Integer(i64::from(*b)),
            _ => twb_core::rusqlite::types::Value::Null,
        })
        .collect();
    let mapped = q.query_map(twb_core::rusqlite::params_from_iter(sql_values), |row| {
        let mut object = Map::new();
        let names: Vec<String> = row
            .as_ref()
            .column_names()
            .into_iter()
            .map(str::to_owned)
            .collect();
        for (i, name) in names.iter().enumerate() {
            let v = match row.get_ref(i)? {
                twb_core::rusqlite::types::ValueRef::Null => Value::Null,
                twb_core::rusqlite::types::ValueRef::Integer(n)
                    if dec_columns.contains(&name.as_str()) =>
                {
                    serde_json::to_value(Dec4::from_raw(n)).unwrap_or(Value::Null)
                }
                twb_core::rusqlite::types::ValueRef::Integer(n)
                    if bool_columns.contains(&name.as_str()) =>
                {
                    Value::Bool(n != 0)
                }
                twb_core::rusqlite::types::ValueRef::Integer(n) => Value::from(n),
                twb_core::rusqlite::types::ValueRef::Real(f) => Value::from(f),
                twb_core::rusqlite::types::ValueRef::Text(t) => {
                    Value::String(String::from_utf8_lossy(t).into_owned())
                }
                twb_core::rusqlite::types::ValueRef::Blob(_) => Value::Null,
            };
            object.insert(name.clone(), v);
        }
        Ok(Value::Object(object))
    })?;
    Ok(mapped.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

// ---------------------------------------------------------------------------
// Full data export (GDPR)
// ---------------------------------------------------------------------------

fn user_profile(r: &Reader, user: &User) -> Result<Value> {
    let row = r.query_row(
        "SELECT id, username, email, full_name, role, created_at, last_login, theme_preference,
                preferred_language, timezone, date_format, time_format, week_start_day
         FROM users WHERE id = ?1",
        [user.id],
        |x| {
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "username": opt(x, 1)?,
                "email": opt(x, 2)?,
                "full_name": opt(x, 3)?,
                "role": text(x, 4)?,
                "created_at": opt(x, 5)?,
                "last_login": opt(x, 6)?,
                "theme_preference": opt(x, 7)?,
                "preferred_language": opt(x, 8)?,
                "timezone": opt(x, 9)?,
                "date_format": opt(x, 10)?,
                "time_format": opt(x, 11)?,
                "week_start_day": x.get::<_, i64>(12)?,
            }))
        },
    )?;
    Ok(row)
}

fn time_entry_dicts(r: &Reader, where_sql: &str, values: &[Value]) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT t.id, t.user_id, (SELECT username FROM users WHERE users.id = t.user_id),
                t.project_id, coalesce((SELECT name FROM projects WHERE projects.id = t.project_id), 'No project'),
                t.task_id, (SELECT name FROM tasks WHERE tasks.id = t.task_id),
                t.start_time, t.end_time, coalesce(t.duration_seconds, 0), t.notes, t.tags, t.source,
                t.billable, t.created_at, t.updated_at
         FROM time_entries t WHERE {where_sql} ORDER BY t.id"
    );
    let mut q = r.prepare(&sql)?;
    let sql_values: Vec<twb_core::rusqlite::types::Value> = values
        .iter()
        .map(|v| match v {
            Value::Number(n) => twb_core::rusqlite::types::Value::Integer(n.as_i64().unwrap_or(0)),
            Value::String(s) => twb_core::rusqlite::types::Value::Text(s.clone()),
            _ => twb_core::rusqlite::types::Value::Null,
        })
        .collect();
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(sql_values), |x| {
        let seconds: i64 = x.get(9)?;
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "user_id": x.get::<_, i64>(1)?,
            "user": opt(x, 2)?,
            "project_id": x.get::<_, Option<i64>>(3)?,
            "project": text(x, 4)?,
            "task_id": x.get::<_, Option<i64>>(5)?,
            "task": opt(x, 6)?,
            "start_time": opt(x, 7)?,
            "end_time": opt(x, 8)?,
            "duration_seconds": seconds,
            "duration_hours": rules::hours(seconds),
            "notes": opt(x, 10)?,
            "tags": opt(x, 11)?,
            "source": x.get::<_, Option<String>>(12)?,
            "billable": x.get::<_, bool>(13)?,
            "created_at": opt(x, 14)?,
            "updated_at": opt(x, 15)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

fn project_dicts(r: &Reader, user: &User) -> Result<Vec<Value>> {
    let sql = "SELECT p.id, p.name, p.client_id, coalesce(c.name, ''), p.description, p.billable,
                      p.hourly_rate, p.billing_ref, p.code, p.status, p.estimated_hours, p.budget_amount,
                      p.created_at
               FROM projects p LEFT JOIN clients c ON c.id = p.client_id
               WHERE p.id IN (SELECT DISTINCT project_id FROM time_entries WHERE user_id = ?1 AND project_id IS NOT NULL)
               ORDER BY p.id";
    let mut q = r.prepare(sql)?;
    let sees_prices = user.see_prices();
    let rows = q.query_map([user.id], |x| {
        let _ = sees_prices;
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "name": x.get::<_, String>(1)?,
            "client_id": x.get::<_, Option<i64>>(2)?,
            "client": text(x, 3)?,
            "description": opt(x, 4)?,
            "billable": x.get::<_, bool>(5)?,
            "hourly_rate": if sees_prices { dec_json(x.get::<_, Option<Dec4>>(6)?) } else { Value::Null },
            "billing_ref": opt(x, 7)?,
            "code": opt(x, 8)?,
            "status": x.get::<_, Option<String>>(9)?,
            "estimated_hours": dec_json(x.get::<_, Option<Dec4>>(10)?),
            "budget_amount": if sees_prices { dec_json(x.get::<_, Option<Dec4>>(11)?) } else { Value::Null },
            "created_at": opt(x, 12)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

type TaskExportRow = (
    i64,
    String,
    Option<String>,
    i64,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn task_dicts(r: &Reader, user_id: i64) -> Result<Vec<Value>> {
    let sql = "SELECT t.id, t.name, t.description, t.project_id,
                      (SELECT name FROM projects WHERE projects.id = t.project_id),
                      t.status, t.priority, t.due_date, t.tags, t.created_at
               FROM tasks t JOIN task_assignees a ON a.task_id = t.id
               WHERE a.user_id = ?1 GROUP BY t.id ORDER BY t.id";
    let mut q = r.prepare(sql)?;
    let rows: Vec<TaskExportRow> = q
        .query_map([user_id], |x| {
            Ok((
                x.get(0)?,
                text(x, 1)?,
                opt(x, 2)?,
                x.get(3)?,
                opt(x, 4)?,
                text(x, 5)?,
                text(x, 6)?,
                opt(x, 7)?,
                opt(x, 8)?,
                opt(x, 9)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (
        id,
        name,
        description,
        project_id,
        project,
        status,
        priority,
        due_date,
        tags,
        created_at,
    ) in rows
    {
        let assignees = crate::exports::id_list(
            r,
            "SELECT user_id FROM task_assignees WHERE task_id = ?1 ORDER BY user_id",
            id,
        )?;
        out.push(json!({
            "id": id,
            "name": name,
            "description": description,
            "project_id": project_id,
            "project": project,
            "assignee_ids": assignees,
            "assigned_to": Value::Null,
            "status": status,
            "priority": priority,
            "due_date": due_date,
            "tags": tags,
            "created_at": created_at,
        }));
    }
    Ok(out)
}

fn id_list(r: &Reader, sql: &str, id: i64) -> Result<Vec<i64>> {
    let mut q = r.prepare(sql)?;
    let rows = q.query_map([id], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

fn expense_dicts(
    r: &Reader,
    where_sql: &str,
    values: &[Value],
    see_prices: bool,
) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT e.id, e.user_id, e.project_id,
                (SELECT id FROM expense_categories WHERE name = e.category LIMIT 1),
                e.amount, e.currency_code, e.title, e.description, e.expense_date, e.billable, e.created_at,
                e.category, e.notes, e.vendor
         FROM expenses e WHERE {where_sql} ORDER BY e.id"
    );
    let mut q = r.prepare(&sql)?;
    let sql_values: Vec<twb_core::rusqlite::types::Value> = values
        .iter()
        .map(|v| twb_core::rusqlite::types::Value::Integer(v.as_i64().unwrap_or(0)))
        .collect();
    let rows = q.query_map(twb_core::rusqlite::params_from_iter(sql_values), |x| {
        let amount: Dec4 = x.get(4)?;
        Ok(json!({
            "id": x.get::<_, i64>(0)?,
            "user_id": x.get::<_, i64>(1)?,
            "project_id": x.get::<_, Option<i64>>(2)?,
            "category_id": x.get::<_, Option<i64>>(3)?,
            "amount": if see_prices { serde_json::to_value(amount).unwrap_or(Value::Null) } else { Value::Null },
            "currency": text(x, 5)?,
            "description": text(x, 6)?,
            "notes": opt(x, 7)?,
            "date": opt(x, 8)?,
            "billable": x.get::<_, bool>(9)?,
            "created_at": opt(x, 10)?,
            "category": text(x, 11)?,
            "vendor": opt(x, 13)?,
        }))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
}

/// Everything the person owns, as the old `export_user_data_gdpr` wrote it.
pub type GdprLists = Vec<(&'static str, Vec<Value>)>;

pub fn gdpr_data(r: &Reader, user: &User, tz: Tz) -> Result<(Value, GdprLists)> {
    let mut lists: Vec<(&'static str, Vec<Value>)> = Vec::new();
    let entries = time_entry_dicts(r, "t.user_id = ?1", &[json!(user.id)])?;
    lists.push(("time_entries", entries));
    lists.push(("projects", project_dicts(r, user)?));
    lists.push(("tasks", task_dicts(r, user.id)?));
    lists.push((
        "expenses",
        expense_dicts(r, "e.user_id = ?1", &[json!(user.id)], user.see_prices())?,
    ));

    let mileage = rows_from(
        r,
        "SELECT id, user_id, project_id, distance_km, distance_miles, trip_date, purpose, created_at
         FROM mileage WHERE user_id = ?1 ORDER BY id",
        &[json!(user.id)],
        &["distance_km", "distance_miles"],
        &[],
    )?;
    lists.push(("mileage", mileage));

    let per_diems: Vec<Value> = {
        let mut q = r.prepare(
            "SELECT id, user_id, project_id, trip_purpose, start_date, end_date, country, city,
                    description, calculated_amount, currency_code, status, created_at
             FROM per_diems WHERE user_id = ?1 ORDER BY id",
        )?;
        let see_prices = user.see_prices();
        let rows = q.query_map([user.id], |x| {
            let amount: Dec4 = x.get(9)?;
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "user_id": x.get::<_, i64>(1)?,
                "project_id": x.get::<_, Option<i64>>(2)?,
                "trip_purpose": text(x, 3)?,
                "start_date": opt(x, 4)?,
                "end_date": opt(x, 5)?,
                "country": text(x, 6)?,
                "city": opt(x, 7)?,
                "description": opt(x, 8)?,
                "calculated_amount": if see_prices { serde_json::to_value(amount).unwrap_or(Value::Null) } else { Value::Null },
                "currency_code": text(x, 10)?,
                "status": text(x, 11)?,
                "created_at": opt(x, 12)?,
            }))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    lists.push(("per_diems", per_diems));

    let invoices = if user.is_admin {
        let mut rows = rows_from(
            r,
            "SELECT id, invoice_number, client_id, project_id, issue_date, due_date, subtotal, tax_rate,
                    tax_amount, tax2_rate, tax2_compound, tax2_amount, total_amount, status, created_at
             FROM invoices WHERE created_by = ?1 ORDER BY id",
            &[json!(user.id)],
            &["subtotal", "tax_rate", "tax_amount", "tax2_rate", "tax2_amount", "total_amount"],
            &["tax2_compound"],
        )?;
        if !user.see_prices() {
            for row in &mut rows {
                if let Some(map) = row.as_object_mut() {
                    for key in [
                        "subtotal",
                        "tax_rate",
                        "tax_amount",
                        "tax2_rate",
                        "tax2_amount",
                        "total_amount",
                    ] {
                        if map.contains_key(key) {
                            map.insert(key.to_owned(), Value::Null);
                        }
                    }
                }
            }
        }
        rows
    } else {
        Vec::new()
    };
    lists.push(("invoices", invoices));

    lists.push((
        "comments",
        rows_from(
            r,
            "SELECT id, user_id, content, created_at FROM comments WHERE user_id = ?1 ORDER BY id",
            &[json!(user.id)],
            &[],
            &[],
        )?,
    ));

    let focus: Vec<Value> = {
        let mut q = r.prepare(
            "SELECT id, user_id, project_id, task_id, time_entry_id, started_at, ended_at,
                    pomodoro_length, cycles_completed, interruptions, notes, created_at
             FROM focus_sessions WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([user.id], |x| {
            let started: Option<String> = opt(x, 5)?;
            let ended: Option<String> = opt(x, 6)?;
            let minutes = match (started.as_deref(), ended.as_deref()) {
                (Some(s), Some(e)) => {
                    match (twb_core::Instant::parse(s), twb_core::Instant::parse(e)) {
                        (Ok(a), Ok(b)) => Some(b.seconds_since(a) / 60),
                        _ => None,
                    }
                }
                _ => None,
            };
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "user_id": x.get::<_, i64>(1)?,
                "project_id": x.get::<_, Option<i64>>(2)?,
                "task_id": x.get::<_, Option<i64>>(3)?,
                "time_entry_id": x.get::<_, Option<i64>>(4)?,
                "started_at": started,
                "ended_at": ended,
                "duration_minutes": minutes,
                "pomodoro_length": x.get::<_, i64>(7)?,
                "cycles_completed": x.get::<_, i64>(8)?,
                "interruptions": x.get::<_, i64>(9)?,
                "notes": opt(x, 10)?,
                "created_at": opt(x, 11)?,
            }))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    lists.push(("focus_sessions", focus));

    let saved_filters: Vec<Value> = {
        let mut q = r.prepare(
            "SELECT id, user_id, name, payload, created_at FROM saved_filters WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = q.query_map([user.id], |x| {
            let payload = text(x, 3)?;
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "user_id": x.get::<_, i64>(1)?,
                "name": text(x, 2)?,
                "filter_data": serde_json::from_str::<Value>(&payload).unwrap_or(Value::String(payload)),
                "created_at": opt(x, 4)?,
            }))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    lists.push(("saved_filters", saved_filters));

    let project_costs: Vec<Value> = {
        let mut q = r.prepare(
            "SELECT id, project_id, user_id, description, category, amount, currency_code, billable,
                    cost_date, notes, created_at, updated_at
             FROM project_costs WHERE user_id = ?1 ORDER BY id",
        )?;
        let see_costs = user.see_costs();
        let rows = q.query_map([user.id], |x| {
            let amount: Dec4 = x.get(5)?;
            Ok(json!({
                "id": x.get::<_, i64>(0)?,
                "project_id": x.get::<_, i64>(1)?,
                "user_id": x.get::<_, i64>(2)?,
                "description": text(x, 3)?,
                "category": text(x, 4)?,
                "amount": if see_costs { serde_json::to_value(amount).unwrap_or(Value::Null) } else { Value::Null },
                "currency_code": text(x, 6)?,
                "billable": x.get::<_, bool>(7)?,
                "cost_date": opt(x, 8)?,
                "notes": opt(x, 9)?,
                "created_at": opt(x, 10)?,
                "updated_at": opt(x, 11)?,
            }))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    lists.push(("project_costs", project_costs));

    lists.push((
        "weekly_goals",
        rows_from(
            r,
            "SELECT id, user_id, week_start_date AS week_start, target_hours, created_at
             FROM weekly_time_goals WHERE user_id = ?1 ORDER BY id",
            &[json!(user.id)],
            &["target_hours"],
            &[],
        )?,
    ));
    lists.push((
        "activities",
        rows_from(
            r,
            "SELECT id, user_id, action, description AS details, created_at
             FROM activities WHERE user_id = ?1 ORDER BY id",
            &[json!(user.id)],
            &[],
            &[],
        )?,
    ));
    lists.push((
        "calendar_events",
        rows_from(
            r,
            "SELECT id, user_id, title, description, start_time, end_time, created_at
             FROM calendar_events WHERE user_id = ?1 ORDER BY id",
            &[json!(user.id)],
            &[],
            &[],
        )?,
    ));

    let profile = user_profile(r, user)?;
    let export_info = json!({
        "user_id": user.id,
        "username": user.username,
        "export_date": r.now().to_string(),
        "export_type": "GDPR Full Data Export",
    });
    let mut data = Map::new();
    data.insert("export_info".to_owned(), export_info);
    data.insert("user_profile".to_owned(), profile);
    for (key, value) in &lists {
        data.insert((*key).to_owned(), Value::Array(value.clone()));
    }
    let _ = tz;
    Ok((Value::Object(data), lists))
}

/// Record count as the old export counted it: each non-list value is 1, each list its length.
pub fn gdpr_record_count(data: &Value) -> i64 {
    data.as_object()
        .map(|m| {
            m.values()
                .map(|v| match v {
                    Value::Array(a) => a.len() as i64,
                    _ => 1,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// The JSON file, and the ZIP with the JSON and one CSV per data type.
pub fn gdpr_bytes(
    data: &Value,
    lists: &[(&'static str, Vec<Value>)],
    format: &str,
    base_name: &str,
    delimiter: char,
) -> Result<Vec<u8>> {
    let pretty = serde_json::to_string_pretty(data)?;
    match format {
        "json" => Ok(pretty.into_bytes()),
        "zip" => {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer
                .start_file(format!("{base_name}.json"), options)
                .map_err(Error::internal)?;
            writer.write_all(pretty.as_bytes())?;
            for (key, rows) in lists {
                if rows.is_empty() {
                    continue;
                }
                writer
                    .start_file(format!("{key}.csv"), options)
                    .map_err(Error::internal)?;
                writer.write_all(list_to_csv(rows, delimiter).as_bytes())?;
            }
            let cursor = writer.finish().map_err(Error::internal)?;
            Ok(cursor.into_inner())
        }
        other => Err(Error::field(
            "format",
            format!("Unsupported export format: {other}"),
        )),
    }
}

// ---------------------------------------------------------------------------
// Filtered export
// ---------------------------------------------------------------------------

pub fn filtered_data(r: &Reader, user: &User, filters: &Value) -> Result<(Value, Vec<Value>)> {
    let get = |key: &str| filters.get(key);
    let included = |key: &str, default: bool| get(key).and_then(Value::as_bool).unwrap_or(default);
    let mut data = Map::new();
    let mut time_entries = Vec::new();
    if included("include_time_entries", true) {
        let mut clauses = vec!["1=1".to_owned()];
        let mut values: Vec<Value> = Vec::new();
        if !user.is_admin {
            clauses.push("t.user_id = ?".to_owned());
            values.push(json!(user.id));
        }
        if let Some(start) = get("start_date")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let date = Date::parse(start.trim())
                .map_err(|_| Error::field("filters", "Invalid start_date"))?;
            clauses.push("t.work_date >= ?".to_owned());
            values.push(json!(date.to_string()));
        }
        if let Some(end) = get("end_date")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let date =
                Date::parse(end.trim()).map_err(|_| Error::field("filters", "Invalid end_date"))?;
            clauses.push("t.work_date <= ?".to_owned());
            values.push(json!(date.to_string()));
        }
        if let Some(pid) = get("project_id").and_then(Value::as_i64) {
            clauses.push("t.project_id = ?".to_owned());
            values.push(json!(pid));
        }
        if included("billable_only", false) {
            clauses.push("t.billable = 1".to_owned());
        }
        time_entries = time_entry_dicts(r, &clauses.join(" AND "), &values)?;
    }
    if included("include_time_entries", true) {
        data.insert(
            "time_entries".to_owned(),
            Value::Array(time_entries.clone()),
        );
    }
    if included("include_projects", false) && user.is_admin {
        let mut q = r.prepare(
            "SELECT p.id, p.name, p.client_id, coalesce(c.name, ''), p.description, p.billable,
                    p.hourly_rate, p.billing_ref, p.code, p.status, p.estimated_hours, p.budget_amount,
                    p.created_at
             FROM projects p LEFT JOIN clients c ON c.id = p.client_id ORDER BY p.id",
        )?;
        let sees = user.see_prices();
        let projects: Vec<Value> = q
            .query_map([], |x| {
                Ok(json!({
                    "id": x.get::<_, i64>(0)?,
                    "name": text(x, 1)?,
                    "client_id": x.get::<_, i64>(2)?,
                    "client": text(x, 3)?,
                    "description": opt(x, 4)?,
                    "billable": x.get::<_, bool>(5)?,
                    "hourly_rate": if sees { dec_json(x.get::<_, Option<Dec4>>(6)?) } else { Value::Null },
                    "billing_ref": opt(x, 7)?,
                    "code": opt(x, 8)?,
                    "status": text(x, 9)?,
                    "estimated_hours": dec_json(x.get::<_, Option<Dec4>>(10)?),
                    "budget_amount": if sees { dec_json(x.get::<_, Option<Dec4>>(11)?) } else { Value::Null },
                    "created_at": opt(x, 12)?,
                }))
            })?
            .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
        data.insert("projects".to_owned(), Value::Array(projects));
    }
    if included("include_expenses", false) {
        let where_sql = if user.is_admin {
            "1=1"
        } else {
            "e.user_id = ?1"
        };
        let values = if user.is_admin {
            vec![]
        } else {
            vec![json!(user.id)]
        };
        let expenses = expense_dicts(r, where_sql, &values, user.see_prices())?;
        data.insert("expenses".to_owned(), Value::Array(expenses));
    }
    Ok((Value::Object(data), time_entries))
}

pub fn filtered_csv(time_entries: &[Value], delimiter: char) -> String {
    list_to_csv(time_entries, delimiter)
}

// ---------------------------------------------------------------------------
// Detailed time export (CSV and Excel, with email and price columns)
// ---------------------------------------------------------------------------

struct ColumnDef {
    key: &'static str,
    label: &'static str,
}

const EXPORT_COLUMNS: &[ColumnDef] = &[
    ColumnDef {
        key: "id",
        label: "ID",
    },
    ColumnDef {
        key: "date",
        label: "Date",
    },
    ColumnDef {
        key: "email",
        label: "Email",
    },
    ColumnDef {
        key: "user",
        label: "User",
    },
    ColumnDef {
        key: "project",
        label: "Project",
    },
    ColumnDef {
        key: "client",
        label: "Client",
    },
    ColumnDef {
        key: "billed",
        label: "Billed",
    },
    ColumnDef {
        key: "task",
        label: "Task",
    },
    ColumnDef {
        key: "start_time",
        label: "Start Time",
    },
    ColumnDef {
        key: "end_time",
        label: "End Time",
    },
    ColumnDef {
        key: "duration",
        label: "Duration (hours)",
    },
    ColumnDef {
        key: "duration_hours",
        label: "Duration (hours)",
    },
    ColumnDef {
        key: "duration_formatted",
        label: "Duration (formatted)",
    },
    ColumnDef {
        key: "notes",
        label: "Notes",
    },
    ColumnDef {
        key: "tags",
        label: "Tags",
    },
    ColumnDef {
        key: "source",
        label: "Source",
    },
    ColumnDef {
        key: "billable",
        label: "Billable",
    },
    ColumnDef {
        key: "billable_rate",
        label: "Billable Rate",
    },
    ColumnDef {
        key: "cost_rate",
        label: "Cost Rate",
    },
    ColumnDef {
        key: "created_at",
        label: "Created At",
    },
    ColumnDef {
        key: "updated_at",
        label: "Updated At",
    },
];

const DEFAULT_TIME_COLUMNS: &[&str] = &[
    "id",
    "date",
    "email",
    "user",
    "project",
    "client",
    "task",
    "start_time",
    "end_time",
    "duration_hours",
    "duration_formatted",
    "billed",
    "notes",
    "tags",
    "source",
    "billable",
    "billable_rate",
    "cost_rate",
    "created_at",
    "updated_at",
];

fn column_def(key: &str) -> Option<&'static ColumnDef> {
    EXPORT_COLUMNS.iter().find(|c| c.key == key)
}

pub struct TimeExport {
    pub table: Table,
    pub name: String,
    pub format: ExportFormat,
    pub delimiter: char,
}

fn parse_bill_flag(raw: Option<&str>) -> Option<bool> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("yes") | Some("true") | Some("1") => Some(true),
        Some("no") | Some("false") | Some("0") => Some(false),
        _ => None,
    }
}

/// The old export form and detailed time report in one door: filters, columns, CSV or Excel.
pub fn time_export(r: &Reader, user: &User, query: &HashMap<String, String>) -> Result<TimeExport> {
    let today = r.today_for(user)?;
    let (start, end) = rules::range_or_last_30(
        query.get("start_date").map(String::as_str),
        query.get("end_date").map(String::as_str),
        today,
    )?;
    let format_raw = query
        .get("format")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "csv".to_owned());
    let (format, ext) = match format_raw.as_str() {
        "" | "csv" => (ExportFormat::Csv, "csv"),
        "excel" | "xlsx" => (ExportFormat::Xlsx, "xlsx"),
        _ => return Err(Error::field("format", "Choose CSV or Excel.")),
    };
    let can_view_all = user.is_admin || user.can("view_all_time_entries");
    let user_id = query.get("user_id").and_then(|s| rules::parse_int(s));
    if let Some(uid) = user_id
        && uid != user.id
        && !can_view_all
    {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to export other users' time entries",
        ));
    }
    let project_id = query.get("project_id").and_then(|s| rules::parse_int(s));
    let task_id = query.get("task_id").and_then(|s| rules::parse_int(s));
    let client_id = query.get("client_id").and_then(|s| rules::parse_int(s));

    let mut clauses: Vec<String> = vec![
        "t.end_time IS NOT NULL".to_owned(),
        "t.work_date >= ?".to_owned(),
        "t.work_date <= ?".to_owned(),
    ];
    let mut values: Vec<twb_core::rusqlite::types::Value> = vec![
        twb_core::rusqlite::types::Value::Text(start.to_string()),
        twb_core::rusqlite::types::Value::Text(end.to_string()),
    ];
    if let Some(uid) = user_id {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(uid));
    } else if !can_view_all {
        clauses.push("t.user_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(user.id));
    }
    if let Some(pid) = project_id {
        clauses.push("t.project_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(pid));
    }
    if let Some(tid) = task_id {
        clauses.push("t.task_id = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Integer(tid));
    }
    if let Some(cid) = client_id {
        clauses.push(
            "(t.client_id = ? OR EXISTS (SELECT 1 FROM projects p WHERE p.id = t.project_id AND p.client_id = ?))"
                .to_owned(),
        );
        values.push(twb_core::rusqlite::types::Value::Integer(cid));
        values.push(twb_core::rusqlite::types::Value::Integer(cid));
    }
    if let Some(billable) = parse_bill_flag(query.get("billable").map(String::as_str)) {
        clauses.push(if billable {
            "t.billable = 1".to_owned()
        } else {
            "t.billable = 0".to_owned()
        });
    }
    if let Some(source) = query
        .get("source")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "all")
    {
        clauses.push("t.source = ?".to_owned());
        values.push(twb_core::rusqlite::types::Value::Text(source.to_owned()));
    }
    if let Some(tags) = query
        .get("tags")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let tag_list: Vec<&str> = tags
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        if !tag_list.is_empty() {
            let mut any = Vec::new();
            for tag in tag_list {
                any.push(
                    "twb_lower(coalesce(t.tags, '')) LIKE twb_lower(?) ESCAPE '\\'".to_owned(),
                );
                values.push(twb_core::rusqlite::types::Value::Text(
                    crate::rules::like_pattern(tag),
                ));
            }
            clauses.push(format!("({})", any.join(" OR ")));
        }
    }
    let billed_expr = "(t.paid = 1 OR EXISTS (SELECT 1 FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id \
                       WHERE l.time_entry_id = t.id AND l.released_at IS NULL AND i.status <> 'draft'))";
    for key in ["billed", "paid"] {
        if let Some(billed) = parse_bill_flag(query.get(key).map(String::as_str)) {
            clauses.push(if billed {
                billed_expr.to_owned()
            } else {
                format!("NOT {billed_expr}")
            });
        }
    }

    let sql = format!(
        "SELECT t.id, t.work_date, u.email,
                coalesce(nullif(trim(coalesce(u.full_name, '')), ''), u.username, 'Unknown'),
                coalesce(p.name, 'No project'),
                coalesce(c.name, pc.name, 'N/A'),
                k.name, t.start_time, t.end_time, coalesce(t.duration_seconds, 0),
                t.notes, t.tags, t.source, t.billable, t.billable_rate, t.cost_rate,
                t.created_at, t.updated_at, {billed_expr}
         FROM time_entries t
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients c ON c.id = t.client_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE {}
         ORDER BY t.start_time DESC, t.id DESC",
        clauses.join(" AND ")
    );
    let tz = r.zone_of(user)?;
    let mut statement = r.prepare(&sql)?;
    type Row = (
        i64,
        Date,
        Option<String>,
        String,
        String,
        String,
        Option<String>,
        twb_core::Instant,
        Option<twb_core::Instant>,
        i64,
        Option<String>,
        Option<String>,
        String,
        bool,
        Option<Dec4>,
        Option<Dec4>,
        twb_core::Instant,
        twb_core::Instant,
        bool,
    );
    let entries: Vec<Row> = statement
        .query_map(twb_core::rusqlite::params_from_iter(values), |x| {
            Ok((
                x.get(0)?,
                x.get(1)?,
                opt(x, 2)?,
                text(x, 3)?,
                text(x, 4)?,
                text(x, 5)?,
                opt(x, 6)?,
                x.get(7)?,
                x.get(8)?,
                x.get(9)?,
                opt(x, 10)?,
                opt(x, 11)?,
                text(x, 12)?,
                x.get(13)?,
                x.get(14)?,
                x.get(15)?,
                x.get(16)?,
                x.get(17)?,
                x.get(18)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;

    let keys: Vec<&str> = match query
        .get("columns")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let requested: Vec<&str> = raw
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .collect();
            let mut valid: Vec<&str> = Vec::new();
            for k in requested {
                if column_def(k).is_some() && !valid.contains(&k) {
                    let normalized = if k == "duration" { "duration_hours" } else { k };
                    if !valid.contains(&normalized) {
                        valid.push(normalized);
                    }
                }
            }
            if valid.is_empty() {
                vec!["date", "user", "project", "task", "duration_hours", "notes"]
            } else {
                valid
            }
        }
        None => DEFAULT_TIME_COLUMNS.to_vec(),
    };
    let mut columns: Vec<Column> = Vec::with_capacity(keys.len());
    for key in &keys {
        let def = column_def(key).ok_or_else(|| Error::internal("export column missing"))?;
        let col = Column::new(def.key, def.label);
        columns.push(match *key {
            "billable_rate" => col.price(),
            "cost_rate" => col.cost(),
            "duration_hours" => col.decimals(2),
            _ => col,
        });
    }
    let mut table = Table::new("Time Entries", columns);
    for e in &entries {
        let mut cells: Vec<Cell> = Vec::with_capacity(keys.len());
        for key in &keys {
            cells.push(match *key {
                "id" => Cell::Int(e.0),
                "date" => Cell::Text(e.1.to_string()),
                "email" => Cell::Text(e.2.clone().unwrap_or_default()),
                "user" => Cell::Text(e.3.clone()),
                "project" => Cell::Text(e.4.clone()),
                "client" => Cell::Text(e.5.clone()),
                "task" => Cell::Text(e.6.clone().unwrap_or_else(|| "N/A".to_owned())),
                "start_time" => Cell::Text(rules::local_stamp(e.7, tz)),
                "end_time" => Cell::Text(
                    e.8.map(|i| rules::local_stamp(i, tz))
                        .unwrap_or_else(|| "In Progress".to_owned()),
                ),
                "duration" | "duration_hours" => Cell::Number(rules::hours(e.9)),
                "duration_formatted" => {
                    if e.8.is_some() {
                        Cell::Text(rules::clock(e.9))
                    } else {
                        Cell::Text("In Progress".to_owned())
                    }
                }
                "notes" => Cell::Text(e.10.clone().unwrap_or_default()),
                "tags" => Cell::Text(e.11.clone().unwrap_or_default()),
                "source" => Cell::Text(if e.12.is_empty() {
                    "manual".to_owned()
                } else {
                    e.12.clone()
                }),
                "billable" => Cell::Text(if e.13 { "Yes" } else { "No" }.to_owned()),
                "billable_rate" => e.14.into(),
                "cost_rate" => e.15.into(),
                "created_at" => Cell::Text(rules::local_stamp(e.16, tz)),
                "updated_at" => Cell::Text(rules::local_stamp(e.17, tz)),
                "billed" => Cell::Text(if e.18 { "Yes" } else { "No" }.to_owned()),
                _ => Cell::Empty,
            });
        }
        table.row(cells);
    }
    let mut parts = vec![format!("timewillbill_export_{start}_to_{end}")];
    if project_id.is_some() {
        parts.push("project".to_owned());
    }
    if client_id.is_some() {
        parts.push("client".to_owned());
    }
    if task_id.is_some() {
        parts.push("task".to_owned());
    }
    let delimiter = {
        let d: String = r.setting::<String>("export_delimiter")?;
        d.chars().next().unwrap_or(',')
    };
    let _ = ext;
    Ok(TimeExport {
        table,
        name: parts.join("_"),
        format,
        delimiter,
    })
}

// ---------------------------------------------------------------------------
// Summary report PDF
// ---------------------------------------------------------------------------

pub fn summary_pdf(r: &Reader, user: &User) -> Result<Vec<u8>> {
    let today = r.today_for(user)?;
    let tz = r.office_zone()?;
    let can_view_all = user.is_admin;
    let totals = |from: Date| -> Result<Dec4> {
        let seconds: i64 = if can_view_all {
            r.query_row(
                "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                 WHERE end_time IS NOT NULL AND work_date BETWEEN ?1 AND ?2",
                params![from, today],
                |x| x.get(0),
            )?
        } else {
            r.query_row(
                "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                 WHERE end_time IS NOT NULL AND user_id = ?3 AND work_date BETWEEN ?1 AND ?2",
                params![from, today, user.id],
                |x| x.get(0),
            )?
        };
        Ok(rules::hours(seconds))
    };
    let today_hours = totals(today)?;
    let week_hours = totals(today.add_days(-7))?;
    let month_from = today.add_days(-30);
    let month_hours = totals(month_from)?;
    let project_rows: Vec<(String, Dec4)> = if can_view_all {
        let mut q = r.prepare(
            "SELECT p.name, coalesce(sum(t.duration_seconds), 0)
             FROM projects p JOIN time_entries t ON t.project_id = p.id AND t.end_time IS NOT NULL
             WHERE p.status = 'active' AND t.work_date BETWEEN ?1 AND ?2
             GROUP BY p.id HAVING coalesce(sum(t.duration_seconds), 0) > 0
             ORDER BY coalesce(sum(t.duration_seconds), 0) DESC, p.name LIMIT 10",
        )?;
        let rows = q.query_map(params![month_from, today], |x| {
            let seconds: i64 = x.get(1)?;
            Ok((x.get::<_, String>(0)?, rules::hours(seconds)))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    } else {
        let mut q = r.prepare(
            "SELECT p.name, coalesce(sum(t.duration_seconds), 0)
             FROM projects p JOIN time_entries t ON t.project_id = p.id AND t.end_time IS NOT NULL
             WHERE p.status = 'active' AND t.user_id = ?3 AND t.work_date BETWEEN ?1 AND ?2
             GROUP BY p.id HAVING coalesce(sum(t.duration_seconds), 0) > 0
             ORDER BY coalesce(sum(t.duration_seconds), 0) DESC, p.name LIMIT 10",
        )?;
        let rows = q.query_map(params![month_from, today, user.id], |x| {
            let seconds: i64 = x.get(1)?;
            Ok((x.get::<_, String>(0)?, rules::hours(seconds)))
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let _ = tz;
    let fmt_hours = |d: Dec4| -> Result<String> { Ok(format!("{} h", d.format(2)?)) };
    let stats = twb_pdf::ReportTable::simple(
        &["Today's Hours", "Week's Hours", "Month's Hours"],
        vec![vec![
            fmt_hours(today_hours)?,
            fmt_hours(week_hours)?,
            fmt_hours(month_hours)?,
        ]],
    );
    let mut projects = twb_pdf::ReportTable::simple(
        &["Project", "Total Hours"],
        project_rows
            .iter()
            .map(|(name, hours)| vec![name.clone(), hours.format(2).unwrap_or_default()])
            .collect(),
    );
    projects.title = Some("Top Projects (Last 30 Days)".to_owned());
    projects.empty_text = Some("No project data for the last 30 days.".to_owned());
    let company: String = r.setting::<String>("company_name").unwrap_or_default();
    let mut doc = twb_pdf::ReportDoc::new("Summary Report");
    doc.heading = (!company.trim().is_empty()).then_some(company);
    doc.meta_right.push(format!(
        "Generated: {}",
        rules::local_stamp(r.now(), r.office_zone()?)
    ));
    doc.sections.push(twb_pdf::ReportSection::Table(stats));
    doc.sections.push(twb_pdf::ReportSection::Table(projects));
    twb_pdf::render_report(&doc).map_err(Error::internal)
}

/// A small map of totals used by report tests.
pub fn _empty_map() -> BTreeMap<String, String> {
    BTreeMap::new()
}
