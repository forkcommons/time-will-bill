//! The doors: utilization, capacity, project forecast, analytics forecasts, resource allocation,
//! the team schedule and the planning assignments.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::extract::RawQuery;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::OptionalExtension;
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Result, User};

use crate::analytics::{
    HoursForecast, OrgUtilizationForecast, hours_forecast, org_utilization_forecast,
    resource_allocation,
};
use crate::forecast::ForecastPayload;
use crate::rules;
use crate::schedule::{
    AssignmentChange, AssignmentInput, PlanningBoard, SchedulePayload, build_schedule,
    create_assignment, delete_assignment, update_assignment,
};
use crate::utilization::{CapacityRow, UtilizationReport, capacity_rows, export_delimiter, report};

/// Query parameters, with the keys that may appear more than once.
struct Params(Vec<(String, String)>);

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Params {
    fn new(raw: Option<String>) -> Params {
        let mut pairs = Vec::new();
        if let Some(raw) = raw {
            for part in raw.split('&') {
                if part.is_empty() {
                    continue;
                }
                let (key, value) = part.split_once('=').unwrap_or((part, ""));
                pairs.push((decode(key), decode(value)));
            }
        }
        Params(pairs)
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn all(&self, key: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

fn int_param(params: &Params, key: &str, default: i64) -> Result<i64> {
    match params.get(key).map(str::trim).filter(|v| !v.is_empty()) {
        Some(text) => text
            .parse::<i64>()
            .map_err(|_| Error::invalid("Invalid parameters")),
        None => Ok(default),
    }
}

fn optional_date(params: &Params, key: &str) -> Result<Option<Date>> {
    match params.get(key).map(str::trim).filter(|v| !v.is_empty()) {
        Some(text) => Date::parse(text)
            .map(Some)
            .map_err(|_| Error::field(key, "Invalid date; use YYYY-MM-DD")),
        None => Ok(None),
    }
}

fn required_dates(params: &Params, missing_message: &str) -> Result<(Date, Date)> {
    let start = params
        .get("start_date")
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let end = params
        .get("end_date")
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let (Some(start), Some(end)) = (start, end) else {
        return Err(Error::invalid(missing_message));
    };
    match (Date::parse(start), Date::parse(end)) {
        (Ok(start), Ok(end)) => Ok((start, end)),
        _ => Err(Error::invalid(missing_message)),
    }
}

fn parse_ids(values: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<i64> {
    values
        .into_iter()
        .filter_map(|v| v.as_ref().trim().parse::<i64>().ok())
        .collect()
}

// ---------------------------------------------------------------------------
// Utilization and capacity
// ---------------------------------------------------------------------------

/// The reply of `GET /api/v1/reports/capacity`.
#[derive(Debug, Serialize, TS)]
pub struct CapacityReply {
    pub capacity: Vec<CapacityRow>,
    pub start_date: Date,
    pub end_date: Date,
}

/// Old `/reports/utilization` with `?export=csv`.
pub async fn utilization(c: Ctx, RawQuery(raw): RawQuery) -> Result<Response> {
    let user = c.user()?;
    let params = Params::new(raw);
    let today = c.read(|r| r.today()).await?;
    let end = optional_date(&params, "end_date")?.unwrap_or(today);
    let start = optional_date(&params, "start_date")?.unwrap_or_else(|| end.add_days(-30));
    let group_by = if params.get("group_by").map(str::trim) == Some("project") {
        "project"
    } else {
        "user"
    };
    let ids = parse_ids(params.all("user_id"));
    let export = params
        .get("export")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("csv"));
    let view = user.clone();
    let (report, delimiter): (UtilizationReport, char) = c
        .read(move |r| {
            let found = report(r, &view, start, end, group_by, &ids)?;
            Ok((found, export_delimiter(r)))
        })
        .await?;
    if !export {
        return Ok(Json(report).into_response());
    }
    let mut table = Table::new(
        "Utilization",
        vec![
            Column::new("name", "Name"),
            Column::new("billable_hours", "Billable Hours").decimals(2),
            Column::new("non_billable_hours", "Non-billable Hours").decimals(2),
            Column::new("total_hours", "Total Hours").decimals(2),
            Column::new("utilization_rate", "Utilization %").decimals(1),
        ],
    );
    for row in &report.rows {
        table.row(vec![
            row.name.clone().into(),
            row.billable_hours.into(),
            row.non_billable_hours.into(),
            row.total_hours.into(),
            row.utilization_rate.into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, "utilization", delimiter)
}

fn capacity_ids(params: &Params, user: &User) -> Option<Vec<i64>> {
    if !user.is_admin {
        return Some(vec![user.id]);
    }
    let raw = params.get("user_ids").unwrap_or("");
    let parsed = parse_ids(raw.split(','));
    if parsed.is_empty() {
        None
    } else {
        Some(parsed)
    }
}

/// Old `GET /api/v1/reports/capacity`.
pub async fn capacity(c: Ctx, RawQuery(raw): RawQuery) -> Result<Json<CapacityReply>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let (start, end) = required_dates(&params, "start_date and end_date are required")?;
    let ids = capacity_ids(&params, &user);
    let rows = c
        .read(move |r| capacity_rows(r, start, end, ids.as_deref()))
        .await?;
    Ok(Json(CapacityReply {
        capacity: rows,
        start_date: start,
        end_date: end,
    }))
}

/// Old `/workforce/reports/capacity.csv`.
pub async fn capacity_csv(c: Ctx, RawQuery(raw): RawQuery) -> Result<Response> {
    let user = c.user()?;
    let params = Params::new(raw);
    let (start, end) = required_dates(
        &params,
        "Start date and end date are required for capacity export",
    )?;
    let ids = capacity_ids(&params, &user);
    let (rows, delimiter) = c
        .read(move |r| {
            let rows = capacity_rows(r, start, end, ids.as_deref())?;
            Ok((rows, export_delimiter(r)))
        })
        .await?;
    let mut table = Table::new(
        "Capacity",
        vec![
            Column::new("user_id", "user_id"),
            Column::new("username", "username"),
            Column::new("expected_hours", "expected_hours").decimals(2),
            Column::new("allocated_hours", "allocated_hours").decimals(2),
            Column::new("time_off_hours", "time_off_hours").decimals(2),
            Column::new("available_hours", "available_hours").decimals(2),
            Column::new("utilization_pct", "utilization_pct").decimals(2),
        ],
    );
    for row in &rows {
        table.row(vec![
            row.user_id.into(),
            row.username.clone().into(),
            row.expected_hours.into(),
            row.allocated_hours.into(),
            row.time_off_hours.into(),
            row.available_hours.into(),
            row.utilization_pct.into(),
        ]);
    }
    let name = format!("capacity_report_{start}_{end}");
    table.download(&user, ExportFormat::Csv, &name, delimiter)
}

// ---------------------------------------------------------------------------
// Project forecast
// ---------------------------------------------------------------------------

/// Old `GET /api/projects/<id>/forecast` (`?ai=true&refresh=true`).
pub async fn project_forecast(
    c: Ctx,
    Path(project_id): Path<i64>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let include_ai = rules::truthy(params.get("ai"));
    let refresh = rules::truthy(params.get("refresh"));
    // The person must see the project before the cache is read: a cached reply must not show
    // the forecast of a project they may not open.
    let viewer = user.clone();
    let project = c
        .read(move |r| twb_projects::store::visible(r, &viewer, project_id))
        .await?;
    if refresh {
        crate::forecast::cache_bust(project_id);
    }
    let kind = if include_ai { "ai" } else { "deterministic" };
    let now = c.app.now().unix();
    if !refresh && let Some(cached) = crate::forecast::cache_get(project_id, kind, now) {
        return Ok(Json(cached));
    }
    let project_for_read = project.clone();
    let (forecast, ai_enabled, today) = c
        .read(move |r| {
            let forecast = crate::forecast::deterministic(r, &project_for_read)?;
            let ai_enabled = crate::ai::is_enabled(r)?;
            let today = r.today()?;
            Ok((forecast, ai_enabled, today))
        })
        .await?;
    let mut payload = ForecastPayload {
        ok: true,
        project_id,
        project_name: project.name.clone(),
        ai_enabled,
        forecast: forecast.clone(),
        ai: None,
    };
    if include_ai {
        let mut insights = crate::ai::ai_insights(&c, &project, &forecast, today).await?;
        let code = insights.error_code.clone();
        let ok = insights.ok;
        insights.error = code.or_else(|| {
            if ok {
                None
            } else {
                Some("ai_error".to_owned())
            }
        });
        payload.ai = Some(insights);
    }
    let value = serde_json::to_value(&payload)?;
    crate::forecast::cache_set(project_id, kind, value.clone(), now);
    Ok(Json(value))
}

// ---------------------------------------------------------------------------
// Analytics forecasts
// ---------------------------------------------------------------------------

/// Old `GET /api/analytics/org-forecast` (`?days=90&forecast_weeks=4`), admin only.
pub async fn org_forecast(c: Ctx, RawQuery(raw): RawQuery) -> Result<Json<OrgUtilizationForecast>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let params = Params::new(raw);
    let days = int_param(&params, "days", 90)?;
    let weeks = int_param(&params, "forecast_weeks", 4)?;
    let data = c
        .read(move |r| {
            let end = r.today()?;
            let start = end.add_days(-days);
            org_utilization_forecast(r, start, end, weeks)
        })
        .await?;
    Ok(Json(data))
}

/// Old `GET /api/analytics/hours-forecast` (`?days=30&forecast_days=7`).
pub async fn hours_forecast_api(c: Ctx, RawQuery(raw): RawQuery) -> Result<Json<HoursForecast>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let days = int_param(&params, "days", 30)?;
    let forecast_days = int_param(&params, "forecast_days", 7)?.min(14);
    let data = c
        .read(move |r| hours_forecast(r, &user, days, forecast_days))
        .await?;
    Ok(Json(data))
}

/// Old `GET /api/budget/resource-allocation/<id>` (`?days=30`).
pub async fn resource_allocation_api(
    c: Ctx,
    Path(project_id): Path<i64>,
    RawQuery(raw): RawQuery,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let days = int_param(&params, "days", 30)?;
    let view = user.clone();
    let data = c
        .read(move |r| resource_allocation(r, &view, project_id, days))
        .await?;
    let mut value = serde_json::to_value(&data)?;
    // `cost` is an object in the replies of other areas (prices, projects), so it is not a price
    // key of the registry; it is hidden here for a person who may not see costs.
    if !user.see_costs() {
        if let Some(users) = value["users"].as_array_mut() {
            for row in users {
                row["cost"] = Value::Null;
            }
        }
        value["total_cost"] = Value::Null;
    }
    Ok(Json(value))
}

// ---------------------------------------------------------------------------
// Team schedule
// ---------------------------------------------------------------------------

/// Old `GET /api/v1/resource-scheduling` (`?week_of=&user_id=`).
pub async fn resource_schedule(c: Ctx, RawQuery(raw): RawQuery) -> Result<Json<SchedulePayload>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let today = c.read(|r| r.today()).await?;
    let week_of = optional_date(&params, "week_of")?.unwrap_or(today);
    let ids = parse_ids(params.all("user_id"));
    let ids = if ids.is_empty() { None } else { Some(ids) };
    let payload = c
        .read(move |r| build_schedule(r, &user, week_of, ids.as_deref()))
        .await?;
    Ok(Json(payload))
}

#[derive(Debug, Deserialize)]
pub struct AllocationInput {
    task_id: Option<i64>,
    user_id: Option<i64>,
    date: Option<Value>,
    due_date: Option<Value>,
    estimated_hours: Option<Value>,
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_owned()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Old `POST /api/v1/resource-scheduling/allocations`.
pub async fn create_allocation(
    c: Ctx,
    Json(input): Json<AllocationInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let mut problem: Option<Error> = None;
    let mut add = |field: &str, message: &str| {
        problem = Some(match problem.take() {
            Some(e) => e.and_field(field, message),
            None => Error::invalid(message).and_field(field, message),
        });
    };
    if input.task_id.is_none() {
        add("task_id", "Required");
    }
    if input.user_id.is_none() {
        add("user_id", "Required");
    }
    let date_text = input
        .date
        .as_ref()
        .and_then(value_text)
        .filter(|t| !t.is_empty())
        .or_else(|| {
            input
                .due_date
                .as_ref()
                .and_then(value_text)
                .filter(|t| !t.is_empty())
        });
    if date_text.is_none() {
        add("date", "Required (YYYY-MM-DD)");
    }
    if let Some(error) = problem {
        return Err(error);
    }
    let due_date = Date::parse(date_text.as_deref().unwrap_or(""))
        .map_err(|_| Error::field("date", "Invalid date; use YYYY-MM-DD"))?;
    let estimated_hours = match &input.estimated_hours {
        None | Some(Value::Null) => None,
        Some(value) => {
            let parsed = match value {
                Value::Number(number) => Dec4::parse(&number.to_string()),
                Value::String(text) => Dec4::parse(text.trim()),
                _ => Err(Error::invalid("Must be a number")),
            };
            Some(parsed.map_err(|_| Error::field("estimated_hours", "Must be a number"))?)
        }
    };
    let task_id = input.task_id.unwrap_or(0);
    let user_id = input.user_id.unwrap_or(0);
    let view = user.clone();
    let assignees = c
        .read(move |r| {
            let access = twb_tasks::store::task_access(r, &view, task_id)?;
            match access {
                None => return Err(Error::not_found("Task not found")),
                Some(access) if !access.view => return Err(Error::not_found("Task not found")),
                Some(access) if !access.edit => {
                    return Err(Error::new(
                        StatusCode::FORBIDDEN,
                        "forbidden",
                        "You do not have permission to edit this task",
                    ));
                }
                Some(_) => {}
            }
            let active: Option<i64> = r
                .query_row(
                    "SELECT is_active FROM users WHERE id = ?1",
                    [user_id],
                    |row| row.get(0),
                )
                .optional()?;
            if active != Some(1) {
                return Err(Error::not_found("User not found"));
            }
            let mut q = r.prepare("SELECT user_id FROM task_assignees WHERE task_id = ?1")?;
            let ids = q
                .query_map([task_id], |row| row.get::<_, i64>(0))?
                .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })
        .await?;
    let actor = user.clone();
    let task = c
        .write(move |tx| {
            let mut ids = assignees;
            if !ids.contains(&user_id) {
                ids.push(user_id);
            }
            twb_tasks::store::save_task(
                tx,
                Some(&actor),
                twb_tasks::store::TaskSave {
                    id: Some(task_id),
                    due_date: Some(due_date),
                    estimated_hours,
                    assignee_ids: Some(ids),
                    ..Default::default()
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "allocation": {
                "user_id": user_id,
                "task_id": task.id,
                "project_id": task.project_id,
                "date": due_date,
                "planned_hours": task.estimated_hours.unwrap_or(Dec4::ZERO),
                "task_name": task.name,
            }
        })),
    ))
}

// ---------------------------------------------------------------------------
// The team planning board (line 90)
// ---------------------------------------------------------------------------

/// `GET /api/v1/planning/schedule?week_of=&view=week|day&user_id=` (more than one `user_id`,
/// or `user_ids=1,2`, shows those people; none shows all).
pub async fn planning_schedule(c: Ctx, RawQuery(raw): RawQuery) -> Result<Json<PlanningBoard>> {
    let user = c.user()?;
    let params = Params::new(raw);
    let today = c.read(|r| r.today()).await?;
    let day = optional_date(&params, "week_of")?.unwrap_or(today);
    let view = if params
        .get("view")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("day"))
    {
        "day"
    } else {
        "week"
    };
    let mut ids: Vec<i64> = parse_ids(params.all("user_id"));
    ids.extend(parse_ids(params.get("user_ids").unwrap_or("").split(',')));
    ids.sort_unstable();
    ids.dedup();
    let only_users = if ids.is_empty() { None } else { Some(ids) };
    let board = c
        .read(move |r| crate::schedule::board(r, &user, day, view, only_users.as_deref()))
        .await?;
    Ok(Json(board))
}

pub async fn assignment_create(
    c: Ctx,
    Json(input): Json<AssignmentInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let view = c
        .write(move |tx| create_assignment(tx, &user, input))
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "assignment": view }))))
}

pub async fn assignment_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(change): Json<AssignmentChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let view = c
        .write(move |tx| update_assignment(tx, &user, id, change))
        .await?;
    Ok(Json(json!({ "assignment": view })))
}

pub async fn assignment_delete(c: Ctx, Path(id): Path<i64>) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| delete_assignment(tx, &user, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
