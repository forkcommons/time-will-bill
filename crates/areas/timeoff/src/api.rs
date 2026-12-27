//! The doors of time off: leave types, requests, balances, holidays and the country calendars.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::{StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::holidays;
use crate::pdf::{self, PdfRequest};
use crate::rules::TimeOffRequestStatus;
use crate::store::{
    self, Balance, CompanyHoliday, LeaveType, LeaveTypeValues, NewHoliday, NewRequest,
    TimeOffRequest,
};

// ----------------------------------------------------------------- helpers

fn text(value: Option<&Value>, field: &str) -> Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_owned()).filter(|s| !s.is_empty())),
        Some(_) => Err(Error::field(field, "Enter a text.")),
    }
}

fn flag(value: Option<&Value>, field: &str, default: bool) -> Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Number(n)) if n.as_i64() == Some(0) => Ok(false),
        Some(Value::Number(n)) if n.as_i64() == Some(1) => Ok(true),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" | "" => Ok(false),
            _ => Err(Error::field(field, "Choose yes or no.")),
        },
        Some(_) => Err(Error::field(field, "Choose yes or no.")),
    }
}

fn parse_dec(value: Option<&Value>, field: &str) -> Result<Option<Dec4>> {
    let bad = || Error::field(field, "Enter a number, like 12.50.");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::Number(n)) => Dec4::parse(&n.to_string()).map(Some).map_err(|_| bad()),
        Some(Value::String(s)) => Dec4::parse(s).map(Some).map_err(|_| bad()),
        Some(_) => Err(bad()),
    }
}

fn parse_id(value: Option<&Value>, field: &str) -> Result<Option<i64>> {
    let bad = || Error::field(field, "Choose an entry from the list.");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map(Some).ok_or_else(bad),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s.trim().parse().map(Some).map_err(|_| bad()),
        Some(_) => Err(bad()),
    }
}

fn parse_date_text(value: Option<&str>, field: &str) -> Result<Option<Date>> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => Date::parse(s)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
    }
}

fn parse_date_value(value: Option<&Value>, field: &str) -> Result<Option<Date>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_date_text(Some(s), field),
        Some(_) => Err(Error::field(field, "Enter a date, like 2026-03-04.")),
    }
}

// ----------------------------------------------------------------- reply shapes

#[derive(Debug, Serialize, TS)]
pub struct LeaveTypesReply {
    pub leave_types: Vec<LeaveType>,
}

#[derive(Debug, Serialize, TS)]
pub struct BalancesReply {
    pub balances: Vec<Balance>,
    pub as_of: Date,
    pub overtime_ytd_hours: Dec4,
    pub overtime_leave_type_id: Option<i64>,
    pub can_approve: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct RequestDetailReply {
    pub time_off_request: TimeOffRequest,
    pub can_approve: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct CountriesReply {
    pub countries: Vec<holidays::CountryInfo>,
}

#[derive(Debug, Serialize, TS)]
pub struct CalendarReply {
    pub country: String,
    pub region: Option<String>,
    pub holidays: Vec<holidays::HolidayOccurrence>,
}

#[derive(Debug, Serialize, TS)]
pub struct ImportReply {
    pub message: String,
    pub created: usize,
    pub skipped: usize,
    pub holidays: Vec<CompanyHoliday>,
}

// ----------------------------------------------------------------- leave types

#[derive(Debug, Default, Deserialize)]
pub struct LeaveTypesQuery {
    enabled_only: Option<String>,
}

pub async fn list_leave_types(
    c: Ctx,
    Query(which): Query<LeaveTypesQuery>,
) -> Result<Json<LeaveTypesReply>> {
    let _user = c.user()?;
    let enabled_only = which
        .enabled_only
        .as_deref()
        .unwrap_or("true")
        .trim()
        .eq_ignore_ascii_case("true");
    let leave_types = c
        .read(move |r| store::list_leave_types(r, enabled_only))
        .await?;
    Ok(Json(LeaveTypesReply { leave_types }))
}

fn leave_type_values(base: LeaveTypeValues, body: &Value) -> Result<LeaveTypeValues> {
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    let mut v = base;
    for (key, value) in sent {
        match key.as_str() {
            "name" => v.name = text(Some(value), "name")?.unwrap_or_default(),
            "code" => v.code = text(Some(value), "code")?.unwrap_or_default(),
            "is_paid" => v.is_paid = flag(Some(value), "is_paid", true)?,
            "enabled" => v.enabled = flag(Some(value), "enabled", true)?,
            "annual_allowance_hours" => {
                v.annual_allowance_hours = parse_dec(Some(value), "annual_allowance_hours")?
            }
            "accrual_hours_per_month" => {
                v.accrual_hours_per_month = parse_dec(Some(value), "accrual_hours_per_month")?
            }
            "carryover_max_hours" => {
                v.carryover_max_hours = parse_dec(Some(value), "carryover_max_hours")?
            }
            "carryover_expiry" => v.carryover_expiry = text(Some(value), "carryover_expiry")?,
            _ => {}
        }
    }
    Ok(v)
}

pub async fn create_leave_type(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let _user = c.user()?;
    let values = leave_type_values(
        LeaveTypeValues {
            name: String::new(),
            code: String::new(),
            is_paid: true,
            annual_allowance_hours: None,
            accrual_hours_per_month: None,
            enabled: true,
            carryover_max_hours: None,
            carryover_expiry: None,
        },
        &body,
    )?;
    let created = c
        .write(move |tx| store::create_leave_type(tx, values))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Leave type created", "leave_type": created})),
    ))
}

pub async fn update_leave_type(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let _user = c.user()?;
    let saved = c
        .write(move |tx| {
            let base = store::find_leave_type(tx, id)?
                .ok_or_else(|| Error::not_found("Leave type not found"))?;
            let values = leave_type_values(
                LeaveTypeValues {
                    name: base.name,
                    code: base.code,
                    is_paid: base.is_paid,
                    annual_allowance_hours: base.annual_allowance_hours,
                    accrual_hours_per_month: base.accrual_hours_per_month,
                    enabled: base.enabled,
                    carryover_max_hours: base.carryover_max_hours,
                    carryover_expiry: base.carryover_expiry,
                },
                &body,
            )?;
            store::update_leave_type(tx, id, values)
        })
        .await?;
    Ok(Json(
        json!({"message": "Leave type updated", "leave_type": saved}),
    ))
}

pub async fn delete_leave_type(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _user = c.user()?;
    c.write(move |tx| store::delete_leave_type(tx, id)).await?;
    Ok(Json(json!({"message": "Leave type deleted"})))
}

// ----------------------------------------------------------------- requests

#[derive(Debug, Default, Deserialize)]
pub struct RequestsQuery {
    status: Option<String>,
    user_id: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
}

pub async fn list_requests(
    c: Ctx,
    Query(which): Query<RequestsQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let status = which
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(TimeOffRequestStatus::parse)
        .transpose()?;
    let user_id = match which
        .user_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            s.parse::<i64>()
                .map_err(|_| Error::field("user_id", "Choose a person from the list."))?,
        ),
    };
    let filter = store::RequestFilter {
        status,
        user_id,
        start_date: parse_date_text(which.start_date.as_deref(), "start_date")?,
        end_date: parse_date_text(which.end_date.as_deref(), "end_date")?,
    };
    let (page, approver) = c
        .read(move |r| {
            let approver = store::can_approve(r, &user)?;
            let page = store::page_requests(r, &user, &filter, &query)?;
            Ok((page, approver))
        })
        .await?;
    let mut reply = page.also_as("time_off_requests")?;
    reply["can_approve"] = json!(approver);
    Ok(Json(reply))
}

pub async fn get_request(c: Ctx, Path(id): Path<i64>) -> Result<Json<RequestDetailReply>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let approver = store::can_approve(r, &user)?;
            let found = store::find_request(r, id)?
                .ok_or_else(|| Error::not_found("Time-off request not found"))?;
            if found.user_id != user.id && !approver {
                return Err(Error::not_found("Time-off request not found"));
            }
            Ok(RequestDetailReply {
                time_off_request: found,
                can_approve: approver,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn create_request(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    let leave_type_id = parse_id(sent.get("leave_type_id"), "leave_type_id")?;
    let start_date = parse_date_value(sent.get("start_date"), "start_date")?;
    let end_date = parse_date_value(sent.get("end_date"), "end_date")?;
    let (Some(leave_type_id), Some(start_date), Some(end_date)) =
        (leave_type_id, start_date, end_date)
    else {
        return Err(Error::invalid(
            "leave_type_id, start_date and end_date are required",
        ));
    };
    let requested_hours = match sent.get("requested_hours") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(
            Dec4::parse(&n.to_string())
                .map_err(|_| Error::invalid("requested_hours must be numeric"))?,
        ),
        Some(Value::String(s)) => {
            Some(Dec4::parse(s).map_err(|_| Error::invalid("requested_hours must be numeric"))?)
        }
        Some(_) => return Err(Error::invalid("requested_hours must be numeric")),
    };
    let comment = text(sent.get("comment"), "comment")?;
    let submit = flag(sent.get("submit"), "submit", true)?;
    let start_half_day = flag(sent.get("start_half_day"), "start_half_day", false)?;
    let end_half_day = flag(sent.get("end_half_day"), "end_half_day", false)?;
    let created = c
        .write(move |tx| {
            store::create_request(
                tx,
                &user,
                NewRequest {
                    leave_type_id,
                    start_date,
                    end_date,
                    requested_hours,
                    comment,
                    submit,
                    start_half_day,
                    end_half_day,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Time-off request created", "time_off_request": created})),
    ))
}

fn review_comment(body: &Value) -> Result<Option<String>> {
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    text(sent.get("comment"), "comment")
}

async fn review(c: Ctx, id: i64, body: Value, approve: bool) -> Result<Json<Value>> {
    let user = c.user()?;
    let comment = review_comment(&body)?;
    let updated = c
        .write(move |tx| {
            if !store::can_approve(tx, &user)? {
                return Err(Error::forbidden());
            }
            store::review_request(tx, &user, id, approve, comment)
        })
        .await?;
    let message = if approve {
        "Time-off request approved"
    } else {
        "Time-off request rejected"
    };
    Ok(Json(
        json!({"message": message, "time_off_request": updated}),
    ))
}

pub async fn approve_request(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    review(c, id, body, true).await
}

pub async fn reject_request(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    review(c, id, body, false).await
}

pub async fn cancel_request(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let updated = c
        .write(move |tx| store::cancel_request(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"message": "Time-off request cancelled", "time_off_request": updated}),
    ))
}

pub async fn delete_request(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_request(tx, &user, id))
        .await?;
    Ok(Json(json!({"message": "Time-off request deleted"})))
}

pub async fn request_pdf(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let bytes = c
        .read(move |r| {
            let approver = store::can_approve(r, &user)?;
            let found = store::find_request(r, id)?
                .ok_or_else(|| Error::not_found("Time-off request not found"))?;
            if found.user_id != user.id && !approver {
                return Err(Error::not_found("Time-off request not found"));
            }
            type Person = (Option<String>, Option<String>, String);
            let person = |id: i64| -> Result<Person> {
                type PersonRow = (Option<String>, Option<String>, String);
                let row: Option<PersonRow> = r
                    .query_row(
                        "SELECT full_name, email, username FROM users WHERE id = ?1",
                        [id],
                        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
                    )
                    .optional()?;
                Ok(row.unwrap_or((None, None, String::new())))
            };
            let (full_name, email, username) = person(found.user_id)?;
            let zone = match twb_core::User::load(r, found.user_id)? {
                Some(owner) => r.zone_of(&owner)?,
                None => r.office_zone()?,
            };
            let user_name = full_name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| username.clone());
            let reviewer_name = match found.reviewed_by {
                Some(reviewer_id) => {
                    let (name, _, reviewer_username) = person(reviewer_id)?;
                    Some(
                        name.filter(|n| !n.trim().is_empty())
                            .unwrap_or(reviewer_username),
                    )
                }
                None => None,
            };
            let company_name: String = r.setting("company_name").unwrap_or_default();
            let doc = PdfRequest {
                user_name,
                user_email: email,
                leave_type: found.leave_type.clone(),
                start_date: found.start_date,
                end_date: found.end_date,
                requested_hours: found.requested_hours,
                status: found.status.as_str().to_owned(),
                submitted_at: found.submitted_at,
                requested_comment: found.requested_comment.clone(),
                reviewer_name,
                reviewed_at: found.reviewed_at,
                review_comment: found.review_comment.clone(),
                company_name,
                generated_at: r.now(),
                zone,
            };
            pdf::build(&doc)
        })
        .await?;
    let disposition = format!("attachment; filename=\"time_off_request_{id}.pdf\"");
    let mut response = bytes.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/pdf"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&disposition).map_err(Error::internal)?,
    );
    Ok(response)
}

// ----------------------------------------------------------------- balances

#[derive(Debug, Default, Deserialize)]
pub struct BalancesQuery {
    user_id: Option<String>,
    as_of: Option<String>,
}

pub async fn balances(c: Ctx, Query(which): Query<BalancesQuery>) -> Result<Json<BalancesReply>> {
    let user = c.user()?;
    let requested_user = match which
        .user_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(
            s.parse::<i64>()
                .map_err(|_| Error::field("user_id", "Choose a person from the list."))?,
        ),
    };
    let as_of = parse_date_text(which.as_of.as_deref(), "as_of")?;
    let reply = c
        .read(move |r| {
            let target = if user.is_admin {
                requested_user.unwrap_or(user.id)
            } else {
                user.id
            };
            let day = match as_of {
                Some(d) => d,
                None if target == user.id => r.today_for(&user)?,
                None => {
                    let target_user = twb_core::User::load(r, target)?
                        .ok_or_else(|| Error::not_found("User not found"))?;
                    r.today_for(&target_user)?
                }
            };
            let approver = store::can_approve(r, &user)?;
            let balances = store::balances(r, target, day)?;
            let overtime = store::overtime_ytd(r, target, day)?;
            let overtime_type = store::get_overtime_leave_type(r)?.map(|lt| lt.id);
            Ok(BalancesReply {
                balances,
                as_of: day,
                overtime_ytd_hours: overtime,
                overtime_leave_type_id: overtime_type,
                can_approve: approver,
            })
        })
        .await?;
    Ok(Json(reply))
}

// ----------------------------------------------------------------- holidays

#[derive(Debug, Default, Deserialize)]
pub struct HolidaysQuery {
    start_date: Option<String>,
    end_date: Option<String>,
}

pub async fn list_holidays(
    c: Ctx,
    Query(which): Query<HolidaysQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let start_date = parse_date_text(which.start_date.as_deref(), "start_date")?;
    let end_date = parse_date_text(which.end_date.as_deref(), "end_date")?;
    let page = c
        .read(move |r| store::page_holidays(r, &user, start_date, end_date, &query))
        .await?;
    Ok(Json(page.also_as("holidays")?))
}

pub async fn create_holiday(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let _user = c.user()?;
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    let name = text(sent.get("name"), "name")?.unwrap_or_default();
    let start_date = parse_date_value(sent.get("start_date"), "start_date")?;
    let end_date = parse_date_value(sent.get("end_date"), "end_date")?;
    let (Some(start_date), Some(end_date)) = (start_date, end_date) else {
        return Err(Error::invalid("name, start_date and end_date are required"));
    };
    if name.is_empty() {
        return Err(Error::invalid("name, start_date and end_date are required"));
    }
    let region = text(sent.get("region"), "region")?;
    let enabled = flag(sent.get("enabled"), "enabled", true)?;
    let created = c
        .write(move |tx| {
            store::create_holiday(
                tx,
                NewHoliday {
                    name,
                    start_date,
                    end_date,
                    region,
                    enabled,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Holiday created", "holiday": created})),
    ))
}

pub async fn delete_holiday(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let _user = c.user()?;
    c.write(move |tx| store::delete_holiday(tx, id)).await?;
    Ok(Json(json!({"message": "Holiday deleted"})))
}

pub async fn holiday_countries(c: Ctx) -> Result<Json<CountriesReply>> {
    let _user = c.user()?;
    Ok(Json(CountriesReply {
        countries: holidays::countries()?,
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct CalendarQuery {
    country: Option<String>,
    region: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
}

pub async fn holiday_calendar(
    c: Ctx,
    Query(which): Query<CalendarQuery>,
) -> Result<Json<CalendarReply>> {
    let _user = c.user()?;
    let country = which
        .country
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| Error::field("country", "Choose a country."))?
        .to_ascii_uppercase();
    let region = which
        .region
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_ascii_uppercase);
    let start = parse_date_text(which.start_date.as_deref(), "start_date")?
        .ok_or_else(|| Error::field("start_date", "Enter the first day."))?;
    let end = parse_date_text(which.end_date.as_deref(), "end_date")?
        .ok_or_else(|| Error::field("end_date", "Enter the last day."))?;
    let list = holidays::occurrences(&country, region.as_deref(), start, end)?;
    Ok(Json(CalendarReply {
        country,
        region,
        holidays: list,
    }))
}

pub async fn import_holidays(c: Ctx, Json(body): Json<Value>) -> Result<Json<ImportReply>> {
    let _user = c.user()?;
    let empty = Map::new();
    let sent = body.as_object().unwrap_or(&empty);
    let country = text(sent.get("country"), "country")?
        .ok_or_else(|| Error::field("country", "Choose a country."))?
        .to_ascii_uppercase();
    let region = text(sent.get("region"), "region")?;
    let start = parse_date_value(sent.get("start_date"), "start_date")?
        .ok_or_else(|| Error::field("start_date", "Enter the first day."))?;
    let end = parse_date_value(sent.get("end_date"), "end_date")?
        .ok_or_else(|| Error::field("end_date", "Enter the last day."))?;
    let (created, skipped, holidays) = c
        .write(move |tx| store::import_holidays(tx, &country, region.as_deref(), start, end))
        .await?;
    let message = format!("Imported {created} holidays, skipped {skipped} that were there");
    Ok(Json(ImportReply {
        message,
        created,
        skipped,
        holidays,
    }))
}
