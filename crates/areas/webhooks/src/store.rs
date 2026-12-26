//! Reading and writing `webhooks` and `webhook_deliveries`, the tables of this area.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, Reader, Result, Tx, User};

use crate::rules;

/// One webhook, as the old `to_dict` showed it. `secret` is set only in the create reply.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Webhook {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub url: String,
    pub events: Vec<String>,
    pub http_method: String,
    pub content_type: String,
    pub headers: BTreeMap<String, String>,
    pub is_active: bool,
    pub user_id: i64,
    pub max_retries: i64,
    pub retry_delay_seconds: i64,
    pub timeout_seconds: i64,
    pub total_deliveries: i64,
    pub successful_deliveries: i64,
    pub failed_deliveries: i64,
    pub last_delivery_at: Option<Instant>,
    pub last_success_at: Option<Instant>,
    pub last_failure_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// First 20 letters of the secret, as the old detail page showed it.
    pub secret_prefix: Option<String>,
    /// Plain secret. Only the reply of a create has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub secret: Option<String>,
}

/// A webhook with its opened secret, for signing a request.
#[derive(Debug, Clone)]
pub struct StoredWebhook {
    pub webhook: Webhook,
    pub secret: Option<String>,
}

/// One delivery attempt, as the old `WebhookDelivery.to_dict` showed it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct WebhookDelivery {
    pub id: i64,
    pub webhook_id: i64,
    pub event_type: String,
    pub event_id: Option<String>,
    pub status: String,
    pub attempt_number: i64,
    pub response_status_code: Option<i64>,
    pub error_message: Option<String>,
    pub error_type: Option<String>,
    pub started_at: Instant,
    pub completed_at: Option<Instant>,
    pub duration_ms: Option<i64>,
    pub retry_count: i64,
    pub next_retry_at: Option<Instant>,
}

const WEBHOOK_COLUMNS: &str =
    "id, name, description, url, secret, events, http_method, content_type,
    headers, is_active, user_id, max_retries, retry_delay_seconds, timeout_seconds,
    total_deliveries, successful_deliveries, failed_deliveries, last_delivery_at,
    last_success_at, last_failure_at, created_at, updated_at";

const DELIVERY_COLUMNS: &str = "id, webhook_id, event_type, event_id, status, attempt_number,
    response_status_code, error_message, error_type, started_at, completed_at, duration_ms,
    retry_count, next_retry_at";

fn parse_events(text: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(text).unwrap_or_default()
}

fn parse_headers(text: Option<&str>) -> BTreeMap<String, String> {
    let Some(text) = text else {
        return BTreeMap::new();
    };
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Object(map)) => map
            .into_iter()
            .map(|(key, value)| {
                let text = match value {
                    serde_json::Value::String(s) => s,
                    other => other.to_string(),
                };
                (key, text)
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

struct RawWebhook {
    webhook: Webhook,
    stored_secret: Option<String>,
}

fn raw_from_row(row: &Row) -> twb_core::rusqlite::Result<RawWebhook> {
    let events: String = row.get(5)?;
    let headers: Option<String> = row.get(8)?;
    let webhook = Webhook {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        url: row.get(3)?,
        events: parse_events(&events),
        http_method: row.get(6)?,
        content_type: row.get(7)?,
        headers: parse_headers(headers.as_deref()),
        is_active: row.get(9)?,
        user_id: row.get(10)?,
        max_retries: row.get(11)?,
        retry_delay_seconds: row.get(12)?,
        timeout_seconds: row.get(13)?,
        total_deliveries: row.get(14)?,
        successful_deliveries: row.get(15)?,
        failed_deliveries: row.get(16)?,
        last_delivery_at: row.get(17)?,
        last_success_at: row.get(18)?,
        last_failure_at: row.get(19)?,
        created_at: row.get(20)?,
        updated_at: row.get(21)?,
        secret_prefix: None,
        secret: None,
    };
    Ok(RawWebhook {
        webhook,
        stored_secret: row.get(4)?,
    })
}

fn finish(r: &Reader, raw: RawWebhook) -> StoredWebhook {
    let secret = raw
        .stored_secret
        .as_deref()
        .filter(|s| !s.is_empty())
        .and_then(|s| r.unseal(s).ok())
        .filter(|s| !s.is_empty());
    let prefix = secret
        .as_ref()
        .map(|s| format!("{}...", rules::truncate_chars(s, 20)));
    let mut webhook = raw.webhook;
    webhook.secret_prefix = prefix;
    StoredWebhook { webhook, secret }
}

fn find_raw(r: &Reader, id: i64) -> Result<Option<RawWebhook>> {
    Ok(r.query_row(
        &format!("SELECT {WEBHOOK_COLUMNS} FROM webhooks WHERE id = ?1"),
        [id],
        raw_from_row,
    )
    .optional()?)
}

pub fn find(r: &Reader, id: i64) -> Result<Option<StoredWebhook>> {
    Ok(find_raw(r, id)?.map(|raw| finish(r, raw)))
}

pub fn get(r: &Reader, id: i64) -> Result<StoredWebhook> {
    find(r, id)?.ok_or_else(|| Error::not_found("Webhook not found"))
}

/// The old list door's pagination object.
pub fn pagination(page: u32, per_page: u32, total: i64) -> serde_json::Value {
    let pages = if total > 0 {
        (total + i64::from(per_page) - 1) / i64::from(per_page)
    } else {
        0
    };
    let page_i = i64::from(page);
    let has_next = page_i < pages;
    let has_prev = page_i > 1;
    serde_json::json!({
        "page": page,
        "per_page": per_page,
        "total": total,
        "pages": pages,
        "has_next": has_next,
        "has_prev": has_prev,
        "next_page": if has_next { Some(page_i + 1) } else { None },
        "prev_page": if has_prev { Some(page_i - 1) } else { None },
    })
}

/// One page of webhooks, newest first. `only_user` limits the list to one person's rows, as
/// non-admins were limited in the old program. `is_active` filters as the old `?is_active=` did.
pub fn page(
    r: &Reader,
    only_user: Option<i64>,
    is_active: Option<bool>,
    page: u32,
    per_page: u32,
) -> Result<(Vec<Webhook>, i64)> {
    let page = page.max(1);
    let per_page = per_page.clamp(1, twb_core::list::MAX_PER_PAGE);
    let mut where_sql = String::from("1=1");
    if let Some(user_id) = only_user {
        where_sql.push_str(&format!(" AND user_id = {user_id}"));
    }
    if let Some(active) = is_active {
        where_sql.push_str(&format!(" AND is_active = {}", i64::from(active)));
    }
    let total: i64 = r.query_row(
        &format!("SELECT count(*) FROM webhooks WHERE {where_sql}"),
        [],
        |row| row.get(0),
    )?;
    let offset = (i64::from(page) - 1) * i64::from(per_page);
    let mut q = r.prepare(&format!(
        "SELECT {WEBHOOK_COLUMNS} FROM webhooks WHERE {where_sql}
         ORDER BY created_at DESC, id DESC LIMIT {per_page} OFFSET {offset}"
    ))?;
    let rows = q.query_map([], raw_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(finish(r, row?).webhook);
    }
    Ok((out, total))
}

/// Every active webhook that asks for this event, with its opened secret.
pub fn subscribed_active(r: &Reader, event_type: &str) -> Result<Vec<StoredWebhook>> {
    let mut q = r.prepare(&format!(
        "SELECT {WEBHOOK_COLUMNS} FROM webhooks WHERE is_active = 1 ORDER BY id"
    ))?;
    let rows = q.query_map([], raw_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        let stored = finish(r, row?);
        if rules::subscribes_to(&stored.webhook.events, event_type) {
            out.push(stored);
        }
    }
    Ok(out)
}

/// The fields of a new webhook, already checked.
pub struct NewWebhook {
    pub name: String,
    pub description: Option<String>,
    pub url: String,
    pub events: Vec<String>,
    pub http_method: String,
    pub content_type: String,
    pub headers: Option<BTreeMap<String, String>>,
    pub is_active: bool,
    pub max_retries: i64,
    pub retry_delay_seconds: i64,
    pub timeout_seconds: i64,
    pub generate_secret: bool,
}

pub fn create(tx: &Tx, actor: &User, new: NewWebhook) -> Result<StoredWebhook> {
    let now = tx.now();
    let secret = new.generate_secret.then(rules::generate_secret);
    let sealed = match &secret {
        Some(secret) => Some(tx.seal(secret)?),
        None => None,
    };
    let events = serde_json::to_string(&new.events)?;
    let headers = new
        .headers
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    tx.execute(
        "INSERT INTO webhooks (name, description, url, secret, events, http_method, content_type,
             headers, is_active, user_id, max_retries, retry_delay_seconds, timeout_seconds,
             created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            new.name,
            new.description,
            new.url,
            sealed,
            events,
            new.http_method,
            new.content_type,
            headers,
            new.is_active,
            actor.id,
            new.max_retries,
            new.retry_delay_seconds,
            new.timeout_seconds,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let stored = get(tx, id)?;
    tx.log(
        Change::created("webhook", id, &stored.webhook.name)
            .describe(format!("Made by {}", actor.username))
            .after(&stored.webhook),
    )?;
    Ok(StoredWebhook { secret, ..stored })
}

/// Fields that are `None` stay. `Some(None)` clears description or headers. `regenerate_secret`
/// makes a new secret; else the old one stays.
pub struct WebhookChange {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub url: Option<String>,
    pub events: Option<Vec<String>>,
    pub http_method: Option<String>,
    pub content_type: Option<String>,
    pub headers: Option<Option<BTreeMap<String, String>>>,
    pub is_active: Option<bool>,
    pub max_retries: Option<i64>,
    pub retry_delay_seconds: Option<i64>,
    pub timeout_seconds: Option<i64>,
    pub regenerate_secret: bool,
}

pub fn update(tx: &Tx, actor: &User, id: i64, change: WebhookChange) -> Result<StoredWebhook> {
    let old = get(tx, id)?;
    let before = old.webhook.clone();
    let name = change.name.unwrap_or(old.webhook.name.clone());
    let description = match change.description {
        Some(value) => value,
        None => old.webhook.description.clone(),
    };
    let url = change.url.unwrap_or(old.webhook.url.clone());
    let events = change.events.unwrap_or(old.webhook.events.clone());
    let http_method = change
        .http_method
        .unwrap_or(old.webhook.http_method.clone());
    let content_type = change
        .content_type
        .unwrap_or(old.webhook.content_type.clone());
    let headers = match change.headers {
        Some(value) => value,
        None => Some(old.webhook.headers.clone()).filter(|m| !m.is_empty()),
    };
    let is_active = change.is_active.unwrap_or(old.webhook.is_active);
    let max_retries = change.max_retries.unwrap_or(old.webhook.max_retries);
    let retry_delay_seconds = change
        .retry_delay_seconds
        .unwrap_or(old.webhook.retry_delay_seconds);
    let timeout_seconds = change
        .timeout_seconds
        .unwrap_or(old.webhook.timeout_seconds);
    let events_json = serde_json::to_string(&events)?;
    let headers_json = headers.as_ref().map(serde_json::to_string).transpose()?;
    let now = tx.now();
    if change.regenerate_secret {
        let secret = rules::generate_secret();
        let sealed = tx.seal(&secret)?;
        tx.execute(
            "UPDATE webhooks SET name = ?1, description = ?2, url = ?3, secret = ?4, events = ?5,
                 http_method = ?6, content_type = ?7, headers = ?8, is_active = ?9, max_retries = ?10,
                 retry_delay_seconds = ?11, timeout_seconds = ?12, updated_at = ?13 WHERE id = ?14",
            params![
                name,
                description,
                url,
                sealed,
                events_json,
                http_method,
                content_type,
                headers_json,
                is_active,
                max_retries,
                retry_delay_seconds,
                timeout_seconds,
                now,
                id,
            ],
        )?;
    } else {
        tx.execute(
            "UPDATE webhooks SET name = ?1, description = ?2, url = ?3, events = ?5,
                 http_method = ?6, content_type = ?7, headers = ?8, is_active = ?9, max_retries = ?10,
                 retry_delay_seconds = ?11, timeout_seconds = ?12, updated_at = ?13 WHERE id = ?14",
            params![
                name,
                description,
                url,
                Option::<String>::None,
                events_json,
                http_method,
                content_type,
                headers_json,
                is_active,
                max_retries,
                retry_delay_seconds,
                timeout_seconds,
                now,
                id,
            ],
        )?;
    }
    let stored = get(tx, id)?;
    tx.log(
        Change::updated("webhook", id, &stored.webhook.name)
            .describe(format!("Changed by {}", actor.username))
            .before(&before)
            .after(&stored.webhook),
    )?;
    Ok(stored)
}

pub fn delete(tx: &Tx, actor: &User, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM webhooks WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted("webhook", id, &old.webhook.name)
            .describe(format!("Deleted by {}", actor.username))
            .before(&old.webhook),
    )
}

// ---------------------------------------------------------------- deliveries

fn delivery_from_row(row: &Row) -> twb_core::rusqlite::Result<WebhookDelivery> {
    Ok(WebhookDelivery {
        id: row.get(0)?,
        webhook_id: row.get(1)?,
        event_type: row.get(2)?,
        event_id: row.get(3)?,
        status: row.get(4)?,
        attempt_number: row.get(5)?,
        response_status_code: row.get(6)?,
        error_message: row.get(7)?,
        error_type: row.get(8)?,
        started_at: row.get(9)?,
        completed_at: row.get(10)?,
        duration_ms: row.get(11)?,
        retry_count: row.get(12)?,
        next_retry_at: row.get(13)?,
    })
}

pub fn find_delivery(r: &Reader, id: i64) -> Result<Option<WebhookDelivery>> {
    Ok(r.query_row(
        &format!("SELECT {DELIVERY_COLUMNS} FROM webhook_deliveries WHERE id = ?1"),
        [id],
        delivery_from_row,
    )
    .optional()?)
}

pub fn get_delivery(r: &Reader, id: i64) -> Result<WebhookDelivery> {
    find_delivery(r, id)?.ok_or_else(|| Error::internal("the webhook delivery disappeared"))
}

/// One page of the deliveries of a webhook, newest first, optionally by status.
pub fn deliveries_page(
    r: &Reader,
    webhook_id: i64,
    status: Option<&str>,
    page: u32,
    per_page: u32,
) -> Result<(Vec<WebhookDelivery>, i64)> {
    let page = page.max(1);
    let per_page = per_page.clamp(1, twb_core::list::MAX_PER_PAGE);
    let total: i64 = match status {
        Some(status) => r.query_row(
            "SELECT count(*) FROM webhook_deliveries WHERE webhook_id = ?1 AND status = ?2",
            (webhook_id, status),
            |row| row.get(0),
        )?,
        None => r.query_row(
            "SELECT count(*) FROM webhook_deliveries WHERE webhook_id = ?1",
            [webhook_id],
            |row| row.get(0),
        )?,
    };
    let offset = (i64::from(page) - 1) * i64::from(per_page);
    let mut out = Vec::new();
    match status {
        Some(status) => {
            let mut q = r.prepare(&format!(
                "SELECT {DELIVERY_COLUMNS} FROM webhook_deliveries
                 WHERE webhook_id = ?1 AND status = ?2
                 ORDER BY started_at DESC, id DESC LIMIT {per_page} OFFSET {offset}"
            ))?;
            let rows = q.query_map((webhook_id, status), delivery_from_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        None => {
            let mut q = r.prepare(&format!(
                "SELECT {DELIVERY_COLUMNS} FROM webhook_deliveries
                 WHERE webhook_id = ?1 ORDER BY started_at DESC, id DESC LIMIT {per_page} OFFSET {offset}"
            ))?;
            let rows = q.query_map([webhook_id], delivery_from_row)?;
            for row in rows {
                out.push(row?);
            }
        }
    }
    Ok((out, total))
}

/// Makes a pending delivery row and returns its id. `None` only when `dedupe` is true and this event
/// already has a delivery for this webhook (a listener that runs twice must not send twice).
pub fn insert_delivery(
    tx: &Tx,
    webhook_id: i64,
    event_type: &str,
    event_id: Option<&str>,
    payload: &str,
    dedupe: bool,
) -> Result<Option<i64>> {
    if dedupe && let Some(event_id) = event_id {
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM webhook_deliveries
                 WHERE webhook_id = ?1 AND event_type = ?2 AND event_id = ?3)",
            (webhook_id, event_type, event_id),
            |row| row.get(0),
        )?;
        if exists {
            return Ok(None);
        }
    }
    tx.execute(
        "INSERT INTO webhook_deliveries (webhook_id, event_type, event_id, payload, payload_hash,
             status, attempt_number, started_at, retry_count)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', 1, ?6, 0)",
        (
            webhook_id,
            event_type,
            event_id,
            payload,
            rules::payload_hash(payload.as_bytes()),
            tx.now(),
        ),
    )?;
    Ok(Some(tx.last_insert_rowid()))
}

/// What a retry needs from a waiting delivery.
pub struct RetryItem {
    pub delivery_id: i64,
    pub webhook_id: i64,
    pub event_type: String,
    pub payload: String,
}

/// Deliveries that are due for a retry, oldest due first.
pub fn ready_for_retry(r: &Reader, limit: i64) -> Result<Vec<RetryItem>> {
    let now = r.now();
    let mut q = r.prepare(
        "SELECT id, webhook_id, event_type, payload FROM webhook_deliveries
         WHERE status = 'retrying' AND next_retry_at IS NOT NULL AND next_retry_at <= ?1
         ORDER BY next_retry_at, id LIMIT ?2",
    )?;
    let rows = q.query_map((now, limit), |row| {
        Ok(RetryItem {
            delivery_id: row.get(0)?,
            webhook_id: row.get(1)?,
            event_type: row.get(2)?,
            payload: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The retry attempt starts now and is one number higher.
pub fn mark_retry_started(tx: &Tx, delivery_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE webhook_deliveries SET started_at = ?1, attempt_number = attempt_number + 1
         WHERE id = ?2",
        (tx.now(), delivery_id),
    )?;
    Ok(())
}

fn json_headers(headers: &[(String, String)]) -> String {
    let mut map = serde_json::Map::new();
    for (name, value) in headers {
        map.insert(name.clone(), serde_json::Value::String(value.clone()));
    }
    serde_json::Value::Object(map).to_string()
}

/// A successful answer: the delivery is `success` and the webhook numbers go up.
pub fn finish_success(
    tx: &Tx,
    delivery_id: i64,
    webhook_id: i64,
    status_code: i64,
    response_body: &str,
    response_headers: &[(String, String)],
    duration_ms: i64,
) -> Result<WebhookDelivery> {
    let now = tx.now();
    let body = rules::truncate_chars(response_body, 10_000);
    tx.execute(
        "UPDATE webhook_deliveries SET status = 'success', response_status_code = ?1,
             response_body = ?2, response_headers = ?3, error_message = NULL, error_type = NULL,
             completed_at = ?4, duration_ms = ?5, next_retry_at = NULL
         WHERE id = ?6",
        params![
            status_code,
            body,
            json_headers(response_headers),
            now,
            duration_ms,
            delivery_id,
        ],
    )?;
    tx.execute(
        "UPDATE webhooks SET total_deliveries = total_deliveries + 1,
             successful_deliveries = successful_deliveries + 1,
             last_delivery_at = ?1, last_success_at = ?1, updated_at = ?1 WHERE id = ?2",
        (now, webhook_id),
    )?;
    get_delivery(tx, delivery_id)
}

/// What went wrong in one delivery attempt.
pub struct Failure<'a> {
    pub error_message: &'a str,
    pub error_type: &'a str,
    pub response_status_code: Option<i64>,
    pub response_body: Option<&'a str>,
    pub duration_ms: Option<i64>,
    /// False for a webhook that is inactive: no further retry is planned.
    pub retry: bool,
}

/// A failed answer: the delivery is `failed` (or `retrying` when there are retries left) and the
/// webhook numbers go up.
pub fn finish_failure(
    tx: &Tx,
    delivery_id: i64,
    webhook: &StoredWebhook,
    failure: Failure<'_>,
) -> Result<WebhookDelivery> {
    let now = tx.now();
    let message = rules::truncate_chars(failure.error_message, 500);
    let body = failure
        .response_body
        .map(|b| rules::truncate_chars(b, 10_000));
    tx.execute(
        "UPDATE webhook_deliveries SET status = 'failed', error_message = ?1, error_type = ?2,
             response_status_code = ?3, response_body = ?4, completed_at = ?5, duration_ms = ?6,
             next_retry_at = NULL
         WHERE id = ?7",
        params![
            message,
            failure.error_type,
            failure.response_status_code,
            body,
            now,
            failure.duration_ms,
            delivery_id,
        ],
    )?;
    tx.execute(
        "UPDATE webhooks SET total_deliveries = total_deliveries + 1,
             failed_deliveries = failed_deliveries + 1, last_delivery_at = ?1,
             last_failure_at = ?1, updated_at = ?1 WHERE id = ?2",
        (now, webhook.webhook.id),
    )?;
    if failure.retry {
        let retry_count: i64 = tx.query_row(
            "SELECT retry_count FROM webhook_deliveries WHERE id = ?1",
            [delivery_id],
            |row| row.get(0),
        )?;
        if retry_count < webhook.webhook.max_retries.max(0) {
            let exponent = u32::try_from(retry_count).unwrap_or(0).min(30);
            let delay = webhook
                .webhook
                .retry_delay_seconds
                .max(0)
                .saturating_mul(1_i64 << exponent);
            tx.execute(
                "UPDATE webhook_deliveries SET status = 'retrying', next_retry_at = ?1,
                     retry_count = retry_count + 1 WHERE id = ?2",
                (now.add_seconds(delay), delivery_id),
            )?;
        }
    }
    get_delivery(tx, delivery_id)
}

/// A waiting delivery whose webhook was deleted: nothing more to count.
pub fn fail_missing_webhook(tx: &Tx, delivery_id: i64, now: Instant) -> Result<WebhookDelivery> {
    tx.execute(
        "UPDATE webhook_deliveries SET status = 'failed', error_message = 'Webhook is inactive or deleted',
             error_type = 'webhook_inactive', completed_at = ?1, next_retry_at = NULL
         WHERE id = ?2",
        (now, delivery_id),
    )?;
    get_delivery(tx, delivery_id)
}
