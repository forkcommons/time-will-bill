//! Push notification subscriptions: the five old doors of the `phone` area. The table
//! `push_subscriptions` exists in the schema; no area crate owns it, so the API area keeps these
//! small doors until a phone area takes them.

use serde::Serialize;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Change, Ctx, Error, Instant, Json, Result, Tx};

#[derive(Debug, Clone, Serialize)]
pub struct PushSubscription {
    pub id: i64,
    pub user_id: i64,
    pub endpoint: String,
    pub keys: Value,
    pub device_token: Option<String>,
    pub platform: Option<String>,
    pub user_agent: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_used_at: Option<Instant>,
}

const COLUMNS: &str = "id, user_id, endpoint, keys, device_token, platform, user_agent,
    created_at, updated_at, last_used_at";

fn read_row(row: &Row) -> twb_core::rusqlite::Result<PushSubscription> {
    let keys: String = row.get(3)?;
    Ok(PushSubscription {
        id: row.get(0)?,
        user_id: row.get(1)?,
        endpoint: row.get(2)?,
        keys: serde_json::from_str(&keys).unwrap_or_else(|_| json!({})),
        device_token: row.get(4)?,
        platform: row.get(5)?,
        user_agent: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        last_used_at: row.get(9)?,
    })
}

fn clean_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn keys_value(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Object(_)) => value.cloned().unwrap_or_else(|| json!({})),
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        _ => json!({}),
    }
}

fn keys_text(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned())
}

fn find_endpoint(tx: &Tx, user_id: i64, endpoint: &str) -> Result<Option<PushSubscription>> {
    Ok(tx.query_row(
        &format!(
            "SELECT {COLUMNS} FROM push_subscriptions WHERE user_id = ?1 AND endpoint = ?2 LIMIT 1"
        ),
        (user_id, endpoint),
        read_row,
    )
    .optional()?)
}

fn find_device(tx: &Tx, user_id: i64, device_token: &str) -> Result<Option<PushSubscription>> {
    Ok(tx.query_row(
        &format!(
            "SELECT {COLUMNS} FROM push_subscriptions WHERE user_id = ?1 AND device_token = ?2 LIMIT 1"
        ),
        (user_id, device_token),
        read_row,
    )
    .optional()?)
}

/// `GET /api/push/subscriptions`: the push subscriptions of the signed-in person.
pub async fn list(c: Ctx) -> Result<Json<Value>> {
    let user = c.user()?;
    let subscriptions = c
        .read(move |r| {
            let mut q = r.prepare(&format!(
                "SELECT {COLUMNS} FROM push_subscriptions WHERE user_id = ?1
                 ORDER BY created_at DESC, id DESC"
            ))?;
            let rows = q.query_map([user.id], read_row)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(
        json!({"success": true, "subscriptions": subscriptions}),
    ))
}

/// `POST /api/push/subscribe`: saves or changes a browser push subscription.
pub async fn subscribe(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    if !body.is_object() {
        return Err(Error::invalid("Invalid subscription data"));
    }
    let endpoint = clean_text(body.get("endpoint").and_then(Value::as_str))
        .ok_or_else(|| Error::field("endpoint", "Endpoint is required"))?;
    let keys = keys_value(body.get("keys"));
    let user_agent = c.user_agent.clone();
    let keys = keys_text(&keys);
    c.write(move |tx| {
        let now = tx.now();
        if let Some(existing) = find_endpoint(tx, user.id, &endpoint)? {
            let platform = existing
                .platform
                .clone()
                .unwrap_or_else(|| "web".to_owned());
            tx.execute(
                "UPDATE push_subscriptions SET keys = ?1, user_agent = ?2, platform = ?3,
                     updated_at = ?4, last_used_at = ?4 WHERE id = ?5",
                params![keys, user_agent, platform, now, existing.id],
            )?;
            tx.log(Change::updated(
                "push_subscription",
                existing.id,
                &existing.endpoint,
            ))?;
        } else {
            tx.execute(
                "INSERT INTO push_subscriptions (user_id, endpoint, keys, platform, user_agent,
                     created_at, updated_at) VALUES (?1, ?2, ?3, 'web', ?4, ?5, ?5)",
                params![user.id, endpoint, keys, user_agent, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(Change::created("push_subscription", id, &endpoint))?;
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Subscribed to push notifications",
    })))
}

/// `POST /api/push/unsubscribe`: removes one subscription by endpoint, or all of the person.
pub async fn unsubscribe(c: Ctx, Json(body): Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let endpoint = clean_text(body.get("endpoint").and_then(Value::as_str));
    let message = c
        .write(move |tx| {
            if let Some(endpoint) = endpoint {
                if let Some(found) = find_endpoint(tx, user.id, &endpoint)? {
                    tx.execute("DELETE FROM push_subscriptions WHERE id = ?1", [found.id])?;
                    tx.log(Change::deleted(
                        "push_subscription",
                        found.id,
                        &found.endpoint,
                    ))?;
                    Ok("Unsubscribed from push notifications".to_owned())
                } else {
                    Err(Error::not_found("No subscription found"))
                }
            } else {
                let found: Vec<(i64, String)> = {
                    let mut q = tx.prepare(
                        "SELECT id, endpoint FROM push_subscriptions WHERE user_id = ?1",
                    )?;
                    let rows = q.query_map([user.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
                    rows.collect::<twb_core::rusqlite::Result<_>>()?
                };
                for (id, endpoint) in found {
                    tx.execute("DELETE FROM push_subscriptions WHERE id = ?1", [id])?;
                    tx.log(Change::deleted("push_subscription", id, &endpoint))?;
                }
                Ok("Unsubscribed from all push notifications".to_owned())
            }
        })
        .await?;
    Ok(Json(json!({"success": true, "message": message})))
}

async fn register_device(c: Ctx, body: Json<Value>) -> Result<Json<Value>> {
    let user = c.user()?;
    let Json(body) = body;
    let raw_token = body
        .get("device_token")
        .and_then(Value::as_str)
        .or_else(|| body.get("token").and_then(Value::as_str))
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    if raw_token.is_empty() {
        return Err(Error::field("device_token", "device_token is required"));
    }
    if raw_token.chars().count() > 512 {
        return Err(Error::field("device_token", "device_token too long"));
    }
    let platform = clean_text(body.get("platform").and_then(Value::as_str))
        .map(|p| p.to_ascii_lowercase())
        .unwrap_or_else(|| "android".to_owned());
    if platform != "android" && platform != "ios" {
        return Err(Error::field("platform", "platform must be android or ios"));
    }
    let user_agent = c.user_agent.clone();
    c.write(move |tx| {
        let now = tx.now();
        let endpoint = format!("fcm://{raw_token}");
        if let Some(existing) = find_device(tx, user.id, &raw_token)? {
            tx.execute(
                "UPDATE push_subscriptions SET platform = ?1, user_agent = ?2,
                     updated_at = ?3, last_used_at = ?3 WHERE id = ?4",
                params![platform, user_agent, now, existing.id],
            )?;
            tx.log(Change::updated(
                "push_subscription",
                existing.id,
                &existing.endpoint,
            ))?;
        } else if let Some(collision) = find_endpoint(tx, user.id, &endpoint)? {
            tx.execute(
                "UPDATE push_subscriptions SET device_token = ?1, platform = ?2, user_agent = ?3,
                     updated_at = ?4, last_used_at = ?4 WHERE id = ?5",
                params![raw_token, platform, user_agent, now, collision.id],
            )?;
            tx.log(Change::updated(
                "push_subscription",
                collision.id,
                &collision.endpoint,
            ))?;
        } else {
            tx.execute(
                "INSERT INTO push_subscriptions (user_id, endpoint, keys, device_token, platform,
                     user_agent, created_at, updated_at) VALUES (?1, ?2, '{}', ?3, ?4, ?5, ?6, ?6)",
                params![user.id, endpoint, raw_token, platform, user_agent, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(Change::created("push_subscription", id, &endpoint))?;
        }
        Ok(())
    })
    .await?;
    Ok(Json(json!({
        "success": true,
        "message": "Device registered for push",
    })))
}

/// `POST /api/push/register-device`: a signed-in browser registers an FCM device token.
pub async fn register_device_session(c: Ctx, body: Json<Value>) -> Result<Json<Value>> {
    register_device(c, body).await
}

/// `POST /api/v1/push/register-device`: an API key registers an FCM device token for its user.
pub async fn register_device_api(c: Ctx, body: Json<Value>) -> Result<Json<Value>> {
    register_device(c, body).await
}
