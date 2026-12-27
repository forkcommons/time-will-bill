//! The doors of the custom report builder, saved report views and public share links.

use std::collections::BTreeMap;

use serde::Deserialize;
use ts_rs::TS;
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Path, Query, Result};

use crate::rules;
use crate::store::{self, IterativeReports, ReportData, SavedView, ShareLinkView};

#[derive(Debug, Deserialize)]
pub struct FieldQuery {
    field_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PreviewBody {
    #[serde(default = "empty_object")]
    config: Value,
}

fn empty_object() -> Value {
    json!({})
}

#[derive(Debug, Deserialize)]
pub struct SaveBody {
    #[serde(default)]
    name: String,
    #[serde(default = "empty_object")]
    config: Value,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    view_id: Option<i64>,
    #[serde(default)]
    iterative_report_generation: Option<bool>,
    #[serde(default)]
    iterative_custom_field_name: Option<String>,
}

pub async fn options(c: Ctx) -> Result<Json<Value>> {
    c.user()?;
    let keys = c.read(store::custom_field_keys).await?;
    Ok(Json(json!({
        "data_sources": rules::data_sources(),
        "components": rules::components(),
        "custom_field_keys": keys,
        "scopes": rules::REPORT_SCOPES,
        "expiries": rules::SHARE_EXPIRIES,
        "limit": rules::REPORT_DATA_LIMIT,
    })))
}

/// Old POST `/reports/builder/save`.
pub async fn save(c: Ctx, Json(input): Json<SaveBody>) -> Result<Json<Value>> {
    let user = c.user()?;
    let iterative = input.iterative_report_generation.unwrap_or(false);
    let iterative_name = input.iterative_custom_field_name.clone();
    let (row, created) = c
        .write(move |tx| {
            store::save_view(
                tx,
                &user,
                store::SaveView {
                    id: input.view_id,
                    name: &input.name,
                    scope: input.scope.as_deref(),
                    config: &input.config,
                    iterative_report_generation: iterative,
                    iterative_custom_field_name: iterative_name.as_deref(),
                },
            )
        })
        .await?;
    let action = if created { "created" } else { "updated" };
    Ok(Json(json!({
        "success": true,
        "message": format!("Report {action} successfully"),
        "view_id": row.id,
        "action": action,
        "saved_view": row.to_view(),
    })))
}

#[derive(Debug, serde::Serialize, TS)]
pub struct SavedViewItem {
    pub view: SavedView,
    pub active_links: Vec<ShareLinkView>,
}

/// Old GET `/reports/builder/saved`.
pub async fn list_saved(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let (views, links): (Vec<SavedView>, BTreeMap<i64, Vec<ShareLinkView>>) = c
        .read(move |r| {
            let rows = store::saved_views_of_owner(r, user.id)?;
            let mut views = Vec::new();
            let mut links = BTreeMap::new();
            for row in rows {
                let active: Vec<ShareLinkView> = store::active_links(r, row.id)?
                    .iter()
                    .map(|l| store::link_view(l, None))
                    .collect();
                links.insert(row.id, active);
                views.push(row.to_view());
            }
            Ok((views, links))
        })
        .await?;
    let items: Vec<SavedViewItem> = views
        .into_iter()
        .map(|view| {
            let active_links = links.get(&view.id).cloned().unwrap_or_default();
            SavedViewItem { view, active_links }
        })
        .collect();
    Ok(Json(json!({ "saved_views": items })))
}

#[derive(Debug, serde::Serialize, TS)]
pub struct BuilderView {
    pub saved_view: SavedView,
    pub config: Value,
    pub report_data: Option<ReportData>,
    pub iterative: Option<IterativeReports>,
}

/// The report page data: old GET `/reports/builder/<id>` (with iterative generation when on).
pub async fn get_view(c: Ctx, Path(id): Path<i64>) -> Result<Json<BuilderView>> {
    let user = c.user()?;
    let reply = c
        .read(move |r| {
            let row = store::saved_view_for_read(r, &user, id)?;
            let config: Value =
                serde_json::from_str(&row.config_json).unwrap_or_else(|_| json!({}));
            let view = row.to_view();
            if row.iterative_report_generation
                && row
                    .iterative_custom_field_name
                    .as_deref()
                    .is_some_and(|n| !n.is_empty())
            {
                let iterative = store::iterative_report_data(r, &user, &row)?;
                Ok(BuilderView {
                    saved_view: view,
                    config,
                    report_data: None,
                    iterative: Some(iterative),
                })
            } else {
                let report_data = store::report_data(r, &user, &config)?;
                Ok(BuilderView {
                    saved_view: view,
                    config,
                    report_data: Some(report_data),
                    iterative: None,
                })
            }
        })
        .await?;
    Ok(Json(reply))
}

/// Old GET `/reports/builder/<id>/data`: the report data as JSON.
pub async fn report_data(c: Ctx, Path(id): Path<i64>) -> Result<Json<ReportData>> {
    let user = c.user()?;
    let data = c
        .read(move |r| {
            let row = store::saved_view_for_read(r, &user, id)?;
            let config: Value =
                serde_json::from_str(&row.config_json).unwrap_or_else(|_| json!({}));
            store::report_data(r, &user, &config)
        })
        .await?;
    Ok(Json(data))
}

/// Old POST `/reports/builder/preview`.
pub async fn preview(c: Ctx, Json(input): Json<PreviewBody>) -> Result<Json<Value>> {
    let user = c.user()?;
    let data = c
        .read(move |r| {
            rules::config_object(&input.config)?;
            store::report_data(r, &user, &input.config)
        })
        .await?;
    Ok(Json(json!({"success": true, "data": data})))
}

/// Delete a saved view.
pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::delete_view(tx, &user, id)).await?;
    Ok(Json(json!({"success": true})))
}

/// Old GET `/api/reports/builder/custom-field-values`.
pub async fn custom_field_values(c: Ctx, Query(q): Query<FieldQuery>) -> Result<Json<Value>> {
    c.user()?;
    let field = q
        .field_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::field("field_name", "field_name parameter is required"))?
        .to_owned();
    let name = field.clone();
    let values = c
        .read(move |r| store::custom_field_values(r, &name))
        .await?;
    Ok(Json(json!({
        "success": true,
        "field_name": field,
        "values": values,
    })))
}

#[derive(Debug, Deserialize)]
pub struct ShareBody {
    #[serde(default)]
    expiry: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

/// Old POST `/reports/builder/<id>/share` (and API v1 alias).
pub async fn create_share(
    c: Ctx,
    Path(view_id): Path<i64>,
    Json(input): Json<ShareBody>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let base: String = c
        .read(|r| Ok(r.setting::<String>("app_base_url").unwrap_or_default()))
        .await?;
    let link = c
        .write(move |tx| {
            store::create_link(
                tx,
                &user,
                view_id,
                input.expiry.as_deref(),
                input.password.as_deref(),
                Some(&base),
            )
        })
        .await?;
    let url = link.url.clone();
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "success": true,
            "message": "Share link created successfully",
            "link": link,
            "url": url,
        })),
    ))
}

/// Old DELETE `/reports/builder/<id>/share/<token>`.
pub async fn revoke_share(
    c: Ctx,
    Path((view_id, token)): Path<(i64, String)>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| store::revoke_link(tx, &user, view_id, &token))
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Share link revoked successfully",
    })))
}

/// Public metadata of a shared report (old GET `/reports/shared/<token>`).
/// `needs_password` is false when this browser already opened the link with its password.
pub async fn shared_meta(
    c: Ctx,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let link = c
        .read(move |r| {
            let token = token.clone();
            store::resolve_token(r, &token)
        })
        .await?;
    let link = match link {
        Err(reason) => return Err(Error::not_found(reason)),
        Ok(link) => link,
    };
    let mut needs_password = link.requires_password();
    if needs_password {
        let cookie = cookie_value(&headers, &share_cookie_name(link.id)).unwrap_or_default();
        let link_id = link.id;
        needs_password = !c
            .read(move |r| store::has_access(r, link_id, &cookie))
            .await?;
    }
    Ok(Json(json!({
        "token": link.token,
        "report_name": link.report_name,
        "requires_password": link.requires_password(),
        "needs_password": needs_password,
        "expires_at": link.expires_at,
    })))
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

fn share_cookie_name(link_id: i64) -> String {
    format!("twb_share_{link_id}")
}

#[derive(Debug, Deserialize)]
pub struct VerifyBody {
    #[serde(default)]
    password: String,
}

/// Old POST `/reports/shared/<token>/verify`: check the password and open the link in this browser.
pub async fn shared_verify(
    c: Ctx,
    Path(token): Path<String>,
    Json(body): Json<VerifyBody>,
) -> Result<Response> {
    let link = c
        .read(move |r| {
            let token = token.clone();
            store::resolve_token(r, &token)
        })
        .await?;
    let link = match link {
        Err(reason) => return Err(Error::not_found(reason)),
        Ok(link) => link,
    };
    if !link.check_password(Some(&body.password)) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Invalid password",
        ));
    }
    let link_id = link.id;
    let secret = c
        .write(move |tx| store::grant_access(tx, link_id, 86_400))
        .await?;
    let cookie = format!(
        "{}={secret}; Path=/; HttpOnly; SameSite=Lax; Max-Age=86400",
        share_cookie_name(link.id)
    );
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({"success": true})),
    )
        .into_response())
}

/// Old GET `/api/reports/shared/<token>/data`: JSON report data for a shared link, no sign-in.
pub async fn shared_data(
    c: Ctx,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let token_for_read = token.clone();
    let link = c
        .read(move |r| store::resolve_token(r, &token_for_read))
        .await?;
    let link = match link {
        Err(reason) => return Err(Error::not_found(reason)),
        Ok(link) => link,
    };
    if link.requires_password() {
        let cookie = cookie_value(&headers, &share_cookie_name(link.id)).unwrap_or_default();
        let link_id = link.id;
        let allowed = c
            .read(move |r| store::has_access(r, link_id, &cookie))
            .await?;
        if !allowed {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Password required",
            ));
        }
    }
    let link_id = link.id;
    let data = c
        .read(move |r| {
            let user = store::link_viewer(r, &link)?;
            let report = store::report_data(r, &user, &link.get_config())?;
            let mut value = serde_json::to_value(report)?;
            r.hide_money(&mut value, &user);
            Ok(value)
        })
        .await?;
    c.write(move |tx| {
        if let Some(mut stored) = store::link_by_id(tx, link_id)? {
            store::record_access(tx, &mut stored)?;
        }
        Ok(())
    })
    .await?;
    Ok(Json(data))
}
