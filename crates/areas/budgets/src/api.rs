//! The doors of the budgets area: the old `/api/budget/*` doors, the old `/api/v1/budget-alerts`
//! API, and the `/api/v1/budgets/*` doors that the screens use.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Query, Result};

use crate::store::{
    self, EstimateActuals, PersonBudget, ProjectBudgetView, TaskBudget, TimesheetWarningReply,
};

fn query_i64(params: &HashMap<String, String>, key: &str) -> Option<i64> {
    params.get(key).and_then(|v| v.trim().parse::<i64>().ok())
}

/// People who may not see prices get no money words in the alert text.
fn hide_alert_money(alerts: &mut [store::BudgetAlert], user: &twb_core::User) {
    if user.see_prices() {
        return;
    }
    for alert in alerts {
        let hours = alert.alert_type.starts_with("hours_");
        let base = alert.alert_type.trim_start_matches("hours_");
        alert.message = match (hours, base) {
            (false, "warning_80") => "Budget warning: the threshold was reached.",
            (false, "warning_100") => "Budget limit reached.",
            (false, "over_budget") => "Over budget.",
            (true, "warning_80") => "Hours budget warning: the threshold was reached.",
            (true, "warning_100") => "Hours budget limit reached.",
            (true, "over_budget") => "Over the hours budget.",
            _ => "Budget alert",
        }
        .to_owned();
    }
}

fn query_days(params: &HashMap<String, String>, default: i64) -> i64 {
    query_i64(params, "days").unwrap_or(default)
}

/// The old `/api/budget/alerts` reply: `{alerts, count}`.
pub async fn alerts_old(
    c: Ctx,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let viewer = user.clone();
    let project_id = query_i64(&params, "project_id");
    let acknowledged = params
        .get("acknowledged")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let mut alerts = c
        .read(move |r| store::alerts(r, &user, project_id, acknowledged, true))
        .await?;
    hide_alert_money(&mut alerts, &viewer);
    Ok(Json(json!({"alerts": alerts, "count": alerts.len()})))
}

/// The old `/api/budget/alerts/{id}/acknowledge` reply.
pub async fn acknowledge_old(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let (alert, already) = c
        .write(move |tx| {
            let old = store::get_alert(tx, id)?;
            let already = old.is_acknowledged;
            let alert = store::acknowledge(tx, &user, id)?;
            Ok((alert, already))
        })
        .await?;
    if already {
        return Ok(Json(json!({"message": "Alert already acknowledged"})));
    }
    Ok(Json(
        json!({"message": "Alert acknowledged successfully", "alert": alert}),
    ))
}

pub async fn burn_rate(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = query_days(&params, 30);
    let result = c
        .read(move |r| {
            if !store::can_open_budget(r, &user, project_id)? {
                return Err(Error::not_found("Project not found"));
            }
            store::calculate_burn_rate(r, project_id, days)?
                .ok_or_else(|| Error::not_found("Project not found or no data available"))
        })
        .await?;
    Ok(Json(serde_json::to_value(result)?))
}

pub async fn completion_estimate(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = query_days(&params, 30);
    let result = c
        .read(move |r| {
            if !store::can_open_budget(r, &user, project_id)? {
                return Err(Error::not_found("Project not found"));
            }
            store::estimate_completion_date(r, project_id, days)?
                .ok_or_else(|| Error::not_found("Project not found or no budget set"))
        })
        .await?;
    Ok(Json(serde_json::to_value(result)?))
}

pub async fn resource_allocation(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = query_days(&params, 30);
    let result = c
        .read(move |r| {
            if !store::can_open_budget(r, &user, project_id)? {
                return Err(Error::not_found("Project not found"));
            }
            store::analyze_resource_allocation(r, &user, project_id, days)?
                .ok_or_else(|| Error::not_found("Project not found"))
        })
        .await?;
    Ok(Json(serde_json::to_value(result)?))
}

pub async fn cost_trends(
    c: Ctx,
    Path(project_id): Path<i64>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = query_days(&params, 90);
    let granularity = params
        .get("granularity")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "week".to_owned());
    if !["day", "week", "month"].contains(&granularity.as_str()) {
        return Err(Error::invalid(
            "Invalid granularity. Use day, week, or month",
        ));
    }
    let result = c
        .read(move |r| {
            if !store::can_open_budget(r, &user, project_id)? {
                return Err(Error::not_found("Project not found"));
            }
            store::analyze_cost_trends(r, project_id, days, &granularity)?
                .ok_or_else(|| Error::not_found("Project not found"))
        })
        .await?;
    Ok(Json(serde_json::to_value(result)?))
}

pub async fn status(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let result = c
        .read(move |r| {
            let (_, status) = store::status_of(r, &user, project_id)?
                .ok_or_else(|| Error::not_found("Project not found"))?;
            status.ok_or_else(|| Error::not_found("Project not found or no budget set"))
        })
        .await?;
    Ok(Json(serde_json::to_value(result)?))
}

pub async fn summary(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let result = c.read(move |r| store::summary(r, &user)).await?;
    Ok(Json(serde_json::to_value(result)?))
}

async fn check_project(c: Ctx, project_id: i64) -> Result<Json<Value>> {
    let _ = c.user()?;
    let (name, alerts) = c
        .write(move |tx| {
            let raw = twb_projects::store::raw_by_id(tx, project_id)?
                .ok_or_else(|| Error::not_found("Project not found"))?;
            let alerts = store::check_budget_alerts(tx, project_id)?;
            Ok((raw.name, alerts))
        })
        .await?;
    let count = alerts.len();
    Ok(Json(json!({
        "message": format!("Checked alerts for project {name}"),
        "alerts_created": count,
        "alerts": alerts,
    })))
}

pub async fn check_alerts_old(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    check_project(c, project_id).await
}

pub async fn check_alerts_new(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    check_project(c, project_id).await
}

// ---------------------------------------------------------------------------
// Old `/api/v1/budget-alerts`
// ---------------------------------------------------------------------------

fn pagination(total: i64, page: u32, per_page: u32) -> Value {
    let pages = if per_page == 0 {
        0
    } else {
        (total + per_page as i64 - 1) / per_page as i64
    };
    let has_next = (page as i64) < pages;
    let has_prev = page > 1;
    json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": has_prev,
        "next_page": if has_next { Some(page + 1) } else { None },
        "prev_page": if has_prev { Some(page - 1) } else { None },
    })
}

pub async fn list_v1(c: Ctx, Query(params): Query<HashMap<String, String>>) -> Result<Json<Value>> {
    let user = c.user()?;
    let viewer = user.clone();
    let project_id = query_i64(&params, "project_id");
    let page = query_i64(&params, "page").unwrap_or(1).max(1) as u32;
    let per_page = query_i64(&params, "per_page").unwrap_or(50).clamp(1, 100) as u32;
    let mut result = c
        .read(move |r| store::alert_page(r, &user, project_id, page, per_page))
        .await?;
    hide_alert_money(&mut result.items, &viewer);
    Ok(Json(json!({
        "alerts": result.items,
        "pagination": pagination(result.total, result.page, result.per_page),
    })))
}

pub async fn create_v1(
    c: Ctx,
    Json(input): Json<store::AlertInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let new = store::new_alert_from_input(input)?;
    let alert = c
        .write(move |tx| {
            let exists: i64 = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
                [new.project_id],
                |x| x.get(0),
            )?;
            if exists == 0 {
                return Err(Error::field("project_id", "Project not found"));
            }
            store::insert_alert(tx, &new)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Budget alert created successfully", "alert": alert})),
    ))
}

pub async fn ack_v1(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::acknowledge(tx, &user, id)).await?;
    Ok(Json(json!({"message": "Alert acknowledged"})))
}

// ---------------------------------------------------------------------------
// New `/api/v1/budgets/*`
// ---------------------------------------------------------------------------

pub async fn view(c: Ctx, Path(project_id): Path<i64>) -> Result<Json<ProjectBudgetView>> {
    let user = c.user()?;
    let viewer = user.clone();
    let mut result = c.read(move |r| store::view(r, &user, project_id)).await?;
    hide_alert_money(&mut result.alerts, &viewer);
    Ok(Json(result))
}

#[derive(Debug, Deserialize, TS)]
pub struct PersonBudgetInput {
    #[serde(default)]
    #[ts(optional)]
    pub budget_hours: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub budget_amount: Option<Dec4>,
}

pub async fn set_person(
    c: Ctx,
    Path((project_id, user_id)): Path<(i64, i64)>,
    Json(input): Json<PersonBudgetInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let saved: Option<PersonBudget> = c
        .write(move |tx| {
            store::set_person_budget(
                tx,
                &user,
                project_id,
                user_id,
                input.budget_hours,
                input.budget_amount,
            )
        })
        .await?;
    Ok(Json(json!({"person_budget": saved})))
}

pub async fn delete_person(
    c: Ctx,
    Path((project_id, user_id)): Path<(i64, i64)>,
) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| store::set_person_budget(tx, &user, project_id, user_id, None, None))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn whole_number<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<i64>, D::Error> {
    use serde::de::Error;
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| D::Error::custom("Enter a whole number.")),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| D::Error::custom("Enter a whole number.")),
        Some(_) => Err(D::Error::custom("Enter a whole number.")),
    }
}

#[derive(Debug, Deserialize, TS)]
pub struct TaskBudgetInput {
    #[serde(default)]
    #[ts(optional)]
    pub budget_hours: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub budget_amount: Option<Dec4>,
    #[serde(default, deserialize_with = "whole_number")]
    #[ts(optional)]
    pub threshold_percent: Option<i64>,
}

pub async fn set_task(
    c: Ctx,
    Path((project_id, task_id)): Path<(i64, i64)>,
    Json(input): Json<TaskBudgetInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let saved: Option<TaskBudget> = c
        .write(move |tx| {
            store::set_task_budget(
                tx,
                &user,
                project_id,
                task_id,
                input.budget_hours,
                input.budget_amount,
                input.threshold_percent,
            )
        })
        .await?;
    Ok(Json(json!({"task_budget": saved})))
}

pub async fn delete_task(
    c: Ctx,
    Path((project_id, task_id)): Path<(i64, i64)>,
) -> Result<StatusCode> {
    let user = c.user()?;
    c.write(move |tx| store::set_task_budget(tx, &user, project_id, task_id, None, None, None))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, TS)]
pub struct SettingsInput {
    pub resets_monthly: bool,
}

pub async fn set_settings(
    c: Ctx,
    Path(project_id): Path<i64>,
    Json(input): Json<SettingsInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let value = c
        .write(move |tx| store::set_resets_monthly(tx, &user, project_id, input.resets_monthly))
        .await?;
    Ok(Json(json!({"resets_monthly": value})))
}

pub async fn estimate_actuals(c: Ctx) -> Result<Json<EstimateActuals>> {
    let user = c.user()?;
    let result = c.read(move |r| store::estimate_actuals(r, &user)).await?;
    Ok(Json(result))
}

pub async fn timesheet_warning(
    c: Ctx,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<TimesheetWarningReply>> {
    let user = c.user()?;
    let project_id = query_i64(&params, "project_id")
        .ok_or_else(|| Error::field("project_id", "Choose a project."))?;
    let task_id = query_i64(&params, "task_id");
    let hours_text = params
        .get("hours")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("hours", "Enter the hours of the entry."))?;
    let hours = Dec4::parse(&hours_text)
        .map_err(|_| Error::field("hours", "Enter the hours as a number."))?;
    if hours < Dec4::ZERO {
        return Err(Error::field("hours", "The hours cannot be negative."));
    }
    let work_date = match params
        .get("work_date")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(text) => Date::parse(text)
            .map_err(|_| Error::field("work_date", "Enter a date, like 2026-03-04."))?,
        None => c.today().await?,
    };
    let warnings = c
        .read(move |r| store::timesheet_warnings(r, &user, project_id, task_id, work_date, hours))
        .await?;
    Ok(Json(TimesheetWarningReply { warnings }))
}
