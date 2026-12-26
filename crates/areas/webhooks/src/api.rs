//! The doors of webhooks: the old `/api/v1/webhooks` doors and the actions of the old screens.

use std::collections::BTreeMap;

use serde::de;
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use twb_core::axum::http::StatusCode;
use twb_core::serde_json::{Value, json};
use twb_core::{Ctx, Error, Json, Path, Query, Result, User};

use crate::rules;
use crate::service;
use crate::store::{self, NewWebhook, Webhook, WebhookChange};

fn int_or_text<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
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
                text.parse::<i64>()
                    .map(Some)
                    .map_err(|_| de::Error::custom("Enter a whole number."))
            }
        }
        _ => Err(de::Error::custom("Enter a whole number.")),
    }
}

fn sent<'de, D, T>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Debug, Default, Deserialize, TS)]
pub struct WebhookInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub url: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub events: Option<Vec<String>>,
    #[serde(default)]
    #[ts(optional)]
    pub http_method: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub content_type: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub headers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    #[ts(optional)]
    pub is_active: Option<bool>,
    #[serde(default, deserialize_with = "int_or_text")]
    #[ts(optional)]
    pub max_retries: Option<i64>,
    #[serde(default, deserialize_with = "int_or_text")]
    #[ts(optional)]
    pub retry_delay_seconds: Option<i64>,
    #[serde(default, deserialize_with = "int_or_text")]
    #[ts(optional)]
    pub timeout_seconds: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub generate_secret: Option<bool>,
}

#[derive(Debug, Serialize, TS)]
pub struct WebhookCreated {
    pub webhook: Webhook,
    pub message: String,
}

#[derive(Debug, Serialize, TS)]
pub struct EventsReply {
    pub events: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct WebhookUpdateInput {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    description: Option<Option<String>>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    events: Option<Vec<String>>,
    #[serde(default)]
    http_method: Option<String>,
    #[serde(default)]
    content_type: Option<String>,
    #[serde(default, deserialize_with = "sent")]
    headers: Option<Option<BTreeMap<String, String>>>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default, deserialize_with = "int_or_text")]
    max_retries: Option<i64>,
    #[serde(default, deserialize_with = "int_or_text")]
    retry_delay_seconds: Option<i64>,
    #[serde(default, deserialize_with = "int_or_text")]
    timeout_seconds: Option<i64>,
    #[serde(default)]
    generate_secret: Option<bool>,
    #[serde(default)]
    regenerate_secret: Option<bool>,
}

#[derive(Deserialize)]
pub struct WebhookQuery {
    page: Option<u32>,
    per_page: Option<u32>,
    is_active: Option<String>,
}

#[derive(Deserialize)]
pub struct DeliveryQuery {
    status: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

fn can_see(user: &User, hook: &Webhook) -> bool {
    user.is_admin || hook.user_id == user.id
}

fn clean_text(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

fn check_events(events: &[String]) -> Result<()> {
    for event in events {
        if event != "*" && !rules::available_events().contains(&event.as_str()) {
            return Err(Error::field(
                "events",
                format!("Invalid event type: {event}"),
            ));
        }
    }
    Ok(())
}

fn check_method(method: &str) -> Result<()> {
    if rules::valid_http_method(method) {
        Ok(())
    } else {
        Err(Error::field(
            "http_method",
            "http_method must be POST, PUT, or PATCH",
        ))
    }
}

fn check_numbers(
    max_retries: Option<i64>,
    retry_delay_seconds: Option<i64>,
    timeout_seconds: Option<i64>,
) -> Result<()> {
    if let Some(value) = max_retries
        && value < 0
    {
        return Err(Error::field("max_retries", "Enter a number from 0 to 10."));
    }
    if let Some(value) = retry_delay_seconds
        && value < 0
    {
        return Err(Error::field(
            "retry_delay_seconds",
            "Enter a number of seconds of 0 or more.",
        ));
    }
    if let Some(value) = timeout_seconds
        && value < 1
    {
        return Err(Error::field(
            "timeout_seconds",
            "Enter a number of seconds of 1 or more.",
        ));
    }
    Ok(())
}

/// A browser session needs `manage_webhooks`; an API key or OAuth token is checked by its scope.
fn need_manage(c: &Ctx, user: &User) -> Result<()> {
    if !c.via_key {
        user.require("manage_webhooks")?;
    }
    Ok(())
}

/// `GET /api/v1/webhooks`: one page, `?is_active=` and only the own rows for non-admins.
pub async fn list(c: Ctx, Query(query): Query<WebhookQuery>) -> Result<Json<Value>> {
    let user = c.user()?;
    need_manage(&c, &user)?;
    let only_user = (!user.is_admin).then_some(user.id);
    let active = query.is_active.as_deref().map(rules::parse_is_active);
    let page = query.page.unwrap_or(1);
    let per_page = query.per_page.unwrap_or(50);
    let (items, total) = c
        .read(move |r| store::page(r, only_user, active, page, per_page))
        .await?;
    let used_page = page.max(1);
    let used_per_page = per_page.clamp(1, twb_core::list::MAX_PER_PAGE);
    Ok(Json(json!({
        "items": items,
        "total": total,
        "page": used_page,
        "per_page": used_per_page,
        "webhooks": items.clone(),
        "pagination": store::pagination(used_page, used_per_page, total),
    })))
}

/// `GET /api/v1/webhooks/events`: the event list of the old form.
pub async fn events(c: Ctx) -> Result<Json<EventsReply>> {
    let user = c.user()?;
    need_manage(&c, &user)?;
    Ok(Json(EventsReply {
        events: rules::available_events()
            .iter()
            .map(|e| (*e).to_owned())
            .collect(),
    }))
}

/// `GET /api/v1/webhooks/{id}`.
pub async fn get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let user = c.user()?;
    need_manage(&c, &user)?;
    let stored = c.read(move |r| store::get(r, id)).await?;
    if !can_see(&user, &stored.webhook) {
        return Err(Error::not_found("Webhook not found"));
    }
    Ok(Json(json!({"webhook": stored.webhook})))
}

/// `POST /api/v1/webhooks`: the reply has the secret; later reads show only its first letters.
pub async fn create(
    c: Ctx,
    Json(input): Json<WebhookInput>,
) -> Result<(StatusCode, Json<WebhookCreated>)> {
    let actor = c.user()?;
    need_manage(&c, &actor)?;
    let created = c
        .write(move |tx| {
            let name =
                clean_text(input.name).ok_or_else(|| Error::field("name", "name is required"))?;
            let raw_url =
                clean_text(input.url).ok_or_else(|| Error::field("url", "url is required"))?;
            let url = rules::validate_url(tx, &raw_url)?;
            let events = input.events.unwrap_or_default();
            if events.is_empty() {
                return Err(Error::field("events", "events must be a non-empty list"));
            }
            check_events(&events)?;
            let http_method = input
                .http_method
                .map(|m| m.trim().to_ascii_uppercase())
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "POST".to_owned());
            check_method(&http_method)?;
            let content_type =
                clean_text(input.content_type).unwrap_or_else(|| "application/json".to_owned());
            let max_retries = input.max_retries.unwrap_or(3);
            let retry_delay_seconds = input.retry_delay_seconds.unwrap_or(60);
            let timeout_seconds = input.timeout_seconds.unwrap_or(30);
            check_numbers(
                Some(max_retries),
                Some(retry_delay_seconds),
                Some(timeout_seconds),
            )?;
            let stored = store::create(
                tx,
                &actor,
                NewWebhook {
                    name,
                    description: clean_text(input.description),
                    url,
                    events,
                    http_method,
                    content_type,
                    headers: input.headers.filter(|h| !h.is_empty()),
                    is_active: input.is_active.unwrap_or(true),
                    max_retries,
                    retry_delay_seconds,
                    timeout_seconds,
                    generate_secret: input.generate_secret.unwrap_or(true),
                },
            )?;
            let mut webhook = stored.webhook;
            webhook.secret = stored.secret;
            Ok(WebhookCreated {
                webhook,
                message: "Webhook created successfully".to_owned(),
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `PUT` and `PATCH /api/v1/webhooks/{id}`.
pub async fn update(
    c: Ctx,
    Path(id): Path<i64>,
    Json(input): Json<WebhookUpdateInput>,
) -> Result<Json<Value>> {
    let actor = c.user()?;
    need_manage(&c, &actor)?;
    let updated = c
        .write(move |tx| {
            let old = store::get(tx, id)?;
            if !can_see(&actor, &old.webhook) {
                return Err(Error::not_found("Webhook not found"));
            }
            let name = match input.name {
                Some(name) => Some(
                    clean_text(Some(name))
                        .ok_or_else(|| Error::field("name", "name is required"))?,
                ),
                None => None,
            };
            let description = input.description.map(clean_text);
            let url = match input.url {
                Some(url) => {
                    let raw = clean_text(Some(url))
                        .ok_or_else(|| Error::field("url", "url is required"))?;
                    Some(rules::validate_url(tx, &raw)?)
                }
                None => None,
            };
            if let Some(events) = &input.events {
                check_events(events)?;
            }
            let http_method = match input.http_method {
                Some(method) => {
                    let method = method.trim().to_ascii_uppercase();
                    check_method(&method)?;
                    Some(method)
                }
                None => None,
            };
            let content_type = input
                .content_type
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty());
            check_numbers(
                input.max_retries,
                input.retry_delay_seconds,
                input.timeout_seconds,
            )?;
            let regenerate_secret =
                input.generate_secret.unwrap_or(false) || input.regenerate_secret.unwrap_or(false);
            let stored = store::update(
                tx,
                &actor,
                id,
                WebhookChange {
                    name,
                    description,
                    url,
                    events: input.events,
                    http_method,
                    content_type,
                    headers: input.headers,
                    is_active: input.is_active,
                    max_retries: input.max_retries,
                    retry_delay_seconds: input.retry_delay_seconds,
                    timeout_seconds: input.timeout_seconds,
                    regenerate_secret,
                },
            )?;
            Ok(stored.webhook)
        })
        .await?;
    Ok(Json(json!({
        "webhook": updated,
        "message": "Webhook updated successfully",
    })))
}

/// `DELETE /api/v1/webhooks/{id}`.
pub async fn delete(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    need_manage(&c, &actor)?;
    c.write(move |tx| {
        let old = store::get(tx, id)?;
        if !can_see(&actor, &old.webhook) {
            return Err(Error::not_found("Webhook not found"));
        }
        store::delete(tx, &actor, id)
    })
    .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Webhook deleted successfully",
    })))
}

/// `GET /api/v1/webhooks/{id}/deliveries`: one page, `?status=` filter.
pub async fn deliveries(
    c: Ctx,
    Path(id): Path<i64>,
    Query(query): Query<DeliveryQuery>,
) -> Result<Json<Value>> {
    let user = c.user()?;
    need_manage(&c, &user)?;
    let stored = c.read(move |r| store::get(r, id)).await?;
    if !can_see(&user, &stored.webhook) {
        return Err(Error::not_found("Webhook not found"));
    }
    let status = clean_text(query.status);
    let page = query.page.unwrap_or(1);
    let per_page = query.per_page.unwrap_or(50);
    let (items, total) = c
        .read(move |r| store::deliveries_page(r, id, status.as_deref(), page, per_page))
        .await?;
    let used_page = page.max(1);
    let used_per_page = per_page.clamp(1, twb_core::list::MAX_PER_PAGE);
    Ok(Json(json!({
        "items": items,
        "total": total,
        "page": used_page,
        "per_page": used_per_page,
        "deliveries": items.clone(),
        "pagination": store::pagination(used_page, used_per_page, total),
    })))
}

/// `POST /api/v1/webhooks/{id}/test`: sends the old `webhook.test` event.
pub async fn test(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let actor = c.user()?;
    need_manage(&c, &actor)?;
    let stored = c.read(move |r| store::get(r, id)).await?;
    if !can_see(&actor, &stored.webhook) {
        return Err(Error::not_found("Webhook not found"));
    }
    if !stored.webhook.is_active {
        return Err(Error::invalid("Webhook is not active"));
    }
    let timestamp = c.read(|r| Ok(r.now().to_string())).await?;
    let now = c.read(|r| Ok(r.now())).await?;
    let payload = service::test_payload(actor.id, &actor.username, &timestamp);
    let event_id = format!("test_{}_{}", stored.webhook.id, now.unix());
    let delivery = service::deliver_test(&c.app, &stored, &payload, Some(event_id)).await?;
    Ok(Json(json!({
        "success": true,
        "delivery": delivery,
        "message": "Test webhook sent successfully",
    })))
}
