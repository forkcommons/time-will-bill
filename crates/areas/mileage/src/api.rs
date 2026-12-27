//! The doors of mileage, per diem and per diem rates.
//! Old `/api/v1/` doors keep their path, method and field names. Doors that the old screens
//! called elsewhere (`/api/mileage`, `/per-diem/...`) live under `/api/v1/`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Map, Value, json};
use twb_core::table::{Column, ExportFormat, Table};
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Page, Path, Query, Reader, Result, User};

use crate::pdf;
use crate::rules::{self, Status};
use crate::store::{
    self, BulkResult, MileageEntry, MileageFilter, MileageSummary, PerDiem, PerDiemFilter,
    PerDiemRate, PerDiemSummary,
};

// ===========================================================================
// Parsing helpers
// ===========================================================================

fn missing(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    }
}

fn parse_text(value: &Value, field: &str) -> Result<Option<String>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.trim().to_owned()).filter(|s| !s.is_empty())),
        _ => Err(Error::field(field, "Enter a text.")),
    }
}

fn parse_dec_opt(value: &Value, field: &str) -> Result<Option<Dec4>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Dec4::parse(s)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
        Value::Number(_) => serde_json::from_value::<Dec4>(value.clone())
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a number, like 12.50.")),
        _ => Err(Error::field(field, "Enter a number, like 12.50.")),
    }
}

fn parse_dec_required(map: &Map<String, Value>, field: &str) -> Result<Dec4> {
    let value = map.get(field).unwrap_or(&Value::Null);
    parse_dec_opt(value, field)?.ok_or_else(|| Error::field(field, "Enter a number, like 12.50."))
}

fn parse_int_opt(value: &Value, field: &str) -> Result<Option<i64>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a whole number.")),
        Value::Number(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(field, "Enter a whole number.")),
        _ => Err(Error::field(field, "Enter a whole number.")),
    }
}

fn parse_bool_opt(value: &Value, field: &str) -> Result<Option<bool>> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(*b)),
        Value::Number(n) => Ok(Some(n.as_i64().unwrap_or(0) != 0)),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "" => Ok(None),
            "1" | "true" | "on" | "yes" => Ok(Some(true)),
            "0" | "false" | "off" | "no" => Ok(Some(false)),
            _ => Err(Error::field(field, "Say yes or no.")),
        },
        _ => Err(Error::field(field, "Say yes or no.")),
    }
}

fn parse_date_opt(value: &Value, field: &str) -> Result<Option<Date>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Date::parse(s)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
        _ => Err(Error::field(field, "Enter a date, like 2026-03-04.")),
    }
}

fn parse_date_required(map: &Map<String, Value>, field: &str) -> Result<Date> {
    let value = map.get(field).unwrap_or(&Value::Null);
    parse_date_opt(value, field)?.ok_or_else(|| Error::field(field, "This field is required."))
}

fn parse_time_opt(value: &Value, field: &str) -> Result<Option<i32>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => rules::parse_time(s)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
        _ => Err(Error::field(field, "Enter a time, like 09:30.")),
    }
}

fn parse_status_opt(value: &Value) -> Result<Option<Status>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Status::parse(s).map(Some),
        _ => Err(Error::field(
            "status",
            "Choose pending, approved, rejected or reimbursed.",
        )),
    }
}

fn text_change(map: &Map<String, Value>, key: &str) -> Result<Option<Option<String>>> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(v) => Ok(Some(parse_text(v, key)?)),
    }
}

fn dec_change(map: &Map<String, Value>, key: &str) -> Result<Option<Option<Dec4>>> {
    match map.get(key) {
        None => Ok(None),
        Some(v) => Ok(Some(parse_dec_opt(v, key)?)),
    }
}

fn int_change(map: &Map<String, Value>, key: &str) -> Result<Option<Option<i64>>> {
    match map.get(key) {
        None => Ok(None),
        Some(v) => Ok(Some(parse_int_opt(v, key)?)),
    }
}

fn date_change(map: &Map<String, Value>, key: &str) -> Result<Option<Option<Date>>> {
    match map.get(key) {
        None => Ok(None),
        Some(v) => Ok(Some(parse_date_opt(v, key)?)),
    }
}

fn bool_change(map: &Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match map.get(key) {
        None => Ok(None),
        Some(v) => parse_bool_opt(v, key),
    }
}

fn as_map(body: &Value) -> Result<&Map<String, Value>> {
    body.as_object()
        .ok_or_else(|| Error::invalid("Send a JSON object."))
}

fn ids_from(map: &Map<String, Value>, keys: &[&str]) -> Result<Vec<i64>> {
    let value = keys.iter().find_map(|k| map.get(*k));
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| {
                parse_int_opt(v, keys[0])?
                    .ok_or_else(|| Error::field(keys[0], "Choose at least one entry."))
            })
            .collect(),
        Some(_) => Err(Error::field(keys[0], "Send a list of ids.")),
    }
}

fn raw_text(map: &Map<String, Value>, key: &str) -> String {
    match map.get(key) {
        Some(Value::String(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

// ===========================================================================
// List query helpers
// ===========================================================================

#[derive(Debug, Default, Deserialize)]
pub struct FilterQuery {
    user_id: Option<String>,
    project_id: Option<String>,
    client_id: Option<String>,
    status: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    search: Option<String>,
}

fn filter_int(value: &Option<String>, field: &str) -> Result<Option<i64>> {
    match value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => s
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a whole number.")),
    }
}

fn filter_date(value: &Option<String>, field: &str) -> Result<Option<Date>> {
    match value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => Date::parse(s)
            .map(Some)
            .map_err(|e| Error::field(field, e.message)),
    }
}

fn filter_status(value: &Option<String>) -> Result<Option<Status>> {
    match value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => Status::parse(s).map(Some),
    }
}

fn parse_mileage_filter(q: &FilterQuery) -> Result<MileageFilter> {
    Ok(MileageFilter {
        status: filter_status(&q.status)?,
        project_id: filter_int(&q.project_id, "project_id")?,
        client_id: filter_int(&q.client_id, "client_id")?,
        start_date: filter_date(&q.start_date, "start_date")?,
        end_date: filter_date(&q.end_date, "end_date")?,
        search: q.search.clone().filter(|s| !s.trim().is_empty()),
        user_id: filter_int(&q.user_id, "user_id")?,
    })
}

fn parse_per_diem_filter(q: &FilterQuery) -> Result<PerDiemFilter> {
    Ok(PerDiemFilter {
        status: filter_status(&q.status)?,
        project_id: filter_int(&q.project_id, "project_id")?,
        client_id: filter_int(&q.client_id, "client_id")?,
        start_date: filter_date(&q.start_date, "start_date")?,
        end_date: filter_date(&q.end_date, "end_date")?,
        search: q.search.clone().filter(|s| !s.trim().is_empty()),
    })
}

fn default_per_page(mut q: ListQuery) -> ListQuery {
    if q.per_page.is_none() {
        q.per_page = Some(50);
    }
    q
}

/// The old API v1 pagination block, next to the list keys of the new `Page`.
fn paged<T: Serialize>(page: &Page<T>, key: &str) -> Result<Value> {
    let mut v = page.also_as(key)?;
    let per = i64::from(page.per_page.max(1));
    let pages = if page.total <= 0 {
        0
    } else {
        (page.total + per - 1) / per
    };
    let current = i64::from(page.page);
    let has_next = current < pages;
    let has_prev = current > 1 && pages > 0;
    v["pagination"] = json!({
        "page": page.page,
        "per_page": page.per_page,
        "total": page.total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": has_prev,
        "next_page": if has_next { Some(current + 1) } else { None },
        "prev_page": if has_prev { Some(current - 1) } else { None },
    });
    Ok(v)
}

// ===========================================================================
// Mileage doors
// ===========================================================================

pub async fn list_mileage(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = parse_mileage_filter(&fq)?;
    let query = default_per_page(query);
    let page = c
        .read(move |r| store::page_mileage(r, &user, &filter, &query))
        .await?;
    Ok(Json(paged(&page, "mileage")?))
}

pub async fn summary_mileage(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<MileageSummary>> {
    let user = c.user()?;
    let filter = parse_mileage_filter(&fq)?;
    let summary = c
        .read(move |r| store::summary_mileage(r, &user, &filter, &query))
        .await?;
    Ok(Json(summary))
}

pub async fn get_mileage(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let entry = c
        .read(move |r| store::visible_mileage(r, &user, id))
        .await?;
    Ok(Json(json!({ "mileage": entry })))
}

pub async fn create_mileage(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let map = as_map(&body)?;
    let required = [
        "trip_date",
        "purpose",
        "start_location",
        "end_location",
        "distance_km",
        "rate_per_km",
    ];
    let missing_fields: Vec<&str> = required
        .into_iter()
        .filter(|f| missing(map.get(*f)))
        .collect();
    if !missing_fields.is_empty() {
        let message = format!("Missing required fields: {}", missing_fields.join(", "));
        return Err(missing_fields
            .into_iter()
            .fold(Error::invalid(message), |e, f| {
                e.and_field(f, format!("{f} is required"))
            }));
    }
    let trip_date = parse_date_required(map, "trip_date")?;
    let purpose = raw_text(map, "purpose");
    let start_location = raw_text(map, "start_location");
    let end_location = raw_text(map, "end_location");
    let distance_km = parse_dec_required(map, "distance_km")?;
    let rate_per_km = parse_dec_required(map, "rate_per_km")?;
    let user_id = match parse_int_opt(map.get("user_id").unwrap_or(&Value::Null), "user_id")? {
        Some(other) if other != user.id => {
            if !user.is_admin {
                return Err(Error::forbidden());
            }
            other
        }
        _ => user.id,
    };
    let project_id = parse_int_opt(map.get("project_id").unwrap_or(&Value::Null), "project_id")?;
    let client_id = parse_int_opt(map.get("client_id").unwrap_or(&Value::Null), "client_id")?;
    let is_round_trip = parse_bool_opt(
        map.get("is_round_trip").unwrap_or(&Value::Null),
        "is_round_trip",
    )?
    .unwrap_or(false);
    let create_expense = parse_bool_opt(
        map.get("create_expense").unwrap_or(&Value::Null),
        "create_expense",
    )?
    .unwrap_or(false);
    let new = store::NewMileage {
        user_id,
        trip_date,
        purpose,
        description: parse_text(
            map.get("description").unwrap_or(&Value::Null),
            "description",
        )?,
        start_location,
        end_location,
        distance_km,
        rate_per_km,
        start_odometer: parse_dec_opt(
            map.get("start_odometer").unwrap_or(&Value::Null),
            "start_odometer",
        )?,
        end_odometer: parse_dec_opt(
            map.get("end_odometer").unwrap_or(&Value::Null),
            "end_odometer",
        )?,
        project_id,
        client_id,
        currency_code: parse_text(
            map.get("currency_code").unwrap_or(&Value::Null),
            "currency_code",
        )?,
        vehicle_type: parse_text(
            map.get("vehicle_type").unwrap_or(&Value::Null),
            "vehicle_type",
        )?,
        vehicle_description: parse_text(
            map.get("vehicle_description").unwrap_or(&Value::Null),
            "vehicle_description",
        )?,
        license_plate: parse_text(
            map.get("license_plate").unwrap_or(&Value::Null),
            "license_plate",
        )?,
        is_round_trip,
        notes: parse_text(map.get("notes").unwrap_or(&Value::Null), "notes")?,
        status: Status::Pending,
        create_expense,
    };
    let entry = c.write(move |tx| store::create_mileage(tx, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Mileage entry created successfully", "mileage": entry})),
    ))
}

pub async fn update_mileage(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = as_map(&body)?;
    let edit = store::MileageEdit {
        trip_date: match map.get("trip_date") {
            None => None,
            Some(v) => Some(
                parse_date_opt(v, "trip_date")?
                    .ok_or_else(|| Error::field("trip_date", "Enter a date, like 2026-03-04."))?,
            ),
        },
        purpose: text_change(map, "purpose")?.map(|v| v.unwrap_or_default()),
        description: text_change(map, "description")?,
        start_location: text_change(map, "start_location")?.map(|v| v.unwrap_or_default()),
        end_location: text_change(map, "end_location")?.map(|v| v.unwrap_or_default()),
        distance_km: match map.get("distance_km") {
            None => None,
            Some(_) => Some(parse_dec_required(map, "distance_km")?),
        },
        rate_per_km: match map.get("rate_per_km") {
            None => None,
            Some(_) => Some(parse_dec_required(map, "rate_per_km")?),
        },
        start_odometer: dec_change(map, "start_odometer")?,
        end_odometer: dec_change(map, "end_odometer")?,
        project_id: int_change(map, "project_id")?,
        client_id: int_change(map, "client_id")?,
        currency_code: text_change(map, "currency_code")?.map(|v| v.unwrap_or_default()),
        vehicle_type: text_change(map, "vehicle_type")?,
        vehicle_description: text_change(map, "vehicle_description")?,
        license_plate: text_change(map, "license_plate")?,
        is_round_trip: bool_change(map, "is_round_trip")?,
        notes: text_change(map, "notes")?,
        status: parse_status_opt(map.get("status").unwrap_or(&Value::Null))?,
    };
    let entry = c
        .write(move |tx| store::update_mileage(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry updated successfully", "mileage": entry}),
    ))
}

/// Old `DELETE /api/v1/mileage/<id>`: rejects the entry.
pub async fn api_reject_mileage(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::api_reject_mileage(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry rejected successfully"}),
    ))
}

pub async fn delete_mileage(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_mileage(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry deleted successfully"}),
    ))
}

pub async fn approve_mileage(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let notes = raw_text(&map, "approval_notes");
    let entry = c
        .write(move |tx| store::approve_mileage(tx, &user, id, &notes))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry approved successfully", "mileage": entry}),
    ))
}

pub async fn reject_mileage(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let reason = raw_text(&map, "rejection_reason");
    let entry = c
        .write(move |tx| store::reject_mileage(tx, &user, id, &reason))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry rejected", "mileage": entry}),
    ))
}

pub async fn reimburse_mileage(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let entry = c
        .write(move |tx| store::reimburse_mileage(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"message": "Mileage entry marked as reimbursed", "mileage": entry}),
    ))
}

pub async fn bulk_delete_mileage(c: Ctx, Json(body): Json<Value>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    let map = as_map(&body)?.clone();
    let ids = ids_from(&map, &["mileage_ids", "ids"])?;
    let result = c
        .write(move |tx| store::bulk_delete_mileage(tx, &user, &ids))
        .await?;
    Ok(Json(result))
}

pub async fn bulk_status_mileage(c: Ctx, Json(body): Json<Value>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    let map = as_map(&body)?.clone();
    let ids = ids_from(&map, &["mileage_ids", "ids"])?;
    let status = parse_status_opt(map.get("status").unwrap_or(&Value::Null))?
        .ok_or_else(|| Error::field("status", "Invalid status value"))?;
    let reason = raw_text(&map, "rejection_reason");
    let reason = if reason.is_empty() {
        raw_text(&map, "reason")
    } else {
        reason
    };
    let result = c
        .write(move |tx| store::bulk_status_mileage(tx, &user, &ids, status, &reason))
        .await?;
    Ok(Json(result))
}

pub async fn default_rates(c: Ctx) -> Result<Json<Value>> {
    c.user()?;
    Ok(Json(rules::default_rates()))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Choice {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Choices {
    pub projects: Vec<Choice>,
    pub clients: Vec<Choice>,
    pub currencies: Vec<String>,
}

pub async fn choices(c: Ctx) -> Result<Json<Choices>> {
    c.user()?;
    let choices = c
        .read(|r| {
            let read = |sql: &str| -> Result<Vec<Choice>> {
                let mut q = r.prepare(sql)?;
                let rows = q.query_map([], |x| {
                    Ok(Choice {
                        id: x.get(0)?,
                        name: x.get(1)?,
                    })
                })?;
                Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
            };
            Ok(Choices {
                projects: read(
                    "SELECT id, name FROM projects WHERE status = 'active' ORDER BY name, id",
                )?,
                clients: read(
                    "SELECT id, name FROM clients WHERE status = 'active' ORDER BY name, id",
                )?,
                currencies: rules::SUPPORTED_CURRENCIES
                    .iter()
                    .map(|c| (*c).to_owned())
                    .collect(),
            })
        })
        .await?;
    Ok(Json(choices))
}

// ===========================================================================
// Exports
// ===========================================================================

fn collect_mileage(
    r: &Reader,
    user: &User,
    filter: &MileageFilter,
    query: &ListQuery,
) -> Result<Vec<MileageEntry>> {
    let mut out = Vec::new();
    let mut number = 1u32;
    loop {
        let mut q = query.clone();
        q.page = Some(number);
        q.per_page = Some(twb_core::list::MAX_PER_PAGE);
        let page = store::page_mileage(r, user, filter, &q)?;
        let done = page.items.len() < page.per_page as usize || number >= 10_000;
        out.extend(page.items);
        if done {
            break;
        }
        number += 1;
    }
    Ok(out)
}

fn collect_per_diem(
    r: &Reader,
    user: &User,
    filter: &PerDiemFilter,
    query: &ListQuery,
) -> Result<Vec<PerDiem>> {
    let mut out = Vec::new();
    let mut number = 1u32;
    loop {
        let mut q = query.clone();
        q.page = Some(number);
        q.per_page = Some(twb_core::list::MAX_PER_PAGE);
        let page = store::page_per_diem(r, user, filter, &q)?;
        let done = page.items.len() < page.per_page as usize || number >= 10_000;
        out.extend(page.items);
        if done {
            break;
        }
        number += 1;
    }
    Ok(out)
}

/// True when a PDF on this door shows money: a person who sees prices, or a door that gives own
/// rows and names the money keys.
fn show_money(c: &Ctx, user: &User) -> bool {
    user.see_prices()
        || c.shows_key("amount")
        || c.shows_key("calculated_amount")
        || c.shows_key("total_amount")
}

fn name_of(r: &Reader, table: &'static str, id: Option<i64>) -> String {
    let Some(id) = id else { return String::new() };
    r.query_row(
        &format!("SELECT name FROM {table} WHERE id = ?1"),
        [id],
        |x| x.get::<_, String>(0),
    )
    .unwrap_or_default()
}

pub async fn export_mileage_csv(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let filter = parse_mileage_filter(&fq)?;
    let reader_user = user.clone();
    let (rows, delimiter) = c
        .read(move |r| {
            let rows = collect_mileage(r, &reader_user, &filter, &query)?;
            Ok((rows, store::export_delimiter(r)))
        })
        .await?;
    let mut table = Table::new(
        "Mileage",
        vec![
            Column::new("id", "ID"),
            Column::new("date", "Date"),
            Column::new("user", "User"),
            Column::new("purpose", "Purpose"),
            Column::new("start_location", "Start Location"),
            Column::new("end_location", "End Location"),
            Column::new("distance_km", "Distance (km)"),
            Column::new("rate_per_km", "Rate per km")
                .price()
                .decimals(4),
            Column::new("amount", "Amount").price().decimals(2),
            Column::new("round_trip", "Round Trip"),
            Column::new("status", "Status"),
            Column::new("project", "Project"),
            Column::new("client", "Client"),
            Column::new("notes", "Notes"),
        ],
    );
    for entry in &rows {
        table.row(vec![
            entry.id.into(),
            entry.trip_date.into(),
            entry.user_name.clone().unwrap_or_default().into(),
            entry.purpose.clone().into(),
            entry.start_location.clone().into(),
            entry.end_location.clone().into(),
            entry.distance_km.into(),
            entry.rate_per_km.into(),
            entry.total_amount.into(),
            if entry.is_round_trip { "Yes" } else { "No" }.into(),
            entry.status.as_str().into(),
            entry.project.clone().into(),
            entry.client.clone().into(),
            entry.notes.clone().into(),
        ]);
    }
    let name = pdf::export_stem(
        "mileage_export",
        fq.start_date.as_deref(),
        fq.end_date.as_deref(),
    );
    table.download_shows(&user, c.shows, ExportFormat::Csv, &name, delimiter)
}

pub async fn export_mileage_pdf(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let filter = parse_mileage_filter(&fq)?;
    let look = filter.clone();
    let reader_user = user.clone();
    let (rows, project_name, client_name) = c
        .read(move |r| {
            let rows = collect_mileage(r, &reader_user, &look, &query)?;
            Ok((
                rows,
                name_of(r, "projects", look.project_id),
                name_of(r, "clients", look.client_id),
            ))
        })
        .await?;
    let mut filters = Vec::new();
    if let Some(status) = filter.status {
        filters.push(("Status".to_owned(), status.as_str().to_owned()));
    }
    if !project_name.is_empty() {
        filters.push(("Project".to_owned(), project_name));
    }
    if !client_name.is_empty() {
        filters.push(("Client".to_owned(), client_name));
    }
    let generated = c
        .read(|r| {
            let zone = r.office_zone()?;
            Ok(format!(
                "Generated: {}",
                r.now().local(zone).format("%Y-%m-%d %H:%M")
            ))
        })
        .await?;
    let period = pdf::period_text(fq.start_date.as_deref(), fq.end_date.as_deref());
    let doc = pdf::mileage_report(&rows, &period, &generated, &filters, show_money(&c, &user));
    let bytes = pdf::render(&doc)?;
    let name = format!(
        "{}.pdf",
        pdf::export_stem(
            "mileage_export",
            fq.start_date.as_deref(),
            fq.end_date.as_deref()
        )
    );
    twb_core::files::download(bytes, &name)
}

// ===========================================================================
// GPS doors
// ===========================================================================

fn float_opt(value: Option<&Value>, field: &str) -> Result<Option<f64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| Error::field(field, "Enter a number.")),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .map(Some)
            .map_err(|_| Error::field(field, "Enter a number.")),
        _ => Err(Error::field(field, "Enter a number.")),
    }
}

pub async fn gps_start(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let latitude = float_opt(map.get("latitude"), "latitude")?;
    let longitude = float_opt(map.get("longitude"), "longitude")?;
    let location = raw_text(&map, "location");
    let location = if location.is_empty() {
        None
    } else {
        Some(location)
    };
    let track = c
        .write(move |tx| store::start_track(tx, &user, latitude, longitude, location))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "track_id": track.id, "track": track})),
    ))
}

pub async fn gps_point(
    c: Ctx,
    Path(track_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let latitude = float_opt(map.get("latitude"), "latitude")?;
    let longitude = float_opt(map.get("longitude"), "longitude")?;
    let (Some(latitude), Some(longitude)) = (latitude, longitude) else {
        return Err(Error::invalid("latitude and longitude are required")
            .with("success", false)
            .with("message", "latitude and longitude are required"));
    };
    let track = c
        .write(move |tx| store::add_track_point(tx, &user, track_id, latitude, longitude))
        .await?;
    Ok(Json(json!({"success": true, "track": track})))
}

pub async fn gps_stop(
    c: Ctx,
    Path(track_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let latitude = float_opt(map.get("latitude"), "latitude")?;
    let longitude = float_opt(map.get("longitude"), "longitude")?;
    let location = raw_text(&map, "location");
    let location = if location.is_empty() {
        None
    } else {
        Some(location)
    };
    let track = c
        .write(move |tx| store::stop_track(tx, &user, track_id, latitude, longitude, location))
        .await?;
    Ok(Json(json!({
        "success": true,
        "track": track,
        "distance_km": track.distance_km,
        "distance_miles": track.distance_miles,
    })))
}

pub async fn gps_expense(
    c: Ctx,
    Path(track_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let project_id = parse_int_opt(map.get("project_id").unwrap_or(&Value::Null), "project_id")?;
    let rate_per_km = parse_dec_opt(
        map.get("rate_per_km").unwrap_or(&Value::Null),
        "rate_per_km",
    )?;
    let (expense, track) = c
        .write(move |tx| {
            store::create_expense_from_track(tx, &user, track_id, project_id, rate_per_km)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "expense": expense,
        "track": track,
    })))
}

// ===========================================================================
// Per diem doors
// ===========================================================================

pub async fn list_per_diem(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = parse_per_diem_filter(&fq)?;
    let query = default_per_page(query);
    let page = c
        .read(move |r| store::page_per_diem(r, &user, &filter, &query))
        .await?;
    let mut reply = paged(&page, "per_diems")?;
    // Old /api/per-diem called the list "per_diem"; the old API v1 door "per_diems".
    reply["per_diem"] = reply["items"].clone();
    Ok(Json(reply))
}

pub async fn summary_per_diem(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Json<PerDiemSummary>> {
    let user = c.user()?;
    let filter = parse_per_diem_filter(&fq)?;
    let summary = c
        .read(move |r| store::summary_per_diem(r, &user, &filter, &query))
        .await?;
    Ok(Json(summary))
}

pub async fn get_per_diem(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let claim = c
        .read(move |r| store::visible_per_diem(r, &user, id))
        .await?;
    Ok(Json(json!({ "per_diem": claim })))
}

pub async fn create_per_diem(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let map = as_map(&body)?;
    let required = ["trip_purpose", "start_date", "end_date", "country"];
    let missing_fields: Vec<&str> = required
        .into_iter()
        .filter(|f| missing(map.get(*f)))
        .collect();
    if !missing_fields.is_empty() {
        let message = format!("Missing required fields: {}", missing_fields.join(", "));
        return Err(missing_fields
            .into_iter()
            .fold(Error::invalid(message), |e, f| {
                e.and_field(f, format!("{f} is required"))
            }));
    }
    let start_date = parse_date_required(map, "start_date")?;
    let end_date = parse_date_required(map, "end_date")?;
    if end_date < start_date {
        return Err(
            Error::invalid("Invalid date range").and_field("end_date", "Invalid date range")
        );
    }
    let user_id = match parse_int_opt(map.get("user_id").unwrap_or(&Value::Null), "user_id")? {
        Some(other) if other != user.id => {
            if !user.is_admin {
                return Err(Error::forbidden());
            }
            other
        }
        _ => user.id,
    };
    let count = |key: &str| -> Result<i64> {
        Ok(parse_int_opt(map.get(key).unwrap_or(&Value::Null), key)?.unwrap_or(0))
    };
    let auto_calculate_days = parse_bool_opt(
        map.get("auto_calculate_days").unwrap_or(&Value::Null),
        "auto_calculate_days",
    )?
    .unwrap_or(false);
    let new = store::NewPerDiem {
        user_id,
        trip_purpose: raw_text(map, "trip_purpose"),
        description: parse_text(
            map.get("description").unwrap_or(&Value::Null),
            "description",
        )?,
        start_date,
        end_date,
        departure_time: parse_time_opt(
            map.get("departure_time").unwrap_or(&Value::Null),
            "departure_time",
        )?,
        return_time: parse_time_opt(
            map.get("return_time").unwrap_or(&Value::Null),
            "return_time",
        )?,
        country: raw_text(map, "country"),
        city: parse_text(map.get("city").unwrap_or(&Value::Null), "city")?,
        full_days: match map.get("full_days") {
            None | Some(Value::Null) => None,
            Some(_) => Some(count("full_days")?),
        },
        half_days: match map.get("half_days") {
            None | Some(Value::Null) => None,
            Some(_) => Some(count("half_days")?),
        },
        auto_calculate_days,
        breakfast_provided: count("breakfast_provided")?,
        lunch_provided: count("lunch_provided")?,
        dinner_provided: count("dinner_provided")?,
        full_day_rate: parse_dec_opt(
            map.get("full_day_rate").unwrap_or(&Value::Null),
            "full_day_rate",
        )?,
        half_day_rate: parse_dec_opt(
            map.get("half_day_rate").unwrap_or(&Value::Null),
            "half_day_rate",
        )?,
        breakfast_deduction: dec_change(map, "breakfast_deduction")?,
        lunch_deduction: dec_change(map, "lunch_deduction")?,
        dinner_deduction: dec_change(map, "dinner_deduction")?,
        per_diem_rate_id: parse_int_opt(
            map.get("per_diem_rate_id").unwrap_or(&Value::Null),
            "per_diem_rate_id",
        )?,
        project_id: parse_int_opt(map.get("project_id").unwrap_or(&Value::Null), "project_id")?,
        client_id: parse_int_opt(map.get("client_id").unwrap_or(&Value::Null), "client_id")?,
        currency_code: parse_text(
            map.get("currency_code").unwrap_or(&Value::Null),
            "currency_code",
        )?,
        notes: parse_text(map.get("notes").unwrap_or(&Value::Null), "notes")?,
        status: Status::Pending,
        create_expense: parse_bool_opt(
            map.get("create_expense").unwrap_or(&Value::Null),
            "create_expense",
        )?
        .unwrap_or(false),
    };
    let claim = c.write(move |tx| store::create_per_diem(tx, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Per diem created successfully", "per_diem": claim})),
    ))
}

pub async fn update_per_diem(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = as_map(&body)?;
    let count_change = |key: &str| -> Result<Option<i64>> {
        match map.get(key) {
            None => Ok(None),
            Some(v) => parse_int_opt(v, key),
        }
    };
    let edit = store::PerDiemEdit {
        trip_purpose: text_change(map, "trip_purpose")?.map(|v| v.unwrap_or_default()),
        description: text_change(map, "description")?,
        start_date: date_change(map, "start_date")?.and_then(|v| v),
        end_date: date_change(map, "end_date")?.and_then(|v| v),
        departure_time: match map.get("departure_time") {
            None => None,
            Some(v) => Some(parse_time_opt(v, "departure_time")?),
        },
        return_time: match map.get("return_time") {
            None => None,
            Some(v) => Some(parse_time_opt(v, "return_time")?),
        },
        country: text_change(map, "country")?.map(|v| v.unwrap_or_default()),
        city: text_change(map, "city")?,
        full_days: count_change("full_days")?,
        half_days: count_change("half_days")?,
        breakfast_provided: count_change("breakfast_provided")?,
        lunch_provided: count_change("lunch_provided")?,
        dinner_provided: count_change("dinner_provided")?,
        full_day_rate: match map.get("full_day_rate") {
            None => None,
            Some(_) => Some(parse_dec_required(map, "full_day_rate")?),
        },
        half_day_rate: match map.get("half_day_rate") {
            None => None,
            Some(_) => Some(parse_dec_required(map, "half_day_rate")?),
        },
        breakfast_deduction: dec_change(map, "breakfast_deduction")?,
        lunch_deduction: dec_change(map, "lunch_deduction")?,
        dinner_deduction: dec_change(map, "dinner_deduction")?,
        project_id: int_change(map, "project_id")?,
        client_id: int_change(map, "client_id")?,
        currency_code: text_change(map, "currency_code")?.map(|v| v.unwrap_or_default()),
        notes: text_change(map, "notes")?,
        status: parse_status_opt(map.get("status").unwrap_or(&Value::Null))?,
        per_diem_rate_id: int_change(map, "per_diem_rate_id")?,
    };
    let claim = c
        .write(move |tx| store::update_per_diem(tx, &user, id, edit))
        .await?;
    Ok(Json(
        json!({"message": "Per diem updated successfully", "per_diem": claim}),
    ))
}

/// Old `DELETE /api/v1/per-diems/<id>`: rejects the claim.
pub async fn api_reject_per_diem(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::api_reject_per_diem(tx, &user, id))
        .await?;
    Ok(Json(json!({"message": "Per diem rejected successfully"})))
}

pub async fn delete_per_diem(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_per_diem(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"message": "Per diem claim deleted successfully"}),
    ))
}

pub async fn approve_per_diem(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let notes = raw_text(&map, "approval_notes");
    let claim = c
        .write(move |tx| store::approve_per_diem(tx, &user, id, &notes))
        .await?;
    Ok(Json(
        json!({"message": "Per diem claim approved successfully", "per_diem": claim}),
    ))
}

pub async fn reject_per_diem(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let map = body.as_object().cloned().unwrap_or_default();
    let reason = raw_text(&map, "rejection_reason");
    let claim = c
        .write(move |tx| store::reject_per_diem(tx, &user, id, &reason))
        .await?;
    Ok(Json(
        json!({"message": "Per diem claim rejected", "per_diem": claim}),
    ))
}

/// `POST /api/v1/per-diems/{id}/reimburse`: an administrator marks an approved claim as reimbursed.
pub async fn reimburse_per_diem(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let claim = c
        .write(move |tx| {
            let old = store::get_per_diem(tx, id)?;
            if !store::can_view_per_diem(&user, &old) {
                return Err(Error::not_found("Per diem claim not found"));
            }
            store::mark_per_diem_reimbursed(tx, id)
        })
        .await?;
    Ok(Json(
        json!({"message": "Per diem claim marked as reimbursed", "per_diem": claim}),
    ))
}

pub async fn bulk_delete_per_diem(c: Ctx, Json(body): Json<Value>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    let map = as_map(&body)?.clone();
    let ids = ids_from(&map, &["per_diem_ids", "ids"])?;
    let result = c
        .write(move |tx| store::bulk_delete_per_diem(tx, &user, &ids))
        .await?;
    Ok(Json(result))
}

pub async fn bulk_status_per_diem(c: Ctx, Json(body): Json<Value>) -> Result<Json<BulkResult>> {
    let user = c.user()?;
    let map = as_map(&body)?.clone();
    let ids = ids_from(&map, &["per_diem_ids", "ids"])?;
    let status = parse_status_opt(map.get("status").unwrap_or(&Value::Null))?
        .ok_or_else(|| Error::field("status", "Invalid status value"))?;
    let reason = raw_text(&map, "rejection_reason");
    let reason = if reason.is_empty() {
        raw_text(&map, "reason")
    } else {
        reason
    };
    let result = c
        .write(move |tx| store::bulk_status_per_diem(tx, &user, &ids, status, &reason))
        .await?;
    Ok(Json(result))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CalculatedDays {
    pub full_days: i64,
    pub half_days: i64,
}

/// Old `POST /api/per-diem/calculate-days`.
pub async fn calculate_days(c: Ctx, Json(body): Json<Value>) -> Result<Json<CalculatedDays>> {
    c.user()?;
    let map = as_map(&body)?;
    let start = parse_date_opt(map.get("start_date").unwrap_or(&Value::Null), "start_date")?;
    let end = parse_date_opt(map.get("end_date").unwrap_or(&Value::Null), "end_date")?;
    let (Some(start), Some(end)) = (start, end) else {
        return Err(Error::invalid("start_date and end_date are required"));
    };
    let departure = parse_time_opt(
        map.get("departure_time").unwrap_or(&Value::Null),
        "departure_time",
    )?;
    let return_time = parse_time_opt(
        map.get("return_time").unwrap_or(&Value::Null),
        "return_time",
    )?;
    let (full_days, half_days) = rules::calculate_days(start, end, departure, return_time);
    Ok(Json(CalculatedDays {
        full_days,
        half_days,
    }))
}

pub async fn export_per_diem_csv(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let filter = parse_per_diem_filter(&fq)?;
    let reader_user = user.clone();
    let (rows, delimiter) = c
        .read(move |r| {
            let rows = collect_per_diem(r, &reader_user, &filter, &query)?;
            Ok((rows, store::export_delimiter(r)))
        })
        .await?;
    let mut table = Table::new(
        "Per Diem",
        vec![
            Column::new("id", "ID"),
            Column::new("user", "User"),
            Column::new("trip_purpose", "Trip Purpose"),
            Column::new("start_date", "Start Date"),
            Column::new("end_date", "End Date"),
            Column::new("country", "Country"),
            Column::new("city", "City"),
            Column::new("full_days", "Full Days"),
            Column::new("half_days", "Half Days"),
            Column::new("amount", "Amount").price().decimals(2),
            Column::new("status", "Status"),
            Column::new("project", "Project"),
            Column::new("client", "Client"),
            Column::new("notes", "Notes"),
        ],
    );
    for entry in &rows {
        table.row(vec![
            entry.id.into(),
            entry.user_name.clone().unwrap_or_default().into(),
            entry.trip_purpose.clone().into(),
            entry.start_date.into(),
            entry.end_date.into(),
            entry.country.clone().into(),
            entry.city.clone().into(),
            entry.full_days.into(),
            entry.half_days.into(),
            entry.calculated_amount.into(),
            entry.status.as_str().into(),
            entry.project.clone().into(),
            entry.client.clone().into(),
            entry.notes.clone().into(),
        ]);
    }
    let name = pdf::export_stem(
        "per_diem_export",
        fq.start_date.as_deref(),
        fq.end_date.as_deref(),
    );
    table.download_shows(&user, c.shows, ExportFormat::Csv, &name, delimiter)
}

pub async fn export_per_diem_pdf(
    c: Ctx,
    Query(fq): Query<FilterQuery>,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let filter = parse_per_diem_filter(&fq)?;
    let look = filter.clone();
    let reader_user = user.clone();
    let (rows, project, client) = c
        .read(move |r| {
            let rows = collect_per_diem(r, &reader_user, &look, &query)?;
            Ok((
                rows,
                name_of(r, "projects", look.project_id),
                name_of(r, "clients", look.client_id),
            ))
        })
        .await?;
    let mut filters = Vec::new();
    if let Some(status) = filter.status {
        filters.push(("Status".to_owned(), status.as_str().to_owned()));
    }
    if !project.is_empty() {
        filters.push(("Project".to_owned(), project));
    }
    if !client.is_empty() {
        filters.push(("Client".to_owned(), client));
    }
    let generated = c
        .read(|r| {
            let zone = r.office_zone()?;
            Ok(format!(
                "Generated: {}",
                r.now().local(zone).format("%Y-%m-%d %H:%M")
            ))
        })
        .await?;
    let period = pdf::period_text(fq.start_date.as_deref(), fq.end_date.as_deref());
    let doc = pdf::per_diem_report(&rows, &period, &generated, &filters, show_money(&c, &user));
    let bytes = pdf::render(&doc)?;
    let name = format!(
        "{}.pdf",
        pdf::export_stem(
            "per_diem_export",
            fq.start_date.as_deref(),
            fq.end_date.as_deref()
        )
    );
    twb_core::files::download(bytes, &name)
}

// ===========================================================================
// Per diem rate doors
// ===========================================================================

pub async fn list_rates(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let query = default_per_page(query);
    let page = c.read(move |r| store::page_rates(r, &user, &query)).await?;
    Ok(Json(paged(&page, "rates")?))
}

pub async fn get_rate(c: Ctx, Path(id): Path<i64>) -> Result<Json<PerDiemRate>> {
    c.user()?;
    let rate = c.read(move |r| store::get_rate(r, id)).await?;
    Ok(Json(rate))
}

struct RateFields {
    country: String,
    city: Option<String>,
    full_day_rate: Dec4,
    half_day_rate: Dec4,
    breakfast_rate: Option<Dec4>,
    lunch_rate: Option<Dec4>,
    dinner_rate: Option<Dec4>,
    incidental_rate: Option<Dec4>,
    currency_code: Option<String>,
    effective_from: Date,
    effective_to: Option<Date>,
    is_active: bool,
    notes: Option<String>,
}

fn rate_fields(map: &Map<String, Value>, before: Option<&PerDiemRate>) -> Result<RateFields> {
    let country = match map.get("country") {
        None => before.map(|r| r.country.clone()).unwrap_or_default(),
        Some(v) => parse_text(v, "country")?.unwrap_or_default(),
    };
    let city = match map.get("city") {
        None => before.and_then(|r| r.city.clone()),
        Some(v) => parse_text(v, "city")?,
    };
    let full_day_rate = match map.get("full_day_rate") {
        None => before.map(|r| r.full_day_rate),
        Some(_) => Some(parse_dec_required(map, "full_day_rate")?),
    }
    .unwrap_or(Dec4::ZERO);
    let half_day_rate = match map.get("half_day_rate") {
        None => before.map(|r| r.half_day_rate),
        Some(_) => Some(parse_dec_required(map, "half_day_rate")?),
    }
    .unwrap_or(Dec4::ZERO);
    let effective_from = match map.get("effective_from") {
        None => before.map(|r| r.effective_from),
        Some(_) => Some(parse_date_required(map, "effective_from")?),
    }
    .ok_or_else(|| Error::field("effective_from", "This field is required."))?;
    let effective_to = match map.get("effective_to") {
        None => before.and_then(|r| r.effective_to),
        Some(_) => parse_date_opt(
            map.get("effective_to").unwrap_or(&Value::Null),
            "effective_to",
        )?,
    };
    let rate_change = |key: &str, old: Option<Dec4>| -> Result<Option<Dec4>> {
        match map.get(key) {
            None => Ok(old),
            Some(Value::Null) => Ok(None),
            Some(v) => Ok(parse_dec_opt(v, key)?.filter(|d| !d.is_zero())),
        }
    };
    let breakfast_rate = rate_change("breakfast_rate", before.and_then(|r| r.breakfast_rate))?;
    let lunch_rate = rate_change("lunch_rate", before.and_then(|r| r.lunch_rate))?;
    let dinner_rate = rate_change("dinner_rate", before.and_then(|r| r.dinner_rate))?;
    let incidental_rate = rate_change("incidental_rate", before.and_then(|r| r.incidental_rate))?;
    let currency_code = match map.get("currency_code") {
        None => before.map(|r| r.currency_code.clone()),
        Some(v) => parse_text(v, "currency_code")?.map(|c| c.to_ascii_uppercase()),
    };
    let is_active = match map.get("is_active") {
        None => before.map(|r| r.is_active).unwrap_or(true),
        Some(v) => parse_bool_opt(v, "is_active")?.unwrap_or(true),
    };
    let notes = match map.get("notes") {
        None => before.and_then(|r| r.notes.clone()),
        Some(v) => parse_text(v, "notes")?,
    };
    Ok(RateFields {
        country,
        city,
        full_day_rate,
        half_day_rate,
        breakfast_rate,
        lunch_rate,
        dinner_rate,
        incidental_rate,
        currency_code,
        effective_from,
        effective_to,
        is_active,
        notes,
    })
}

pub async fn create_rate(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    c.user()?;
    let map = as_map(&body)?;
    let missing_fields: Vec<&str> = [
        "country",
        "full_day_rate",
        "half_day_rate",
        "effective_from",
    ]
    .into_iter()
    .filter(|f| missing(map.get(*f)))
    .collect();
    if !missing_fields.is_empty() {
        let message = format!("Missing required fields: {}", missing_fields.join(", "));
        return Err(missing_fields
            .into_iter()
            .fold(Error::invalid(message), |e, f| {
                e.and_field(f, format!("{f} is required"))
            }));
    }
    let fields = rate_fields(map, None)?;
    let new = store::NewRate {
        country: fields.country,
        city: fields.city,
        full_day_rate: fields.full_day_rate,
        half_day_rate: fields.half_day_rate,
        breakfast_rate: fields.breakfast_rate,
        lunch_rate: fields.lunch_rate,
        dinner_rate: fields.dinner_rate,
        incidental_rate: fields.incidental_rate,
        currency_code: fields.currency_code,
        effective_from: fields.effective_from,
        effective_to: fields.effective_to,
        is_active: fields.is_active,
        notes: fields.notes,
    };
    let rate = c.write(move |tx| store::create_rate(tx, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"message": "Per diem rate created successfully", "rate": rate})),
    ))
}

pub async fn update_rate(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    c.user()?;
    let map = as_map(&body)?.clone();
    let rate = c
        .write(move |tx| {
            let old = store::get_rate(tx, id)?;
            let fields = rate_fields(&map, Some(&old))?;
            store::update_rate(
                tx,
                id,
                store::RateEdit {
                    country: Some(fields.country),
                    city: Some(fields.city),
                    full_day_rate: Some(fields.full_day_rate),
                    half_day_rate: Some(fields.half_day_rate),
                    breakfast_rate: Some(fields.breakfast_rate),
                    lunch_rate: Some(fields.lunch_rate),
                    dinner_rate: Some(fields.dinner_rate),
                    incidental_rate: Some(fields.incidental_rate),
                    currency_code: fields.currency_code,
                    effective_from: Some(fields.effective_from),
                    effective_to: Some(fields.effective_to),
                    is_active: Some(fields.is_active),
                    notes: Some(fields.notes),
                },
            )
        })
        .await?;
    Ok(Json(
        json!({"message": "Per diem rate updated successfully", "rate": rate}),
    ))
}

pub async fn delete_rate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    c.user()?;
    c.write(move |tx| store::delete_rate(tx, id)).await?;
    Ok(Json(
        json!({"message": "Per diem rate deleted successfully"}),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct RateSearch {
    country: Option<String>,
    city: Option<String>,
    date: Option<String>,
}

pub async fn search_rates(c: Ctx, Query(q): Query<RateSearch>) -> Result<Json<PerDiemRate>> {
    c.user()?;
    let country = q.country.as_deref().map(str::trim).unwrap_or("");
    if country.is_empty() {
        return Err(Error::invalid("Country is required"));
    }
    let city = q.city.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let date = match q.date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Date::parse(text).map_err(|e| Error::field("date", e.message))?,
        None => c.today().await?,
    };
    let country = country.to_owned();
    let city = city.map(str::to_owned);
    let rate = c
        .read(move |r| store::rate_for_location(r, &country, city.as_deref(), date))
        .await?;
    rate.map(Json)
        .ok_or_else(|| Error::not_found("No rate found for this location"))
}
