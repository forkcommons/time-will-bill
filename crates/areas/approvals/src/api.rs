//! The doors of timesheet approval and locks.
//!
//! Old doors: `/api/v1/timesheet-periods/*`, `/api/v1/timesheet-policy`, `/api/v1/time-entry-approvals/*`,
//! `/api/approvals/pending`, `/api/approvals/bulk-approve`, and the old screens `/approvals`,
//! `/approvals/<id>` and `/workforce` (the timesheet and policy parts).

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Map, Value, json};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{Ctx, Date, Error, Json, ListQuery, Path, Query, Result, User, list::MAX_PER_PAGE};

use crate::rules::PeriodStatus;
use crate::store::{self, PeriodFilter, PolicyChange, TimesheetPolicy};

fn object(body: &Value) -> Result<&Map<String, Value>> {
    body.as_object()
        .ok_or_else(|| Error::invalid("Send a JSON object."))
}

fn bad_request(message: impl Into<String>) -> Error {
    Error::new(StatusCode::BAD_REQUEST, "validation_error", message)
}

fn denied(message: &'static str) -> Error {
    Error::new(StatusCode::FORBIDDEN, "forbidden", message)
}

fn opt_string(value: Option<&Value>, field: &str) -> Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        _ => Err(Error::field(field, "Enter a text.")),
    }
}

fn opt_trimmed(value: Option<&Value>, field: &str) -> Result<Option<String>> {
    Ok(opt_string(value, field)?
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty()))
}

fn opt_id(value: Option<&Value>, field: &str) -> Result<Option<i64>> {
    let bad = || Error::field(field, "Choose an entry from the list.");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number.as_i64().map(Some).ok_or_else(bad),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text.trim().parse::<i64>().map(Some).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

fn opt_date(value: Option<&Value>, field: &str) -> Result<Option<Date>> {
    match opt_trimmed(value, field)? {
        None => Ok(None),
        Some(text) => Date::parse(&text)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
    }
}

fn query_date(value: Option<String>, field: &str) -> Result<Option<Date>> {
    match value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
    {
        None => Ok(None),
        Some(text) => Date::parse(&text)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
    }
}

/// Old `bool(data.get(key))`: a missing key means no, a text "false" is no here (not true as in Python).
fn flag(value: Option<&Value>, field: &str) -> Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(Value::Number(number)) => Ok(number.as_i64().is_some_and(|n| n != 0)),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "false" | "no" | "off" => Ok(false),
            "1" | "true" | "yes" | "on" => Ok(true),
            _ => Err(Error::field(field, "Choose yes or no.")),
        },
        _ => Err(Error::field(field, "Choose yes or no.")),
    }
}

/// A list of user ids: an array (old API) or a comma-separated text (old form). `null` clears it.
fn id_list(value: Option<&Value>, field: &str) -> Result<Option<Vec<i64>>> {
    let bad = || Error::field(field, "Each approver must be a user id.");
    match value {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(Vec::new())),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::Number(number) => out.push(number.as_i64().ok_or_else(bad)?),
                    Value::String(text) if text.trim().is_empty() => {}
                    Value::String(text) => out.push(text.trim().parse::<i64>().map_err(|_| bad())?),
                    _ => return Err(bad()),
                }
            }
            Ok(Some(out))
        }
        Some(Value::String(text)) => {
            let mut out = Vec::new();
            for part in text.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                out.push(part.parse::<i64>().map_err(|_| bad())?);
            }
            Ok(Some(out))
        }
        _ => Err(Error::field(field, "Send a list of user ids.")),
    }
}

/// `reason` first, else `rejection_reason`, as the old reject route (`data.get("reason") or
/// data.get("rejection_reason")`). Empty text counts as missing.
fn reject_reason(body: &Map<String, Value>) -> Result<Option<String>> {
    let reason = opt_trimmed(body.get("reason"), "reason")?;
    if reason.is_some() {
        return Ok(reason);
    }
    opt_trimmed(body.get("rejection_reason"), "rejection_reason")
}

async fn require_approver(c: &Ctx, user: &User) -> Result<()> {
    let who = user.clone();
    let allowed = c.read(move |r| store::is_approver(r, &who)).await?;
    if allowed {
        Ok(())
    } else {
        Err(denied("Access denied"))
    }
}

// ---------------------------------------------------------------------------
// Timesheet periods and policy
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct PeriodQuery {
    user_id: Option<i64>,
    status: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct UserChoice {
    pub id: i64,
    pub username: String,
}

#[derive(Debug, Serialize, TS)]
pub struct PeriodChoices {
    pub users: Vec<UserChoice>,
}

/// `GET /api/v1/timesheet-periods` (API key `read:time_entries`). A person sees own periods only.
pub async fn list_periods(
    c: Ctx,
    Query(which): Query<PeriodQuery>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = match which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(text) => Some(PeriodStatus::parse(text.trim())?),
    };
    let start_date = query_date(which.start_date, "start_date")?;
    let end_date = query_date(which.end_date, "end_date")?;
    let filter = PeriodFilter {
        user_id: which.user_id,
        status,
        start_date,
        end_date,
    };
    query.per_page = query.per_page.or(Some(MAX_PER_PAGE));
    let page = c
        .read(move |r| store::page_periods(r, &user, &filter, &query))
        .await?;
    Ok(Json(page.also_as("timesheet_periods")?))
}

/// `GET /api/v1/timesheet-periods/choices`: the user list for the filter of the screen.
pub async fn period_choices(c: Ctx) -> Result<Json<PeriodChoices>> {
    let user = c.user()?;
    let users = c
        .read(move |r| {
            if !user.is_admin {
                return Ok(vec![UserChoice {
                    id: user.id,
                    username: user.username.clone(),
                }]);
            }
            let mut q =
                r.prepare("SELECT id, username FROM users ORDER BY username ASC, id ASC")?;
            let rows = q.query_map([], |row| {
                Ok(UserChoice {
                    id: row.get(0)?,
                    username: row.get(1)?,
                })
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(PeriodChoices { users }))
}

/// `POST /api/v1/timesheet-periods` (API key `write:time_entries`): makes or finds the week of a day.
pub async fn create_period(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let body = object(&body)?;
    let reference = opt_date(body.get("reference_date"), "reference_date")?;
    let period_type = match body.get("period_type") {
        None | Some(Value::Null) => "weekly".to_owned(),
        Some(Value::String(text)) => {
            let text = text.trim().to_lowercase();
            if text.is_empty() {
                "weekly".to_owned()
            } else {
                text
            }
        }
        _ => return Err(Error::field("period_type", "Enter a text.")),
    };
    let target = if user.is_admin {
        opt_id(body.get("user_id"), "user_id")?.unwrap_or(user.id)
    } else {
        user.id
    };
    let period = c
        .write(move |tx| {
            let exists: Option<i64> = tx
                .query_row("SELECT id FROM users WHERE id = ?1", [target], |row| {
                    row.get(0)
                })
                .optional()?;
            if exists.is_none() {
                return Err(Error::field("user_id", "Choose a user."));
            }
            let reference = match reference {
                Some(day) => day,
                None => tx.today()?,
            };
            store::get_or_create_period_for_date(tx, target, reference, &period_type)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"timesheet_period": period})),
    ))
}

/// `POST /api/v1/timesheet-periods/{period_id}/submit`.
pub async fn submit_period(c: Ctx, Path(period_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let period = c
        .write(move |tx| store::submit_period(tx, period_id, user.id))
        .await?;
    Ok(Json(json!({
        "message": "Timesheet period submitted",
        "timesheet_period": period,
    })))
}

/// `POST /api/v1/timesheet-periods/{period_id}/approve`: an admin or a policy approver.
pub async fn approve_period(
    c: Ctx,
    Path(period_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    require_approver(&c, &user).await?;
    let comment = opt_string(body.get("comment"), "comment")?;
    let approved = c
        .write(move |tx| store::approve_period(tx, period_id, user.id, comment.as_deref()))
        .await?;
    Ok(Json(json!({
        "message": "Timesheet period approved",
        "timesheet_period": approved.period,
    })))
}

/// `POST /api/v1/timesheet-periods/{period_id}/reject`: a reason is required.
pub async fn reject_period(
    c: Ctx,
    Path(period_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    require_approver(&c, &user).await?;
    let body = object(&body)?;
    let reason = opt_trimmed(body.get("reason"), "reason")?
        .ok_or_else(|| Error::field("reason", "reason is required"))?;
    let period = c
        .write(move |tx| store::reject_period(tx, period_id, user.id, &reason))
        .await?;
    Ok(Json(json!({
        "message": "Timesheet period rejected",
        "timesheet_period": period,
    })))
}

/// `POST /api/v1/timesheet-periods/{period_id}/close`: admins only.
pub async fn close_period(
    c: Ctx,
    Path(period_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(denied("Only admins can close periods"));
    }
    let reason = match &body {
        Value::Null => None,
        _ => {
            let body = object(&body)?;
            opt_string(body.get("reason"), "reason")?
        }
    };
    let period = c
        .write(move |tx| store::close_period(tx, period_id, user.id, reason.as_deref()))
        .await?;
    Ok(Json(json!({
        "message": "Timesheet period closed",
        "timesheet_period": period,
    })))
}

/// `DELETE /api/v1/timesheet-periods/{period_id}`: a draft or rejected period, by its owner or an admin.
pub async fn delete_period(c: Ctx, Path(period_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_period(tx, period_id, &user))
        .await?;
    Ok(Json(json!({"message": "Timesheet period deleted"})))
}

/// `GET /api/v1/timesheet-policy`: an admin or a policy approver.
pub async fn get_policy(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    require_approver(&c, &user).await?;
    let policy = c.write(store::get_or_create_default_policy).await?;
    Ok(Json(json!({"timesheet_policy": policy})))
}

/// `PUT` and `PATCH /api/v1/timesheet-policy`: admins only. A key that is not sent stays.
pub async fn update_policy(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(denied("Access denied"));
    }
    let body = object(&body)?;
    let has = |key: &str| body.contains_key(key);
    let default_period_type = if has("default_period_type") {
        Some(match body.get("default_period_type") {
            Some(Value::String(text)) => {
                let text = text.trim().to_lowercase();
                if text.is_empty() {
                    "weekly".to_owned()
                } else {
                    text
                }
            }
            None | Some(Value::Null) => "weekly".to_owned(),
            _ => return Err(Error::field("default_period_type", "Enter a text.")),
        })
    } else {
        None
    };
    let auto_lock_days =
        if has("auto_lock_days") {
            Some(match body.get("auto_lock_days") {
                None | Some(Value::Null) => None,
                Some(Value::Number(number)) => Some(number.as_i64().ok_or_else(|| {
                    Error::field("auto_lock_days", "Enter a whole number of days.")
                })?),
                Some(Value::String(text)) if text.trim().is_empty() => None,
                Some(Value::String(text)) => Some(text.trim().parse::<i64>().map_err(|_| {
                    Error::field("auto_lock_days", "Enter a whole number of days.")
                })?),
                _ => {
                    return Err(Error::field(
                        "auto_lock_days",
                        "Enter a whole number of days.",
                    ));
                }
            })
        } else {
            None
        };
    let approver_user_ids = id_list(body.get("approver_user_ids"), "approver_user_ids")?;
    let bool_change = |key: &str| -> Result<Option<bool>> {
        if has(key) {
            flag(body.get(key), key).map(Some)
        } else {
            Ok(None)
        }
    };
    let change = PolicyChange {
        default_period_type,
        auto_lock_days,
        approver_user_ids,
        enable_multi_level_approval: bool_change("enable_multi_level_approval")?,
        require_rejection_comment: bool_change("require_rejection_comment")?,
        enable_admin_override: bool_change("enable_admin_override")?,
    };
    let policy: TimesheetPolicy = c.write(move |tx| store::update_policy(tx, change)).await?;
    Ok(Json(json!({
        "message": "Timesheet policy updated",
        "timesheet_policy": policy,
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct RangeQuery {
    start_date: Option<String>,
    end_date: Option<String>,
}

/// `GET /api/v1/reports/locked-periods.csv` (old `/workforce/reports/locked-periods.csv`).
pub async fn locked_periods_csv(c: Ctx, Query(which): Query<RangeQuery>) -> Result<Response> {
    let user = c.user()?;
    require_approver(&c, &user).await?;
    let start_date = query_date(which.start_date, "start_date")?;
    let end_date = query_date(which.end_date, "end_date")?;
    let periods = c
        .read(move |r| store::locked_periods_report(r, start_date, end_date))
        .await?;
    let columns = vec![
        Column::new("id", "id"),
        Column::new("user_id", "user_id"),
        Column::new("period_type", "period_type"),
        Column::new("period_start", "period_start"),
        Column::new("period_end", "period_end"),
        Column::new("status", "status"),
        Column::new("closed_at", "closed_at"),
        Column::new("closed_by", "closed_by"),
        Column::new("close_reason", "close_reason"),
    ];
    let mut table = Table::new("Locked periods", columns);
    for period in &periods {
        table.row(vec![
            period.id.into(),
            period.user_id.into(),
            period.period_type.as_str().into(),
            period.period_start.into(),
            period.period_end.into(),
            period.status.as_str().into(),
            period.closed_at.into(),
            period.closed_by.into(),
            period.close_reason.clone().into(),
        ]);
    }
    table.download(&user, ExportFormat::Csv, "locked_periods", ',')
}

// ---------------------------------------------------------------------------
// Time entry approvals
// ---------------------------------------------------------------------------

/// `GET /api/v1/approvals/pending` (old `/api/approvals/pending`): the pending requests this
/// person may approve.
pub async fn pending_approvals(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let approvals = c
        .read(move |r| store::pending_for_approver(r, &user))
        .await?;
    Ok(Json(json!({"approvals": approvals})))
}

/// `GET /api/v1/approvals/mine`: the pending requests of this person (old "My Requests").
pub async fn my_approvals(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let approvals = c.read(move |r| store::pending_mine(r, &user)).await?;
    Ok(Json(json!({"approvals": approvals})))
}

/// `GET /api/v1/time-entry-approvals/{approval_id}` (API key `read:time_approvals`).
pub async fn get_time_entry_approval(c: Ctx, Path(approval_id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let approval = c
        .read(move |r| store::get_approval(r, &user, approval_id))
        .await?;
    Ok(Json(json!({"approval": approval})))
}

/// `POST /api/v1/time-entry-approvals/{approval_id}/approve` (API key `write:time_approvals`).
pub async fn approve_time_entry(
    c: Ctx,
    Path(approval_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let comment = match &body {
        Value::Null => None,
        _ => opt_string(object(&body)?.get("comment"), "comment")?,
    };
    let outcome = c
        .write(move |tx| store::approve(tx, &user, approval_id, comment))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": outcome.message,
        "approval": outcome.approval,
    })))
}

/// `POST /api/v1/time-entry-approvals/{approval_id}/reject` (API key `write:time_approvals`).
pub async fn reject_time_entry(
    c: Ctx,
    Path(approval_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let body = object(&body)?;
    let reason =
        reject_reason(body)?.ok_or_else(|| Error::field("reason", "Rejection reason required"))?;
    let outcome = c
        .write(move |tx| store::reject(tx, &user, approval_id, &reason))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": outcome.message,
        "approval": outcome.approval,
    })))
}

/// `POST /api/v1/time-entry-approvals/{approval_id}/cancel` (API key `write:time_approvals`).
pub async fn cancel_time_entry_approval(
    c: Ctx,
    Path(approval_id): Path<i64>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let outcome = c
        .write(move |tx| store::cancel_approval(tx, &user, approval_id))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": outcome.message,
        "approval": outcome.approval,
    })))
}

fn approval_ids(body: &Map<String, Value>, missing: &str) -> Result<Vec<i64>> {
    let items = match body.get("approval_ids") {
        Some(Value::Array(items)) if !items.is_empty() => items,
        _ => return Err(bad_request(missing)),
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = match item {
            Value::Number(number) => number.as_i64(),
            Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        };
        out.push(id.ok_or_else(|| Error::field("approval_ids", "Each id must be a number."))?);
    }
    Ok(out)
}

async fn bulk_answer(c: Ctx, body: Value, missing: &str) -> Result<Json<store::BulkOutcome>> {
    let user = c.user()?;
    let body = object(&body)?;
    let ids = approval_ids(body, missing)?;
    let comment = opt_string(body.get("comment"), "comment")?;
    let outcome = c
        .write(move |tx| store::bulk_approve(tx, &user, &ids, comment))
        .await?;
    Ok(Json(outcome))
}

/// `POST /api/v1/time-entry-approvals/bulk-approve` (API key `write:time_approvals`).
pub async fn bulk_approve(c: Ctx, Json(body): Json<Value>) -> Result<Json<store::BulkOutcome>> {
    bulk_answer(c, body, "approval_ids required").await
}

/// `POST /api/v1/approvals/bulk-approve` (old `/api/approvals/bulk-approve`).
pub async fn bulk_approve_legacy(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<Json<store::BulkOutcome>> {
    bulk_answer(c, body, "No approval IDs provided").await
}
