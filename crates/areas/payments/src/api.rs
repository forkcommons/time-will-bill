//! The doors of payments: the old `/api/v1/payments` API, the bulk actions, the refund, the
//! statistics and the export, plus the old analytics payment doors under `/api/v1/analytics/`.

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Map, Value, json};
use twb_core::table::ExportFormat;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::store::ListFilter;
use crate::{export, gateway, report, rules, store};

fn date_of(text: Option<&str>) -> Option<Date> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .and_then(|t| Date::parse(t).ok())
}

#[derive(Debug, Deserialize)]
pub struct FilterQuery {
    status: Option<String>,
    method: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    invoice_id: Option<i64>,
}

impl FilterQuery {
    fn filter(&self) -> ListFilter {
        ListFilter {
            status: self.status.clone(),
            method: self.method.clone(),
            date_from: date_of(self.date_from.as_deref()),
            date_to: date_of(self.date_to.as_deref()),
            invoice_id: self.invoice_id,
        }
    }
}

fn pagination(total: i64, page: u32, per_page: u32) -> Value {
    let per = i64::from(per_page);
    let pages = if total == 0 {
        0
    } else {
        (total + per - 1) / per
    };
    json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": i64::from(page) < pages,
        "has_prev": page > 1,
        "next_page": (i64::from(page) < pages).then(|| page + 1),
        "prev_page": (page > 1).then(|| page - 1),
    })
}

pub async fn list(
    c: Ctx,
    Query(filter): Query<FilterQuery>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    query.per_page = query.per_page.or(Some(50));
    let asked = filter.filter();
    let page = c
        .read(move |r| store::page(r, &user, &query, &asked))
        .await?;
    let mut out = page.also_as("payments")?;
    out["pagination"] = pagination(page.total, page.page, page.per_page);
    Ok(Json(out))
}

fn int_field(object: &Map<String, Value>, field: &'static str) -> Result<Option<i64>> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(field, "Enter a whole number.")),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                text.parse::<i64>()
                    .map(Some)
                    .map_err(|_| Error::field(field, "Enter a whole number."))
            }
        }
        Some(_) => Err(Error::field(field, "Enter a whole number.")),
    }
}

fn opt_dec_field(object: &Map<String, Value>, field: &'static str) -> Result<Option<Dec4>> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value::<Dec4>(value.clone())
            .map(Some)
            .map_err(|_| Error::field(field, "Invalid amount")),
    }
}

fn opt_text_field(object: &Map<String, Value>, field: &'static str) -> Result<Option<String>> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Error::field(field, "Invalid value.")),
    }
}

fn opt_date_field(object: &Map<String, Value>, field: &'static str) -> Result<Option<Date>> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                Date::parse(text)
                    .map(Some)
                    .map_err(|_| Error::field(field, "Invalid payment date"))
            }
        }
        Some(_) => Err(Error::field(field, "Invalid payment date")),
    }
}

pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let object = body
        .as_object()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let invoice_id = int_field(object, "invoice_id")?;
    let amount = opt_dec_field(object, "amount")?;
    let mut missing = Vec::new();
    if invoice_id.is_none() {
        missing.push("invoice_id");
    }
    if amount.is_none() {
        missing.push("amount");
    }
    if !missing.is_empty() {
        let mut error = Error::invalid(format!("Missing required fields: {}", missing.join(", ")));
        for field in &missing {
            error = error.and_field(*field, format!("{field} is required"));
        }
        return Err(error);
    }
    let invoice_id = invoice_id.unwrap_or_default();
    let new = store::NewPayment {
        invoice_id,
        amount: amount.unwrap_or(Dec4::ZERO),
        currency: opt_text_field(object, "currency")?,
        payment_date: opt_date_field(object, "payment_date")?,
        method: opt_text_field(object, "method")?,
        reference: opt_text_field(object, "reference")?,
        notes: opt_text_field(object, "notes")?,
        status: opt_text_field(object, "status")?,
        gateway_transaction_id: opt_text_field(object, "gateway_transaction_id")?,
        gateway_fee: opt_dec_field(object, "gateway_fee")?,
        received_by: None,
        allow_closed_bill: false,
    };
    let created = c
        .write(move |tx| {
            store::invoice_for(tx, &user, invoice_id)?;
            store::create(tx, &user, new)
        })
        .await?;
    let mut payload = json!({
        "message": "Payment created successfully",
        "payment": created.payment,
    });
    if let Some(warning) = created.warning {
        payload["warning"] = json!(warning);
        payload["overpayment"] = json!(true);
    }
    Ok((StatusCode::CREATED, Json(payload)))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let payment = c
        .read(move |r| store::visible(r, &user, id).map(|(payment, _)| payment))
        .await?;
    Ok(Json(json!({ "payment": payment })))
}

fn text_change(value: &Value, field: &'static str) -> Result<String> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        _ => Err(Error::field(field, "Invalid value.")),
    }
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let object: &Map<String, Value> = body
        .as_object()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let mut change = store::PaymentChange::default();
    if let Some(value) = object.get("amount") {
        let amount: Dec4 = serde_json::from_value(value.clone())
            .map_err(|_| Error::field("amount", "Invalid amount"))?;
        change.amount = Some(amount);
    }
    if let Some(value) = object.get("currency") {
        change.currency = Some(text_change(value, "currency")?);
    }
    if let Some(value) = object.get("payment_date") {
        match value {
            Value::Null => {}
            Value::String(text) => {
                if !text.trim().is_empty() {
                    change.payment_date = Some(
                        Date::parse(text.trim())
                            .map_err(|_| Error::field("payment_date", "Invalid payment date"))?,
                    );
                }
            }
            _ => return Err(Error::field("payment_date", "Invalid payment date")),
        }
    }
    if let Some(value) = object.get("method") {
        change.method = Some(text_change(value, "method")?);
    }
    if let Some(value) = object.get("reference") {
        change.reference = Some(text_change(value, "reference")?);
    }
    if let Some(value) = object.get("notes") {
        change.notes = Some(text_change(value, "notes")?);
    }
    if let Some(value) = object.get("status") {
        change.status = Some(text_change(value, "status")?);
    }
    if let Some(value) = object.get("gateway_transaction_id") {
        change.gateway_transaction_id = Some(match value {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            _ => return Err(Error::field("gateway_transaction_id", "Invalid value.")),
        });
    }
    if let Some(value) = object.get("gateway_fee") {
        change.gateway_fee = Some(match value {
            Value::Null => None,
            _ => Some(
                serde_json::from_value::<Dec4>(value.clone())
                    .map_err(|_| Error::field("gateway_fee", "Invalid gateway fee amount"))?,
            ),
        });
    }
    let payment = c
        .write(move |tx| {
            store::visible(tx, &user, id)?;
            store::update(tx, &user, id, change)
        })
        .await?;
    Ok(Json(json!({
        "message": "Payment updated successfully",
        "payment": payment,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        store::visible(tx, &user, id)?;
        store::delete(tx, &user, id)
    })
    .await?;
    Ok(Json(json!({ "message": "Payment deleted successfully" })))
}

#[derive(Debug, Default, Deserialize)]
pub struct RefundInput {
    #[serde(default)]
    reason: Option<String>,
}

pub async fn refund(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<RefundInput>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    let id_for_read = id;
    let user_for_read = user.clone();
    let maybe_gateway = c
        .read(move |r| {
            let (payment, _inv) = store::visible(r, &user_for_read, id_for_read)?;
            let gateway = match payment.gateway_transaction_id.as_deref() {
                Some(txn) if !txn.trim().is_empty() => match payment.method.as_deref() {
                    Some(provider) if !provider.trim().is_empty() => {
                        gateway::active_gateway_with_config(r, provider)?
                    }
                    _ => None,
                },
                _ => None,
            };
            Ok(gateway)
        })
        .await?;
    // The status moves to refunded inside one write transaction, so a second click finds it.
    let user_for_tx = user.clone();
    let payment = c
        .write(move |tx| {
            let (current, _inv) = store::visible(tx, &user_for_tx, id)?;
            if current.status == "refunded" {
                return Err(Error::conflict("This payment has already been refunded"));
            }
            if current.status != "completed" {
                return Err(Error::conflict("Only completed payments can be refunded"));
            }
            store::update(
                tx,
                &user_for_tx,
                id,
                store::PaymentChange {
                    status: Some("refunded".into()),
                    allow_closed_bill: true,
                    ..store::PaymentChange::default()
                },
            )
        })
        .await?;
    if let Some((gw, config)) = &maybe_gateway
        && let Err(error) =
            gateway::provider_refund(&c.app, gw, config, &payment, reason.as_deref()).await
    {
        // The provider refused: put the payment back and tell the caller.
        let user_for_revert = user.clone();
        let revert = c
            .write(move |tx| {
                let current = store::get(tx, id)?;
                if current.status == "refunded" {
                    store::update(
                        tx,
                        &user_for_revert,
                        id,
                        store::PaymentChange {
                            status: Some("completed".into()),
                            allow_closed_bill: true,
                            ..store::PaymentChange::default()
                        },
                    )
                } else {
                    Ok(current)
                }
            })
            .await;
        if let Err(revert_error) = revert {
            return Err(Error::internal(format!(
                "{}; the payment could not be put back: {}",
                error.message, revert_error.message
            )));
        }
        return Err(error);
    }
    Ok(Json(json!({
        "success": true,
        "message": "Payment refunded successfully",
        "payment": payment,
    })))
}

fn ids_from_body(body: &Value) -> Result<Vec<i64>> {
    let object = body
        .as_object()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let value = object
        .get("payment_ids")
        .or_else(|| object.get("payment_ids[]"))
        .ok_or_else(|| Error::field("payment_ids", "Choose at least one payment."))?;
    let mut ids = Vec::new();
    let list = match value {
        Value::Array(items) => items.clone(),
        Value::String(text) => text
            .split(',')
            .map(|s| Value::String(s.trim().to_owned()))
            .collect(),
        _ => vec![value.clone()],
    };
    for item in list {
        match item {
            Value::Number(n) => {
                if let Some(id) = n.as_i64() {
                    ids.push(id);
                }
            }
            Value::String(text) => {
                if let Ok(id) = text.trim().parse::<i64>() {
                    ids.push(id);
                }
            }
            _ => {}
        }
    }
    if ids.is_empty() {
        return Err(Error::field("payment_ids", "Choose at least one payment."));
    }
    Ok(ids)
}

pub async fn bulk_delete(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = ids_from_body(&body)?;
    let result = c
        .write(move |tx| store::bulk_delete(tx, &user, &ids))
        .await?;
    Ok(Json(json!({
        "success": true,
        "deleted_count": result.done,
        "skipped_count": result.skipped,
        "errors": result.errors,
        "message": format!("Successfully deleted {} payments", result.done),
    })))
}

pub async fn bulk_status(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ids = ids_from_body(&body)?;
    let status = body
        .get("status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("status", "Choose a status."))?
        .to_owned();
    rules::parse_status(&status)?;
    let shown = status.clone();
    let result = c
        .write(move |tx| store::bulk_status(tx, &user, &ids, &status))
        .await?;
    Ok(Json(json!({
        "success": true,
        "updated_count": result.done,
        "skipped_count": result.skipped,
        "errors": result.errors,
        "message": format!("Successfully updated {} payments to {}", result.done, shown),
    })))
}

#[derive(Debug, Deserialize)]
pub struct StatsQuery {
    status: Option<String>,
    method: Option<String>,
    date_from: Option<String>,
    date_to: Option<String>,
    invoice_id: Option<i64>,
}

pub async fn stats(c: Ctx, Query(q): Query<StatsQuery>) -> Result<Json<report::PaymentStats>> {
    let user = c.user()?;
    let asked = ListFilter {
        status: q.status,
        method: q.method,
        date_from: date_of(q.date_from.as_deref()),
        date_to: date_of(q.date_to.as_deref()),
        invoice_id: q.invoice_id,
    };
    let stats = c
        .read(move |r| {
            if let Some(invoice_id) = asked.invoice_id {
                store::invoice_for(r, &user, invoice_id)?;
            }
            report::payment_stats(r, &user, &asked)
        })
        .await?;
    Ok(Json(stats))
}

#[derive(Debug, Deserialize)]
pub struct ExportQuery {
    format: Option<String>,
}

pub async fn export_file(
    c: Ctx,
    Query(filter): Query<FilterQuery>,
    Query(q): Query<ExportQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let format = match q.format.as_deref().map(str::trim) {
        None | Some("") | Some("xlsx") => ExportFormat::Xlsx,
        Some("csv") => ExportFormat::Csv,
        Some("json") => ExportFormat::Json,
        Some(_) => return Err(Error::field("format", "Choose xlsx, csv or json.")),
    };
    let asked = filter.filter();
    let reader = user.clone();
    let table = c.read(move |r| export::table(r, &reader, &asked)).await?;
    table.download(&user, format, "payments", ',')
}

#[derive(Debug, Deserialize)]
pub struct DaysQuery {
    days: Option<i64>,
}

pub async fn payments_over_time(c: Ctx, Query(q): Query<DaysQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(30).clamp(1, 3650);
    let value = c
        .read(move |r| report::payments_over_time(r, &user, days))
        .await?;
    Ok(Json(value))
}

pub async fn payments_by_status(c: Ctx, Query(q): Query<DaysQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(30).clamp(1, 3650);
    let value = c
        .read(move |r| report::payments_by_status(r, &user, days))
        .await?;
    Ok(Json(value))
}

pub async fn payments_by_method(c: Ctx, Query(q): Query<DaysQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(30).clamp(1, 3650);
    let value = c
        .read(move |r| report::payments_by_method(r, &user, days))
        .await?;
    Ok(Json(value))
}

pub async fn payment_summary(c: Ctx, Query(q): Query<DaysQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(30).clamp(1, 3650);
    let value = c
        .read(move |r| report::payment_summary(r, &user, days))
        .await?;
    Ok(Json(value))
}

pub async fn revenue_vs_payments(c: Ctx, Query(q): Query<DaysQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    let days = q.days.unwrap_or(30).clamp(1, 3650);
    let value = c
        .read(move |r| report::revenue_vs_payments(r, &user, days))
        .await?;
    Ok(Json(value))
}
