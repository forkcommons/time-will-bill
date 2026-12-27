//! The doors of scheduled reports: the old `/api/reports/scheduled` API and the save views
//! choice, plus the clean `/api/v1/` doors that the screens use.

use serde_json::{Map, Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Json, Path, Result};

use crate::rules;
use crate::store::{self, ScheduleEdit, TriggerOutcome};

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn old_error(
    status: StatusCode,
    code: &'static str,
    message: impl Into<String>,
) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({
            "success": false,
            "error": message.into(),
            "code": code,
            "fields": {},
        })),
    )
}

fn text_param(data: &Map<String, Value>, key: &str) -> Option<String> {
    match data.get(key) {
        Some(Value::String(s)) => Some(s.trim().to_owned()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// The schedules as the list door sends them. A schedule whose saved view is gone keeps
/// `saved_view_name: null`, so the screen shows its error badge and Fix button.
fn schedule_values(schedules: Vec<store::Schedule>) -> Vec<Value> {
    schedules
        .into_iter()
        .map(|schedule| serde_json::to_value(&schedule).unwrap_or(Value::Null))
        .collect()
}

/// `GET /api/reports/scheduled` (old): all schedules for an administrator, own for others.
pub async fn list(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let filter = (!user.is_admin).then_some(user.id);
    let schedules = c
        .read(move |r| store::list_schedules(r, filter, false))
        .await?;
    Ok((
        StatusCode::OK,
        Json(json!({"schedules": schedule_values(schedules)})),
    ))
}

/// `POST /api/reports/scheduled` (old).
pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let data = object(body);
    let saved_view_id = rules::number_of(data.get("saved_view_id")).unwrap_or(0);
    let recipients = text_param(&data, "recipients").unwrap_or_default();
    let cadence = text_param(&data, "cadence").unwrap_or_default();
    if saved_view_id <= 0 || recipients.is_empty() || cadence.is_empty() {
        return Ok(old_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "Please fill in all required fields.",
        ));
    }
    let split = rules::flag(data.get("split_by_custom_field"));
    let custom_field_name = text_param(&data, "custom_field_name").filter(|s| !s.is_empty());
    if split && custom_field_name.is_none() {
        return Ok(old_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "Please specify a custom field name when enabling report iteration.",
        ));
    }
    let new = store::NewSchedule {
        saved_view_id,
        recipients,
        cadence,
        cron: text_param(&data, "cron").filter(|s| !s.is_empty()),
        timezone: text_param(&data, "timezone").filter(|s| !s.is_empty()),
        split_by_salesman: split,
        salesman_field_name: custom_field_name,
        email_distribution_mode: text_param(&data, "email_distribution_mode")
            .filter(|s| !s.is_empty()),
        recipient_email_template: text_param(&data, "recipient_email_template")
            .filter(|s| !s.is_empty()),
        use_last_month_dates: rules::flag(data.get("use_last_month_dates")),
    };
    let schedule = match c
        .write(move |tx| store::create_schedule(tx, &user, new))
        .await
    {
        Ok(schedule) => schedule,
        Err(error) => {
            return Ok(old_error(
                StatusCode::BAD_REQUEST,
                "validation_error",
                error.message,
            ));
        }
    };
    Ok((
        StatusCode::OK,
        Json(json!({
            "success": true,
            "schedule": {
                "id": schedule.id,
                "saved_view_name": schedule.saved_view_name.unwrap_or_else(|| "Unknown".to_owned()),
                "recipients": schedule.recipients,
                "cadence": schedule.cadence,
                "next_run_at": schedule.next_run_at,
            },
        })),
    ))
}

/// `DELETE /api/reports/scheduled/{schedule_id}` (old).
pub async fn delete(c: Ctx, Path(schedule_id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let id = user.id;
    match c
        .write(move |tx| store::delete_schedule(tx, id, schedule_id))
        .await
    {
        Ok(()) => Ok((StatusCode::OK, Json(json!({"success": true})))),
        Err(error) => Ok(old_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            error.message,
        )),
    }
}

/// `POST /api/reports/scheduled/{schedule_id}/toggle` (old).
pub async fn toggle(c: Ctx, Path(schedule_id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    match c
        .write(move |tx| store::toggle_schedule(tx, &user, schedule_id))
        .await
    {
        Ok(schedule) => Ok((
            StatusCode::OK,
            Json(json!({"success": true, "active": schedule.active})),
        )),
        Err(error) => Ok(old_error(error.status, error.code, error.message)),
    }
}

/// `POST /api/reports/scheduled/{schedule_id}/trigger` (old): sends now for a test.
pub async fn trigger(c: Ctx, Path(schedule_id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let schedule = c.read(move |r| store::find(r, schedule_id)).await?;
    let Some(schedule) = schedule else {
        return Ok(old_error(
            StatusCode::NOT_FOUND,
            "not_found",
            "Schedule not found",
        ));
    };
    if schedule.created_by != user.id && !user.is_admin {
        return Ok(old_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Permission denied",
        ));
    }
    let view = c
        .read(move |r| store::find_view(r, schedule.saved_view_id))
        .await?;
    if view.is_none() {
        return Ok(old_error(
            StatusCode::BAD_REQUEST,
            "validation_error",
            "Saved report view not found",
        ));
    }
    match store::generate_and_send_report(&c.app, schedule_id).await {
        Ok(TriggerOutcome {
            message,
            sent_count,
        }) => Ok((
            StatusCode::OK,
            Json(json!({"success": true, "message": message, "sent_count": sent_count})),
        )),
        Err(error) => Ok(old_error(
            if error.status == StatusCode::FORBIDDEN {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            },
            "validation_error",
            error.message,
        )),
    }
}

/// `GET /api/reports/saved-views` (old): the saved report views of the person.
pub async fn saved_views(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let id = user.id;
    let views = c.read(move |r| store::list_saved_views(r, id)).await?;
    Ok(Json(json!({"saved_views": views})))
}

/// `POST /api/v1/reports/scheduled/{schedule_id}/delete`: the delete of the schedule screen.
pub async fn screen_delete(
    c: Ctx,
    Path(schedule_id): Path<i64>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let id = user.id;
    match c
        .write(move |tx| store::delete_schedule(tx, id, schedule_id))
        .await
    {
        Ok(()) => Ok((
            StatusCode::OK,
            Json(json!({"success": true, "message": "Scheduled report deleted successfully."})),
        )),
        Err(error) => Ok(old_error(error.status, error.code, error.message)),
    }
}

/// `POST /api/v1/reports/scheduled/{schedule_id}/fix`: the fix action of the screen.
pub async fn fix(c: Ctx, Path(schedule_id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    match c
        .write(move |tx| store::fix_schedule(tx, &user, schedule_id))
        .await
    {
        Ok(outcome) => Ok((
            StatusCode::OK,
            Json(json!({
                "success": true,
                "outcome": outcome.outcome,
                "message": outcome.message,
            })),
        )),
        Err(error) => Ok(old_error(error.status, error.code, error.message)),
    }
}

/// `PUT /api/v1/reports/scheduled/{schedule_id}`: the old `update_schedule`.
pub async fn update(
    c: Ctx,
    Path(schedule_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let data = object(body);
    let edit = ScheduleEdit {
        recipients: data
            .get("recipients")
            .and_then(Value::as_str)
            .map(str::to_owned),
        cadence: data
            .get("cadence")
            .and_then(Value::as_str)
            .map(str::to_owned),
        cron: data.get("cron").map(|v| {
            v.as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        }),
        timezone: data.get("timezone").map(|v| {
            v.as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        }),
        active: data.get("active").map(|v| rules::flag(Some(v))),
    };
    let id = user.id;
    match c
        .write(move |tx| store::update_schedule(tx, id, schedule_id, edit))
        .await
    {
        Ok(schedule) => Ok((
            StatusCode::OK,
            Json(json!({
                "success": true,
                "message": "Schedule updated successfully.",
                "schedule": schedule,
            })),
        )),
        Err(error) => Ok(old_error(error.status, error.code, error.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_view_keeps_a_null_name_for_the_fix_button() {
        let now = twb_core::Instant::parse("2026-03-04T10:00:00Z").unwrap();
        let schedule = store::Schedule {
            id: 1,
            saved_view_id: 99,
            saved_view_name: None,
            recipients: "one@example.test".to_owned(),
            cadence: "daily".to_owned(),
            cron: None,
            timezone: None,
            next_run_at: None,
            last_run_at: None,
            active: true,
            split_by_salesman: false,
            salesman_field_name: None,
            email_distribution_mode: None,
            recipient_email_template: None,
            use_last_month_dates: false,
            created_by: 1,
            created_at: now,
            updated_at: now,
        };
        let items = schedule_values(vec![schedule]);
        assert!(items[0]["saved_view_name"].is_null(), "{}", items[0]);
    }
}
