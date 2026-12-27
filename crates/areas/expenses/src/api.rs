//! The doors of expenses and expense categories.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Map, Value, json};
use twb_core::table::{Cell, Column, ExportFormat, Table};
use twb_core::web::UploadedFile;
use twb_core::{Ctx, Date, Dec4, Error, Json, ListQuery, Path, Query, Result, Upload, User};

use crate::categories::{self, CategoryValues, ExpenseCategory};
use crate::invoice;
use crate::ocr;
use crate::rules::{self, Status};
use crate::store::{self, Expense, ExpenseFilter, ExpenseValues};

const DEFAULT_PER_PAGE: u32 = 50;

fn forbidden(message: &str) -> Error {
    Error::new(StatusCode::FORBIDDEN, "forbidden", message)
}

fn invoiced_error(invoice_number: &str) -> Error {
    Error {
        code: "expense_invoiced",
        ..Error::conflict(invoice::lock_message(invoice_number))
    }
}

fn pages_of(total: i64, per_page: u32) -> i64 {
    if total <= 0 {
        0
    } else {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    }
}

fn add_pagination(reply: &mut Value, page: u32, per_page: u32, total: i64) {
    let pages = pages_of(total, per_page);
    reply["pagination"] = json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": i64::from(page) < pages,
        "has_prev": page > 1,
        "next_page": if i64::from(page) < pages { json!(page + 1) } else { Value::Null },
        "prev_page": if page > 1 { json!(page - 1) } else { Value::Null },
    });
}

// ---------------------------------------------------------------------------
// Request bodies: JSON or a form with files
// ---------------------------------------------------------------------------

struct Body {
    value: Value,
    files: Vec<UploadedFile>,
}

async fn read_body(req: Request) -> Result<Body> {
    let is_form = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("multipart/form-data"));
    if is_form {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        let mut map = Map::new();
        if let Some(data) = upload.fields.get("data") {
            let parsed: Value = serde_json::from_str(data)
                .map_err(|_| Error::invalid("The form could not be read."))?;
            if let Some(object) = parsed.as_object() {
                for (key, value) in object {
                    map.insert(key.clone(), value.clone());
                }
            }
        } else {
            for (key, value) in &upload.fields {
                map.insert(key.clone(), Value::String(value.clone()));
            }
        }
        return Ok(Body {
            value: Value::Object(map),
            files: upload.files,
        });
    }
    let bytes = to_bytes(req.into_body(), 20 * 1024 * 1024)
        .await
        .map_err(|_| Error::invalid("The body could not be read."))?;
    if bytes.is_empty() {
        return Ok(Body {
            value: json!({}),
            files: Vec::new(),
        });
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::invalid("The body is not valid JSON."))?;
    if !value.is_object() {
        return Err(Error::invalid("The body must be a JSON object."));
    }
    Ok(Body {
        value,
        files: Vec::new(),
    })
}

fn as_text(value: Option<&Value>, field: &str) -> Result<Option<String>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim().to_owned()).filter(|s| !s.is_empty())),
        Some(Value::Number(n)) => Ok(Some(n.to_string())),
        _ => Err(Error::field(field, "Enter a text.")),
    }
}

fn as_id(value: Option<&Value>, field: &str) -> Result<Option<i64>> {
    let bad = || Error::field(field, "Choose an entry from the list.");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_i64().map(Some).ok_or_else(bad),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s.trim().parse::<i64>().map(Some).map_err(|_| bad()),
        _ => Err(bad()),
    }
}

fn as_bool(value: Option<&Value>, field: &str, when_missing: bool) -> Result<bool> {
    let bad = || Error::field(field, "Choose yes or no.");
    match value {
        None => Ok(when_missing),
        Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Number(n)) if n.as_i64() == Some(1) => Ok(true),
        Some(Value::Number(n)) if n.as_i64() == Some(0) => Ok(false),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Ok(true),
            "false" | "0" | "off" | "no" | "" => Ok(false),
            _ => Err(bad()),
        },
        _ => Err(bad()),
    }
}

fn as_dec(value: Option<&Value>, field: &str, message: &str) -> Result<Dec4> {
    let value = value.ok_or_else(|| Error::field(field, message))?;
    if value.is_null() {
        return Ok(Dec4::ZERO);
    }
    serde_json::from_value::<Dec4>(value.clone()).map_err(|_| Error::field(field, message))
}

fn opt_dec(value: Option<&Value>, field: &str, message: &str) -> Result<Option<Dec4>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(v) => serde_json::from_value::<Dec4>(v.clone())
            .map(Some)
            .map_err(|_| Error::field(field, message)),
    }
}

fn opt_date(value: Option<&Value>, field: &str, message: &str) -> Result<Option<Date>> {
    match as_text(value, field)? {
        None => Ok(None),
        Some(text) => Date::parse(&text)
            .map(Some)
            .map_err(|_| Error::field(field, message)),
    }
}

fn as_tags(value: Option<&Value>) -> Result<Vec<String>> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(rules::tag_list(Some(s))),
        Some(Value::Array(items)) => {
            let mut tags = Vec::new();
            for item in items {
                match item {
                    Value::String(s) if !s.trim().is_empty() => tags.push(s.trim().to_owned()),
                    Value::Null => {}
                    _ => return Err(Error::field("tags", "Each tag must be a text.")),
                }
            }
            Ok(tags)
        }
        _ => Err(Error::field("tags", "Enter tags as a list of texts.")),
    }
}

fn id_list(map: &Map<String, Value>) -> Result<Vec<i64>> {
    let value = map.get("expense_ids").or_else(|| map.get("expense_ids[]"));
    let bad = || Error::field("expense_ids", "Choose expenses from the list.");
    let mut ids = Vec::new();
    let parse_one = |item: &Value| -> Result<i64> {
        match item {
            Value::Number(n) => n.as_i64().ok_or_else(bad),
            Value::String(s) => s.trim().parse::<i64>().map_err(|_| bad()),
            _ => Err(bad()),
        }
    };
    match value {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            for item in list {
                ids.push(parse_one(item)?);
            }
        }
        Some(Value::String(s)) => {
            for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                ids.push(part.parse::<i64>().map_err(|_| bad())?);
            }
        }
        Some(v @ Value::Number(_)) => ids.push(parse_one(v)?),
        _ => return Err(bad()),
    }
    Ok(ids)
}

fn find_file<'a>(files: &'a [UploadedFile], field: &str) -> Option<&'a UploadedFile> {
    files
        .iter()
        .find(|f| f.field == field && !f.name.trim().is_empty() && !f.bytes.is_empty())
}

// ---------------------------------------------------------------------------
// Expenses
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct ExpenseFilters {
    user_id: Option<i64>,
    project_id: Option<i64>,
    client_id: Option<i64>,
    status: Option<String>,
    category: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    search: Option<String>,
    billable: Option<String>,
    reimbursable: Option<String>,
}

fn opt_text(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn opt_bool_text(value: Option<String>, field: &str) -> Result<Option<bool>> {
    let Some(text) = opt_text(value) else {
        return Ok(None);
    };
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(Some(true)),
        "false" | "0" | "no" | "off" => Ok(Some(false)),
        _ => Err(Error::field(field, "Choose yes or no.")),
    }
}

fn filter_date(value: Option<String>, field: &str) -> Result<Option<Date>> {
    let Some(text) = opt_text(value) else {
        return Ok(None);
    };
    Date::parse(&text)
        .map(Some)
        .map_err(|_| Error::field(field, "Invalid date. Use YYYY-MM-DD."))
}

/// The list filter of a person. In the approvals list the status is always pending and the user
/// filter names the submitter.
fn parse_filters(
    user: &User,
    f: &ExpenseFilters,
    approvals: bool,
) -> Result<(ExpenseFilter, Option<String>)> {
    let mut filter = ExpenseFilter {
        project_id: f.project_id,
        client_id: f.client_id,
        category: opt_text(f.category.clone()),
        start_date: filter_date(f.start_date.clone(), "start_date")?,
        end_date: filter_date(f.end_date.clone(), "end_date")?,
        billable: opt_bool_text(f.billable.clone(), "billable")?,
        reimbursable: opt_bool_text(f.reimbursable.clone(), "reimbursable")?,
        ..ExpenseFilter::default()
    };
    if approvals {
        filter.status = Some(Status::Pending);
        filter.user_id = f.user_id;
    } else {
        filter.status = match opt_text(f.status.clone()) {
            Some(text) => Some(Status::parse(&text)?),
            None => None,
        };
        // A person without `see_prices` sees only their own expenses and those they approved.
        if user.is_admin && user.see_prices() {
            filter.user_id = f.user_id;
        } else {
            if let Some(wanted) = f.user_id
                && wanted != user.id
            {
                return Err(forbidden("Access denied"));
            }
            filter.own_or_approved = Some(user.id);
        }
    }
    Ok((filter, opt_text(f.search.clone())))
}

/// `GET /api/v1/expenses` (old `/api/v1/expenses`, `/api/expenses` and the list screen).
pub async fn list(
    c: Ctx,
    Query(filters): Query<ExpenseFilters>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let (filter, search) = parse_filters(&user, &filters, false)?;
    if opt_text(query.q.clone()).is_none() {
        query.q = search;
    }
    query.per_page = query.per_page.or(Some(DEFAULT_PER_PAGE));
    let q = opt_text(query.q.clone());
    let (page, total_amount) = c
        .read(move |r| {
            let page = store::page(r, &user, &filter, &query)?;
            let total = store::total_amount(r, &filter, q.as_deref())?;
            Ok((page, total))
        })
        .await?;
    let mut reply = page.also_as("expenses")?;
    add_pagination(&mut reply, page.page, page.per_page, page.total);
    reply["total_amount"] = json!(total_amount);
    Ok(Json(reply))
}

/// `GET /api/v1/expenses/approvals`: pending expenses for an approver.
pub async fn approvals(
    c: Ctx,
    Query(filters): Query<ExpenseFilters>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let (filter, search) = parse_filters(&user, &filters, true)?;
    if opt_text(query.q.clone()).is_none() {
        query.q = search;
    }
    query.per_page = query.per_page.or(Some(DEFAULT_PER_PAGE));
    let page = c
        .read(move |r| store::page(r, &user, &filter, &query))
        .await?;
    let mut reply = page.also_as("expenses")?;
    add_pagination(&mut reply, page.page, page.per_page, page.total);
    Ok(Json(reply))
}

/// `GET /api/v1/expenses/pending-count`: the number of pending expenses (`inject_pending_expense_approvals`).
pub async fn pending_count(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let count = if user.is_admin || user.can_any(&["view_all_time_entries", "approve_expenses"]) {
        c.read(|r| {
            Ok(r.query_row(
                "SELECT count(*) FROM expenses WHERE status = 'pending'",
                [],
                |row| row.get::<_, i64>(0),
            )?)
        })
        .await?
    } else {
        0
    };
    Ok(Json(json!({ "pending_expense_approvals": count })))
}

/// `GET /api/v1/expenses/choices`
pub async fn choices(c: Ctx) -> Result<Json<store::Choices>> {
    let user = c.user()?;
    let choices = c.read(move |r| store::choices(r, &user)).await?;
    Ok(Json(choices))
}

/// `GET /api/v1/expenses/{id}`: `{"expense": ...}` (old API v1).
pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let expense = c
        .read(move |r| {
            let expense = store::get(r, id)?;
            if !store::visible_to(&user, &expense) {
                return Err(Error::not_found("Expense not found"));
            }
            Ok(expense)
        })
        .await?;
    Ok(Json(json!({ "expense": expense })))
}

fn is_missing(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    }
}

fn apply_expense(map: &Map<String, Value>, values: &mut ExpenseValues) -> Result<()> {
    for (key, value) in map {
        match key.as_str() {
            "title" => {
                values.title = as_text(Some(value), "title")?
                    .ok_or_else(|| Error::field("title", "Title is required"))?
            }
            "description" => values.description = as_text(Some(value), "description")?,
            "category" => {
                values.category = as_text(Some(value), "category")?
                    .ok_or_else(|| Error::field("category", "Category is required"))?
            }
            "amount" => values.amount = as_dec(Some(value), "amount", "Invalid amount")?,
            "currency_code" => {
                let code = as_text(Some(value), "currency_code")?.map(|c| c.to_ascii_uppercase());
                values.currency_code = match code {
                    Some(c) if c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic()) => c,
                    _ => {
                        return Err(Error::field(
                            "currency_code",
                            "Use a three-letter currency code, like EUR.",
                        ));
                    }
                };
            }
            "tax_amount" => {
                values.tax_amount = as_dec(Some(value), "tax_amount", "Invalid tax amount")?
            }
            "tax_rate" => values.tax_rate = as_dec(Some(value), "tax_rate", "Invalid tax rate")?,
            "quantity" => values.quantity = opt_dec(Some(value), "quantity", "Invalid quantity")?,
            "payment_method" => values.payment_method = as_text(Some(value), "payment_method")?,
            "payment_date" => {
                values.payment_date = opt_date(
                    Some(value),
                    "payment_date",
                    "Invalid payment_date format, expected YYYY-MM-DD",
                )?
            }
            "expense_date" => {
                values.expense_date = opt_date(
                    Some(value),
                    "expense_date",
                    "Invalid expense_date format, expected YYYY-MM-DD",
                )?
                .ok_or_else(|| {
                    Error::field(
                        "expense_date",
                        "Invalid expense_date format, expected YYYY-MM-DD",
                    )
                })?
            }
            "billable" => values.billable = as_bool(Some(value), "billable", false)?,
            "reimbursable" => values.reimbursable = as_bool(Some(value), "reimbursable", true)?,
            "project_id" => values.project_id = as_id(Some(value), "project_id")?,
            "client_id" => values.client_id = as_id(Some(value), "client_id")?,
            "receipt_number" => values.receipt_number = as_text(Some(value), "receipt_number")?,
            "vendor" => values.vendor = as_text(Some(value), "vendor")?,
            "notes" => values.notes = as_text(Some(value), "notes")?,
            "tags" => values.tags = as_tags(Some(value))?,
            // Workflow fields change through approve, reject and reimburse only.
            "status" | "reimbursed" | "invoiced" | "approved_by" | "approved_at"
            | "rejection_reason" => {}
            _ => {}
        }
    }
    Ok(())
}

fn expense_from_body(map: &Map<String, Value>) -> Result<ExpenseValues> {
    let required = ["title", "category", "amount", "expense_date"];
    // A unit-priced category takes its amount from the quantity, so `amount` may be left out.
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|field| {
            if *field == "amount" && !is_missing(map.get("quantity")) {
                false
            } else {
                is_missing(map.get(*field))
            }
        })
        .collect();
    if !missing.is_empty() {
        let message = format!("Missing required fields: {}", missing.join(", "));
        return Err(missing.iter().fold(Error::invalid(message), |e, field| {
            e.and_field(*field, format!("{field} is required"))
        }));
    }
    let mut values = ExpenseValues {
        title: String::new(),
        description: None,
        category: String::new(),
        amount: Dec4::ZERO,
        currency_code: "EUR".to_owned(),
        tax_amount: Dec4::ZERO,
        tax_rate: Dec4::ZERO,
        quantity: None,
        unit: None,
        unit_price: None,
        payment_method: None,
        payment_date: None,
        billable: false,
        reimbursable: true,
        project_id: None,
        client_id: None,
        expense_date: Date::new(1970, 1, 1)?,
        receipt_path: None,
        receipt_number: None,
        vendor: None,
        notes: None,
        tags: Vec::new(),
    };
    apply_expense(map, &mut values)?;
    Ok(values)
}

/// Works out the amount of a unit-priced category from the quantity and the price. The price of the
/// moment stays with the expense: an old expense keeps its own unit price when the category changes
/// later.
fn resolve_unit_amount(
    values: &mut ExpenseValues,
    old: Option<&Expense>,
    sent: &Map<String, Value>,
    category: Option<&ExpenseCategory>,
) -> Result<()> {
    let same = old
        .is_some_and(|o| o.category.trim().to_lowercase() == values.category.trim().to_lowercase());
    let Some(category) = category else {
        if !same {
            values.quantity = None;
            values.unit = None;
            values.unit_price = None;
        }
        return Ok(());
    };
    let Some(category_price) = category.unit_price else {
        if !same {
            values.quantity = None;
            values.unit = None;
            values.unit_price = None;
        }
        return Ok(());
    };
    let price = if same {
        old.and_then(|o| o.unit_price).unwrap_or(category_price)
    } else {
        category_price
    };
    // Editing another field of an old expense leaves its quantity and money as they were.
    // A sent empty quantity is not a new quantity.
    let needs = old.is_none() || !same || !is_missing(sent.get("quantity"));
    if !needs {
        return Ok(());
    }
    let Some(quantity) = values.quantity else {
        return Err(Error::field("quantity", "Enter the quantity."));
    };
    if quantity <= Dec4::ZERO {
        return Err(Error::field(
            "quantity",
            "Enter a quantity greater than zero.",
        ));
    }
    values.amount =
        quantity.mul_round(price, twb_core::currency_decimals(&values.currency_code))?;
    values.unit = category.unit.clone();
    values.unit_price = Some(price);
    Ok(())
}

/// `POST /api/v1/expenses`: JSON or a form with `receipt_file`.
pub async fn create(c: Ctx, req: Request) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body
        .value
        .as_object()
        .cloned()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let mut values = expense_from_body(&map)?;
    let category_name = values.category.clone();
    let category = c
        .read(move |r| categories::find_by_key(r, &category_name))
        .await?;
    resolve_unit_amount(&mut values, None, &map, category.as_ref())?;
    // Refuse bad values before a receipt is stored.
    let check = values.clone();
    c.read(move |r| store::check_values(r, &check)).await?;
    let mut stored_path: Option<String> = None;
    if let Some(file) = find_file(&body.files, "receipt_file") {
        let stored = store::save_receipt(c.app.files(), &file.name, &file.bytes).await?;
        stored_path = Some(stored.path);
    }
    values.receipt_path = stored_path.clone();
    let uid = user.id;
    let cleanup = stored_path.clone();
    let result = c
        .write(move |tx| store::create(tx, uid, &values, stored_path))
        .await;
    match result {
        Ok(expense) => Ok((
            StatusCode::CREATED,
            Json(json!({"message": "Expense created successfully", "expense": expense})),
        )),
        Err(e) => {
            if let Some(path) = cleanup {
                let _ = c.app.files().delete(&path).await;
            }
            Err(e)
        }
    }
}

/// `PUT`/`PATCH /api/v1/expenses/{id}`.
pub async fn update(c: Ctx, Path(id): Path<i64>, req: Request) -> Result<Json<Value>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body
        .value
        .as_object()
        .cloned()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let old = c.read(move |r| store::get(r, id)).await?;
    if !store::editable_by(&user, &old) || !store::visible_to(&user, &old) {
        return Err(Error::not_found("Expense not found"));
    }
    if !user.is_admin && matches!(old.status, Status::Approved | Status::Reimbursed) {
        return Err(forbidden("Cannot edit approved or reimbursed expenses"));
    }
    let mut values = ExpenseValues::from_expense(&old);
    apply_expense(&map, &mut values)?;
    let category_name = values.category.clone();
    let category = c
        .read(move |r| categories::find_by_key(r, &category_name))
        .await?;
    resolve_unit_amount(&mut values, Some(&old), &map, category.as_ref())?;
    let mut new_receipt: Option<String> = None;
    if let Some(file) = find_file(&body.files, "receipt_file") {
        let stored = store::save_receipt(c.app.files(), &file.name, &file.bytes).await?;
        new_receipt = Some(stored.path.clone());
        values.receipt_path = Some(stored.path);
    }
    let check = values.clone();
    let old_for_lock = old.clone();
    let locked = c
        .read(move |r| {
            store::check_values(r, &check)?;
            let lock = invoice::edit_lock(r, &old_for_lock, &check, false)?;
            Ok(lock)
        })
        .await;
    let locked = match locked {
        Ok(lock) => lock,
        Err(e) => {
            if let Some(path) = &new_receipt {
                let _ = c.app.files().delete(path).await;
            }
            return Err(e);
        }
    };
    if let Some(invoice) = locked {
        if let Some(path) = &new_receipt {
            let _ = c.app.files().delete(path).await;
        }
        return Err(invoiced_error(&invoice.invoice_number));
    }
    let old_receipt = old.receipt_path.clone();
    let result = c.write(move |tx| store::update(tx, &old, &values)).await;
    match result {
        Ok(expense) => {
            if new_receipt.is_some()
                && let Some(path) = old_receipt
            {
                let _ = c.app.files().delete(&path).await;
            }
            Ok(Json(
                json!({"message": "Expense updated successfully", "expense": expense}),
            ))
        }
        Err(e) => {
            if let Some(path) = &new_receipt {
                let _ = c.app.files().delete(path).await;
            }
            Err(e)
        }
    }
}

/// `DELETE /api/v1/expenses/{id}`: the old API v1 soft delete (the expense becomes rejected).
pub async fn soft_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| {
        let old = store::get(tx, id)?;
        if !store::visible_to(&user, &old) || !store::editable_by(&user, &old) {
            return Err(Error::not_found("Expense not found"));
        }
        let values = ExpenseValues::from_expense(&old);
        if let Some(invoice) = invoice::edit_lock(tx, &old, &values, true)? {
            return Err(invoiced_error(&invoice.invoice_number));
        }
        store::soft_reject(tx, &old)?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"message": "Expense rejected successfully"})))
}

/// `POST /api/v1/expenses/{id}/delete`: the old screen delete (the row and its receipt are removed).
pub async fn hard_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let is_admin = user.is_admin;
    let receipt = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            if !store::visible_to(&user, &old) || !store::editable_by(&user, &old) {
                return Err(Error::not_found("Expense not found"));
            }
            if !is_admin && (old.status == Status::Approved || old.invoiced) {
                return Err(forbidden("Cannot delete approved or invoiced expenses"));
            }
            let values = ExpenseValues::from_expense(&old);
            if let Some(invoice) = invoice::edit_lock(tx, &old, &values, true)? {
                return Err(invoiced_error(&invoice.invoice_number));
            }
            store::hard_delete(tx, &old)?;
            Ok(old.receipt_path)
        })
        .await?;
    if let Some(path) = receipt {
        let _ = c.app.files().delete(&path).await;
    }
    Ok(Json(json!({"message": "Expense deleted successfully"})))
}

/// `POST /api/v1/expenses/{id}/approve`.
pub async fn approve(c: Ctx, Path(id): Path<i64>, req: Request) -> Result<Json<Value>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body.value.as_object().cloned().unwrap_or_default();
    let notes = as_text(map.get("notes"), "notes")?
        .or(as_text(map.get("approval_notes"), "approval_notes")?);
    let uid = user.id;
    let expense = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            store::approve(tx, &old, uid, notes.as_deref())
        })
        .await?;
    Ok(Json(
        json!({"message": "Expense approved successfully", "expense": expense}),
    ))
}

/// `POST /api/v1/expenses/{id}/reject`.
pub async fn reject(c: Ctx, Path(id): Path<i64>, req: Request) -> Result<Json<Value>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body.value.as_object().cloned().unwrap_or_default();
    let reason = as_text(map.get("reason"), "reason")?
        .or(as_text(map.get("rejection_reason"), "rejection_reason")?)
        .unwrap_or_default();
    let uid = user.id;
    let expense = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            if old.status != Status::Pending {
                return Err(Error::invalid("Only pending expenses can be rejected"));
            }
            let values = ExpenseValues::from_expense(&old);
            if let Some(invoice) = invoice::edit_lock(tx, &old, &values, true)? {
                return Err(invoiced_error(&invoice.invoice_number));
            }
            store::reject(tx, &old, uid, &reason)
        })
        .await?;
    Ok(Json(
        json!({"message": "Expense rejected successfully", "expense": expense}),
    ))
}

/// `POST /api/v1/expenses/{id}/reimburse`.
pub async fn reimburse(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let expense = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            if !store::visible_to(&user, &old) {
                return Err(Error::not_found("Expense not found"));
            }
            store::reimburse(tx, &old)
        })
        .await?;
    Ok(Json(
        json!({"message": "Expense marked as reimbursed", "expense": expense}),
    ))
}

#[derive(Debug, Serialize, TS)]
pub struct BulkApproveReply {
    pub approved: i64,
    pub message: String,
}

/// `POST /api/v1/expenses/bulk-approve`.
pub async fn bulk_approve(c: Ctx, req: Request) -> Result<Json<BulkApproveReply>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body.value.as_object().cloned().unwrap_or_default();
    let ids = id_list(&map)?;
    let uid = user.id;
    let approved = c
        .write(move |tx| {
            let mut approved = 0i64;
            for id in ids {
                if let Some(old) = store::find(tx, id)?
                    && store::visible_to(&user, &old)
                    && old.status == Status::Pending
                {
                    store::approve(tx, &old, uid, None)?;
                    approved += 1;
                }
            }
            Ok(approved)
        })
        .await?;
    Ok(Json(BulkApproveReply {
        approved,
        message: format!("{approved} expense(s) approved"),
    }))
}

#[derive(Debug, Serialize, TS)]
pub struct BulkReply {
    pub deleted_count: i64,
    pub skipped_count: i64,
    pub errors: Vec<String>,
    pub message: String,
}

/// `POST /api/v1/expenses/bulk-delete`.
pub async fn bulk_delete(c: Ctx, req: Request) -> Result<Json<BulkReply>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body.value.as_object().cloned().unwrap_or_default();
    let ids = id_list(&map)?;
    if ids.is_empty() {
        return Err(Error::field(
            "expense_ids",
            "No expenses selected for deletion",
        ));
    }
    let is_admin = user.is_admin;
    let (deleted, skipped, errors, receipts) = c
        .write(move |tx| {
            let mut deleted = 0i64;
            let mut skipped = 0i64;
            let mut errors: Vec<String> = Vec::new();
            let mut receipts: Vec<String> = Vec::new();
            for id in ids {
                let Some(old) = store::find(tx, id)? else {
                    continue;
                };
                // A row the person may not see counts as not found, without its title.
                if !store::visible_to(&user, &old) || !store::editable_by(&user, &old) {
                    skipped += 1;
                    errors.push("Expense not found".to_owned());
                    continue;
                }
                let name = old.title.clone();
                if !is_admin && (old.status == Status::Approved || old.invoiced) {
                    skipped += 1;
                    errors.push(format!("'{name}': Approved or invoiced"));
                    continue;
                }
                let values = ExpenseValues::from_expense(&old);
                if invoice::edit_lock(tx, &old, &values, true)?.is_some() {
                    skipped += 1;
                    errors.push(format!("'{name}': On an issued invoice"));
                    continue;
                }
                if let Some(path) = &old.receipt_path {
                    receipts.push(path.clone());
                }
                store::hard_delete(tx, &old)?;
                deleted += 1;
            }
            Ok((deleted, skipped, errors, receipts))
        })
        .await?;
    for path in receipts {
        let _ = c.app.files().delete(&path).await;
    }
    let message = if deleted > 0 {
        format!("Successfully deleted {deleted} expense(s)")
    } else if skipped > 0 {
        format!(
            "Skipped {skipped} expense(s): {}",
            errors
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        )
    } else {
        String::new()
    };
    Ok(Json(BulkReply {
        deleted_count: deleted,
        skipped_count: skipped,
        errors,
        message,
    }))
}

#[derive(Debug, Serialize, TS)]
pub struct BulkStatusReply {
    pub updated_count: i64,
    pub skipped_count: i64,
    pub errors: Vec<String>,
    pub message: String,
}

/// `POST /api/v1/expenses/bulk-status`.
pub async fn bulk_status(c: Ctx, req: Request) -> Result<Json<BulkStatusReply>> {
    let user = c.user()?;
    let body = read_body(req).await?;
    let map = body.value.as_object().cloned().unwrap_or_default();
    let ids = id_list(&map)?;
    if ids.is_empty() {
        return Err(Error::field("expense_ids", "No expenses selected"));
    }
    let status_text = as_text(map.get("status"), "status")?;
    let Some(status_text) = status_text else {
        return Err(Error::field("status", "Invalid status value"));
    };
    let status =
        Status::parse(&status_text).map_err(|_| Error::field("status", "Invalid status value"))?;
    let reason = as_text(map.get("reason"), "reason")?
        .or(as_text(map.get("rejection_reason"), "rejection_reason")?)
        .unwrap_or_default();
    let uid = user.id;
    let (updated, skipped, errors) = c
        .write(move |tx| {
            let mut updated = 0i64;
            let mut skipped = 0i64;
            let mut errors: Vec<String> = Vec::new();
            let approver =
                user.is_admin || user.can_any(&["view_all_time_entries", "approve_expenses"]);
            for id in ids {
                let Some(old) = store::find(tx, id)? else {
                    continue;
                };
                // A row the person may not see counts as not found: no title in the message.
                if !store::visible_to(&user, &old) {
                    skipped += 1;
                    errors.push("Expense not found".to_owned());
                    continue;
                }
                match status {
                    Status::Pending => {
                        if !store::editable_by(&user, &old) {
                            skipped += 1;
                            errors.push("Expense not found".to_owned());
                            continue;
                        }
                        store::set_status(tx, &old, status)?;
                        updated += 1;
                    }
                    Status::Approved => {
                        if !approver {
                            skipped += 1;
                            errors.push(format!("'{}': Permission denied", old.title));
                            continue;
                        }
                        match store::approve(tx, &old, uid, None) {
                            Ok(_) => updated += 1,
                            Err(e) => {
                                skipped += 1;
                                errors.push(format!("'{}': {}", old.title, e.message));
                            }
                        }
                    }
                    Status::Rejected => {
                        if !approver {
                            skipped += 1;
                            errors.push(format!("'{}': Permission denied", old.title));
                            continue;
                        }
                        if reason.trim().is_empty() {
                            skipped += 1;
                            errors.push(format!("'{}': Rejection reason is required", old.title));
                            continue;
                        }
                        let values = ExpenseValues::from_expense(&old);
                        if invoice::edit_lock(tx, &old, &values, true)?.is_some() {
                            skipped += 1;
                            errors.push(format!("'{}': On an issued invoice", old.title));
                            continue;
                        }
                        match store::reject(tx, &old, uid, &reason) {
                            Ok(_) => updated += 1,
                            Err(e) => {
                                skipped += 1;
                                errors.push(format!("'{}': {}", old.title, e.message));
                            }
                        }
                    }
                    Status::Reimbursed => {
                        if !user.is_admin {
                            skipped += 1;
                            errors.push(format!("'{}': Permission denied", old.title));
                            continue;
                        }
                        match store::reimburse(tx, &old) {
                            Ok(_) => updated += 1,
                            Err(e) => {
                                skipped += 1;
                                errors.push(format!("'{}': {}", old.title, e.message));
                            }
                        }
                    }
                }
            }
            Ok((updated, skipped, errors))
        })
        .await?;
    let message = if updated > 0 {
        format!(
            "Successfully updated {updated} expense(s) to {}",
            status.as_str()
        )
    } else {
        String::new()
    };
    Ok(Json(BulkStatusReply {
        updated_count: updated,
        skipped_count: skipped,
        errors,
        message,
    }))
}

// ---------------------------------------------------------------------------
// Receipts and scanning
// ---------------------------------------------------------------------------

/// `GET /api/v1/expenses/{id}/receipt`: the receipt file for a person who can see the expense.
pub async fn receipt(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let expense = c
        .read(move |r| {
            let expense = store::get(r, id)?;
            if !store::visible_to(&user, &expense) {
                return Err(Error::not_found("Expense not found"));
            }
            Ok(expense)
        })
        .await?;
    let Some(path) = expense.receipt_path else {
        return Err(Error::not_found("Receipt not found"));
    };
    let name = path
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("receipt");
    c.app.files().download(&path, name).await
}

/// `GET /api/v1/expenses/ocr-status`: whether receipt scanning is available on this computer.
pub async fn ocr_status(c: Ctx) -> Result<Json<Value>> {
    let _user = c.user()?;
    Ok(Json(json!({ "available": ocr::is_ocr_available() })))
}

/// `POST /api/v1/expenses/scan-receipt`: a receipt picture and `lang`; the data and form suggestions.
pub async fn scan_receipt(c: Ctx, req: Request) -> Result<Json<Value>> {
    let _user = c.user()?;
    let is_form = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("multipart/form-data"));
    if !is_form {
        return Err(Error::field("receipt_file", "No file provided"));
    }
    let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
    if !ocr::is_ocr_available() {
        return Err(Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "ocr_unavailable",
            "Receipt reading is not set up on this computer. Add the expense by hand, or ask the person who installed the program.",
        ));
    }
    let Some(file) = find_file(&upload.files, "receipt_file") else {
        return Err(Error::field("receipt_file", "No file provided"));
    };
    if !ocr::allowed_receipt_file(&file.name) {
        return Err(Error::field("receipt_file", "Invalid file type"));
    }
    let lang = upload
        .fields
        .get("lang")
        .map(String::as_str)
        .unwrap_or("eng");
    let lang = ocr::check_lang(lang)?;
    let extension = file
        .name
        .rsplit_once('.')
        .map(|(_, e)| e.to_owned())
        .unwrap_or_default();
    let bytes = file.bytes.clone();
    let lang_for_scan = lang.clone();
    let extension_for_scan = extension.clone();
    let scanned = twb_core::tokio::task::spawn_blocking(move || {
        ocr::scan_receipt(&bytes, &extension_for_scan, &lang_for_scan)
    })
    .await
    .map_err(Error::internal)?;
    let receipt_data = match scanned {
        Ok(data) => data,
        Err(e) if e.status == StatusCode::SERVICE_UNAVAILABLE => return Err(e),
        Err(_) => {
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "scan_failed",
                "Failed to scan receipt",
            ));
        }
    };
    let suggestions = ocr::get_suggested_expense_data(&receipt_data);
    Ok(Json(json!({
        "success": true,
        "receipt_data": receipt_data,
        "suggestions": suggestions,
    })))
}

// ---------------------------------------------------------------------------
// Dashboard, export and report
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct DateRange {
    start_date: Option<String>,
    end_date: Option<String>,
}

/// `GET /api/v1/expenses/dashboard`.
pub async fn dashboard(c: Ctx, Query(range): Query<DateRange>) -> Result<Json<store::Dashboard>> {
    let user = c.user()?;
    let today = c.read(|r| r.today()).await?;
    let start = match filter_date(range.start_date, "start_date")? {
        Some(date) => date,
        None => Date::new(today.year(), today.month(), 1)?,
    };
    let end = filter_date(range.end_date, "end_date")?.unwrap_or(today);
    let data = c
        .read(move |r| store::dashboard(r, &user, start, end))
        .await?;
    Ok(Json(data))
}

/// `GET /api/v1/expenses/export`: the CSV of the old export, with the price columns left out for a
/// person without `see_prices`.
pub async fn export(
    c: Ctx,
    Query(filters): Query<ExpenseFilters>,
    Query(query): Query<ListQuery>,
) -> Result<Response> {
    let user = c.user()?;
    let (filter, search) = parse_filters(&user, &filters, false)?;
    let q = opt_text(query.q).or(search);
    let (expenses, zone) = c
        .read(move |r| {
            let zone = r.office_zone()?;
            let expenses = store::all(r, &filter, q.as_deref())?;
            Ok((expenses, zone))
        })
        .await?;
    let mut table = Table::new(
        "Expenses",
        vec![
            Column::new("date", "Date"),
            Column::new("title", "Title"),
            Column::new("category", "Category"),
            Column::new("amount", "Amount").price(),
            Column::new("tax_amount", "Tax").price(),
            Column::new("total_amount", "Total").price(),
            Column::new("currency", "Currency"),
            Column::new("status", "Status"),
            Column::new("vendor", "Vendor"),
            Column::new("payment_method", "Payment Method"),
            Column::new("project", "Project"),
            Column::new("client", "Client"),
            Column::new("user", "User"),
            Column::new("billable", "Billable"),
            Column::new("reimbursable", "Reimbursable"),
            Column::new("invoiced", "Invoiced"),
            Column::new("receipt_number", "Receipt Number"),
            Column::new("notes", "Notes"),
        ],
    );
    let yes_no = |value: bool| Cell::Text(if value { "Yes" } else { "No" }.to_owned());
    for expense in &expenses {
        table.row(vec![
            expense.expense_date.into(),
            expense.title.clone().into(),
            expense.category.clone().into(),
            Cell::Number(expense.amount),
            Cell::Number(expense.tax_amount),
            Cell::Number(expense.total_amount),
            expense.currency_code.clone().into(),
            expense.status.as_str().into(),
            expense.vendor.clone().into(),
            expense.payment_method.clone().into(),
            expense.project.clone().into(),
            expense.client.clone().into(),
            expense.user.clone().into(),
            yes_no(expense.billable),
            yes_no(expense.reimbursable),
            yes_no(expense.invoiced),
            expense.receipt_number.clone().into(),
            expense.notes.clone().into(),
        ]);
    }
    let stamp = c.app.now().local(zone).format("%Y%m%d_%H%M%S");
    table.download_shows(
        &user,
        c.shows,
        ExportFormat::Csv,
        &format!("expenses_{stamp}"),
        ',',
    )
}

#[derive(Debug, Default, Deserialize)]
pub struct ReportQuery {
    start_date: Option<String>,
    end_date: Option<String>,
    project_id: Option<i64>,
    user_id: Option<i64>,
    category: Option<String>,
    status: Option<String>,
}

/// `GET /api/v1/reports/expenses`: sums by project, user and category (admin).
pub async fn report(c: Ctx, Query(q): Query<ReportQuery>) -> Result<Json<store::ExpenseReport>> {
    let _user = c.user()?;
    let start_text = opt_text(q.start_date);
    let end_text = opt_text(q.end_date);
    if start_text.is_none() || end_text.is_none() {
        let mut error = Error::invalid("start_date and end_date are required (YYYY-MM-DD)");
        if start_text.is_none() {
            error = error.and_field("start_date", "required");
        }
        if end_text.is_none() {
            error = error.and_field("end_date", "required");
        }
        return Err(error);
    }
    let start = filter_date(start_text, "start_date")?
        .ok_or_else(|| Error::field("start_date", "Invalid date. Use YYYY-MM-DD."))?;
    let end = filter_date(end_text, "end_date")?
        .ok_or_else(|| Error::field("end_date", "Invalid date. Use YYYY-MM-DD."))?;
    if end < start {
        return Err(Error::field("end_date", "must be on or after start_date"));
    }
    let filter = store::ReportFilter {
        start,
        end,
        project_id: q.project_id,
        user_id: q.user_id,
        category: opt_text(q.category),
        status: match opt_text(q.status) {
            Some(text) => Some(Status::parse(&text)?),
            None => None,
        },
    };
    let answer = c.read(move |r| store::report(r, &filter)).await?;
    Ok(Json(answer))
}

// ---------------------------------------------------------------------------
// Expense categories
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct IncludeInactive {
    include_inactive: Option<String>,
}

/// `GET /api/v1/expense-categories`.
pub async fn category_list(c: Ctx, Query(q): Query<IncludeInactive>) -> Result<Json<Value>> {
    let _user = c.user()?;
    let include = opt_text(q.include_inactive)
        .map(|v| v.to_ascii_lowercase())
        .is_some_and(|v| matches!(v.as_str(), "1" | "true" | "yes"));
    let categories = c
        .read(move |r| {
            let rows = categories::list(r, include)?;
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                out.push(categories::with_utilizations(r, row)?);
            }
            Ok(out)
        })
        .await?;
    Ok(Json(json!({
        "expense_categories": categories,
        "count": categories.len(),
    })))
}

/// `GET /api/v1/expense-categories/{id}`
pub async fn category_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<ExpenseCategory>> {
    let _user = c.user()?;
    let category = c
        .read(move |r| {
            let category = categories::get(r, id)?;
            categories::with_utilizations(r, category)
        })
        .await?;
    Ok(Json(category))
}

#[derive(Debug, Default, Deserialize)]
pub struct PeriodQuery {
    period: Option<String>,
}

/// `GET /api/v1/expense-categories/budget-alerts`
pub async fn budget_alerts(c: Ctx, Query(q): Query<PeriodQuery>) -> Result<Json<Value>> {
    let _user = c.user()?;
    let period = opt_text(q.period).unwrap_or_else(|| "monthly".to_owned());
    let period_for_read = period.clone();
    let alerts = c
        .read(move |r| categories::over_budget(r, &period_for_read))
        .await?;
    let rows: Vec<Value> = alerts
        .into_iter()
        .map(|(category, utilization)| json!({"category": category, "utilization": utilization}))
        .collect();
    Ok(Json(json!({
        "period": period,
        "alerts": rows,
        "count": rows.len(),
    })))
}

fn apply_category(map: &Map<String, Value>, values: &mut CategoryValues) -> Result<()> {
    for (key, value) in map {
        match key.as_str() {
            "name" => {
                values.name = as_text(Some(value), "name")?
                    .ok_or_else(|| Error::field("name", "Category name is required"))?
            }
            "description" => values.description = as_text(Some(value), "description")?,
            "code" => values.code = as_text(Some(value), "code")?,
            "color" => values.color = as_text(Some(value), "color")?,
            "icon" => values.icon = as_text(Some(value), "icon")?,
            "monthly_budget" => {
                values.monthly_budget = opt_dec(Some(value), "monthly_budget", "Invalid amount")?
            }
            "quarterly_budget" => {
                values.quarterly_budget =
                    opt_dec(Some(value), "quarterly_budget", "Invalid amount")?
            }
            "yearly_budget" => {
                values.yearly_budget = opt_dec(Some(value), "yearly_budget", "Invalid amount")?
            }
            "budget_threshold_percent" => {
                let threshold = match value {
                    Value::Null => 80,
                    Value::Number(n) => n.as_i64().ok_or_else(|| {
                        Error::field("budget_threshold_percent", "Enter a whole number.")
                    })?,
                    Value::String(s) if s.trim().is_empty() => 80,
                    Value::String(s) => s.trim().parse::<i64>().map_err(|_| {
                        Error::field("budget_threshold_percent", "Enter a whole number.")
                    })?,
                    _ => {
                        return Err(Error::field(
                            "budget_threshold_percent",
                            "Enter a whole number.",
                        ));
                    }
                };
                values.budget_threshold_percent = threshold;
            }
            "requires_receipt" => {
                values.requires_receipt = as_bool(Some(value), "requires_receipt", true)?
            }
            "requires_approval" => {
                values.requires_approval = as_bool(Some(value), "requires_approval", true)?
            }
            "is_active" => values.is_active = as_bool(Some(value), "is_active", true)?,
            "default_tax_rate" => {
                values.default_tax_rate = match value {
                    Value::Null => None,
                    Value::String(s) if s.trim().is_empty() => None,
                    Value::String(s) => Some(rules::parse_tax_rate(s).map_err(|_| {
                        Error::field("default_tax_rate", "Invalid tax rate format")
                    })?),
                    Value::Number(n) => {
                        Some(rules::parse_tax_rate(&n.to_string()).map_err(|_| {
                            Error::field("default_tax_rate", "Invalid tax rate format")
                        })?)
                    }
                    _ => {
                        return Err(Error::field("default_tax_rate", "Invalid tax rate format"));
                    }
                };
            }
            "unit" => {
                values.unit = as_text(Some(value), "unit")?;
            }
            "unit_price" => {
                values.unit_price = opt_dec(Some(value), "unit_price", "Invalid unit price")?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// `POST /api/v1/expense-categories`
pub async fn category_create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let map = body
        .as_object()
        .cloned()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let mut values = CategoryValues::default();
    apply_category(&map, &mut values)?;
    if values.name.trim().is_empty() {
        return Err(Error::field("name", "Category name is required"));
    }
    let category = c.write(move |tx| categories::create(tx, values)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Expense category created successfully",
            "expense_category": category,
        })),
    ))
}

/// `PUT`/`PATCH /api/v1/expense-categories/{id}`
pub async fn category_update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let map = body
        .as_object()
        .cloned()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let category = c
        .write(move |tx| categories::update(tx, id, |values| apply_category(&map, values)))
        .await?;
    Ok(Json(json!({
        "message": "Expense category updated successfully",
        "expense_category": category,
    })))
}

/// `POST /api/v1/expense-categories/{id}/delete`: the category is deactivated, not deleted.
pub async fn category_deactivate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let category = c.write(move |tx| categories::deactivate(tx, id)).await?;
    Ok(Json(json!({
        "message": "Expense category deactivated successfully",
        "expense_category": category,
    })))
}
