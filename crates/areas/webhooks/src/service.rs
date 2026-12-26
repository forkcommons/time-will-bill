//! Sending webhooks, the listener that turns program events into deliveries, and the retry job.

use std::collections::BTreeMap;
use std::time::{Duration, Instant as WallInstant};

use twb_core::http::{Method, Request};
use twb_core::serde_json::{Value, json};
use twb_core::{App, Error, Event, Result, auth};

use crate::rules;
use crate::store::{self, StoredWebhook, Webhook, WebhookDelivery};

enum Attempt {
    Success {
        status_code: i64,
        body: String,
        headers: Vec<(String, String)>,
    },
    Failed {
        message: String,
        error_type: &'static str,
        status_code: Option<i64>,
        body: Option<String>,
    },
}

fn method_of(name: &str) -> Option<Method> {
    match name {
        "POST" => Some(Method::POST),
        "PUT" => Some(Method::PUT),
        "PATCH" => Some(Method::PATCH),
        _ => None,
    }
}

fn request_for(
    hook: &Webhook,
    secret: Option<&str>,
    payload: &str,
    event_type: &str,
) -> std::result::Result<Request, String> {
    let method = method_of(&hook.http_method)
        .ok_or_else(|| format!("Unsupported HTTP method: {}", hook.http_method))?;
    let mut headers: Vec<(String, String)> = vec![
        ("Content-Type".to_owned(), hook.content_type.clone()),
        (
            "User-Agent".to_owned(),
            "TimeWillBill-Webhook/1.0".to_owned(),
        ),
        ("X-Webhook-Event".to_owned(), event_type.to_owned()),
        ("X-Webhook-ID".to_owned(), hook.id.to_string()),
    ];
    // Custom headers replace a default with the same name, as the old dict update did.
    let mut merged: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (name, value) in headers.drain(..) {
        merged.insert(name.to_ascii_lowercase(), (name, value));
    }
    for (name, value) in &hook.headers {
        merged.insert(name.to_ascii_lowercase(), (name.clone(), value.clone()));
    }
    // The signature always comes from the secret of this webhook, after custom headers.
    if let Some(secret) = secret
        && let Some(signature) = rules::generate_signature(secret, payload.as_bytes())
    {
        merged.insert(
            "x-webhook-signature".to_owned(),
            ("X-Webhook-Signature".to_owned(), signature),
        );
    }
    let mut request = Request::new(method, hook.url.clone());
    request.headers = merged.into_values().collect();
    request.body = payload.as_bytes().to_vec();
    request.timeout = Some(Duration::from_secs(
        u64::try_from(hook.timeout_seconds.max(1)).unwrap_or(1),
    ));
    Ok(request)
}

async fn send_once(
    app: &App,
    hook: &Webhook,
    secret: Option<&str>,
    payload: &str,
    event_type: &str,
) -> (Attempt, i64) {
    let started = WallInstant::now();
    let timeout = Duration::from_secs(u64::try_from(hook.timeout_seconds.max(1)).unwrap_or(1));
    let request = match request_for(hook, secret, payload, event_type) {
        Ok(request) => request,
        Err(message) => {
            return (
                Attempt::Failed {
                    message: format!("Unexpected error: {message}"),
                    error_type: "unknown_error",
                    status_code: None,
                    body: None,
                },
                0,
            );
        }
    };
    let result = app.send(request).await;
    let elapsed = started.elapsed();
    let duration_ms = i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX);
    match result {
        Ok(reply) => {
            let status = i64::from(reply.status);
            let body = reply.text();
            if (200..300).contains(&reply.status) {
                (
                    Attempt::Success {
                        status_code: status,
                        body,
                        headers: reply.headers,
                    },
                    duration_ms,
                )
            } else {
                (
                    Attempt::Failed {
                        message: format!("HTTP {status}: {}", rules::truncate_chars(&body, 500)),
                        error_type: "http_error",
                        status_code: Some(status),
                        body: Some(body),
                    },
                    duration_ms,
                )
            }
        }
        Err(error) => {
            let (message, error_type) = if error.code == "outside_unreachable" {
                if elapsed >= timeout {
                    (
                        format!("Request timeout after {}s", hook.timeout_seconds.max(1)),
                        "timeout",
                    )
                } else {
                    (
                        format!(
                            "Connection error: {}",
                            rules::truncate_chars(&error.message, 500)
                        ),
                        "connection_error",
                    )
                }
            } else {
                (
                    format!(
                        "Unexpected error: {}",
                        rules::truncate_chars(&error.message, 500)
                    ),
                    "unknown_error",
                )
            };
            (
                Attempt::Failed {
                    message,
                    error_type,
                    status_code: None,
                    body: None,
                },
                duration_ms,
            )
        }
    }
}

async fn attempt_delivery(
    app: &App,
    stored: &StoredWebhook,
    delivery_id: i64,
    event_type: &str,
    payload: &str,
    retry: bool,
) -> Result<WebhookDelivery> {
    if retry {
        app.write(move |tx| store::mark_retry_started(tx, delivery_id))
            .await?;
    }
    let (attempt, duration_ms) = send_once(
        app,
        &stored.webhook,
        stored.secret.as_deref(),
        payload,
        event_type,
    )
    .await;
    let stored = stored.clone();
    app.write(move |tx| match attempt {
        Attempt::Success {
            status_code,
            body,
            headers,
        } => store::finish_success(
            tx,
            delivery_id,
            stored.webhook.id,
            status_code,
            &body,
            &headers,
            duration_ms,
        ),
        Attempt::Failed {
            message,
            error_type,
            status_code,
            body,
        } => store::finish_failure(
            tx,
            delivery_id,
            &stored,
            store::Failure {
                error_message: &message,
                error_type,
                response_status_code: status_code,
                response_body: body.as_deref(),
                duration_ms: Some(duration_ms),
                retry: true,
            },
        ),
    })
    .await
}

async fn deliver_unchecked(
    app: &App,
    stored: &StoredWebhook,
    event_type: &str,
    payload: &Value,
    event_id: Option<String>,
    dedupe: bool,
) -> Result<Option<WebhookDelivery>> {
    let payload_json = serde_json::to_string(payload)?;
    let event_id = event_id.unwrap_or_else(auth::random_token);
    let hook_id = stored.webhook.id;
    let event_type_owned = event_type.to_owned();
    let event_id_for_insert = event_id.clone();
    let payload_for_insert = payload_json.clone();
    let id = app
        .write(move |tx| {
            store::insert_delivery(
                tx,
                hook_id,
                &event_type_owned,
                Some(&event_id_for_insert),
                &payload_for_insert,
                dedupe,
            )
        })
        .await?;
    let Some(delivery_id) = id else {
        return Ok(None);
    };
    let delivery =
        attempt_delivery(app, stored, delivery_id, event_type, &payload_json, false).await?;
    Ok(Some(delivery))
}

/// `WebhookService.deliver_webhook`: checks active and subscribed, then sends one event.
pub async fn deliver(
    app: &App,
    stored: &StoredWebhook,
    event_type: &str,
    payload: &Value,
    event_id: Option<String>,
) -> Result<WebhookDelivery> {
    if !stored.webhook.is_active {
        return Err(Error::conflict(format!(
            "Webhook {} is not active",
            stored.webhook.id
        )));
    }
    if !rules::subscribes_to(&stored.webhook.events, event_type) {
        return Err(Error::conflict(format!(
            "Webhook {} does not subscribe to event {event_type}",
            stored.webhook.id
        )));
    }
    deliver_unchecked(app, stored, event_type, payload, event_id, false)
        .await?
        .ok_or_else(|| Error::internal("the webhook delivery was not made"))
}

/// The test button sends `webhook.test` to an active webhook, also when it does not list that event.
pub async fn deliver_test(
    app: &App,
    stored: &StoredWebhook,
    payload: &Value,
    event_id: Option<String>,
) -> Result<WebhookDelivery> {
    if !stored.webhook.is_active {
        return Err(Error::conflict(format!(
            "Webhook {} is not active",
            stored.webhook.id
        )));
    }
    deliver_unchecked(app, stored, "webhook.test", payload, event_id, false)
        .await?
        .ok_or_else(|| Error::internal("the test webhook delivery was not made"))
}

/// Listener for every program event. Only the events of the old list are sent; a listener that runs
/// twice skips a delivery that already exists for the same event.
pub async fn on_event(app: App, event: Event) -> Result<()> {
    if !rules::available_events().contains(&event.name.as_str()) {
        return Ok(());
    }
    let hooks = app
        .read({
            let name = event.name.clone();
            move |r| store::subscribed_active(r, &name)
        })
        .await?;
    if hooks.is_empty() {
        return Ok(());
    }
    let event_id = format!("event_{}", event.id);
    for hook in hooks {
        if app.stopping() {
            break;
        }
        if let Err(error) = deliver_unchecked(
            &app,
            &hook,
            &event.name,
            &event.payload,
            Some(event_id.clone()),
            true,
        )
        .await
        {
            tracing::warn!(
                "webhook {} failed for {}: {error}",
                hook.webhook.id,
                event.name
            );
        }
    }
    Ok(())
}

/// Retry up to `max_deliveries` waiting deliveries. Safe to run twice.
pub async fn retry_failed_deliveries(app: &App, max_deliveries: i64) -> Result<i64> {
    let ready = app
        .read(move |r| store::ready_for_retry(r, max_deliveries))
        .await?;
    let mut retried = 0;
    for item in ready {
        if app.stopping() {
            break;
        }
        let stored = app.read(move |r| store::find(r, item.webhook_id)).await?;
        let Some(stored) = stored else {
            let delivery_id = item.delivery_id;
            app.write(move |tx| store::fail_missing_webhook(tx, delivery_id, tx.now()).map(|_| ()))
                .await?;
            continue;
        };
        if !stored.webhook.is_active {
            let delivery_id = item.delivery_id;
            let stored_for_write = stored.clone();
            app.write(move |tx| {
                store::finish_failure(
                    tx,
                    delivery_id,
                    &stored_for_write,
                    store::Failure {
                        error_message: "Webhook is inactive or deleted",
                        error_type: "webhook_inactive",
                        response_status_code: None,
                        response_body: None,
                        duration_ms: None,
                        retry: false,
                    },
                )
                .map(|_| ())
            })
            .await?;
            continue;
        }
        attempt_delivery(
            app,
            &stored,
            item.delivery_id,
            &item.event_type,
            &item.payload,
            true,
        )
        .await?;
        retried += 1;
    }
    Ok(retried)
}

/// `retry_failed_webhooks`, every 5 minutes: up to 100 waiting deliveries.
pub async fn retry_job(app: App) -> Result<()> {
    retry_failed_deliveries(&app, 100).await.map(|_| ())
}

/// The payload of the test button, as the old route built it.
pub fn test_payload(user_id: i64, username: &str, timestamp: &str) -> Value {
    json!({
        "event_type": "webhook.test",
        "timestamp": timestamp,
        "user": {"id": user_id, "username": username},
        "message": "This is a test webhook event",
    })
}
