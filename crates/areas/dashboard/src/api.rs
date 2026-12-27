//! The doors of the dashboard area.

use serde::Deserialize;
use twb_core::axum::body::Bytes;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Query, Result};

use crate::rules;
use crate::store::{
    self, DashboardDeadline, DashboardOverview, DashboardStats, DashboardTask, FocusToday,
    OverdueSummary, PreferencesReply, QuickStart, Sparklines, TimeByProject, TopProject,
    ValueDashboard,
};

/// `GET /api/v1/dashboard/overview`: all the data of the landing page in one read.
pub async fn overview(c: Ctx) -> Result<Json<DashboardOverview>> {
    let user = c.user()?;
    c.read(move |r| store::overview(r, &user)).await.map(Json)
}

/// Old `GET /api/dashboard/stats`.
pub async fn stats(c: Ctx) -> Result<Json<DashboardStats>> {
    let user = c.user()?;
    c.read(move |r| store::stats(r, &user)).await.map(Json)
}

/// Old `GET /api/dashboard/sparklines`.
pub async fn sparklines(c: Ctx) -> Result<Json<Sparklines>> {
    let user = c.user()?;
    c.read(move |r| store::sparklines(r, &user)).await.map(Json)
}

/// Old `GET /api/stats/value-dashboard`.
pub async fn value_dashboard(c: Ctx) -> Result<Json<ValueDashboard>> {
    let user = c.user()?;
    c.read(move |r| store::value_dashboard(r, &user))
        .await
        .map(Json)
}

/// Old `GET /dashboard/preferences`.
pub async fn preferences_get(c: Ctx) -> Result<Json<PreferencesReply>> {
    let user = c.user()?;
    c.read(move |r| store::preferences(r, &user))
        .await
        .map(Json)
}

fn string_list(value: Option<&Value>, field: &str, message: &str) -> Result<Vec<String>> {
    let Some(value) = value else {
        return Err(Error::field(field, message));
    };
    if value.is_null() {
        return Err(Error::field(field, message));
    }
    let list = value
        .as_array()
        .ok_or_else(|| Error::field(field, message))?;
    let mut out = Vec::new();
    for item in list {
        match item.as_str() {
            Some(s) => out.push(s.to_owned()),
            None => {
                return Err(Error::invalid(format!("Invalid widget id: {item}")));
            }
        }
    }
    Ok(out)
}

/// Old `POST /dashboard/preferences`: {grid} or {widget_ids, widget_order} or {reset}.
pub async fn preferences_post(c: Ctx, bytes: Bytes) -> Result<Json<PreferencesReply>> {
    let user = c.user()?;
    let data: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    let data = if data.is_object() { data } else { json!({}) };
    if rules::flag(data.get("reset")) {
        let reply = c.write(move |tx| store::reset(tx, &user)).await?;
        return Ok(Json(reply));
    }
    if let Some(grid) = data.get("grid").filter(|g| !g.is_null()) {
        let grid = grid.clone();
        let reply = c
            .write(move |tx| store::save_grid(tx, &user, &grid))
            .await?;
        return Ok(Json(reply));
    }
    let widget_ids = string_list(
        data.get("widget_ids"),
        "widget_ids",
        "widget_ids must be a list",
    )?;
    let widget_order = match data.get("widget_order") {
        None | Some(Value::Null) => None,
        Some(value) => Some(string_list(
            Some(value),
            "widget_order",
            "widget_order must be a list",
        )?),
    };
    // Validate the ids with the old messages before packing.
    if widget_ids.is_empty() {
        return Err(Error::invalid("Select at least one widget."));
    }
    if let Some(bad) = widget_ids
        .iter()
        .find(|w| !rules::VALID_WIDGET_IDS.contains(&w.as_str()))
    {
        return Err(Error::invalid(format!("Invalid widget id: {bad}")));
    }
    if let Some(order) = &widget_order
        && let Some(bad) = order
            .iter()
            .find(|w| !rules::VALID_WIDGET_IDS.contains(&w.as_str()))
    {
        return Err(Error::invalid(format!("Invalid widget id: {bad}")));
    }
    let reply = c
        .write(move |tx| store::save_legacy(tx, &user, &widget_ids, widget_order.as_deref()))
        .await?;
    Ok(Json(reply))
}

#[derive(Deserialize)]
pub struct ProjectQuery {
    days: Option<String>,
    limit: Option<String>,
}

fn number(value: Option<&str>, field: &str, default: i64) -> Result<i64> {
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => Ok(default),
        Some(text) => text
            .parse::<i64>()
            .map_err(|_| Error::field(field, "Enter a whole number.")),
    }
}

/// `GET /api/v1/dashboard/top-projects`.
pub async fn top_projects(c: Ctx, Query(q): Query<ProjectQuery>) -> Result<Json<Vec<TopProject>>> {
    let user = c.user()?;
    let days = number(q.days.as_deref(), "days", 30)?;
    let limit = number(q.limit.as_deref(), "limit", 5)?;
    c.read(move |r| store::top_projects(r, &user, days, limit))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/time-by-project`.
pub async fn time_by_project(c: Ctx, Query(q): Query<ProjectQuery>) -> Result<Json<TimeByProject>> {
    let user = c.user()?;
    let days = number(q.days.as_deref(), "days", 7)?;
    let limit = number(q.limit.as_deref(), "limit", 10)?;
    c.read(move |r| store::time_by_project(r, &user, days, limit))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/focus-today`.
pub async fn focus_today(c: Ctx) -> Result<Json<FocusToday>> {
    let user = c.user()?;
    c.read(move |r| store::focus_today(r, &user))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/tasks-due`.
pub async fn tasks_due(c: Ctx) -> Result<Json<Vec<DashboardTask>>> {
    let user = c.user()?;
    c.read(move |r| store::tasks_due_today(r, &user, 5))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/upcoming-deadlines`.
pub async fn upcoming_deadlines(c: Ctx) -> Result<Json<Vec<DashboardDeadline>>> {
    let user = c.user()?;
    c.read(move |r| store::upcoming_deadlines(r, &user, 10))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/quick-start`.
pub async fn quick_start(c: Ctx) -> Result<Json<QuickStart>> {
    let user = c.user()?;
    c.read(move |r| store::quick_start(r, &user))
        .await
        .map(Json)
}

/// `GET /api/v1/dashboard/overdue-invoices`.
pub async fn overdue_invoices(c: Ctx) -> Result<Json<Option<OverdueSummary>>> {
    let user = c.user()?;
    c.read(move |r| store::overdue_invoices(r, &user))
        .await
        .map(Json)
}
