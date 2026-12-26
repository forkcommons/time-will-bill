//! The doors of the bank area: the reconciliation queue, the statement import, confirm and ignore.
//! The old program had page routes only (`/payments/reconciliation`), so these are the new
//! `/api/v1/` doors for the same actions.

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::Value;
use twb_core::{Ctx, Error, Json, Path, Query, Result, Upload};

use crate::rules;
use crate::store::{self, ConfirmReply, IgnoreReply, ImportReply, QueueReply};

#[derive(Debug, Deserialize)]
pub struct QueueQuery {
    /// `pending` (the default), `matched`, `ignored`, or empty for all.
    status: Option<String>,
}

/// `GET /api/v1/bank/transactions?status=pending`.
pub async fn list(c: Ctx, Query(query): Query<QueueQuery>) -> Result<Json<QueueReply>> {
    let _user = c.user()?;
    let status = query.status.unwrap_or_else(|| "pending".to_owned());
    let wanted = if status.trim().is_empty() {
        None
    } else {
        Some(status)
    };
    let reply = c.read(move |r| store::queue(r, wanted.as_deref())).await?;
    Ok(Json(reply))
}

/// `POST /api/v1/bank/import`: a statement file (`statement`) and an optional `account_label`.
pub async fn import(c: Ctx, upload: Upload) -> Result<(StatusCode, Json<ImportReply>)> {
    let _user = c.user()?;
    let Some(file) = upload
        .files
        .iter()
        .find(|f| f.field == "statement")
        .or_else(|| upload.files.first())
    else {
        return Err(Error::field("statement", "Please choose a statement file"));
    };
    if file.name.trim().is_empty() {
        return Err(Error::field("statement", "Please choose a statement file"));
    }
    let account_label = upload
        .fields
        .get("account_label")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let content = rules::decode_statement(&file.bytes);
    let rows = if rules::is_camt053(&file.name, &content) {
        let today = c.read(|r| r.today()).await?;
        rules::parse_camt053(&content, account_label.as_deref(), today)?
    } else {
        rules::parse_csv(&content, account_label.as_deref())?
    };
    if rows.is_empty() {
        return Ok((
            StatusCode::OK,
            Json(ImportReply {
                success: true,
                message: "No transactions found in file".to_owned(),
                imported: 0,
                transactions: Vec::new(),
            }),
        ));
    }
    let count = rows.len();
    let transactions = c.write(move |tx| store::import_rows(tx, rows)).await?;
    Ok((
        StatusCode::CREATED,
        Json(ImportReply {
            success: true,
            message: format!("{count} transactions imported"),
            imported: count as i64,
            transactions,
        }),
    ))
}

fn int_or_text<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<i64>, D::Error> {
    use serde::de::Error as _;
    let value = Value::deserialize(d)?;
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| D::Error::custom("Enter a whole number.")),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| D::Error::custom("Enter a whole number.")),
        _ => Err(D::Error::custom("Enter a whole number.")),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConfirmInput {
    #[serde(default, deserialize_with = "int_or_text")]
    invoice_id: Option<i64>,
}

/// `POST /api/v1/bank/transactions/{id}/confirm`: the bill to pay with this bank line.
pub async fn confirm(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<ConfirmInput>,
) -> Result<Json<ConfirmReply>> {
    let user = c.user()?;
    let invoice_id = input
        .invoice_id
        .ok_or_else(|| Error::field("invoice_id", "Invoice is required"))?;
    let reply = c
        .write(move |tx| store::confirm_match(tx, &user, id, invoice_id))
        .await?;
    Ok(Json(reply))
}

/// `POST /api/v1/bank/transactions/{id}/ignore`.
pub async fn ignore(c: Ctx, Path(id): Path<i64>) -> Result<Json<IgnoreReply>> {
    let _user = c.user()?;
    let reply = c.write(move |tx| store::ignore_transaction(tx, id)).await?;
    Ok(Json(reply))
}
