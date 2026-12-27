//! The doors of API keys: list, make, switch, revoke, rotate, delete and the scope list.
//! Old admin doors `/admin/api-tokens` become clear `/api/v1/` doors.

use serde::de;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, ListQuery, Path, Query, Result, User};

use crate::rules::{self, ScopeOption};
use crate::store::{self, ApiTokenRow};

fn opt_int_or_text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_i64()
            .map(Some)
            .ok_or_else(|| de::Error::custom("Enter a whole number.")),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() {
                Ok(None)
            } else {
                text.replace(',', ".")
                    .parse::<i64>()
                    .map(Some)
                    .map_err(|_| de::Error::custom("Enter a whole number."))
            }
        }
        _ => Err(de::Error::custom("Enter a whole number.")),
    }
}

fn scopes_or_text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(text)) => Ok(rules::split_scopes(&text)),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                let text = match item {
                    Value::String(s) => s,
                    Value::Number(n) => n.to_string(),
                    _ => return Err(de::Error::custom("Scopes must be names.")),
                };
                for scope in rules::split_scopes(&text) {
                    if !out.contains(&scope) {
                        out.push(scope);
                    }
                }
            }
            Ok(out)
        }
        _ => Err(de::Error::custom(
            "Scopes must be a list or a comma-separated text.",
        )),
    }
}

#[derive(Debug, Deserialize, TS)]
pub struct ApiTokenInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "opt_int_or_text")]
    #[ts(optional)]
    pub user_id: Option<i64>,
    #[serde(default, deserialize_with = "scopes_or_text")]
    pub scopes: Vec<String>,
    #[serde(default, deserialize_with = "opt_int_or_text")]
    #[ts(optional)]
    pub expires_days: Option<i64>,
}

#[derive(Debug, Serialize, TS)]
pub struct ApiTokenCreated {
    pub success: bool,
    pub message: String,
    /// Plain text of the key. Shown once; it is not stored.
    pub token: String,
    pub token_id: i64,
    pub api_token: ApiTokenRow,
}

#[derive(Debug, Serialize, TS)]
pub struct ScopesReply {
    pub scopes: Vec<ScopeOption>,
    pub valid: Option<bool>,
    pub invalid: Vec<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct ExpiringReply {
    pub tokens: Vec<ApiTokenRow>,
}

/// `GET /api/v1/api-tokens`: one page of keys.
pub async fn list(c: Ctx, Query(query): Query<ListQuery>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let hide_admin_owners = !actor.is_admin;
    let page = c
        .read(move |r| store::page(r, &query, hide_admin_owners))
        .await?;
    Ok(Json(page.also_as("tokens")?))
}

#[derive(Deserialize)]
pub struct ScopeQuery {
    scopes: Option<String>,
}

/// `GET /api/v1/api-tokens/scopes`: the scope list of the old screen. With `?scopes=...` it also
/// says whether a list is valid, as `validate_scopes`.
pub async fn scopes(Query(query): Query<ScopeQuery>) -> Result<Json<ScopesReply>> {
    let (valid, invalid) = match query.scopes.as_deref() {
        Some(raw) => {
            let (valid, invalid) = rules::validate_scopes(raw);
            (Some(valid), invalid)
        }
        None => (None, Vec::new()),
    };
    Ok(Json(ScopesReply {
        scopes: rules::scope_options(),
        valid,
        invalid,
    }))
}

#[derive(Deserialize)]
pub struct ExpiringQuery {
    days: Option<i64>,
}

/// `GET /api/v1/api-tokens/expiring?days=7`: active keys that end soon (`get_expiring_tokens`).
pub async fn expiring(c: Ctx, Query(query): Query<ExpiringQuery>) -> Result<Json<ExpiringReply>> {
    let actor = c.user()?;
    let hide_admin_owners = !actor.is_admin;
    let days = query.days.unwrap_or(7);
    let tokens = c
        .read(move |r| store::expiring(r, days, hide_admin_owners))
        .await?;
    Ok(Json(ExpiringReply { tokens }))
}

/// `POST /api/v1/api-tokens`: makes a key for a person. The plain text is in this reply only.
pub async fn create(
    c: Ctx,
    Json(input): Json<ApiTokenInput>,
) -> Result<(StatusCode, Json<ApiTokenCreated>)> {
    let actor = c.user()?;
    let created = c
        .write(move |tx| {
            let name = input
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .ok_or_else(|| Error::field("name", "Token name is required"))?
                .to_owned();
            let user_id = input
                .user_id
                .ok_or_else(|| Error::field("user_id", "User ID is required"))?;
            let raw_scopes = rules::join_scopes(&input.scopes);
            if raw_scopes.is_empty() {
                return Err(Error::field("scopes", "At least one scope is required"));
            }
            let target =
                User::load(tx, user_id)?.ok_or_else(|| Error::not_found("User not found"))?;
            let capped = rules::scopes_allowed_for_token_owner(&actor, &target, &raw_scopes)?;
            let description = input
                .description
                .map(|d| d.trim().to_owned())
                .filter(|d| !d.is_empty());
            // Days that were not sent come from the setting `api_token_default_expiry_days`
            // (0: no expiry); days sent as 0 still mean no expiry.
            let expires_days = match input.expires_days {
                Some(days) => Some(days),
                None => {
                    if tx
                        .registry()
                        .settings
                        .contains_key("api_token_default_expiry_days")
                    {
                        Some(
                            tx.setting::<i64>("api_token_default_expiry_days")
                                .unwrap_or(90),
                        )
                    } else {
                        None
                    }
                }
            };
            let expires_at = rules::expires_at(tx.now(), expires_days);
            let (row, plain) = store::create(
                tx,
                &actor,
                store::NewToken {
                    user_id: target.id,
                    name,
                    description,
                    scopes: capped,
                    expires_at,
                },
            )?;
            Ok(ApiTokenCreated {
                success: true,
                message: "API token created successfully".to_owned(),
                token: plain,
                token_id: row.id,
                api_token: row,
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `POST /api/v1/api-tokens/{id}/toggle`: switches a key on or off.
pub async fn toggle(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let row = c.write(move |tx| store::toggle(tx, &actor, id)).await?;
    let status = if row.is_active {
        "activated"
    } else {
        "deactivated"
    };
    Ok(Json(json!({
        "success": true,
        "message": format!("Token {status} successfully"),
        "is_active": row.is_active,
        "api_token": row,
    })))
}

/// `DELETE /api/v1/api-tokens/{id}`.
pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    c.write(move |tx| store::delete(tx, &actor, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Token deleted successfully",
    })))
}

/// `POST /api/v1/api-tokens/{id}/revoke`: the owner or an administrator stops a key.
pub async fn revoke(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let row = c.write(move |tx| store::revoke(tx, &actor, id)).await?;
    Ok(Json(json!({
        "success": true,
        "message": "Token revoked successfully",
        "api_token": row,
    })))
}

/// `POST /api/v1/api-tokens/{id}/rotate`: a new key with the same scopes replaces an own key.
pub async fn rotate(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    let rotated = c.write(move |tx| store::rotate(tx, &actor, id)).await?;
    let token = rotated.plain.clone();
    Ok(Json(json!({
        "success": true,
        "message": "Token rotated successfully",
        "new_token": rotated.plain,
        "token": token,
        "api_token": rotated.new_row,
        "old_token": rotated.old_row,
        "old_token_id": rotated.old_token_id,
        "new_token_id": rotated.new_token_id,
        "user_id": rotated.user_id,
    })))
}
