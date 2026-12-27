//! The doors of the links area: integrations management, OAuth, connectors, ActivityWatch,
//! payroll templates and payroll push.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use twb_core::axum::body::Bytes;
use twb_core::axum::http::{HeaderMap, StatusCode, header};
use twb_core::axum::response::{IntoResponse, Response};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Ctx, Date, Error, Json, Path, Query, Result, User};

use crate::activitywatch;
use crate::email;
use crate::github;
use crate::payroll::{self, TemplateInput};
use crate::providers::{self, ConfigField};
use crate::slack;
use crate::store::{self, Credentials, Integration, NewCredentials};
use crate::sync;
use crate::webhooks;

// ---------------------------------------------------------------------------- list and admin views

pub async fn list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let (integrations, projects) = {
        let user = user.clone();
        c.read(move |r| {
            let list = store::list(r, &user, false)?;
            let scope = user.scope(r)?;
            let mut q = r.prepare(&format!(
                "SELECT id, name FROM projects WHERE status = 'active' AND {} ORDER BY name COLLATE NOCASE",
                scope.projects("id")
            ))?;
            let rows = q.query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)?})))?;
            let projects = rows.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((list, projects))
        })
        .await?
    };
    Ok(Json(json!({
        "integrations": integrations,
        "providers": providers::all_summaries(),
        "projects": projects,
        "is_admin": user.is_admin,
    })))
}

pub async fn provider_list(c: Ctx) -> Result<Json<Value>> {
    c.user()?;
    Ok(Json(json!({"providers": providers::all_summaries()})))
}

pub async fn health(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let rows = {
        let user = user.clone();
        c.read(move |r| {
            let all = store::list(r, &user, true)?;
            let mut out = Vec::new();
            for integration in all {
                let info = store::credential_info(r, integration.id)?;
                out.push(json!({
                    "integration": integration,
                    "has_credentials": info.as_ref().map(|i| i.has_access_token || i.has_refresh_token).unwrap_or(false),
                    "token_expires_at": info.as_ref().and_then(|i| i.expires_at),
                    "token_is_expired": info.as_ref().map(|i| i.is_expired).unwrap_or(false),
                    "token_needs_refresh": info.as_ref().map(|i| i.needs_refresh).unwrap_or(false),
                }));
            }
            Ok(out)
        })
        .await?
    };
    Ok(Json(json!({"rows": rows})))
}

pub async fn sync_errors(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let errors = c.read(|r| store::unresolved_sync_errors(r, 200)).await?;
    Ok(Json(json!({"errors": errors})))
}

pub async fn resolve_sync_error(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    c.write(move |tx| {
        let old = store::sync_error(tx, id)?;
        let now = tx.now();
        tx.execute(
            "UPDATE integration_sync_errors SET resolved = 1, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        let new = store::sync_error(tx, id)?;
        tx.log(
            twb_core::Change::updated("integration_sync_error", id, old.entity_type.clone())
                .before(&old)
                .after(&new),
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(
        json!({"success": true, "message": "Error marked resolved"}),
    ))
}

pub async fn retry_sync_error(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let old = c
        .write(move |tx| {
            let old = store::sync_error(tx, id)?;
            let now = tx.now();
            tx.execute(
                "UPDATE integration_sync_errors SET retry_count = retry_count + 1, last_retry_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            Ok(old)
        })
        .await?;
    let integration = {
        let connector = old.connector.clone();
        c.read(move |r| {
            let id: Option<i64> = r
                .query_row(
                    "SELECT id FROM integrations WHERE provider = ?1 AND is_active = 1 ORDER BY id LIMIT 1",
                    [&connector],
                    |x| x.get(0),
                )
                .optional()?;
            let found: Option<Integration> = match id {
                Some(iid) => store::find_opened(r, iid)?,
                None => None,
            };
            Ok(found)
        })
        .await?
    };
    let Some(integration) = integration else {
        return Ok(Json(
            json!({"success": false, "message": "Connector unavailable"}),
        ));
    };
    let result = sync::run(&c.app, &integration, "incremental").await;
    if result.success && result.errors.is_empty() {
        c.write(move |tx| {
            tx.execute(
                "UPDATE integration_sync_errors SET resolved = 1, updated_at = ?2 WHERE id = ?1",
                params![id, tx.now()],
            )?;
            Ok(())
        })
        .await?;
        Ok(Json(json!({"success": true, "message": "Retry triggered"})))
    } else {
        let message = if result.errors.is_empty() {
            result.message
        } else {
            result.errors.join("; ")
        };
        Ok(Json(json!({"success": false, "message": message})))
    }
}

// ---------------------------------------------------------------------------- one integration

pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let (integration, events, credentials) = c
        .read(move |r| {
            let integration = store::visible(r, &user_c, id)?;
            let events = store::events(r, id, 50)?;
            let credentials = store::credential_info(r, id)?;
            Ok((integration, events, credentials))
        })
        .await?;
    let schema = providers::config_schema(&integration.provider);
    Ok(Json(json!({
        "integration": integration,
        "events": events,
        "credentials": credentials,
        "schema": schema,
    })))
}

pub async fn test_integration(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let (integration, creds) = c
        .read(move |r| {
            let integration = store::visible_opened(r, &user_c, id)?;
            let creds = store::credentials(r, id)?;
            Ok((integration, creds))
        })
        .await?;
    let result = providers::test_connection(&c.app, &integration, creds.as_ref())
        .await
        .unwrap_or_else(|e| {
            providers::TestResult::failed(format!("Connection test failed: {}", e.message))
        });
    let integration_id = integration.id;
    let success = result.success;
    let message = result.message.clone();
    c.write(move |tx| {
        store::log_event(
            tx,
            integration_id,
            "test_connection",
            success,
            Some(&message),
            json!({}),
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(json!(result)))
}

pub async fn sync_integration(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let integration = c
        .read(move |r| store::visible_opened(r, &user_c, id))
        .await?;
    let result = sync::run(&c.app, &integration, "full").await;
    let integration_id = integration.id;
    let result_c = result.clone();
    c.write(move |tx| store::finish_sync(tx, integration_id, &result_c, "manual"))
        .await?;
    Ok(Json(json!(result)))
}

pub async fn reset_integration(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let integration = c.read(move |r| store::visible(r, &user_c, id)).await?;
    if integration.is_global && !user.is_admin {
        return Err(Error::forbidden());
    }
    let integration_id = integration.id;
    let updated = c
        .write(move |tx| {
            store::clear_credentials(tx, integration_id)?;
            let now = tx.now();
            tx.execute(
                "UPDATE integrations SET config = '{}', is_active = 0, last_sync_at = NULL,
                     last_sync_status = NULL, last_error = NULL, updated_at = ?2 WHERE id = ?1",
                params![integration_id, now],
            )?;
            tx.log(
                twb_core::Change::updated("integration", integration_id, &integration.name)
                    .describe("Integration reset")
                    .before(&integration),
            )?;
            tx.event(
                "integration.updated",
                json!({"id": integration_id, "integration_id": integration_id, "provider": integration.provider, "action": "reset"}),
            )?;
            store::find(tx, integration_id)
        })
        .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Integration reset successfully. You can now reconfigure it.",
        "integration": updated,
    })))
}

pub async fn delete_integration(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let integration = c.read(move |r| store::visible(r, &user_c, id)).await?;
    if integration.is_global && !user.is_admin {
        return Err(Error::forbidden());
    }
    let integration_id = integration.id;
    c.write(move |tx| {
        let fresh = store::find(tx, integration_id)?
            .ok_or_else(|| Error::not_found("Integration not found"))?;
        if fresh.is_global && !user.is_admin {
            return Err(Error::forbidden());
        }
        tx.execute("DELETE FROM integration_credentials WHERE integration_id = ?1", [integration_id])?;
        tx.execute("DELETE FROM integration_events WHERE integration_id = ?1", [integration_id])?;
        tx.execute("DELETE FROM integrations WHERE id = ?1", [integration_id])?;
        tx.log(
            twb_core::Change::deleted("integration", integration_id, &fresh.name)
                .before(&fresh)
                .describe("Integration deleted"),
        )?;
        tx.event(
            "integration.deleted",
            json!({"id": integration_id, "integration_id": integration_id, "provider": fresh.provider}),
        )?;
        Ok(())
    })
    .await?;
    Ok(Json(
        json!({"success": true, "message": "Integration deleted successfully."}),
    ))
}

pub async fn download_export(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let user = c.user()?;
    let user_c = user.clone();
    let integration = c
        .read(move |r| store::visible_opened(r, &user_c, id))
        .await?;
    let filename = integration
        .config
        .get("last_export_filename")
        .and_then(Value::as_str)
        .unwrap_or("export.bin")
        .to_owned();
    if let Some(path) = integration
        .config
        .get("last_export_path")
        .and_then(Value::as_str)
        && !path.is_empty()
        && let Ok(response) = c.app.files().download(path, &filename).await
    {
        return Ok(response);
    }
    if let Some(content) = integration
        .config
        .get("last_export_content")
        .and_then(Value::as_str)
    {
        return twb_core::files::download(content.as_bytes().to_vec(), &filename);
    }
    Err(Error::not_found(
        "No export available yet. Run Sync Now first.",
    ))
}

// ---------------------------------------------------------------------------- OAuth connect and callback

fn is_oauth_provider(provider: &str) -> bool {
    matches!(
        providers::summary(provider).map(|p| p.auth_kind),
        Some(k) if k == "oauth" || k == "trello"
    )
}

fn integration_for_provider(
    r: &twb_core::Reader,
    user: &User,
    provider: &str,
) -> Result<Option<Integration>> {
    let is_global = !store::is_per_user(provider);
    store::find_by_provider(
        r,
        provider,
        if is_global { None } else { Some(user.id) },
        is_global,
    )
}

pub async fn connect(c: Ctx, Path(provider): Path<String>) -> Result<Json<Value>> {
    let user = c.user()?;
    let Some(info) = providers::summary(&provider) else {
        return Err(Error::not_found("Integration provider not available."));
    };
    if !is_oauth_provider(&provider) {
        return Ok(Json(json!({
            "authorization_url": null,
            "manage_url": format!("/integrations/{provider}/manage"),
            "message": "This integration does not use an OAuth sign-in.",
        })));
    }
    if provider == "trello" {
        if !user.is_admin {
            return Err(Error::forbidden());
        }
        return Ok(Json(json!({
            "authorization_url": null,
            "manage_url": format!("/integrations/{provider}/manage"),
            "message": "Trello integration must be configured by an administrator in the manage page.",
        })));
    }
    let is_global = info.is_global;
    if is_global && !user.is_admin {
        let existing = {
            let user_c = user.clone();
            let provider_c = provider.clone();
            c.read(move |r| integration_for_provider(r, &user_c, &provider_c))
                .await?
        };
        if existing.is_none() {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Only administrators can set up global integrations.",
            ));
        }
    }
    let user_id = user.id;
    let provider_c = provider.clone();
    let display = info.display_name.clone();
    let integration_id = c
        .write(move |tx| {
            let row = store::ensure(tx, &provider_c, &display, Some(user_id), is_global)?;
            Ok(row.id)
        })
        .await?;
    let state = twb_core::auth::random_token();
    let now = c.app.now();
    let integration = c
        .write({
            let state = state.clone();
            move |tx| {
                let current = store::find_opened(tx, integration_id)?
                    .ok_or_else(|| Error::not_found("Integration not found"))?;
                let mut cfg = current.config.clone();
                if !cfg.is_object() {
                    cfg = json!({});
                }
                if let Some(map) = cfg.as_object_mut() {
                    map.insert("oauth_state".to_owned(), Value::String(state.clone()));
                    map.insert(
                        "oauth_state_timestamp".to_owned(),
                        Value::String(now.to_string()),
                    );
                }
                store::save_config(tx, integration_id, &cfg)?;
                Ok(current)
            }
        })
        .await?;
    let base = providers::app_base(&c.app).await;
    let redirect_uri = format!("{base}/api/v1/integrations/{provider}/callback");
    let url = c
        .read({
            let provider = provider.clone();
            let redirect_uri = redirect_uri.clone();
            let state = state.clone();
            move |r| providers::authorization_url(r, &provider, &integration, &redirect_uri, &state)
        })
        .await?;
    Ok(Json(json!({
        "authorization_url": url,
        "redirect_uri": redirect_uri,
        "state": state,
    })))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    #[serde(rename = "realmId")]
    realm_id: Option<String>,
}

fn redirect_to(location: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, location.to_owned())]).into_response()
}

pub async fn callback(
    c: Ctx,
    Path(provider): Path<String>,
    Query(query): Query<CallbackQuery>,
) -> Result<Response> {
    let user = c.user()?;
    if let Some(error) = query.error.as_deref().filter(|e| !e.is_empty()) {
        return Ok(redirect_to(&format!(
            "/integrations?error={}",
            providers::url_encode(error)
        )));
    }
    let Some(code) = query.code.clone().filter(|s| !s.is_empty()) else {
        return Ok(redirect_to(
            "/integrations?error=Authorization%20code%20not%20received.",
        ));
    };
    let is_global = !store::is_per_user(&provider);
    let user_c = user.clone();
    let provider_c = provider.clone();
    let integration = c
        .read(move |r| {
            store::find_by_provider(
                r,
                &provider_c,
                if is_global { None } else { Some(user_c.id) },
                is_global,
            )
        })
        .await?;
    let Some(integration) = integration else {
        return Ok(redirect_to(
            "/integrations?error=Integration%20not%20found.",
        ));
    };
    let expected = {
        let integration_c = integration.clone();
        c.read(move |r| providers::oauth_state(r, &integration_c))
            .await?
    };
    let state = query.state.clone().unwrap_or_default();
    let now = c.app.now();
    let valid = match &expected {
        Some((stored, at)) => {
            !stored.is_empty() && *stored == state && now.seconds_since(*at) < 600
        }
        None => false,
    };
    if !valid {
        return Ok(redirect_to(
            "/integrations?error=Invalid%20state%20parameter.%20Please%20try%20connecting%20again.",
        ));
    }
    // Clear the state before exchanging (as the old route did).
    {
        let integration_c = integration.clone();
        c.write(move |tx| providers::clear_oauth_state(tx, &integration_c))
            .await?;
    }
    let base = providers::app_base(&c.app).await;
    let redirect_uri = format!("{base}/api/v1/integrations/{provider}/callback");
    let exchange =
        providers::exchange_code(&c.app, &provider, &integration, &code, &redirect_uri).await;
    let mut tokens = match exchange {
        Ok(t) => t,
        Err(e) => {
            let integration_id = integration.id;
            let provider_c = provider.clone();
            let message = e.message.clone();
            if let Err(e) = c
                .write(move |tx| {
                    store::log_event(
                        tx,
                        integration_id,
                        "oauth_callback",
                        false,
                        Some(&message),
                        json!({"provider": provider_c}),
                    )?;
                    Ok(())
                })
                .await
            {
                tracing::warn!("the failed OAuth callback was not logged: {e}");
            }
            return Ok(redirect_to(
                "/integrations?error=Error%20connecting%20integration.%20Please%20try%20again.",
            ));
        }
    };
    if provider == "quickbooks"
        && let Some(realm) = query.realm_id.clone().filter(|r| !r.is_empty())
    {
        tokens.realm_id = Some(realm);
    }
    let integration_id = integration.id;
    let provider_saved = provider.clone();
    let saved = c
        .write(move |tx| {
            let current = store::find_opened(tx, integration_id)?
                .ok_or_else(|| Error::not_found("Integration not found"))?;
            providers::save_tokens(tx, &current, tokens)?;
            let reopened = store::find_opened(tx, integration_id)?
                .ok_or_else(|| Error::not_found("Integration not found"))?;
            store::log_event(
                tx,
                integration_id,
                "oauth_callback",
                true,
                Some("Integration connected"),
                json!({"provider": provider_saved}),
            )?;
            Ok(reopened)
        })
        .await;
    let Ok(connected) = saved else {
        return Ok(redirect_to(
            "/integrations?error=Could%20not%20save%20credentials.",
        ));
    };
    // Test connection right after connecting, as the old route did.
    let creds = c
        .read({
            let id = integration_id;
            move |r| store::credentials(r, id)
        })
        .await?;
    let test = providers::test_connection(&c.app, &connected, creds.as_ref())
        .await
        .unwrap_or_else(|e| providers::TestResult::failed(e.message));
    let integration_id_c = integration_id;
    let success = test.success;
    let message = test.message.clone();
    c.write(move |tx| {
        store::log_event(
            tx,
            integration_id_c,
            "test_connection",
            success,
            Some(&message),
            json!({}),
        )?;
        store::set_active(
            tx,
            integration_id_c,
            true,
            if success { None } else { Some(&message) },
        )
    })
    .await?;
    Ok(redirect_to(&format!("/integrations?connected={provider}")))
}

// ---------------------------------------------------------------------------- manage and wizard

pub async fn manage_get(c: Ctx, Path(provider): Path<String>) -> Result<Json<Value>> {
    let user = c.user()?;
    let Some(info) = providers::summary(&provider) else {
        return Err(Error::not_found("Integration provider not available."));
    };
    let is_global = info.is_global;
    let user_c = user.clone();
    let provider_c = provider.clone();
    let integration = c
        .read(move |r| integration_for_provider(r, &user_c, &provider_c))
        .await?;
    let credentials = if user.is_admin {
        c.read({
            let provider = provider.clone();
            move |r| store::extra_credential_settings(r, &provider)
        })
        .await?
    } else {
        json!({})
    };
    let integration = integration.map(|i| {
        let (clean, _) = store::clean_config(&i.config);
        let mut view = i;
        view.config = clean;
        view
    });
    let users = if user.is_admin {
        c.read(|r| {
            let mut q = r.prepare(
                "SELECT id, username, coalesce(nullif(full_name, ''), username)
                 FROM users WHERE is_active = 1 ORDER BY username",
            )?;
            let rows = q.query_map([], |x| {
                Ok(json!({
                    "id": x.get::<_, i64>(0)?,
                    "username": x.get::<_, String>(1)?,
                    "name": x.get::<_, String>(2)?,
                }))
            })?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?
    } else {
        Vec::new()
    };
    let base = providers::app_base(&c.app).await;
    let linear_key_set = if provider == "linear" {
        integration
            .as_ref()
            .map(|i| i.has_credentials)
            .unwrap_or(false)
    } else {
        false
    };
    Ok(Json(json!({
        "provider": provider,
        "display_name": info.display_name,
        "description": info.description,
        "icon": info.icon,
        "auth_kind": info.auth_kind,
        "is_global": is_global,
        "has_setup_wizard": info.has_setup_wizard,
        "integration": integration,
        "config_schema": providers::config_schema(&provider),
        "credentials": credentials,
        "linear_api_key_set": linear_key_set,
        "redirect_uri": format!("{base}/api/v1/integrations/{provider}/callback"),
        "can_edit_credentials": user.is_admin,
        "users": users,
    })))
}

fn bool_from_value(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_i64().unwrap_or(0) != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Some(true),
            "false" | "0" | "off" | "no" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn apply_config_fields(
    schema: &providers::ConfigSchema,
    body: &Value,
    existing: &Value,
) -> Result<Value> {
    let mut config = existing.clone();
    if !config.is_object() {
        config = json!({});
    }
    let map = body.as_object().cloned().unwrap_or_default();
    let target = config.as_object_mut().expect("object");
    for field in &schema.fields {
        if !map.contains_key(&field.name) {
            continue;
        }
        let value = &map[&field.name];
        let kind = field.kind.as_str();
        match kind {
            "boolean" => {
                target.insert(
                    field.name.clone(),
                    Value::Bool(bool_from_value(value).unwrap_or(false)),
                );
            }
            "array" => {
                let chosen: Vec<String> = match value {
                    Value::Array(list) => list
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_owned()))
                        .filter(|s| !s.is_empty())
                        .collect(),
                    Value::String(s) => s
                        .split(',')
                        .map(|p| p.trim().to_owned())
                        .filter(|p| !p.is_empty())
                        .collect(),
                    _ => Vec::new(),
                };
                if chosen.is_empty() {
                    target.insert(field.name.clone(), field.default.clone());
                } else {
                    target.insert(field.name.clone(), json!(chosen));
                }
            }
            "number" => {
                let text = match value {
                    Value::Number(n) => Some(n.to_string()),
                    Value::String(s) => Some(s.trim().to_owned()),
                    Value::Null => None,
                    _ => None,
                };
                match text.as_deref() {
                    Some("") | None => {
                        if field.required {
                            return Err(Error::field(
                                field.name.clone(),
                                format!("{} is required", field.label),
                            ));
                        }
                        target.insert(field.name.clone(), Value::Null);
                    }
                    Some(text) => {
                        let parsed: i64 = text.parse().map_err(|_| {
                            Error::field(
                                field.name.clone(),
                                format!("Invalid number for field {}", field.label),
                            )
                        })?;
                        target.insert(field.name.clone(), json!(parsed));
                    }
                }
            }
            "json" => {
                // A screen can send the value already parsed (structured form fields), or as
                // JSON text for the old form and API callers.
                if let Some(text) = value.as_str() {
                    let text = text.trim();
                    if text.is_empty() {
                        target.insert(field.name.clone(), Value::Null);
                    } else {
                        let parsed: Value = serde_json::from_str(text).map_err(|_| {
                            Error::field(
                                field.name.clone(),
                                format!("Invalid JSON for field {}", field.label),
                            )
                        })?;
                        target.insert(field.name.clone(), parsed);
                    }
                } else {
                    target.insert(field.name.clone(), value.clone());
                }
            }
            "select" | "password" | "text" | "url" => {
                let text = value.as_str().map(str::trim).unwrap_or("").to_owned();
                if text.is_empty() {
                    if field.required {
                        return Err(Error::field(
                            field.name.clone(),
                            format!("{} is required", field.label),
                        ));
                    }
                    if matches!(kind, "select") {
                        target.insert(field.name.clone(), field.default.clone());
                    }
                    continue;
                }
                target.insert(field.name.clone(), Value::String(text));
            }
            _ => {
                let text = value.as_str().map(str::trim).unwrap_or("").to_owned();
                if !text.is_empty() {
                    target.insert(field.name.clone(), Value::String(text));
                }
            }
        }
    }
    Ok(config)
}

fn form_text(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn save_provider_credentials(
    tx: &twb_core::Tx,
    user: &User,
    provider: &str,
    body: &Value,
    integration: &Integration,
) -> Result<Option<String>> {
    let id_key = format!("{provider}_client_id");
    let secret_key = format!("{provider}_client_secret");
    if provider == "trello" {
        let api_key = form_text(body, "trello_api_key").or_else(|| form_text(body, &id_key));
        let api_secret =
            form_text(body, "trello_api_secret").or_else(|| form_text(body, &secret_key));
        let existing = store::settings_credentials(tx, "trello")?;
        let Some(api_key) = api_key else {
            return Err(Error::field(
                "trello_api_key",
                "Trello API Key is required.",
            ));
        };
        if existing.1.is_empty() && api_secret.is_none() {
            return Err(Error::field(
                "trello_api_secret",
                "Trello API Secret is required for new setup.",
            ));
        }
        store::save_settings_credentials(tx, "trello", Some(&api_key), api_secret.as_deref())?;
        if let Some(token) = form_text(body, "trello_token") {
            store::save_credentials(
                tx,
                integration.id,
                NewCredentials {
                    access_token: Some(token),
                    refresh_token: None,
                    expires_at: None,
                    token_type: Some("Bearer".to_owned()),
                    scope: Some("read,write".to_owned()),
                    extra_data: Some(json!({"api_key": api_key})),
                },
            )?;
        }
        return Ok(Some(
            "Integration credentials updated successfully.".to_owned(),
        ));
    }
    if provider == "linear" {
        return Ok(None);
    }
    if !store::CREDENTIAL_SETTINGS
        .iter()
        .any(|(p, _, _)| *p == provider)
    {
        return Ok(None);
    }
    let client_id = form_text(body, &id_key).or_else(|| form_text(body, "client_id"));
    let client_secret = form_text(body, &secret_key).or_else(|| form_text(body, "client_secret"));
    let Some(client_id) = client_id else {
        return Err(Error::field(id_key.clone(), "OAuth Client ID is required."));
    };
    let existing = store::settings_credentials(tx, provider)?;
    if existing.1.is_empty() && client_secret.is_none() {
        return Err(Error::field(
            secret_key.clone(),
            "OAuth Client Secret is required for new setup.",
        ));
    }
    store::save_settings_credentials(tx, provider, Some(&client_id), client_secret.as_deref())?;
    if provider == "outlook_calendar" || provider == "microsoft_teams" {
        let tenant_key = format!("{provider}_tenant_id");
        if body.get(&tenant_key).is_some() {
            let tenant = form_text(body, &tenant_key).unwrap_or_default();
            tx.set_setting(&tenant_key, &tenant)?;
        }
    }
    if provider == "gitlab"
        && let Some(url_text) = body.get("gitlab_instance_url").and_then(Value::as_str)
    {
        let trimmed = url_text.trim();
        if trimmed.is_empty() {
            let current: String = tx
                .setting::<String>("gitlab_instance_url")
                .unwrap_or_default();
            if current.trim().is_empty() {
                tx.set_setting("gitlab_instance_url", "https://gitlab.com")?;
            }
        } else {
            let parsed = url::Url::parse(trimmed).map_err(|_| {
                Error::field(
                    "gitlab_instance_url",
                    "GitLab Instance URL must be a valid URL (e.g., https://gitlab.com).",
                )
            })?;
            if parsed.scheme().is_empty() || parsed.host_str().is_none() {
                return Err(Error::field(
                    "gitlab_instance_url",
                    "GitLab Instance URL must be a valid URL (e.g., https://gitlab.com).",
                ));
            }
            tx.set_setting("gitlab_instance_url", trimmed)?;
        }
    }
    let _ = user;
    Ok(Some(
        "Integration credentials updated successfully.".to_owned(),
    ))
}

fn save_linear_key(tx: &twb_core::Tx, integration: &Integration, key: &str) -> Result<()> {
    store::save_credentials(
        tx,
        integration.id,
        NewCredentials {
            access_token: Some(key.to_owned()),
            refresh_token: None,
            expires_at: None,
            token_type: Some("Bearer".to_owned()),
            scope: Some("read".to_owned()),
            extra_data: Some(json!({"auth_type": "api_key"})),
        },
    )?;
    tx.execute(
        "UPDATE integrations SET is_active = 1, updated_at = ?2 WHERE id = ?1",
        params![integration.id, tx.now()],
    )?;
    Ok(())
}

fn save_stub_credentials(
    tx: &twb_core::Tx,
    provider: &str,
    integration: &Integration,
) -> Result<()> {
    store::save_credentials(
        tx,
        integration.id,
        NewCredentials {
            access_token: Some(format!("{provider}-file-export")),
            refresh_token: None,
            expires_at: None,
            token_type: Some("none".to_owned()),
            scope: Some("file_export".to_owned()),
            extra_data: Some(json!({"auth_type": "file_export"})),
        },
    )
}

async fn save_manage(c: Ctx, provider: String, body: Value, wizard: bool) -> Result<Value> {
    let user = c.user()?;
    let Some(info) = providers::summary(&provider) else {
        return Err(Error::not_found("Integration provider not available."));
    };
    let is_global = info.is_global;
    if is_global && !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only administrators can configure global integrations.",
        ));
    }
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let display = info.display_name.clone();
    let provider_c = provider.clone();
    let user_id = user.id;
    let schema = providers::config_schema(&provider);
    let user_c = user.clone();
    let body_in = body.clone();
    // The wizard sends the client id and secret as plain fields, without an action.
    let has_credentials_field = action == "update_credentials"
        || body.get("credentials").is_some()
        || body.as_object().is_some_and(|m| {
            m.keys().any(|k| {
                store::CREDENTIAL_SETTINGS
                    .iter()
                    .any(|(p, id_key, secret_key)| {
                        *p == provider && (k == id_key || k == secret_key)
                    })
                    || (provider == "trello"
                        && matches!(
                            k.as_str(),
                            "trello_api_key" | "trello_api_secret" | "trello_token"
                        ))
            })
        });

    let outcome = c
        .write(move |tx| {
            let body = &body_in;
            let existing = integration_for_provider(tx, &user, &provider_c)?;
            let needs_row = has_credentials_field
                || action == "update_linear_api_key"
                || action == "update_config"
                || body.get("wizard_step").is_some()
                || wizard
                || body
                    .as_object()
                    .map(|m| m.keys().any(|k| schema.fields.iter().any(|f| &f.name == k)))
                    .unwrap_or(false)
                || provider_c == "linear"
                || provider_c == "datev"
                || provider_c == "dexxter";
            let integration = match existing {
                Some(i) => i,
                None if needs_row => store::ensure(
                    tx,
                    &provider_c,
                    &display,
                    if is_global { None } else { Some(user_id) },
                    is_global,
                )?,
                None => return Ok((None, None)),
            };
            let mut message: Option<String> = None;
            if action == "update_linear_api_key" {
                if provider_c != "linear" {
                    return Err(Error::invalid("Invalid action for this integration."));
                }
                let key = form_text(body, "linear_api_key")
                    .ok_or_else(|| Error::field("linear_api_key", "Linear API key is required."))?;
                save_linear_key(tx, &integration, &key)?;
                message =
                    Some("Linear API key saved. Use Sync to import issues as tasks.".to_owned());
            } else if has_credentials_field
                && let Some(msg) =
                    save_provider_credentials(tx, &user_c, &provider_c, body, &integration)?
            {
                message = Some(msg);
            }
            // Linear key from the wizard or manage form.
            if let Some(key) = form_text(body, "linear_api_key")
                && provider_c == "linear"
            {
                save_linear_key(tx, &integration, &key)?;
                message =
                    Some("Linear API key saved. Use Sync to import issues as tasks.".to_owned());
            }
            // Config fields: any schema field present in the body.
            let has_config_field = body
                .as_object()
                .map(|m| m.keys().any(|k| schema.fields.iter().any(|f| &f.name == k)))
                .unwrap_or(false);
            if has_config_field {
                let current = store::find_opened(tx, integration.id)?
                    .ok_or_else(|| Error::not_found("Integration not found"))?;
                let mut config = apply_config_fields(&schema, body, &current.config)?;
                if action == "update_config" || wizard || body.get("wizard_step").is_some() {
                    message = Some("Integration configuration updated successfully.".to_owned());
                }
                // File connectors activate with a stub token so Sync works.
                if (provider_c == "dexxter" || provider_c == "datev") && wizard {
                    let _ = &mut config;
                }
                store::save_config(tx, integration.id, &config)?;
                if provider_c == "github_connector" || provider_c == "slack_connector" {
                    let key = if provider_c == "github_connector" {
                        "github_token"
                    } else {
                        "bot_token"
                    };
                    let active = config
                        .get(key)
                        .and_then(Value::as_str)
                        .map(|s| !s.is_empty())
                        .unwrap_or(false);
                    tx.execute(
                        "UPDATE integrations SET is_active = ?2, updated_at = ?3 WHERE id = ?1",
                        params![integration.id, active, tx.now()],
                    )?;
                }
                if (provider_c == "dexxter" || provider_c == "datev")
                    && (wizard
                        || body.get("wizard_final_step").and_then(Value::as_bool) == Some(true))
                {
                    save_stub_credentials(tx, &provider_c, &integration)?;
                    message = Some("Integration configured successfully!".to_owned());
                }
            }
            let updated = store::find(tx, integration.id)?;
            Ok((Some(updated), message))
        })
        .await?;
    let (integration, message) = outcome;
    let message = message.unwrap_or_else(|| "Configuration saved.".to_owned());
    let final_step = body.get("wizard_final_step").and_then(Value::as_bool) == Some(true);
    Ok(json!({
        "success": true,
        "message": message,
        "integration": integration,
        "redirect_url": if wizard && (final_step || provider == "dexxter" || provider == "datev") {
            Value::String(format!("/integrations/{provider}/manage"))
        } else {
            Value::Null
        },
    }))
}

pub async fn manage_save(
    c: Ctx,
    Path(provider): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let provider_c = provider.clone();
    let value = save_manage(c, provider, body, false).await?;
    let _ = provider_c;
    Ok(Json(value))
}

pub async fn wizard_save(
    c: Ctx,
    Path(provider): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let value = save_manage(c, provider, body, true).await?;
    Ok(Json(value))
}

pub async fn wizard_test(c: Ctx, Path(provider): Path<String>) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_c = user.clone();
    let provider_c = provider.clone();
    let integration = c
        .read(move |r| integration_for_provider(r, &user_c, &provider_c))
        .await?;
    let Some(integration) = integration else {
        return Err(Error::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Integration not found",
        ));
    };
    let creds = c
        .read({
            let id = integration.id;
            move |r| store::credentials(r, id)
        })
        .await?;
    let result = providers::test_connection(&c.app, &integration, creds.as_ref())
        .await
        .unwrap_or_else(|e| providers::TestResult::failed(e.message));
    Ok(Json(json!(result)))
}

// ---------------------------------------------------------------------------- webhooks

pub async fn provider_webhook(
    c: Ctx,
    Path(provider): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let wrapped = github::axum_headers::Headers::from_map(&headers);
    let content_type = wrapped
        .get("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let payload: Value = if content_type.contains("json") || body.first() == Some(&b'{') {
        serde_json::from_slice(&body).unwrap_or_else(|_| json!({}))
    } else {
        let map: Map<String, Value> = crate::slack::parse_form(&body)
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        Value::Object(map)
    };
    let (status, reply) =
        webhooks::generic_webhook(&c.app, &provider, &payload, &wrapped, &body).await;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(reply)).into_response()
}

pub async fn github_connector_webhook(c: Ctx, headers: HeaderMap, body: Bytes) -> Response {
    let wrapped = github::axum_headers::Headers::from_map(&headers);
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let (status, reply) = github::webhook_route(&c.app, &payload, &wrapped, &body).await;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(reply)).into_response()
}

pub async fn slack_events(c: Ctx, headers: HeaderMap, body: Bytes) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let signature = headers
        .get("x-slack-signature")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let timestamp = headers
        .get("x-slack-request-timestamp")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let (status, reply) = slack::handle_events(
        &c.app,
        &body,
        &content_type,
        signature.as_deref(),
        timestamp.as_deref(),
    )
    .await;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(reply)).into_response()
}

pub async fn teams_bot_messages(
    c: Ctx,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let (status, reply) = webhooks::teams_bot(&c.app, &payload, auth).await;
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(reply)).into_response()
}

// ---------------------------------------------------------------------------- GitHub PAT connector

async fn github_row(c: &Ctx, create: bool) -> Result<Option<Integration>> {
    let user = c.user()?;
    let user_id = user.id;
    let existing = c
        .read(move |r| store::find_by_provider(r, github::PROVIDER_KEY, Some(user_id), false))
        .await?;
    if existing.is_some() || !create {
        return Ok(existing);
    }
    let id = c
        .write(move |tx| {
            let row = store::ensure(tx, github::PROVIDER_KEY, "GitHub", Some(user_id), false)?;
            Ok(row.id)
        })
        .await?;
    c.read(move |r| store::find_opened(r, id)).await
}

pub async fn github_status(c: Ctx) -> Result<Json<Value>> {
    let Some(integration) = github_row(&c, false).await? else {
        return Ok(Json(json!({"ok": true, "connected": false})));
    };
    Ok(Json(github::status(&c.app, &integration).await))
}

pub async fn github_save_config(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let Some(integration) = github_row(&c, true).await? else {
        return Err(Error::internal("GitHub row missing"));
    };
    let updated = c
        .write(move |tx| github::save_config(tx, &integration, &body))
        .await?;
    Ok(Json(json!({"ok": true, "is_active": updated.is_active})))
}

pub async fn github_test(c: Ctx) -> Result<Json<Value>> {
    let Some(integration) = github_row(&c, false).await? else {
        return Err(Error::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Integration not configured",
        ));
    };
    let creds = c
        .read({
            let id = integration.id;
            move |r| store::credentials(r, id)
        })
        .await?;
    let result = providers::test_connection(&c.app, &integration, creds.as_ref())
        .await
        .unwrap_or_else(|e| providers::TestResult::failed(e.message));
    Ok(Json(json!(result)))
}

pub async fn github_sync(c: Ctx) -> Result<Json<Value>> {
    let Some(integration) = github_row(&c, false).await? else {
        return Err(Error::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Integration not configured",
        ));
    };
    let result = github::sync(&c.app, &integration).await;
    let count = result.synced_count();
    let skipped = result.skipped.unwrap_or(0);
    let errors = result.errors.clone();
    let ok = result.success;
    let message = result.message.clone();
    let id = integration.id;
    c.write(move |tx| store::finish_sync(tx, id, &result, "manual"))
        .await?;
    Ok(Json(json!({
        "ok": ok,
        "synced": count,
        "skipped": skipped,
        "errors": errors,
        "error": if ok { Value::Null } else { Value::String(message) },
    })))
}

// ---------------------------------------------------------------------------- Slack bot connector

async fn slack_row(c: &Ctx, create: bool) -> Result<Option<Integration>> {
    let user = c.user()?;
    let user_id = user.id;
    let existing = c
        .read(move |r| store::find_by_provider(r, slack::PROVIDER_KEY, Some(user_id), false))
        .await?;
    if existing.is_some() || !create {
        return Ok(existing);
    }
    let id = c
        .write(move |tx| {
            let row = store::ensure(tx, slack::PROVIDER_KEY, "Slack", Some(user_id), false)?;
            Ok(row.id)
        })
        .await?;
    c.read(move |r| store::find_opened(r, id)).await
}

pub async fn slack_status(c: Ctx) -> Result<Json<Value>> {
    let Some(integration) = slack_row(&c, false).await? else {
        return Ok(Json(json!({"ok": true, "connected": false})));
    };
    Ok(Json(slack::status(&c.app, &integration).await))
}

pub async fn slack_save_config(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let Some(integration) = slack_row(&c, true).await? else {
        return Err(Error::internal("Slack row missing"));
    };
    let updated = c
        .write(move |tx| slack::save_config(tx, &integration, &body))
        .await?;
    Ok(Json(json!({"ok": true, "is_active": updated.is_active})))
}

pub async fn slack_test(c: Ctx) -> Result<Json<Value>> {
    let Some(integration) = slack_row(&c, false).await? else {
        return Err(Error::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Integration not configured",
        ));
    };
    Ok(Json(slack::send_test_message(&c.app, &integration).await))
}

// ---------------------------------------------------------------------------- ActivityWatch

pub async fn aw_buckets(c: Ctx) -> Result<Response> {
    let user = c.user()?;
    let user_id = user.id;
    let integration = c
        .read(move |r| store::find_by_provider(r, "activitywatch", Some(user_id), false))
        .await?;
    let Some(integration) = integration else {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"buckets": [], "error": "not configured"})),
        )
            .into_response());
    };
    match activitywatch::list_buckets(&c.app, &integration).await {
        Ok(buckets) => Ok(Json(json!({"buckets": buckets})).into_response()),
        Err(e) => Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"buckets": [], "error": e.message})),
        )
            .into_response()),
    }
}

pub async fn aw_setup_get(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_id = user.id;
    let (integration, projects) = c
        .read(move |r| {
            let integration = store::find_by_provider(r, "activitywatch", Some(user_id), false)?;
            let scope = user.scope(r)?;
            let mut q = r.prepare(&format!(
                "SELECT id, name FROM projects WHERE status = 'active' AND {} ORDER BY name COLLATE NOCASE",
                scope.projects("id")
            ))?;
            let rows = q.query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)?})))?;
            let projects = rows.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((integration, projects))
        })
        .await?;
    let clean = integration.map(|i| {
        let (config, _) = store::clean_config(&i.config);
        json!({"id": i.id, "is_active": i.is_active, "config": config})
    });
    Ok(Json(json!({
        "integration": clean,
        "projects": projects,
        "schema": providers::config_schema("activitywatch"),
    })))
}

pub async fn aw_setup_save(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let allow_private: bool = c
        .read(|r| r.setting("allow_private_addresses"))
        .await
        .unwrap_or(false);
    let (integration, test) =
        activitywatch::save_setup(&c.app, &user, &body, allow_private).await?;
    let message = if test.success {
        "ActivityWatch integration configured successfully.".to_owned()
    } else {
        format!(
            "Configuration saved but connection test failed: {}",
            test.message
        )
    };
    Ok(Json(json!({
        "success": true,
        "message": message,
        "integration": integration,
        "test": test,
    })))
}

pub async fn aw_rules_list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_id = user.id;
    let (rules, projects) = c
        .read(move |r| {
            let rules = activitywatch::list_rules(r, user_id)?;
            let scope = user.scope(r)?;
            let mut q = r.prepare(&format!(
                "SELECT id, name FROM projects WHERE status = 'active' AND {} ORDER BY name COLLATE NOCASE",
                scope.projects("id")
            ))?;
            let rows = q.query_map([], |x| Ok(json!({"id": x.get::<_, i64>(0)?, "name": x.get::<_, String>(1)?})))?;
            let projects = rows.collect::<std::result::Result<Vec<_>, _>>()?;
            Ok((rules, projects))
        })
        .await?;
    Ok(Json(json!({
        "rules": rules,
        "projects": projects,
        "pattern_types": activitywatch::PATTERN_TYPES,
    })))
}

pub async fn aw_rules_create(c: Ctx, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    let input: activitywatch::RuleInput =
        serde_json::from_value(body).map_err(|e| Error::invalid(format!("Invalid rule: {e}")))?;
    let rule = c
        .write(move |tx| activitywatch::create_rule(tx, &user, &input))
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "message": "Rule created", "rule": rule})),
    ))
}

pub async fn aw_rules_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(move |tx| activitywatch::delete_rule(tx, &user, id))
        .await?;
    Ok(Json(json!({"success": true, "message": "Rule deleted"})))
}

pub async fn aw_inbox(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let user_id = user.id;
    let items = c
        .read(move |r| activitywatch::pending_inbox(r, user_id))
        .await?;
    Ok(Json(json!({"items": items})))
}

pub async fn aw_inbox_approve(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let item = c
        .write(move |tx| activitywatch::approve_pending(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"success": true, "message": "Activity approved", "item": item}),
    ))
}

pub async fn aw_inbox_discard(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    let item = c
        .write(move |tx| activitywatch::discard_pending(tx, &user, id))
        .await?;
    Ok(Json(
        json!({"success": true, "message": "Activity discarded", "item": item}),
    ))
}

// ---------------------------------------------------------------------------- payroll

pub async fn payroll_templates_list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    c.write(payroll::ensure_builtin_defaults).await?;
    let templates = c.read(payroll::list).await?;
    let logs = if user.is_admin {
        c.read(|r| payroll::logs(r, 15)).await?
    } else {
        Vec::new()
    };
    Ok(Json(json!({
        "templates": templates,
        "logs": logs,
        "default_columns": payroll::DEFAULT_COLUMNS,
        "groupings": payroll::GROUPINGS,
        "formats": payroll::FORMATS,
        "providers": payroll::PAYROLL_PROVIDERS,
    })))
}

fn template_input(body: Value) -> Result<TemplateInput> {
    serde_json::from_value(body).map_err(|e| Error::invalid(format!("Invalid template: {e}")))
}

pub async fn payroll_templates_create(
    c: Ctx,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let input = template_input(body)?;
    let template = c
        .write(move |tx| {
            payroll::ensure_builtin_defaults(tx)?;
            payroll::create(tx, &input)
        })
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"success": true, "message": "Payroll template created", "template": template})),
    ))
}

pub async fn payroll_templates_edit(
    c: Ctx,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let input = template_input(body)?;
    let template = c.write(move |tx| payroll::edit(tx, id, &input)).await?;
    Ok(Json(
        json!({"success": true, "message": "Template updated", "template": template}),
    ))
}

pub async fn payroll_templates_delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    c.write(move |tx| payroll::delete(tx, id)).await?;
    Ok(Json(
        json!({"success": true, "message": "Template deleted"}),
    ))
}

#[derive(Deserialize)]
pub struct PayrollPushInput {
    provider: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    /// True after the person said yes to a second push of a period that was pushed before.
    #[serde(default)]
    confirm: Option<bool>,
}

pub async fn payroll_sync(c: Ctx, Json(body): Json<PayrollPushInput>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Admin access required",
        ));
    }
    let provider = body
        .provider
        .as_deref()
        .unwrap_or("gusto")
        .trim()
        .to_ascii_lowercase();
    if !payroll::PAYROLL_PROVIDERS.contains(&provider.as_str()) {
        return Err(Error::field("provider", "Unknown payroll provider"));
    }
    let parse = |value: Option<&str>, field: &str| -> Result<Date> {
        let text = value.unwrap_or("").trim();
        if text.is_empty() {
            return Err(Error::field(field, "Start and end dates are required"));
        }
        Date::parse(text).map_err(|_| Error::field(field, "Enter a date like 2026-03-04."))
    };
    let start = parse(body.start_date.as_deref(), "start_date")?;
    let end = parse(body.end_date.as_deref(), "end_date")?;
    let provider_c = provider.clone();
    let integration = c
        .read(move |r| store::active_global(r, &provider_c))
        .await?;
    let Some(integration) = integration else {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "not_configured",
            format!("No active {provider} integration found. Configure it under Integrations."),
        ));
    };
    let creds = c
        .read({
            let id = integration.id;
            move |r| store::credentials(r, id)
        })
        .await?;
    let result = payroll::push_period(
        &c.app,
        &provider,
        &integration,
        creds.as_ref(),
        Some(start),
        Some(end),
        Some(user.id),
        body.confirm.unwrap_or(false),
    )
    .await?;
    Ok(Json(json!({
        "success": result.success,
        "synced": result.synced,
        "message": if result.success { format!("Payroll push succeeded ({} employees)", result.synced) } else { format!("Payroll push failed: {}", result.message) },
        "log": result.log,
    })))
}

pub async fn payroll_logs(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    if !user.is_admin {
        return Err(Error::forbidden());
    }
    let logs = c.read(|r| payroll::logs(r, 15)).await?;
    Ok(Json(json!({"logs": logs})))
}

// ---------------------------------------------------------------------------- email sync job

pub async fn run_email_sync(app: twb_core::App) -> twb_core::Result<()> {
    let _ = email::sync_all_connected(&app).await?;
    Ok(())
}

#[allow(dead_code)]
fn _unused(_: &ConfigField, _: &Credentials, _: &Date) {}
