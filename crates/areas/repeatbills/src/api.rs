//! The doors: the old API paths of repeating bills and repeating project costs, and the doors of
//! the screens under `/api/v1/`.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result};

use crate::store::{self, RecurringInvoice};

/// The old `pagination` block of the list doors.
fn pagination(page: &twb_core::Page<RecurringInvoice>) -> Value {
    let per_page = i64::from(page.per_page).max(1);
    let pages = ((page.total + per_page - 1) / per_page).max(1);
    let has_next = i64::from(page.page) < pages;
    let has_prev = page.page > 1;
    json!({
        "page": page.page,
        "per_page": page.per_page,
        "total": page.total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": has_prev,
        "next_page": has_next.then(|| page.page + 1),
        "prev_page": has_prev.then(|| page.page - 1),
    })
}

pub async fn list(
    c: Ctx,
    Query(which): Query<store::Which>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let page = c
        .read(move |r| store::page(r, &user, &which, &query))
        .await?;
    let mut reply = page.also_as("recurring_invoices")?;
    reply["pagination"] = pagination(&page);
    Ok(Json(reply))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ri = c.read(move |r| store::visible(r, &user, id)).await?;
    Ok(Json(json!({ "recurring_invoice": ri })))
}

/// The last bills a template made (the list of the old view page).
pub async fn generated(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let invoices = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            store::generated_bills(r, id)
        })
        .await?;
    Ok(Json(json!({ "invoices": invoices })))
}

pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let ri = c.write(move |tx| store::create(tx, &user, &body)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Recurring invoice created successfully",
            "recurring_invoice": ri,
        })),
    ))
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let ri = c
        .write(move |tx| store::update(tx, &user, id, &body))
        .await?;
    Ok(Json(json!({
        "message": "Recurring invoice updated successfully",
        "recurring_invoice": ri,
    })))
}

/// `DELETE /api/v1/recurring-invoices/{id}`: the template stops running (old API).
pub async fn deactivate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::deactivate(tx, &user, id)).await?;
    Ok(Json(json!({
        "message": "Recurring invoice deactivated successfully",
    })))
}

/// `POST /api/v1/recurring-invoices/{id}/delete`: the template row is removed (old screen button).
pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({
        "message": "Recurring invoice deleted successfully",
    })))
}

/// The summary of the bill a template made.
#[derive(Debug, Serialize, TS)]
pub struct GeneratedInvoice {
    pub id: i64,
    pub invoice_number: String,
    pub status: String,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub issue_date: Date,
    pub due_date: Date,
    pub client_id: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub project_id: Option<i64>,
    pub recurring_invoice_id: Option<i64>,
    pub tax_rate: Dec4,
}

fn generated_of(invoice: &twb_bills::store::Invoice) -> GeneratedInvoice {
    GeneratedInvoice {
        id: invoice.id,
        invoice_number: invoice.invoice_number.clone(),
        status: invoice.status.clone(),
        total_amount: invoice.total_amount,
        currency_code: invoice.currency_code.clone(),
        issue_date: invoice.issue_date,
        due_date: invoice.due_date,
        client_id: invoice.client_id,
        client_name: invoice.client_name.clone(),
        client_email: invoice.client_email.clone(),
        project_id: invoice.project_id,
        recurring_invoice_id: invoice.recurring_invoice_id,
        tax_rate: invoice.tax_rate,
    }
}

/// `POST /api/v1/recurring-invoices/{id}/generate`, body `{"force": true}` for Generate now.
/// An empty body counts as `force: false`, as the old API.
pub async fn generate(
    c: Ctx,
    Path(id): Path<i64>,
    body: twb_core::axum::body::Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let body = super::parse_body(&body)?;
    let force = match body.get("force") {
        None | Some(Value::Null) => false,
        Some(value) => crate::rules::bool_of(value)?,
    };
    let made = c
        .write(move |tx| store::generate(tx, &user, id, force))
        .await?;
    match made {
        None => Ok((
            StatusCode::OK,
            Json(json!({ "message": "No invoice generated (not due yet or inactive)" })),
        )),
        Some(invoice) => {
            let number = invoice.invoice_number.clone();
            let id = invoice.id;
            Ok((
                StatusCode::CREATED,
                Json(json!({
                    "message": "Invoice generated successfully",
                    "invoice": generated_of(&invoice),
                    "invoice_id": id,
                    "invoice_number": number,
                    "success": true,
                })),
            ))
        }
    }
}

// ---------------------------------------------------------------------------
// Repeating project costs: the old paths, in front of the functions of `twb_prices::recurring`.
// The list and create at `/api/v1/projects/{id}/recurring-costs` belong to `prices` already.
// ---------------------------------------------------------------------------

async fn project_cost(
    c: &Ctx,
    project_id: i64,
    rid: i64,
    check_project: bool,
) -> Result<twb_prices::recurring::RecurringCost> {
    let user = c.user()?;
    c.read(move |r| {
        let item = twb_prices::recurring::find(r, rid)?
            .ok_or_else(|| Error::not_found("Recurring cost not found"))?;
        if check_project && item.project_id != project_id {
            return Err(Error::not_found("Recurring cost not found"));
        }
        twb_prices::access::project_visible(r, &user, item.project_id)?;
        Ok(item)
    })
    .await
}

pub async fn get_project_cost(
    c: Ctx,
    Path((project_id, rid)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let item = project_cost(&c, project_id, rid, true).await?;
    Ok(Json(json!({ "recurring_cost": item })))
}

pub async fn update_project_cost(
    c: Ctx,
    Path((project_id, rid)): Path<(i64, i64)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let _ = project_cost(&c, project_id, rid, true).await?;
    let user = c.user()?;
    let item = c
        .write(move |tx| twb_prices::recurring::update(tx, &user, rid, &body))
        .await?;
    Ok(Json(json!({
        "message": "Recurring project cost updated successfully",
        "recurring_cost": item,
    })))
}

pub async fn delete_project_cost(
    c: Ctx,
    Path((project_id, rid)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let _ = project_cost(&c, project_id, rid, true).await?;
    let user = c.user()?;
    c.write(move |tx| twb_prices::recurring::delete(tx, &user, rid))
        .await?;
    Ok(Json(json!({
        "message": "Recurring project cost deleted successfully",
    })))
}

/// `POST /api/v1/projects/{id}/recurring-costs/{rid}/generate`, body `{"force": bool}` (default true).
pub async fn generate_project_cost(
    c: Ctx,
    Path((project_id, rid)): Path<(i64, i64)>,
    body: twb_core::axum::body::Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let body = super::parse_body(&body)?;
    let force = match body.get("force") {
        None | Some(Value::Null) => true,
        Some(value) => crate::rules::bool_of(value)?,
    };
    let item = project_cost(&c, project_id, rid, true).await?;
    if !force {
        let due = c
            .read(move |r| {
                let today = r.today()?;
                Ok(item.is_active
                    && !item.ask_amount
                    && item.end_date.is_none_or(|end| today <= end)
                    && today >= item.next_run_date)
            })
            .await?;
        if !due {
            return Ok((
                StatusCode::OK,
                Json(json!({ "message": "No cost generated (not due yet or inactive)" })),
            ));
        }
    }
    let user = c.user()?;
    let cost_id = c
        .write(move |tx| twb_prices::recurring::generate_now(tx, &user, rid))
        .await?;
    let cost = c
        .read(move |r| twb_prices::projectcosts::get(r, cost_id))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Project cost generated successfully",
            "cost": cost,
        })),
    ))
}
