//! The three report tools whose `/api/v1/reports/*` doors are not built in this worktree yet
//! (`reports` was empty when this area was written). The tools call the API door first and use
//! these functions only when the catch-all door says the route is not there. The shapes are those
//! of the old `/api/v1/reports/summary`, `/reports/missing-hours` and `/reports/unbilled`.
//! All tables are read with SQL; `twb-bills` gives the invoice rate resolution of an hour.

use std::collections::BTreeMap;

use twb_bills::hours;
use twb_core::rusqlite::{self, params};
use twb_core::{Date, Dec4, Error, User};

use crate::backend::{ApiFailure, Backend};

fn internal(e: Error) -> ApiFailure {
    ApiFailure {
        status: 500,
        code: "internal".into(),
        message: e.message,
    }
}

fn field(message: impl Into<String>) -> ApiFailure {
    ApiFailure {
        status: 400,
        code: "validation_error".into(),
        message: message.into(),
    }
}

fn forbidden(message: &str) -> ApiFailure {
    ApiFailure {
        status: 403,
        code: "forbidden".into(),
        message: message.to_owned(),
    }
}

fn date_arg(text: &str, name: &str) -> Result<Date, ApiFailure> {
    Date::parse(text.trim()).map_err(|_| field(format!("{name}: Enter a date like 2026-03-04.")))
}

fn hours_of(seconds: i64) -> Result<Dec4, Error> {
    Dec4::hours_from_seconds(seconds.max(0)).map(|h| h.round_to(2)).and_then(|h| h)
}

/// The old `GET /api/v1/reports/summary`.
pub async fn summary(
    backend: &Backend,
    start_date: Option<String>,
    end_date: Option<String>,
    project_id: Option<i64>,
    user_id: Option<i64>,
) -> Result<serde_json::Value, ApiFailure> {
    let caller_id = backend.caller.user_id.ok_or_else(|| ApiFailure {
        status: 401,
        code: "unauthorized".into(),
        message: "Sign in to go on.".into(),
    })?;
    let is_admin = backend.caller.is_admin;
    backend
        .app
        .read(move |r| {
            let user = User::load(r, caller_id)?.ok_or_else(Error::unauthorized)?;
            let today = r.today_for(&user)?;
            let start = match start_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(text) => Date::parse(text).map_err(|_| Error::field("start_date", "Enter a date like 2026-03-04."))?,
                None => today.add_days(-30),
            };
            let end = match end_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(text) => Date::parse(text).map_err(|_| Error::field("end_date", "Enter a date like 2026-03-04."))?,
                None => today,
            };
            if start > end {
                return Err(Error::field(
                    "end_date",
                    "The end date must be on or after the start date.",
                ));
            }
            if let Some(id) = user_id
                && id != user.id
                && !is_admin
            {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::FORBIDDEN,
                    "forbidden",
                    "Access denied",
                ));
            }
            let user_filter = if is_admin {
                user_id
            } else {
                Some(user_id.unwrap_or(user.id))
            };
            let mut sql = "SELECT t.project_id, coalesce(p.name, 'Unknown'), coalesce(t.duration_seconds, 0), t.billable
                           FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
                           WHERE t.end_time IS NOT NULL AND t.work_date BETWEEN ?1 AND ?2"
                .to_owned();
            let mut values: Vec<rusqlite::types::Value> = vec![start.to_string().into(), end.to_string().into()];
            if let Some(id) = user_filter {
                sql.push_str(" AND t.user_id = ?");
                values.push(id.into());
            }
            if let Some(id) = project_id {
                sql.push_str(" AND t.project_id = ?");
                values.push(id.into());
            }
            let mut q = r.prepare(&sql)?;
            let rows = q
                .query_map(rusqlite::params_from_iter(values), |x| {
                    Ok((
                        x.get::<_, Option<i64>>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, i64>(2)?,
                        x.get::<_, bool>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut total_seconds = 0i64;
            let mut billable_seconds = 0i64;
            let mut by_project: BTreeMap<i64, (String, i64, i64)> = BTreeMap::new();
            for (pid, name, seconds, billable) in &rows {
                total_seconds += seconds;
                if *billable {
                    billable_seconds += seconds;
                }
                if let Some(pid) = pid {
                    let entry = by_project.entry(*pid).or_insert((name.clone(), 0, 0));
                    entry.1 += seconds;
                    entry.2 += 1;
                }
            }
            let mut projects = Vec::new();
            for (pid, (name, seconds, count)) in by_project {
                projects.push(serde_json::json!({
                    "project_id": pid,
                    "project_name": name,
                    "hours": hours_of(seconds)?,
                    "entries": count,
                }));
            }
            Ok(serde_json::json!({
                "summary": {
                    "start_date": start,
                    "end_date": end,
                    "total_hours": hours_of(total_seconds)?,
                    "billable_hours": hours_of(billable_seconds)?,
                    "total_entries": rows.len() as i64,
                    "by_project": projects,
                }
            }))
        })
        .await
        .map_err(internal)
}

/// The old `GET /api/v1/reports/missing-hours`.
pub async fn missing_hours(
    backend: &Backend,
    start_date: Option<String>,
    end_date: Option<String>,
    only_missing: bool,
) -> Result<serde_json::Value, ApiFailure> {
    if !backend.caller.is_admin {
        return Err(forbidden("Admin access required for missing-hours report"));
    }
    let (Some(start_text), Some(end_text)) = (start_date, end_date) else {
        return Err(field("start_date and end_date are required (YYYY-MM-DD)"));
    };
    let start = date_arg(&start_text, "start_date")?;
    let end = date_arg(&end_text, "end_date")?;
    if end < start {
        return Err(field(
            "The end date must be on or after the start date.",
        ));
    }
    backend
        .app
        .read(move |r| {
            let mut weekdays = 0i64;
            let mut cursor = start;
            while cursor <= end {
                if !cursor.is_weekend() {
                    weekdays += 1;
                }
                cursor = cursor.add_days(1);
            }
            let mut q = r.prepare(
                "SELECT id, username, full_name, standard_hours_per_day FROM users WHERE is_active = 1 ORDER BY username",
            )?;
            let people = q
                .query_map([], |x| {
                    Ok((
                        x.get::<_, i64>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, Option<String>>(2)?,
                        x.get::<_, Option<Dec4>>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut rows = Vec::new();
            let days = Dec4::from_int(weekdays)?;
            for (user_id, username, full_name, standard) in people {
                let standard = standard.unwrap_or(Dec4::from_int(8)?);
                let expected = standard.mul_round(days, 2)?;
                let seconds: i64 = r.query_row(
                    "SELECT coalesce(sum(duration_seconds), 0) FROM time_entries
                     WHERE user_id = ?1 AND end_time IS NOT NULL AND work_date BETWEEN ?2 AND ?3",
                    params![user_id, start, end],
                    |x| x.get(0),
                )?;
                let logged = hours_of(seconds)?;
                let missing = expected.sub(logged)?.max(Dec4::ZERO).round_to(2)?;
                if only_missing && missing <= Dec4::ZERO {
                    continue;
                }
                rows.push(serde_json::json!({
                    "user_id": user_id,
                    "username": username,
                    "full_name": full_name,
                    "standard_hours_per_day": standard,
                    "weekdays": weekdays,
                    "expected_hours": expected,
                    "logged_hours": logged,
                    "missing_hours": missing,
                }));
            }
            Ok(serde_json::json!({
                "start_date": start,
                "end_date": end,
                "weekdays": weekdays,
                "users": rows,
            }))
        })
        .await
        .map_err(internal)
}

/// The old `GET /api/v1/reports/unbilled`: unbilled hours and amount per project, with the rate
/// resolution of bill lines (`twb_bills::hours::rate_of`).
pub async fn unbilled(
    backend: &Backend,
    client_id: Option<i64>,
    project_id: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
) -> Result<serde_json::Value, ApiFailure> {
    if !backend.caller.is_admin {
        return Err(forbidden("Admin access required for unbilled report"));
    }
    let start = match start_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Some(date_arg(text, "start_date")?),
        None => None,
    };
    let end = match end_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Some(date_arg(text, "end_date")?),
        None => None,
    };
    backend
        .app
        .read(move |r| {
            let currency = r
                .setting::<String>("currency")
                .unwrap_or_else(|_| "EUR".to_owned());
            let empty = |currency: String| {
                serde_json::json!({
                    "projects": [],
                    "total_hours": Dec4::ZERO,
                    "total_amount": Dec4::ZERO,
                    "currency": currency,
                    "pending_approval_entry_ids": [],
                    "warning": null,
                })
            };
            let project_ids: Vec<i64> = if let Some(pid) = project_id {
                vec![pid]
            } else if let Some(cid) = client_id {
                let mut q = r.prepare("SELECT id FROM projects WHERE client_id = ?1 ORDER BY id")?;
                let rows = q
                    .query_map([cid], |x| x.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?;
                rows
            } else {
                let mut q = r.prepare("SELECT id FROM projects ORDER BY id")?;
                let rows = q
                    .query_map([], |x| x.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?;
                rows
            };
            let client_entries: Vec<i64> = if project_id.is_some() {
                Vec::new()
            } else if let Some(cid) = client_id {
                vec![cid]
            } else {
                let mut q = r.prepare(
                    "SELECT DISTINCT client_id FROM time_entries
                     WHERE project_id IS NULL AND client_id IS NOT NULL ORDER BY client_id",
                )?;
                let rows = q
                    .query_map([], |x| x.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?;
                rows
            };
            let mut entries: Vec<hours::BillEntry> = Vec::new();
            if !project_ids.is_empty() {
                let reach = hours::Reach {
                    project_ids: project_ids.clone(),
                    client_entries: None,
                    from: None,
                    to: None,
                };
                entries.extend(hours::unbilled(r, &reach)?);
            }
            for cid in client_entries {
                let reach = hours::Reach {
                    project_ids: Vec::new(),
                    client_entries: Some(cid),
                    from: None,
                    to: None,
                };
                entries.extend(hours::unbilled(r, &reach)?);
            }
            entries.sort_by_key(|e| (e.start_time, e.id));
            entries.retain(|e| project_id.is_none_or(|pid| e.project_id == Some(pid)));
            entries.retain(|e| client_id.is_none_or(|cid| e.client_id == Some(cid)));
            entries.retain(|e| start.is_none_or(|d| e.date >= d));
            entries.retain(|e| end.is_none_or(|d| e.date <= d));
            if entries.is_empty() {
                return Ok(empty(currency));
            }
            let mut project_clients: BTreeMap<i64, Option<i64>> = BTreeMap::new();
            {
                let mut q = r.prepare("SELECT id, client_id FROM projects")?;
                for row in q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, Option<i64>>(1)?)))? {
                    let (id, client) = row?;
                    project_clients.insert(id, client);
                }
            }
            let mut groups: Vec<((Option<i64>, Option<i64>), Vec<hours::BillEntry>)> = Vec::new();
            for entry in entries {
                let key = (
                    entry.project_id,
                    if entry.project_id.is_none() {
                        entry.client_id
                    } else {
                        None
                    },
                );
                match groups.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, list)) => list.push(entry),
                    None => groups.push((key, vec![entry])),
                }
            }
            groups.sort_by_key(|((pid, cid), _)| (pid.is_none(), pid.unwrap_or(0), cid.unwrap_or(0)));
            let mut project_rows = Vec::new();
            let mut total_hours = Dec4::ZERO;
            let mut total_amount = Dec4::ZERO;
            let mut all_ids: Vec<i64> = Vec::new();
            for ((pid, direct_client), list) in &groups {
                let mut hrs = Dec4::ZERO;
                let mut amount = Dec4::ZERO;
                let mut rates: Vec<Dec4> = Vec::new();
                let mut entry_ids = Vec::new();
                for e in list {
                    entry_ids.push(e.id);
                    all_ids.push(e.id);
                    let h = Dec4::hours_from_seconds(e.duration_seconds)?;
                    hrs = hrs.add(h)?;
                    let quantity = h.round_to(2)?;
                    let rate = hours::rate_of(r, e)?.unwrap_or(Dec4::ZERO);
                    if !rates.contains(&rate) {
                        rates.push(rate);
                    }
                    amount = amount.add(quantity.mul(rate)?)?;
                }
                let amount = amount.round_to(2)?;
                let rate = if rates.len() == 1 {
                    rates[0]
                } else if !hrs.is_zero() {
                    amount.div_to(hrs, 2)?
                } else {
                    Dec4::ZERO
                };
                let project_name = match pid {
                    Some(_) => list[0]
                        .project
                        .clone()
                        .unwrap_or_else(|| "Unknown".to_owned()),
                    None => "No project".to_owned(),
                };
                let row_client = match pid {
                    Some(id) => project_clients.get(id).copied().flatten(),
                    None => *direct_client,
                };
                total_hours = total_hours.add(hrs)?;
                total_amount = total_amount.add(amount)?;
                project_rows.push(serde_json::json!({
                    "project_id": pid,
                    "project_name": project_name,
                    "client_id": row_client,
                    "entry_count": list.len(),
                    "hours": hrs,
                    "hourly_rate": rate,
                    "amount": amount,
                    "entry_ids": entry_ids,
                }));
            }
            let total_amount = total_amount.round_to(2)?;
            let pending = pending_approval_ids(r, &all_ids)?;
            let warning = if pending.is_empty() {
                None
            } else {
                Some(format!(
                    "{} unbilled time {} pending approval and should be confirmed before invoicing.",
                    pending.len(),
                    if pending.len() == 1 {
                        "entry has"
                    } else {
                        "entries have"
                    }
                ))
            };
            Ok(serde_json::json!({
                "projects": project_rows,
                "total_hours": total_hours,
                "total_amount": total_amount,
                "currency": currency,
                "pending_approval_entry_ids": pending,
                "warning": warning,
            }))
        })
        .await
        .map_err(internal)
}

fn pending_approval_ids(r: &twb_core::Reader, ids: &[i64]) -> Result<Vec<i64>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let list = serde_json::to_string(ids)?;
    let mut q = r.prepare(
        "SELECT DISTINCT time_entry_id FROM time_entry_approvals
         WHERE status = 'pending' AND time_entry_id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut out: Vec<i64> = q
        .query_map([list], |x| x.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    out.sort_unstable();
    Ok(out)
}
