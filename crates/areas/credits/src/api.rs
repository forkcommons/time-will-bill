//! The doors of credits: the old `/api/v1/credit-notes` API, the issue action and the three
//! documents (PDF, Peppol UBL 381, FatturaPA TD04).

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::{Map, Value, json};
use twb_core::{Ctx, Dec4, Error, Json, ListQuery, Path, Query, Result, files};

use crate::rules;
use crate::store::{self, Edit, NewCreditItem, NewCreditNote};
use crate::{pdf, xml};

#[derive(Debug, Deserialize)]
pub struct WhichInvoice {
    invoice_id: Option<i64>,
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
    Query(which): Query<WhichInvoice>,
    Query(mut query): Query<ListQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    query.per_page = query.per_page.or(Some(50));
    let page = c
        .read(move |r| store::page(r, &user, &query, which.invoice_id))
        .await?;
    let mut out = page.also_as("credit_notes")?;
    out["pagination"] = pagination(page.total, page.page, page.per_page);
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct CreateInput {
    invoice_id: Option<i64>,
    kind: Option<String>,
    amount: Option<Dec4>,
    reason: Option<String>,
    description: Option<String>,
    items: Option<Vec<CreateItem>>,
    auto_issue: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CreateItem {
    invoice_item_id: Option<i64>,
    quantity: Option<Dec4>,
}

pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let input: CreateInput = serde_json::from_value(body)
        .map_err(|e| Error::field("amount", format!("Invalid value: {e}")))?;
    let invoice_id = input
        .invoice_id
        .ok_or_else(|| Error::field("invoice_id", "invoice_id is required"))?;
    let new = NewCreditNote {
        invoice_id,
        kind: input.kind,
        amount: input.amount,
        reason: input.reason,
        description: input.description,
        items: input.items.map(|items| {
            items
                .into_iter()
                .map(|i| NewCreditItem {
                    invoice_item_id: i.invoice_item_id,
                    quantity: i.quantity,
                })
                .collect()
        }),
        auto_issue: input.auto_issue,
    };
    let view = c.write(move |tx| store::create(tx, &user, new)).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": "Credit note created successfully",
            "credit_note": view,
        })),
    ))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let view = c
        .read(move |r| {
            store::visible(r, &user, id)?;
            store::view(r, id)
        })
        .await?;
    Ok(Json(json!({ "credit_note": view })))
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let object: &Map<String, Value> = body
        .as_object()
        .ok_or_else(|| Error::invalid("The body must be a JSON object."))?;
    let mut edit = Edit::default();
    if let Some(value) = object.get("reason") {
        edit.reason = Some(match value {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            _ => return Err(Error::field("reason", "Invalid value.")),
        });
    }
    if let Some(value) = object.get("amount") {
        let amount: Dec4 = serde_json::from_value(value.clone())
            .map_err(|_| Error::field("amount", "Invalid amount"))?;
        edit.amount = Some(amount);
    }
    if let Some(value) = object.get("tax_rate") {
        edit.tax_rate = Some(rules::parse_tax_rate(value)?);
    }
    if let Some(value) = object.get("tax2_rate") {
        edit.tax2_rate = Some(rules::parse_optional_tax_rate("tax2_rate", value)?);
    }
    if let Some(value) = object.get("tax2_compound") {
        edit.tax2_compound = Some(rules::parse_tax_bool("tax2_compound", value)?);
    }
    let view = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({
        "message": "Credit note updated successfully",
        "credit_note": view,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(
        json!({ "message": "Credit note deleted successfully" }),
    ))
}

pub async fn issue(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let view = c.write(move |tx| store::issue(tx, &user, id)).await?;
    Ok(Json(json!({
        "message": format!("Credit note {} issued.", view.note.credit_number),
        "credit_note": view,
    })))
}

pub async fn pdf_download(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    if !user.see_prices() {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You may not see prices, so the credit note PDF cannot be downloaded.",
        ));
    }
    let (bytes, number) = c
        .read(move |r| {
            let (note, inv) = store::visible(r, &user, id)?;
            let items = store::items(r, id)?;
            let tax_rows = rules::tax_lines(&note, &items, inv.decimals())?;
            let bytes = pdf::credit_note_pdf(r, &note, &inv, &items, &tax_rows)?;
            Ok((bytes, note.credit_number))
        })
        .await?;
    files::download(bytes, &format!("credit-note-{number}.pdf"))
}

pub async fn ubl_download(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    if !user.see_prices() {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You may not see prices, so the credit note UBL XML cannot be downloaded.",
        ));
    }
    let (bytes, number) = c
        .read(move |r| {
            let (note, inv) = store::visible(r, &user, id)?;
            let items = store::items(r, id)?;
            let text = xml::ubl_credit_note(r, &note, &inv, &items)?;
            Ok((text.into_bytes(), note.credit_number))
        })
        .await?;
    files::download(bytes, &format!("credit-note-{number}-ubl.xml"))
}

pub async fn fatturapa_download(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    if !user.see_prices() {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You may not see prices, so the credit note FatturaPA XML cannot be downloaded.",
        ));
    }
    let (bytes, filename) = c
        .read(move |r| {
            let (note, inv) = store::visible(r, &user, id)?;
            let items = store::items(r, id)?;
            let tax_rows = rules::tax_lines(&note, &items, inv.decimals())?;
            xml::fatturapa_credit_note(r, &note, &inv, &items, &tax_rows)
        })
        .await?;
    files::download(bytes, &filename)
}
