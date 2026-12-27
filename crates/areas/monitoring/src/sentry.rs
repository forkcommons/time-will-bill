//! Sentry error reports, for the office's own Sentry server only.
//!
//! The DSN is an office setting (`sentry_dsn`). The envelope goes to
//! `{base}/api/{project_id}/envelope/` with `X-Sentry-Auth` (see
//! tools/services/sentry/SOURCE.md). Errors wait in `monitoring_errors` until they are sent;
//! the export job and `shutdown` flush them. Off by default: with no DSN nothing is stored.

use rand::RngCore;
use rusqlite::params;
use serde_json::{Value, json};
use twb_core::http::Request;
use twb_core::{App, Dec4, Error, Instant, Reader, Result};

use crate::otel::{app_version, deployment_environment, get_trace_context_for_logs, send_observed};
use crate::rules;
use crate::store;

#[derive(Debug, Clone, PartialEq)]
pub struct Dsn {
    pub raw: String,
    pub public_key: String,
    pub secret_key: Option<String>,
    pub envelope_url: String,
}

/// `{protocol}://{public_key}[:{secret_key}]@{host}[:{port}][{path}]/{project_id}`.
pub fn parse_dsn(raw: &str) -> Option<Dsn> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let public_key = url.username();
    if public_key.is_empty() {
        return None;
    }
    let secret_key = url.password().filter(|s| !s.is_empty()).map(str::to_owned);
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let project_id = *segments.last()?;
    if project_id.is_empty() {
        return None;
    }
    let prefix = segments[..segments.len() - 1].join("/");
    let mut base = format!("{}://{}", url.scheme(), host);
    if let Some(port) = url.port() {
        base.push_str(&format!(":{port}"));
    }
    if !prefix.is_empty() {
        base.push('/');
        base.push_str(&prefix);
    }
    Some(Dsn {
        raw: text.to_owned(),
        public_key: public_key.to_owned(),
        secret_key,
        envelope_url: format!("{base}/api/{project_id}/envelope/"),
    })
}

/// `X-Sentry-Auth` with version 7, the client and the public key (and secret when present).
pub fn auth_header(dsn: &Dsn) -> String {
    let mut value = format!(
        "Sentry sentry_version=7, sentry_client=twb-monitoring/{}, sentry_key={}",
        app_version(),
        dsn.public_key
    );
    if let Some(secret) = &dsn.secret_key {
        value.push_str(&format!(", sentry_secret={secret}"));
    }
    value
}

/// The DSN from the office settings, when it is set and can be read.
pub fn configured(r: &Reader) -> Result<Option<Dsn>> {
    let raw = r.secret_setting("sentry_dsn")?;
    Ok(parse_dsn(&raw))
}

fn normalize_level(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "fatal" => "fatal",
        "warning" | "warn" => "warning",
        "info" => "info",
        "debug" => "debug",
        _ => "error",
    }
}

fn new_event_id() -> String {
    store::random_hex(16)
}

/// The head of one error report: its id, its moment and the deployment.
pub struct EventMeta<'a> {
    pub event_id: &'a str,
    pub timestamp: Instant,
    pub environment: &'a str,
}

/// Builds the Sentry event payload of one error.
pub fn build_event(
    meta: EventMeta<'_>,
    error_type: &str,
    error_message: &str,
    context: Option<&Value>,
    severity: &str,
    trace: &std::collections::BTreeMap<String, String>,
) -> Value {
    let EventMeta {
        event_id,
        timestamp,
        environment,
    } = meta;
    let message = rules::truncate_chars(error_message, 8192);
    let kind = rules::truncate_chars(error_type.trim(), 200);
    let kind = if kind.is_empty() {
        "error".to_owned()
    } else {
        kind
    };
    let mut event = json!({
        "event_id": event_id,
        "timestamp": timestamp.to_string(),
        "platform": "rust",
        "level": normalize_level(severity),
        "release": app_version(),
        "environment": environment,
        "logentry": {"formatted": message, "message": message},
        "exception": {"values": [{"type": kind, "value": message}]},
        "tags": {"error_type": kind},
        "sdk": {"name": "twb-monitoring", "version": app_version()}
    });
    if let Some(context) = context {
        let extra = if context.is_object() {
            context.clone()
        } else {
            json!({"value": context})
        };
        event["extra"] = extra;
    }
    if let (Some(trace_id), Some(span_id)) = (trace.get("trace_id"), trace.get("span_id")) {
        event["contexts"] = json!({
            "trace": {"trace_id": trace_id, "span_id": span_id}
        });
    }
    event
}

/// The envelope bytes: header line, item header line, event JSON, each on its own line.
pub fn build_envelope(dsn: &Dsn, sent_at: Instant, event: &Value) -> Result<Vec<u8>> {
    let event_bytes = serde_json::to_vec(event)?;
    let mut header = json!({
        "dsn": dsn.raw,
        "sdk": {"name": "twb-monitoring", "version": app_version()},
        "sent_at": sent_at.to_string()
    });
    if let Some(event_id) = event.get("event_id").and_then(Value::as_str) {
        header["event_id"] = json!(event_id);
    }
    let item_type = if event.get("type").and_then(Value::as_str) == Some("transaction") {
        "transaction"
    } else {
        "event"
    };
    let item_header = json!({"type": item_type, "length": event_bytes.len()});
    let mut envelope = Vec::new();
    envelope.extend_from_slice(header.to_string().as_bytes());
    envelope.push(b'\n');
    envelope.extend_from_slice(item_header.to_string().as_bytes());
    envelope.push(b'\n');
    envelope.extend_from_slice(&event_bytes);
    envelope.push(b'\n');
    Ok(envelope)
}

/// Keeps an error for the next flush. Without a Sentry address it does nothing.
pub async fn capture_error(
    app: &App,
    error_type: &str,
    error_message: &str,
    context: Option<&Value>,
    severity: &str,
) -> Result<Option<i64>> {
    let config = app
        .read(|r| Ok((configured(r)?, deployment_environment(r)?)))
        .await?;
    if config.0.is_none() {
        return Ok(None);
    }
    let now = app.now();
    let event_id = new_event_id();
    let trace = get_trace_context_for_logs();
    let event = build_event(
        EventMeta {
            event_id: &event_id,
            timestamp: now,
            environment: &config.1,
        },
        error_type,
        error_message,
        context,
        severity,
        &trace,
    );
    let payload = event.to_string();
    let id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO monitoring_errors (event_id, payload, created_at) VALUES (?1, ?2, ?3)",
                params![event_id, payload, now],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await?;
    Ok(Some(id))
}

/// The Sentry transaction of one finished HTTP request, sampled with `sentry_traces_rate` as the
/// old `sentry_sdk.init(traces_sample_rate=..)` did. Only the method, route pattern and status go
/// in: never an address with an id, the query or the person. Without a Sentry address or with the
/// rate at zero nothing is stored.
pub async fn capture_transaction(
    app: &App,
    method: &str,
    route: &str,
    status: u16,
    duration_seconds: f64,
) -> Result<Option<i64>> {
    let config = app
        .read(|r| {
            Ok((
                configured(r)?,
                deployment_environment(r)?,
                r.setting::<Dec4>("sentry_traces_rate")?,
            ))
        })
        .await?;
    if config.0.is_none() {
        return Ok(None);
    }
    let threshold = config.2.raw().clamp(0, 10_000) as u32;
    if threshold == 0 {
        return Ok(None);
    }
    if threshold < 10_000 && (rand::thread_rng().next_u32() % 10_000) >= threshold {
        return Ok(None);
    }
    let now = app.now().unix() as f64;
    let start = (now - duration_seconds.max(0.0)).max(0.0);
    let event_id = new_event_id();
    let trace = get_trace_context_for_logs();
    let trace_id = trace
        .get("trace_id")
        .cloned()
        .unwrap_or_else(|| store::random_hex(16));
    let span_id = trace
        .get("span_id")
        .cloned()
        .unwrap_or_else(|| store::random_hex(8));
    let name = format!("{method} {route}");
    let status_text = match status {
        200..=399 => "ok",
        400..=499 => "invalid_argument",
        _ => "internal_error",
    };
    let event = json!({
        "event_id": event_id,
        "timestamp": now,
        "start_timestamp": start,
        "platform": "rust",
        "type": "transaction",
        "transaction": name,
        "transaction_info": {"source": "route"},
        "release": app_version(),
        "environment": config.1,
        "contexts": {
            "trace": {
                "op": "http.server",
                "description": name,
                "trace_id": trace_id,
                "span_id": span_id,
                "status": status_text,
            }
        },
        "spans": [],
        "tags": {
            "http.method": method,
            "http.route": route,
            "http.status_code": status.to_string(),
        },
        "sdk": {"name": "twb-monitoring", "version": app_version()},
    });
    let payload = event.to_string();
    let id = app
        .write(move |tx| {
            tx.execute(
                "INSERT INTO monitoring_errors (event_id, payload, created_at) VALUES (?1, ?2, ?3)",
                params![event_id, payload, Instant::from_unix(now as i64)],
            )?;
            Ok(tx.last_insert_rowid())
        })
        .await?;
    Ok(Some(id))
}

fn retryable(status: u16) -> bool {
    matches!(status, 408 | 429 | 502 | 503 | 504)
}

fn retry_after_header(headers: &[(String, String)]) -> Option<i64> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .and_then(|(_, value)| rules::retry_after_seconds(value))
}

/// Sends the errors that wait. Returns how many went out.
pub async fn flush(app: &App) -> Result<usize> {
    let Some(dsn) = app.read(configured).await? else {
        return Ok(0);
    };
    let now = app.now();
    let hold = app
        .read(|r| store::get_state(r, "sentry_retry_after"))
        .await?;
    if let Some(until) = hold.as_deref().and_then(|t| Instant::parse(t).ok())
        && now.unix() < until.unix()
    {
        return Ok(0);
    }
    let pending = app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id, payload, attempts FROM monitoring_errors
                 WHERE sent_at IS NULL AND given_up_at IS NULL ORDER BY id LIMIT 50",
            )?;
            let rows = q
                .query_map([], |x| {
                    Ok((
                        x.get::<_, i64>(0)?,
                        x.get::<_, String>(1)?,
                        x.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .await?;
    let mut sent = 0usize;
    for (id, payload, attempts) in pending {
        let event: Value = serde_json::from_str(&payload).map_err(Error::internal)?;
        let envelope = build_envelope(&dsn, now, &event)?;
        let request = Request::post(&dsn.envelope_url)
            .header("X-Sentry-Auth", auth_header(&dsn))
            .body("application/x-sentry-envelope", envelope);
        let next_attempts = attempts + 1;
        match send_observed(app, request).await {
            Ok(reply) if (200..300).contains(&reply.status) => {
                app.write(move |tx| {
                    tx.execute(
                        "UPDATE monitoring_errors SET sent_at = ?1, attempts = ?2, last_try_at = ?1 WHERE id = ?3",
                        params![now, next_attempts, id],
                    )?;
                    store::set_state(tx, "sentry_retry_after", "")?;
                    Ok(())
                })
                .await?;
                sent += 1;
            }
            Ok(reply) => {
                if retryable(reply.status) && next_attempts < 10 {
                    app.write(move |tx| {
                        tx.execute(
                            "UPDATE monitoring_errors SET attempts = ?1, last_try_at = ?2 WHERE id = ?3",
                            params![next_attempts, now, id],
                        )?;
                        Ok(())
                    })
                    .await?;
                    if let Some(seconds) = retry_after_header(&reply.headers) {
                        let until = now.add_seconds(seconds);
                        app.write(move |tx| {
                            store::set_state(tx, "sentry_retry_after", &until.to_string())
                        })
                        .await?;
                    }
                    tracing::warn!("Sentry returned HTTP {}; the report waits", reply.status);
                    break;
                }
                app.write(move |tx| {
                    tx.execute(
                        "UPDATE monitoring_errors SET attempts = ?1, last_try_at = ?2, given_up_at = ?2 WHERE id = ?3",
                        params![next_attempts, now, id],
                    )?;
                    Ok(())
                })
                .await?;
                tracing::warn!(
                    "Sentry returned HTTP {}; the report is dropped",
                    reply.status
                );
            }
            Err(e) => {
                tracing::warn!("Sentry could not be reached: {}", e.message);
                let give_up = next_attempts >= 10;
                app.write(move |tx| {
                    if give_up {
                        tx.execute(
                            "UPDATE monitoring_errors SET attempts = ?1, last_try_at = ?2, given_up_at = ?2 WHERE id = ?3",
                            params![next_attempts, now, id],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE monitoring_errors SET attempts = ?1, last_try_at = ?2 WHERE id = ?3",
                            params![next_attempts, now, id],
                        )?;
                    }
                    Ok(())
                })
                .await?;
                break;
            }
        }
    }
    Ok(sent)
}

/// Counts the errors that are waiting.
pub fn pending_count(c: &Reader) -> Result<i64> {
    Ok(c.query_row(
        "SELECT count(*) FROM monitoring_errors
         WHERE sent_at IS NULL AND given_up_at IS NULL
           AND coalesce(json_extract(payload, '$.type'), '') <> 'transaction'",
        [],
        |x| x.get(0),
    )?)
}
