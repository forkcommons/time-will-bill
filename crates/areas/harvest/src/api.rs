//! The doors of the Harvest move-in page.

use serde::Deserialize;
use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::serde_json::Value;
use twb_core::{Ctx, Error, Json, Result};

use crate::jobs;

#[derive(Debug, Deserialize)]
pub struct FetchInput {
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
}

fn with_job_error(error: Error) -> Error {
    error.with("ok", false).with("started", false)
}

fn job_status_code(reply: &Value) -> StatusCode {
    if reply.get("status").and_then(Value::as_str) == Some("failed")
        && reply.get("started").and_then(Value::as_bool) == Some(false)
    {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    }
}

/// `GET /api/v1/harvest-move-in/status` and the old `GET /api/harvest-move-in/status`.
pub async fn status(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let mut reply = jobs::status_reply(&c.app)?;
    if !user.see_prices() {
        reply.hide_prices();
    }
    let mut value = serde_json::to_value(reply)?;
    if !user.see_prices() {
        jobs::null_keys(&mut value, &["total"]);
    }
    Ok(Json(value))
}

/// `POST /api/v1/harvest-move-in/fetch`: copy the Harvest data with the account number and token.
pub async fn fetch(c: Ctx, Json(input): Json<FetchInput>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let account_id = input.account_id.unwrap_or_default();
    let token = input.token.unwrap_or_default();
    let reply = jobs::start_fetch(&c.app, user.id, &account_id, &token, user.see_prices())
        .map_err(with_job_error)?;
    Ok((job_status_code(&reply), Json(reply)))
}

/// `POST /api/v1/harvest-move-in/check`.
pub async fn check(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let reply = jobs::start_check(&c.app, user.id, user.see_prices()).map_err(with_job_error)?;
    Ok((job_status_code(&reply), Json(reply)))
}

/// `POST /api/v1/harvest-move-in/load`.
pub async fn load(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let reply = jobs::start_load(&c.app, user.id, user.see_prices()).map_err(with_job_error)?;
    Ok((job_status_code(&reply), Json(reply)))
}

/// `POST /api/v1/harvest-move-in/retry-files`.
pub async fn retry_files(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let reply = jobs::retry_files(&c.app, user.id, user.see_prices()).map_err(with_job_error)?;
    Ok((job_status_code(&reply), Json(reply)))
}

/// `POST /api/v1/harvest-move-in/start-over`.
pub async fn start_over(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let _user = c.user()?;
    let reply = jobs::start_over(&c.app).map_err(with_job_error)?;
    Ok((StatusCode::OK, Json(reply)))
}

/// `GET /api/v1/harvest-move-in/bill-pdfs.zip`: all old bill PDFs in one ZIP.
pub async fn bill_pdfs(c: Ctx) -> Result<Response> {
    let _user = c.user()?;
    match jobs::build_bill_pdf_zip(&c.app)? {
        Some(bytes) => twb_core::files::download(bytes, "harvest-bill-pdfs.zip"),
        None => Err(Error::not_found("There are no bill PDFs to download.")),
    }
}

/// `POST /api/import/harvest`: the old import is gone.
pub async fn old_import(c: Ctx) -> Result<Response> {
    let _user = c.user()?;
    let error = Error::new(
        StatusCode::GONE,
        "gone",
        "This old import is gone. An administrator can use the page Move in from Harvest instead.",
    );
    Ok(error.into_response())
}

use twb_core::axum::response::IntoResponse;
