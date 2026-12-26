//! The doors of the reminder policies (the old admin screens at `/admin/reminder-policies`, now
//! under `/api/v1/`).

use serde_json::{Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::{Ctx, Error, Json, Path, Result};

use crate::store;

fn object(body: &Value) -> Result<()> {
    if body.is_object() {
        Ok(())
    } else {
        Err(Error::invalid("Invalid input"))
    }
}

pub async fn list(c: Ctx) -> Result<Json<Value>> {
    let policies = c.read(store::list_policies).await?;
    Ok(Json(json!({
        "policies": policies,
        "reminder_policies": policies,
    })))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let policy = c.read(move |r| store::get_policy(r, id)).await?;
    Ok(Json(json!({ "policy": policy })))
}

pub async fn create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    object(&body)?;
    let policy = c.write(move |tx| store::create_policy(tx, &body)).await?;
    let message = format!("Reminder policy '{}' created.", policy.name);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "message": message, "policy": policy })),
    ))
}

pub async fn update(c: Ctx, Path(id): Path<i64>, Json(body): Json<Value>) -> Result<Json<Value>> {
    object(&body)?;
    let policy = c
        .write(move |tx| store::update_policy(tx, id, &body))
        .await?;
    let message = format!("Reminder policy '{}' updated.", policy.name);
    Ok(Json(json!({ "message": message, "policy": policy })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let old = c.write(move |tx| store::delete_policy(tx, id)).await?;
    let message = format!("Reminder policy '{}' deleted.", old.name);
    Ok(Json(json!({ "message": message })))
}
