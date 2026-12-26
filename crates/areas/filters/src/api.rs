//! The doors of `filters`: saved filters of the signed-in person.

use serde::Deserialize;
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Json, ListQuery, Path, Query, Result};

use crate::store::{self, EditFilter, NewFilter};

#[derive(Debug, Deserialize)]
pub struct ScopeQuery {
    scope: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
pub struct SavedFilterInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    #[ts(type = "Record<string, unknown>")]
    pub payload: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub is_shared: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
pub struct SavedFilterChange {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub scope: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    #[ts(type = "Record<string, unknown>")]
    pub payload: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub is_shared: Option<bool>,
}

pub async fn list(
    c: Ctx,
    Query(mut query): Query<ListQuery>,
    Query(scope): Query<ScopeQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    // The old API door gave 50 a page by default.
    query.per_page = Some(query.per_page.unwrap_or(50));
    let page = c
        .read(move |r| store::page(r, &user, scope.scope.as_deref(), &query))
        .await?;
    let pages = (page.total + i64::from(page.per_page) - 1) / i64::from(page.per_page);
    let current = i64::from(page.page);
    let mut reply = page.also_as("filters")?;
    reply["pagination"] = json!({
        "page": current,
        "per_page": page.per_page,
        "total": page.total,
        "pages": pages,
        "has_next": current < pages,
        "has_prev": current > 1,
        "next_page": if current < pages { Some(current + 1) } else { None },
        "prev_page": if current > 1 { Some(current - 1) } else { None },
    });
    Ok(Json(reply))
}

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let filter = c.read(move |r| store::get_visible(r, &user, id)).await?;
    Ok(Json(json!({ "filter": filter })))
}

pub async fn create(
    c: Ctx,
    Json(input): Json<SavedFilterInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let filter = c
        .write(move |tx| {
            store::create(
                tx,
                &user,
                NewFilter {
                    name: input.name,
                    scope: input.scope,
                    payload: input.payload,
                    is_shared: input.is_shared,
                },
            )
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Saved filter created successfully",
            "filter": filter,
        })),
    ))
}

pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<SavedFilterChange>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    let edit = EditFilter {
        name: input.name,
        scope: input.scope,
        payload: input.payload,
        is_shared: input.is_shared,
    };
    let filter = c
        .write(move |tx| store::update(tx, &user, id, edit))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Saved filter updated successfully",
        "filter": filter,
    })))
}

pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete(tx, &user, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Saved filter deleted successfully",
    })))
}
