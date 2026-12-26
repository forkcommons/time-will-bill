//! The doors of the timerules area: overtime analytics (old `/api/analytics/overtime`) and the
//! recurring blocks (old `/api/recurring-blocks` and the `/api/v1/recurring-blocks` doors of the screens).

use std::collections::HashMap;

use serde::Serialize;
use serde_json::{Map, Value, json};
use ts_rs::TS;
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Query, Result, User};

use crate::rules::PeriodOvertime;
use crate::store::{self, EditBlock, NewBlock, RecurringBlock, RecurringChoices};

// ---------------------------------------------------------------------------
// Overtime analytics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct UserOvertime {
    pub username: String,
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub double_time_hours: Dec4,
    pub undertime_hours: Dec4,
    pub days_under: i64,
    pub total_hours: Dec4,
    pub days_with_overtime: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OvertimeSummary {
    pub total_regular_hours: Dec4,
    pub total_overtime_hours: Dec4,
    pub total_double_time_hours: Dec4,
    pub total_undertime_hours: Dec4,
    pub days_under: i64,
    pub total_hours: Dec4,
    pub overtime_percentage: Dec4,
    pub total_weighted_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct DailyPoint {
    pub date: String,
    pub regular_hours: Dec4,
    pub overtime_hours: Dec4,
    pub double_time_hours: Dec4,
    pub undertime_hours: Dec4,
    pub is_undertime: bool,
    pub total_hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OvertimeReply {
    pub period: String,
    pub start_date: Date,
    pub end_date: Date,
    pub users: Vec<UserOvertime>,
    pub summary: OvertimeSummary,
    pub daily_breakdown: Vec<DailyPoint>,
}

fn query_date(params: &HashMap<String, String>, key: &str) -> Option<String> {
    params
        .get(key)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn bad_dates() -> Error {
    Error::invalid("Invalid start_date or end_date")
}

/// The old `GET /api/analytics/overtime`.
pub async fn overtime_analytics(
    c: Ctx,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<OvertimeReply>> {
    let user = c.user()?;
    let today = c.today().await?;
    let period_param = params
        .get("period")
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let (period, start, end) = if period_param == "ytd" {
        (String::from("ytd"), Date::new(today.year(), 1, 1)?, today)
    } else if let (Some(start_text), Some(end_text)) = (
        query_date(&params, "start_date"),
        query_date(&params, "end_date"),
    ) {
        let start = Date::parse(&start_text).map_err(|_| bad_dates())?;
        let end = Date::parse(&end_text).map_err(|_| bad_dates())?;
        (String::from("range"), start, end)
    } else {
        let days = match params.get("days") {
            None => 30,
            Some(text) => text
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::invalid("Invalid days parameter"))?,
        };
        (String::from("range"), today.add_days(-days), today)
    };
    let reply = c
        .read(move |r| {
            let people: Vec<User> = if user.is_admin {
                let mut out = Vec::new();
                for id in store::active_user_ids(r)? {
                    if let Some(u) = User::load(r, id)? {
                        out.push(u);
                    }
                }
                out
            } else {
                vec![user.as_ref().clone()]
            };
            let mut users = Vec::new();
            let mut total_regular = Dec4::ZERO;
            let mut total_overtime = Dec4::ZERO;
            let mut total_double = Dec4::ZERO;
            let mut total_undertime = Dec4::ZERO;
            let mut total_days_under = 0i64;
            let mut total_weighted = Dec4::ZERO;
            for person in &people {
                let info = store::calculate_period_overtime(r, person, start, end, None)?;
                if info.total_hours <= Dec4::ZERO {
                    continue;
                }
                total_regular = total_regular.add(info.regular_hours)?;
                total_overtime = total_overtime.add(info.overtime_hours)?;
                total_double = total_double.add(info.double_time_hours)?;
                total_undertime = total_undertime.add(info.undertime_hours)?;
                total_days_under += info.days_under;
                total_weighted = total_weighted.add(info.weighted_hours)?;
                users.push(UserOvertime {
                    username: person.display_name().to_owned(),
                    regular_hours: info.regular_hours,
                    overtime_hours: info.overtime_hours,
                    double_time_hours: info.double_time_hours,
                    undertime_hours: info.undertime_hours,
                    days_under: info.days_under,
                    total_hours: info.total_hours,
                    days_with_overtime: info.days_with_overtime,
                });
            }
            let total_hours = total_regular
                .add(total_overtime)?
                .add(total_double)?
                .round_to(2)?;
            let overtime_percentage = if total_hours > Dec4::ZERO {
                total_overtime.percent_of(total_hours, 1)?
            } else {
                Dec4::ZERO
            };
            let daily_breakdown = if user.is_admin {
                Vec::new()
            } else {
                store::daily_breakdown(r, &user, start, end, None)?
                    .into_iter()
                    .map(|d| DailyPoint {
                        date: d.date_str,
                        regular_hours: d.regular_hours,
                        overtime_hours: d.overtime_hours,
                        double_time_hours: d.double_time_hours,
                        undertime_hours: d.undertime_hours,
                        is_undertime: d.is_undertime,
                        total_hours: d.total_hours,
                    })
                    .collect()
            };
            Ok(OvertimeReply {
                period: period.clone(),
                start_date: start,
                end_date: end,
                users,
                summary: OvertimeSummary {
                    total_regular_hours: total_regular.round_to(2)?,
                    total_overtime_hours: total_overtime.round_to(2)?,
                    total_double_time_hours: total_double.round_to(2)?,
                    total_undertime_hours: total_undertime.round_to(2)?,
                    days_under: total_days_under,
                    total_hours,
                    overtime_percentage,
                    total_weighted_hours: total_weighted.round_to(2)?,
                },
                daily_breakdown,
            })
        })
        .await?;
    Ok(Json(reply))
}

// ---------------------------------------------------------------------------
// Recurring blocks
// ---------------------------------------------------------------------------

fn object(body: &Value) -> Result<&Map<String, Value>> {
    body.as_object()
        .ok_or_else(|| Error::invalid("Send a JSON object."))
}

fn opt_string(body: &Map<String, Value>, key: &str, field: &str) -> Result<Option<String>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Error::field(field, "Enter a text.")),
    }
}

fn opt_id(body: &Map<String, Value>, key: &str, field: &str) -> Result<Option<i64>> {
    let bad = || Error::field(field, "Choose an entry from the list.");
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number.as_i64().map(Some).ok_or_else(bad),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text.trim().parse::<i64>().map(Some).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

fn flag(value: &Value, field: &str) -> Result<bool> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) => Ok(number.as_i64().is_some_and(|n| n != 0)),
        Value::Null => Ok(false),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "false" | "no" | "off" => Ok(false),
            "1" | "true" | "yes" | "on" => Ok(true),
            _ => Err(Error::field(field, "Choose yes or no.")),
        },
        _ => Err(Error::field(field, "Choose yes or no.")),
    }
}

/// The projects and tasks that the form of a block can choose.
pub async fn choices(c: Ctx) -> Result<Json<RecurringChoices>> {
    let user = c.user()?;
    let result = c.read(move |r| store::choices(r, &user)).await?;
    Ok(Json(result))
}

pub async fn list_blocks(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let blocks = c.read(move |r| store::list_blocks(r, user.id)).await?;
    Ok(Json(json!({"blocks": blocks})))
}

pub async fn get_block(c: Ctx, Path(id): Path<i64>) -> Result<Json<RecurringBlock>> {
    let user = c.user()?;
    let block = c
        .read(move |r| {
            let block = store::get_block(r, id)?;
            if block.user_id != user.id && !user.is_admin {
                return Err(Error::not_found("Recurring block not found"));
            }
            Ok(block)
        })
        .await?;
    Ok(Json(block))
}

pub async fn create_block(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = object(&body)?;
    let is_active = match map.get("is_active") {
        None => true,
        Some(v) => flag(v, "is_active")?,
    };
    let billable = match map.get("billable") {
        None => true,
        Some(v) => flag(v, "billable")?,
    };
    let new = NewBlock {
        name: opt_string(map, "name", "name")?,
        project_id: opt_id(map, "project_id", "project_id")?,
        task_id: opt_id(map, "task_id", "task_id")?,
        recurrence: opt_string(map, "recurrence", "recurrence")?,
        weekdays: opt_string(map, "weekdays", "weekdays")?,
        start_time_local: opt_string(map, "start_time_local", "start_time_local")?,
        end_time_local: opt_string(map, "end_time_local", "end_time_local")?,
        starts_on: opt_string(map, "starts_on", "starts_on")?,
        ends_on: opt_string(map, "ends_on", "ends_on")?,
        is_active,
        notes: opt_string(map, "notes", "notes")?,
        tags: opt_string(map, "tags", "tags")?,
        billable,
    };
    let block = c
        .write(move |tx| store::create_block(tx, &user, new))
        .await?;
    Ok(Json(json!({"success": true, "block": block})))
}

pub async fn update_block(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = object(&body)?;
    let mut edit = EditBlock::default();
    if map.contains_key("name") {
        edit.name = Some(opt_string(map, "name", "name")?.unwrap_or_default());
    }
    if map.contains_key("recurrence") {
        edit.recurrence = Some(opt_string(map, "recurrence", "recurrence")?.unwrap_or_default());
    }
    if map.contains_key("weekdays") {
        edit.weekdays = Some(opt_string(map, "weekdays", "weekdays")?.unwrap_or_default());
    }
    if map.contains_key("start_time_local") {
        edit.start_time_local =
            Some(opt_string(map, "start_time_local", "start_time_local")?.unwrap_or_default());
    }
    if map.contains_key("end_time_local") {
        edit.end_time_local =
            Some(opt_string(map, "end_time_local", "end_time_local")?.unwrap_or_default());
    }
    if map.contains_key("project_id") {
        let found = opt_id(map, "project_id", "project_id")?;
        edit.project_id =
            Some(found.ok_or_else(|| Error::field("project_id", "Choose a project."))?);
    }
    if map.contains_key("task_id") {
        edit.task_id = Some(opt_id(map, "task_id", "task_id")?);
    }
    if map.contains_key("is_active") {
        edit.is_active = Some(flag(
            map.get("is_active").unwrap_or(&Value::Null),
            "is_active",
        )?);
    }
    if map.contains_key("billable") {
        edit.billable = Some(flag(
            map.get("billable").unwrap_or(&Value::Null),
            "billable",
        )?);
    }
    if map.contains_key("starts_on") {
        edit.starts_on = Some(opt_string(map, "starts_on", "starts_on")?);
    }
    if map.contains_key("ends_on") {
        edit.ends_on = Some(opt_string(map, "ends_on", "ends_on")?);
    }
    if map.contains_key("notes") {
        edit.notes = Some(opt_string(map, "notes", "notes")?);
    }
    if map.contains_key("tags") {
        edit.tags = Some(opt_string(map, "tags", "tags")?);
    }
    let block = c
        .write(move |tx| store::update_block(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({"success": true, "block": block})))
}

pub async fn delete_block(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_block(tx, &user, id))
        .await?;
    Ok(Json(json!({"success": true})))
}

/// Makes the entries of a person's active blocks (an admin: of all blocks) for the next days.
pub async fn generate_blocks(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = match body.get("days") {
        None | Some(Value::Null) => 7,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(7),
        Some(Value::String(text)) => text.trim().parse::<i64>().unwrap_or(7),
        _ => 7,
    }
    .clamp(0, 366);
    let only_user = if user.is_admin { None } else { Some(user.id) };
    let created = c
        .write(move |tx| store::generate(tx, only_user, days))
        .await?;
    Ok(Json(json!({"success": true, "created": created})))
}

/// The old helper of the v1 overtime route: kept for the API docs of the area.
pub fn period_hours(info: &PeriodOvertime) -> Dec4 {
    info.total_hours
}
